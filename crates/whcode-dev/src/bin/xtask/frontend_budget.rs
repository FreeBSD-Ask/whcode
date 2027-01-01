//! `frontend-budget` 门禁：Web 前端静态预算与禁用面审计（T137／FR-618／ADR-014／ADR-041，
//! 等价 `.github/scripts/benchmarks/check-frontend-budget.py`）。
//!
//! 规则：JS gzip ≤ 50 KiB、CSS gzip ≤ 20 KiB、DOM 起始标签 ≤ 2000/页；禁止
//! `innerHTML`／`outerHTML`／`insertAdjacentHTML`、WebGL、视频与自动播放、第三方字体、
//! node 构建链产物；运行时路径不得调用 `getContext(`／`probeGpu(`（NFR-212）。
//!
//! 只读本地文件，不联网；`--selftest` 用内存夹具验证违规可判定。

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;

const JS_BUDGET_BYTES: usize = 50 * 1024;
const CSS_BUDGET_BYTES: usize = 20 * 1024;
const DOM_BUDGET_NODES: usize = 2000;

const JS_FILES: &[&str] = &[
    "app.js",
    "suspend.js",
    "settings.js",
    "chat.js",
    "projection.js",
    "markdown.js",
];
const HTML_FILES: &[&str] = &["index.html", "settings.html", "chat.html"];
const RUNTIME_JS: &[&str] = &[
    "app.js",
    "settings.js",
    "chat.js",
    "projection.js",
    "markdown.js",
];

fn gzip_size(data: &[u8]) -> Result<usize, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(data)
        .map_err(|err| format!("gzip 写入失败：{err}"))?;
    let bytes = encoder
        .finish()
        .map_err(|err| format!("gzip 结束失败：{err}"))?;
    Ok(bytes.len())
}

/// 静态统计 DOM 起始标签（`<tag`；HTML 注释与 DOCTYPE 的 `<` 不计入）。
#[must_use]
pub(crate) fn dom_start_tags(html: &[u8]) -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < html.len() {
        if html[index..].starts_with(b"<!--") {
            match html[index + 4..]
                .windows(3)
                .position(|window| window == b"-->")
            {
                Some(offset) => index += 4 + offset + 3,
                None => break,
            }
            continue;
        }
        if html[index] == b'<'
            && let Some(next) = html.get(index + 1)
            && next.is_ascii_alphabetic()
        {
            count += 1;
        }
        index += 1;
    }
    count
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn check_js(name: &str, data: &[u8]) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    let lowered = data.to_ascii_lowercase();
    // 不把 `new WebSocket(` 列为禁止标记：chat／projection 的实时通道按设计使用 WS，
    // 旧 Python 脚本的该标记因大小写不匹配从未生效；迁移时按实际语义保留（ADR-107）。
    for marker in [b"<video".as_slice(), b"autoplay", b"requestanimationframe("] {
        if contains(&lowered, marker) {
            failures.push(format!(
                "{name} 含禁止标记：{}",
                String::from_utf8_lossy(marker)
            ));
        }
    }
    let size = gzip_size(data)?;
    if size > JS_BUDGET_BYTES {
        failures.push(format!(
            "{name} gzip {size} 字节超过预算 {JS_BUDGET_BYTES}（FR-618）"
        ));
    }
    for marker in [b"innerhtml".as_slice(), b"outerhtml", b"insertadjacenthtml"] {
        if contains(&lowered, marker) {
            failures.push(format!(
                "{name} 含 {}：数据渲染只允许 textContent／属性赋值（XSS 防线，ADR-041）",
                String::from_utf8_lossy(marker)
            ));
        }
    }
    Ok(failures)
}

fn check_html(name: &str, data: &[u8]) -> Vec<String> {
    let mut failures = Vec::new();
    let lowered = data.to_ascii_lowercase();
    for marker in [b"<video".as_slice(), b"autoplay"] {
        if contains(&lowered, marker) {
            failures.push(format!(
                "{name} 含禁止标记：{}",
                String::from_utf8_lossy(marker)
            ));
        }
    }
    let nodes = dom_start_tags(data);
    if nodes > DOM_BUDGET_NODES {
        failures.push(format!(
            "{name} DOM 起始标签 {nodes} 超过预算 {DOM_BUDGET_NODES}（FR-618／ADR-041）"
        ));
    }
    failures
}

fn check_css(name: &str, data: &[u8]) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    let size = gzip_size(data)?;
    if size > CSS_BUDGET_BYTES {
        failures.push(format!(
            "{name} gzip {size} 字节超过预算 {CSS_BUDGET_BYTES}（FR-618）"
        ));
    }
    if contains(&data.to_ascii_lowercase(), b"@font-face") {
        failures.push(format!("{name} 含 @font-face：禁止第三方字体（FR-618）"));
    }
    Ok(failures)
}

fn selftest() -> i32 {
    let mut ok = dom_start_tags(b"<div><span></span></div>") == 2;
    ok = ok && dom_start_tags(b"<!-- <div> --><!DOCTYPE html>") == 0;
    ok = ok && dom_start_tags(&"<li>".repeat(DOM_BUDGET_NODES + 1).into_bytes()) > DOM_BUDGET_NODES;
    ok = ok && dom_start_tags(b"<div>") <= DOM_BUDGET_NODES;
    ok = ok && check_js("fake.js", b"el.innerHTML = x;").is_ok_and(|items| !items.is_empty());
    ok = ok
        && check_js("fake.js", b"el.insertAdjacentHTML('beforeend', x);")
            .is_ok_and(|items| !items.is_empty());
    ok = ok && check_js("fake.js", b"el.textContent = x;").is_ok_and(|items| items.is_empty());
    ok = ok && check_html("fake.html", b"<p>ok</p>").is_empty();
    if !ok {
        println!("FAIL: selftest 未通过");
        return 1;
    }
    println!("selftest ok：DOM 计数与注入禁令可判定违规");
    0
}

/// 门禁入口：违规退出 1；目录缺失或 IO 错误返回错误文本（调用方以 2 处理）。
///
/// # Errors
///
/// 前端目录缺失、文件读取或 gzip 失败时返回错误文本。
pub(crate) fn gate_frontend_budget(root: &Path, run_selftest: bool) -> Result<i32, String> {
    if run_selftest {
        return Ok(selftest());
    }
    let frontend = root.join("crates/whcode-web/frontend");
    if !frontend.is_dir() {
        return Err(format!("前端目录不存在：{}", frontend.display()));
    }
    let mut failures = Vec::new();
    let mut sizes: Vec<(&str, usize)> = Vec::new();
    for name in JS_FILES
        .iter()
        .chain(HTML_FILES.iter())
        .chain(std::iter::once(&"styles.css"))
    {
        let path: PathBuf = frontend.join(name);
        if !path.is_file() {
            failures.push(format!("缺少 {name}"));
            continue;
        }
        let data = std::fs::read(&path).map_err(|err| format!("{name}: {err}"))?;
        if name.ends_with(".js") {
            failures.extend(check_js(name, &data)?);
            sizes.push((name, gzip_size(&data)?));
        } else if name.ends_with(".html") {
            failures.extend(check_html(name, &data));
        } else if name.ends_with(".css") {
            failures.extend(check_css(name, &data)?);
            sizes.push((name, gzip_size(&data)?));
        }
    }
    for runtime in RUNTIME_JS {
        let path = frontend.join(runtime);
        if !path.is_file() {
            continue;
        }
        let lowered = std::fs::read(&path)
            .map_err(|err| format!("{runtime}: {err}"))?
            .to_ascii_lowercase();
        for marker in [b"getcontext(".as_slice(), b"probegpu("] {
            if contains(&lowered, marker) {
                failures.push(format!(
                    "{runtime} 含 {}：运行时路径不得创建/探测 GPU 上下文（NFR-212）",
                    String::from_utf8_lossy(marker)
                ));
            }
        }
    }
    for banned in ["package.json", "node_modules"] {
        if frontend.join(banned).exists() {
            failures.push(format!("前端目录含 {banned}：违反 ADR-014 无 node 构建链"));
        }
    }
    if !failures.is_empty() {
        for failure in &failures {
            println!("FAIL: {failure}");
        }
        return Ok(1);
    }
    let pages: Vec<(&str, usize)> = HTML_FILES
        .iter()
        .map(|name| {
            std::fs::read(frontend.join(name))
                .map(|data| (*name, dom_start_tags(&data)))
                .map_err(|err| format!("{name}: {err}"))
        })
        .collect::<Result<_, _>>()?;
    let size_of = |name: &str| {
        sizes
            .iter()
            .find(|(file, _)| *file == name)
            .map_or(0, |(_, size)| *size)
    };
    println!(
        "前端基线通过：JS gzip app {} B / settings {} B / chat {} B（各 ≤ {JS_BUDGET_BYTES}）/ CSS gzip {} B（≤ {CSS_BUDGET_BYTES}）/ DOM 起始标签 index {} · settings {} · chat {}（各 ≤ {DOM_BUDGET_NODES}），无违例",
        size_of("app.js"),
        size_of("settings.js"),
        size_of("chat.js"),
        size_of("styles.css"),
        pages[0].1,
        pages[1].1,
        pages[2].1
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dom_start_tags_ignores_comments_and_doctype() {
        assert_eq!(dom_start_tags(b"<div><span></span></div>"), 2);
        assert_eq!(dom_start_tags(b"<!-- <div> --><!DOCTYPE html>"), 0);
        assert_eq!(dom_start_tags(b"<p class='x'>a</p>"), 1);
    }

    #[test]
    fn injection_markers_fail_but_text_content_passes() {
        let failures = check_js("fake.js", b"el.innerHTML = x;").expect("gzip");
        assert!(failures.iter().any(|item| item.contains("innerhtml")));
        assert!(
            check_js("fake.js", b"el.textContent = x;")
                .expect("gzip")
                .is_empty()
        );
    }

    #[test]
    fn html_video_marker_fails() {
        assert!(!check_html("fake.html", b"<video autoplay>").is_empty());
        assert!(check_html("fake.html", b"<p>ok</p>").is_empty());
    }
}
