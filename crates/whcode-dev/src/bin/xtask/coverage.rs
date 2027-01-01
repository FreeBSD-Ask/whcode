//! `coverage` 门禁：`whcode-app`／`whcode-store` 行覆盖 ≥90%（FR-762／ADR-060 项 I）。
//!
//! 等价目标：`.github/scripts/check-coverage.py`。判定口径固定为 crate 级行覆盖
//! （`cargo llvm-cov --json --summary-only` 的 `lines` 汇总），不采纳 per-file 100%。
//! 工具缺失、编译失败或输出无法解析一律失败，不得假绿。
//!
//! 工具链要求：`cargo llvm-cov` 需要当前工具链带 `llvm-tools`。gnullvm 工具链已分发该组件
//! （`rustup component add llvm-tools --toolchain 1.101.0-x86_64-pc-windows-gnullvm`
//! 实测已装，2026-12-27 复核），因此本机复跑无需切换工具链；真正会失败的是**链接器**缺失——
//! gnullvm 的链接器是 `x86_64-w64-mingw32-clang`（llvm-mingw），不在 PATH 时 rustc 报
//! ``linker `x86_64-w64-mingw32-clang` not found``。复跑前先执行
//! `cargo run --locked -p whcode-dev --bin whcode-xtask -- setup-windows-llvm --print-env`
//! 并导出其 `PATH`。CI 的 coverage-pilot job 自带工具链，不受此限。

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use super::json::{self, Json};

const THRESHOLD: f64 = 90.0;
const PILOT_CRATES: [&str; 2] = ["whcode-app", "whcode-store"];

fn crate_of(filename: &str) -> Option<&'static str> {
    let normalized = filename.replace('\\', "/");
    PILOT_CRATES
        .iter()
        .copied()
        .find(|crate_name| normalized.contains(&format!("/crates/{crate_name}/")))
}

fn extract_json(stdout: &str) -> Result<Json, String> {
    for line in stdout.lines() {
        let stripped = line.trim();
        if stripped.starts_with("{\"data\"") {
            return json::parse(stripped);
        }
    }
    Err("未能从 cargo llvm-cov 输出中解析 JSON（输出格式变更？）".to_string())
}

fn summarize(report: &Json) -> BTreeMap<&'static str, (u64, u64)> {
    let mut totals: BTreeMap<&'static str, (u64, u64)> = PILOT_CRATES
        .iter()
        .map(|crate_name| (*crate_name, (0, 0)))
        .collect();
    let Some(entries) = report.get("data").and_then(Json::as_array) else {
        return totals;
    };
    for entry in entries {
        let Some(files) = entry.get("files").and_then(Json::as_array) else {
            continue;
        };
        for file in files {
            let Some(filename) = file.get("filename").and_then(Json::as_str) else {
                continue;
            };
            let Some(crate_name) = crate_of(filename) else {
                continue;
            };
            let Some(lines) = file.get("summary").and_then(|summary| summary.get("lines")) else {
                continue;
            };
            let count = lines.get("count").and_then(Json::as_u64).unwrap_or(0);
            let covered = lines.get("covered").and_then(Json::as_u64).unwrap_or(0);
            let entry = totals.entry(crate_name).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(count);
            entry.1 = entry.1.saturating_add(covered);
        }
    }
    totals
}

/// 失败输出疑似“链接器缺失”（gnullvm 的 linker 为 llvm-mingw 的 clang）时，返回可执行的提示。
///
/// 这样失败信息直接指向修法（导出 llvm-mingw 的 PATH），而不是把 rustc 的原始报错当作终态。
fn linker_missing_hint(stderr: &str) -> Option<&'static str> {
    for needle in ["x86_64-w64-mingw32-clang", "linker", "program not found"] {
        if stderr.contains(needle) {
            return Some(
                "提示：疑似链接器缺失——gnullvm 的链接器是 llvm-mingw 的 clang。\n\
                 先运行 `whcode-xtask setup-windows-llvm --print-env` 并导出其 PATH 后重跑本门禁。",
            );
        }
    }
    None
}

fn run_cov(root: &Path) -> Result<String, String> {
    let mut command = Command::new("cargo");
    command
        .arg("llvm-cov")
        .arg("--json")
        .arg("--summary-only")
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"));
    for crate_name in PILOT_CRATES {
        command.arg("-p").arg(crate_name);
    }
    let output = command
        .current_dir(root)
        .output()
        .map_err(|err| format!("cargo llvm-cov 启动失败（工具缺失？）：{err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let source = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        let tail: Vec<&str> = source.lines().rev().take(8).collect();
        let mut tail = tail;
        tail.reverse();
        let mut message = format!(
            "cargo llvm-cov 运行失败（工具缺失或编译失败，不得记为通过）：\n{}",
            tail.join("\n")
        );
        if let Some(hint) = linker_missing_hint(&source) {
            message.push('\n');
            message.push_str(hint);
        }
        return Err(message);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn normalize(path: &Path) -> std::path::PathBuf {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                output.pop();
            }
            Component::CurDir => {}
            other => output.push(other.as_os_str()),
        }
    }
    output
}

fn safe_output(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw);
    let joined = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    let normalized = normalize(&joined);
    if !normalized.starts_with(root) {
        return Err(format!(
            "输出路径越界（必须在 {} 内）：{raw}",
            root.display()
        ));
    }
    Ok(normalized)
}

fn write_json(path: &Path, totals: &BTreeMap<&'static str, (u64, u64)>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建目录失败：{err}"))?;
    }
    let crates: Vec<String> = PILOT_CRATES
        .iter()
        .map(|crate_name| {
            let (count, covered) = totals.get(crate_name).copied().unwrap_or((0, 0));
            let percent = if count == 0 {
                0.0
            } else {
                covered as f64 / count as f64 * 100.0
            };
            format!(
                "\"{crate_name}\":{{\"count\":{count},\"covered\":{covered},\"percent\":{percent:.2}}}"
            )
        })
        .collect();
    let text = format!(
        "{{\"threshold\":{THRESHOLD:.1},\"crates\":{{{}}},\"exempted\":[]}}\n",
        crates.join(",")
    );
    std::fs::write(path, text).map_err(|err| format!("写入覆盖率 JSON 失败：{err}"))
}

pub(crate) fn gate_coverage(root: &Path, json_out: Option<&str>) -> Result<i32, String> {
    let stdout = run_cov(root)?;
    let report = extract_json(&stdout)?;
    let totals = summarize(&report);
    let mut failures = Vec::new();
    println!("覆盖率试点（阈值 {THRESHOLD:.1}% 行覆盖，crate 级）");
    for crate_name in PILOT_CRATES {
        let (count, covered) = totals.get(crate_name).copied().unwrap_or((0, 0));
        let percent = if count == 0 {
            0.0
        } else {
            covered as f64 / count as f64 * 100.0
        };
        let mark = if percent >= THRESHOLD { "OK" } else { "FAIL" };
        println!("  {mark:4} {crate_name}: {covered}/{count} 行 = {percent:.2}%");
        if percent < THRESHOLD {
            failures.push(format!(
                "FAIL: {crate_name} 行覆盖 {percent:.2}% < {THRESHOLD:.1}%"
            ));
        }
    }
    if let Some(raw) = json_out {
        let path = safe_output(root, raw)?;
        write_json(&path, &totals)?;
    }
    if failures.is_empty() {
        println!("coverage: OK");
        Ok(0)
    } else {
        for failure in &failures {
            println!("{failure}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_of_matches_only_pilot_crates() {
        assert_eq!(
            crate_of("D:/WHCode/crates/whcode-app/src/lib.rs"),
            Some("whcode-app")
        );
        assert_eq!(
            crate_of("D:\\WHCode\\crates\\whcode-store\\src\\lib.rs"),
            Some("whcode-store")
        );
        assert_eq!(crate_of("D:/WHCode/crates/whcode-tui/src/lib.rs"), None);
    }

    #[test]
    fn extract_json_finds_data_line() {
        let stdout = "noise\n{\"data\":[{\"files\":[]}],\"type\":\"llvm.coverage.json.export\"}\n";
        let value = extract_json(stdout).expect("解析");
        assert!(value.get("data").is_some());
    }

    #[test]
    fn summarize_sums_lines_per_crate() {
        let report = json::parse(
            r#"{"data":[{"files":[
                {"filename":"/x/crates/whcode-app/src/a.rs","summary":{"lines":{"count":10,"covered":9}}},
                {"filename":"/x/crates/whcode-store/src/b.rs","summary":{"lines":{"count":5,"covered":5}}},
                {"filename":"/x/crates/whcode-tui/src/c.rs","summary":{"lines":{"count":100,"covered":0}}}
            ]}]}"#,
        )
        .expect("解析");
        let totals = summarize(&report);
        assert_eq!(totals.get("whcode-app"), Some(&(10, 9)));
        assert_eq!(totals.get("whcode-store"), Some(&(5, 5)));
    }

    #[test]
    fn linker_missing_hint_detects_known_markers() {
        assert!(linker_missing_hint("linker `x86_64-w64-mingw32-clang` not found").is_some());
        assert!(linker_missing_hint("error: linker not found").is_some());
        assert!(linker_missing_hint("program not found").is_some());
        assert!(linker_missing_hint("thread 'main' panicked at src/main.rs").is_none());
    }

    #[test]
    fn safe_output_rejects_escape() {
        let root = std::env::temp_dir();
        let error = safe_output(&root, "../escape.json").expect_err("越界输出必须拒绝");
        assert!(error.contains("输出路径越界"), "{error}");
        assert_eq!(
            safe_output(&root, "nested/out.json").expect("根内输出必须接受"),
            root.join("nested/out.json"),
            "根内输出保持规范化"
        );
    }
}
