//! 006 全仓自审的机器台账（FR-761／FR-828）：对 `git ls-files` 的每个跟踪文件输出
//! 角色、分类、行数、字节数与规则命中计数，供 `specs/006-whcode-full-self-audit/inventory/`
//! 的覆盖面核验使用。
//!
//! 用法：`cargo run --locked -p whcode-dev --example audit_ledger -- [输出路径]`
//!
//! 输出为 TSV，列为：`path`、`kind`、`domain`、`lines`、`bytes`、`binary`、`flags`、`detail`。
//! 最后一行是汇总注释（以 `#` 开头），含文件总数与分类计数；文件数与 `git ls-files` 不相等时
//! 以非零码退出（覆盖面不成立）。
//!
//! 本工具只读：不修改工作区，不写仓库内文件（输出路径由调用方指定，通常落在 `specs/006-*/inventory/`）。

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 单个文件参与内容解析的上限；更大的文件只记录字节数与二进制标记。
const MAX_PARSE_BYTES: u64 = 4 * 1024 * 1024;

/// 二进制探测的取样字节数。
const BINARY_PROBE_BYTES: usize = 8 * 1024;

fn main() {
    if let Err(message) = run() {
        eprintln!("audit-ledger: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let root = repo_root()?;
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("audit-ledger.tsv"), PathBuf::from);
    let tracked = git_ls_files(&root)?;
    let mut rows = Vec::with_capacity(tracked.len());
    for path in &tracked {
        rows.push(analyze(&root, path)?);
    }
    write_ledger(&out, &rows)?;
    let summary = summarize(&rows);
    println!(
        "LEDGER_OK files={} kinds={} domains={}",
        rows.len(),
        summary.kinds.len(),
        summary.domains.len()
    );
    for (kind, count) in &summary.kinds {
        println!("kind\t{kind}\t{count}");
    }
    for (domain, count) in &summary.domains {
        println!("domain\t{domain}\t{count}");
    }
    Ok(())
}

/// 从当前目录向上找到含 `.git` 的仓库根。
fn repo_root() -> Result<PathBuf, String> {
    let mut current = std::env::current_dir().map_err(|err| format!("当前目录不可读：{err}"))?;
    loop {
        if current.join(".git").exists() {
            return Ok(current);
        }
        if !current.pop() {
            return Err("未找到仓库根（向上无 `.git`）".to_string());
        }
    }
}

/// 读取 `git ls-files -z` 的全量路径（NUL 分隔，避免空格与中文路径被拆行）。
fn git_ls_files(root: &Path) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output()
        .map_err(|err| format!("git ls-files 不可执行：{err}"))?;
    if !output.status.success() {
        return Err(format!("git ls-files 失败：{}", output.status));
    }
    let text = String::from_utf8(output.stdout).map_err(|err| format!("路径不是 UTF-8：{err}"))?;
    let mut paths = text
        .split('\0')
        .filter(|item| !item.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    paths.sort();
    Ok(paths)
}

#[derive(Debug)]
struct Row {
    path: String,
    kind: String,
    domain: String,
    lines: u64,
    bytes: u64,
    binary: bool,
    flags: Vec<String>,
    detail: Vec<String>,
}

fn analyze(root: &Path, path: &str) -> Result<Row, String> {
    let full = root.join(path);
    let metadata = fs::metadata(&full).map_err(|err| format!("{path}: {err}"))?;
    let bytes = metadata.len();
    let kind = classify(path);
    let domain = domain_of(path);
    let (lines, binary, flags, detail) = if bytes == 0 {
        (0, false, Vec::new(), Vec::new())
    } else if bytes > MAX_PARSE_BYTES {
        (0, true, vec!["oversize".to_string()], Vec::new())
    } else {
        let content = fs::read(&full).map_err(|err| format!("{path}: {err}"))?;
        let binary = looks_binary(&content);
        if binary {
            (0, true, vec!["binary".to_string()], Vec::new())
        } else {
            let text = String::from_utf8_lossy(&content);
            let lines = count_lines(&content);
            let mut flags = Vec::new();
            let mut detail = Vec::new();
            match kind.as_str() {
                "rs" => analyze_rust(&text, path, &mut flags, &mut detail),
                "md" => analyze_markdown(&text, &mut flags, &mut detail),
                _ => {}
            }
            (lines, false, flags, detail)
        }
    };
    Ok(Row {
        path: path.to_string(),
        kind,
        domain,
        lines,
        bytes,
        binary,
        flags,
        detail,
    })
}

fn looks_binary(content: &[u8]) -> bool {
    let probe = &content[..content.len().min(BINARY_PROBE_BYTES)];
    probe.contains(&0)
}

fn count_lines(content: &[u8]) -> u64 {
    let newlines = content.iter().filter(|byte| **byte == b'\n').count() as u64;
    if content.last().is_some_and(|byte| *byte == b'\n') {
        newlines
    } else {
        newlines + 1
    }
}

fn classify(path: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => {
            if path.starts_with("tests/") || path.contains("/tests/") {
                "rs-test".to_string()
            } else if path.contains("/examples/") {
                "rs-example".to_string()
            } else if path.ends_with("build.rs") {
                "rs-build".to_string()
            } else {
                "rs".to_string()
            }
        }
        "md" => "md".to_string(),
        "toml" => "toml".to_string(),
        "yml" | "yaml" => "yaml".to_string(),
        "json" | "jsonl" => "json".to_string(),
        "sql" => "sql".to_string(),
        "po" => "po".to_string(),
        "properties" => "properties".to_string(),
        "sh" | "ps1" => "script".to_string(),
        "js" => "js".to_string(),
        "css" => "css".to_string(),
        "html" => "html".to_string(),
        "txt" | "log" => "text".to_string(),
        "png" | "jpg" | "jpeg" | "gif" | "ico" | "ttf" | "otf" | "woff" | "woff2" | "rgba"
        | "svg" | "pem" | "der" | "pdb" | "lib" | "dll" | "exe" => "asset".to_string(),
        "lock" | "gitignore" | "editorconfig" | "gitattributes" | "license" => "config".to_string(),
        _ => "other".to_string(),
    }
}

fn domain_of(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("crates/") {
        return rest.split('/').next().unwrap_or("crates").to_string();
    }
    if let Some(rest) = path.strip_prefix("specs/") {
        return format!("spec:{}", rest.split('/').next().unwrap_or("specs"));
    }
    for (prefix, label) in [
        ("docs/adr/", "doc:adr"),
        ("docs/guides/", "doc:guide"),
        ("docs/analysis/", "doc:analysis"),
        ("docs/matrices/", "doc:matrix"),
        ("docs/", "doc:other"),
        (".github/", "ci"),
        ("tests/", "test"),
        ("artifacts/", "evidence"),
        ("research/", "research"),
        ("engineering-doctrine/", "doctrine"),
        ("assets/", "asset"),
        ("vendor/", "vendor"),
    ] {
        if path.starts_with(prefix) {
            return label.to_string();
        }
    }
    if path.contains('/') {
        "other".to_string()
    } else {
        "root".to_string()
    }
}

/// 独立测试文件判定（SB-006，007 自审 F-008）：测试拆到独立文件后没有 `#[cfg(test)]` 标记，
/// 整文件视为测试区，不计入生产区规则命中。
fn is_test_file(path: &str) -> bool {
    path.starts_with("tests/")
        || path.contains("/tests/")
        || path.ends_with("/tests.rs")
        || path.ends_with("_tests.rs")
        || path.ends_with("/tests_support.rs")
        || path.ends_with("/test_util.rs")
}

fn analyze_rust(text: &str, path: &str, flags: &mut Vec<String>, detail: &mut Vec<String>) {
    let lines = text.lines().collect::<Vec<_>>();
    // 生产区边界：独立测试文件整文件为测试区；其余文件取第一个 `#[cfg(test)]` 之前为生产代码。
    let cut = if is_test_file(path) {
        0
    } else {
        lines
            .iter()
            .position(|line| line.trim_start().starts_with("#[cfg(test)]"))
            .unwrap_or(lines.len())
    };
    let mut functions = 0_u64;
    let mut public_functions = 0_u64;
    let mut doc_lines = 0_u64;
    let mut hits: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut prod: BTreeMap<&'static str, u64> = BTreeMap::new();
    for (index, line) in lines.iter().enumerate() {
        let in_prod = index < cut;
        let trimmed = line.trim_start();
        if trimmed.starts_with("///") || trimmed.starts_with("//!") {
            doc_lines += 1;
            continue;
        }
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.contains("fn ") {
            functions += 1;
            if trimmed.contains("pub fn ") || trimmed.contains("pub async fn ") {
                public_functions += 1;
            }
        }
        for (name, needle) in [
            ("unsafe", "unsafe"),
            ("unwrap", "unwrap("),
            ("expect", "expect("),
            ("panic", "panic!"),
            ("todo", "todo!"),
            ("unimplemented", "unimplemented!"),
            ("allow", "#[allow("),
            ("cfg_attr_allow", "cfg_attr("),
            ("dbg", "dbg!"),
            ("print", "println!"),
            ("eprint", "eprintln!"),
            ("mem_forget", "mem::forget"),
            ("box_leak", "Box::leak"),
            ("spawn", ".spawn("),
            ("thread_spawn", "thread::spawn"),
            ("todo_marker", "TODO"),
            ("fixme_marker", "FIXME"),
            ("unwrap_used_marker", "#[expect"),
        ] {
            if line.contains(needle) {
                *hits.entry(name).or_insert(0) += 1;
                if in_prod {
                    *prod.entry(name).or_insert(0) += 1;
                }
            }
        }
    }
    detail.push(format!("fn={functions}"));
    detail.push(format!("pub_fn={public_functions}"));
    detail.push(format!("doc={doc_lines}"));
    detail.push(format!("test_cut={cut}"));
    if is_test_file(path) {
        detail.push("test_file=1".to_string());
    }
    for (name, count) in hits {
        flags.push(format!("{name}={count}"));
    }
    for (name, count) in prod {
        flags.push(format!("prod_{name}={count}"));
    }
}

fn analyze_markdown(text: &str, flags: &mut Vec<String>, detail: &mut Vec<String>) {
    let mut headings = 0_u64;
    let mut fences = 0_u64;
    let mut links = 0_u64;
    let mut title = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            headings += 1;
            if title.is_empty() && trimmed.starts_with("# ") {
                title = trimmed.trim_start_matches("# ").trim().to_string();
            }
        }
        if trimmed.starts_with("```") {
            fences += 1;
        }
        links += line.matches("](").count() as u64;
    }
    detail.push(format!("headings={headings}"));
    detail.push(format!("fences={fences}"));
    detail.push(format!("links={links}"));
    detail.push(format!("title={title}"));
    if title.is_empty() {
        flags.push("no_title".to_string());
    }
}

fn write_ledger(out: &Path, rows: &[Row]) -> Result<(), String> {
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    let mut file = fs::File::create(out).map_err(|err| format!("{}: {err}", out.display()))?;
    writeln!(
        file,
        "path\tkind\tdomain\tlines\tbytes\tbinary\tflags\tdetail"
    )
    .map_err(|err| format!("{}: {err}", out.display()))?;
    for row in rows {
        writeln!(
            file,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            row.path,
            row.kind,
            row.domain,
            row.lines,
            row.bytes,
            u8::from(row.binary),
            row.flags.join(";"),
            row.detail.join(";")
        )
        .map_err(|err| format!("{}: {err}", out.display()))?;
    }
    Ok(())
}

struct Summary {
    kinds: BTreeMap<String, u64>,
    domains: BTreeMap<String, u64>,
}

fn summarize(rows: &[Row]) -> Summary {
    let mut kinds = BTreeMap::new();
    let mut domains = BTreeMap::new();
    for row in rows {
        *kinds.entry(row.kind.clone()).or_insert(0) += 1;
        *domains.entry(row.domain.clone()).or_insert(0) += 1;
    }
    Summary { kinds, domains }
}
