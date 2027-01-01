//! 测试进程资源测量（资源铁律 M1/C4；ADR-121／T457／FR-828）。
//!
//! 等价目标：`.github/scripts/benchmarks/measure-resources.py`。运行指定的测试目标，
//! 以 `sysinfo`（可选特性 `bench-measure`）每 50 ms 采样测试进程的 RSS 峰值与累计 CPU，
//! 产出 `artifacts/resource-report.json`。
//!
//! 信号链纪律：**零样本不等于达标**——未观测到测试进程时 `measured: false` 并计违规，
//! 不得以 0 MB 冒充 PASS。预算沿用 `docs/guides/resource-budget.md` M1：峰值 RSS ≤ 512 MB。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::json;

/// 峰值 RSS 预算（MB／进程，M1）。
const BUDGET_RSS_MB: f64 = 512.0;
/// 采样间隔（Python 版同为 50 ms）。
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// 测试目标名：只允许字母、数字与下划线（与 Python `main` 的校验同口径）。
const TARGET_MAX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq)]
struct ResultEntry {
    target: String,
    measured: bool,
    passed: bool,
    wall_s: f64,
    samples: u64,
    peak_rss_mb: f64,
    cpu_s: f64,
    within_budget: bool,
    reason: String,
    stdout_tail: String,
}

impl ResultEntry {
    fn ok(&self) -> bool {
        self.measured && self.within_budget && self.passed
    }
}

/// 目标名合法性：字母、数字、下划线，长度 1—64（拒绝元字符与路径分隔符）。
fn valid_target(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= TARGET_MAX_LEN
        && target
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn parse_targets(args: &[String]) -> Result<Vec<TargetSpec>, String> {
    let mut targets = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--test" | "--bin" => {
                let is_bin = args[index] == "--bin";
                let flag = if is_bin { "--bin" } else { "--test" };
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| format!("{flag} 缺少目标名"))?;
                targets.push(TargetSpec {
                    name: value.clone(),
                    bin: is_bin,
                });
                index += 2;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    if targets.is_empty() {
        targets.push(TargetSpec {
            name: "session_switch".to_string(),
            bin: false,
        });
    }
    for target in &targets {
        if !valid_target(&target.name) {
            return Err(format!(
                "非法测试目标名：{:?}（只允许字母、数字与下划线）",
                target.name
            ));
        }
    }
    Ok(targets)
}

/// 一个测量目标：集成测试目标或 bin 目标（bin 的单测在 cargo 1.100 布局下
/// 位于 build/<pkg>/<hash>/out/，只能按 bin 名构建）。
#[derive(Debug, Clone, PartialEq)]
struct TargetSpec {
    name: String,
    bin: bool,
}

impl TargetSpec {
    /// 报告与提示用的标签（bin 加前缀，避免与同名集成测试混淆）。
    fn label(&self) -> String {
        if self.bin {
            format!("bin:{}", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// 构建测试目标并取最新可执行文件；构建失败返回 None。
fn build_executable(root: &Path, target: &TargetSpec) -> Option<PathBuf> {
    let mut command = Command::new("cargo");
    command.args(["test", "--locked", "--no-run"]);
    if target.bin {
        command.args(["--bin", &target.name]);
    } else {
        command.args(["--test", &target.name]);
    }
    let status = command
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let debug = root.join("target").join("debug");
    let mut candidates = matching_files(&debug.join("deps"), &target.name);
    if candidates.is_empty() {
        // 回退布局：target/debug/build/<pkg>/<hash>/out/<target>-<hash>.exe。
        let build = debug.join("build");
        if let Ok(packages) = std::fs::read_dir(&build) {
            for package in packages.flatten() {
                let package_dir = package.path();
                if !package_dir.is_dir() {
                    continue;
                }
                if let Ok(hashes) = std::fs::read_dir(&package_dir) {
                    for hash in hashes.flatten() {
                        let out = hash.path().join("out");
                        if out.is_dir() {
                            candidates.extend(matching_files(&out, &target.name));
                        }
                    }
                }
            }
        }
    }
    candidates.sort_by_key(|path| path.metadata().and_then(|meta| meta.modified()).ok());
    candidates.pop()
}

/// 目录下形如 `<target>-*.exe` 的文件。
fn matching_files(directory: &Path, target: &str) -> Vec<PathBuf> {
    let prefix = format!("{target}-");
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with(&prefix) && name.to_ascii_lowercase().ends_with(".exe")
                    })
        })
        .collect()
}

fn measure(root: &Path, target: &TargetSpec) -> ResultEntry {
    let Some(executable) = build_executable(root, target) else {
        return ResultEntry {
            target: target.label(),
            measured: false,
            passed: false,
            wall_s: 0.0,
            samples: 0,
            peak_rss_mb: 0.0,
            cpu_s: 0.0,
            within_budget: false,
            reason: "构建失败：未产出测试可执行文件".to_string(),
            stdout_tail: String::new(),
        };
    };

    let mut paths = vec![
        root.join("target").join("debug"),
        root.join("target").join("deps"),
    ];
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let joined = std::env::join_paths(paths).unwrap_or_default();

    let started = Instant::now();
    let mut child = match Command::new(&executable)
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PATH", &joined)
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return ResultEntry {
                target: target.label(),
                measured: false,
                passed: false,
                wall_s: 0.0,
                samples: 0,
                peak_rss_mb: 0.0,
                cpu_s: 0.0,
                within_budget: false,
                reason: format!("测试进程启动失败：{err}"),
                stdout_tail: String::new(),
            };
        }
    };

    let pid = sysinfo::Pid::from_u32(child.id());
    let mut system = match sysinfo::System::new() {
        Ok(system) => system,
        Err(err) => {
            let _killed = child.kill();
            let _waited = child.wait();
            return ResultEntry {
                target: target.label(),
                measured: false,
                passed: false,
                wall_s: 0.0,
                samples: 0,
                peak_rss_mb: 0.0,
                cpu_s: 0.0,
                within_budget: false,
                reason: format!("系统信息初始化失败：{err}"),
                stdout_tail: String::new(),
            };
        }
    };
    let mut peak_rss = 0.0_f64;
    let mut peak_cpu = 0.0_f64;
    let mut samples = 0_u64;

    let mut sample = |system: &mut sysinfo::System| {
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_memory()
                .with_cpu(),
        );
        if let Some(process) = system.process(pid) {
            peak_rss = peak_rss.max(process.memory() as f64 / (1024.0 * 1024.0));
            peak_cpu = peak_cpu.max(process.accumulated_cpu_time() as f64 / 1000.0);
            samples += 1;
        }
    };

    // 先采一次：极短的测试目标也不能因“退出得快”被判为零样本。
    sample(&mut system);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                std::thread::sleep(POLL_INTERVAL);
                sample(&mut system);
            }
            Err(_) => {
                let _killed = child.kill();
                let _waited = child.wait();
                break std::process::ExitStatus::default();
            }
        }
    };
    let output = child.wait_with_output().ok();
    let wall_s = started.elapsed().as_secs_f64();
    let stdout = output
        .as_ref()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let stderr = output
        .as_ref()
        .map(|out| String::from_utf8_lossy(&out.stderr).into_owned())
        .unwrap_or_default();
    let passed = status.success();
    let measured = samples > 0;
    let combined = format!("{stdout}{stderr}");
    let tail = if passed {
        String::new()
    } else {
        let start = combined.len().saturating_sub(500);
        combined
            .char_indices()
            .find(|(offset, _)| *offset >= start)
            .map_or_else(
                || combined.clone(),
                |(offset, _)| combined[offset..].to_string(),
            )
    };
    ResultEntry {
        target: target.label(),
        measured,
        passed,
        wall_s: round1(wall_s),
        samples,
        peak_rss_mb: round1(peak_rss),
        cpu_s: round2(peak_cpu),
        within_budget: measured && peak_rss <= BUDGET_RSS_MB,
        reason: if measured {
            String::new()
        } else {
            "未观测到测试进程（零样本，不得判为达标）".to_string()
        },
        stdout_tail: tail,
    }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// 当前 UTC 日期（`YYYY-MM-DD`）。Python 版取本地日期；CI 本地即 UTC。
fn utc_date() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// 天数（Unix epoch 起）→ 公历日期（Howard Hinnant 的 civil_from_days）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

fn json_number(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

fn render_report(results: &[ResultEntry]) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"task\": \"{}\",\n",
        json::escape("资源铁律 M1/C4 测量")
    ));
    out.push_str(&format!("  \"date\": \"{}\",\n", utc_date()));
    out.push_str("  \"platform\": \"windows-amd64\",\n");
    out.push_str("  \"budget\": {\n");
    out.push_str(&format!(
        "    \"peak_rss_mb_per_process\": {},\n",
        json_number(BUDGET_RSS_MB, 0)
    ));
    out.push_str(&format!(
        "    \"source\": \"{}\"\n",
        json::escape("docs/guides/resource-budget.md M1")
    ));
    out.push_str("  },\n");
    out.push_str("  \"measurement\": {\n");
    out.push_str(&format!(
        "    \"method\": \"{}\",\n",
        json::escape("sysinfo 进程 RSS／累计 CPU，50 ms 轮询（ADR-121）")
    ));
    out.push_str(&format!(
        "    \"note\": \"{}\"\n",
        json::escape("仅 Windows 验收平台；跨平台数据未取得（ADR-013）；零样本判为未取得信号")
    ));
    out.push_str("  },\n");
    out.push_str("  \"results\": [\n");
    for (index, item) in results.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"target\": \"{}\",\n",
            json::escape(&item.target)
        ));
        out.push_str(&format!("      \"measured\": {},\n", item.measured));
        out.push_str(&format!("      \"passed\": {},\n", item.passed));
        out.push_str(&format!(
            "      \"wall_s\": {},\n",
            json_number(item.wall_s, 1)
        ));
        out.push_str(&format!("      \"samples\": {},\n", item.samples));
        out.push_str(&format!(
            "      \"peak_rss_mb\": {},\n",
            json_number(item.peak_rss_mb, 1)
        ));
        out.push_str(&format!(
            "      \"cpu_s\": {},\n",
            json_number(item.cpu_s, 2)
        ));
        out.push_str(&format!(
            "      \"within_budget\": {},\n",
            item.within_budget
        ));
        out.push_str(&format!(
            "      \"reason\": \"{}\",\n",
            json::escape(&item.reason)
        ));
        out.push_str(&format!(
            "      \"stdout_tail\": \"{}\"\n",
            json::escape(&item.stdout_tail)
        ));
        out.push_str(if index + 1 == results.len() {
            "    }\n"
        } else {
            "    },\n"
        });
    }
    out.push_str("  ],\n");
    out.push_str("  \"violations\": [");
    let violations: Vec<&str> = results
        .iter()
        .filter(|item| !item.ok())
        .map(|item| item.target.as_str())
        .collect();
    for (index, target) in violations.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("\"{}\"", json::escape(target)));
    }
    out.push_str("]\n}\n");
    out
}

/// 门禁入口：全部达标 0，任一违规 1，参数错误 2。
///
/// # Errors
///
/// 参数非法或报告写盘失败时返回错误文本（调用方以退出码 2 处理）。
pub(crate) fn gate_measure_resources(root: &Path, args: &[String]) -> Result<i32, String> {
    let targets = match parse_targets(args) {
        Ok(targets) => targets,
        Err(message) => {
            eprintln!("{message}");
            return Ok(2);
        }
    };
    let mut results = Vec::new();
    for target in &targets {
        println!("测量 {} …", target.label());
        results.push(measure(root, target));
    }
    let report = render_report(&results);
    let artifacts = root.join("artifacts");
    std::fs::create_dir_all(&artifacts).map_err(|err| format!("创建 artifacts 失败：{err}"))?;
    let path = artifacts.join("resource-report.json");
    let mut file = std::fs::File::create(&path).map_err(|err| format!("写报告失败：{err}"))?;
    file.write_all(report.as_bytes())
        .map_err(|err| format!("写报告失败：{err}"))?;
    for item in &results {
        let status = if item.ok() { "PASS" } else { "FAIL" };
        let detail = if item.measured {
            format!(
                "峰值 RSS {} MB（预算 {} MB），CPU {} s，样本 {}，wall {}s",
                json_number(item.peak_rss_mb, 1),
                json_number(BUDGET_RSS_MB, 0),
                json_number(item.cpu_s, 2),
                item.samples,
                json_number(item.wall_s, 1)
            )
        } else {
            item.reason.clone()
        };
        println!("{status}: {} {detail}", item.target);
    }
    let violations: Vec<&ResultEntry> = results.iter().filter(|item| !item.ok()).collect();
    if !violations.is_empty() {
        println!("FAIL: {} 个目标不达标，禁止落地（铁律）", violations.len());
        return Ok(1);
    }
    println!("全部达标；报告已写入 {}", path.display());
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_validation_accepts_safe_names_and_rejects_metacharacters() {
        assert!(valid_target("session_switch"));
        assert!(valid_target("a1_B2"));
        assert!(!valid_target(""));
        assert!(!valid_target("-leading"));
        assert!(!valid_target("../evil"));
        assert!(!valid_target("has space"));
        assert!(!valid_target(&"a".repeat(TARGET_MAX_LEN + 1)));
    }

    #[test]
    fn parse_targets_defaults_and_repeats() {
        assert_eq!(
            parse_targets(&[]).unwrap(),
            vec![TargetSpec {
                name: "session_switch".to_string(),
                bin: false,
            }]
        );
        let args = vec![
            "--test".to_string(),
            "extreme_scale".to_string(),
            "--test".to_string(),
            "session_switch".to_string(),
        ];
        assert_eq!(
            parse_targets(&args).unwrap(),
            vec![
                TargetSpec {
                    name: "extreme_scale".to_string(),
                    bin: false,
                },
                TargetSpec {
                    name: "session_switch".to_string(),
                    bin: false,
                },
            ]
        );
        assert!(parse_targets(&["--test".to_string()]).is_err());
        assert!(parse_targets(&["--bogus".to_string()]).is_err());
    }

    #[test]
    fn verdict_requires_measured_budget_and_exit_success() {
        let mut item = ResultEntry {
            target: "t".to_string(),
            measured: true,
            passed: true,
            wall_s: 1.0,
            samples: 3,
            peak_rss_mb: 10.0,
            cpu_s: 0.5,
            within_budget: true,
            reason: String::new(),
            stdout_tail: String::new(),
        };
        assert!(item.ok());
        item.measured = false;
        assert!(!item.ok(), "零样本不得判达标");
        item.measured = true;
        item.passed = false;
        assert!(!item.ok(), "测试失败不得判达标");
        item.passed = true;
        item.within_budget = false;
        assert!(!item.ok(), "超预算不得判达标");
    }

    #[test]
    fn report_rendering_contains_schema_and_violations() {
        let results = vec![
            ResultEntry {
                target: "session_switch".to_string(),
                measured: true,
                passed: true,
                wall_s: 12.3,
                samples: 40,
                peak_rss_mb: 45.8,
                cpu_s: 1.25,
                within_budget: true,
                reason: String::new(),
                stdout_tail: String::new(),
            },
            ResultEntry {
                target: "extreme_scale".to_string(),
                measured: false,
                passed: false,
                wall_s: 0.0,
                samples: 0,
                peak_rss_mb: 0.0,
                cpu_s: 0.0,
                within_budget: false,
                reason: "未观测到测试进程（零样本，不得判为达标）".to_string(),
                stdout_tail: String::new(),
            },
        ];
        let report = render_report(&results);
        assert!(report.contains("\"task\": \"资源铁律 M1/C4 测量\""));
        assert!(report.contains("\"peak_rss_mb_per_process\": 512"));
        assert!(report.contains("\"wall_s\": 12.3"));
        assert!(report.contains("\"samples\": 40"));
        assert!(report.contains("\"violations\": [\"extreme_scale\"]"));
        assert!(report.ends_with("}\n"));
        // 结构与 Python `json.dumps(indent=2)` 同形：两空格缩进、键序稳定。
        assert!(report.contains("  \"results\": [\n    {\n"));
    }

    #[test]
    fn bin_targets_parse_and_label() {
        let args = vec!["--bin".to_string(), "whcode".to_string()];
        let targets = parse_targets(&args).expect("解析");
        assert_eq!(
            targets,
            vec![TargetSpec {
                name: "whcode".to_string(),
                bin: true,
            }]
        );
        assert_eq!(targets[0].label(), "bin:whcode");
        let defaults = parse_targets(&[]).expect("默认");
        assert_eq!(defaults[0].label(), "session_switch", "默认仍是集成测试");
        assert!(
            parse_targets(&["--bin".to_string(), "bad name".to_string()]).is_err(),
            "非法目标名必须拒绝"
        );
    }

    #[test]
    fn civil_date_conversion_matches_epoch_and_known_date() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2026-12-05 距 1970-01-01 的天数。
        assert_eq!(civil_from_days(20_792), (2026, 12, 5));
    }
}
