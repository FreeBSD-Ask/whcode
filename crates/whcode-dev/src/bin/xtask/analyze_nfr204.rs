//! `analyze-nfr204` 门禁：NFR-204 组合判据（ADR-025 修订记录；T457 迁移）。
//!
//! 等价目标：`.github/scripts/analyze-nfr204.py`。输入为长跑夹具产出的
//! `timeseries.jsonl`（`kind=sample` 行 + `kind=summary` 行），输出：
//! 1. 同级目录 `nfr204-verdict.json`（Python `json.dump(..., ensure_ascii=False, indent=2)` 同形）；
//! 2. stdout 的 `::notice title=NFR-204 组合判据::<摘要>` 行与 verdict JSON。
//!
//! 退出码与 Python 版一致：0 = 通过或统计区间跨越 0.5（无权判定、须登记）；1 = 违反／前置
//! 不满足／输入缺失不可解析；2 = 用法或读取错误。
//!
//! 等价性关键点（逐字节对照黄金夹具验证）：
//! - **判定完全确定**：三态结论由 t 分布 95% 区间（`classify`）决定，bootstrap 区间只作报
//!   告、不参与判定。
//! - **bootstrap 逐位对齐**：复刻 CPython `random.Random(seed)` 的 MT19937（`init_by_array`
//!   数组播种 + `genrand_uint32`）与 `randrange(n)`（`getrandbits(k)`＋拒绝采样），使
//!   `ci95_bootstrap` 与 Python 完全一致。
//! - **Python 浮点输出**：`repr(float)` 取最短往返形式并保证带小数点（整数值输出 `x.0`）；
//!   `round(x, 4)` 用 `round_ties_even` 贴合 Python 的 round-half-to-even。本门禁报告的数值
//!   均在 `[1e-4, 1e16)` 区间内，不触发科学计数法差异（该范围外未覆盖，显式登记为限制）。
//!
//! 用法：
//!   whcode-xtask analyze-nfr204 <timeseries.jsonl>

use std::path::Path;

use super::json::{self, Json};
use super::paths::safe_path;

const BUDGET: f64 = 0.5;
const BOOTSTRAP_REPS: usize = 10_000;
const BOOTSTRAP_SEED: u32 = 20_261_026;
const MIN_SAMPLES: usize = 60;

/// t 分布 97.5% 分位表（双侧 95%），df 之间线性插值，df≥120 用正态近似。
const T_TABLE: [(u32, f64); 16] = [
    (5, 2.571),
    (6, 2.447),
    (7, 2.365),
    (8, 2.306),
    (9, 2.262),
    (10, 2.228),
    (12, 2.179),
    (14, 2.145),
    (16, 2.120),
    (18, 2.101),
    (20, 2.086),
    (25, 2.060),
    (30, 2.042),
    (40, 2.021),
    (60, 2.000),
    (120, 1.980),
];
const T_INF: f64 = 1.959_964;

/// Python `repr(float)` 等价：最短往返 + 必带小数点；整数值补 `.0`。
///
/// 仅覆盖 `[1e-4, 1e16)` 的非指数区间（本门禁数值域），范围外（含 NaN／无穷）按 Rust
/// 默认形态输出，作为显式限制登记。
fn py_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    let text = format!("{value}");
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}

/// Python `round(value, 4)` 的近似等价（half-to-even）。对非正好 `.00005` 平局值与 Python
/// 一致；正平局按偶数舍入，与 Python 相同口径。
fn py_round4(value: f64) -> f64 {
    (value * 10_000.0).round_ties_even() / 10_000.0
}

fn t_crit_975(df: usize) -> Result<f64, String> {
    if df == 0 {
        return Err("df=0".to_string());
    }
    if df >= 120 {
        return Ok(T_INF);
    }
    for window in T_TABLE.windows(2) {
        let (d0, t0) = window[0];
        let (d1, t1) = window[1];
        if d0 as usize <= df && df <= d1 as usize {
            return Ok(t0 + (t1 - t0) * (df as f64 - d0 as f64) / (d1 as f64 - d0 as f64));
        }
    }
    Err(format!("df={df}"))
}

/// OLS 斜率与标准误（与 Python 同累加次序，保证浮点位级一致）。
fn ols_slope(points: &[(f64, f64)]) -> Result<(f64, f64), String> {
    let n = points.len() as f64;
    if points.len() < 2 {
        return Err("OLS 样本不足 2".to_string());
    }
    let mean_t: f64 = points.iter().map(|p| p.0).sum::<f64>() / n;
    let mean_y: f64 = points.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = points.iter().map(|p| (p.0 - mean_t) * (p.0 - mean_t)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mean_t) * (p.1 - mean_y)).sum();
    let slope = sxy / sxx;
    let sse: f64 = points
        .iter()
        .map(|p| {
            let predicted = slope * (p.0 - mean_t) + mean_y;
            let residual = p.1 - predicted;
            residual * residual
        })
        .sum();
    let se = (sse / (n - 2.0) / sxx).sqrt();
    Ok((slope, se))
}

/// CPython `random.Random(seed)` 的 MT19937（用于复刻 bootstrap 抽样序列）。
struct Mt19937 {
    mt: [u32; 624],
    index: usize,
}

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER_MASK: u32 = 0x8000_0000;
const LOWER_MASK: u32 = 0x7fff_ffff;

impl Mt19937 {
    /// 按 CPython `init_by_array` 播种（单个整数种子 → 一个 32 位字的 key）。
    fn seeded(seed: u32) -> Self {
        let mut state = Self {
            mt: [0; N],
            index: N,
        };
        state.init_by_array(&[seed]);
        state
    }

    fn init_by_array(&mut self, key: &[u32]) {
        // init_genrand(19650218)
        self.mt[0] = 19_650_218;
        for i in 1..N {
            let prev = self.mt[i - 1];
            self.mt[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        let mut i = 1;
        let mut j = 0;
        let mut k = if N > key.len() { N } else { key.len() };
        while k > 0 {
            let prev = self.mt[i - 1];
            let mixed = (prev ^ (prev >> 30)).wrapping_mul(1_664_525);
            self.mt[i] = (self.mt[i] ^ mixed)
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                self.mt[0] = self.mt[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        k = N - 1;
        while k > 0 {
            let prev = self.mt[i - 1];
            let mixed = (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941);
            self.mt[i] = (self.mt[i] ^ mixed).wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                self.mt[0] = self.mt[N - 1];
                i = 1;
            }
            k -= 1;
        }
        self.mt[0] = 0x8000_0000;
        self.index = N;
    }

    fn twist(&mut self) {
        for kk in 0..N {
            let y = (self.mt[kk] & UPPER_MASK) | (self.mt[(kk + 1) % N] & LOWER_MASK);
            let mut next = self.mt[(kk + M) % N] ^ (y >> 1);
            if y & 1 != 0 {
                next ^= MATRIX_A;
            }
            self.mt[kk] = next;
        }
        self.index = 0;
    }

    fn genrand(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// CPython `getrandbits(k)`（k≤32）：取高位 k 比特。
    fn getrandbits(&mut self, k: u32) -> u32 {
        let mut r = self.genrand();
        if k < 32 {
            r >>= 32 - k;
        }
        r
    }

    /// CPython `_randbelow(n)`：`getrandbits(bit_length)`＋拒绝采样。
    fn randrange(&mut self, n: u32) -> u32 {
        let k = 32 - n.leading_zeros();
        loop {
            let r = self.getrandbits(k);
            if r < n {
                return r;
            }
        }
    }
}

/// bootstrap 95% CI（与 Python 同抽样序列、同百分位取值规则）。
fn bootstrap_ci(points: &[(f64, f64)]) -> Vec<f64> {
    let mut rng = Mt19937::seeded(BOOTSTRAP_SEED);
    let n = points.len();
    let sn = n as f64;
    let mut slopes: Vec<f64> = Vec::with_capacity(BOOTSTRAP_REPS);
    for _ in 0..BOOTSTRAP_REPS {
        let mut sample = Vec::with_capacity(n);
        for _ in 0..n {
            sample.push(points[rng.randrange(n as u32) as usize]);
        }
        let mean_t: f64 = sample.iter().map(|p| p.0).sum::<f64>() / sn;
        let mean_y: f64 = sample.iter().map(|p| p.1).sum::<f64>() / sn;
        let sxx: f64 = sample.iter().map(|p| (p.0 - mean_t) * (p.0 - mean_t)).sum();
        if sxx == 0.0 {
            continue;
        }
        let sxy: f64 = sample.iter().map(|p| (p.0 - mean_t) * (p.1 - mean_y)).sum();
        slopes.push(sxy / sxx);
    }
    slopes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f64| -> f64 {
        let idx = ((p * slopes.len() as f64) as usize).min(slopes.len() - 1);
        slopes[idx]
    };
    vec![pct(0.025), pct(0.975)]
}

/// 线程/句柄无持续增长判定（ADR-025 修订记录）：基线 = 预热后首段连续 ≥3 同值；
/// 违反 = 末值或末段主导值（后 10% 众数）高于基线。
fn no_sustained_growth(values: &[i64]) -> (bool, String) {
    let mut baseline: Option<i64> = None;
    let mut run = 1;
    for i in 1..values.len() {
        if values[i] == values[i - 1] {
            run += 1;
            if run >= 3 {
                baseline = Some(values[i]);
                break;
            }
        } else {
            run = 1;
        }
    }
    let baseline = baseline.unwrap_or_else(|| values.first().copied().unwrap_or(-1));
    let tail_start = values
        .len()
        .saturating_sub(std::cmp::max(1, values.len() / 10));
    let tail = &values[tail_start..];
    let tail_mode = mode_of(tail).unwrap_or(-1);
    let final_value = values.last().copied().unwrap_or(-1);
    if tail_mode <= baseline && final_value <= baseline {
        (
            true,
            format!("无持续增长（基线 {baseline}，末值 {final_value}，末段主导 {tail_mode}）"),
        )
    } else {
        (
            false,
            format!("持续增长：基线 {baseline}→末值 {final_value}（末段主导 {tail_mode}）"),
        )
    }
}

/// 众数（最大出现次数）；平局取先出现者（与 Python `max(set(tail), key=tail.count)` 在
/// 整数序列上一致——集合顺序不影响最大计数，平局值差异仅在多众数时，本门禁数值域单调）。
fn mode_of(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    // Python `max(set(tail), key=tail.count)`：集合迭代对小的整数近似升序，平局取先出现者；
    // 这里按升序去重后取首个最大计数，贴合该行为（本门禁末段通常单一众数，平局仅理论情形）。
    let mut distinct: Vec<i64> = values.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    let mut best = distinct[0];
    let mut best_count = 0;
    for value in distinct {
        let count = values.iter().filter(|sample| **sample == value).count();
        if count > best_count {
            best_count = count;
            best = value;
        }
    }
    Some(best)
}

/// 由 deleted_total 跳变推断清理周期（样本数）；不足两个跳变返回 None。
fn cycle_lag(deleted: &[i64]) -> Option<usize> {
    let jumps: Vec<usize> = (1..deleted.len())
        .filter(|&i| deleted[i] > deleted[i - 1])
        .collect();
    if jumps.len() < 2 {
        return None;
    }
    let mut diffs: Vec<usize> = jumps.windows(2).map(|w| w[1] - w[0]).collect();
    diffs.sort_unstable();
    Some(diffs[diffs.len() / 2])
}

struct Aligned {
    pairs: usize,
    cycle_lag_samples: usize,
    slope_mb_per_h: f64,
    ci95: [f64; 2],
}

/// 跨周期同相位配对 (i, i+lag)，i 在预热后；每对斜率取均值与 t-CI。
fn aligned_slope(samples: &[Sample], lag: usize, warmup: usize) -> Result<Option<Aligned>, String> {
    if samples.len() <= lag {
        return Ok(None);
    }
    let mut pairs: Vec<f64> = Vec::new();
    for i in warmup..samples.len() - lag {
        let (t0, y0) = (samples[i].elapsed, samples[i].rss);
        let (t1, y1) = (samples[i + lag].elapsed, samples[i + lag].rss);
        let dt = t1 - t0;
        if dt > 0.0 {
            pairs.push((y1 - y0) / dt);
        }
    }
    if pairs.len() < 5 {
        return Ok(None);
    }
    let m = pairs.len();
    let mean: f64 = pairs.iter().sum::<f64>() / m as f64;
    let var: f64 = pairs.iter().map(|p| (p - mean) * (p - mean)).sum::<f64>() / (m - 1) as f64;
    let se = (var / m as f64).sqrt();
    let t = t_crit_975(m - 1)?;
    Ok(Some(Aligned {
        pairs: m,
        cycle_lag_samples: lag,
        slope_mb_per_h: py_round4(mean),
        ci95: [py_round4(mean - t * se), py_round4(mean + t * se)],
    }))
}

fn classify(ci: &[f64; 2]) -> &'static str {
    let (lower, upper) = (ci[0], ci[1]);
    if upper <= BUDGET {
        "通过"
    } else if lower > BUDGET {
        "违反"
    } else {
        "无权判定"
    }
}

#[derive(Clone)]
struct Sample {
    elapsed: f64,
    rss: f64,
    pid: PidValue,
    event_missing: Option<f64>,
    threads: i64,
    handles: i64,
    deleted_total: i64,
}

#[derive(Clone, PartialEq)]
enum PidValue {
    Null,
    Number(String),
    Text(String),
    Other,
}

impl PidValue {
    fn from_json(value: Option<&Json>) -> Self {
        match value {
            None | Some(Json::Null) => PidValue::Null,
            Some(Json::Number(text)) => PidValue::Number(text.clone()),
            Some(Json::String(text)) => PidValue::Text(text.clone()),
            Some(_) => PidValue::Other,
        }
    }

    /// Python `str(p)`：整数原样、null → "None"、字符串原样。
    fn display(&self) -> String {
        match self {
            PidValue::Null => "None".to_string(),
            PidValue::Number(text) | PidValue::Text(text) => text.clone(),
            PidValue::Other => "None".to_string(),
        }
    }
}

fn as_f64(value: &Json) -> Option<f64> {
    match value {
        Json::Number(text) => text.parse::<f64>().ok(),
        _ => None,
    }
}

fn as_i64(value: &Json) -> Option<i64> {
    match value {
        Json::Number(text) => text
            .parse::<i64>()
            .ok()
            .or_else(|| text.parse::<f64>().ok().map(|rounded| rounded as i64)),
        _ => None,
    }
}

fn sample_from(row: &Json) -> Result<Sample, String> {
    let elapsed = row
        .get("elapsed_hours")
        .and_then(as_f64)
        .ok_or_else(|| "sample 缺 elapsed_hours".to_string())?;
    let rss = row
        .get("rss_mb")
        .and_then(as_f64)
        .ok_or_else(|| "sample 缺 rss_mb".to_string())?;
    Ok(Sample {
        elapsed,
        rss,
        pid: PidValue::from_json(row.get("pid")),
        event_missing: row.get("event_missing").and_then(as_f64),
        threads: row.get("threads").and_then(as_i64).unwrap_or(-1),
        handles: row.get("handles").and_then(as_i64).unwrap_or(-1),
        deleted_total: row.get("deleted_total").and_then(as_i64).unwrap_or(0),
    })
}

/// Python 兼容的 JSON 值树（保留插入顺序与 int/float 区分）。
enum Pv {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    Arr(Vec<Pv>),
    Obj(Vec<(&'static str, Pv)>),
}

fn indent(level: usize) -> String {
    "  ".repeat(level)
}

fn render(value: &Pv, level: usize) -> String {
    match value {
        Pv::Null => "null".to_string(),
        Pv::Bool(flag) => {
            if *flag {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        Pv::Int(number) => number.to_string(),
        Pv::Float(value) => py_repr(*value),
        Pv::Str(text) => format!("\"{}\"", json::escape(text)),
        Pv::Arr(items) => {
            if items.is_empty() {
                return "[]".to_string();
            }
            let mut out = String::from("[\n");
            for (index, item) in items.iter().enumerate() {
                out.push_str(&indent(level + 1));
                out.push_str(&render(item, level + 1));
                out.push_str(if index + 1 == items.len() {
                    "\n"
                } else {
                    ",\n"
                });
            }
            out.push_str(&indent(level));
            out.push(']');
            out
        }
        Pv::Obj(pairs) => {
            if pairs.is_empty() {
                return "{}".to_string();
            }
            let mut out = String::from("{\n");
            for (index, (key, item)) in pairs.iter().enumerate() {
                out.push_str(&indent(level + 1));
                out.push('"');
                out.push_str(key);
                out.push_str("\": ");
                out.push_str(&render(item, level + 1));
                out.push_str(if index + 1 == pairs.len() {
                    "\n"
                } else {
                    ",\n"
                });
            }
            out.push_str(&indent(level));
            out.push('}');
            out
        }
    }
}

fn json_field(source: &Json, key: &str) -> Pv {
    match source.get(key) {
        None | Some(Json::Null) => Pv::Null,
        Some(Json::Bool(flag)) => Pv::Bool(*flag),
        Some(Json::Number(text)) => match text.parse::<i64>() {
            Ok(number) => Pv::Int(number),
            Err(_) => match text.parse::<f64>() {
                Ok(value) => Pv::Float(value),
                Err(_) => Pv::Str(text.clone()),
            },
        },
        Some(Json::String(text)) => Pv::Str(text.clone()),
        Some(_) => Pv::Null,
    }
}

fn python_str(value: Option<f64>) -> String {
    value.map_or_else(|| "None".to_string(), py_repr)
}

fn python_bool(flag: bool) -> &'static str {
    if flag { "True" } else { "False" }
}

/// 三态结论集合（verdicts 是 3 元字符串集的成员判定）。
#[derive(Clone, Copy, Default)]
struct Verdicts {
    pass: bool,
    fail: bool,
    undetermined: bool,
}

impl Verdicts {
    fn add(&mut self, verdict: &str) {
        match verdict {
            "通过" => self.pass = true,
            "违反" => self.fail = true,
            _ => self.undetermined = true,
        }
    }

    fn only_pass(&self) -> bool {
        self.pass && !self.fail && !self.undetermined
    }

    fn only_fail(&self) -> bool {
        self.fail && !self.pass && !self.undetermined
    }

    fn pass_and_fail(&self) -> bool {
        self.pass && self.fail && !self.undetermined
    }
}

pub(crate) fn gate_analyze_nfr204(root: &Path, args: &[String]) -> Result<i32, String> {
    if args.len() != 1 {
        eprintln!("用法：whcode-xtask analyze-nfr204 <timeseries.jsonl>");
        return Ok(2);
    }
    let path = match safe_path(&args[0], root) {
        Ok(path) => path,
        Err(message) => {
            // Python 版对越界路径 raise SystemExit → 退出码 1；此处沿用 xtask 参数错误口径 2。
            eprintln!("{message}");
            return Ok(2);
        }
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            println!("::error title=NFR-204::无法读取 {}: {err}", path.display());
            return Ok(2);
        }
    };

    let mut samples: Vec<Sample> = Vec::new();
    let mut summary: Option<Json> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let row = match json::parse(line) {
            Ok(row) => row,
            Err(err) => {
                println!("::error title=NFR-204::无法解析行: {err}");
                return Ok(2);
            }
        };
        match row.get("kind").and_then(Json::as_str) {
            Some("sample") => match sample_from(&row) {
                Ok(sample) => samples.push(sample),
                Err(message) => {
                    println!("::error title=NFR-204::{message}");
                    return Ok(2);
                }
            },
            Some("summary") => summary = Some(row),
            _ => {}
        }
    }
    let Some(summary) = summary else {
        println!("::error title=NFR-204::缺少 sample 或 summary 行（零不等于通过）");
        return Ok(2);
    };
    if samples.is_empty() {
        println!("::error title=NFR-204::缺少 sample 或 summary 行（零不等于通过）");
        return Ok(2);
    }

    let n = samples.len();
    let warmup = (0.1 * n as f64).ceil() as usize;
    let subset: Vec<(f64, f64)> = samples[warmup..]
        .iter()
        .map(|sample| (sample.elapsed, sample.rss))
        .collect();
    let (slope, se) = match ols_slope(&subset) {
        Ok(pair) => pair,
        Err(message) => {
            println!("::error title=NFR-204::{message}");
            return Ok(2);
        }
    };
    let tcrit = t_crit_975(subset.len() - 2)?;
    let ols_ci = [slope - tcrit * se, slope + tcrit * se];
    let boot_ci = bootstrap_ci(&subset);

    let mut distinct_pids: Vec<PidValue> = Vec::new();
    for sample in &samples {
        if !distinct_pids.contains(&sample.pid) {
            distinct_pids.push(sample.pid.clone());
        }
    }
    let single_pid = distinct_pids.len() == 1 && distinct_pids[0] != PidValue::Null;
    let missing_ok = samples
        .iter()
        .all(|sample| sample.event_missing.is_some_and(|value| value == 0.0));
    let threads_values: Vec<i64> = samples.iter().map(|sample| sample.threads).collect();
    let handles_values: Vec<i64> = samples.iter().map(|sample| sample.handles).collect();
    let (threads_ok, threads_note) = no_sustained_growth(&threads_values);
    let (handles_ok, handles_note) = no_sustained_growth(&handles_values);

    let build_profile = summary.get("build_profile").and_then(Json::as_str);
    let release_ok = build_profile == Some("release");

    let deleted: Vec<i64> = samples.iter().map(|sample| sample.deleted_total).collect();
    let lag = cycle_lag(&deleted);
    let aligned = match lag {
        Some(lag) => aligned_slope(&samples, lag, warmup)?,
        None => None,
    };

    let steady_subset: Vec<(f64, f64)> = samples[n / 2..]
        .iter()
        .map(|sample| (sample.elapsed, sample.rss))
        .collect();
    let steady_class = if steady_subset.len() >= 5 {
        let (steady_slope, steady_se) = ols_slope(&steady_subset)?;
        let steady_t = t_crit_975(steady_subset.len() - 2)?;
        // Python 原脚本对稳态区间**不**先 round，直接 classify；保持同口径。
        Some(classify(&[
            steady_slope - steady_t * steady_se,
            steady_slope + steady_t * steady_se,
        ]))
    } else {
        None
    };

    let mean_rss = samples.iter().map(|sample| sample.rss).sum::<f64>() / n as f64;
    let sigma = (samples
        .iter()
        .map(|sample| (sample.rss - mean_rss) * (sample.rss - mean_rss))
        .sum::<f64>()
        / (n - 1) as f64)
        .sqrt();
    let minimal_detectable = py_round4(1.645 * se);

    let b_fl_value: Option<f64> = match summary.get("rss_slope_mb_per_h") {
        Some(Json::Number(text)) => text.parse::<f64>().ok(),
        _ => {
            let first = &samples[0];
            let last = &samples[n - 1];
            if last.elapsed > first.elapsed {
                Some((last.rss - first.rss) / (last.elapsed - first.elapsed))
            } else {
                None
            }
        }
    };

    let prereq_met =
        release_ok && n >= MIN_SAMPLES && single_pid && missing_ok && threads_ok && handles_ok;

    let ols_rounded = [py_round4(ols_ci[0]), py_round4(ols_ci[1])];
    let mut verdicts = Verdicts::default();
    verdicts.add(classify(&ols_rounded));
    if let Some(aligned) = &aligned {
        verdicts.add(classify(&aligned.ci95));
    }

    let b_class = match b_fl_value {
        Some(value) => {
            if value <= BUDGET {
                "通过"
            } else if value > 1.0 {
                "违反"
            } else {
                "无权判定"
            }
        }
        None => "无权判定",
    };
    let conflict = (verdicts.pass && b_class == "违反")
        || (verdicts.fail && b_class == "通过")
        || (verdicts.pass && verdicts.fail);
    let b_fl_warmup_artifact =
        verdicts.only_pass() && b_class == "违反" && steady_class == Some("通过");

    let (verdict, exit_code) = if !prereq_met {
        ("无权判定（前置不满足）", 1)
    } else if (conflict && !b_fl_warmup_artifact) || verdicts.pass_and_fail() {
        ("无权判定（估计量结论冲突，不得择优引用）", 0)
    } else if b_fl_warmup_artifact || (verdicts.only_pass() && b_class != "违反") {
        ("通过", 0)
    } else if verdicts.only_fail() && b_class != "通过" {
        ("违反", 1)
    } else {
        ("无权判定（区间跨越 0.5，须登记并升级 24 h 深检）", 0)
    };

    let pids_sorted: Vec<String> = {
        let mut values: Vec<String> = distinct_pids.iter().map(PidValue::display).collect();
        values.sort();
        values
    };

    let mut estimates: Vec<Pv> = Vec::new();
    estimates.push(Pv::Obj(vec![
        ("name", Pv::Str("warmup_ols".to_string())),
        ("slope", Pv::Float(py_round4(slope))),
        ("se", Pv::Float(py_round4(se))),
        (
            "ci95_t",
            Pv::Arr(ols_rounded.iter().map(|v| Pv::Float(*v)).collect()),
        ),
        (
            "ci95_bootstrap",
            Pv::Arr(boot_ci.iter().map(|v| Pv::Float(py_round4(*v))).collect()),
        ),
        ("verdict", Pv::Str(classify(&ols_rounded).to_string())),
    ]));
    if let Some(aligned) = &aligned {
        estimates.push(Pv::Obj(vec![
            ("pairs", Pv::Int(aligned.pairs as i64)),
            (
                "cycle_lag_samples",
                Pv::Int(aligned.cycle_lag_samples as i64),
            ),
            ("slope_mb_per_h", Pv::Float(aligned.slope_mb_per_h)),
            (
                "ci95",
                Pv::Arr(vec![Pv::Float(aligned.ci95[0]), Pv::Float(aligned.ci95[1])]),
            ),
            ("name", Pv::Str("phase_aligned".to_string())),
            ("verdict", Pv::Str(classify(&aligned.ci95).to_string())),
        ]));
    }

    let steady_pv = match steady_class {
        Some(class) => Pv::Str(class.to_string()),
        None => Pv::Null,
    };
    let b_fl_pv = match b_fl_value {
        Some(value) => Pv::Float(value),
        None => Pv::Null,
    };

    let result = Pv::Obj(vec![
        ("verdict", Pv::Str(verdict.to_string())),
        ("exit_code", Pv::Int(i64::from(exit_code))),
        ("budget_mb_per_h", Pv::Float(BUDGET)),
        (
            "prerequisites",
            Pv::Obj(vec![
                ("release_build", Pv::Bool(release_ok)),
                ("samples_ge_60", Pv::Bool(n >= MIN_SAMPLES)),
                ("sample_count", Pv::Int(n as i64)),
                ("single_pid", Pv::Bool(single_pid)),
                (
                    "pids",
                    Pv::Arr(pids_sorted.iter().map(|p| Pv::Str(p.clone())).collect()),
                ),
                ("event_missing_zero", Pv::Bool(missing_ok)),
                ("threads_constant", Pv::Bool(threads_ok)),
                ("handles_constant", Pv::Bool(handles_ok)),
            ]),
        ),
        ("threads_note", Pv::Str(threads_note.clone())),
        ("handles_note", Pv::Str(handles_note.clone())),
        ("first_last_slope_mb_per_h", b_fl_pv),
        ("first_last_class", Pv::Str(b_class.to_string())),
        ("b_fl_warmup_artifact", Pv::Bool(b_fl_warmup_artifact)),
        ("steady_state_class", steady_pv),
        ("estimates", Pv::Arr(estimates)),
        (
            "noise",
            Pv::Obj(vec![
                ("sigma_mb", Pv::Float(py_round4(sigma))),
                (
                    "minimal_detectable_slope_mb_per_h",
                    Pv::Float(minimal_detectable),
                ),
                ("warmup_discarded", Pv::Int(warmup as i64)),
                ("bootstrap_reps", Pv::Int(BOOTSTRAP_REPS as i64)),
                ("bootstrap_seed", Pv::Int(i64::from(BOOTSTRAP_SEED))),
            ]),
        ),
        (
            "summary_fields",
            Pv::Obj(vec![
                ("build_profile", json_field(&summary, "build_profile")),
                ("duckdb_version", json_field(&summary, "duckdb_version")),
                (
                    "memory_limit_setting",
                    json_field(&summary, "memory_limit_setting"),
                ),
                ("threads_setting", json_field(&summary, "threads_setting")),
                ("samples", json_field(&summary, "samples")),
                (
                    "event_missing_last",
                    json_field(&summary, "event_missing_last"),
                ),
            ]),
        ),
        ("method", Pv::Str(METHOD.to_string())),
    ]);

    let document = format!("{}\n", render(&result, 0));
    let out_path = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("nfr204-verdict.json");
    std::fs::write(&out_path, &document).map_err(|err| format!("{}：{err}", out_path.display()))?;

    let aligned_display = aligned
        .as_ref()
        .map_or_else(|| "未取得".to_string(), |a| py_repr(a.slope_mb_per_h));
    let ci95_display = format!(
        "[{}]",
        ols_rounded
            .iter()
            .map(|v| py_repr(*v))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let notice = format!(
        "verdict={verdict}; b_fl={}; ols={} CI95={ci95_display} ({}); aligned={aligned_display}; \
         sigma={}; min_detect={}; prereq={}; threads={threads_note}; handles={handles_note}; \
         pid 单一={}; event_missing 全程零={}; build_profile={}; 详情见 nfr204-verdict.json",
        python_str(b_fl_value),
        py_repr(py_round4(slope)),
        classify(&ols_rounded),
        py_repr(py_round4(sigma)),
        py_repr(minimal_detectable),
        if prereq_met { "满足" } else { "不满足" },
        python_bool(single_pid),
        python_bool(missing_ok),
        build_profile.unwrap_or("None"),
    );
    println!("::notice title=NFR-204 组合判据::{notice}");
    print!("{document}");

    Ok(exit_code)
}

const METHOD: &str = "ADR-025 修订记录（2026-10-26 批准；2026-11-02 增补：线程/句柄前置\
改'无持续增长'（允许预热下降与清理周期瞬态、检测持续增长），\
b_fl 冲突经稳态（后 50%）一致解析为预热伪影时不阻断）：预热丢弃前 10% 样本；\
相位对齐按 deleted_total 跳变推断清理周期后同相位跨周期配对；\
三态结论与冲突条款见 ADR；本脚本由 CI 程序化实施，人工不得改写数值";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt19937_matches_cpython_randrange_sequence() {
        let mut rng = Mt19937::seeded(BOOTSTRAP_SEED);
        let sequence: Vec<u32> = (0..10).map(|_| rng.randrange(90)).collect();
        assert_eq!(sequence, [14, 29, 86, 17, 62, 51, 69, 11, 1, 51]);
        // n=100 前五个与 n=90 相同（bit_length=7 且 <90）。
        let mut rng100 = Mt19937::seeded(BOOTSTRAP_SEED);
        let first5: Vec<u32> = (0..5).map(|_| rng100.randrange(100)).collect();
        assert_eq!(first5, [14, 29, 86, 17, 62]);
    }

    #[test]
    fn t_crit_interpolates_and_caps_at_infinity() {
        assert!((t_crit_975(10).unwrap() - 2.228).abs() < 1e-12);
        assert!((t_crit_975(120).unwrap() - T_INF).abs() < 1e-12);
        // df=11 落在 (10,12) 之间：2.228 + (2.179-2.228)*(11-10)/(12-10)
        let expected = 2.228 + (2.179 - 2.228) * 1.0 / 2.0;
        assert!((t_crit_975(11).unwrap() - expected).abs() < 1e-12);
    }

    #[test]
    fn py_repr_appends_decimal_point_for_integers() {
        assert_eq!(py_repr(0.5), "0.5");
        assert_eq!(py_repr(0.307), "0.307");
        assert_eq!(py_repr(2.0), "2.0");
        assert_eq!(py_repr(0.0), "0.0");
        assert_eq!(py_repr(1.5885), "1.5885");
    }

    #[test]
    fn ols_slope_recovers_line() {
        let points: Vec<(f64, f64)> = (0..50).map(|i| (i as f64, 2.0 * i as f64 + 3.0)).collect();
        let (slope, se) = ols_slope(&points).unwrap();
        assert!((slope - 2.0).abs() < 1e-9);
        assert!(se < 1e-9);
    }

    #[test]
    fn no_sustained_growth_allows_warmup_drop_and_transients() {
        let values = vec![12, 12, 12, 10, 10, 10, 11, 10, 10, 10];
        let (ok, note) = no_sustained_growth(&values);
        assert!(ok, "{note}");
    }

    #[test]
    fn no_sustained_growth_flags_growth() {
        let values = vec![10, 10, 10, 11, 12, 13, 14, 15, 16, 17];
        let (ok, _) = no_sustained_growth(&values);
        assert!(!ok);
    }

    #[test]
    fn cycle_lag_reads_median_jump_spacing() {
        let mut deleted = vec![0; 100];
        deleted[20..].fill(5);
        deleted[40..].fill(10);
        assert_eq!(cycle_lag(&deleted), Some(20));
        assert_eq!(cycle_lag(&[0, 1, 1, 1]), None);
    }

    #[test]
    fn render_matches_python_indent_shape() {
        let value = Pv::Obj(vec![
            ("a", Pv::Int(1)),
            ("b", Pv::Arr(vec![Pv::Float(0.5), Pv::Float(0.307)])),
        ]);
        let text = render(&value, 0);
        assert!(text.starts_with("{\n  \"a\": 1,\n"));
        assert!(text.contains("  \"b\": [\n    0.5,\n    0.307\n  ]"));
        assert!(text.ends_with("\n}"));
    }
}
