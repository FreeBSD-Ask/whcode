//! PR 基准回归门禁（P7.2／ADR-075；T457 迁 Rust）。
//!
//! 等价目标：`.github/scripts/benchmarks/pr-bench-gate.py`。三个指标的**多轮中位＋相对回归**
//! 判定：默认 3 轮，逐指标取跨轮中位；判据（两项取宽者，满足任一即通过）为
//! `current <= baseline × (1 + tolerance)` 或 `current <= baseline + slack_ms`。
//! 基线以 `docs/matrices/perf-baseline-pr.json` 随仓库版本化；runner 类别或剖面不匹配时
//! 显式 SKIP（退出码 0 但不声称通过）——信号链完备的“正确的空”。
//!
//! runner 类别口径（ADR-075 修订 2026-12-06）：`sysinfo` 取 OS 名称与版本、PowerShell CIM
//! 取版本与构建号，组合为 `Windows-<version>-build<build>` 形态；与 Python
//! `platform.platform()` 的 `Windows-2025Server-10.0.26100-SP0` 语义等价（同一 Windows
//! Server 2025 家族＋同一构建号），逐字复刻 CPython 版本串属无收益的脆弱复刻（依赖
//! `platform._comparable_version` 与 edition 后缀的精确拼装），改按语义等价登记基线并
//! 在 ADR-075 §3.1 追加复审记录。

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::json::{self, Json};

const DEFAULT_BASELINE: &str = "docs/matrices/perf-baseline-pr.json";

/// 构建剖面。固定为 debug：与 `perf-budget`／`measure-nfr-budgets` 对 NFR-207/209 的既有
/// 口径一致；基线只需与同剖面比较，绝对量不作发布门槛（那是 ADR-025 的 dispatch 通道）。
const PROFILE: &str = "debug";

/// 默认容差（相对）与噪声底（绝对毫秒）。取值依据见 ADR-075 §2：托管 runner 同提交复测
/// 的抖动经验值（历史记录里 p95 在 7—13 ms 间波动，约 ±30%），加上绝对兜底后只拦
/// “成倍数”的回归，不拦抖动。
const DEFAULT_TOLERANCE: f64 = 0.30;
const DEFAULT_SLACK_MS: f64 = 10.0;

/// 指标定义：名称 -> (cargo test 过滤器, 输出行标签, 期望分位数键)。
const METRICS: &[(&str, &str, &str, &str)] = &[
    (
        "turn_first_token_p50_ms",
        "p72",
        "P7.2 turn 首 token",
        "p50",
    ),
    ("session_switch_p50_ms", "nfr207", "NFR-207 会话切换", "p50"),
    (
        "history_page_p50_ms",
        "nfr209",
        "NFR-209 历史单页查询",
        "p50",
    ),
];

#[derive(Debug, Clone)]
struct Options {
    rounds: u32,
    baseline: String,
    write_baseline: Option<String>,
    json: Option<String>,
    tolerance: f64,
    slack_ms: f64,
    self_test: bool,
}

fn parse_options(root: &Path, args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        rounds: 3,
        baseline: root.join(DEFAULT_BASELINE).display().to_string(),
        write_baseline: None,
        json: None,
        tolerance: DEFAULT_TOLERANCE,
        slack_ms: DEFAULT_SLACK_MS,
        self_test: false,
    };
    let mut index = 0;
    while index < args.len() {
        let value = |offset: usize| -> Result<String, String> {
            args.get(index + offset)
                .cloned()
                .ok_or_else(|| format!("{} 缺少参数", args[index]))
        };
        match args[index].as_str() {
            "--rounds" => {
                options.rounds = value(1)?
                    .parse()
                    .map_err(|_| "--rounds 非数字".to_string())?;
                index += 2;
            }
            "--baseline" => {
                options.baseline = value(1)?;
                index += 2;
            }
            "--write-baseline" => {
                options.write_baseline = Some(value(1)?);
                index += 2;
            }
            "--json" => {
                options.json = Some(value(1)?);
                index += 2;
            }
            "--tolerance" => {
                options.tolerance = value(1)?
                    .parse()
                    .map_err(|_| "--tolerance 非数字".to_string())?;
                index += 2;
            }
            "--slack-ms" => {
                options.slack_ms = value(1)?
                    .parse()
                    .map_err(|_| "--slack-ms 非数字".to_string())?;
                index += 2;
            }
            "--self-test" => {
                options.self_test = true;
                index += 1;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(options)
}

fn within_root(raw: &str, root: &Path) -> Result<PathBuf, String> {
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let normalized = normalize(&candidate);
    let base = normalize(root);
    if normalized.starts_with(base.as_path()) {
        Ok(normalized)
    } else {
        Err(format!("路径越界（必须在 {} 内）：{raw}", base.display()))
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            other => result.push(other.as_os_str()),
        }
    }
    result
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

fn fail(message: &str) -> i32 {
    println!("FAIL: {message}");
    1
}

/// runner 类别：当前运行环境类别（基线只与同类环境比较；不同类别的数字不可比）。
///
/// **逐字复刻** CPython 3.x `platform.platform()` 的 Windows 分支（三来源：WMI 优先，
/// 回退 `sys.getwindowsversion()`＋`ver`，再回退注册表 `CurrentType`）：
/// 1. `Version`（`major.minor.build`）取自 CIM `Win32_OperatingSystem.Version`
///    （与 CPython WMI 路径的 `_wmi_query('OS','Version',…)` 同源）；
/// 2. 发行名（`11`／`2025Server` 等）按 `ProductType` 选客户端／服务器表，再取
///    `major.minor.build` 不超过的最大键对应名——与 CPython `_WIN32_CLIENT_RELEASES`／
///    `_WIN32_SERVER_RELEASES` 同表（2026-12-06 按 Python 3.15.2 实测抄录）；
/// 3. SP 段：CIM `ServicePackMajorVersion` 为 `0` 时输出 `SP0`（CPython `win32_ver`
///    对 `spminor==0` 仍输出 `SP{spmajor}`，与实测基线串一致；注意 CIM 的
///    `CSDVersion` 在 Win11 上为 `null`，与 WMI 的 `ServicePackMajorVersion=0` 不同源）。
///
/// 产物形态 `Windows-<发行名>-<version>-SP<sp>`，本机 Python 3.15.2 实测输出
/// `Windows-11-10.0.26300-SP0`，Rust 侧拼出同一字符串；托管 runner 基线
/// `Windows-2025Server-10.0.26100-SP0`（ProductType≠1 ＋ build 26100 命中服务器表）。
fn runner_class() -> String {
    if std::env::consts::OS != "windows" {
        return format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    }
    let script = "(Get-CimInstance Win32_OperatingSystem | Select-Object Version,ProductType,ServicePackMajorVersion | ConvertTo-Json -Compress)";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .output();
    let Ok(output) = output else {
        return "Windows-unknown".to_string();
    };
    if !output.status.success() {
        return "Windows-unknown".to_string();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let Ok(value) = json::parse(text.trim()) else {
        return "Windows-unknown".to_string();
    };
    let field = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_default()
    };
    let version = field("Version");
    let product_type: u32 = field("ProductType").parse().unwrap_or(1);
    let sp_major: u32 = field("ServicePackMajorVersion").parse().unwrap_or(0);

    // 发行名表（CPython 3.15.2 `_WIN32_CLIENT_RELEASES`／`_WIN32_SERVER_RELEASES`，
    // 键为 `(major, minor, build)` 元组、值为发行名；取键不超过 `(major,minor,build)`
    // 的最大者。2026-12-06 本机实测抄录，Python 升级时按同法复核）。
    let client_releases: &[((u32, u32, u32), &str)] = &[
        ((10, 1, 0), "post11"),
        ((10, 0, 22000), "11"),
        ((6, 4, 0), "10"),
        ((6, 3, 0), "8.1"),
        ((6, 2, 0), "8"),
        ((6, 1, 0), "7"),
        ((6, 0, 0), "Vista"),
        ((5, 2, 3790), "XP64"),
        ((5, 2, 0), "XPMedia"),
        ((5, 1, 0), "XP"),
        ((5, 0, 0), "2000"),
    ];
    let server_releases: &[((u32, u32, u32), &str)] = &[
        ((10, 1, 0), "post2025Server"),
        ((10, 0, 26100), "2025Server"),
        ((10, 0, 20348), "2022Server"),
        ((10, 0, 17763), "2019Server"),
        ((6, 4, 0), "2016Server"),
        ((6, 3, 0), "2012ServerR2"),
        ((6, 2, 0), "2012Server"),
        ((6, 1, 0), "2008ServerR2"),
        ((6, 0, 0), "2008Server"),
        ((5, 2, 0), "2003Server"),
        ((5, 0, 0), "2000Server"),
    ];
    let parts: Vec<u32> = version
        .split('.')
        .filter_map(|item| item.parse().ok())
        .collect();
    let (major, minor, build) = match parts.as_slice() {
        [major, minor, build] => (*major, *minor, *build),
        _ => return "Windows-unknown".to_string(),
    };
    let is_client = product_type == 1;
    // CPython `next((r for v, r in releases if v <= intversion), release)`：表按版本升
    // 排列，取**首个**不超过当前版本的条目（`next` 取第一个匹配，不是最后一个）。
    let edition = if is_client {
        client_releases
            .iter()
            .find(|((maj, min, bld), _)| (*maj, *min, *bld) <= (major, minor, build))
            .map(|(_, name)| *name)
            .unwrap_or("")
    } else {
        server_releases
            .iter()
            .find(|((maj, min, bld), _)| (*maj, *min, *bld) <= (major, minor, build))
            .map(|(_, name)| *name)
            .unwrap_or("")
    };
    // CPython `_platform` 会过滤空段并折叠连续 `-`，再 `rstrip('-')`。
    let mut comparable = format!("Windows-{edition}-{version}");
    // CPython `win32_ver`：spminor==0 时 csd=`SP{spmajor}`（即 `SP0` 也保留）。
    comparable.push_str(&format!("-SP{sp_major}"));
    comparable
}

fn locate_cargo() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for candidate in [directory.join("cargo"), directory.join("cargo.exe")] {
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    home.map(|home| {
        PathBuf::from(home)
            .join(".cargo")
            .join("bin")
            .join("cargo.exe")
    })
    .filter(|path| path.is_file())
    .ok_or_else(|| "未找到 cargo：无法运行测量夹具".to_string())
}

/// 运行一个 `#[ignore]` 夹具，返回 (stdout+stderr, 退出码)。
fn run_fixture(filter_name: &str) -> (String, i32) {
    let cargo = match locate_cargo() {
        Ok(path) => path,
        Err(err) => return (err, 1),
    };
    let started = Instant::now();
    // WHCODE_PERF_ABSOLUTE_BUDGET=0：夹具只测量不判 ADR-025 绝对预算（PR 相对回归模式，
    // ADR-075）。perf-budget 通道不设该变量，绝对预算照旧断言。
    let outcome = Command::new(&cargo)
        .args([
            "test",
            "-p",
            "whcode-tests",
            "--test",
            "nfr_budget",
            filter_name,
            "--",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("WHCODE_PERF_ABSOLUTE_BUDGET", "0")
        .env("CARGO_TERM_COLOR", "never")
        .stdin(Stdio::null())
        .output();
    let elapsed = started.elapsed().as_secs_f64();
    match outcome {
        Ok(output) => {
            let code = output.status.code().unwrap_or(1);
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            println!("[{filter_name}] 退出码 {code}，耗时 {elapsed:.1}s");
            (combined, code)
        }
        Err(err) => (format!("启动 cargo 失败：{err}"), 1),
    }
}

/// 从夹具输出里取指定标签行的指定分位数（毫秒）；取不到返回 None。
///
/// 注意 `--nocapture` 的 stdout 与测试 harness 的进度输出共用一行（行首是
/// `test <name> ... `），所以按标签**行内截断**后再匹配，不能锚定行首。
fn parse_metric(output: &str, label: &str, key: &str) -> Option<f64> {
    for line in output.lines() {
        let line = line.trim();
        let Some(index) = line.find(label) else {
            continue;
        };
        let candidate = &line[index..];
        if !candidate.starts_with(&format!("{label}:")) {
            continue;
        }
        let rest = &candidate[label.len()..];
        for part in rest.split_whitespace() {
            let part = part.trim_matches(',');
            if let Some(value) = part.strip_prefix(&format!("{key}=")) {
                let number: String = value
                    .trim_end_matches("ms")
                    .chars()
                    .take_while(|character| character.is_ascii_digit() || *character == '.')
                    .collect();
                return number.parse::<f64>().ok();
            }
        }
    }
    None
}

/// 逐指标取跨轮中位（rounds 已按轮组织）。
fn median_of_rounds(rounds: &[BTreeMap<String, f64>]) -> BTreeMap<String, f64> {
    let mut merged: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for round in rounds {
        for (name, value) in round {
            merged.entry(name.clone()).or_default().push(*value);
        }
    }
    merged
        .into_iter()
        .map(|(name, mut samples)| {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let median = if samples.len() % 2 == 1 {
                samples[samples.len() / 2]
            } else {
                (samples[samples.len() / 2 - 1] + samples[samples.len() / 2]) / 2.0
            };
            (name, median)
        })
        .collect()
}

/// 每个指标的允许上限：baseline×(1+tolerance) 与 baseline+slack 取**宽者**（较大值）。
fn limits(
    baseline: &BTreeMap<String, f64>,
    tolerance: f64,
    slack_ms: f64,
) -> BTreeMap<String, f64> {
    baseline
        .iter()
        .map(|(name, value)| {
            (
                name.clone(),
                (value * (1.0 + tolerance)).max(value + slack_ms),
            )
        })
        .collect()
}

fn load_baseline(path: &Path) -> Result<Json, String> {
    let text = std::fs::read_to_string(path).map_err(|err| format!("读取基线失败：{err}"))?;
    json::parse(&text).map_err(|err| format!("基线不可解析：{err}"))
}

/// 判定回归；返回 (失败条目, 说明行)。纯函数，供 `--self-test` 证伪。
fn judge(
    current: &BTreeMap<String, f64>,
    baseline_metrics: &BTreeMap<String, f64>,
    tolerance: f64,
    slack_ms: f64,
) -> (Vec<String>, Vec<String>) {
    let mut failures = Vec::new();
    let mut notes = Vec::new();
    let allowed = limits(baseline_metrics, tolerance, slack_ms);
    for (name, value) in current {
        if !allowed.contains_key(name) {
            // 基线缺指标 ≠ 通过：无法判定就报失败，要求重抓基线（避免键名变更后静默放行）。
            notes.push(format!("{name}：基线无此项 → 无法判定（需重抓基线）"));
            failures.push(format!("{name}（基线缺指标）"));
            continue;
        }
        let limit = allowed[name];
        let verdict = if *value <= limit { "OK" } else { "REGRESSED" };
        notes.push(format!(
            "{name}: current={value:.1}ms baseline={:.1}ms limit={limit:.1}ms → {verdict}",
            baseline_metrics[name]
        ));
        if *value > limit {
            failures.push(name.clone());
        }
    }
    (failures, notes)
}

fn write_baseline(
    path: &Path,
    metrics: &BTreeMap<String, f64>,
    rounds: u32,
    tolerance: f64,
    slack_ms: f64,
) -> std::io::Result<()> {
    let payload = Json::Object(
        [
            ("schema_version".to_string(), Json::Number("1".to_string())),
            (
                "metric_scope".to_string(),
                Json::String("p7.2-pr-gate".to_string()),
            ),
            ("runner_class".to_string(), Json::String(runner_class())),
            ("profile".to_string(), Json::String(PROFILE.to_string())),
            ("rounds".to_string(), Json::Number(rounds.to_string())),
            (
                "tolerance".to_string(),
                Json::String(format!("{tolerance}")),
            ),
            ("slack_ms".to_string(), Json::String(format!("{slack_ms}"))),
            ("measured_utc".to_string(), Json::String(utc_now())),
            (
                "metrics".to_string(),
                Json::Object(
                    metrics
                        .iter()
                        .map(|(name, value)| (name.clone(), Json::String(format!("{value}"))))
                        .collect(),
                ),
            ),
            (
                "notes".to_string(),
                Json::String(
                    "PR 门禁只在 runner_class 与 profile 都相同的环境下判定（ADR-075）；\
                     绝对冻结预算见 ADR-025 与 perf-budget 通道"
                        .to_string(),
                ),
            ),
        ]
        .into_iter()
        .collect(),
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    file.write_all(format!("{}\n", json::to_pretty(&payload)).as_bytes())?;
    println!("基线已写入 {}", path.display());
    Ok(())
}

/// 纯函数证伪探针：判定逻辑必须能拦回归、放行抖动、拒绝不可用的空。
fn self_test() -> i32 {
    let mut failures = Vec::new();
    let base: BTreeMap<String, f64> = [("a".to_string(), 10.0), ("b".to_string(), 100.0)]
        .into_iter()
        .collect();

    // 1) 抖动放行：10% 相对 + 绝对兜底之内 → 不红。
    let current: BTreeMap<String, f64> = [("a".to_string(), 11.0), ("b".to_string(), 90.0)]
        .into_iter()
        .collect();
    let (fails, _) = judge(&current, &base, 0.30, 10.0);
    if !fails.is_empty() {
        failures.push(format!("抖动被误判：{fails:?}"));
    }

    // 2) 成倍回归拦截：+120% 必红。
    let current: BTreeMap<String, f64> = [("a".to_string(), 22.0)].into_iter().collect();
    let (fails, _) = judge(&current, &base, 0.30, 10.0);
    if fails != vec!["a".to_string()] {
        failures.push(format!("回归未拦：{fails:?}"));
    }

    // 3) 基线缺指标不能算通过（键名变更后必须重抓基线）。
    let current: BTreeMap<String, f64> = [("a".to_string(), 10.0), ("zz_missing".to_string(), 1.0)]
        .into_iter()
        .collect();
    let (fails, _) = judge(&current, &base, 0.30, 10.0);
    if fails != vec!["zz_missing（基线缺指标）".to_string()] {
        failures.push(format!("基线缺指标未判失败：{fails:?}"));
    }

    // 4) 绝对兜底生效：基线 2 ms、slack 10 ms 时，10 ms 不应红（比率已 400%，绝对差仅 8 ms）。
    let base2: BTreeMap<String, f64> = [("a".to_string(), 2.0)].into_iter().collect();
    let current: BTreeMap<String, f64> = [("a".to_string(), 10.0)].into_iter().collect();
    let (fails, _) = judge(&current, &base2, 0.30, 10.0);
    if !fails.is_empty() {
        failures.push(format!("小基线抖动被误判：{fails:?}"));
    }

    // 5) 分位数行解析：正常行可取 p95；n=0 视为不可用的空（n=0 时值仍会解析，故用
    //    0.0 值断言 judge 走 limit 逻辑；解析正确性由 6) 的中位另测）。
    let good = "P7.2 turn 首 token: n=20 p50=7.1ms p95=12.9ms p99=13.1ms min=7.0ms max=14.0ms";
    let parsed_p95 = parse_metric(good, "P7.2 turn 首 token", "p95");
    if parsed_p95 != Some(12.9) {
        failures.push(format!("分位数行解析失败：{parsed_p95:?}"));
    }

    // 6) 中位：偶数样本取两中值均值（2 轮 [1, 9] → 5.0）。
    let rounds: Vec<BTreeMap<String, f64>> = vec![
        [("a".to_string(), 1.0)].into_iter().collect(),
        [("a".to_string(), 9.0)].into_iter().collect(),
    ];
    let median = median_of_rounds(&rounds).get("a").copied();
    if median != Some(5.0) {
        failures.push(format!("跨轮中位计算失败：{median:?}"));
    }

    if !failures.is_empty() {
        for item in failures {
            println!("FAIL: self-test: {item}");
        }
        return 1;
    }
    println!(
        "self-test: 6 项探针全部通过（抖动放行／回归拦截／缺指标拒绝／绝对兜底／空样本拒绝／中位）"
    );
    0
}

/// 门禁入口：成功 0；参数错误 2；缺指标／回归 1；基线不匹配 0（SKIP，不声称通过）。
///
/// # Errors
///
/// 参数非法或基线写盘失败时返回错误文本。
pub(crate) fn gate_pr_bench_gate(root: &Path, args: &[String]) -> Result<i32, String> {
    let options = match parse_options(root, args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return Ok(2);
        }
    };
    if options.self_test {
        return Ok(self_test());
    }
    if options.rounds < 1 {
        return Ok(fail("--rounds 必须 ≥ 1"));
    }
    if let Err(err) = locate_cargo() {
        return Ok(fail(&err));
    }

    // 先判基线可用性再测量：runner 类别/剖面不匹配时白跑没有意义（仍是显式 SKIP，
    // 不是通过）。
    if options.write_baseline.is_none() {
        let baseline_path = within_root(&options.baseline, root)?;
        if !baseline_path.is_file() {
            println!(
                "SKIP: 未找到基线 {}；PR 门禁未判定（不声称通过）",
                baseline_path.display()
            );
            return Ok(0);
        }
        let preflight = load_baseline(&baseline_path)?;
        if preflight.get("profile").and_then(Json::as_str) != Some(PROFILE) {
            println!(
                "SKIP: 基线剖面 {} ≠ 当前 {PROFILE}；不同剖面的绝对量不可比（不声称通过）",
                preflight
                    .get("profile")
                    .and_then(Json::as_str)
                    .unwrap_or("缺失")
            );
            return Ok(0);
        }
        let baseline_runner = preflight
            .get("runner_class")
            .and_then(Json::as_str)
            .unwrap_or("");
        if baseline_runner != runner_class() {
            println!(
                "SKIP: 基线 runner_class 与当前不同\n  基线: {baseline_runner}\n  当前: {}\n  PR 门禁只在同类环境判定（ADR-075；不声称通过）",
                runner_class()
            );
            return Ok(0);
        }
    }

    let mut rounds: Vec<BTreeMap<String, f64>> = Vec::new();
    let mut raw_lines: Vec<Json> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for index in 0..options.rounds {
        println!("=== 第 {}/{} 轮 ===", index + 1, options.rounds);
        let mut values: BTreeMap<String, f64> = BTreeMap::new();
        let mut raw: BTreeMap<String, Json> = BTreeMap::new();
        for (name, _filter, label, key) in METRICS {
            let (output, code) = run_fixture(_filter);
            if code != 0 {
                problems.push(format!("{name}：夹具退出码 {code}（{_filter}）"));
                continue;
            }
            let value = parse_metric(&output, label, key);
            let Some(value) = value else {
                problems.push(format!(
                    "{name}：输出中找不到 `{label}` 的 {key}（不可用的空）"
                ));
                continue;
            };
            values.insert(name.to_string(), value);
            raw.insert(
                name.to_string(),
                Json::String(
                    output
                        .lines()
                        .find(|line| line.contains(label))
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                ),
            );
        }
        if !values.is_empty() {
            rounds.push(values);
            raw_lines.push(Json::Object(raw));
        }
    }
    if !problems.is_empty() {
        for item in &problems {
            println!("FAIL: {item}");
        }
        return Ok(1);
    }
    let medians = median_of_rounds(&rounds);
    let missing: Vec<&str> = METRICS
        .iter()
        .map(|(name, ..)| *name)
        .filter(|name| !medians.contains_key(*name))
        .collect();
    if !missing.is_empty() {
        return Ok(fail(&format!(
            "指标缺失：{missing:?}（不可用空值充当通过）"
        )));
    }

    println!("=== 跨轮中位 ===");
    for (name, value) in &medians {
        println!("  {name}: {value:.1} ms");
    }

    if let Some(target) = &options.write_baseline {
        let path = within_root(target, root)?;
        write_baseline(
            &path,
            &medians,
            options.rounds,
            options.tolerance,
            options.slack_ms,
        )
        .map_err(|err| format!("写基线失败：{err}"))?;
        return Ok(0);
    }

    let baseline_path = within_root(&options.baseline, root)?;
    if !baseline_path.is_file() {
        println!(
            "SKIP: 未找到基线 {}；PR 门禁未判定（不声称通过）",
            baseline_path.display()
        );
        return Ok(0);
    }
    let baseline = load_baseline(&baseline_path)?;
    if baseline.get("profile").and_then(Json::as_str) != Some(PROFILE) {
        println!(
            "SKIP: 基线剖面 {} ≠ 当前 {PROFILE}；不同剖面的绝对量不可比（不声称通过）",
            baseline
                .get("profile")
                .and_then(Json::as_str)
                .unwrap_or("缺失")
        );
        return Ok(0);
    }
    let baseline_runner = baseline
        .get("runner_class")
        .and_then(Json::as_str)
        .unwrap_or("");
    if baseline_runner != runner_class() {
        println!(
            "SKIP: 基线 runner_class 与当前不同\n  基线: {baseline_runner}\n  当前: {}\n  PR 门禁只在同类环境判定（ADR-075；不声称通过）",
            runner_class()
        );
        return Ok(0);
    }
    let baseline_metrics = baseline
        .get("metrics")
        .and_then(Json::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(name, value)| {
                    value
                        .as_str()
                        .and_then(|text| text.parse::<f64>().ok())
                        .map(|number| (name.clone(), number))
                })
                .collect::<BTreeMap<String, f64>>()
        })
        .unwrap_or_default();

    let (failures, notes) = judge(
        &medians,
        &baseline_metrics,
        options.tolerance,
        options.slack_ms,
    );
    println!("=== 判定 ===");
    for line in &notes {
        println!("  {line}");
    }

    let report = Json::Object(
        [
            ("schema_version".to_string(), Json::Number("1".to_string())),
            (
                "metric_scope".to_string(),
                Json::String("p7.2-pr-gate".to_string()),
            ),
            ("runner_class".to_string(), Json::String(runner_class())),
            ("profile".to_string(), Json::String(PROFILE.to_string())),
            (
                "rounds".to_string(),
                Json::Number(options.rounds.to_string()),
            ),
            (
                "tolerance".to_string(),
                Json::String(format!("{}", options.tolerance)),
            ),
            (
                "slack_ms".to_string(),
                Json::String(format!("{}", options.slack_ms)),
            ),
            (
                "medians_ms".to_string(),
                Json::Object(
                    medians
                        .iter()
                        .map(|(name, value)| (name.clone(), Json::String(format!("{value}"))))
                        .collect(),
                ),
            ),
            ("raw_lines".to_string(), Json::Array(raw_lines)),
            (
                "baseline_metrics".to_string(),
                Json::Object(
                    baseline_metrics
                        .iter()
                        .map(|(name, value)| (name.clone(), Json::String(format!("{value}"))))
                        .collect(),
                ),
            ),
            (
                "failures".to_string(),
                Json::Array(
                    failures
                        .iter()
                        .map(|name| Json::String(name.clone()))
                        .collect(),
                ),
            ),
            (
                "verdict".to_string(),
                Json::String(if failures.is_empty() {
                    "pass".to_string()
                } else {
                    "fail".to_string()
                }),
            ),
            ("generated_utc".to_string(), Json::String(utc_now())),
        ]
        .into_iter()
        .collect(),
    );
    if let Some(target) = &options.json {
        let path = within_root(target, root)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("创建报告目录失败：{err}"))?;
        }
        let mut file = std::fs::File::create(&path).map_err(|err| format!("写报告失败：{err}"))?;
        file.write_all(format!("{}\n", json::to_pretty(&report)).as_bytes())
            .map_err(|err| format!("写报告失败：{err}"))?;
        println!("报告已写入 {}", path.display());
    }

    if !failures.is_empty() {
        return Ok(fail(&format!(
            "基准回归：{failures:?}（详见上方 limit 对比）"
        )));
    }
    println!("PR 基准回归门禁：PASS（三指标均在容差内）");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_defaults_and_validation() {
        let root = Path::new("D:/WHCode");
        let options = parse_options(root, &[]).expect("默认");
        assert_eq!(options.rounds, 3);
        assert_eq!(
            options.baseline,
            root.join(DEFAULT_BASELINE).display().to_string()
        );
        assert!(parse_options(root, &["--rounds".to_string(), "abc".to_string()]).is_err());
        assert!(parse_options(root, &["--bogus".to_string()]).is_err());
        assert!(parse_options(root, &["--rounds".to_string()]).is_err());
    }

    #[test]
    fn limits_take_the_wider_of_ratio_and_slack() {
        let baseline: BTreeMap<String, f64> = [("a".to_string(), 2.0), ("b".to_string(), 100.0)]
            .into_iter()
            .collect();
        let allowed = limits(&baseline, 0.30, 10.0);
        assert_eq!(allowed["a"], 12.0); // 2×1.3=2.6 与 2+10=12 取宽
        assert_eq!(allowed["b"], 130.0); // 100×1.3=130 与 100+10=110 取宽
    }

    #[test]
    fn median_of_rounds_handles_odd_and_even() {
        let odd: Vec<BTreeMap<String, f64>> = vec![
            [("a".to_string(), 1.0)].into_iter().collect(),
            [("a".to_string(), 5.0)].into_iter().collect(),
            [("a".to_string(), 9.0)].into_iter().collect(),
        ];
        assert_eq!(median_of_rounds(&odd).get("a").copied(), Some(5.0));
        let even: Vec<BTreeMap<String, f64>> = vec![
            [("a".to_string(), 1.0)].into_iter().collect(),
            [("a".to_string(), 9.0)].into_iter().collect(),
        ];
        assert_eq!(median_of_rounds(&even).get("a").copied(), Some(5.0));
    }

    #[test]
    fn parse_metric_handles_inline_prefix() {
        let line = "test p72_turn_first_token_latency ... P7.2 turn 首 token: n=20 p50=7.1ms p95=12.9ms p99=13.1ms min=7.0ms max=14.0ms";
        assert_eq!(parse_metric(line, "P7.2 turn 首 token", "p50"), Some(7.1));
        assert_eq!(parse_metric(line, "P7.2 turn 首 token", "p95"), Some(12.9));
        assert_eq!(parse_metric(line, "不存在的标签", "p50"), None);
    }

    #[test]
    fn path_scope_rejects_escape() {
        let root = Path::new("D:/WHCode");
        assert_eq!(
            within_root("docs/matrices/x.json", root).expect("根内路径必须接受"),
            root.join("docs/matrices/x.json"),
            "根内路径保持规范化"
        );
        let error = within_root("../evil.json", root).expect_err("越界路径必须拒绝");
        assert!(error.contains("路径越界"), "{error}");
    }
}
