//! 构建进程树峰值内存采样（ADR-149 后续收口；可选特性 `bench-measure`）。
//!
//! 包裹任意子命令，用 `sysinfo` 每 100 ms 采样直接子进程及其全部后代的 RSS，
//! 产出带测量口径与决策准则的 JSON 证据（ISO/IEC/IEEE 15939:2017 测量信息模型）。
//!
//! 信号链纪律：**零样本不等于达标**——未观测到子进程时 `measured: false` 并返回退出码 2；
//! 子进程失败时透传其真实退出码并仍写出 JSON，绝不以采样的成功掩盖构建失败。
//!
//! 用法：`whcode-xtask peak-memory --label <标签> --out <仓库内相对路径> -- <命令> [参数...]`

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::json;

/// 默认采样间隔（毫秒）。
const DEFAULT_INTERVAL_MS: u64 = 100;
/// 允许的采样间隔范围（毫秒）。
const MIN_INTERVAL_MS: u64 = 10;
const MAX_INTERVAL_MS: u64 = 5_000;
/// 标签最大长度（只允许可归因的 ASCII 标识）。
const LABEL_MAX_LEN: usize = 64;
/// 报告 schema 版本。
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
struct Spec {
    label: String,
    out: PathBuf,
    interval_ms: u64,
    command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Sample {
    /// 进程树内各进程 RSS 之和（字节；共享页不去重）。
    tree_rss_bytes: u64,
    /// 进程树内单进程 RSS 最大值（字节）。
    process_rss_bytes: u64,
    /// 单进程 RSS 峰值对应的进程名。
    process_name: String,
    /// 进程树内进程数。
    process_count: usize,
    /// 进程树内累计 CPU 时间之和（毫秒）。
    cpu_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    measured: bool,
    exit_code: i32,
    wall_s: f64,
    samples: u64,
    peak_tree_rss_mb: f64,
    peak_process_rss_mb: f64,
    peak_process_name: String,
    peak_process_count: usize,
    cpu_s: f64,
    effective_interval_ms: u64,
}

/// 解析参数：`--label <标签> --out <相对路径> [--interval-ms <N>] -- <命令> [参数...]`。
fn parse_args(args: &[String]) -> Result<Spec, String> {
    let mut label: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut interval_ms = DEFAULT_INTERVAL_MS;
    let mut command: Vec<String> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--" => {
                command = args[index + 1..].to_vec();
                break;
            }
            "--label" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--label 缺少取值".to_string())?;
                if value.is_empty()
                    || value.len() > LABEL_MAX_LEN
                    || !value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err(format!(
                        "非法标签 {value:?}（1—{LABEL_MAX_LEN} 位 ASCII 字母、数字、下划线或连字符）"
                    ));
                }
                label = Some(value.clone());
                index += 2;
            }
            "--out" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--out 缺少取值".to_string())?;
                let path = PathBuf::from(value);
                if value.is_empty()
                    || path.is_absolute()
                    || path
                        .components()
                        .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
                {
                    return Err(format!("--out 必须是仓库内相对路径：{value:?}"));
                }
                out = Some(path);
                index += 2;
            }
            "--interval-ms" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--interval-ms 缺少取值".to_string())?;
                interval_ms = value
                    .parse::<u64>()
                    .map_err(|_| format!("非法采样间隔：{value:?}"))?;
                if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&interval_ms) {
                    return Err(format!(
                        "采样间隔须在 {MIN_INTERVAL_MS}—{MAX_INTERVAL_MS} ms 之间：{interval_ms}"
                    ));
                }
                index += 2;
            }
            other => return Err(format!("未知参数：{other}（命令须置于 -- 之后）")),
        }
    }
    let label = label.ok_or_else(|| "缺少 --label".to_string())?;
    let out = out.ok_or_else(|| "缺少 --out".to_string())?;
    if command.is_empty() || command[0].is_empty() {
        return Err("-- 之后须给出被包裹的命令".to_string());
    }
    Ok(Spec {
        label,
        out,
        interval_ms,
        command,
    })
}

/// 从全量进程快照中按父子关系求根进程树的内存与 CPU 指标。
///
/// `nodes` 为 `(pid, parent_pid, rss_bytes, cpu_ms, name)`；使用 `HashSet` 去重与
/// 已访问集，避免环或重复父边导致死循环或重复计数。找不到根 pid 时返回 `None`。
fn tree_sample(nodes: &[(u32, Option<u32>, u64, u64, &str)], root: u32) -> Option<Sample> {
    let mut by_parent: HashMap<u32, Vec<(u32, u64, u64, &str)>> = HashMap::new();
    let mut root_node: Option<(u64, u64, &str)> = None;
    for &(pid, parent, rss, cpu, name) in nodes {
        if pid == root {
            root_node = Some((rss, cpu, name));
        } else if let Some(parent) = parent {
            by_parent
                .entry(parent)
                .or_default()
                .push((pid, rss, cpu, name));
        }
    }
    let (root_rss, root_cpu, root_name) = root_node?;
    let mut visited = std::collections::HashSet::new();
    visited.insert(root);
    let mut queue = VecDeque::new();
    queue.push_back((root, root_rss, root_cpu, root_name));
    let mut tree_rss_bytes = 0_u64;
    let mut cpu_ms = 0_u64;
    let mut process_count = 0_usize;
    let mut process_rss_bytes = 0_u64;
    let mut process_name = root_name.to_string();
    while let Some((pid, rss, cpu, name)) = queue.pop_front() {
        tree_rss_bytes = tree_rss_bytes.saturating_add(rss);
        cpu_ms = cpu_ms.saturating_add(cpu);
        process_count += 1;
        if rss >= process_rss_bytes {
            process_rss_bytes = rss;
            process_name = name.to_string();
        }
        if let Some(children) = by_parent.get(&pid) {
            for &(child_pid, child_rss, child_cpu, child_name) in children {
                if visited.insert(child_pid) {
                    queue.push_back((child_pid, child_rss, child_cpu, child_name));
                }
            }
        }
    }
    Some(Sample {
        tree_rss_bytes,
        process_rss_bytes,
        process_name,
        process_count,
        cpu_ms,
    })
}

/// 按父子关系收集根进程的全部后代 pid（含防环）。
fn collect_tree_pids(parents: &[(u32, Option<u32>)], root: u32) -> Vec<sysinfo::Pid> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, parent) in parents {
        if let Some(parent) = parent {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut visited = std::collections::HashSet::new();
    visited.insert(root);
    let mut queue = VecDeque::new();
    queue.push_back(root);
    let mut pids = vec![sysinfo::Pid::from_u32(root)];
    while let Some(pid) = queue.pop_front() {
        if let Some(list) = children.get(&pid) {
            for &child in list {
                if visited.insert(child) {
                    pids.push(sysinfo::Pid::from_u32(child));
                    queue.push_back(child);
                }
            }
        }
    }
    pids
}

/// 采样根进程树：先枚举进程列表与父子关系，再只对树内进程刷新内存与 CPU。
///
/// 全量内存／CPU 查询在 Windows 上随进程数线性变慢（实测 452 进程时退化到约 1 s/帧）；
/// 定向刷新将有效采样间隔拉回标称值，避免采样器自身成为构建负载。
fn read_tree_sample(root_pid: u32, system: &mut sysinfo::System) -> Option<Sample> {
    // remove_dead_processes=true：必须移除已退出进程的陈旧条目，否则其旧 parent
    // 会把无关或已消亡进程挂入树内，造成进程数与 RSS 总和虚高（2027-01-02 实测发现）。
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let parents: Vec<(u32, Option<u32>)> = system
        .processes()
        .iter()
        .map(|(pid, process)| (pid.as_u32(), process.parent().map(|p| p.as_u32())))
        .collect();
    let pids = collect_tree_pids(&parents, root_pid);
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&pids),
        false,
        sysinfo::ProcessRefreshKind::nothing()
            .with_memory()
            .with_cpu(),
    );
    let nodes: Vec<(u32, Option<u32>, u64, u64, String)> = pids
        .iter()
        .filter_map(|pid| system.process(*pid))
        .map(|process| {
            (
                process.pid().as_u32(),
                process.parent().map(|p| p.as_u32()),
                process.memory(),
                process.accumulated_cpu_time(),
                process.name().to_string_lossy().into_owned(),
            )
        })
        .collect();
    let refs: Vec<(u32, Option<u32>, u64, u64, &str)> = nodes
        .iter()
        .map(|(pid, parent, rss, cpu, name)| (*pid, *parent, *rss, *cpu, name.as_str()))
        .collect();
    tree_sample(&refs, root_pid)
}

/// 实测平均采样间隔（毫秒）：wall_s / samples；零样本返回 0。
fn effective_interval_ms(wall_s: f64, samples: u64) -> u64 {
    if samples == 0 {
        return 0;
    }
    ((wall_s * 1_000.0) / samples as f64).round() as u64
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn utc_timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let time_of_day = seconds % 86_400;
    let date = civil_from_days(days);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        date,
        time_of_day / 3_600,
        (time_of_day % 3_600) / 60,
        time_of_day % 60
    )
}

/// 天数（Unix epoch 起）→ 公历日期（Howard Hinnant 的 civil_from_days）。
fn civil_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn render_report(spec: &Spec, snapshot: &Snapshot) -> String {
    let mut command = String::new();
    for (index, part) in spec.command.iter().enumerate() {
        if index > 0 {
            command.push(' ');
        }
        command.push_str(&json::escape(part));
    }
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"schema_version\": {SCHEMA_VERSION},\n"));
    out.push_str(&format!(
        "  \"task\": \"{}\",\n",
        json::escape("ADR-149 构建峰值内存采样")
    ));
    out.push_str(&format!(
        "  \"label\": \"{}\",\n",
        json::escape(&spec.label)
    ));
    out.push_str(&format!(
        "  \"timestamp_utc\": \"{}\",\n",
        json::escape(&utc_timestamp())
    ));
    out.push_str(&format!("  \"measured\": {},\n", snapshot.measured));
    out.push_str(&format!("  \"exit_code\": {},\n", snapshot.exit_code));
    out.push_str(&format!("  \"command\": \"{command}\",\n"));
    out.push_str(&format!(
        "  \"wall_s\": {},\n",
        json_number(snapshot.wall_s, 1)
    ));
    out.push_str(&format!("  \"samples\": {},\n", snapshot.samples));
    out.push_str(&format!(
        "  \"sampling_interval_ms\": {},\n",
        spec.interval_ms
    ));
    out.push_str(&format!(
        "  \"effective_interval_ms\": {},\n",
        snapshot.effective_interval_ms
    ));
    out.push_str(&format!(
        "  \"peak_tree_rss_mb\": {},\n",
        json_number(snapshot.peak_tree_rss_mb, 1)
    ));
    out.push_str(&format!(
        "  \"peak_process_rss_mb\": {},\n",
        json_number(snapshot.peak_process_rss_mb, 1)
    ));
    out.push_str(&format!(
        "  \"peak_process_name\": \"{}\",\n",
        json::escape(&snapshot.peak_process_name)
    ));
    out.push_str(&format!(
        "  \"peak_process_count\": {},\n",
        snapshot.peak_process_count
    ));
    out.push_str(&format!(
        "  \"cpu_s\": {},\n",
        json_number(snapshot.cpu_s, 2)
    ));
    out.push_str(&format!(
        "  \"host\": {{\"os\": \"{}\", \"arch\": \"{}\"}},\n",
        json::escape(std::env::consts::OS),
        json::escape(std::env::consts::ARCH)
    ));
    out.push_str(&format!(
        "  \"method\": \"{}\",\n",
        json::escape("sysinfo 进程树 RSS 总和与单进程最大值；每帧移除已退出进程并只定向刷新树内内存/CPU，按标称间隔轮询；effective_interval_ms 为实测平均间隔（wall_s/samples）；cpu_s 为最后一帧树内累计 CPU 总和而非全程累计；共享页不去重")
    ));
    out.push_str(&format!(
        "  \"decision_criterion\": \"{}\"\n",
        json::escape("measured=true 且 exit_code=0 才算有效证据；本工具不作阈值判定，profile 复审条件见 ADR-149 §8 第 4 条")
    ));
    out.push_str("}\n");
    out
}

fn json_number(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

/// 零样本时返回 2（未取得信号），否则透传被包裹进程的真实退出码。
fn result_exit_code(measured: bool, child_code: i32) -> i32 {
    if measured { child_code } else { 2 }
}

fn run(spec: &Spec, root: &Path) -> Result<Snapshot, String> {
    let mut child = Command::new(&spec.command[0])
        .args(&spec.command[1..])
        .current_dir(root)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| format!("启动命令失败：{err}"))?;
    let root_pid = child.id();
    let mut system = sysinfo::System::new().map_err(|err| format!("系统信息初始化失败：{err}"))?;
    let interval = Duration::from_millis(spec.interval_ms);
    let started = Instant::now();
    let mut peak_tree = 0_u64;
    let mut peak_process = 0_u64;
    let mut peak_process_name = String::new();
    let mut peak_process_count = 0_usize;
    let mut cpu_ms = 0_u64;
    let mut samples = 0_u64;
    let mut last_sample: Option<Sample> = None;

    loop {
        if let Some(sample) = read_tree_sample(root_pid, &mut system) {
            samples += 1;
            peak_tree = peak_tree.max(sample.tree_rss_bytes);
            if sample.process_rss_bytes >= peak_process {
                peak_process = sample.process_rss_bytes;
                peak_process_name = sample.process_name.clone();
            }
            peak_process_count = peak_process_count.max(sample.process_count);
            cpu_ms = sample.cpu_ms;
            last_sample = Some(sample);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let mib = 1024.0 * 1024.0;
                let wall_s = round1(started.elapsed().as_secs_f64());
                return Ok(Snapshot {
                    measured: samples > 0,
                    exit_code: status.code().unwrap_or(-1),
                    wall_s,
                    samples,
                    peak_tree_rss_mb: round1(peak_tree as f64 / mib),
                    peak_process_rss_mb: round1(peak_process as f64 / mib),
                    peak_process_name,
                    peak_process_count,
                    cpu_s: round2(cpu_ms as f64 / 1000.0),
                    effective_interval_ms: effective_interval_ms(wall_s, samples),
                });
            }
            Ok(None) => std::thread::sleep(interval),
            Err(err) => {
                let _killed = child.kill();
                let _waited = child.wait();
                return Err(format!("等待子进程失败：{err}；最后一帧：{last_sample:?}"));
            }
        }
    }
}

/// 门禁入口：正常返回被包裹进程退出码；零样本或参数／写盘错误返回 2。
pub(crate) fn gate_peak_memory(root: &Path, args: &[String]) -> Result<i32, String> {
    let spec = match parse_args(args) {
        Ok(spec) => spec,
        Err(message) => {
            eprintln!("{message}");
            return Ok(2);
        }
    };
    let out_path = root.join(&spec.out);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建报告目录失败：{err}"))?;
    }
    let snapshot = match run(&spec, root) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            eprintln!("{err}");
            return Ok(2);
        }
    };
    let report = render_report(&spec, &snapshot);
    let mut file = std::fs::File::create(&out_path).map_err(|err| format!("写报告失败：{err}"))?;
    file.write_all(report.as_bytes())
        .map_err(|err| format!("写报告失败：{err}"))?;
    if snapshot.measured {
        println!(
            "峰值内存[{}]：进程树 {} MB，单进程 {} MB（{}），进程数 {}，样本 {}，wall {}s，退出码 {}",
            spec.label,
            json_number(snapshot.peak_tree_rss_mb, 1),
            json_number(snapshot.peak_process_rss_mb, 1),
            snapshot.peak_process_name,
            snapshot.peak_process_count,
            snapshot.samples,
            json_number(snapshot.wall_s, 1),
            snapshot.exit_code
        );
        println!("报告已写入 {}", out_path.display());
    } else {
        eprintln!(
            "未观测到被包裹进程（零样本，不得判为达标）；报告已写入 {}",
            out_path.display()
        );
    }
    Ok(result_exit_code(snapshot.measured, snapshot.exit_code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parse_args_accepts_valid_spec_and_rejects_invalid() {
        let spec = parse_args(&args(&[
            "--label",
            "release-amd64",
            "--out",
            "artifacts/peak.json",
            "--interval-ms",
            "50",
            "--",
            "cargo",
            "build",
            "--release",
        ]))
        .expect("合法参数");
        assert_eq!(spec.label, "release-amd64");
        assert_eq!(spec.out, PathBuf::from("artifacts/peak.json"));
        assert_eq!(spec.interval_ms, 50);
        assert_eq!(spec.command, args(&["cargo", "build", "--release"]));
        assert!(parse_args(&args(&["--label", "x", "--out", "a.json", "--"])).is_err());
        assert!(
            parse_args(&args(&[
                "--label",
                "bad label",
                "--out",
                "a.json",
                "--",
                "cargo"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--label",
                "x",
                "--out",
                "../a.json",
                "--",
                "cargo"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--label",
                "x",
                "--out",
                "a.json",
                "--interval-ms",
                "1",
                "--",
                "cargo"
            ]))
            .is_err()
        );
        assert!(parse_args(&args(&["--label", "x", "--out", "a.json", "cargo"])).is_err());
    }

    #[test]
    fn tree_sample_sums_only_descendants_and_handles_cycles() {
        let nodes = [
            (10, Some(1), 100, 50, "cargo"),
            (11, Some(10), 200, 30, "rustc"),
            (12, Some(11), 150, 20, "cc1"),
            (99, Some(1), 999, 999, "unrelated"),
        ];
        // 人为制造 11 -> 12 -> 13 -> 11 的父子环，验证已访问集阻止无限循环与重复计数。
        let cyclic = [
            (10, Some(1), 100, 50, "cargo"),
            (11, Some(10), 200, 30, "rustc"),
            (12, Some(11), 150, 20, "cc1"),
            (13, Some(12), 10, 5, "ld"),
            (11, Some(13), 200, 30, "rustc"),
        ];
        let sample = tree_sample(&nodes, 10).expect("根进程存在");
        assert_eq!(sample.tree_rss_bytes, 450);
        assert_eq!(sample.process_rss_bytes, 200);
        assert_eq!(sample.process_name, "rustc");
        assert_eq!(sample.process_count, 3);
        assert_eq!(sample.cpu_ms, 100);
        let cycle_sample = tree_sample(&cyclic, 10).expect("根进程存在");
        assert_eq!(cycle_sample.tree_rss_bytes, 460);
        assert_eq!(cycle_sample.process_count, 4);
        assert!(tree_sample(&nodes, 404).is_none());
    }

    #[test]
    fn exit_code_is_transparent_only_when_measured() {
        assert_eq!(result_exit_code(true, 0), 0);
        assert_eq!(result_exit_code(true, 101), 101);
        assert_eq!(result_exit_code(false, 0), 2);
    }

    #[test]
    fn report_renders_schema_and_decision_criterion() {
        let spec = parse_args(&args(&[
            "--label",
            "release-amd64",
            "--out",
            "artifacts/peak.json",
            "--",
            "cargo",
            "build",
        ]))
        .expect("合法参数");
        let snapshot = Snapshot {
            measured: true,
            exit_code: 0,
            wall_s: 12.3,
            samples: 123,
            peak_tree_rss_mb: 1024.5,
            peak_process_rss_mb: 900.1,
            peak_process_name: "rustc".to_string(),
            peak_process_count: 4,
            cpu_s: 20.15,
            effective_interval_ms: 100,
        };
        let report = render_report(&spec, &snapshot);
        assert!(report.contains("\"schema_version\": 1"));
        assert!(report.contains("\"measured\": true"));
        assert!(report.contains("\"exit_code\": 0"));
        assert!(report.contains("\"effective_interval_ms\": 100"));
        assert!(report.contains("\"peak_tree_rss_mb\": 1024.5"));
        assert!(report.contains("\"command\": \"cargo build\""));
        assert!(report.contains("decision_criterion"));
    }

    #[test]
    fn effective_interval_discloses_actual_polling_rate() {
        assert_eq!(effective_interval_ms(623.4, 582), 1071);
        assert_eq!(effective_interval_ms(1.0, 10), 100);
        assert_eq!(effective_interval_ms(0.0, 0), 0);
    }

    #[test]
    fn collect_tree_pids_excludes_unrelated_and_breaks_cycles() {
        let parents = [
            (10, Some(1)),
            (11, Some(10)),
            (12, Some(11)),
            (13, Some(12)),
            (11, Some(13)),
            (99, Some(1)),
        ];
        let pids: Vec<u32> = collect_tree_pids(&parents, 10)
            .iter()
            .map(|pid| pid.as_u32())
            .collect();
        assert_eq!(pids, vec![10, 11, 12, 13]);
    }

    #[test]
    fn civil_date_matches_known_epoch_dates() {
        assert_eq!(civil_from_days(0), "1970-01-01");
        assert_eq!(civil_from_days(20_792), "2026-12-05");
    }
}
