//! Code Scanning 零 open 告警门禁（T457／FR-828；等价 `.github/scripts/check-code-scanning.py`）。
//!
//! 事实源是 GitHub REST API；`gh api` 只作已登录凭据与 HTTP 传输的适配层（本 crate
//! 不引入网络依赖）。结论口径与 Python 版一致：
//! - 0 条 open：退出 0；
//! - 存在 open：逐条打印编号／规则／严重级／位置，退出 1；
//! - 查询被阻塞（gh 缺失、未登录、网络失败）：打印 `BLOCKED:` 与原因，退出 2。
//!
//! 不 dismiss、不关闭告警：消除只能由修复代码后 CodeQL 重新分析产生（AGENTS §5.2）。

use std::path::Path;
use std::process::Command;

use super::json::{self, Json};

/// 单页告警数（GitHub 上限）；分页最多 10 页（≤1000 条），超出视为阻塞而不是静默截断。
const PAGE_SIZE: usize = 100;
/// 分页上限。
const MAX_PAGES: usize = 10;

/// 解析仓库坐标：`--repo` → `GITHUB_REPOSITORY` → `git remote get-url origin`。
pub(crate) fn resolve_repo(root: &Path, explicit: Option<&str>) -> Result<String, String> {
    if let Some(repo) = explicit.map(str::trim).filter(|repo| !repo.is_empty()) {
        return validate_repo(repo);
    }
    if let Ok(repo) = std::env::var("GITHUB_REPOSITORY")
        && !repo.trim().is_empty()
    {
        return validate_repo(repo.trim());
    }
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(root)
        .output()
        .map_err(|err| format!("BLOCKED: 无法执行 git remote：{err}"))?;
    if !output.status.success() {
        return Err("BLOCKED: 无法从 git remote 确定仓库".to_string());
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    parse_repo_from_url(&url)
        .ok_or_else(|| "BLOCKED: 无法从 origin URL 解析 owner/repo".to_string())
}

fn validate_repo(repo: &str) -> Result<String, String> {
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() == 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && !part.contains(|c: char| c.is_whitespace()))
    {
        Ok(repo.to_string())
    } else {
        Err(format!("BLOCKED: 仓库坐标非法：{repo}"))
    }
}

/// 从 GitHub URL 解析 `owner/repo`（https、ssh 与带 .git 后缀均支持）。
#[must_use]
pub(crate) fn parse_repo_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches(".git");
    let (_, tail) = trimmed.split_once("github.com").and_then(|(_, tail)| {
        let tail = tail.strip_prefix('/').or_else(|| tail.strip_prefix(':'))?;
        Some(("", tail))
    })?;
    let parts: Vec<&str> = tail.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() >= 2 {
        Some(format!("{}/{}", parts[0], parts[1]))
    } else {
        None
    }
}

/// 一条 open 告警的最小展示字段（不含任何敏感值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlertSummary {
    pub(crate) number: u64,
    pub(crate) rule: String,
    pub(crate) severity: String,
    pub(crate) path: String,
    pub(crate) line: u64,
}

/// 从 API JSON 数组提取告警摘要（缺字段用显式占位，不伪造）。
#[must_use]
pub(crate) fn summarize(alerts: &[Json]) -> Vec<AlertSummary> {
    alerts
        .iter()
        .map(|alert| {
            let rule = alert
                .get("rule")
                .and_then(|rule| rule.get("id"))
                .and_then(Json::as_str)
                .unwrap_or("-");
            let severity = alert
                .get("rule")
                .and_then(|rule| rule.get("security_severity_level"))
                .and_then(Json::as_str)
                .unwrap_or("-");
            let location = alert
                .get("most_recent_instance")
                .and_then(|instance| instance.get("location"));
            let path = location
                .and_then(|location| location.get("path"))
                .and_then(Json::as_str)
                .unwrap_or("-");
            let line = location
                .and_then(|location| location.get("start_line"))
                .and_then(Json::as_u64)
                .unwrap_or(0);
            AlertSummary {
                number: alert.get("number").and_then(Json::as_u64).unwrap_or(0),
                rule: rule.to_string(),
                severity: severity.to_string(),
                path: path.to_string(),
                line,
            }
        })
        .collect()
}

/// 拉取 open 告警（分页）；任何失败返回 `BLOCKED:` 文案。
fn fetch_open_alerts(repo: &str) -> Result<Vec<Json>, String> {
    let mut all: Vec<Json> = Vec::new();
    for page in 1..=MAX_PAGES {
        let path = format!(
            "/repos/{repo}/code-scanning/alerts?state=open&per_page={PAGE_SIZE}&page={page}"
        );
        let output = Command::new("gh")
            .args(["api", "-H", "Accept: application/vnd.github+json", &path])
            .output()
            .map_err(|err| format!("BLOCKED: 无法执行 gh api：{err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let first = stderr.lines().next().unwrap_or("未知错误");
            return Err(format!("BLOCKED: gh api 失败：{first}"));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let parsed =
            json::parse(&text).map_err(|err| format!("BLOCKED: 告警 JSON 解析失败：{err}"))?;
        let Json::Array(items) = parsed else {
            return Err("BLOCKED: 告警响应不是数组".to_string());
        };
        let received = items.len();
        all.extend(items);
        if received < PAGE_SIZE {
            return Ok(all);
        }
    }
    Err(format!(
        "BLOCKED: open 告警超过 {} 条（分页上限），拒绝在不完整数据上给结论",
        PAGE_SIZE * MAX_PAGES
    ))
}

/// 门禁入口：返回进程退出码（0 通过、1 有 open 告警、2 阻塞）。
///
/// # Errors
///
/// 仓库坐标无法确定或输出格式化失败时返回错误文本（调用方以退出码 2 处理）。
pub(crate) fn gate_code_scanning(root: &Path, repo_arg: Option<&str>) -> Result<i32, String> {
    let repo = resolve_repo(root, repo_arg)?;
    let alerts = match fetch_open_alerts(&repo) {
        Ok(alerts) => alerts,
        Err(reason) => {
            println!("{reason}");
            return Ok(2);
        }
    };
    if alerts.is_empty() {
        println!("Code Scanning：0 条 open 告警（{repo}）");
        return Ok(0);
    }
    for alert in summarize(&alerts) {
        println!(
            "#{} {} [{}] {}:{}",
            alert.number, alert.rule, alert.severity, alert.path, alert.line
        );
    }
    println!("Code Scanning：{} 条 open 告警（{repo}）", alerts.len());
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_urls_parse_for_https_and_ssh() {
        assert_eq!(
            parse_repo_from_url("https://github.com/FreeBSD-Ask/whcode.git").as_deref(),
            Some("FreeBSD-Ask/whcode")
        );
        assert_eq!(
            parse_repo_from_url("git@github.com:FreeBSD-Ask/whcode.git").as_deref(),
            Some("FreeBSD-Ask/whcode")
        );
        assert_eq!(
            parse_repo_from_url("https://example.com/x/y").as_deref(),
            None
        );
        assert!(validate_repo("a/b").is_ok());
        assert!(validate_repo("a").is_err());
        assert!(validate_repo("a/b/c").is_err());
    }

    #[test]
    fn alert_summary_extracts_display_fields() {
        let parsed = json::parse(
            r#"[{"number":7,"rule":{"id":"rust/path-injection","security_severity_level":"high"},"most_recent_instance":{"location":{"path":"crates/a.rs","start_line":12}}}]"#,
        )
        .expect("JSON");
        let Json::Array(items) = parsed else {
            panic!("数组");
        };
        let summary = summarize(&items);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].number, 7);
        assert_eq!(summary[0].rule, "rust/path-injection");
        assert_eq!(summary[0].severity, "high");
        assert_eq!(summary[0].path, "crates/a.rs");
        assert_eq!(summary[0].line, 12);
        // 缺字段显式占位，不伪造 0 行号掩盖缺失。
        let missing = json::parse(r#"[{"number":1}]"#).expect("JSON");
        let Json::Array(items) = missing else {
            panic!("数组");
        };
        let summary = summarize(&items);
        assert_eq!(summary[0].rule, "-");
        assert_eq!(summary[0].line, 0);
    }
}
