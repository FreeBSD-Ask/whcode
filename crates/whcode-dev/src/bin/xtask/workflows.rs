//! `workflows` 门禁：GitHub Actions 语义检查（job 级 if 不得用 matrix、顶层 permissions、
//! 每个 job 必须声明 timeout-minutes）。
//!
//! 等价目标：`.github/scripts/check-workflows.py`。行级结构检查，不替代 GitHub 服务端校验。

use std::path::Path;

fn is_job_key(stripped: &str) -> bool {
    let Some(name) = stripped.strip_suffix(':') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

fn check_workflow(relative: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    if !lines.iter().any(|line| line.starts_with("permissions:")) {
        problems.push(format!(
            "{relative}: 缺少顶层 permissions（CodeQL actions/missing-workflow-permissions）；至少声明 contents: read"
        ));
    }
    let mut in_jobs = false;
    let mut job = String::new();
    let mut job_has_timeout = false;
    for (index, line) in lines.iter().enumerate() {
        let stripped = line.trim();
        if !in_jobs {
            if stripped == "jobs:" {
                in_jobs = true;
            }
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 2 && is_job_key(stripped) {
            if !job.is_empty() && !job_has_timeout {
                problems.push(format!(
                    "{relative}: jobs.{job} 缺少 timeout-minutes（每个 job 必须声明超时上限）"
                ));
            }
            job = stripped.trim_end_matches(':').to_string();
            job_has_timeout = false;
            continue;
        }
        if indent == 4 && stripped.starts_with("timeout-minutes:") {
            job_has_timeout = true;
            let value = stripped.trim_start_matches("timeout-minutes:").trim();
            if value.is_empty() || value.parse::<u32>().is_ok_and(|minutes| minutes == 0) {
                problems.push(format!(
                    "{relative}:{}: jobs.{job}.timeout-minutes 必须为正整数（当前 {value:?}）",
                    index + 1
                ));
            }
            continue;
        }
        if indent == 4 && stripped.starts_with("if:") && stripped.contains("matrix.") {
            problems.push(format!(
                "{relative}:{}: jobs.{job}.if 使用 matrix 上下文；GitHub 不支持（matrix 仅在步骤级可用）",
                index + 1
            ));
        }
    }
    if !job.is_empty() && !job_has_timeout {
        problems.push(format!(
            "{relative}: jobs.{job} 缺少 timeout-minutes（每个 job 必须声明超时上限）"
        ));
    }
    problems
}

pub(crate) fn gate_workflows(root: &Path) -> Result<i32, String> {
    let directory = root.join(".github/workflows");
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .map_err(|err| format!("读取 {} 失败：{err}", directory.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yml"))
        .collect();
    paths.sort();
    let mut problems = Vec::new();
    for path in paths {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).map_err(|err| format!("{relative}: {err}"))?;
        problems.extend(check_workflow(&relative, &text));
    }
    if problems.is_empty() {
        println!(
            "工作流语义门禁通过（job 级 if 未使用 matrix；均声明顶层 permissions；每个 job 均声明 timeout-minutes）"
        );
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

    #[test]
    fn matrix_in_job_if_fails() {
        let text = "permissions:\n  contents: read\njobs:\n  build:\n    if: matrix.os == 'windows'\n    runs-on: ubuntu-26.04\n    timeout-minutes: 5\n";
        let problems = check_workflow("x.yml", text);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("jobs.build.if"));
    }

    #[test]
    fn matrix_in_step_if_is_allowed() {
        let text = "permissions:\n  contents: read\njobs:\n  build:\n    runs-on: ubuntu-26.04\n    timeout-minutes: 5\n    steps:\n      - if: matrix.os == 'windows'\n        run: echo ok\n";
        assert!(check_workflow("x.yml", text).is_empty());
    }

    #[test]
    fn missing_permissions_fails() {
        let text = "jobs:\n  build:\n    runs-on: ubuntu-26.04\n    timeout-minutes: 5\n";
        let problems = check_workflow("x.yml", text);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("缺少顶层 permissions"));
    }

    #[test]
    fn missing_timeout_fails() {
        let text = "permissions:\n  contents: read\njobs:\n  build:\n    runs-on: ubuntu-26.04\n  test:\n    runs-on: ubuntu-26.04\n";
        let problems = check_workflow("x.yml", text);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].contains("jobs.build 缺少 timeout-minutes"));
        assert!(problems[1].contains("jobs.test 缺少 timeout-minutes"));
    }

    #[test]
    fn non_positive_timeout_fails() {
        let text = "permissions:\n  contents: read\njobs:\n  build:\n    runs-on: ubuntu-26.04\n    timeout-minutes: 0\n";
        let problems = check_workflow("x.yml", text);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("jobs.build.timeout-minutes 必须为正整数"));
    }
}
