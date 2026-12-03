//! `check-actions` 门禁：CI action 必须固定 40 位 commit SHA，并与版本清单一致。
//!
//! 等价目标：`.github/scripts/check-actions.py`（T457 迁移，含离线、`--online`、`--update`）。
//! 事实源是 GitHub REST API；`gh api` 只作已登录凭据与 HTTP 传输的适配层（本 crate 不引入
//! 网络依赖）。判定口径与 Python 版一致：
//! - 离线：workflow `uses:` 必须是 40 位 commit SHA，且与清单 SHA、版本注释一致；
//! - `--online`：离线判定 + 逐 action 复核上游最新（`releases/latest`，非语义化 tag 或 404
//!   时退回 `tags?per_page=100` 取最高语义化 tag），与清单版本／SHA 不一致即失败；
//! - `--update`：按 workflow 引用到的 action 刷新清单（版本、SHA、复核日期），并提示同步
//!   工作流引用；联网失败必须显式失败，不以 0 或空值冒充。

use std::collections::BTreeMap;
use std::path::Path;

use super::json::{self, Json};

const FLOATING_REFS: [&str; 3] = ["main", "master", "HEAD"];

struct Usage {
    reference: String,
    comment: Option<String>,
    workflow: String,
}

fn parse_uses(line: &str) -> Option<(String, String, Option<String>)> {
    let (_, rest) = line.split_once("uses:")?;
    let rest = rest.trim();
    let token = rest.split_whitespace().next()?;
    let (path, reference) = token.split_once('@')?;
    let mut segments = path.split('/');
    let owner = segments.next()?;
    let repo = segments.next()?;
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    let comment = rest
        .split_once('#')
        .and_then(|(_, comment)| comment.split_whitespace().next().map(str::to_string));
    Some((format!("{owner}/{repo}"), reference.to_string(), comment))
}

fn workflow_refs(root: &Path) -> Result<BTreeMap<String, Vec<Usage>>, String> {
    let directory = root.join(".github/workflows");
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .map_err(|err| format!("读取 {} 失败：{err}", directory.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yml"))
        .collect();
    paths.sort();
    let mut refs: BTreeMap<String, Vec<Usage>> = BTreeMap::new();
    for path in paths {
        let workflow = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        let text = std::fs::read_to_string(&path).map_err(|err| format!("{workflow}: {err}"))?;
        for line in text.lines() {
            if let Some((repo, reference, comment)) = parse_uses(line) {
                refs.entry(repo).or_default().push(Usage {
                    reference,
                    comment,
                    workflow: workflow.clone(),
                });
            }
        }
    }
    Ok(refs)
}

fn is_sha(reference: &str) -> bool {
    reference.len() == 40
        && reference
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
}

type Pinned = BTreeMap<String, (String, String)>;

fn load_manifest(root: &Path) -> Result<(Pinned, String), String> {
    let path = root.join(".github/scripts/action-versions.json");
    let text =
        std::fs::read_to_string(&path).map_err(|err| format!("action-versions.json: {err}"))?;
    let value = json::parse(&text)?;
    let checked_at = value
        .get("checked_at")
        .and_then(Json::as_str)
        .unwrap_or("unknown")
        .to_string();
    let actions = value
        .get("actions")
        .and_then(Json::as_object)
        .ok_or_else(|| "action-versions.json 缺少 actions 对象".to_string())?;
    let mut pinned = BTreeMap::new();
    for (repo, entry) in actions {
        let version = entry
            .get("version")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("{repo} 缺少 version"))?
            .to_string();
        let sha = entry
            .get("sha")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("{repo} 缺少 sha"))?
            .to_string();
        pinned.insert(repo.clone(), (version, sha));
    }
    Ok((pinned, checked_at))
}

fn check_offline(root: &Path) -> Result<(Vec<String>, String), String> {
    let (pinned, checked_at) = load_manifest(root)?;
    let refs = workflow_refs(root)?;
    let mut problems = Vec::new();
    if refs.is_empty() {
        problems.push(".github/workflows/ 下没有解析到任何 uses 引用".to_string());
    }
    for (repo, usages) in &refs {
        let Some((expected_version, expected_sha)) = pinned.get(repo) else {
            problems.push(format!(
                "{repo} 未登记在 .github/scripts/action-versions.json"
            ));
            continue;
        };
        for usage in usages {
            let location = format!("{}: {repo}@{}", usage.workflow, usage.reference);
            if FLOATING_REFS.contains(&usage.reference.as_str()) || !is_sha(&usage.reference) {
                problems.push(format!("{location} 不是固定 commit SHA（禁止 tag／分支）"));
                continue;
            }
            if &usage.reference != expected_sha {
                problems.push(format!(
                    "{location} 与清单 SHA 不一致（清单 {expected_version} {expected_sha}）"
                ));
            }
            match usage.comment.as_deref() {
                None => problems.push(format!(
                    "{location} 缺少版本注释（应写 `# {expected_version}`）"
                )),
                Some(comment) if comment != expected_version => problems.push(format!(
                    "{location} 注释版本 {comment} 与清单 {expected_version} 不一致"
                )),
                Some(_) => {}
            }
        }
    }
    Ok((problems, checked_at))
}

/// 语义化版本 tag（含前导 v）；`codeql-bundle-vX.Y.Z` 等快照 tag 不算 action 语义版本。
fn is_semver_tag(tag: &str) -> bool {
    let body = tag.strip_prefix('v').unwrap_or(tag);
    if body.is_empty() {
        return false;
    }
    let mut digits_seen = 0;
    for segment in body.split('.') {
        if segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        digits_seen += 1;
    }
    digits_seen >= 1
}

/// 版本比较键：按 tag 中出现的数字段依次比较（与 Python 版 `version_key` 同口径）。
fn version_key(tag: &str) -> Vec<u64> {
    let mut numbers = Vec::new();
    let mut current = String::new();
    for character in tag.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            numbers.push(current.parse::<u64>().unwrap_or(0));
            current.clear();
        }
    }
    if !current.is_empty() {
        numbers.push(current.parse::<u64>().unwrap_or(0));
    }
    if numbers.is_empty() {
        numbers.push(0);
    }
    numbers
}

enum GhError {
    /// `releases/latest` 返回 404：退回 tag 列表。
    NotFound,
    Failed(String),
}

fn gh_api(path: &str) -> Result<Json, GhError> {
    let output = std::process::Command::new("gh")
        .args(["api", "-H", "Accept: application/vnd.github+json", path])
        .output()
        .map_err(|err| GhError::Failed(format!("无法执行 gh api：{err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr.lines().next().unwrap_or("未知错误").trim();
        let not_found = first.contains("404") || first.contains("Not Found");
        return Err(if not_found {
            GhError::NotFound
        } else {
            GhError::Failed(first.to_string())
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    json::parse(&text).map_err(|err| GhError::Failed(format!("JSON 解析失败：{err}")))
}

/// 上游最新语义化 tag：`releases/latest` 优先；非语义化 tag 或 404 时取 tags 里最高的
/// 语义化版本（tags 按创建时间降序，最新语义化 tag 必在前 100 个内）。
fn latest_tag(repo: &str) -> Result<String, String> {
    match gh_api(&format!("repos/{repo}/releases/latest")) {
        Ok(release) => {
            if let Some(tag) = release.get("tag_name").and_then(Json::as_str)
                && is_semver_tag(tag)
            {
                return Ok(tag.to_string());
            }
        }
        Err(GhError::NotFound) => {}
        Err(GhError::Failed(err)) => return Err(format!("{repo}：{err}")),
    }
    let tags = gh_api(&format!("repos/{repo}/tags?per_page=100")).map_err(|err| match err {
        GhError::NotFound => format!("{repo}：tags 接口返回 404"),
        GhError::Failed(err) => format!("{repo}：{err}"),
    })?;
    let Json::Array(items) = tags else {
        return Err(format!("{repo}：tags 响应不是数组"));
    };
    let mut best: Option<String> = None;
    for item in items {
        let Some(name) = item.get("name").and_then(Json::as_str) else {
            continue;
        };
        if !is_semver_tag(name) {
            continue;
        }
        let better = match &best {
            None => true,
            Some(current) => version_key(name) > version_key(current),
        };
        if better {
            best = Some(name.to_string());
        }
    }
    best.ok_or_else(|| format!("{repo}：没有 release 也没有语义化版本 tag"))
}

fn tag_sha(repo: &str, tag: &str) -> Result<String, String> {
    let commit = gh_api(&format!("repos/{repo}/commits/{tag}")).map_err(|err| match err {
        GhError::NotFound => format!("{repo}@{tag}：commits 接口返回 404"),
        GhError::Failed(err) => format!("{repo}@{tag}：{err}"),
    })?;
    commit
        .get("sha")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{repo}@{tag}：响应缺少 sha"))
}

fn fetch_upstream(repo: &str) -> Result<(String, String), String> {
    let tag = latest_tag(repo)?;
    let sha = tag_sha(repo, &tag)?;
    Ok((tag, sha))
}

/// 上游与清单对比：不一致即产出可归因问题（与 Python 版文案一致）。
fn compare_upstream(pinned: &Pinned, upstream: &BTreeMap<String, (String, String)>) -> Vec<String> {
    let mut problems = Vec::new();
    for (repo, (version, sha)) in pinned {
        let Some((upstream_version, upstream_sha)) = upstream.get(repo) else {
            continue;
        };
        if upstream_version != version || upstream_sha != sha {
            problems.push(format!(
                "{repo} 上游最新为 {upstream_version} {upstream_sha}，清单为 {version} {sha}；请运行 --update 并同步工作流"
            ));
        }
    }
    problems
}

/// UTC 当日（`YYYY-MM-DD`）：只用系统时钟，不引入时间库。
fn utc_today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    civil_from_days(i64::try_from(seconds / 86_400).unwrap_or(0))
}

/// 1970-01-01 起的天数 → `YYYY-MM-DD`（Howard Hinnant 的 `civil_from_days`，含负数归零）。
fn civil_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    // 算法内部以 3 月为年首：1／2 月须补回一年（Hinnant `civil_from_days` 的 `y + (m <= 2)`）。
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn json_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            control if control.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => escaped.push(other),
        }
    }
    escaped
}

/// 清单文本：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形（2 空格缩进、
/// 键按字典序、末尾换行），ASCII 之外的字符原样保留。
fn manifest_text(checked_at: &str, entries: &Pinned) -> String {
    let mut text = String::from("{\n");
    text.push_str(&format!(
        "  \"checked_at\": \"{}\",\n",
        json_escape(checked_at)
    ));
    text.push_str(
        "  \"source\": \"GitHub API releases/latest；无 release 时取最高语义化 tag；SHA 由 commits/{tag} 解析\",\n",
    );
    text.push_str("  \"actions\": {");
    if entries.is_empty() {
        text.push_str("}\n");
    } else {
        text.push('\n');
        for (index, (repo, (version, sha))) in entries.iter().enumerate() {
            text.push_str(&format!("    \"{}\": {{\n", json_escape(repo)));
            text.push_str(&format!(
                "      \"version\": \"{}\",\n",
                json_escape(version)
            ));
            text.push_str(&format!("      \"sha\": \"{}\"\n", json_escape(sha)));
            let comma = if index + 1 == entries.len() { "" } else { "," };
            text.push_str(&format!("    }}{comma}\n"));
        }
        text.push_str("  }\n");
    }
    text.push_str("}\n");
    text
}

fn update_mode(root: &Path) -> Result<i32, String> {
    let refs = workflow_refs(root)?;
    let mut entries: Pinned = BTreeMap::new();
    let mut problems = Vec::new();
    for repo in refs.keys() {
        match fetch_upstream(repo) {
            Ok((version, sha)) => {
                entries.insert(repo.clone(), (version, sha));
            }
            Err(err) => problems.push(format!("{repo} 联网复核失败：{err}")),
        }
    }
    if !problems.is_empty() {
        for problem in &problems {
            println!("FAIL: {problem}");
        }
        return Ok(1);
    }
    let path = root.join(".github/scripts/action-versions.json");
    std::fs::write(&path, manifest_text(&utc_today(), &entries))
        .map_err(|err| format!("{}：{err}", path.display()))?;
    println!("已刷新 .github/scripts/action-versions.json：");
    for (repo, (version, sha)) in &entries {
        println!("  {repo} {version} {sha}");
    }
    println!("请同步修改工作流中的 uses 引用（SHA + 版本注释），然后运行离线门禁。");
    Ok(0)
}

fn online_problems(pinned: &Pinned) -> Vec<String> {
    let mut upstream: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut problems = Vec::new();
    for repo in pinned.keys() {
        match fetch_upstream(repo) {
            Ok(found) => {
                upstream.insert(repo.clone(), found);
            }
            Err(err) => problems.push(format!("{repo} 联网复核失败：{err}")),
        }
    }
    problems.extend(compare_upstream(pinned, &upstream));
    problems
}

pub fn gate_check_actions(root: &Path, online: bool, update: bool) -> Result<i32, String> {
    if update {
        return update_mode(root);
    }
    let (mut problems, checked_at) = check_offline(root)?;
    if online {
        let (pinned, _) = load_manifest(root)?;
        problems.extend(online_problems(&pinned));
    }
    if problems.is_empty() {
        let mode = if online {
            "联网最新版本 + 离线 SHA 比对"
        } else {
            "离线 SHA 比对"
        };
        println!("CI action 版本门禁通过（{mode}；清单复核日期 {checked_at}）");
        Ok(0)
    } else {
        for problem in &problems {
            println!("FAIL: {problem}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("whcode-actions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".github/workflows")).expect("workflows");
        std::fs::create_dir_all(root.join(".github/scripts")).expect("scripts");
        std::fs::write(
            root.join(".github/scripts/action-versions.json"),
            r#"{"checked_at":"2026-12-01","actions":{"o/r":{"version":"v1.2.3","sha":"0123456789abcdef0123456789abcdef01234567"}}}"#,
        )
        .expect("manifest");
        root
    }

    #[test]
    fn valid_pinned_reference_passes() {
        let root = temp_root("ok");
        std::fs::write(
            root.join(".github/workflows/x.yml"),
            "jobs:\n  a:\n    steps:\n      - uses: o/r/sub@0123456789abcdef0123456789abcdef01234567 # v1.2.3\n",
        )
        .expect("workflow");
        let (problems, checked_at) = check_offline(&root).expect("检查");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(checked_at, "2026-12-01");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn floating_reference_fails() {
        let root = temp_root("float");
        std::fs::write(
            root.join(".github/workflows/x.yml"),
            "      - uses: o/r@main # v1.2.3\n",
        )
        .expect("workflow");
        let (problems, _) = check_offline(&root).expect("检查");
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("固定 commit SHA"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn comment_version_mismatch_fails() {
        let root = temp_root("comment");
        std::fs::write(
            root.join(".github/workflows/x.yml"),
            "      - uses: o/r@0123456789abcdef0123456789abcdef01234567 # v9.9.9\n",
        )
        .expect("workflow");
        let (problems, _) = check_offline(&root).expect("检查");
        assert!(problems.iter().any(|problem| problem.contains("注释版本")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_uses_handles_subpath() {
        let (repo, reference, comment) =
            parse_uses("      - uses: owner/repo/sub@abc # v1").expect("解析");
        assert_eq!(repo, "owner/repo");
        assert_eq!(reference, "abc");
        assert_eq!(comment.as_deref(), Some("v1"));
    }

    #[test]
    fn semver_tag_accepts_versions_and_rejects_bundle_snapshots() {
        assert!(is_semver_tag("v7.0.1"));
        assert!(is_semver_tag("7"));
        assert!(is_semver_tag("v1.2"));
        assert!(!is_semver_tag("v"));
        assert!(!is_semver_tag(""));
        assert!(!is_semver_tag("codeql-bundle-v2.25.1"));
        assert!(!is_semver_tag("v1.2.3-rc.1"));
        assert!(!is_semver_tag("main"));
    }

    #[test]
    fn version_key_orders_numerically_not_lexically() {
        assert!(version_key("v7.0.1") > version_key("v6.1.0"));
        assert!(version_key("v1.10.0") > version_key("v1.9.0"));
        assert_eq!(version_key("no-digits"), vec![0]);
        assert_eq!(version_key("codeql-bundle-v2.25.1"), vec![2, 25, 1]);
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), "1970-01-01");
        assert_eq!(civil_from_days(1), "1970-01-02");
        assert_eq!(civil_from_days(365), "1971-01-01");
        // 2026-12-04：距 1970-01-01 20 791 天（本年非闰年）。
        assert_eq!(civil_from_days(20_791), "2026-12-04");
    }

    #[test]
    fn manifest_text_matches_python_json_dump_shape() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "actions/cache".to_string(),
            ("v6.1.0".to_string(), "55cc8345".to_string()),
        );
        entries.insert(
            "actions/checkout".to_string(),
            ("v7.0.1".to_string(), "3d3c42e5".to_string()),
        );
        let text = manifest_text("2026-12-04", &entries);
        assert!(text.starts_with("{\n  \"checked_at\": \"2026-12-04\",\n"));
        assert!(text.contains("\"actions/cache\": {\n      \"version\": \"v6.1.0\","));
        assert!(text.contains("\"actions/checkout\": {\n      \"version\": \"v7.0.1\","));
        assert!(text.ends_with("    }\n  }\n}\n"));
        assert!(!text.contains("\u{feff}"));
    }

    #[test]
    fn compare_upstream_flags_version_and_sha_drift() {
        let mut pinned = BTreeMap::new();
        pinned.insert(
            "actions/checkout".to_string(),
            ("v7.0.1".to_string(), "3d3c42e5".to_string()),
        );
        let mut upstream = BTreeMap::new();
        upstream.insert(
            "actions/checkout".to_string(),
            ("v7.0.1".to_string(), "3d3c42e5".to_string()),
        );
        assert!(compare_upstream(&pinned, &upstream).is_empty());
        upstream.insert(
            "actions/checkout".to_string(),
            ("v8.0.0".to_string(), "abcdef01".to_string()),
        );
        let problems = compare_upstream(&pinned, &upstream);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("上游最新为 v8.0.0"), "{}", problems[0]);
        assert!(problems[0].contains("请运行 --update"), "{}", problems[0]);
    }
}
