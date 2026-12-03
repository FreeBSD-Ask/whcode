//! `tui-smoke` 门禁：TUI 可自动化冒烟（T024／V-003；CI 与本地同源）。
//!
//! 等价目标：`.github/scripts/tui-smoke.py`（T457 迁移）。只覆盖**无需交互终端**的三项：
//! 1. `--version` 退出码 0 且输出含程序名；
//! 2. `doctor --json` 退出码 0，信封含 `schema_version = 1` 与 `duckdb_engine_version`；
//! 3. 无参数启动且 stdin 不可交互时优雅退出（退出码 0，不挂起、不进入 TUI）。
//!
//! 真实键盘输入、resize 重绘、Ctrl-C 回显恢复与强杀残留四项依赖真实控制台，无法在
//! 托管 runner 上自动化，始终是人工证据缺口（V-003），本工具不冒充通过。
//!
//! 与 Python 版的实现差异（登记于迁移批次）：
//! - 三次调用一律把 stdin 接 `/dev/null`（Python 只有第三项显式如此）。CI 无 TTY，
//!   前两项本就读不到 stdin，绑定 null 让行为在本地与 CI 一致；
//! - 超时改为显式失败项（Python 在 `--version`／`doctor` 超时时抛 `TimeoutExpired`
//!   终止脚本）；进程启动失败同样记为该检查失败，仍以非 0 退出。
//!
//! 用法：
//!   whcode-xtask tui-smoke [--exe target/release/whcode.exe] [--json artifacts/tui-smoke.json]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::json::{self, Json};
use super::paths::safe_path;

const VERSION_TIMEOUT: Duration = Duration::from_secs(60);
const GRACEFUL_TIMEOUT: Duration = Duration::from_secs(20);
const MANUAL_GAPS: [&str; 4] = [
    "物理键盘输入计数",
    "真实 resize 重绘",
    "Ctrl-C 退出与终端回显恢复",
    "强杀进程后 raw mode 残留",
];
const NOTE: &str = "本报告只覆盖可自动化三项；manual_gaps 需真实控制台人工留证（V-003）。";

struct RunOutcome {
    code: Option<i32>,
    stdout: String,
    timed_out: bool,
    /// 启动失败（如权限或路径错误）时的原因；此时 `code` 为 None。
    spawn_error: Option<String>,
}

struct CheckResult {
    name: &'static str,
    ok: bool,
    detail: String,
}

fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn exit_label(code: Option<i32>) -> String {
    code.map_or_else(|| "signal".to_string(), |code| code.to_string())
}

fn version_check(run: &RunOutcome) -> CheckResult {
    if let Some(error) = &run.spawn_error {
        return CheckResult {
            name: "version_exit_zero",
            ok: false,
            detail: format!("启动失败：{error}"),
        };
    }
    if run.timed_out {
        return CheckResult {
            name: "version_exit_zero",
            ok: false,
            detail: "60 秒超时：--version 不得挂起".to_string(),
        };
    }
    let ok = run.code == Some(0) && run.stdout.to_lowercase().contains("whcode");
    CheckResult {
        name: "version_exit_zero",
        ok,
        detail: format!(
            "exit={} out={}",
            exit_label(run.code),
            truncate_chars(run.stdout.trim(), 80)
        ),
    }
}

fn scalar_display(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Null => "None".to_string(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(text) => text.clone(),
        other => format!("{other:?}"),
    }
}

fn doctor_check(run: &RunOutcome) -> CheckResult {
    if let Some(error) = &run.spawn_error {
        return CheckResult {
            name: "doctor_json_envelope",
            ok: false,
            detail: format!("启动失败：{error}"),
        };
    }
    if run.timed_out {
        return CheckResult {
            name: "doctor_json_envelope",
            ok: false,
            detail: "60 秒超时：doctor --json 不得挂起".to_string(),
        };
    }
    let mut detail = format!("exit={}", exit_label(run.code));
    let mut ok = false;
    if run.code == Some(0) {
        match json::parse(&run.stdout) {
            Ok(payload) => {
                let schema_ok = payload
                    .get("schema_version")
                    .and_then(Json::as_u64)
                    .is_some_and(|value| value == 1);
                let engine = payload.get("duckdb_engine_version");
                ok = schema_ok && engine.is_some_and(|value| *value != Json::Null);
                detail.push_str(&format!(
                    " engine={}",
                    engine.map_or_else(|| "missing".to_string(), scalar_display)
                ));
            }
            Err(err) => detail.push_str(&format!(" json_error={err}")),
        }
    }
    CheckResult {
        name: "doctor_json_envelope",
        ok,
        detail,
    }
}

fn graceful_check(run: &RunOutcome) -> CheckResult {
    if let Some(error) = &run.spawn_error {
        return CheckResult {
            name: "graceful_exit_on_closed_stdin",
            ok: false,
            detail: format!("启动失败：{error}"),
        };
    }
    if run.timed_out {
        return CheckResult {
            name: "graceful_exit_on_closed_stdin",
            ok: false,
            detail: "20 秒超时：无交互 stdin 时不得进入 TUI 等待按键".to_string(),
        };
    }
    CheckResult {
        name: "graceful_exit_on_closed_stdin",
        ok: run.code == Some(0),
        detail: format!(
            "exit={} out={}",
            exit_label(run.code),
            truncate_chars(run.stdout.trim(), 80)
        ),
    }
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<Option<i32>, String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code()),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timeout".to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待进程失败：{err}"));
            }
        }
    }
}

fn run_exe(exe: &Path, args: &[String], timeout: Duration) -> RunOutcome {
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return RunOutcome {
                code: None,
                stdout: String::new(),
                timed_out: false,
                spawn_error: Some(err.to_string()),
            };
        }
    };
    match wait_with_timeout(&mut child, timeout) {
        Ok(code) => {
            let mut stdout = String::new();
            if let Some(handle) = child.stdout.as_mut() {
                let _ = handle.read_to_string(&mut stdout);
            }
            let mut stderr = String::new();
            if let Some(handle) = child.stderr.as_mut() {
                let _ = handle.read_to_string(&mut stderr);
            }
            RunOutcome {
                code,
                stdout,
                timed_out: false,
                spawn_error: None,
            }
        }
        Err(err) if err == "timeout" => RunOutcome {
            code: None,
            stdout: String::new(),
            timed_out: true,
            spawn_error: None,
        },
        Err(err) => RunOutcome {
            code: None,
            stdout: String::new(),
            timed_out: false,
            spawn_error: Some(err),
        },
    }
}

fn unique_workspace() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!("whcode-tui-smoke-{}-{nanos}", std::process::id()))
}

/// 报告文本：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形（2 空格缩进、
/// 数组元素各占一行、末尾换行）。
fn report_json(exe: &str, workspace: &str, checks: &[CheckResult], failed: usize) -> String {
    let mut text = String::from("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!("  \"exe\": \"{}\",\n", json::escape(exe)));
    text.push_str(&format!(
        "  \"workspace\": \"{}\",\n",
        json::escape(workspace)
    ));
    text.push_str("  \"checks\": [\n");
    for (index, check) in checks.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!(
            "      \"check\": \"{}\",\n",
            json::escape(check.name)
        ));
        text.push_str(&format!(
            "      \"ok\": {},\n",
            if check.ok { "true" } else { "false" }
        ));
        text.push_str(&format!(
            "      \"detail\": \"{}\"\n",
            json::escape(&check.detail)
        ));
        text.push_str("    }");
        text.push_str(if index + 1 == checks.len() {
            "\n"
        } else {
            ",\n"
        });
    }
    text.push_str("  ],\n");
    text.push_str(&format!("  \"failed\": {failed},\n"));
    text.push_str("  \"manual_gaps\": [\n");
    for (index, gap) in MANUAL_GAPS.iter().enumerate() {
        text.push_str(&format!("    \"{}\"", json::escape(gap)));
        text.push_str(if index + 1 == MANUAL_GAPS.len() {
            "\n"
        } else {
            ",\n"
        });
    }
    text.push_str("  ],\n");
    text.push_str(&format!("  \"note\": \"{}\"\n", json::escape(NOTE)));
    text.push_str("}\n");
    text
}

fn parse_args(args: &[String]) -> Result<(Option<String>, Option<String>), String> {
    let mut exe: Option<String> = None;
    let mut report: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].clone();
        match flag.as_str() {
            "--exe" | "--json" => {
                index += 1;
                let value = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| format!("{flag} 缺少取值"))?;
                if flag == "--exe" {
                    exe = Some(value);
                } else {
                    report = Some(value);
                }
            }
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    Ok((exe, report))
}

pub fn gate_tui_smoke(root: &Path, args: &[String]) -> Result<i32, String> {
    let (exe_arg, report_arg) = parse_args(args)?;
    let exe = safe_path(
        exe_arg.as_deref().unwrap_or("target/release/whcode.exe"),
        root,
    )?;
    if !exe.is_file() {
        // 与 Python 版同口径：缺可执行文件属环境前置缺失，非 0 退出并给出可操作提示。
        eprintln!(
            "缺少可执行文件：{}（先 cargo build --release -p whcode-bin）",
            exe.display()
        );
        return Ok(1);
    }
    let report = safe_path(
        report_arg.as_deref().unwrap_or("artifacts/tui-smoke.json"),
        root,
    )?;

    let workspace = unique_workspace();
    std::fs::create_dir_all(&workspace)
        .map_err(|err| format!("无法创建冒烟工作区 {}：{err}", workspace.display()))?;
    let workspace_arg = workspace.to_string_lossy().into_owned();

    let version = run_exe(&exe, &["--version".to_string()], VERSION_TIMEOUT);
    let doctor = run_exe(
        &exe,
        &["doctor".to_string(), "--json".to_string()],
        VERSION_TIMEOUT,
    );
    let graceful = run_exe(
        &exe,
        &["--workspace".to_string(), workspace_arg.clone()],
        GRACEFUL_TIMEOUT,
    );

    let checks = [
        version_check(&version),
        doctor_check(&doctor),
        graceful_check(&graceful),
    ];
    let failed = checks.iter().filter(|check| !check.ok).count();
    let exe_text = exe.to_string_lossy().into_owned();
    let text = report_json(&exe_text, &workspace_arg, &checks, failed);
    if let Some(parent) = report.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("无法创建报告目录 {}：{err}", parent.display()))?;
    }
    std::fs::write(&report, text).map_err(|err| format!("{}：{err}", report.display()))?;
    for check in &checks {
        println!(
            "{} {}: {}",
            if check.ok { "PASS" } else { "FAIL" },
            check.name,
            check.detail
        );
    }
    println!("报告：{}", report.display());
    Ok(if failed == 0 { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(code: Option<i32>, stdout: &str) -> RunOutcome {
        RunOutcome {
            code,
            stdout: stdout.to_string(),
            timed_out: false,
            spawn_error: None,
        }
    }

    #[test]
    fn version_check_requires_zero_exit_and_program_name() {
        assert!(version_check(&outcome(Some(0), "whcode 0.1.0\n")).ok);
        assert!(version_check(&outcome(Some(0), "WHCode 0.1.0\n")).ok);
        assert!(!version_check(&outcome(Some(0), "other 0.1.0\n")).ok);
        assert!(!version_check(&outcome(Some(1), "whcode 0.1.0\n")).ok);
    }

    #[test]
    fn version_detail_truncates_after_trimming() {
        let long = format!("whcode {}", "x".repeat(200));
        let check = version_check(&outcome(Some(0), &format!("{long}\n")));
        assert!(check.detail.starts_with("exit=0 out=whcode "));
        assert_eq!(
            check.detail.chars().count(),
            "exit=0 out=".chars().count() + 80
        );
    }

    #[test]
    fn doctor_check_requires_schema_and_engine() {
        let ok = doctor_check(&outcome(
            Some(0),
            r#"{"schema_version": 1, "duckdb_engine_version": "2.0.1"}"#,
        ));
        assert!(ok.ok, "{}", ok.detail);
        assert!(ok.detail.contains("engine=2.0.1"), "{}", ok.detail);
        let missing = doctor_check(&outcome(Some(0), r#"{"schema_version": 1}"#));
        assert!(!missing.ok);
        assert!(
            missing.detail.contains("engine=missing"),
            "{}",
            missing.detail
        );
        let bad_schema = doctor_check(&outcome(
            Some(0),
            r#"{"schema_version": 2, "duckdb_engine_version": "2.0.1"}"#,
        ));
        assert!(!bad_schema.ok);
        let broken = doctor_check(&outcome(Some(0), "not json"));
        assert!(!broken.ok);
        assert!(broken.detail.contains("json_error="), "{}", broken.detail);
    }

    #[test]
    fn graceful_check_reports_timeout_and_nonzero_exit() {
        assert!(graceful_check(&outcome(Some(0), "")).ok);
        assert!(!graceful_check(&outcome(Some(3), "")).ok);
        let timed = RunOutcome {
            code: None,
            stdout: String::new(),
            timed_out: true,
            spawn_error: None,
        };
        let check = graceful_check(&timed);
        assert!(!check.ok);
        assert!(check.detail.contains("20 秒超时"), "{}", check.detail);
    }

    #[test]
    fn spawn_error_surfaces_as_failed_check() {
        let outcome = RunOutcome {
            code: None,
            stdout: String::new(),
            timed_out: false,
            spawn_error: Some("permission denied".to_string()),
        };
        for check in [
            version_check(&outcome),
            doctor_check(&outcome),
            graceful_check(&outcome),
        ] {
            assert!(!check.ok);
            assert!(check.detail.contains("启动失败"), "{}", check.detail);
        }
    }

    #[test]
    fn report_json_matches_python_indent_shape() {
        let checks = [
            CheckResult {
                name: "version_exit_zero",
                ok: true,
                detail: "exit=0 out=whcode".to_string(),
            },
            CheckResult {
                name: "doctor_json_envelope",
                ok: false,
                detail: "exit=0 json_error=boom".to_string(),
            },
        ];
        let text = report_json("C:/x/whcode.exe", "C:/tmp/ws", &checks, 1);
        assert!(text.starts_with("{\n  \"schema_version\": 1,\n"));
        assert!(text.contains("  \"checks\": [\n    {\n      \"check\": \"version_exit_zero\",\n"));
        assert!(
            text.contains("      \"ok\": false,\n      \"detail\": \"exit=0 json_error=boom\"\n")
        );
        assert!(text.contains("  \"failed\": 1,\n"));
        assert!(text.contains("    \"物理键盘输入计数\",\n"));
        assert!(text.ends_with("  \"note\": \"本报告只覆盖可自动化三项；manual_gaps 需真实控制台人工留证（V-003）。\"\n}\n"));
    }
}
