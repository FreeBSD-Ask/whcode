//! 基线基准编排（T027／V-006／R-12；ADR-121／T457）。
//!
//! 等价目标：`.github/scripts/benchmarks/run-baseline.py`。调用
//! `whcode bench baseline` 产出基准 JSON，再补齐测量纪律字段（OS、CPU、内存、工具链、
//! 编译类型、脚本路径与 UTC 时间），落 `artifacts/baseline-<system>-<arch>.json`。
//!
//! 纪律：只记录不判定；取不到的字段写 `[未取得证据]` 标记，不猜测；单机单次样本不构成
//! 预算冻结；不同平台结果不得合并为平均值（R-12）。平台信息用 `sysinfo`（可选特性
//! `bench-measure`，ADR-121）与 PowerShell CIM，零新增依赖。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::json::{self, Json};

const NO_EVIDENCE: &str = "<未取得证据";

fn marker(reason: &str) -> String {
    format!("{NO_EVIDENCE}：{reason}>")
}

fn os_name() -> String {
    match std::env::consts::OS {
        "windows" => "Windows".to_string(),
        "macos" => "Darwin".to_string(),
        "freebsd" => "FreeBSD".to_string(),
        "netbsd" => "NetBSD".to_string(),
        "linux" => "Linux".to_string(),
        other => other.to_string(),
    }
}

pub(crate) fn machine_name() -> String {
    match std::env::consts::ARCH {
        "x86_64" => "AMD64".to_string(),
        "aarch64" => "ARM64".to_string(),
        other => other.to_string(),
    }
}

/// 产物文件名中的平台标识：系统 + 体系结构（小写，避免不同架构互相覆盖）。
fn platform_tag() -> String {
    format!(
        "{}-{}",
        os_name().to_lowercase(),
        machine_name().to_lowercase()
    )
}

fn locate_tool(name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for candidate in [directory.join(name), directory.join(format!("{name}.exe"))] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let candidate = PathBuf::from(home)
        .join(".cargo")
        .join("bin")
        .join(format!("{name}.exe"));
    candidate.is_file().then_some(candidate)
}

/// 运行子进程并收集 stdout／stderr／退出码。`Command::output` 内部并发读两根管道，
/// 不会因输出塞满管道而死锁；超时由 CI job 级 `timeout-minutes` 兜底。
fn run_capture(exe: &Path, args: &[String]) -> (String, String, Option<i32>) {
    match Command::new(exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .env("CARGO_TERM_COLOR", "never")
        .env("NO_COLOR", "1")
        .output()
    {
        Ok(output) => (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.code(),
        ),
        Err(err) => (
            String::new(),
            marker(&format!("启动 {} 失败：{err}", exe.display())),
            None,
        ),
    }
}
/// OS 版本信息：Windows 用 PowerShell CIM；其余平台给缺失标记（本工具验收面为 Windows）。
pub(crate) fn os_version_fields() -> (String, String, String) {
    if std::env::consts::OS != "windows" {
        let missing = marker("本工具只实现了 Windows CIM 探测");
        return (missing.clone(), missing.clone(), missing);
    }
    let script = "(Get-CimInstance Win32_OperatingSystem | Select-Object Caption,Version,BuildNumber | ConvertTo-Json -Compress)";
    let (stdout, stderr, code) = run_capture(
        Path::new("powershell"),
        &[
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            script.to_string(),
        ],
    );
    let text = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    if code != Some(0) {
        let missing = marker("PowerShell CIM 未取得");
        return (missing.clone(), missing.clone(), missing);
    }
    let Ok(value) = json::parse(text.trim()) else {
        let missing = marker("CIM 输出不是合法 JSON");
        return (missing.clone(), missing.clone(), missing);
    };
    let field = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| marker(&format!("CIM 缺少 {key}")))
    };
    let caption = field("Caption");
    let version = field("Version");
    let build = field("BuildNumber");
    let os_version = format!("{caption} {version}");
    let os_platform = format!("{caption} {version}（build {build}）");
    (os_version, build, os_platform)
}

fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil_from_days(days);
    let in_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        in_day / 3_600,
        (in_day % 3_600) / 60,
        in_day % 60
    )
}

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

/// CPU 与内存（sysinfo）：型号取首个 CPU brand，核数取物理／逻辑，内存取总字节。
fn cpu_memory_fields() -> (Json, Json) {
    let system = match sysinfo::System::new() {
        Ok(mut system) => {
            system.refresh_cpu_all();
            system.refresh_memory();
            system
        }
        Err(err) => {
            let missing = marker(&format!("sysinfo 初始化失败：{err}"));
            return (
                Json::Object(
                    [
                        ("model".to_string(), Json::String(missing.clone())),
                        ("cores_physical".to_string(), Json::Null),
                        ("cores_logical".to_string(), Json::Null),
                        ("evidence".to_string(), Json::String(missing.clone())),
                    ]
                    .into_iter()
                    .collect(),
                ),
                Json::Object(
                    [
                        ("total_bytes".to_string(), Json::Null),
                        ("evidence".to_string(), Json::String(missing)),
                    ]
                    .into_iter()
                    .collect(),
                ),
            );
        }
    };
    let cpus = system.cpus();
    let model = cpus
        .first()
        .map(|cpu| cpu.brand().trim().to_string())
        .filter(|brand| !brand.is_empty())
        .unwrap_or_else(|| marker("sysinfo 未取得 CPU 型号"));
    let logical = cpus.len();
    let physical = sysinfo::System::physical_core_count();
    let cpu = Json::Object(
        [
            ("model".to_string(), Json::String(model)),
            (
                "cores_physical".to_string(),
                physical.map_or(Json::Null, |count| Json::Number(count.to_string())),
            ),
            (
                "cores_logical".to_string(),
                if logical == 0 {
                    Json::Null
                } else {
                    Json::Number(logical.to_string())
                },
            ),
            (
                "evidence".to_string(),
                Json::String(
                    "sysinfo 0.40.5（brand／physical_core_count／cpus，ADR-121）".to_string(),
                ),
            ),
        ]
        .into_iter()
        .collect(),
    );
    let total = system.total_memory();
    let memory = Json::Object(
        [
            (
                "total_bytes".to_string(),
                if total == 0 {
                    Json::String(marker("sysinfo total_memory 返回 0"))
                } else {
                    Json::Number(total.to_string())
                },
            ),
            (
                "evidence".to_string(),
                Json::String("sysinfo 0.40.5 total_memory（ADR-121）".to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    (cpu, memory)
}

/// 工具链：`rustc -vV` 的首行、release 与 host。
fn toolchain_fields() -> (String, String, String) {
    let Some(rustc) = locate_tool("rustc") else {
        let missing = marker("rustc 不在 PATH 与已知路径");
        return (missing.clone(), missing.clone(), missing);
    };
    let (stdout, stderr, code) = run_capture(&rustc, &["-vV".to_string()]);
    let text = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    if code != Some(0) || text.trim().is_empty() {
        let missing = marker(&format!("rustc -vV 无有效输出（退出码 {code:?}）"));
        return (missing.clone(), missing.clone(), missing);
    }
    let lines: Vec<&str> = text.lines().collect();
    let first = lines
        .iter()
        .find(|line| !line.trim().is_empty())
        .map_or("", |line| *line)
        .to_string();
    let field = |prefix: &str| {
        lines
            .iter()
            .find_map(|line| line.strip_prefix(prefix))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| marker(&format!("rustc -vV 缺少 {prefix} 字段")))
    };
    (first, field("release:"), field("host:"))
}

/// 把测量纪律字段并入 `measurement_discipline`（字段名与 Python 版一致）。
fn inject_discipline(
    discipline: &mut std::collections::BTreeMap<String, Json>,
    cargo: &Path,
    command_line: &str,
) {
    let (os_version, os_release, os_platform) = os_version_fields();
    let (cpu, memory) = cpu_memory_fields();
    let (rust_toolchain, rustc_release, rustc_host) = toolchain_fields();

    let old_generated = discipline
        .get("generated_at_utc")
        .cloned()
        .unwrap_or(Json::Null);
    let observed_profile = discipline
        .get("build_profile")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();

    let mut set = |key: &str, value: Json| {
        discipline.insert(key.to_string(), value);
    };
    set("os_name", Json::String(os_name()));
    set("os_version", Json::String(os_version));
    set("os_release", Json::String(os_release));
    set("os_platform", Json::String(os_platform));
    set("machine", Json::String(machine_name()));
    set(
        "os_evidence",
        Json::String(
            "PowerShell Get-CimInstance Win32_OperatingSystem；std::env::consts（os／arch）"
                .to_string(),
        ),
    );
    set("cpu", cpu);
    set("memory", memory);
    set("rust_toolchain", Json::String(rust_toolchain));
    set("rustc_release", Json::String(rustc_release));
    set("rustc_host", Json::String(rustc_host));
    set("bench_report_generated_at_utc", old_generated);
    set("build_profile", Json::String("release".to_string()));
    if observed_profile != "release" {
        set(
            "build_profile_note",
            Json::String(format!(
                "二进制自报 build_profile={observed_profile}，与工具调用的 --release 不一致；不得据此推断优化级别"
            )),
        );
    }
    set(
        "script_path",
        Json::String("crates/whcode-dev/src/bin/xtask/run_baseline.rs（T457 迁 Rust）".to_string()),
    );
    set("generated_at_utc", Json::String(utc_now()));
    set("command_line", Json::String(command_line.to_string()));
    set(
        "cargo_executable",
        Json::String(cargo.display().to_string()),
    );
    set(
        "platform_separation_note",
        Json::String(
            "单平台单机单次样本；不同平台结果不得合并为平均值，且不构成性能预算冻结（R-12）"
                .to_string(),
        ),
    );
}

fn string_field<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

fn number_field(value: &Json, key: &str) -> String {
    match value.get(key) {
        Some(Json::Number(text)) => text.clone(),
        _ => "None".to_string(),
    }
}

/// 门禁入口：成功 0；基准命令失败返回其退出码（>0）或 2；参数错误 2。
///
/// 可选 `--bench-exe <路径>`：直接运行既有基线二进制（跳过 `cargo run --release`），
/// 仅用于本机诊断与等价对照；CI 不带该参数。
///
/// # Errors
///
/// 参数非法时返回错误文本。
pub(crate) fn gate_run_baseline(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut bench_exe: Option<PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--bench-exe" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("--bench-exe 缺少路径参数");
                    return Ok(2);
                };
                bench_exe = Some(PathBuf::from(value));
                index += 2;
            }
            other => {
                eprintln!("未知参数：{other}");
                return Ok(2);
            }
        }
    }
    let artifacts = root.join("artifacts");
    std::fs::create_dir_all(&artifacts).map_err(|err| format!("创建 artifacts 失败：{err}"))?;
    let out_name = format!("baseline-{}.json", platform_tag());
    let out_file = artifacts.join(&out_name);
    let _cleanup = std::fs::remove_file(&out_file);

    let Some(cargo) = locate_tool("cargo") else {
        eprintln!("{NO_EVIDENCE}：cargo 不在 PATH 与已知路径；无法执行基线测量>");
        return Ok(2);
    };
    let using_exe = bench_exe.is_some();
    let (bench, bench_args) = if let Some(exe) = bench_exe {
        (
            exe,
            vec![
                "bench".to_string(),
                "baseline".to_string(),
                "--out".to_string(),
                out_file.display().to_string(),
            ],
        )
    } else {
        (
            cargo.clone(),
            vec![
                "run".to_string(),
                "--release".to_string(),
                "-p".to_string(),
                "whcode-bin".to_string(),
                "--".to_string(),
                "bench".to_string(),
                "baseline".to_string(),
                "--out".to_string(),
                out_file.display().to_string(),
            ],
        )
    };
    println!("执行：{} {}", bench.display(), bench_args.join(" "));
    let (stdout, stderr, code) = run_capture(&bench, &bench_args);
    if !stdout.is_empty() {
        print!("{stdout}");
    }
    if !stderr.is_empty() {
        eprint!("{stderr}");
    }
    match code {
        Some(0) => {}
        Some(value) => {
            eprintln!("基准命令失败（退出码 {value}）");
            return Ok(if value > 0 { value } else { 2 });
        }
        None => {
            eprintln!("基准命令未正常退出");
            return Ok(2);
        }
    }

    let text = match std::fs::read_to_string(&out_file) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("读取基准产物失败：{err}");
            return Ok(2);
        }
    };
    let mut report = match json::parse(&text) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("基准产物不是合法 JSON：{err}");
            return Ok(2);
        }
    };
    let Json::Object(ref mut map) = report else {
        eprintln!("基准产物顶层不是对象");
        return Ok(2);
    };
    let Some(Json::Object(discipline)) = map.get_mut("measurement_discipline") else {
        eprintln!("基准产物缺少 measurement_discipline 字段块");
        return Ok(2);
    };
    let command_line = if using_exe {
        format!(
            "{} bench baseline --out artifacts/{out_name}",
            bench.display()
        )
    } else {
        format!("cargo run --release -p whcode-bin -- bench baseline --out artifacts/{out_name}")
    };
    inject_discipline(discipline, &cargo, &command_line);

    let rendered = format!("{}\n", json::to_pretty(&report));
    let mut file = std::fs::File::create(&out_file).map_err(|err| format!("写产物失败：{err}"))?;
    file.write_all(rendered.as_bytes())
        .map_err(|err| format!("写产物失败：{err}"))?;

    let discipline = report
        .get("measurement_discipline")
        .cloned()
        .unwrap_or(Json::Null);
    let aggregate = report.get("aggregate").cloned().unwrap_or(Json::Null);
    let latency = aggregate.get("latency_us").cloned().unwrap_or(Json::Null);
    let database_parameters = discipline
        .get("database_parameters")
        .cloned()
        .unwrap_or(Json::Null);
    println!();
    println!("产物：artifacts/{out_name}");
    println!(
        "OS：{} {}",
        string_field(&discipline, "os_name").unwrap_or("None"),
        string_field(&discipline, "os_version").unwrap_or("None")
    );
    println!(
        "CPU：{}（逻辑核 {}）",
        discipline
            .get("cpu")
            .and_then(|cpu| string_field(cpu, "model"))
            .unwrap_or("None"),
        discipline
            .get("cpu")
            .and_then(|cpu| cpu.get("cores_logical"))
            .map_or("None".to_string(), |value| match value {
                Json::Number(text) => text.clone(),
                _ => "None".to_string(),
            })
    );
    println!(
        "内存：{} 字节",
        discipline
            .get("memory")
            .and_then(|memory| memory.get("total_bytes"))
            .map_or("None".to_string(), |value| match value {
                Json::Number(text) => text.clone(),
                _ => "None".to_string(),
            })
    );
    println!(
        "工具链：{} / {}",
        string_field(&discipline, "rustc_release").unwrap_or("None"),
        string_field(&discipline, "rustc_host").unwrap_or("None")
    );
    println!(
        "编译类型：{}",
        string_field(&discipline, "build_profile").unwrap_or("None")
    );
    println!(
        "DuckDB 引擎：{}",
        string_field(&report, "duckdb_engine_version").unwrap_or("None")
    );
    println!(
        "数据库参数：memory_limit={}，threads={}",
        database_parameters
            .get("memory_limit")
            .and_then(Json::as_str)
            .unwrap_or("None"),
        database_parameters
            .get("threads")
            .map_or("None".to_string(), |value| match value {
                Json::Number(text) => text.clone(),
                _ => "None".to_string(),
            })
    );
    println!(
        "吞吐中位数：{} 条/秒",
        number_field(&aggregate, "throughput_events_per_second_median")
    );
    println!(
        "提交延迟（microseconds）：p50={}，p95={}，p99={}，样本={}",
        number_field(&latency, "p50"),
        number_field(&latency, "p95"),
        number_field(&latency, "p99"),
        number_field(&latency, "sample_count")
    );
    let db_bytes: Vec<String> = report
        .get("runs")
        .and_then(Json::as_array)
        .map(|runs| {
            runs.iter()
                .map(|run| number_field(run, "db_bytes"))
                .collect()
        })
        .unwrap_or_default();
    println!("数据库文件字节数（每次重复）：[{}]", db_bytes.join(", "));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_names_are_snake_case_tags() {
        let tag = platform_tag();
        assert!(tag.contains('-'));
        assert_eq!(tag, tag.to_lowercase());
        assert!(!os_name().is_empty());
        assert!(!machine_name().is_empty());
    }

    #[test]
    fn discipline_injection_sets_contract_fields() {
        let mut discipline = std::collections::BTreeMap::new();
        discipline.insert(
            "generated_at_utc".to_string(),
            Json::String("2026-01-01T00:00:00Z".to_string()),
        );
        discipline.insert(
            "build_profile".to_string(),
            Json::String("debug".to_string()),
        );
        let cargo = Path::new("cargo");
        inject_discipline(
            &mut discipline,
            cargo,
            "cargo run --release -p whcode-bin -- bench baseline --out artifacts/baseline-x.json",
        );
        for key in [
            "os_name",
            "os_version",
            "cpu",
            "memory",
            "rust_toolchain",
            "build_profile",
            "script_path",
            "generated_at_utc",
            "command_line",
            "cargo_executable",
            "platform_separation_note",
        ] {
            assert!(discipline.contains_key(key), "缺少字段 {key}");
        }
        assert_eq!(
            discipline.get("build_profile").and_then(Json::as_str),
            Some("release")
        );
        assert!(
            discipline.contains_key("build_profile_note"),
            "自报 debug 时必须写不一致说明"
        );
        assert_eq!(
            discipline
                .get("bench_report_generated_at_utc")
                .and_then(Json::as_str),
            Some("2026-01-01T00:00:00Z")
        );
    }

    #[test]
    fn missing_values_use_explicit_marker() {
        let text = marker("某字段未取得");
        assert!(text.starts_with(NO_EVIDENCE));
        assert!(text.ends_with('>'));
    }

    #[test]
    fn utc_timestamp_shape_is_iso_z() {
        let stamp = utc_now();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[10..11], "T");
    }
}
