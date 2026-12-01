//! `check-actions` 离线门禁：CI action 必须固定 40 位 commit SHA，并与版本清单一致。
//!
//! 等价目标：`.github/scripts/check-actions.py` 的离线模式。`--online`／`--update`
//! 依赖 GitHub API 与清单写入，尚未迁移；本子命令遇到这两个参数返回 2 并提示走 Python。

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

pub fn gate_check_actions(root: &Path, online: bool, update: bool) -> Result<i32, String> {
    if online || update {
        println!(
            "check-actions: --online／--update 尚未迁移（需 GitHub API 与清单写入）；请继续使用 python .github/scripts/check-actions.py 的对应模式"
        );
        return Ok(2);
    }
    let (problems, checked_at) = check_offline(root)?;
    if problems.is_empty() {
        println!("CI action 版本门禁通过（离线 SHA 比对；清单复核日期 {checked_at}）");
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
}
