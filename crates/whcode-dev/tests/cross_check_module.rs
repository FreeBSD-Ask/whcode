//! `cross-check` 迁移模块的独立测试夹具（G5-02／T457／FR-828）。
//!
//! 本夹具以 `#[path]` 直接包含三个模块（json／paths／cross_check），使 `cross_check` 在
//! 尚未注册进 `xtask.rs` 之前也能被单独编译与测试。`gate_cross_check` 的完整执行（含真实
//! `cargo check`，超时 3600 秒）不在测试里跑；这里只覆盖解析、选择、渲染与越界判定等纯层。

#![allow(
    dead_code,
    reason = "模块先于 xtask.rs 注册独立编译，夹具只覆盖其中一部分函数，未用项属预期"
)]

#[path = "../src/bin/xtask/cross_check.rs"]
mod cross_check;
#[path = "../src/bin/xtask/json.rs"]
mod json;
#[path = "../src/bin/xtask/paths.rs"]
mod paths;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 每个测试独占的临时目录（放在系统临时目录，不触碰仓库树）。
fn temp_dir(_tag: &str) -> PathBuf {
    static COUNTER: OnceLock<AtomicUsize> = OnceLock::new();
    let _id = COUNTER
        .get_or_init(|| AtomicUsize::new(0))
        .fetch_add(1, Ordering::SeqCst);
    let dir = whcode_dev::testing::temp_dir_path("whcode-cross-check").expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

#[test]
fn failure_pattern_priority_and_default() {
    // 通用 error（模式 4）。
    assert_eq!(
        cross_check::first_failure_reason("some noise\nerror: generic failure\n", 1),
        "error: generic failure"
    );
    // 带错误码的 error（模式 4）。
    assert_eq!(
        cross_check::first_failure_reason("error[E0432]: unresolved import `x`\n", 1),
        "error[E0432]: unresolved import `x`"
    );
    // could not compile（模式 3）优先于通用 error（模式 4），无论出现先后。
    assert_eq!(
        cross_check::first_failure_reason(
            "error: could not compile `whcode-bin` (bin \"whcode-bin\") due to 1 previous error\nerror[E0432]: boom\n",
            1,
        ),
        "error: could not compile `whcode-bin` (bin \"whcode-bin\") due to 1 previous error"
    );
    // cc-rs（模式 2）优先于 could not compile（模式 3）。
    assert_eq!(
        cross_check::first_failure_reason(
            "error: could not compile `x`\nerror occurred in cc-rs: failed to run clang\n",
            1,
        ),
        "error occurred in cc-rs: failed to run clang"
    );
    // find tool（模式 1）优先级最高，即使它出现在后面。
    assert_eq!(
        cross_check::first_failure_reason(
            "error occurred in cc-rs: nope\nfailed to find tool \"clang\": program not found (os error 2)\n",
            1,
        ),
        "failed to find tool \"clang\": program not found (os error 2)"
    );
    // 无任何模式命中：兜底文案带退出码（超时即 -1）。
    assert_eq!(
        cross_check::first_failure_reason("<未取得证据：命令超时>", -1),
        "<未取得证据：退出码 -1，未匹配已知失败模式>"
    );
}

#[test]
fn failure_reason_is_truncated_to_300_chars() {
    let long = format!("error: {}", "x".repeat(500));
    let reason = cross_check::first_failure_reason(&long, 1);
    assert_eq!(reason.chars().count(), 300);
    let expected: String = long.chars().take(300).collect();
    assert_eq!(reason, expected);
}

#[test]
fn find_tool_requires_program_not_found_suffix() {
    // 模式 1 要求 `: program not found` 紧跟工具名；否则应落到模式 4 的真实 error 行。
    let output = "failed to find tool \"clang\": some other problem\nerror: real failure\n";
    assert_eq!(
        cross_check::first_failure_reason(output, 1),
        "error: real failure"
    );
    // 工具名不得为空（`[^"]+` 要求至少一个非引号字符）。
    let empty = "failed to find tool \"\": program not found\n";
    assert_eq!(
        cross_check::first_failure_reason(empty, 1),
        "<未取得证据：退出码 1，未匹配已知失败模式>"
    );
}

#[test]
fn resolve_cargo_prefers_env_then_home_then_path() {
    let dir = temp_dir("cargo");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).expect("home");

    // 1. CARGO 环境变量指向真实文件：直接命中，不应探测 PATH。
    let env_file = dir.join("env-cargo.exe");
    std::fs::write(&env_file, b"").expect("env file");
    let env_hit = cross_check::resolve_cargo(
        Some(env_file.clone()),
        Some(&home),
        |_name: &str| -> Option<PathBuf> { panic!("env 命中时不应探测 PATH") },
    );
    assert_eq!(env_hit, Some(env_file));

    // 2. CARGO 指向不存在的文件：回退到 ~/.cargo/bin/cargo.exe。
    let home_exe = home.join("cargo.exe");
    std::fs::write(&home_exe, b"").expect("home exe");
    let home_hit = cross_check::resolve_cargo(
        Some(dir.join("missing.exe")),
        Some(&home),
        |_name: &str| -> Option<PathBuf> { panic!("home 命中时不应探测 PATH") },
    );
    assert_eq!(home_hit, Some(home_exe));

    // 3. 无 cargo.exe 时回退到 ~/.cargo/bin/cargo。
    let home_plain = dir.join("home-plain");
    std::fs::create_dir_all(&home_plain).expect("home-plain");
    let plain = home_plain.join("cargo");
    std::fs::write(&plain, b"").expect("plain cargo");
    let plain_hit =
        cross_check::resolve_cargo(None, Some(&home_plain), |_name: &str| -> Option<PathBuf> {
            panic!("home cargo 命中时不应探测 PATH")
        });
    assert_eq!(plain_hit, Some(plain));

    // 4. 家目录无 cargo：回退 PATH 查找，把工具名透传给查找器。
    let home_empty = dir.join("home-empty");
    std::fs::create_dir_all(&home_empty).expect("home-empty");
    let sentinel = dir.join("path-cargo");
    let path_hit = cross_check::resolve_cargo(None, Some(&home_empty), |name: &str| {
        assert_eq!(name, "cargo");
        Some(sentinel.clone())
    });
    assert_eq!(path_hit, Some(sentinel));

    // 5. PATH 也查不到：返回 None。
    let none_hit =
        cross_check::resolve_cargo(None, Some(&home_empty), |_name: &str| -> Option<PathBuf> {
            None
        });
    assert_eq!(none_hit, None);
}

#[test]
fn parse_installed_targets_trims_and_drops_blank_lines() {
    let stdout =
        "x86_64-pc-windows-gnullvm\n\naarch64-apple-darwin\r\n   x86_64-unknown-freebsd  \n";
    let targets = cross_check::parse_installed_targets(stdout);
    assert_eq!(targets.len(), 3);
    assert!(targets.contains("x86_64-pc-windows-gnullvm"));
    assert!(targets.contains("aarch64-apple-darwin"));
    assert!(targets.contains("x86_64-unknown-freebsd"));
}

#[test]
fn safe_path_rejects_escape_outside_base() {
    let dir = temp_dir("safe");
    let base = dir.join("repo");
    std::fs::create_dir_all(&base).expect("base");
    assert!(paths::safe_path("target/out", &base).is_ok());
    let error = paths::safe_path("../escape", &base).expect_err("越界应失败");
    assert!(error.contains("路径越界"), "{error}");
}

fn record(
    command: &str,
    exit_code: i32,
    elapsed: f64,
    passed: bool,
    reason: Option<&str>,
    note: &str,
) -> cross_check::RunRecord {
    cross_check::RunRecord {
        command: command.to_string(),
        exit_code,
        elapsed_seconds: elapsed,
        passed,
        failure_reason: reason.map(|value| value.to_string()),
        is_runtime_evidence: false,
        note: note.to_string(),
    }
}

#[test]
fn render_report_matches_python_layout_and_escapes() {
    let subset = record(
        "C:\\x\\cargo.exe check --workspace",
        1,
        1.5,
        false,
        Some("error: \"boom\"\nline"),
        "note",
    );
    let full = record(
        "C:\\x\\cargo.exe check --workspace",
        0,
        2.0,
        true,
        None,
        "note",
    );
    let targets = vec![
        (
            "x86_64-unknown-freebsd".to_string(),
            cross_check::TargetOutcome::Skipped {
                reason: "目标未安装：先执行 rustup target add x86_64-unknown-freebsd".to_string(),
            },
        ),
        (
            "x86_64-unknown-netbsd".to_string(),
            cross_check::TargetOutcome::Checked { subset, full },
        ),
    ];
    let text = cross_check::render_report("2026-12-04T11:52:31Z", &targets);

    assert!(text.starts_with(
        "{\n  \"schema_version\": 1,\n  \"generated_at_utc\": \"2026-12-04T11:52:31Z\",\n"
    ));
    assert!(text.contains(
        "  \"excluded_crates\": [\n    \"whcode-store\",\n    \"whcode-bin\",\n    \"whcode-ssh\"\n  ],\n"
    ));
    assert!(text.contains(
        "  \"targets\": {\n    \"x86_64-unknown-freebsd\": {\n      \"skipped\": true,\n      \"reason\": \"目标未安装：先执行 rustup target add x86_64-unknown-freebsd\",\n      \"is_runtime_evidence\": false\n    },\n"
    ));
    // 命令里的反斜杠在 JSON 中成对出现。
    assert!(text.contains(r#""command": "C:\\x\\cargo.exe check --workspace""#));
    // failure_reason 的引号与换行按 JSON 转义。
    assert!(text.contains(r#""failure_reason": "error: \"boom\"\nline""#));
    // 通过的那条：failure_reason 为 null、浮点数保留 .0、passed 为 true。
    assert!(text.contains("\"passed\": true,\n        \"failure_reason\": null,\n"));
    assert!(text.contains("\"elapsed_seconds\": 2.0,"));
    assert!(text.contains("\"elapsed_seconds\": 1.5,"));
    // 字段齐全：顶层以 targets 闭合、根对象换行收尾。
    assert!(text.contains("  \"exclusion_reason\": \""));
    assert!(text.contains("  \"discipline\": \""));
    assert!(text.ends_with("      \"is_runtime_evidence\": false\n    }\n  }\n}\n"));
}

#[test]
fn utc_and_float_formats_match_python() {
    assert_eq!(cross_check::format_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(
        cross_check::format_utc(1_700_000_000),
        "2023-11-14T22:13:20Z"
    );
    assert_eq!(cross_check::format_float(0.0), "0.0");
    assert_eq!(cross_check::format_float(2.0), "2.0");
    assert_eq!(cross_check::format_float(1.5), "1.5");
    assert_eq!(cross_check::format_float(12.3), "12.3");
}
