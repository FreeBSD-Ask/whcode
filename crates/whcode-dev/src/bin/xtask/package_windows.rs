//! Windows 发布包打包与安装验证（T457／B3 批；ADR-013／ADR-043／ADR-047／ADR-107）。
//!
//! 迁移自 `.github/scripts/package-windows.py`，语义逐条对齐，另修两处旧脚本缺陷：
//! - zip 条目保留包内相对路径（旧脚本取 `child.name` 展平，字体许可落在包根，
//!   与 `PACKAGE-INFO.txt` 写的 `assets/fonts/…` 不符）；
//! - `PACKAGE-INFO.txt` 的 `python` 行改为“不适用”，另加 `packager = whcode-xtask`。
//!
//! 纪律：
//! - 打包内容是**白名单**：不在 [`DOC_FILES`]／[`FONT_FILES`] 清单里的文件一律不进包；
//! - 确定性写包（ADR-047）：条目时间戳由 `SOURCE_DATE_EPOCH` 决定、条目顺序按包内路径、
//!   外部属性固定 `0o644`、deflate 压缩级别恒定——同一提交两次打包字节一致；
//! - 安装验证必须在**仓库外**临时目录解包、cwd 切到解包目录；只记录可归因信号，
//!   缺字段写 `未取得`，不以 0 条输出冒充通过；
//! - 产物 UTF-8 无 BOM、LF。
//!
//! 平台判定用运行时 `std::env::consts`／环境变量，不用属性式平台分支，满足分层门禁。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::DeflateEncoder;

use super::json::{self, Json};
use super::paths::{native_separators, safe_path as confined_path};

use whcode_dev::util;

/// 目标三元组 → 包名架构标识（ADR-043；gnullvm 见 ADR-073）。
///
/// ADR-141 R2：`*`-msvc 不再是构建工具链目标，故不接受；DuckDB 的 msvc **载荷**标识
/// 由 `payload_triple` 单独映射，与构建目标无关。
#[must_use]
pub(crate) fn supported_arch(target: &str) -> Option<&'static str> {
    Some(match target {
        "x86_64-pc-windows-gnullvm" => "amd64",
        "aarch64-pc-windows-gnullvm" => "arm64",
        _ => return None,
    })
}

/// 编译目标 → DuckDB 官方载荷三元组（ADR-073：官方只发 MSVC 载荷，C ABI 兼容；
/// ADR-141 R4 明示这是库载荷标识，不是工具链）。
#[must_use]
pub(crate) fn payload_triple(target: &str) -> &str {
    match target {
        "x86_64-pc-windows-gnullvm" => "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-gnullvm" => "aarch64-pc-windows-msvc",
        other => other,
    }
}

/// amd64 验收目标（gnullvm；ADR-141 R2 淘汰 msvc 工具链通道后只剩一种）。
pub(crate) const AMD64_TARGETS: [&str; 1] = ["x86_64-pc-windows-gnullvm"];

/// 随包文档（仓库相对路径 → 包内文件名；兼容矩阵必须随包，Check 118）。
///
/// 第三方许可（`THIRD-PARTY-LICENSES.md`）随包：发布包分发 `duckdb.dll`（MIT）等第三方组件，
/// 许可要求随附版权声明与许可原文（SB-003，2026-12-29）。
pub(crate) const DOC_FILES: [(&str, &str); 6] = [
    ("README.md", "README.md"),
    ("LICENSE", "LICENSE"),
    ("CHANGELOG.md", "CHANGELOG.md"),
    ("docs/matrices/compatibility.md", "compatibility.md"),
    ("docs/matrices/platform-matrix.md", "platform-matrix.md"),
    (
        "docs/guides/third-party-licenses.md",
        "THIRD-PARTY-LICENSES.md",
    ),
];

/// 内置字体许可（可执行文件内嵌 OFL 子集，按许可随包附版权声明与许可原文）。
pub(crate) const FONT_FILES: [(&str, &str); 5] = [
    ("assets/fonts/SOURCES.md", "assets/fonts/SOURCES.md"),
    (
        "assets/fonts/source/inter/LICENSE.txt",
        "assets/fonts/Inter-LICENSE.txt",
    ),
    (
        "assets/fonts/source/noto-sans-sc/LICENSE",
        "assets/fonts/NotoSansCJKsc-LICENSE.txt",
    ),
    (
        "assets/fonts/source/jetbrains-mono/OFL.txt",
        "assets/fonts/JetBrainsMono-OFL.txt",
    ),
    (
        "assets/fonts/source/sarasa-mono-sc/LICENSE",
        "assets/fonts/SarasaMonoSC-LICENSE.txt",
    ),
];

/// 命令超时（与旧脚本 `timeout=120` 同口径）。
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// 单条命令捕获的输出上限（有界缓冲；超出部分丢弃并标注截断）。
const MAX_CAPTURE: u64 = 8 * 1024 * 1024;
/// 发布包解包上限（防压缩炸弹；实际包 < 100 MiB）。
const MAX_UNCOMPRESSED: u64 = 512 * 1024 * 1024;

/// 包内条目清单（对应旧脚本的 entries 字典）。
#[derive(Debug, Clone)]
pub(crate) struct PackageEntry {
    /// 包内路径。
    pub(crate) file: String,
    /// 原始字节数。
    pub(crate) bytes: u64,
    /// SHA256（小写十六进制）。
    pub(crate) sha256: String,
    /// 仓库相对来源或生成说明。
    pub(crate) origin: String,
}

/// 单条命令的执行结果（对应旧脚本的结果字典）。
#[derive(Debug, Clone)]
pub(crate) struct CommandResult {
    /// 实际执行的命令（含打包流程生成的内部路径）。
    pub(crate) argv: Vec<String>,
    /// 退出码；启动失败或超时为 -1。
    pub(crate) exit_code: i32,
    /// 耗时毫秒。
    pub(crate) elapsed_ms: u128,
    /// stdout（UTF-8 有损解码，最多 [`MAX_CAPTURE`] 字节）。
    pub(crate) stdout: String,
    /// stderr（同上）。
    pub(crate) stderr: String,
    /// 可归因判定；未判定时保持 `未取得`。
    pub(crate) assertion: String,
}

/// 把 `raw` 限制在允许根内，并返回可执行的**绝对**路径。
///
/// 复用 [`crate::paths::safe_path`] 的 canonicalize＋前缀检查：本项目多个门禁共用同一口径。
/// 不能自己只做词法归一——剥掉盘符与根会得到相对路径，`Command::new` 与写盘都会落到
/// 错误位置（2026-12-07 首次实跑 `--verify` 的缺陷）。
///
/// # Errors
///
/// 越界或基准目录无法解析时返回错误（不静默放行）。
pub(crate) fn safe_path(raw: &str, base: &Path) -> Result<PathBuf, String> {
    confined_path(raw, base)
}

/// 计算文件 SHA256（流式分块，内存占用与文件大小无关）。
///
/// # Errors
///
/// 打开或读取失败时返回错误。
pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    let file =
        fs::File::open(path).map_err(|err| format!("读取 {} 失败：{err}", path.display()))?;
    util::sha256_reader(file).map_err(|err| format!("读取 {} 失败：{err}", path.display()))
}

/// 确定性打包基准（ADR-047）：`SOURCE_DATE_EPOCH` 存在时为基准秒，否则墙钟。
/// 非法值显式中止（不以未校验值继续）。
///
/// # Errors
///
/// 环境变量非整数或为负时返回错误。
pub(crate) fn source_epoch(now_unix: i64) -> Result<i64, String> {
    source_epoch_from(std::env::var("SOURCE_DATE_EPOCH").ok().as_deref(), now_unix)
}

/// [`source_epoch`] 的纯函数内核（环境值显式传入，便于测试；Rust 2024 的
/// `set_var`／`remove_var` 是 `unsafe`，自有 crate 内一律禁止）。
///
/// # Errors
///
/// 输入非整数或为负时返回错误。
pub(crate) fn source_epoch_from(raw: Option<&str>, now_unix: i64) -> Result<i64, String> {
    let Some(raw) = raw else {
        return Ok(now_unix);
    };
    let value: i64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("SOURCE_DATE_EPOCH={raw:?} 不是整数秒，中止打包"))?;
    if value < 0 {
        return Err(format!("SOURCE_DATE_EPOCH={raw:?} 为负数，中止打包"));
    }
    Ok(value)
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

/// `YYYY-MM-DDTHH:MM:SSZ`（UTC；与旧脚本 `time.strftime('%Y-%m-%dT%H:%M:%SZ')` 同形）。
#[must_use]
pub(crate) fn utc_stamp(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let secs_of_day = epoch.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// zip 条目 DOS 时间元组（`(date, time)`）；早于 1980 钳到格式下限。
fn dos_datetime(epoch: i64) -> (u16, u16) {
    // 1980-01-01 00:00:00 UTC 的秒数（DOS 格式起点）。
    const FLOOR: i64 = 315_532_800;
    let secs = epoch.max(FLOOR);
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    let dos_date = (((year - 1980) as u16) << 9) | ((month as u16) << 5) | (day as u16);
    let dos_time = ((hour as u16) << 11) | ((minute as u16) << 5) | (second as u16 / 2);
    (dos_date, dos_time)
}

/// Howard Hinnant 的 days→civil 算法（公历；返回 `(year, month, day)`，month 1—12）。
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 确定性 ZIP（deflate）：条目顺序、`date_time`、外部属性与压缩级别恒定。
///
/// 条目名由调用方按包内路径排好序；写出的中央目录属性固定 `0o644 << 16`、
/// `create_system = 0`（ADR-047）。
///
/// # Errors
///
/// 写入失败时返回错误。
pub(crate) fn write_deterministic_zip(
    zip_path: &Path,
    entries: &[(String, Vec<u8>)],
    epoch: i64,
) -> Result<(), String> {
    let (dos_date, dos_time) = dos_datetime(epoch);
    let mut file = fs::File::create(zip_path)
        .map_err(|err| format!("创建 {} 失败：{err}", zip_path.display()))?;
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u32 = 0;

    for (name, data) in entries {
        let compressed = deflate(data);
        let crc = crc32(data);
        let name_bytes = name.as_bytes();
        let mut local: Vec<u8> = Vec::new();
        local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes()); // version needed
        local.extend_from_slice(&0u16.to_le_bytes()); // flags
        local.extend_from_slice(&8u16.to_le_bytes()); // method: deflate
        local.extend_from_slice(&dos_time.to_le_bytes());
        local.extend_from_slice(&dos_date.to_le_bytes());
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // extra length
        local.extend_from_slice(name_bytes);
        local.extend_from_slice(&compressed);
        file.write_all(&local)
            .map_err(|err| format!("写入 {} 失败：{err}", zip_path.display()))?;

        // 中央目录记录
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by（create_system = 0）
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&8u16.to_le_bytes());
        central.extend_from_slice(&dos_time.to_le_bytes());
        central.extend_from_slice(&dos_date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&((0o644u32) << 16).to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset = offset
            .checked_add(local.len() as u32)
            .ok_or_else(|| "zip 体积超过 u32 上限".to_string())?;
    }

    let central_offset = offset;
    let central_len = central.len() as u32;
    file.write_all(&central)
        .map_err(|err| format!("写入中央目录失败：{err}"))?;
    let mut eocd: Vec<u8> = Vec::new();
    eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    let count = u16::try_from(entries.len()).map_err(|_| "zip 条目超过 65535".to_string())?;
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&central_len.to_le_bytes());
    eocd.extend_from_slice(&central_offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    file.write_all(&eocd)
        .map_err(|err| format!("写入 EOCD 失败：{err}"))?;
    Ok(())
}

/// 原始 deflate 流（flate2 的 `DeflateEncoder` 即 raw deflate，无 zlib 头）。
fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("内存写入不失败");
    encoder.finish().expect("deflate 完成")
}

/// CRC-32（IEEE 802.3，反射多项式 0xEDB88320）。
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc ^ 0xFFFF_FFFF
}

// ---------- 版本、工具链与产物定位 ----------

/// 读发布版本号：优先 crate 显式 `version`，`version.workspace = true` 时回落根 Cargo.toml。
///
/// 不猜版本：两处都取不到就报错，让打包失败而不是发布一个 `whcode-true-*.zip`。
///
/// # Errors
///
/// Cargo.toml 读取失败或两处均无显式版本时返回错误。
pub(crate) fn read_version(root: &Path) -> Result<String, String> {
    let crate_manifest = root.join("crates/whcode-bin/Cargo.toml");
    let crate_text = fs::read_to_string(&crate_manifest)
        .map_err(|err| format!("读取 {} 失败：{err}", crate_manifest.display()))?;
    let mut in_package = false;
    for line in crate_text.lines() {
        let stripped = line.trim();
        if stripped == "[package]" {
            in_package = true;
        } else if stripped.starts_with('[') {
            in_package = false;
        } else if in_package && stripped.contains('=') {
            let (key, raw) = stripped
                .split_once('=')
                .map(|(key, raw)| (key.trim(), raw.trim()))
                .unwrap_or_default();
            if key == "version" {
                if raw != "workspace" {
                    return Ok(raw.trim_matches('"').to_string());
                }
                break;
            }
            if key.starts_with("version.") {
                // `version.workspace = true`：版本号在根 Cargo.toml 的 [workspace.package]。
                break;
            }
        }
    }

    let root_manifest = root.join("Cargo.toml");
    let root_text = fs::read_to_string(&root_manifest)
        .map_err(|err| format!("读取 {} 失败：{err}", root_manifest.display()))?;
    let mut in_workspace_package = false;
    for line in root_text.lines() {
        let stripped = line.trim();
        if stripped == "[workspace.package]" {
            in_workspace_package = true;
        } else if stripped.starts_with('[') {
            in_workspace_package = false;
        } else if in_workspace_package && stripped.starts_with("version") {
            let raw = stripped
                .split_once('=')
                .map(|(_, raw)| raw.trim().trim_matches('"').to_string());
            if let Some(version) = raw {
                return Ok(version);
            }
        }
    }
    Err("未能解析版本号（crate 与 workspace 均无显式 version）".to_string())
}

/// 定位 `rustc`：PATH 优先，其次 `CARGO_HOME`／`~/.cargo/bin`（CI 与本机 PATH 不同）。
///
/// 取不到时返回 `None`——记录写 `未取得`，不猜版本、也不因此让打包失败。
fn find_rustc() -> Option<PathBuf> {
    let mut names = vec![format!("rustc{}", std::env::consts::EXE_SUFFIX)];
    names.push("rustc".to_string());
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for name in &names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("CARGO_HOME") {
        candidates.push(PathBuf::from(home).join("bin").join("rustc.exe"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        candidates.push(
            PathBuf::from(home)
                .join(".cargo")
                .join("bin")
                .join("rustc.exe"),
        );
    }
    candidates.into_iter().find(|candidate| candidate.is_file())
}

/// 从 `rustc -vV` 读实际生效的主机三元组（尊重 rust-toolchain.toml 与机器级 override）。
///
/// 不能靠机器架构推断：同一台 amd64 机器上 msvc 与 gnullvm 主机工具链产出不同的
/// 三元组目录（ADR-073）。取不到时返回 `None`，由调用方显式失败而不是猜。
fn rustc_host_triple() -> Option<String> {
    let rustc = find_rustc()?;
    let output = Command::new(rustc).arg("-vV").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some(host) = line.strip_prefix("host:") {
            return Some(host.trim().to_string());
        }
    }
    None
}

/// 宿主 Windows 的**实际构建**三元组；非 Windows 或 rustc 不可用返回 `None`。
fn host_triple() -> Option<String> {
    if std::env::consts::OS != "windows" {
        return None;
    }
    let host = rustc_host_triple()?;
    supported_arch(&host).map(|_| host)
}

/// 宿主机器架构标签（Windows 用 `PROCESSOR_ARCHITECTURE`，其余用编译期常量）。
fn machine_arch() -> String {
    std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_else(|_| std::env::consts::ARCH.to_string())
}

/// 记录用 OS 标签（旧脚本写 `platform.platform()`；Rust 版不引额外依赖，写
/// `os-arch` 形式，并保留可归因的架构来源）。
fn os_label() -> String {
    format!("{}-{}", std::env::consts::OS, machine_arch().to_lowercase())
}

/// 定位 fetch-duckdb 校验过的预编译 DLL（按载荷三元组；多版本缓存时取最高版本目录）。
fn find_duckdb_dll(root: &Path, target: &str) -> Result<PathBuf, String> {
    let payload = payload_triple(target);
    let base = root.join("vendor").join("duckdb");
    let mut found: Vec<PathBuf> = Vec::new();
    let versions =
        fs::read_dir(&base).map_err(|err| format!("读取 {} 失败：{err}", base.display()))?;
    for version in versions {
        let version = version.map_err(|err| format!("读取 {} 失败：{err}", base.display()))?;
        let candidate = version.path().join(payload).join("duckdb.dll");
        if candidate.is_file() {
            found.push(candidate);
        }
    }
    found.sort();
    found.pop().ok_or_else(|| {
        format!(
            "未找到 vendor/duckdb/<版本>/{payload}/duckdb.dll（编译目标 {target} 的载荷三元组），请先运行 cargo run --locked --quiet -p whcode-dev -- fetch-duckdb{}",
            if payload == host_triple().unwrap_or_default() {
                String::new()
            } else {
                format!(" --target {payload}")
            }
        )
    })
}

/// 发布 exe 路径：宿主构建在 `target/release/`，交叉构建在 `target/<三元组>/release/`。
fn binary_path(root: &Path, target: &str) -> PathBuf {
    if host_triple().as_deref() == Some(target) {
        root.join("target").join("release").join("whcode.exe")
    } else {
        root.join("target")
            .join(target)
            .join("release")
            .join("whcode.exe")
    }
}

/// 宿主能否直接运行该目标的二进制（决定 `--version` 戳记与 `--verify` 是否可用）。
///
/// 按**架构**比较而非三元组相等（ADR-074）：ARM64 交付包由 aarch64-msvc 主机交叉构建出
/// aarch64-gnullvm 目标，产物是原生 ARM64，可在同一 runner 上直接运行。
fn can_execute_locally(target: &str) -> bool {
    host_triple()
        .and_then(|host| {
            supported_arch(target)
                .zip(supported_arch(&host))
                .map(|(target, host)| target == host)
        })
        .unwrap_or(false)
}

// ---------- 打包 ----------

/// 组装包目录并压缩；返回 (zip 路径, 清单条目)。
///
/// # Errors
///
/// 版本解析、白名单文件缺失、二进制定位或写包失败时返回错误。
pub(crate) fn build_package(
    root: &Path,
    out_dir: &Path,
    target: &str,
) -> Result<(PathBuf, Vec<PackageEntry>), String> {
    let version = read_version(root)?;
    let arch = supported_arch(target).ok_or_else(|| format!("不支持的目标三元组：{target}"))?;
    let package_name = format!("whcode-{version}-windows-{arch}");
    let staging = out_dir.join(&package_name);
    if staging.exists() {
        fs::remove_dir_all(&staging)
            .map_err(|err| format!("清理 {} 失败：{err}", staging.display()))?;
    }
    fs::create_dir_all(&staging)
        .map_err(|err| format!("创建 {} 失败：{err}", staging.display()))?;

    let mut entries: Vec<PackageEntry> = Vec::new();
    let exe = binary_path(root, target);
    if !exe.is_file() {
        let shown = exe.strip_prefix(root).unwrap_or(&exe).display().to_string();
        return Err(format!(
            "未找到 {}，请先 cargo build --release --locked -p whcode-bin{}",
            native_separators(&shown),
            if host_triple().as_deref() == Some(target) {
                String::new()
            } else {
                format!(" --target {target}")
            }
        ));
    }
    let dll = find_duckdb_dll(root, target)?;
    for (name, source) in [("whcode.exe", &exe), ("duckdb.dll", &dll)] {
        copy_into(&staging, name, source)?;
        entries.push(PackageEntry {
            file: name.to_string(),
            bytes: file_len(source)?,
            sha256: sha256_file(source)?,
            origin: relative_slash(root, source),
        });
    }
    for (relative, packed) in DOC_FILES {
        let source = root.join(relative);
        if !source.is_file() {
            return Err(format!("缺失随包文件：{relative}"));
        }
        copy_into(&staging, packed, &source)?;
        entries.push(PackageEntry {
            file: packed.to_string(),
            bytes: file_len(&source)?,
            sha256: sha256_file(&source)?,
            origin: relative.to_string(),
        });
    }
    for (relative, packed) in FONT_FILES {
        let source = root.join(relative);
        if !source.is_file() {
            return Err(format!("缺失字体许可文件：{relative}"));
        }
        copy_into(&staging, packed, &source)?;
        entries.push(PackageEntry {
            file: packed.to_string(),
            bytes: file_len(&source)?,
            sha256: sha256_file(&source)?,
            origin: relative.to_string(),
        });
    }

    let executable_here = can_execute_locally(target);
    let binary_version = if executable_here {
        let stamp = run_command(
            &[
                staging.join("whcode.exe").display().to_string(),
                "--version".to_string(),
            ],
            &staging,
        );
        if stamp.stdout.trim().is_empty() {
            "未取得（--version 无输出）".to_string()
        } else {
            stamp.stdout.trim().to_string()
        }
    } else {
        // 交叉构建产物不能在当前宿主运行：显式标注，不伪造“可执行”信号（信号链完备原则）。
        format!("未取得（{target} 产物不在 {} 宿主上执行）", machine_arch())
    };
    let rustc_line = match find_rustc() {
        None => "未取得（rustc 不在 PATH，也未在 CARGO_HOME/~/.cargo/bin 找到）".to_string(),
        Some(rustc) => match Command::new(rustc).arg("-vV").output() {
            Err(err) => format!("未取得（rustc 执行失败：{err}）"),
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                text.lines()
                    .next()
                    .filter(|line| !line.trim().is_empty())
                    .map_or_else(|| "未取得（rustc 无输出）".to_string(), str::to_string)
            }
        },
    };
    let scope_line = if AMD64_TARGETS.contains(&target) {
        "Windows 11 amd64 唯一验收目标（ADR-013／ADR-073：目标三元组 x86_64-pc-windows-gnullvm）；\
         FreeBSD 有独立发布包（ADR-083），NetBSD/OpenBSD/DragonFly 延后，本包不作任何 BSD 运行结论"
    } else {
        "Windows 11 amd64 为唯一验收目标（ADR-013）；ARM64 为构建交付目标（ADR-043），\
         本包不作验收结论，运行证据以原生 ARM64 采集为准"
    };

    let epoch = source_epoch(now_unix())?;
    let mut lines = vec![
        format!("WHCode Windows {arch} 发布包"),
        format!("package = {package_name}"),
        format!("version = {version}"),
        format!("target_triple = {target}"),
        format!("binary_version = {binary_version}"),
        format!("rustc = {rustc_line}"),
        "packager = whcode-xtask".to_string(),
        "python = 不适用（Rust 打包器，ADR-107）".to_string(),
        format!("os = {}", os_label()),
        format!("source_date_epoch = {epoch}"),
        format!("generated_utc = {}", utc_stamp(epoch)),
        format!("platform_scope = {scope_line}"),
        String::new(),
        "清单（文件 / 字节 / SHA256 / 来源）：".to_string(),
    ];
    for entry in &entries {
        lines.push(format!(
            "  {}  {}  {}  <- {}",
            entry.file, entry.bytes, entry.sha256, entry.origin
        ));
    }
    lines.extend([
        String::new(),
        "安装：解压到任意目录，运行该目录内的 whcode.exe（duckdb.dll 必须与其同目录）。".to_string(),
        "自检：whcode doctor        （人类可读）".to_string(),
        "      whcode doctor --json （脚本可读，含 duckdb_engine_version 与三档运行时等级）".to_string(),
        "数据：默认在当前目录创建 whcode.duckdb；用 --workspace DIR 指定工作区。".to_string(),
        "字体：可执行文件内嵌 SIL OFL 1.1 字体子集；来源与许可见 assets/fonts/SOURCES.md 与 *-LICENSE.txt。".to_string(),
        "退出权：数据经 `whcode db archive --export <PATH>` 带走；删除该目录即完全卸载（无系统级注册）。".to_string(),
    ]);
    let info_text = format!("{}\n", lines.join("\n"));
    let info_path = staging.join("PACKAGE-INFO.txt");
    fs::write(&info_path, info_text.as_bytes())
        .map_err(|err| format!("写入 {} 失败：{err}", info_path.display()))?;
    entries.push(PackageEntry {
        file: "PACKAGE-INFO.txt".to_string(),
        bytes: u64::try_from(info_text.len()).unwrap_or(u64::MAX),
        sha256: sha256_file(&info_path)?,
        origin: "whcode-xtask 生成".to_string(),
    });

    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    collect_files(&staging, &staging, &mut files)?;
    files.sort_by_key(|(_, relative)| entry_order(relative.as_path()));
    let mut zip_entries: Vec<(String, Vec<u8>)> = Vec::new();
    for (absolute, relative) in &files {
        let name = format!("{package_name}/{}", relative_slash(&staging, relative));
        let data =
            fs::read(absolute).map_err(|err| format!("读取 {} 失败：{err}", absolute.display()))?;
        zip_entries.push((name, data));
    }
    let zip_path = out_dir.join(format!("{package_name}.zip"));
    write_deterministic_zip(&zip_path, &zip_entries, epoch)?;
    fs::remove_dir_all(&staging)
        .map_err(|err| format!("清理 {} 失败：{err}", staging.display()))?;
    Ok((zip_path, entries))
}

/// 包内条目排序键（与旧脚本 Windows 上 `sorted(Path)` 同口径：分隔符统一、忽略大小写）。
fn entry_order(relative: &Path) -> String {
    relative_slash(Path::new(""), relative).to_lowercase()
}

fn copy_into(staging: &Path, packed: &str, source: &Path) -> Result<(), String> {
    let destination = staging.join(packed);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("创建 {} 失败：{err}", parent.display()))?;
    }
    fs::copy(source, &destination).map_err(|err| {
        format!(
            "复制 {} → {} 失败：{err}",
            source.display(),
            destination.display()
        )
    })?;
    Ok(())
}

fn file_len(path: &Path) -> Result<u64, String> {
    path.metadata()
        .map(|metadata| metadata.len())
        .map_err(|err| format!("读取 {} 元数据失败：{err}", path.display()))
}

fn relative_slash(base: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(base).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|err| format!("读取 {} 失败：{err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("读取 {} 失败：{err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(base, &path, out)?;
        } else {
            out.push((
                path.clone(),
                path.strip_prefix(base).unwrap_or(&path).to_path_buf(),
            ));
        }
    }
    Ok(())
}

// ---------- 安装验证 ----------

/// 在仓库外临时目录解包并运行三条命令；返回 (失败数, 结果列表)。
///
/// 解包使用内置 ZIP 读取器（只接受本工具写出的 deflate 格式，条目数／解压体积有上限），
/// 临时目录在返回前删除。
///
/// # Errors
///
/// 解包失败或临时目录无法创建时返回错误。
pub(crate) fn verify_install(zip_path: &Path) -> Result<(usize, Vec<CommandResult>), String> {
    let workspace_root =
        whcode_dev::testing::temp_dir_path("whcode-install-check").expect("创建临时目录");
    fs::create_dir_all(&workspace_root)
        .map_err(|err| format!("创建临时目录 {} 失败：{err}", workspace_root.display()))?;
    let outcome = (|| {
        let bytes =
            fs::read(zip_path).map_err(|err| format!("读取 {} 失败：{err}", zip_path.display()))?;
        extract_zip(&bytes, &workspace_root)?;
        let stem = zip_path.file_stem().map_or_else(
            || "package".to_string(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        let package_dir = workspace_root.join(&stem);
        let exe = package_dir.join("whcode.exe");
        if !exe.is_file() {
            return Ok((
                1,
                vec![CommandResult {
                    argv: vec!["<解包>".to_string()],
                    exit_code: -1,
                    elapsed_ms: 0,
                    stdout: String::new(),
                    stderr: "解包后未找到 whcode.exe".to_string(),
                    assertion: "未取得".to_string(),
                }],
            ));
        }

        let mut results = vec![
            run_command(
                &[exe.display().to_string(), "--version".to_string()],
                &package_dir,
            ),
            run_command(
                &[
                    exe.display().to_string(),
                    "doctor".to_string(),
                    "--json".to_string(),
                ],
                &package_dir,
            ),
        ];
        let data_dir = workspace_root.join("workspace");
        fs::create_dir_all(&data_dir)
            .map_err(|err| format!("创建 {} 失败：{err}", data_dir.display()))?;
        results.push(run_command(
            &[
                exe.display().to_string(),
                "--workspace".to_string(),
                data_dir.display().to_string(),
                "db".to_string(),
                "stats".to_string(),
                "--json".to_string(),
            ],
            &package_dir,
        ));

        let failures = assert_results(&mut results, &data_dir);
        Ok((failures, results))
    })();
    let _cleanup = fs::remove_dir_all(&workspace_root);
    outcome
}

/// 判据：退出码 + 可归因信号（版本串、schema_version、引擎版本、数据库文件实际生成）。
fn assert_results(results: &mut [CommandResult], data_dir: &Path) -> usize {
    let mut failures = 0;

    let version = &mut results[0];
    if version.exit_code != 0 || !version.stdout.trim_start().starts_with("whcode ") {
        failures += 1;
        version.assertion = "失败：--version 未返回 whcode 版本串".to_string();
    } else {
        version.assertion = "通过".to_string();
    }

    let doctor = &mut results[1];
    match json::parse(doctor.stdout.trim()) {
        Err(err) => {
            doctor.assertion = format!("失败：doctor --json 不可解析（{err}）");
            failures += 1;
        }
        Ok(payload) => {
            let missing: Vec<&str> = ["schema_version", "whcode_version", "duckdb_engine_version"]
                .into_iter()
                .filter(|key| payload.get(key).is_none())
                .collect();
            let engine_missing = payload
                .get("duckdb_engine_version")
                .is_none_or(|value| matches!(value, Json::Null));
            if doctor.exit_code != 0 || !missing.is_empty() || engine_missing {
                failures += 1;
                let missing_text = if missing.is_empty() {
                    "无".to_string()
                } else {
                    missing.join("、")
                };
                doctor.assertion = format!(
                    "失败：退出码 {}；缺字段 {missing_text}；引擎版本 {}",
                    doctor.exit_code,
                    json_brief(payload.get("duckdb_engine_version"))
                );
            } else {
                doctor.assertion = "通过（DuckDB 引擎版本来自运行期实测）".to_string();
            }
        }
    }

    let stats = &mut results[2];
    let db_file = data_dir.join("whcode.duckdb");
    let db_exists = db_file.is_file();
    let stats_payload = json::parse(stats.stdout.trim());
    if let Err(err) = &stats_payload {
        stats.assertion = format!("失败：db stats --json 不可解析（{err}）");
        failures += 1;
    }
    if stats.exit_code != 0 || !db_exists {
        failures += 1;
        stats.assertion = format!(
            "失败：退出码 {}；whcode.duckdb 存在={db_exists}",
            stats.exit_code
        );
    } else if stats_payload.is_ok() {
        let bytes = file_len(&db_file).unwrap_or(0);
        stats.assertion = format!("通过（库文件 {bytes} 字节）");
    }
    failures
}

fn json_brief(value: Option<&Json>) -> String {
    match value {
        None => "缺字段".to_string(),
        Some(Json::Null) => "null".to_string(),
        Some(Json::String(text)) => format!("{text:?}"),
        Some(Json::Number(number)) => number.clone(),
        Some(Json::Bool(flag)) => flag.to_string(),
        Some(Json::Array(_) | Json::Object(_)) => "非标量".to_string(),
    }
}

/// 运行一条命令：stdout／stderr 各由一条有界读取线程收尾，超时击杀并记录。
fn run_command(argv: &[String], cwd: &Path) -> CommandResult {
    let started = Instant::now();
    let program = match safe_path(&argv[0], cwd) {
        Ok(program) => program,
        Err(err) => {
            return CommandResult {
                argv: argv.to_vec(),
                exit_code: -1,
                elapsed_ms: started.elapsed().as_millis(),
                stdout: String::new(),
                stderr: err,
                assertion: "未取得".to_string(),
            };
        }
    };
    let mut command = Command::new(&program);
    command
        .args(&argv[1..])
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return CommandResult {
                argv: argv.to_vec(),
                exit_code: -1,
                elapsed_ms: started.elapsed().as_millis(),
                stdout: String::new(),
                stderr: format!("OSError: {err}"),
                assertion: "未取得".to_string(),
            };
        }
    };
    let out_reader = child.stdout.take().map(spawn_reader);
    let err_reader = child.stderr.take().map(spawn_reader);
    let (exit_code, timed_out) = wait_with_timeout(&mut child, COMMAND_TIMEOUT);
    let stdout = out_reader.map_or_else(String::new, join_reader);
    let stderr = err_reader.map_or_else(String::new, join_reader);
    let stderr = if timed_out {
        format!(
            "TimeoutExpired: 超过 {} 秒未退出",
            COMMAND_TIMEOUT.as_secs()
        )
    } else {
        stderr
    };
    CommandResult {
        argv: argv.to_vec(),
        exit_code,
        elapsed_ms: started.elapsed().as_millis(),
        stdout,
        stderr,
        assertion: "未取得".to_string(),
    }
}

fn spawn_reader(pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _read = pipe.take(MAX_CAPTURE).read_to_end(&mut buffer);
        buffer
    })
}

fn join_reader(handle: std::thread::JoinHandle<Vec<u8>>) -> String {
    handle
        .join()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_else(|_| String::new())
}

/// 轮询等待子进程；超时返回 `(-1, true)`，正常返回 `(退出码, false)`。
fn wait_with_timeout(child: &mut Child, timeout: Duration) -> (i32, bool) {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code().unwrap_or(-1), false),
            Ok(None) => {}
            Err(_) => return (-1, false),
        }
        if started.elapsed() >= timeout {
            let _killed = child.kill();
            let _waited = child.wait();
            return (-1, true);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// 解包（内置 ZIP 读取器；只支持存储与 deflate，条目路径必须在目标目录内）。
fn extract_zip(bytes: &[u8], destination: &Path) -> Result<(), String> {
    let entries = read_zip(bytes)?;
    let mut total: u64 = 0;
    for entry in entries {
        total = total
            .checked_add(u64::from(entry.data.len() as u32))
            .ok_or_else(|| "解压总量溢出".to_string())?;
        if total > MAX_UNCOMPRESSED {
            return Err(format!("解压总量超过上限（{MAX_UNCOMPRESSED} 字节）"));
        }
        let relative = Path::new(&entry.name);
        if relative.is_absolute()
            || entry.name.contains('\\')
            || entry.name.split('/').any(|part| part == "..")
        {
            return Err(format!("zip 条目路径非法：{}", entry.name));
        }
        let target = destination.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("创建 {} 失败：{err}", parent.display()))?;
        }
        fs::write(&target, &entry.data)
            .map_err(|err| format!("写入 {} 失败：{err}", target.display()))?;
    }
    Ok(())
}

struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

fn read_zip(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let eocd = find_eocd(bytes).ok_or_else(|| "zip 缺少 EOCD 记录".to_string())?;
    let count = usize::from(read_u16(bytes, eocd + 10)?);
    let central_offset = usize::try_from(read_u32(bytes, eocd + 16)?)
        .map_err(|_| "zip 中央目录偏移溢出".to_string())?;
    if count > 4096 {
        return Err(format!("zip 条目过多（{count}）"));
    }
    let mut entries = Vec::with_capacity(count);
    let mut cursor = central_offset;
    for _ in 0..count {
        if read_u32(bytes, cursor)? != 0x0201_4b50 {
            return Err("zip 中央目录签名损坏".to_string());
        }
        let method = read_u16(bytes, cursor + 10)?;
        let crc = read_u32(bytes, cursor + 16)?;
        let compressed_size = usize::try_from(read_u32(bytes, cursor + 20)?)
            .map_err(|_| "zip 压缩体积溢出".to_string())?;
        let uncompressed_size = read_u32(bytes, cursor + 24)?;
        let name_len = usize::from(read_u16(bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16(bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16(bytes, cursor + 32)?);
        let local_offset = usize::try_from(read_u32(bytes, cursor + 42)?)
            .map_err(|_| "zip 局部头偏移溢出".to_string())?;
        let name_bytes = slice(bytes, cursor + 46, name_len)?;
        let name = String::from_utf8(name_bytes.to_vec())
            .map_err(|_| "zip 条目名不是 UTF-8".to_string())?;
        if name.len() > 512 {
            return Err(format!("zip 条目名过长：{}", &name[..32]));
        }
        if read_u32(bytes, local_offset)? != 0x0403_4b50 {
            return Err(format!("zip 条目 {name} 的局部头签名损坏"));
        }
        let local_name_len = usize::from(read_u16(bytes, local_offset + 26)?);
        let local_extra_len = usize::from(read_u16(bytes, local_offset + 28)?);
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let compressed = slice(bytes, data_start, compressed_size)?;
        let data = match method {
            0 => compressed.to_vec(),
            8 => inflate(compressed)?,
            other => return Err(format!("zip 条目 {name} 使用不支持的压缩方法 {other}")),
        };
        if data.len() as u32 != uncompressed_size {
            return Err(format!("zip 条目 {name} 解压体积与中央目录不符"));
        }
        if crc32(&data) != crc {
            return Err(format!("zip 条目 {name} CRC 校验失败"));
        }
        entries.push(ZipEntry { name, data });
        cursor += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let start = bytes.len().saturating_sub(22 + 65_535);
    (start..=bytes.len() - 22)
        .rev()
        .find(|index| bytes[*index..*index + 4] == 0x0605_4b50u32.to_le_bytes())
}

fn read_u16(bytes: &[u8], at: usize) -> Result<u16, String> {
    let raw = slice(bytes, at, 2)?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let raw = slice(bytes, at, 4)?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

fn slice(bytes: &[u8], at: usize, len: usize) -> Result<&[u8], String> {
    let end = at
        .checked_add(len)
        .ok_or_else(|| "zip 偏移溢出".to_string())?;
    bytes.get(at..end).ok_or_else(|| "zip 越界读取".to_string())
}

fn inflate(compressed: &[u8]) -> Result<Vec<u8>, String> {
    let decoder = flate2::read::DeflateDecoder::new(compressed);
    let mut data = Vec::new();
    decoder
        .take(MAX_UNCOMPRESSED)
        .read_to_end(&mut data)
        .map_err(|err| format!("deflate 解压失败：{err}"))?;
    Ok(data)
}

// ---------- 记录与 CLI ----------

/// 写安装验证记录（首部 `package = …（字节，sha256=…）` 行被 check-release 交叉校验）。
fn write_record(
    path: &Path,
    zip_path: &Path,
    entries: &[PackageEntry],
    results: &[CommandResult],
    target: &str,
) -> Result<(), String> {
    let epoch = source_epoch(now_unix())?;
    let arch = supported_arch(target).unwrap_or("unknown");
    let zip_bytes = file_len(zip_path)?;
    let zip_digest = sha256_file(zip_path)?;
    let mut lines = vec![
        format!(
            "WHCode Windows {arch} 发布包安装验证记录（tasks.md T118／Check 118；ADR-043 口径见 platform_scope）"
        ),
        format!("utc = {}", utc_stamp(now_unix())),
        format!(
            "package = {}（{zip_bytes} 字节，sha256={zip_digest}）",
            zip_path.display_named()
        ),
        format!("target_triple = {target}"),
        format!("os = {}", os_label()),
        format!("machine = {}", machine_arch()),
        "packager = whcode-xtask".to_string(),
        "python = 不适用（Rust 打包器，ADR-107）".to_string(),
        format!("source_date_epoch = {epoch}"),
        String::new(),
        "验证方式：解包到仓库外临时目录，并把 cwd 切到解包目录后运行；".to_string(),
        "临时目录在记录生成后删除（不留本地状态）。".to_string(),
        String::new(),
        "包内清单：".to_string(),
    ];
    for entry in entries {
        lines.push(format!(
            "  {}  {}  {}",
            entry.file, entry.bytes, entry.sha256
        ));
    }
    lines.extend([String::new(), "命令与结果：".to_string()]);
    for result in results {
        lines.push(format!("  argv = {}", result.argv.join(" ")));
        lines.push(format!(
            "  exit_code = {}  elapsed_ms = {}  assertion = {}",
            result.exit_code, result.elapsed_ms, result.assertion
        ));
        let stdout = result.stdout.trim();
        let stderr = result.stderr.trim();
        if stdout.is_empty() {
            lines.push("  stdout = 空".to_string());
        } else {
            lines.push(format!(
                "  stdout（前 600 字符）= {}",
                truncate_chars(stdout, 600)
            ));
        }
        if stderr.is_empty() {
            lines.push("  stderr = 空".to_string());
        } else {
            lines.push(format!(
                "  stderr（前 400 字符）= {}",
                truncate_chars(stderr, 400)
            ));
        }
        lines.push(String::new());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("创建 {} 失败：{err}", parent.display()))?;
    }
    fs::write(path, format!("{}\n", lines.join("\n")).as_bytes())
        .map_err(|err| format!("写入 {} 失败：{err}", path.display()))
}

fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// `Path` 只取文件名（记录首部必须写包名而不是路径）。
trait DisplayNamed {
    fn display_named(&self) -> String;
}

impl DisplayNamed for Path {
    fn display_named(&self) -> String {
        self.file_name().map_or_else(
            || self.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("打包失败：{message}");
    1
}

/// `package-windows` 子命令入口（参数与旧脚本同名同义）。
///
/// # Errors
///
/// 参数非法或路径越界时返回错误文本（退出码 2）。
pub(crate) fn gate_package_windows(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut target_arg: Option<String> = None;
    let mut out_arg: Option<String> = None;
    let mut verify = false;
    let mut record_arg: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--target" => {
                target_arg = Some(require_value(args, index, "--target")?);
                index += 2;
            }
            "--out" => {
                out_arg = Some(require_value(args, index, "--out")?);
                index += 2;
            }
            "--record" => {
                record_arg = Some(require_value(args, index, "--record")?);
                index += 2;
            }
            "--verify" => {
                verify = true;
                index += 1;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }

    let Some(host) = host_triple() else {
        return Ok(fail(&format!(
            "无法确定本机 Windows 的构建三元组（rustc 取不到或非 Windows：{}）；请确认 llvm-mingw 与 gnullvm 工具链就位，或显式传 --target",
            os_label()
        )));
    };
    let target = target_arg.unwrap_or_else(|| host.clone());
    if supported_arch(&target).is_none() {
        return Err(format!(
            "不支持的目标三元组：{target}（可用：{}）",
            ["x86_64-pc-windows-gnullvm", "aarch64-pc-windows-gnullvm"].join("、")
        ));
    }
    if verify && !can_execute_locally(&target) {
        return Ok(fail(&format!(
            "宿主 {} 无法运行 {target} 产物，拒绝 --verify（交叉编译不冒充平台结论，ADR-013／G-01）；ARM64 包的安装验证须在原生 ARM64 runner 或设备上取得（ADR-043）。如只要打包，请去掉 --verify。",
            machine_arch()
        )));
    }

    let out_raw = out_arg.unwrap_or_else(|| native_separators("target/dist"));
    let out_dir = confined_path(&out_raw, root)?;
    fs::create_dir_all(&out_dir)
        .map_err(|err| format!("创建 {} 失败：{err}", out_dir.display()))?;
    let (zip_path, entries) = match build_package(root, &out_dir, &target) {
        Ok(result) => result,
        Err(message) => return Ok(fail(&message)),
    };

    println!(
        "发布包：{}（{} 字节）",
        zip_path.display(),
        file_len(&zip_path)?
    );
    for entry in &entries {
        println!("  {}: {} 字节", entry.file, entry.bytes);
    }

    if !verify {
        println!("未做安装验证（加 --verify 在仓库外解包运行；仅宿主架构与目标一致时可用）");
        return Ok(0);
    }

    let (failures, results) = match verify_install(&zip_path) {
        Ok(result) => result,
        Err(message) => return Ok(fail(&message)),
    };
    for result in &results {
        let label = result
            .argv
            .split_first()
            .map(|(program, rest)| {
                let name = Path::new(program).file_name().map_or_else(
                    || program.clone(),
                    |name| name.to_string_lossy().into_owned(),
                );
                if rest.is_empty() {
                    name
                } else {
                    format!("{name} {}", rest.join(" "))
                }
            })
            .unwrap_or_else(|| "（空）".to_string());
        println!(
            "  {label}: 退出码 {} — {}",
            result.exit_code, result.assertion
        );
    }
    if let Some(raw_record) = record_arg {
        let record = confined_path(&raw_record, root)?;
        if let Err(message) = write_record(&record, &zip_path, &entries, &results, &target) {
            return Ok(fail(&message));
        }
        println!("验证记录：{}", record.display());
    }
    if failures > 0 {
        return Ok(fail(&format!("安装验证未通过（{failures} 项失败）")));
    }
    println!("安装验证通过：三条命令均有可归因信号，库文件在临时工作区实际生成");
    Ok(0)
}

fn require_value(args: &[String], index: usize, flag: &str) -> Result<String, String> {
    args.get(index + 1)
        .cloned()
        .ok_or_else(|| format!("{flag} 缺少取值"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "whcode-packtest-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("时间")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("建目录");
        dir
    }

    #[test]
    fn dos_datetime_floors_at_1980() {
        // 1980-01-01 00:00:00 UTC 的 epoch。
        let (date, time) = dos_datetime(315_532_800);
        assert_eq!(date, ((1980 - 1980) as u16) << 9 | (1 << 5) | 1);
        assert_eq!(time, 0);
    }

    #[test]
    fn dos_datetime_is_utc_roundtrip() {
        // 2026-12-06 12:34:56 UTC。
        let (date, time) = dos_datetime(1_796_560_496);
        let hour = (time >> 11) & 0x1F;
        let minute = (time >> 5) & 0x3F;
        let second = (time & 0x1F) * 2;
        let year = ((date >> 9) & 0x7F) + 1980;
        let month = (date >> 5) & 0x0F;
        let day = date & 0x1F;
        assert_eq!(
            (year, month, day, hour, minute, second),
            (2026, 12, 6, 12, 34, 56)
        );
    }

    #[test]
    fn utc_stamp_matches_epoch() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(1_796_560_496), "2026-12-06T12:34:56Z");
    }

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn deterministic_zip_is_byte_reproducible() {
        let dir = temp_dir("repro");
        let epoch = 1_700_000_000i64;
        let entries = vec![
            ("pkg/b.txt".to_string(), b"b".to_vec()),
            ("pkg/a.txt".to_string(), b"a".to_vec()),
            ("pkg/c.txt".to_string(), "中文".as_bytes().to_vec()),
        ];
        let first = dir.join("one.zip");
        let second = dir.join("two.zip");
        write_deterministic_zip(&first, &entries, epoch).expect("写包");
        write_deterministic_zip(&second, &entries, epoch).expect("写包");
        assert_eq!(
            fs::read(&first).expect("读"),
            fs::read(&second).expect("读")
        );
        let _cleanup = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_roundtrip_preserves_paths_and_contents() {
        let dir = temp_dir("roundtrip");
        let zip_path = dir.join("pkg.zip");
        let entries = vec![
            ("pkg/whcode.exe".to_string(), b"exe".to_vec()),
            (
                "pkg/assets/fonts/SOURCES.md".to_string(),
                "字体来源".as_bytes().to_vec(),
            ),
            ("pkg/PACKAGE-INFO.txt".to_string(), b"info".to_vec()),
        ];
        write_deterministic_zip(&zip_path, &entries, 1_700_000_000).expect("写包");
        let bytes = fs::read(&zip_path).expect("读");
        let parsed = read_zip(&bytes).expect("读 zip");
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[1].name, "pkg/assets/fonts/SOURCES.md");
        assert_eq!(parsed[1].data, "字体来源".as_bytes());
        let out = dir.join("out");
        extract_zip(&bytes, &out).expect("解包");
        assert!(out.join("pkg/assets/fonts/SOURCES.md").is_file());
        let _cleanup = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_reader_rejects_path_traversal() {
        let dir = temp_dir("traversal");
        let zip_path = dir.join("evil.zip");
        let entries = vec![("pkg/../escape.txt".to_string(), b"x".to_vec())];
        write_deterministic_zip(&zip_path, &entries, 1_700_000_000).expect("写包");
        let bytes = fs::read(&zip_path).expect("读");
        let out = dir.join("out");
        let error = extract_zip(&bytes, &out).expect_err("必须拒绝越界条目");
        assert!(error.contains("路径非法"), "{error}");
        let _cleanup = fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_path_allows_base_and_descendants_only() {
        let base = temp_dir("safe-path");
        let inside = base.join("target").join("dist").join("x.zip");
        let resolved = safe_path(&inside.display().to_string(), &base);
        let inside_resolved = resolved.expect("基准内的新文件路径必须接受");
        assert!(
            inside_resolved.ends_with("target/dist/x.zip"),
            "接受时必须保持相对结构：{}",
            inside_resolved.display()
        );
        let resolved = safe_path(&base.display().to_string(), &base);
        let base_resolved = resolved.expect("基准目录自身必须接受");
        assert!(
            base_resolved.ends_with(base.file_name().expect("基准有目录名")),
            "基准目录自身应解析为自身：{}",
            base_resolved.display()
        );
        let outside = base
            .parent()
            .expect("临时目录有父目录")
            .join("outside-whcode-check")
            .join("x.zip");
        let error = safe_path(&outside.display().to_string(), &base).expect_err("越界必须拒绝");
        assert!(error.contains("路径越界"), "{error}");
        let _cleanup = fs::remove_dir_all(&base);
    }

    #[test]
    fn supported_arch_and_payload_triple() {
        assert_eq!(supported_arch("x86_64-pc-windows-gnullvm"), Some("amd64"));
        assert_eq!(supported_arch("aarch64-pc-windows-gnullvm"), Some("arm64"));
        // ADR-141 R2：msvc 不再是构建目标，仅作 DuckDB 载荷标识。
        assert_eq!(supported_arch("aarch64-pc-windows-msvc"), None);
        assert_eq!(supported_arch("x86_64-pc-windows-msvc"), None);
        assert_eq!(supported_arch("bogus"), None);
        assert_eq!(
            payload_triple("x86_64-pc-windows-gnullvm"),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            payload_triple("aarch64-pc-windows-gnullvm"),
            "aarch64-pc-windows-msvc"
        );
    }

    #[test]
    fn source_epoch_rejects_bad_values() {
        // 无变量时回落到 now。
        assert_eq!(source_epoch_from(None, 42).expect("now"), 42);
        assert_eq!(source_epoch_from(Some("1000"), 0).expect("env"), 1000);
        assert!(source_epoch_from(Some("x"), 0).is_err());
        assert!(source_epoch_from(Some("-1"), 0).is_err());
    }

    #[test]
    fn read_version_falls_back_to_workspace() {
        let version =
            read_version(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).expect("版本");
        // 动态对照本包版本，不写死版本号字面量（升版本不再改测试）。
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn read_version_parses_synthetic_manifests() {
        let root = temp_dir("version-parse");
        fs::create_dir_all(root.join("crates/whcode-bin")).expect("建目录");
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"9.8.7\"\n",
        )
        .expect("写根清单");
        fs::write(
            root.join("crates/whcode-bin/Cargo.toml"),
            "[package]\nname = \"whcode-bin\"\nversion.workspace = true\n",
        )
        .expect("写 crate 清单");
        assert_eq!(read_version(&root).expect("版本"), "9.8.7");
        fs::write(
            root.join("crates/whcode-bin/Cargo.toml"),
            "[package]\nname = \"whcode-bin\"\nversion = \"1.2.3\"\n",
        )
        .expect("写 crate 清单");
        assert_eq!(read_version(&root).expect("版本"), "1.2.3");
        let _cleanup = fs::remove_dir_all(&root);
    }
}
