//! `e2e-scenarios` 门禁（005 REC-005）：端到端场景清单校验与执行入口。
//!
//! 六个端到端场景各自是一个 `[[test]]` 目标（`tests/integration/test_e2e_*.rs`）。
//! 本子命令把“清单→注册→文件→可执行”串成单一可重复入口：
//! - `--list`（默认）：校验 `tests/Cargo.toml` 已注册且文件存在，打印清单；缺失即失败；
//! - `--run [--scenario <名称或目标>]`：逐个执行 `cargo test --locked -p whcode-tests --test <目标>`；
//! - 未知参数或未知场景显式失败，不静默忽略。

use std::path::Path;
use std::process::Command;

/// 端到端场景清单：`(场景名, [[test]] 目标名, 相对 tests/ 的文件路径, 说明)`。
pub(crate) const SCENARIOS: &[(&str, &str, &str, &str)] = &[
    (
        "session-lifecycle",
        "e2e_session_lifecycle",
        "integration/test_e2e_session_lifecycle.rs",
        "会话创建与恢复",
    ),
    (
        "tool-approval",
        "e2e_tool_approval",
        "integration/test_e2e_tool_approval.rs",
        "工具执行与审批",
    ),
    (
        "compaction",
        "e2e_compaction",
        "integration/test_e2e_compaction.rs",
        "上下文压缩",
    ),
    ("fork", "e2e_fork", "integration/test_e2e_fork.rs", "分叉"),
    (
        "steer",
        "e2e_steer",
        "integration/test_e2e_steer.rs",
        "steer 背压",
    ),
    (
        "projection",
        "e2e_projection",
        "integration/test_e2e_projection.rs",
        "投影迟到帧",
    ),
];

fn manifest_text(root: &Path) -> Result<String, String> {
    let path = root.join("tests/Cargo.toml");
    std::fs::read_to_string(&path).map_err(|err| format!("读取 {} 失败：{err}", path.display()))
}

/// 校验清单中的每个场景：已在 `tests/Cargo.toml` 注册且文件存在；返回问题列表。
fn problems(root: &Path, manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, target, file, _) in SCENARIOS {
        let registered = manifest.contains(&format!("name = \"{target}\""))
            && manifest.contains(&format!("path = \"{file}\""));
        if !registered {
            out.push(format!(
                "场景 {name} 未在 tests/Cargo.toml 注册（目标 {target} → {file}）"
            ));
        }
        if !root.join("tests").join(file).is_file() {
            out.push(format!("场景 {name} 文件不存在：tests/{file}"));
        }
    }
    out
}

pub(crate) fn gate_e2e_scenarios(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut run = false;
    let mut scenario: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--list" => {}
            "--run" => run = true,
            "--scenario" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--scenario 需要名称或目标".to_string());
                };
                scenario = Some(value.clone());
                index += 1;
            }
            other => {
                return Err(format!(
                    "e2e-scenarios 未知参数：{other}（用法：--list｜--run [--scenario <名称或目标>]）"
                ));
            }
        }
        index += 1;
    }
    let manifest = manifest_text(root)?;
    let found = problems(root, &manifest);
    if !found.is_empty() {
        for problem in &found {
            println!("FAIL: {problem}");
        }
        return Ok(1);
    }
    let selected: Vec<&(&str, &str, &str, &str)> = SCENARIOS
        .iter()
        .filter(|(name, target, _, _)| match &scenario {
            Some(wanted) => name == wanted || target == wanted,
            None => true,
        })
        .collect();
    if selected.is_empty() {
        let wanted = scenario.unwrap_or_default();
        let available = SCENARIOS
            .iter()
            .map(|(name, target, _, _)| format!("{name}/{target}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!("FAIL: 未知场景 {wanted}；可用：{available}");
        return Ok(1);
    }
    if !run {
        println!("端到端场景（{} 个，已注册且文件存在）：", selected.len());
        for (name, target, file, desc) in &selected {
            println!("  {name}\t{target}\ttests/{file}\t{desc}");
        }
        return Ok(0);
    }
    let mut failures = 0usize;
    for (name, target, _, _) in &selected {
        println!("运行场景 {name}（--test {target}）…");
        let status = Command::new("cargo")
            .args(["test", "--locked", "-p", "whcode-tests", "--test", target])
            .current_dir(root)
            .status()
            .map_err(|err| format!("启动 cargo 失败：{err}"))?;
        if status.success() {
            println!("场景 {name}：通过");
        } else {
            failures += 1;
            println!("场景 {name}：失败（退出码 {:?}）", status.code());
        }
    }
    if failures == 0 {
        println!("e2e-scenarios: OK（{} 个场景通过）", selected.len());
        Ok(0)
    } else {
        println!(
            "e2e-scenarios: FAIL（{failures}/{} 个场景失败）",
            selected.len()
        );
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// 六个场景全部在 `tests/Cargo.toml` 注册且文件存在（注册漂移即红）。
    #[test]
    fn scenarios_are_registered_in_tests_manifest() {
        let root = repo_root();
        let manifest = manifest_text(&root).expect("tests/Cargo.toml");
        let found = problems(&root, &manifest);
        assert!(found.is_empty(), "端到端场景注册不完整：{found:?}");
    }

    /// 未知参数与未知场景显式失败，不静默通过。
    #[test]
    fn unknown_flag_and_missing_scenario_fail() {
        let root = repo_root();
        let err = gate_e2e_scenarios(&root, &["--bogus".to_string()]).expect_err("未知参数应报错");
        assert!(err.contains("未知参数"));
        let code = gate_e2e_scenarios(
            &root,
            &[
                "--list".to_string(),
                "--scenario".to_string(),
                "nope".to_string(),
            ],
        )
        .expect("清单查询");
        assert_eq!(code, 1, "未知场景必须失败而不是静默通过");
    }
}
