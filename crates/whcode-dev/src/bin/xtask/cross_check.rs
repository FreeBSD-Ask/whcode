//! `cross-check` 门禁：本机对 BSD 目标做 `cargo check`，记录代码级兼容证据与
//! 完整工作区的**预期失败**原因（T457／FR-828／ADR-107）。
//!
//! 等价目标：`.github/scripts/platform-matrix/cross-check.py`（G5-02／B5 平台脚本迁移）。
//! 两个结论都必须如实落盘：
//!
//! 1. 先排除含原生 C 依赖的 crate（`whcode-store`、`whcode-bin`、`whcode-ssh`）后，
//!    子集类型检查应通过；
//! 2. 完整工作区检查**预期失败**——摘录第一条错误摘要，证明阻塞是“缺目标 C 工具链”
//!    这一具体原因，而非猜测。
//!
//! 纪律：`cargo check` 只做类型检查、不链接、不运行，**不构成** V-001／V-002／V-004 的
//! 平台通过结论（ADR-010、G-01）。产物 JSON 每条结果都带 `is_runtime_evidence: false`。
//!
//! 与 Python 版的实现差异（不影响 JSON 结构）：
//! - 子进程 stdin 一律接 null（Python 继承父进程）；两条命令都不依赖交互输入，绑定 null
//!   让本地与 CI 行为一致，且避免等待输入导致假超时；
//! - 读流改由独立线程并发抽取后再拼接（stdout 在前、stderr 在后），与 Python
//!   `capture_output=True` 的拼接顺序相同，且不会因管道缓冲写满而假死；
//! - rustup 查询超时／启动失败时按“目标未安装”处理（返回空集合→写 skipped 条目），
//!   Python 版此时会抛异常终止；本门禁不因探测失败而放弃已能取得的证据。
//!
//! 用法：`whcode-xtask cross-check [输出目录，默认 artifacts]`。

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::json::escape;
use crate::paths::safe_path;

/// 未取得证据的固定前缀（与 Python 版 `NO_EVIDENCE` 同形）。
const NO_EVIDENCE: &str = "<未取得证据";

/// 排除名单：依赖图里有目标平台 C 代码的 crate（含传递依赖它们的 bin）。
const EXCLUDED: [&str; 3] = ["whcode-store", "whcode-bin", "whcode-ssh"];

/// 被检查的 BSD 目标（均须先用 `rustup target add` 安装 std）。
const TARGETS: [&str; 2] = ["x86_64-unknown-freebsd", "x86_64-unknown-netbsd"];

/// 产物 JSON 的固定说明字段（与 Python 版逐字同形）。
const HOST: &str = "见 deps-windows.txt 的 host_triple（本脚本不重复探测）";
const EXCLUSION_REASON: &str =
    "依赖图含目标平台原生代码：store→缺少 BSD 原生 libduckdb；ssh→russh→aws-lc-rs";
const DISCIPLINE: &str =
    "cargo check 只做类型检查（不链接、不运行），不构成平台运行验证（ADR-010、G-01）";
const DEFAULT_NOTE: &str = "cargo check 只做类型检查，不构成运行验证（ADR-010、G-01）";
const FULL_PASS_NOTE: &str =
    "完整工作区交叉检查通过：与记录的阻塞不符，须复核 ADR-DB-BUILD 与依赖图";

/// cargo 子集检查超时（秒）。
const CARGO_TIMEOUT_SECS: u64 = 3600;
/// rustup 查询超时（秒）。
const RUSTUP_TIMEOUT_SECS: u64 = 120;

/// 一次 `cargo check` 的结果（字段顺序即 JSON 序列化顺序）。
#[derive(Debug, Clone)]
pub(crate) struct RunRecord {
    pub(crate) command: String,
    pub(crate) exit_code: i32,
    pub(crate) elapsed_seconds: f64,
    pub(crate) passed: bool,
    pub(crate) failure_reason: Option<String>,
    pub(crate) is_runtime_evidence: bool,
    pub(crate) note: String,
}

/// 单个目标的检查形态：未安装（skipped）或已执行两条命令。
#[derive(Debug, Clone)]
pub(crate) enum TargetOutcome {
    Skipped { reason: String },
    Checked { subset: RunRecord, full: RunRecord },
}

/// 子进程捕获结果：退出码与分开保存的两路文本。
struct Capture {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

/// 门禁入口：返回进程退出码（0 表示两条命令都执行并落盘，含目标未安装的 skipped 情形）。
///
/// # Errors
///
/// 输出目录越界、目录无法创建或报告无法写出时返回错误文本（调用方以退出码 2 处理）。
pub(crate) fn gate_cross_check(root: &Path, args: &[String]) -> Result<i32, String> {
    let raw = args.first().map_or("artifacts", String::as_str);
    // 输出目录先做越界限制再创建：与 Python `_safe_out_dir` ＋ `mkdir` 的顺序一致。
    let out_dir = safe_path(raw, root)?;
    std::fs::create_dir_all(&out_dir)
        .map_err(|err| format!("无法创建输出目录 {}：{err}", out_dir.display()))?;

    let Some(cargo) = cargo_path() else {
        eprintln!("cargo 不存在：无法执行跨目标检查");
        return Ok(1);
    };

    // Python 版在运行检查前就固定时间戳，这里同口径（时间戳表示“开工时刻”）。
    let generated_at_utc = utc_now();
    let available = installed_targets();
    let mut targets: Vec<(String, TargetOutcome)> = Vec::new();

    for target in TARGETS {
        if !available.contains(target) {
            targets.push((
                target.to_string(),
                TargetOutcome::Skipped {
                    reason: format!("目标未安装：先执行 rustup target add {target}"),
                },
            ));
            continue;
        }

        let subset_args = subset_args(target);
        let full_args = full_args(target);

        println!("检查 {target}（排除 {}）…", EXCLUDED.join(", "));
        let subset = run_cargo(root, &cargo, &subset_args);
        println!(
            "  子集：{}（{}s）",
            if subset.passed { "通过" } else { "失败" },
            format_float(subset.elapsed_seconds)
        );

        println!("检查 {target}（完整工作区，预期失败）…");
        let mut full = run_cargo(root, &cargo, &full_args);
        println!(
            "  完整：{}（{}s）",
            if full.passed {
                "意外通过"
            } else {
                "按预期失败"
            },
            format_float(full.elapsed_seconds)
        );
        if full.passed {
            // 阻塞可能已被解除（例如装了交叉 C 工具链）；如实记录，提示复核 ADR-DB-BUILD。
            full.note = FULL_PASS_NOTE.to_string();
        }

        targets.push((target.to_string(), TargetOutcome::Checked { subset, full }));
    }

    let report = render_report(&generated_at_utc, &targets);
    let out_file = out_dir.join("cross-check-windows.json");
    std::fs::write(&out_file, report)
        .map_err(|err| format!("写入 {} 失败：{err}", out_file.display()))?;
    println!("已写出 {}", out_file.display());
    // “完整工作区预期失败”不是脚本失败：脚本自身的成功标准是两条命令都执行并落盘。
    Ok(0)
}

/// 子集检查参数：`check --workspace --exclude=… --target=…`。
fn subset_args(target: &str) -> Vec<String> {
    let mut args = vec!["check".to_string(), "--workspace".to_string()];
    for name in EXCLUDED {
        args.push(format!("--exclude={name}"));
    }
    args.push(format!("--target={target}"));
    args
}

/// 完整工作区检查参数：`check --workspace --target=…`。
fn full_args(target: &str) -> Vec<String> {
    vec![
        "check".to_string(),
        "--workspace".to_string(),
        format!("--target={target}"),
    ]
}

/// 执行一条 `cargo` 命令并组装记录。子进程启动失败记为退出码 -1（不静默通过）。
fn run_cargo(root: &Path, cargo: &Path, args: &[String]) -> RunRecord {
    let command = std::iter::once(cargo.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .collect::<Vec<String>>()
        .join(" ");
    let started = Instant::now();
    let capture = execute(
        cargo,
        args,
        Some(root),
        Duration::from_secs(CARGO_TIMEOUT_SECS),
    )
    .unwrap_or_else(|err| Capture {
        exit_code: -1,
        stdout: err,
        stderr: String::new(),
    });
    let elapsed_seconds = round_one_decimal(started.elapsed().as_secs_f64());
    let output = format!("{}{}", capture.stdout, capture.stderr);
    let passed = capture.exit_code == 0;
    let failure_reason = if passed {
        None
    } else {
        Some(first_failure_reason(&output, capture.exit_code))
    };
    RunRecord {
        command,
        exit_code: capture.exit_code,
        elapsed_seconds,
        passed,
        failure_reason,
        is_runtime_evidence: false,
        note: DEFAULT_NOTE.to_string(),
    }
}

/// 选择失败原因：按 Python `FAILURE_PATTERNS` 的优先级取首个命中，否则给出兜底文案。
///
/// 优先级顺序敏感——同一份输出可能同时命中多条模式，先命中者胜（find tool ＞ cc-rs ＞
/// could not compile ＞ 通用 error）。命中文本先 `trim` 再截断到 300 个字符。
#[must_use]
pub(crate) fn first_failure_reason(output: &str, exit_code: i32) -> String {
    let matched = match_find_tool(output)
        .or_else(|| match_cc_rs(output))
        .or_else(|| match_could_not_compile(output))
        .or_else(|| match_error_head(output));
    match matched {
        Some(text) => truncate_chars(text.trim(), 300),
        None => format!("{NO_EVIDENCE}：退出码 {exit_code}，未匹配已知失败模式>"),
    }
}

/// 模式 1：`failed to find tool "<非空>": program not found.*`（`.*` 不跨行）。
fn match_find_tool(output: &str) -> Option<String> {
    const HEAD: &str = "failed to find tool \"";
    const SUFFIX: &str = ": program not found";
    for (start, _) in output.match_indices(HEAD) {
        let rest = &output[start + HEAD.len()..];
        if let Some(close) = rest.find('"')
            && close > 0
            && rest[close + 1..].starts_with(SUFFIX)
        {
            // 命中终止于 `.*` 所在行的行尾（而非 `failed` 所在行），与 Python 同口径。
            let marker = start + HEAD.len() + close + 1 + SUFFIX.len();
            let end = output[marker..]
                .find('\n')
                .map_or(output.len(), |offset| marker + offset);
            return Some(output[start..end].to_string());
        }
    }
    None
}

/// 模式 2：`error occurred in cc-rs:.*`（`.*` 不跨行）。
fn match_cc_rs(output: &str) -> Option<String> {
    const HEAD: &str = "error occurred in cc-rs:";
    let start = output.find(HEAD)?;
    let end = output[start..]
        .find('\n')
        .map_or(output.len(), |offset| start + offset);
    Some(output[start..end].to_string())
}

/// 模式 3：`^error: could not compile .*`（行首锚定）。
fn match_could_not_compile(output: &str) -> Option<String> {
    const HEAD: &str = "error: could not compile ";
    output
        .split('\n')
        .find(|line| line.starts_with(HEAD))
        .map(str::to_string)
}

/// 模式 4：`^error(\[\w+\])?: .*`（行首锚定）。
fn match_error_head(output: &str) -> Option<String> {
    output
        .split('\n')
        .find(|line| is_error_head(line))
        .map(str::to_string)
}

/// 判断一行是否以 `error`／`error[<word>]` 开头并紧跟 `: `。
fn is_error_head(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("error") else {
        return false;
    };
    let rest = if let Some(inner) = rest.strip_prefix('[') {
        let Some(close) = inner.find(']') else {
            return false;
        };
        let word = &inner[..close];
        if word.is_empty() || !word.chars().all(|c| c == '_' || c.is_alphanumeric()) {
            return false;
        }
        &inner[close + 1..]
    } else {
        rest
    };
    rest.starts_with(": ")
}

/// 按字符截断（Python 切片按字符计，不按字节）。
#[must_use]
pub(crate) fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// 解析 `rustup target list --installed` 的 stdout：去空白、丢空行、按行成集合。
#[must_use]
pub(crate) fn parse_installed_targets(stdout: &str) -> BTreeSet<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// 查询已安装目标；rustup 缺失或探测失败时返回空集合（按“未安装”处理）。
fn installed_targets() -> BTreeSet<String> {
    let Some(exe) = rustup_path() else {
        return BTreeSet::new();
    };
    let args = vec![
        "target".to_string(),
        "list".to_string(),
        "--installed".to_string(),
    ];
    match execute(&exe, &args, None, Duration::from_secs(RUSTUP_TIMEOUT_SECS)) {
        Ok(capture) if capture.exit_code == 0 => parse_installed_targets(&capture.stdout),
        _ => BTreeSet::new(),
    }
}

/// 定位 cargo：`CARGO` 环境变量 → `~/.cargo/bin/cargo.exe` → `~/.cargo/bin/cargo` → PATH。
#[must_use]
pub(crate) fn cargo_path() -> Option<PathBuf> {
    let env_cargo = std::env::var_os("CARGO").map(PathBuf::from);
    let home_bin = home_dir().map(|home| home.join(".cargo").join("bin"));
    resolve_cargo(env_cargo, home_bin.as_deref(), find_in_path)
}

/// 纯函数形式的 cargo 选择逻辑（便于分支测试，不触碰真实环境）。
#[must_use]
pub(crate) fn resolve_cargo<F>(
    env_cargo: Option<PathBuf>,
    home_cargo_bin: Option<&Path>,
    path_lookup: F,
) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<PathBuf>,
{
    if let Some(hit) = env_cargo
        && hit.is_file()
    {
        return Some(hit);
    }
    if let Some(bin) = home_cargo_bin {
        for name in ["cargo.exe", "cargo"] {
            let candidate = bin.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    path_lookup("cargo")
}

/// 定位 rustup：`~/.cargo/bin/rustup.exe` → `~/.cargo/bin/rustup` → PATH。
fn rustup_path() -> Option<PathBuf> {
    if let Some(bin) = home_dir().map(|home| home.join(".cargo").join("bin")) {
        for name in ["rustup.exe", "rustup"] {
            let candidate = bin.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path("rustup")
}

/// 在 PATH 各目录中查找可执行文件（Windows 按 PATHEXT 追加扩展名）。
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if std::env::consts::OS == "windows" {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
            .split(';')
            .filter(|ext| !ext.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    for dir in std::env::split_paths(&path_var) {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if std::env::consts::OS == "windows" {
            for extension in &extensions {
                let candidate = dir.join(format!("{name}{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// 解析用户主目录：`HOME` → `USERPROFILE` → `HOMEDRIVE`＋`HOMEPATH`。
fn home_dir() -> Option<PathBuf> {
    for key in ["HOME", "USERPROFILE"] {
        if let Some(value) = std::env::var_os(key)
            && !value.is_empty()
        {
            return Some(PathBuf::from(value));
        }
    }
    if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
    {
        let mut combined = drive;
        combined.push(path);
        if !combined.is_empty() {
            return Some(PathBuf::from(combined));
        }
    }
    None
}

/// 启动子进程，最多等待 `timeout`；超时即终止并回收，输出改写为超时标记。
fn execute(
    exe: &Path,
    args: &[String],
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<Capture, String> {
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("启动 {} 失败：{err}", exe.display()))?;
    let stdout_reader = child.stdout.take().map(spawn_reader);
    let stderr_reader = child.stderr.take().map(spawn_reader);

    let started = Instant::now();
    let mut timed_out = false;
    let mut wait_error: Option<String> = None;
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    let _killed = child.kill();
                    let _waited = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                let _killed = child.kill();
                let _waited = child.wait();
                wait_error = Some(format!("等待 {} 失败：{err}", exe.display()));
                break None;
            }
        }
    };
    let stdout = stdout_reader.map_or_else(Vec::new, |handle| handle.join().unwrap_or_default());
    let stderr = stderr_reader.map_or_else(Vec::new, |handle| handle.join().unwrap_or_default());
    if let Some(err) = wait_error {
        return Err(err);
    }
    if timed_out {
        return Ok(Capture {
            exit_code: -1,
            stdout: format!("{NO_EVIDENCE}：命令超时>"),
            stderr: String::new(),
        });
    }
    Ok(Capture {
        exit_code: exit_code.unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// 起一个读线程把整条流读到内存（避免管道写满造成假死）。
fn spawn_reader<R>(mut reader: R) -> std::thread::JoinHandle<Vec<u8>>
where
    R: Read + Send + 'static,
{
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _read = reader.read_to_end(&mut buffer);
        buffer
    })
}

/// 四舍五入到一位小数（Python `round(x, 1)`；墙钟测量不会踩到半值平局）。
fn round_one_decimal(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// 以 Python `str(float)`／`json.dumps` 同形输出浮点数：整数也带 `.0`。
#[must_use]
pub(crate) fn format_float(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

/// 生成 UTC 时间串（`%Y-%m-%dT%H:%M:%SZ`），不引入日期库。
fn utc_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_utc(seconds)
}

/// 把 Unix 秒格式化为 UTC 时间串（Hinnant 的 civil-from-days 算法）。
#[must_use]
pub(crate) fn format_utc(epoch_seconds: u64) -> String {
    let days = (epoch_seconds / 86_400) as i64;
    let remainder = epoch_seconds % 86_400;
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 由“1970-01-01 起的天数”反推公历年月日。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

/// 报告 JSON：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形
/// （2 空格缩进、中文字符不转义、字段顺序固定、结尾换行）。
#[must_use]
pub(crate) fn render_report(generated_at_utc: &str, targets: &[(String, TargetOutcome)]) -> String {
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!(
        "  \"generated_at_utc\": \"{}\",\n",
        escape(generated_at_utc)
    ));
    text.push_str(&format!("  \"host\": \"{}\",\n", escape(HOST)));
    text.push_str("  \"excluded_crates\": [\n");
    for (index, name) in EXCLUDED.iter().enumerate() {
        text.push_str(&format!("    \"{}\"", escape(name)));
        text.push_str(if index + 1 == EXCLUDED.len() {
            "\n"
        } else {
            ",\n"
        });
    }
    text.push_str("  ],\n");
    text.push_str(&format!(
        "  \"exclusion_reason\": \"{}\",\n",
        escape(EXCLUSION_REASON)
    ));
    text.push_str(&format!("  \"discipline\": \"{}\",\n", escape(DISCIPLINE)));
    text.push_str("  \"targets\": {\n");
    for (index, (name, outcome)) in targets.iter().enumerate() {
        text.push_str(&format!("    \"{}\": {{\n", escape(name)));
        match outcome {
            TargetOutcome::Skipped { reason } => {
                text.push_str("      \"skipped\": true,\n");
                text.push_str(&format!("      \"reason\": \"{}\",\n", escape(reason)));
                text.push_str("      \"is_runtime_evidence\": false\n");
            }
            TargetOutcome::Checked { subset, full } => {
                text.push_str("      \"subset_check\": ");
                text.push_str(&render_run(subset, 6));
                text.push_str(",\n");
                text.push_str("      \"full_workspace_check\": ");
                text.push_str(&render_run(full, 6));
                text.push_str(",\n");
                text.push_str("      \"is_runtime_evidence\": false\n");
            }
        }
        text.push_str("    }");
        text.push_str(if index + 1 == targets.len() {
            "\n"
        } else {
            ",\n"
        });
    }
    text.push_str("  }\n");
    text.push_str("}\n");
    text
}

/// 渲染单条 `run_cargo` 记录；`base_indent` 是闭合花括号的缩进，字段再缩 2。
fn render_run(record: &RunRecord, base_indent: usize) -> String {
    let pad = " ".repeat(base_indent);
    let field_pad = " ".repeat(base_indent + 2);
    let mut text = String::from("{\n");
    text.push_str(&format!(
        "{field_pad}\"command\": \"{}\",\n",
        escape(&record.command)
    ));
    text.push_str(&format!(
        "{field_pad}\"exit_code\": {},\n",
        record.exit_code
    ));
    text.push_str(&format!(
        "{field_pad}\"elapsed_seconds\": {},\n",
        format_float(record.elapsed_seconds)
    ));
    text.push_str(&format!("{field_pad}\"passed\": {},\n", record.passed));
    match &record.failure_reason {
        Some(reason) => text.push_str(&format!(
            "{field_pad}\"failure_reason\": \"{}\",\n",
            escape(reason)
        )),
        None => text.push_str(&format!("{field_pad}\"failure_reason\": null,\n")),
    }
    text.push_str(&format!(
        "{field_pad}\"is_runtime_evidence\": {},\n",
        record.is_runtime_evidence
    ));
    text.push_str(&format!(
        "{field_pad}\"note\": \"{}\"\n",
        escape(&record.note)
    ));
    text.push_str(&format!("{pad}}}"));
    text
}
