//! 移动端真浏览器检查（T457／FR-618；迁移自 `.github/scripts/web-ui-check.py` 的移动面，
//! 2026-12-15 决策 10）。
//!
//! 用系统 Chrome 以 CDP（chromiumoxide）对 Web 前端做视口仿真与布局断言：
//!
//! - 三个视口（390×844、360×800、768×1024）逐页导航 `/` 与 `/chat.html`；
//! - 断言无水平溢出（`documentElement.scrollWidth <= innerWidth`）；
//! - 断言可见交互控件（button／input／select／textarea）命中区 ≥44px（WCAG 2.5.8）；
//! - 每视口落一张 PNG 截图与一份 JSON 报告（`artifacts/`）。
//!
//! 与 `web-smoke` 分离：本检查用 `--tls off` 的明文回环（布局测试不涉 TLS 语义；TLS 语义由
//! `web-smoke` 覆盖）；浏览器进程是测试资产，不参与产品运行期（零 Node／Python）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use super::web_cdp_common;

/// 视口清单（宽、高、名称）。
const VIEWPORTS: [(u32, u32, &str); 3] = [
    (390, 844, "iphone-12"),
    (360, 800, "android-small"),
    (768, 1024, "tablet"),
];

/// 待检查页面（相对 serve 根）。
const PAGES: [(&str, &str); 2] = [("/", "index"), ("/chat.html", "chat")];

/// `web-mobile-check` 子命令入口。
///
/// # Errors
///
/// serve 启动失败、Chrome 缺失、视口断言失败或报告写出失败时返回错误文本。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut exe = root.join("target/debug/whcode.exe");
    let mut out_dir = root.join("artifacts");
    let mut chrome: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--exe" => {
                index += 1;
                exe = PathBuf::from(args.get(index).ok_or("--exe 需要路径参数")?);
            }
            "--out" => {
                index += 1;
                out_dir = PathBuf::from(args.get(index).ok_or("--out 需要目录参数")?);
            }
            "--chrome" => {
                index += 1;
                chrome = args.get(index).cloned();
            }
            other => return Err(format!("未知参数：{other}（可用 --exe/--out/--chrome）")),
        }
        index += 1;
    }
    if !exe.is_file() {
        return Err(format!(
            "未找到 whcode.exe：{}（先 cargo build -p whcode-bin）",
            exe.display()
        ));
    }
    let chrome = chrome
        .or_else(|| std::env::var("CHROME").ok())
        .unwrap_or_else(|| "C:/Program Files/Google/Chrome/Application/chrome.exe".to_string());
    if !Path::new(&chrome).is_file() {
        return Err(format!(
            "未找到 Chrome：{chrome}（用 --chrome 指定或安装 Chrome）"
        ));
    }

    let serve = web_cdp_common::ServeGuard::start(&exe)?;
    serve.wait_ready(Duration::from_secs(20))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("创建 tokio 运行时失败：{err}"))?;
    let report = rt.block_on(async { check_viewports(&chrome, serve.base(), &out_dir).await })?;

    let (report, failures) = report;
    let stamp = web_cdp_common::unique_suffix();
    let json_path = out_dir.join(format!("web-mobile-{stamp}.json"));
    if let Some(parent) = json_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建报告目录失败：{err}"))?;
    }
    std::fs::write(
        &json_path,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    )
    .map_err(|err| format!("写出报告失败：{err}"))?;
    println!(
        "移动端检查：{} 视口 × {} 页，失败 {} 项；报告 {}",
        VIEWPORTS.len(),
        PAGES.len(),
        failures,
        json_path.display()
    );
    if failures > 0 { Ok(1) } else { Ok(0) }
}

/// 在浏览器里逐视口逐页断言布局；返回报告与失败计数。
async fn check_viewports(
    chrome: &str,
    base: &str,
    out_dir: &Path,
) -> Result<(serde_json::Value, usize), String> {
    use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;

    let (mut browser, driver) = web_cdp_common::launch_browser(Some(Path::new(chrome))).await?;

    let mut entries = Vec::new();
    let mut failures = 0usize;
    for (width, height, name) in VIEWPORTS {
        let page = browser
            .new_page("about:blank")
            .await
            .map_err(|err| format!("新建页面失败：{err}"))?;
        page.execute(SetDeviceMetricsOverrideParams::new(
            i64::from(width),
            i64::from(height),
            0.0,
            true,
        ))
        .await
        .map_err(|err| format!("设置视口 {width}x{height} 失败：{err}"))?;
        for (path, page_name) in PAGES {
            let url = format!("{base}{path}");
            if let Err(err) = page.goto(url.clone()).await {
                failures += 1;
                entries
                    .push(json!({"viewport": name, "page": page_name, "error": err.to_string()}));
                continue;
            }
            tokio::time::sleep(Duration::from_millis(700)).await;
            let metrics = web_cdp_common::eval(&page, METRICS_JS).await?;
            let overflow = metrics["overflow"].as_i64().unwrap_or(999);
            let small = metrics["smallCount"].as_u64().unwrap_or(u64::MAX);
            if overflow > 0 || small > 0 {
                failures += 1;
                let shot = out_dir.join(format!(
                    "web-mobile-{name}-{page_name}-{}.png",
                    web_cdp_common::unique_suffix()
                ));
                let screenshot = web_cdp_common::save_screenshot(&page, &shot).await;
                entries.push(json!({
                    "viewport": name, "page": page_name, "url": url,
                    "overflow": overflow, "smallCount": small,
                    "small": metrics["small"],
                    "screenshot": screenshot.is_ok().then(|| shot.display().to_string()),
                }));
            } else {
                entries.push(json!({"viewport": name, "page": page_name, "url": url, "overflow": overflow, "smallCount": 0}));
            }
        }
    }
    let _ = browser.close().await;
    let _ = driver.await;

    Ok((
        json!({"viewports": VIEWPORTS.iter().map(|(_, _, n)| json!({"name": n})).collect::<Vec<_>>(), "results": entries}),
        failures,
    ))
}

/// 布局度量表达式：返回 JSON 字符串（溢出量、命中区过小的控件清单）。
const METRICS_JS: &str = "(() => { \
  const de = document.documentElement; \
  const overflow = de.scrollWidth - window.innerWidth; \
  const els = [...document.querySelectorAll('button, input, select, textarea, a[role=\"button\"]')]; \
  const hit = (el) => { \
    if (el.matches('input[type=\"checkbox\"], input[type=\"radio\"]')) { \
      const label = el.closest('label'); \
      if (label) return label; \
    } \
    return el; \
  }; \
  const visible = els.map(hit).filter((el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0; }); \
  const small = [...new Set(visible)].filter((el) => { const r = el.getBoundingClientRect(); return r.height < 44 || r.width < 44; }) \
    .map((el) => ({ tag: el.tagName, cls: String(el.className || '').slice(0, 60), w: Math.round(el.getBoundingClientRect().width), h: Math.round(el.getBoundingClientRect().height) })); \
  return JSON.stringify({ overflow, count: visible.length, smallCount: small.length, small: small.slice(0, 12) }); \
})()";
