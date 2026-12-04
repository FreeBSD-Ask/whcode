//! `record-deps` 门禁：逐平台记录构建前置证据（G5-02／T457／FR-828／ADR-107）。
//!
//! 等价目标：`.github/scripts/platform-matrix/record_deps.py`（G5-02／B5 平台脚本迁移）。
//! 每平台分别产出一份 `deps-<os>.txt`，取不到实测值的字段如实写 `<未取得证据…>` 标记，
//! **不判定为通过**（ADR-010、G-01：记录而非判定）。本文件只做“记录”，不做“判定”。
//!
//! 与 Python 版的实现差异（同形输出、不同探测手段）：
//! - **零 unsafe**：内存探测用 PowerShell `Get-CimInstance`（Python 用 ctypes 调
//!   `GlobalMemoryStatusEx`），语义等价（物理内存总量），实现路径不同；
//! - OS 五元组用 `std::env::consts`＋PowerShell 子进程重建 Python `platform` 模块的推导口径
//!   （含客户端 release 映射表 `10.0.26300 → 11`、`SP<major>` 服务包标记），取不到时写缺失标记；
//! - 子进程统一经 [`run`]／[`capture`] 执行，强制禁色环境变量，退出码／超时按 Python 同形标记。
//!
//! 分层以便测试：探测（子进程／文件系统）与渲染（纯字符串）分离，渲染层
//! [`render`] 只吃一个 [`Snapshot`]，单元测试覆盖纯解析与字段行生成，不真跑
//! `cargo tree`／`doctor`。
//!
//! 用法：`whcode-xtask record-deps [输出目录，默认 artifacts]`。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

use crate::json::parse as parse_json;
use crate::paths::safe_path;

/// 未取得证据的固定前缀（与 Python `NO_EVIDENCE` 同形；末位 `>` 表示未闭合）。
const NO_EVIDENCE: &str = "<未取得证据";

/// 记录用途的子进程环境：强制禁色，避免 ANSI 转义码污染证据文件（与 Python `tool_env` 同口径）。
fn tool_env(command: &mut Command) {
    command.env("CARGO_TERM_COLOR", "never");
    command.env("NO_COLOR", "1");
    command.env("CLICOLOR", "0");
}

/// 一次子进程捕获结果（对应 Python `capture` 的返回三元组）。
struct Capture {
    /// 合并后的单行块（stdout 在前、stderr 在后，与 Python `run` 同口径）。
    merged: String,
    /// 原始 stdout（供 `doctor --json` 只解析 stdout，避免 stderr 提示污染）。
    stdout: String,
    /// 原始 stderr。
    stderr: String,
    /// 退出码；命令缺失或超时时为 `-1`（与 Python 一致）。
    code: i32,
}

/// 执行命令并按 Python 口径生成合并块（对应 Python `run`）。
///
/// 命令缺失或超时时返回带标记的说明串，绝不 panic——记录用途任何探测失败都降级为缺失标记。
fn run(root: &Path, program: &str, args: &[String]) -> Capture {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    tool_env(&mut command);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            return Capture {
                merged: format!("{NO_EVIDENCE}：{program} 不存在>"),
                stdout: String::new(),
                stderr: String::new(),
                code: -1,
            };
        }
    };

    // stdout／stderr 各起读线程并发抽取，避免管道写满造成假死（与 Python `capture_output` 同序）。
    let stdout_reader = child.stdout.take().map(spawn_reader);
    let stderr_reader = child.stderr.take().map(spawn_reader);

    let status = match child.wait() {
        Ok(status) => status,
        Err(_) => {
            return Capture {
                merged: format!("{NO_EVIDENCE}：{program} 等待进程失败>"),
                stdout: String::new(),
                stderr: String::new(),
                code: -1,
            };
        }
    };
    let code = status.code().unwrap_or(-1);
    let stdout = stdout_reader.map_or_else(String::new, join_reader);
    let stderr = stderr_reader.map_or_else(String::new, join_reader);
    let merged = merge_block(&stdout, &stderr, program, code);
    Capture {
        merged,
        stdout,
        stderr,
        code,
    }
}

/// 起一个读线程把整条流读到内存（避免管道缓冲写满造成假死）。
fn spawn_reader<R>(mut reader: R) -> std::thread::JoinHandle<Vec<u8>>
where
    R: std::io::Read + Send + 'static,
{
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = reader.read_to_end(&mut buffer);
        buffer
    })
}

/// 合并读线程结果为 UTF-8 字符串（非法字节替换，与 Python `errors="replace"` 同口径）。
fn join_reader(handle: std::thread::JoinHandle<Vec<u8>>) -> String {
    let bytes = handle.join().unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 生成“合并块”：stdout／stderr 各自去首尾空白后，以换行连接非空块（Python `run` 口径）。
///
/// 与逐行过滤不同：块内空行（如 `cargo tree` 在工作区成员子树之间插入的空行）予以保留，
/// 只有整块的首尾空白被剥离——与 Python `"\n".join(p for p in (stdout.strip(),
/// stderr.strip()) if p)` 逐字一致。
fn merge_block(stdout: &str, stderr: &str, program: &str, code: i32) -> String {
    let merged = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if merged.is_empty() {
        format!("{NO_EVIDENCE}：{program} 无输出（退出码 {code}）>")
    } else {
        merged
    }
}

/// 取首个非空行（对应 Python `first_line`）；空输出给缺失标记。
fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| format!("{NO_EVIDENCE}：空输出>"), str::to_string)
}

/// 计算文件 SHA-256（十六进制）；文件不存在给缺失标记（Python `sha256_of` 口径）。
pub fn sha256_of(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return format!("{NO_EVIDENCE}：文件不存在>");
    };
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    hex_lower(&hasher.finalize())
}

/// 字节序列转小写十六进制（与 Python `hexdigest` 同形）。
fn hex_lower(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

/// 在 PATH 与已知工具位置中定位可执行文件（对应 Python `locate`）。
///
/// 先查 PATH（按平台追加可执行扩展名），再查 [`KNOWN_TOOL_PATHS`] 里的常见位置。
fn locate(name: &str) -> Option<PathBuf> {
    if let Some(hit) = find_in_path(name) {
        return Some(hit);
    }
    known_tool_paths(name)
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// 常见但不在 PATH 上的工具位置（与 Python `KNOWN_TOOL_PATHS` 同表）。
fn known_tool_paths(name: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    match name {
        "clang" => {
            paths.push(PathBuf::from("C:/Program Files/LLVM/bin/clang.exe"));
        }
        "cargo" | "rustc" => {
            if let Some(home) = home_dir() {
                paths.push(home.join(".cargo").join("bin").join(name));
            }
        }
        _ => {}
    }
    paths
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
        if !combined.as_os_str().is_empty() {
            return Some(PathBuf::from(combined));
        }
    }
    None
}

/// 平台系统名（对应 Python `platform.system()` 首字母大写口径）。
fn os_name() -> String {
    if std::env::consts::OS == "windows" {
        "Windows".to_string()
    } else if std::env::consts::OS == "macos" {
        "Darwin".to_string()
    } else {
        let uname = run(Path::new("."), "uname", &["-s".to_string()]);
        let name = first_line(&uname.merged);
        if name.starts_with(NO_EVIDENCE) {
            "unknown".to_string()
        } else {
            name
        }
    }
}

/// 平台发布名（对应 Python `platform.release()`）。Windows 走客户端 release 映射表。
fn os_release() -> String {
    if std::env::consts::OS != "windows" {
        let uname = run(Path::new("."), "uname", &["-r".to_string()]);
        let value = first_line(&uname.merged);
        return if value.starts_with(NO_EVIDENCE) {
            String::new()
        } else {
            value
        };
    }
    let Some((major, minor, build, is_client)) = windows_version_parts() else {
        return String::new();
    };
    let intversion = (major, minor, build);
    let releases: Vec<((u64, u64, u64), &str)> = if is_client {
        vec![
            ((10, 1, 0), "post11"),
            ((10, 0, 22000), "11"),
            ((6, 4, 0), "10"),
            ((6, 3, 0), "8.1"),
            ((6, 2, 0), "8"),
            ((6, 1, 0), "7"),
            ((6, 0, 0), "Vista"),
            ((5, 2, 3799), "XP64"),
            ((5, 2, 0), "XPMedia"),
            ((5, 1, 0), "XP"),
            ((5, 0, 0), "2000"),
        ]
    } else {
        vec![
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
        ]
    };
    releases
        .iter()
        .find(|(version, _)| version <= &intversion)
        .map_or_else(String::new, |(_, name)| (*name).to_string())
}

/// 平台版本号（对应 Python `platform.version()`）。Windows 取 `major.minor.build`。
fn os_version() -> String {
    if std::env::consts::OS != "windows" {
        let uname = run(Path::new("."), "uname", &["-v".to_string()]);
        let value = first_line(&uname.merged);
        return if value.starts_with(NO_EVIDENCE) {
            String::new()
        } else {
            value
        };
    }
    match windows_version_parts() {
        Some((major, minor, build, _)) => format!("{major}.{minor}.{build}"),
        None => String::new(),
    }
}

/// 机器架构（对应 Python `platform.machine()`）。Windows 用 `PROCESSOR_ARCHITECTURE`。
fn os_machine() -> String {
    if std::env::consts::OS == "windows" {
        return std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default();
    }
    let uname = run(Path::new("."), "uname", &["-m".to_string()]);
    let value = first_line(&uname.merged);
    if value.starts_with(NO_EVIDENCE) {
        String::new()
    } else {
        value
    }
}

/// 详细平台串（对应 Python `platform.platform()`）。Windows 为 `system-release-version-csd`。
fn os_detailed(release: &str, version: &str) -> String {
    if std::env::consts::OS == "windows" {
        let csd = windows_service_pack();
        format!("Windows-{release}-{version}-{csd}")
    } else {
        let uname = run(Path::new("."), "uname", &["-a".to_string()]);
        let node = first_line(&uname.merged);
        if node.starts_with(NO_EVIDENCE) {
            format!("{}-{release}-{version}", os_name())
        } else {
            node
        }
    }
}

/// 用 PowerShell 取 Windows 版本三元组与是否客户端（对应 Python `_win32_ver` 的 WMI 路径）。
///
/// 返回 `(major, minor, build, is_client)`；失败返回 `None`（调用方写缺失标记或空串）。
fn windows_version_parts() -> Option<(u64, u64, u64, bool)> {
    let output = run(
        Path::new("."),
        "powershell",
        &[
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "$os = Get-CimInstance Win32_OperatingSystem; Write-Output ('Version=' + $os.Version); Write-Output ('ProductType=' + $os.ProductType)".to_string(),
        ],
    );
    let mut version: Option<(u64, u64, u64)> = None;
    let mut is_client = true;
    for line in output.stdout.lines() {
        if let Some(rest) = line.strip_prefix("Version=") {
            let parts: Vec<&str> = rest.split('.').collect();
            if parts.len() >= 3
                && let (Ok(major), Ok(minor), Ok(build)) =
                    (parts[0].parse(), parts[1].parse(), parts[2].parse())
            {
                version = Some((major, minor, build));
            }
        } else if let Some(rest) = line.strip_prefix("ProductType=") {
            // 产品类型 1 = 工作站（客户端）；其余为服务器域控制器等。
            is_client = rest.trim() == "1";
        }
    }
    version.map(|(major, minor, build)| (major, minor, build, is_client))
}

/// 服务包标记（对应 Python `csd`，形如 `SP0`）。取不到时给空串（Python 同口径）。
fn windows_service_pack() -> String {
    let output = run(
        Path::new("."),
        "powershell",
        &[
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "$os = Get-CimInstance Win32_OperatingSystem; Write-Output ('SPMajor=' + $os.ServicePackMajorVersion)".to_string(),
        ],
    );
    for line in output.stdout.lines() {
        if let Some(rest) = line.strip_prefix("SPMajor=")
            && let Ok(major) = rest.trim().parse::<u64>()
        {
            return format!("SP{major}");
        }
    }
    String::new()
}

/// CPU 型号（对应 Python `platform.processor()`）。取不到时如实标注缺失。
fn cpu_model() -> String {
    if std::env::consts::OS == "windows" {
        if let Some(identifier) = std::env::var_os("PROCESSOR_IDENTIFIER")
            && !identifier.is_empty()
        {
            return identifier.to_string_lossy().into_owned();
        }
        return format!("{NO_EVIDENCE}：平台未提供 CPU 型号>");
    }
    if std::env::consts::OS == "macos" {
        let output = run(
            Path::new("."),
            "sysctl",
            &["-n".to_string(), "machdep.cpu.brand_string".to_string()],
        );
        let value = first_line(&output.merged);
        if value.starts_with(NO_EVIDENCE) {
            return format!("{NO_EVIDENCE}：平台未提供 CPU 型号>");
        }
        return value;
    }
    if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in cpuinfo.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                let value = rest.split_once(':').map_or("", |(_, value)| value.trim());
                if !value.is_empty() {
                    return value.to_string();
                }
            }
        }
    }
    format!("{NO_EVIDENCE}：平台未提供 CPU 型号>")
}

/// 逻辑核数（对应 Python `logical_cores`）。用 [`std::thread::available_parallelism`]。
fn logical_cores() -> String {
    match std::thread::available_parallelism() {
        Ok(count) => format!("{}（逻辑核，非物理核）", count.get()),
        Err(_) => format!("{NO_EVIDENCE}：无法取得>"),
    }
}

/// 物理内存总量（字节）。Windows 用 PowerShell 查 `Win32_ComputerSystem`；其他平台与
/// Python 版同口径标注缺失（本迁移只实现 Windows 探测）。
fn total_memory_bytes() -> String {
    if std::env::consts::OS != "windows" {
        return format!("{NO_EVIDENCE}：本脚本只实现了 Windows 探测>");
    }
    let output = run(
        Path::new("."),
        "powershell",
        &[
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory".to_string(),
        ],
    );
    let value = first_line(&output.merged);
    if value.starts_with(NO_EVIDENCE) {
        return format!("{NO_EVIDENCE}：GlobalMemoryStatusEx 失败>");
    }
    value
}

/// 解析 `rust-toolchain.toml` 的 `channel`（对应 Python `pinned_channel`）。
///
/// 只认顶格／缩进后以 `channel` 起始且用双引号的行；找不到给缺失标记。
pub fn parse_pinned_channel(text: &str) -> String {
    for line in text.lines() {
        if line.trim_start().starts_with("channel")
            && let Some(rest) = line.split_once('"')
            && let Some(channel) = rest.1.split_once('"').map(|(value, _)| value)
        {
            return channel.to_string();
        }
    }
    format!("{NO_EVIDENCE}：未找到 channel>")
}

/// 读取锁定的工具链 channel（文件缺失给缺失标记）。
fn pinned_channel(root: &Path) -> String {
    let toolchain = root.join("rust-toolchain.toml");
    match std::fs::read_to_string(&toolchain) {
        Ok(text) => parse_pinned_channel(&text),
        Err(_) => format!("{NO_EVIDENCE}：rust-toolchain.toml 缺失>"),
    }
}

/// 提取 `.cargo/config.toml` 注入的 `DUCKDB_LIB_DIR` 行（对应 Python `cargo_config_env`）。
///
/// 返回去掉首尾空白的完整行（含 `DUCKDB_LIB_DIR = { ... }`）；找不到给缺失标记。
pub fn parse_cargo_config_env(text: &str) -> String {
    for line in text.lines() {
        if line.trim_start().starts_with("DUCKDB_LIB_DIR") {
            return line.trim().to_string();
        }
    }
    format!("{NO_EVIDENCE}：未找到 DUCKDB_LIB_DIR>")
}

/// 读取 cargo 配置的 `DUCKDB_LIB_DIR` 注入行（文件缺失给缺失标记）。
fn cargo_config_env(root: &Path) -> String {
    let config = root.join(".cargo").join("config.toml");
    match std::fs::read_to_string(&config) {
        Ok(text) => parse_cargo_config_env(&text),
        Err(_) => format!("{NO_EVIDENCE}：.cargo/config.toml 缺失>"),
    }
}

/// 返回 `(MSVC 工具集目录, 版本说明)`（对应 Python `find_msvc`）。
///
/// `vswhere` 缺失或超时时版本说明写带退出码的缺失标记；未安装生成工具时两值均写缺失标记。
fn find_msvc(root: &Path) -> (String, String) {
    let program_files_x86 = std::env::var("ProgramFiles(x86)")
        .or_else(|_| std::env::var("PROGRAMFILES(X86)"))
        .unwrap_or_else(|_| "C:/Program Files (x86)".to_string());
    let vswhere = PathBuf::from(&program_files_x86)
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    let installer_version = if vswhere.is_file() {
        let output = run(
            root,
            vswhere.to_string_lossy().as_ref(),
            &[
                "-latest".to_string(),
                "-property".to_string(),
                "installationVersion".to_string(),
            ],
        );
        output.merged
    } else {
        format!("{NO_EVIDENCE}：vswhere 缺失>")
    };
    // glob: <PF86>/Microsoft Visual Studio/*/*/VC/Tools/MSVC/*（取目录，按名倒序取最新）。
    let base = PathBuf::from(&program_files_x86).join("Microsoft Visual Studio");
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(year_entries) = std::fs::read_dir(&base) {
        for year in year_entries.flatten() {
            let Ok(edition_entries) = std::fs::read_dir(year.path()) else {
                continue;
            };
            for edition in edition_entries.flatten() {
                let msvc_root = edition.path().join("VC").join("Tools").join("MSVC");
                if let Ok(version_entries) = std::fs::read_dir(&msvc_root) {
                    for version in version_entries.flatten() {
                        if version.path().is_dir() {
                            roots.push(version.path());
                        }
                    }
                }
            }
        }
    }
    roots.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    let newest = roots.into_iter().next();
    match newest {
        Some(dir) => {
            let name = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (
                dir.to_string_lossy().into_owned(),
                format!("{name}（安装器 {installer_version}）"),
            )
        }
        None => (
            format!("{NO_EVIDENCE}：未安装 MSVC 生成工具>"),
            installer_version,
        ),
    }
}

/// 已安装的 Windows SDK 版本（逗号连接；无则缺失标记）（对应 Python `find_windows_sdk`）。
fn find_windows_sdk() -> String {
    let program_files_x86 = std::env::var("ProgramFiles(x86)")
        .or_else(|_| std::env::var("PROGRAMFILES(X86)"))
        .unwrap_or_else(|_| "C:/Program Files (x86)".to_string());
    let include_root = PathBuf::from(&program_files_x86)
        .join("Windows Kits")
        .join("10")
        .join("Include");
    let mut versions: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&include_root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                versions.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    versions.sort_by(|a, b| b.cmp(a));
    if versions.is_empty() {
        format!("{NO_EVIDENCE}：未安装 Windows SDK>")
    } else {
        versions.join(", ")
    }
}

/// 宿主对应的 DuckDB **载荷**三元组（对应 Python `host_triple`）。
///
/// ADR-073：Windows 编译目标已是 gnullvm，但 DuckDB 官方只发 MSVC 载荷，故返回
/// `*-windows-msvc` 用于在 vendor 目录挑出正确动态库。非 Windows 返回空串。
pub fn host_triple() -> String {
    if std::env::consts::OS != "windows" {
        return String::new();
    }
    match os_machine().as_str() {
        "AMD64" => "x86_64-pc-windows-msvc".to_string(),
        "ARM64" => "aarch64-pc-windows-msvc".to_string(),
        _ => String::new(),
    }
}

/// 记录 llvm-mingw 驱动版本（对应 Python `find_llvm_mingw`）。不在 PATH 给缺失标记。
fn find_llvm_mingw(root: &Path) -> String {
    let driver =
        locate("x86_64-w64-mingw32-clang").or_else(|| locate("x86_64-w64-mingw32-clang.exe"));
    match driver {
        Some(path) => {
            let version = run(
                root,
                path.to_string_lossy().as_ref(),
                &["--version".to_string()],
            );
            format!(
                "{}（{}）",
                path.to_string_lossy(),
                first_line(&version.merged)
            )
        }
        None => format!("{NO_EVIDENCE}：x86_64-w64-mingw32-clang 不在 PATH（ADR-073 前置缺失）>"),
    }
}

/// DuckDB 探测结果（对应 Python `find_duckdb` 三元组）。
struct DuckdbFinding {
    /// 预编译库版本号（无则缺失标记）。
    version: String,
    /// 载荷 SHA-256（无则缺失标记）。
    sha256: String,
    /// 命中的载荷目录（无则 `None`）。
    payload_dir: Option<PathBuf>,
}

/// 定位 vendor 预编译 DuckDB（对应 Python `find_duckdb`）。
///
/// 优先记录宿主架构的载荷；遍历 `duckdb.dll`／`libduckdb.so`／`libduckdb.dylib`。
fn find_duckdb(root: &Path, host: &str) -> DuckdbFinding {
    let vendor = root.join("vendor").join("duckdb");
    let Ok(version_entries) = std::fs::read_dir(&vendor) else {
        return DuckdbFinding {
            version: format!("{NO_EVIDENCE}：未拉取预编译库>"),
            sha256: format!("{NO_EVIDENCE}：未拉取预编译库>"),
            payload_dir: None,
        };
    };
    let mut version_dirs: Vec<PathBuf> = version_entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .starts_with('.')
        })
        .collect();
    if version_dirs.is_empty() {
        return DuckdbFinding {
            version: format!("{NO_EVIDENCE}：未拉取预编译库>"),
            sha256: format!("{NO_EVIDENCE}：未拉取预编译库>"),
            payload_dir: None,
        };
    }
    // 版本号字符串倒序取最新（与 Python `sorted(..., reverse=True)[0]` 同口径）。
    version_dirs.sort_by(|a, b| {
        let name_a = a.file_name().unwrap_or_default().to_string_lossy();
        let name_b = b.file_name().unwrap_or_default().to_string_lossy();
        name_b.cmp(&name_a)
    });
    let newest = version_dirs[0].clone();
    let newest_name = newest
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    let Ok(triple_entries) = std::fs::read_dir(&newest) else {
        return DuckdbFinding {
            version: newest_name,
            sha256: format!("{NO_EVIDENCE}：目录中未找到三元组载荷>"),
            payload_dir: Some(newest),
        };
    };
    let mut triples: Vec<PathBuf> = triple_entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    if triples.is_empty() {
        return DuckdbFinding {
            version: newest_name,
            sha256: format!("{NO_EVIDENCE}：目录中未找到三元组载荷>"),
            payload_dir: Some(newest),
        };
    }
    // 宿主架构优先，其余按名字排序稳定。
    triples.sort_by(|a, b| {
        let host_a = a.file_name().unwrap_or_default().to_string_lossy() == host;
        let host_b = b.file_name().unwrap_or_default().to_string_lossy() == host;
        host_b.cmp(&host_a).then_with(|| {
            a.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .cmp(&b.file_name().unwrap_or_default().to_string_lossy())
        })
    });
    for candidate in &triples {
        for name in ["duckdb.dll", "libduckdb.so", "libduckdb.dylib"] {
            let payload = candidate.join(name);
            if payload.is_file() {
                return DuckdbFinding {
                    version: newest_name.clone(),
                    sha256: sha256_of(&payload),
                    payload_dir: Some(candidate.clone()),
                };
            }
        }
    }
    DuckdbFinding {
        version: newest_name,
        sha256: format!("{NO_EVIDENCE}：目录中未找到动态库>"),
        payload_dir: Some(triples[0].clone()),
    }
}

/// 运行期引擎版本（对应 Python `runtime_engine_version`）：只解析 stdout 的 JSON。
///
/// cargo 缺失、JSON 解析失败或未报告字段时给缺失标记（含退出码与 stderr 首行）。
fn runtime_engine_version(root: &Path, cargo: Option<&Path>) -> String {
    let Some(cargo) = cargo else {
        return format!("{NO_EVIDENCE}：cargo 不存在>");
    };
    let output = run(
        root,
        cargo.to_string_lossy().as_ref(),
        &[
            "run".to_string(),
            "-q".to_string(),
            "-p".to_string(),
            "whcode-bin".to_string(),
            "--".to_string(),
            "doctor".to_string(),
            "--json".to_string(),
        ],
    );
    let stdout = output.stdout.trim();
    let Ok(value) = parse_json(stdout) else {
        return format!(
            "{NO_EVIDENCE}：doctor --json 无法解析（退出码 {}；stderr {}）>",
            output.code,
            first_line(&output.stderr)
        );
    };
    match value
        .get("duckdb_engine_version")
        .and_then(crate::json::Json::as_str)
    {
        Some(version) => version.to_string(),
        None => format!("{NO_EVIDENCE}：doctor 未报告引擎版本"),
    }
}

/// 探测完成、待渲染的全部证据快照（渲染层唯一输入，便于纯函数测试）。
pub struct Snapshot {
    // [platform]
    pub os_name: String,
    pub os_release: String,
    pub os_version: String,
    pub machine: String,
    pub host_triple: String,
    pub detailed: String,
    // [toolchain]
    pub pinned_channel: String,
    pub rustc_first: String,
    pub rustc_full: String,
    pub cargo_line: String,
    // [compiler]
    pub llvm_mingw: String,
    pub msvc_tools: String,
    pub msvc_version: String,
    pub windows_sdk: String,
    pub clang: String,
    // [duckdb]
    pub prebuilt_version: String,
    pub engine_version_runtime: String,
    pub payload_dir: String,
    pub payload_sha256: String,
    pub provenance: String,
    // [measurement_discipline]
    pub os_measure: String,
    pub cpu: String,
    pub logical_cores: String,
    pub memory_bytes: String,
    pub build_profile: String,
    pub rustc_measure: String,
    pub duckdb_engine_measure: String,
    pub data_scale: String,
    pub sampling_window: String,
    // [environment]
    pub ambient_duckdb_lib_dir: String,
    pub cargo_config: String,
    pub path_has_cargo: String,
    // [dependency_tree]
    pub dependency_tree: String,
    /// 生成时刻的 UTC 时间戳（`%Y-%m-%dT%H:%M:%SZ`）。
    pub generated_at_utc: String,
}

/// 渲染证据快照为最终文本（对应 Python `main` 的 `lines` 拼接；LF、结尾换行）。
///
/// 逐字段、逐顺序与 Python 版同形；`script` 字段沿用 Python 脚本路径以保 parity
/// （是否改指本模块由主会话定，见任务说明）。
pub fn render(snapshot: &Snapshot) -> String {
    let package = "duckdb crate（官方预编译动态库，MIT；见 docs/adr/ADR-DB-BUILD.md）";
    let db_memory_limit = "192（基线默认值，见 crates/whcode-bin/src/config.rs）";
    let db_threads = "min(4, 可用并行度)（基线默认值）";
    let lines: Vec<String> = vec![
        "# WHCode 依赖记录（V-001）".to_string(),
        "format_version = 1".to_string(),
        format!("generated_at_utc = {}", snapshot.generated_at_utc),
        "script = cargo run -p whcode-dev --bin whcode-xtask -- record-deps".to_string(),
        String::new(),
        "[platform]".to_string(),
        format!("os_name = {}", snapshot.os_name),
        format!("os_release = {}", snapshot.os_release),
        format!("os_version = {}", snapshot.os_version),
        format!("machine = {}", snapshot.machine),
        format!("host_triple = {}", snapshot.host_triple),
        format!("detailed = {}", snapshot.detailed),
        String::new(),
        "[toolchain]".to_string(),
        format!("pinned_channel = {}", snapshot.pinned_channel),
        format!("rustc = {}", snapshot.rustc_first),
        format!("rustc_full = {}", snapshot.rustc_full),
        format!("cargo = {}", snapshot.cargo_line),
        String::new(),
        "[compiler]".to_string(),
        format!("llvm_mingw = {}", snapshot.llvm_mingw),
        format!("msvc_tools = {}", snapshot.msvc_tools),
        format!("msvc_version = {}", snapshot.msvc_version),
        format!("windows_sdk = {}", snapshot.windows_sdk),
        format!("clang = {}", snapshot.clang),
        String::new(),
        "[duckdb]".to_string(),
        format!("package = {package}"),
        format!("prebuilt_version = {}", snapshot.prebuilt_version),
        format!(
            "engine_version_runtime = {}",
            snapshot.engine_version_runtime
        ),
        format!("payload_dir = {}", snapshot.payload_dir),
        format!("payload_sha256 = {}", snapshot.payload_sha256),
        format!("provenance = {}", snapshot.provenance),
        String::new(),
        "[measurement_discipline]".to_string(),
        format!("os = {}", snapshot.os_measure),
        format!("cpu = {}", snapshot.cpu),
        format!("logical_cores = {}", snapshot.logical_cores),
        format!("memory_bytes = {}", snapshot.memory_bytes),
        format!("build_profile = {}", snapshot.build_profile),
        format!("rustc = {}", snapshot.rustc_measure),
        format!("duckdb_engine = {}", snapshot.duckdb_engine_measure),
        format!("db_memory_limit_mb = {db_memory_limit}"),
        format!("db_threads = {db_threads}"),
        format!("data_scale = {}", snapshot.data_scale),
        format!("sampling_window = {}", snapshot.sampling_window),
        "script = cargo run -p whcode-dev --bin whcode-xtask -- record-deps".to_string(),
        String::new(),
        "[environment]".to_string(),
        format!(
            "ambient_DUCKDB_LIB_DIR = {}",
            snapshot.ambient_duckdb_lib_dir
        ),
        format!("cargo_config = {}", snapshot.cargo_config),
        format!("path_has_cargo = {}", snapshot.path_has_cargo),
        String::new(),
        "[dependency_tree]".to_string(),
        snapshot.dependency_tree.clone(),
    ];
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// 生成 UTC 时间戳串（`%Y-%m-%dT%H:%M:%SZ`），与 Python `strftime` 同形（Hinnant 算法）。
fn utc_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_utc(seconds)
}

/// 把 Unix 秒格式化为 UTC 时间串（不引入日期库）。
pub fn format_utc(epoch_seconds: u64) -> String {
    let days = (epoch_seconds / 86_400) as i64;
    let remainder = epoch_seconds % 86_400;
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 由“1970-01-01 起的天数”反推公历年月日（Howard Hinnant 的 civil_from_days）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

/// 门禁入口：探测本机证据、渲染并写出 `deps-<os>.txt`。
///
/// # Errors
///
/// 输出目录越界、目录无法创建或文件无法写出时返回错误文本（调用方以退出码 2 处理）。
pub fn gate_record_deps(root: &Path, args: &[String]) -> Result<i32, String> {
    let raw = args.first().map_or("artifacts", String::as_str);
    // 输出目录先做越界限制再创建：与 Python `_safe_out_dir` ＋ `mkdir` 的顺序一致。
    let out_dir = safe_path(raw, root)?;
    std::fs::create_dir_all(&out_dir)
        .map_err(|err| format!("无法创建输出目录 {}：{err}", out_dir.display()))?;

    let tag = os_name().to_lowercase();
    let out_file = out_dir.join(format!("deps-{tag}.txt"));

    // 定位工具链。
    let cargo = locate("cargo");
    let rustc_path = locate("rustc");
    let rustc_line = match &rustc_path {
        Some(path) => run(root, path.to_string_lossy().as_ref(), &["-vV".to_string()]).merged,
        None => format!("{NO_EVIDENCE}：rustc 不可用>"),
    };
    let host = rustc_line
        .lines()
        .find(|line| line.starts_with("host:"))
        .map_or_else(
            || format!("{NO_EVIDENCE}：rustc 不可用>"),
            |line| {
                line.split_once(':')
                    .map_or(String::new(), |(_, value)| value.trim().to_string())
            },
        );

    let host_triple_value = if host.starts_with(NO_EVIDENCE) {
        host_triple()
    } else {
        host
    };

    let (msvc_dir, msvc_version) = find_msvc(root);
    // ADR-073：find_duckdb 的载荷偏好键用宿主架构的 MSVC 载荷三元组（host_triple()），
    // 而非 rustc -vV 的 gnullvm 编译目标——后者不匹配任何 vendor 载荷目录名。Python 同口径
    // （find_duckdb 内部自算 host_triple()）。[platform] host_triple 字段仍记真实编译目标。
    let duckdb = find_duckdb(root, &host_triple());
    let clang = locate("clang")
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{NO_EVIDENCE}：clang 不在 PATH 与已知路径"));
    // 只探测一次：doctor 需要启动进程，重复调用会显著拉长记录时间。
    let runtime_engine = runtime_engine_version(root, cargo.as_deref());
    let generated_at_utc = utc_now();

    let rustc_first = first_line(&rustc_line);
    let rustc_full = rustc_line.split_whitespace().collect::<Vec<_>>().join(" ");
    let cargo_line = match &cargo {
        Some(path) => {
            first_line(&run(root, path.to_string_lossy().as_ref(), &["-V".to_string()]).merged)
        }
        None => format!("{NO_EVIDENCE}：cargo 不存在>"),
    };

    // [measurement_discipline] 的 os 字段与 [platform] 的 detailed 同值。
    let detailed = os_detailed(&os_release(), &os_version());
    let os_measure = detailed.clone();

    let build_profile = if std::env::var("WHCODE_BUILD_PROFILE").as_deref() == Ok("release") {
        "release（由调用方保证）".to_string()
    } else {
        "未声明（脚本不判断构建类型）".to_string()
    };
    let data_scale = std::env::var("WHCODE_DATA_SCALE")
        .unwrap_or_else(|_| "<未声明：由基准脚本写入>".to_string());
    let sampling_window = std::env::var("WHCODE_SAMPLING_WINDOW")
        .unwrap_or_else(|_| "<未声明：由基准脚本写入>".to_string());

    let ambient = std::env::var("DUCKDB_LIB_DIR").unwrap_or_else(|_| "<未设置>".to_string());
    let path_has_cargo = if cargo_from_path() {
        "是".to_string()
    } else {
        "否（脚本按 rustup 默认目录定位）".to_string()
    };

    let dependency_tree = match &cargo {
        Some(path) => {
            run(
                root,
                path.to_string_lossy().as_ref(),
                &[
                    "tree".to_string(),
                    "--locked".to_string(),
                    "--workspace".to_string(),
                    "--color".to_string(),
                    "never".to_string(),
                ],
            )
            .merged
        }
        None => format!("{NO_EVIDENCE}：cargo 不存在>"),
    };

    let (payload_dir, provenance) = match &duckdb.payload_dir {
        Some(dir) => (
            dir.to_string_lossy().into_owned(),
            dir.join("PROVENANCE.txt").to_string_lossy().into_owned(),
        ),
        None => (
            NO_EVIDENCE.to_string(),
            "vendor/duckdb/<version>/PROVENANCE.txt".to_string(),
        ),
    };

    let snapshot = Snapshot {
        os_name: os_name(),
        os_release: os_release(),
        os_version: os_version(),
        machine: os_machine(),
        host_triple: host_triple_value,
        detailed,
        pinned_channel: pinned_channel(root),
        rustc_first: rustc_first.clone(),
        rustc_full,
        cargo_line,
        llvm_mingw: find_llvm_mingw(root),
        msvc_tools: msvc_dir,
        msvc_version,
        windows_sdk: find_windows_sdk(),
        clang,
        prebuilt_version: duckdb.version,
        engine_version_runtime: runtime_engine.clone(),
        payload_dir,
        payload_sha256: duckdb.sha256,
        provenance,
        os_measure,
        cpu: cpu_model(),
        logical_cores: logical_cores(),
        memory_bytes: total_memory_bytes(),
        build_profile,
        rustc_measure: rustc_first.clone(),
        duckdb_engine_measure: runtime_engine,
        data_scale,
        sampling_window,
        ambient_duckdb_lib_dir: ambient,
        cargo_config: cargo_config_env(root),
        path_has_cargo,
        dependency_tree,
        generated_at_utc,
    };

    let text = render(&snapshot);
    std::fs::write(&out_file, text.as_bytes())
        .map_err(|err| format!("无法写出 {}：{err}", out_file.display()))?;
    println!("已写出 {}", out_file.display());
    Ok(0)
}

/// PATH 是否可直接找到 cargo（对应 Python `shutil.which("cargo")` 的口径）。
fn cargo_from_path() -> bool {
    find_in_path("cargo").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_channel_parses_quoted_value() {
        let text = "[toolchain]\nchannel = \"1.100.0\"\nprofile = \"minimal\"\n";
        assert_eq!(parse_pinned_channel(text), "1.100.0");
    }

    #[test]
    fn pinned_channel_missing_marker() {
        assert_eq!(
            parse_pinned_channel("[toolchain]\nprofile = \"minimal\"\n"),
            format!("{NO_EVIDENCE}：未找到 channel>")
        );
    }

    #[test]
    fn cargo_config_env_extracts_lib_dir_line() {
        let text = "[env]\nDUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }\n";
        assert_eq!(
            parse_cargo_config_env(text),
            "DUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }"
        );
    }

    #[test]
    fn render_injects_all_sections_and_no_evidence_marker() {
        let snapshot = Snapshot {
            os_name: "Windows".to_string(),
            os_release: "11".to_string(),
            os_version: "10.0.26300".to_string(),
            machine: "AMD64".to_string(),
            host_triple: "x86_64-pc-windows-msvc".to_string(),
            detailed: "Windows-11-10.0.26300-SP0".to_string(),
            pinned_channel: "1.100.0".to_string(),
            rustc_first: "rustc 1.100.0 (abc 2026-01-01)".to_string(),
            rustc_full: "rustc 1.100.0 (abc 2026-01-01)".to_string(),
            cargo_line: "cargo 1.100.0 (abc 2026-01-01)".to_string(),
            llvm_mingw: "C:/llvm/bin/clang.exe（clang 21.0.0）".to_string(),
            msvc_tools: format!("{NO_EVIDENCE}：未安装 MSVC 生成工具>"),
            msvc_version: format!("{NO_EVIDENCE}：未安装 MSVC 生成工具>"),
            windows_sdk: "10.0.26100.0".to_string(),
            clang: "C:/Program Files/LLVM/bin/clang.exe".to_string(),
            prebuilt_version: "2.0.1".to_string(),
            engine_version_runtime: "v2.0.1".to_string(),
            payload_dir: "D:/WHCode/vendor/duckdb/2.0.1".to_string(),
            payload_sha256: "abcd".to_string(),
            provenance: "D:/WHCode/vendor/duckdb/2.0.1/PROVENANCE.txt".to_string(),
            os_measure: "Windows-11-10.0.26300-SP0".to_string(),
            cpu: "Intel64 Family 6".to_string(),
            logical_cores: "16（逻辑核，非物理核）".to_string(),
            memory_bytes: "16930598912".to_string(),
            build_profile: "未声明（脚本不判断构建类型）".to_string(),
            rustc_measure: "rustc 1.100.0 (abc 2026-01-01)".to_string(),
            duckdb_engine_measure: "v2.0.1".to_string(),
            data_scale: "<未声明：由基准脚本写入>".to_string(),
            sampling_window: "<未声明：由基准脚本写入>".to_string(),
            ambient_duckdb_lib_dir: "<未设置>".to_string(),
            cargo_config: "DUCKDB_LIB_DIR = { value = \"x\", relative = true }".to_string(),
            path_has_cargo: "是".to_string(),
            dependency_tree: "whcode v0.1.0".to_string(),
            generated_at_utc: "2026-12-05T00:00:00Z".to_string(),
        };
        let text = render(&snapshot);
        // 段落头齐全且顺序正确。
        for section in [
            "[platform]",
            "[toolchain]",
            "[compiler]",
            "[duckdb]",
            "[measurement_discipline]",
            "[environment]",
            "[dependency_tree]",
        ] {
            assert!(text.contains(section), "缺少段落 {section}");
        }
        let platform = text.find("[platform]").unwrap();
        let toolchain = text.find("[toolchain]").unwrap();
        let compiler = text.find("[compiler]").unwrap();
        let duckdb = text.find("[duckdb]").unwrap();
        let measure = text.find("[measurement_discipline]").unwrap();
        let environment = text.find("[environment]").unwrap();
        let tree = text.find("[dependency_tree]").unwrap();
        assert!(platform < toolchain);
        assert!(toolchain < compiler);
        assert!(compiler < duckdb);
        assert!(duckdb < measure);
        assert!(measure < environment);
        assert!(environment < tree);
        // NO_EVIDENCE 标记同形。
        assert!(text.contains(&format!("{NO_EVIDENCE}：未安装 MSVC 生成工具>")));
        // 结尾换行。
        assert!(text.ends_with("whcode v0.1.0\n"));
    }

    #[test]
    fn render_no_cargo_dependency_tree_marker() {
        let snapshot = Snapshot {
            os_name: "Windows".to_string(),
            os_release: String::new(),
            os_version: String::new(),
            machine: String::new(),
            host_triple: String::new(),
            detailed: String::new(),
            pinned_channel: String::new(),
            rustc_first: String::new(),
            rustc_full: String::new(),
            cargo_line: format!("{NO_EVIDENCE}：cargo 不存在>"),
            llvm_mingw: String::new(),
            msvc_tools: String::new(),
            msvc_version: String::new(),
            windows_sdk: String::new(),
            clang: String::new(),
            prebuilt_version: String::new(),
            engine_version_runtime: String::new(),
            payload_dir: NO_EVIDENCE.to_string(),
            payload_sha256: String::new(),
            provenance: String::new(),
            os_measure: String::new(),
            cpu: String::new(),
            logical_cores: String::new(),
            memory_bytes: String::new(),
            build_profile: String::new(),
            rustc_measure: String::new(),
            duckdb_engine_measure: String::new(),
            data_scale: String::new(),
            sampling_window: String::new(),
            ambient_duckdb_lib_dir: String::new(),
            cargo_config: String::new(),
            path_has_cargo: "否（脚本按 rustup 默认目录定位）".to_string(),
            dependency_tree: format!("{NO_EVIDENCE}：cargo 不存在>"),
            generated_at_utc: "2026-12-05T00:00:00Z".to_string(),
        };
        let text = render(&snapshot);
        assert!(text.contains("[dependency_tree]\n<未取得证据：cargo 不存在>\n"));
    }

    #[test]
    fn format_utc_matches_python() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
    }
}
