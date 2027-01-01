//! `setup-windows-llvm` 子命令（G5-02／ADR-107／ADR-118）：安装 Windows LLVM 系列构建工具链
//! （llvm-mingw ＋ rustup gnullvm），逐函数对齐 `.github/scripts/setup-windows-llvm.py`。
//!
//! 路线 B（用户 2026-12-05 批准）：curl 下载＋系统 tar（bsdtar）解包，Rust 自持校验与编排。
//! 与 `whcode-dev` 主入口 `fetch-duckdb`（`src/main.rs`）同构——同样的 curl 下载、SHA256 自算、
//! §1.4 安全成员校验、缓存目录约定；零新依赖（`sha2` 已是直接依赖，`tar`／`curl` 走子进程）。
//!
//! 判定（SHA256＋字节双因子、路径穿越、必需二进制、rustup 名白名单）全在 Rust 内；curl／tar
//! 只是适配层，不越“Shell 只作 CI 胶水”的红线（ADR-107 §2）。解包走两段式：`tar -tf` 列成员
//! 过安全闸，再 `tar -xf`；任一步失败即中止，不静默回退（ADR-010）。系统 tar（bsdtar）假设与
//! 失效条件登记于 ADR-118 §4。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::child;

use whcode_dev::util;

/// llvm-mingw 版本（固定）：单一事实源在共享库 `whcode_dev::build_info::LLVM_MINGW_VERSION`
/// （FR-853／ADR-147），此处重导出以保持既有模块路径与测试引用兼容。
pub(crate) use whcode_dev::build_info::LLVM_MINGW_VERSION;

/// 宿主架构对应的 llvm-mingw 包、rustup 工具链与必需驱动（ADR-141 R3：ARM64 用原生宿主包）。
///
/// 一个结构而不是一组散常量，避免“版本升了包名没升”“架构换了 SHA 没换”一类漂移；
/// 两套值都在本文件内，门禁 `toolchain-llvm-only` 与单元测试直接比对。
pub(crate) struct HostProfile {
    /// 归档文件名（UCRT 变体，宿主架构对应）。
    pub(crate) archive: &'static str,
    /// 官方 release 资产 SHA256（GitHub release API digest，2026-12-26 取得）。
    pub(crate) sha256: &'static str,
    /// 官方 release 资产字节数（双因子之一）。
    pub(crate) size: u64,
    /// 解包后的顶层目录名（归档内固定）。
    pub(crate) extract_dir: &'static str,
    /// 必须存在的驱动（缺任一项即视为解包不完整）。
    pub(crate) required_binaries: &'static [&'static str],
    /// 本架构宿主对应的 rustup 工具链名。
    pub(crate) toolchain: &'static str,
}

/// x86_64 宿主的 llvm-mingw 包与 rustup 工具链（Windows amd64 验收通道）。
pub(crate) const X86_64_PROFILE: HostProfile = HostProfile {
    archive: "llvm-mingw-20261215-ucrt-x86_64.zip",
    sha256: "3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797",
    size: 190_743_735,
    extract_dir: "llvm-mingw-20261215-ucrt-x86_64",
    required_binaries: &[
        "x86_64-w64-mingw32-clang.exe",
        "x86_64-w64-mingw32-clang++.exe",
    ],
    toolchain: "1.101.0-x86_64-pc-windows-gnullvm",
};

/// aarch64 宿主的 llvm-mingw 包与 rustup 工具链（Windows ARM64 交付通道，ADR-141 R3）。
pub(crate) const AARCH64_PROFILE: HostProfile = HostProfile {
    archive: "llvm-mingw-20261215-ucrt-aarch64.zip",
    sha256: "229e7ee3a76c1a8a1814691508bbd1671976262f7b63b9c260aeac3bad047bc6",
    size: 185_840_583,
    extract_dir: "llvm-mingw-20261215-ucrt-aarch64",
    required_binaries: &[
        "aarch64-w64-mingw32-clang.exe",
        "aarch64-w64-mingw32-clang++.exe",
    ],
    toolchain: "1.101.0-aarch64-pc-windows-gnullvm",
};

/// 宿主架构对应的 profile：aarch64 用 ARM64 原生包，其余按 x86_64 处理。
#[must_use]
pub(crate) fn host_profile() -> &'static HostProfile {
    if cfg!(target_arch = "aarch64") {
        &AARCH64_PROFILE
    } else {
        &X86_64_PROFILE
    }
}

/// 上游下载地址模板（GitHub release；`{version}`／`{archive}` 由 `build_url` 替换）。
pub(crate) const RELEASE_URL: &str =
    "https://github.com/mstorsjo/llvm-mingw/releases/download/{version}/{archive}";

/// 允许的下载 host（安全边界）：GitHub release、资产重定向域与加速代理。仅 https。
pub(crate) const ALLOWED_HOSTS: &[&str] =
    &["github.com", "objects.githubusercontent.com", "ghfast.top"];

/// 下载／解包子进程超时（对齐 curl `--max-time 600`）。
const TIMEOUT: Duration = Duration::from_secs(600);

/// 解包用的 tar 显式解析：Windows 10+ 的 `System32\tar.exe` 是 bsdtar（libarchive，原生
/// 支持 zip）；Git for Windows 附带的 `usr\bin\tar.exe` 是 GNU tar，不支持 zip。故显式
/// 优先系统 tar。2026-12-04 CI 的 `tar -tf` 600 s 超时根因在 `child::run` 的取流顺序
/// （先等退出再读管道，大列表塞满管道后写端死等），已在 `child.rs` 修复并加回归测试。
pub(crate) fn system_tar() -> PathBuf {
    let candidate = Path::new(r"C:\Windows\System32\tar.exe");
    if candidate.exists() {
        return candidate.to_path_buf();
    }
    PathBuf::from("tar")
}

/// 下载字节上限（失控保护；双因子仍以 `HostProfile.size` 精确匹配为准）。
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;

/// 工具链名／目标三元组的字符白名单（镜像 Python `RUSTUP_NAME_RE` 的 `[A-Za-z0-9][A-Za-z0-9._-]*`
/// 全匹配）：首字符为 ASCII 字母或数字，其余为字母／数字／`.`／`_`／`-`；拒绝前导 `-` 与分隔符。
#[must_use]
pub(crate) fn is_valid_rustup_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        None => false,
        Some(first) => {
            first.is_ascii_alphanumeric()
                && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        }
    }
}

/// 校验单个归档成员名安全（§1.4，镜像 Python `safe_extract` 的逐成员预检）。拒绝：绝对路径、
/// 含 `..` 路径段、含反斜杠、首段含盘符 `:`。
///
/// # Errors
///
/// 命中任一不安全形态时返回错误文本（含成员名）。
pub(crate) fn reject_unsafe_member(name: &str) -> Result<(), String> {
    if name.starts_with('/') {
        return Err(format!("归档成员路径不安全（绝对路径），拒绝解包：{name}"));
    }
    if name.contains('\\') {
        return Err(format!("归档成员路径不安全（含反斜杠），拒绝解包：{name}"));
    }
    let first_segment = name.split('/').next().unwrap_or("");
    if first_segment.contains(':') {
        return Err(format!("归档成员路径不安全（含盘符），拒绝解包：{name}"));
    }
    if name.split('/').any(|segment| segment == "..") {
        return Err(format!(
            "归档成员路径不安全（含 .. 穿越），拒绝解包：{name}"
        ));
    }
    Ok(())
}

struct UrlParts {
    scheme: String,
    host: String,
}

/// 最小 URL 解析：取 scheme 与 host（去 userinfo／端口／小写），供 host 白名单判据。
fn parse_url(url: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = if let Some(stripped) = url.strip_prefix("https://") {
        ("https", stripped)
    } else if let Some(stripped) = url.strip_prefix("http://") {
        ("http", stripped)
    } else {
        return Err(format!("无法解析 URL（仅支持 http/https）：{url}"));
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    // userinfo@host 形态只取 `@` 之后的主机段；再去掉 `:端口`。
    let host_part = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_part
        .split(':')
        .next()
        .unwrap_or(host_part)
        .to_lowercase();
    Ok(UrlParts {
        scheme: scheme.to_string(),
        host,
    })
}

/// 校验下载 URL 为 https 且 host 在 `ALLOWED_HOSTS` 内（安全边界，镜像 Python `download` 预检）。
///
/// # Errors
///
/// scheme 非 https 或 host 不在白名单时返回错误文本。
pub(crate) fn check_host_allowed(url: &str) -> Result<(), String> {
    let parts = parse_url(url)?;
    if parts.scheme == "https" && ALLOWED_HOSTS.contains(&parts.host.as_str()) {
        Ok(())
    } else {
        Err(format!("下载地址不在允许列表（https + 受信 host）：{url}"))
    }
}

/// 渲染 `--print-env` 的可复制 PowerShell 导出块（逐字对齐 Python `--print-env` 四行）。
/// 仅含 `bin_dir` 与 `toolchain`，不写 Actions 环境文件、不含 target 行。
#[must_use]
pub(crate) fn render_print_env(bin_dir: &Path, toolchain: &str) -> String {
    let bin = bin_dir.to_string_lossy();
    format!(
        "\n# 复制到当前 shell（PowerShell）：\n$env:Path = \"{bin};$env:Path\"\n\
         $env:RUSTUP_TOOLCHAIN = \"{toolchain}\"\n"
    )
}

/// 解析后的命令行选项。
pub(crate) struct Options {
    /// 只打印可复制的 PowerShell 导出命令，不改 Actions 环境文件。
    pub(crate) print_env: bool,
    /// 要安装并钉住的 rustup 工具链（缺省取宿主架构 profile 的 `toolchain`）。
    pub(crate) toolchain: String,
    /// 额外补装的 std 目标三元组（ARM64 交叉用）。
    pub(crate) target: Option<String>,
    /// GitHub 加速前缀（缺省取环境变量 `WHCODE_GH_MIRROR`）。
    pub(crate) mirror: Option<String>,
    /// 纯逻辑自检（安全闸／白名单／参数解析正负样本），不下载、不解包。
    pub(crate) selftest: bool,
    /// 显式缓存目录覆盖（相对路径相对 `root` 解析；便于 parity 测试指向同一缓存）。
    pub(crate) cache_dir: Option<String>,
}

/// 解析 `args`（`setup-windows-llvm` 之后的参数），语义对齐 Python `argparse`。
///
/// # Errors
///
/// 未知参数、缺少取值等用法错误返回错误文本，由 `whcode-xtask` 顶层以退出码 2 处理。
pub(crate) fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        print_env: false,
        toolchain: host_profile().toolchain.to_string(),
        target: None,
        mirror: std::env::var_os("WHCODE_GH_MIRROR")
            .map(|value| value.to_string_lossy().into_owned()),
        selftest: false,
        cache_dir: None,
    };
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--print-env" => options.print_env = true,
            "--selftest" => options.selftest = true,
            "--rustup-toolchain" | "--rustup-target" | "--mirror" | "--cache-dir" => {
                index += 1;
                let value = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| format!("{} 缺少值", arg))?;
                match arg {
                    "--rustup-toolchain" => options.toolchain = value,
                    "--rustup-target" => options.target = Some(value),
                    "--mirror" => options.mirror = Some(value),
                    _ => options.cache_dir = Some(value),
                }
            }
            other => return Err(format!("未知参数 {other}")),
        }
        index += 1;
    }
    Ok(options)
}

/// 解析缓存目录：`--cache-dir` 覆盖（相对路径相对 `root`）＞ `WHCODE_TOOLCACHE` 环境变量
/// ＞ 仓库内默认 `local/toolcache`（ADR-147／ADR-118 修订；CI 显式导出 `WHCODE_TOOLCACHE`
/// 指向 runner 临时目录，缓存路径不变）。公开以便单测覆盖 `--cache-dir` 覆盖分支。
pub(crate) fn resolve_cache_dir(root: &Path, cache_dir: Option<&str>) -> PathBuf {
    whcode_dev::build_info::resolve_toolcache_dir(root, cache_dir)
}

/// 拼接下载地址：`RELEASE_URL` 替换版本与归档名；`--mirror` 只换 host（前缀拼在完整 URL 前）。
fn build_url(profile: &HostProfile, mirror: Option<&str>) -> String {
    let base = RELEASE_URL
        .replace("{version}", LLVM_MINGW_VERSION)
        .replace("{archive}", profile.archive);
    match mirror {
        Some(prefix) if !prefix.is_empty() => {
            format!("{}/{}", prefix.trim_end_matches('/'), base)
        }
        _ => base,
    }
}

/// 流式计算文件 SHA256（同 Python `sha256_of`），不把整包读进内存。
fn sha256_of_file(path: &Path) -> Result<String, String> {
    let file =
        fs::File::open(path).map_err(|err| format!("打开 {} 失败：{err}", path.display()))?;
    util::sha256_reader(file).map_err(|err| format!("读取 {} 失败：{err}", path.display()))
}

/// 下载临时文件路径：`foo.zip` → `foo.zip.part`（同 Python `dest.with_suffix(suffix + ".part")`）。
fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// 子进程结果摘要（本模块不读 `child::Outcome.stderr`：该字段受 `web-smoke` 特性门控）。
fn describe_outcome(outcome: &child::Outcome) -> String {
    if let Some(err) = &outcome.spawn_error {
        return format!("启动失败：{err}");
    }
    if outcome.timed_out {
        return "超时终止".to_string();
    }
    format!("退出码 {:?}", outcome.code)
}

/// 下载归档到 `dest`（先写 `.part` 再原子改名）；host 白名单＋https 预检，字节上限保护。
fn download(url: &str, dest: &Path) -> Result<(), String> {
    check_host_allowed(url)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("创建缓存目录 {} 失败：{err}", parent.display()))?;
    }
    let tmp = part_path(dest);
    println!("下载 {url}");
    let args: [String; 13] = [
        "--fail".to_string(),
        "--silent".to_string(),
        "--show-error".to_string(),
        "--location".to_string(),
        "--proto".to_string(),
        "=https".to_string(),
        "--tlsv1.2".to_string(),
        "--max-time".to_string(),
        "600".to_string(),
        "--output".to_string(),
        tmp.to_string_lossy().into_owned(),
        "--url".to_string(),
        url.to_string(),
    ];
    let outcome = child::run(Path::new("curl"), &args, TIMEOUT);
    if outcome.spawn_error.is_some() {
        return Err(format!(
            "需要系统 curl 才能下载 llvm-mingw 归档（Windows 10+ 自带）：{}",
            describe_outcome(&outcome)
        ));
    }
    if outcome.code != Some(0) {
        return Err(format!(
            "curl 下载失败 {url}：{}",
            describe_outcome(&outcome)
        ));
    }
    let size = fs::metadata(&tmp).map_or(0, |meta| meta.len());
    if size > MAX_ARCHIVE_BYTES {
        let _cleanup = fs::remove_file(&tmp);
        return Err(format!(
            "{} 超过 {MAX_ARCHIVE_BYTES} 字节上限",
            tmp.display()
        ));
    }
    // Windows 的 rename 不覆盖已存在目标；校验失败后重下时必须先移除旧缓存（同 fetch-duckdb）。
    if dest.exists() {
        fs::remove_file(dest)
            .map_err(|err| format!("移除旧缓存 {} 失败：{err}", dest.display()))?;
    }
    fs::rename(&tmp, dest).map_err(|err| format!("替换缓存 {} 失败：{err}", dest.display()))?;
    Ok(())
}

/// 双因子判据：SHA256 与字节数同时匹配才通过（ADR-010）。不匹配即 Err，不写半成品。
/// 拆出为纯函数以便无网络单测覆盖“SHA／字节校验失败路径”。
///
/// # Errors
///
/// SHA256 或字节数任一不符时返回错误文本。
pub(crate) fn verify_archive(
    profile: &HostProfile,
    actual_sha: &str,
    actual_size: u64,
) -> Result<(), String> {
    if actual_sha == profile.sha256 && actual_size == profile.size {
        return Ok(());
    }
    Err(format!(
        "校验不匹配，已中止：\n  期望 SHA256 {} / {} 字节\n  \
         实际 SHA256 {actual_sha} / {actual_size} 字节\n\
         禁止以未校验的工具链继续构建（ADR-010／ADR-073 §8）。",
        profile.sha256, profile.size
    ))
}

/// 取得并校验归档；已缓存的同哈希文件直接复用（SHA256 命中即复用，同 Python `ensure_archive`）。
fn ensure_archive(
    cache: &Path,
    profile: &HostProfile,
    mirror: Option<&str>,
) -> Result<PathBuf, String> {
    let cached = cache.join(profile.archive);
    if cached.is_file()
        && let Ok(actual) = sha256_of_file(&cached)
        && actual == profile.sha256
    {
        println!("复用已校验缓存 {}", cached.display());
        return Ok(cached);
    }
    let url = build_url(profile, mirror);
    download(&url, &cached)?;
    let actual = sha256_of_file(&cached)?;
    let size = fs::metadata(&cached).map_or(0, |meta| meta.len());
    verify_archive(profile, &actual, size)
        .map_err(|err| format!("{err}\n  文件 {}", cached.display()))?;
    println!("SHA256 校验通过：{actual}（{size} 字节）");
    Ok(cached)
}

/// 两段式安全解包（路线 B）：先 `tar -tf` 列成员过 §1.4 安全闸，再 `tar -xf` 解包到 `dest`。
/// 任一步失败即中止，不静默回退。返回成员名列表。
fn safe_extract(archive: &Path, dest: &Path) -> Result<Vec<String>, String> {
    fs::create_dir_all(dest).map_err(|err| format!("创建目录 {} 失败：{err}", dest.display()))?;
    let archive_arg = archive.to_string_lossy().into_owned();
    let tar = system_tar();
    // 第一段：列成员过安全闸（tar 解包不经 Rust 路径闸，靠“先列后解”兜住；归档已 SHA 校验）。
    let listing = child::run(&tar, &["-tf".to_string(), archive_arg.clone()], TIMEOUT);
    if listing.spawn_error.is_some() {
        return Err(format!(
            "需要系统 tar（bsdtar，支持 zip）才能解包 llvm-mingw 归档：{}",
            describe_outcome(&listing)
        ));
    }
    if listing.code != Some(0) {
        return Err(format!("tar -tf 失败：{}", describe_outcome(&listing)));
    }
    let members: Vec<String> = listing
        .stdout
        .lines()
        .map(|line| line.trim_end_matches('\r').to_string())
        .filter(|name| !name.is_empty())
        .collect();
    for name in &members {
        reject_unsafe_member(name)?;
    }
    // 第二段：解包（成员已通过安全闸，归档已经 SHA256 校验）。
    let extract = child::run(
        &tar,
        &[
            "-xf".to_string(),
            archive_arg,
            "-C".to_string(),
            dest.to_string_lossy().into_owned(),
        ],
        TIMEOUT,
    );
    if extract.spawn_error.is_some() {
        return Err(format!(
            "需要系统 tar（bsdtar，支持 zip）才能解包 llvm-mingw 归档：{}",
            describe_outcome(&extract)
        ));
    }
    if extract.code != Some(0) {
        return Err(format!("tar -xf 失败：{}", describe_outcome(&extract)));
    }
    Ok(members)
}

/// 解包到缓存目录并返回 bin 路径（已存在则复用，同 Python `install_toolchain_dir`）。
fn install_toolchain_dir(
    cache: &Path,
    profile: &HostProfile,
    archive: &Path,
) -> Result<PathBuf, String> {
    let root = cache.join(profile.extract_dir);
    let bin_dir = root.join("bin");
    if profile
        .required_binaries
        .iter()
        .all(|name| bin_dir.join(name).is_file())
    {
        println!("复用已解包工具链 {}", root.display());
        return Ok(bin_dir);
    }
    if root.exists() {
        fs::remove_dir_all(&root)
            .map_err(|err| format!("清理旧目录 {} 失败：{err}", root.display()))?;
    }
    println!("解包到 {}", root.display());
    safe_extract(archive, cache)?;
    let missing: Vec<&str> = profile
        .required_binaries
        .iter()
        .copied()
        .filter(|name| !bin_dir.join(name).is_file())
        .collect();
    if !missing.is_empty() {
        return Err(format!("解包后缺少驱动 {missing:?}：{}", root.display()));
    }
    Ok(bin_dir)
}

/// 拆分 `<版本>-<宿主三元组>`（如 `1.101.0-x86_64-pc-windows-gnullvm`）。
pub(crate) fn parse_version_and_host(toolchain: &str) -> Option<(&str, &str)> {
    let (version, host) = toolchain.split_once('-')?;
    let digits = version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    if digits && host.contains('-') {
        Some((version, host))
    } else {
        None
    }
}

/// 从 `rustup toolchain list` 输出中取同宿主三元组的所有已安装工具链名。
pub(crate) fn installed_names_with_host(list_stdout: &str, host: &str) -> Vec<String> {
    let suffix = format!("-{host}");
    let mut names = Vec::new();
    for line in list_stdout.lines() {
        let name = line.split_whitespace().next().unwrap_or("");
        if name.ends_with(&suffix) && !names.iter().any(|item| item == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// 确认 rustup 工具链存在；缺失则安装（含 rustfmt/clippy，门禁依赖）。
///
/// 刻意不传 `--no-self-update`：安装被中断会留下没有 update-hash 的半装工具链，之后每次
/// `rustc` 都重复 syncing（ADR-073 尖峰期踩过），同 Python `ensure_rustup_toolchain`。
fn ensure_rustup_toolchain(toolchain: &str) -> Result<String, String> {
    let list = child::run(
        Path::new("rustup"),
        &["toolchain".to_string(), "list".to_string()],
        TIMEOUT,
    );
    if list.spawn_error.is_some() {
        return Err(format!(
            "未找到 rustup：gnullvm 工具链需由 rustup 安装（ADR-073）：{}",
            describe_outcome(&list)
        ));
    }
    if list.code != Some(0) {
        return Err(format!(
            "rustup toolchain list 失败：{}",
            describe_outcome(&list)
        ));
    }
    if list.stdout.contains(toolchain) {
        println!("复用已有 rustup 工具链 {toolchain}");
        return Ok(toolchain.to_string());
    }
    // 镜像可能缺少按补丁号命名的 gnullvm 宿主通道（本机 TUNA 镜像对
    // `1.101.0-x86_64-pc-windows-gnullvm` 返回 404），但已安装同宿主的
    // `stable-x86_64-pc-windows-gnullvm` 且 rustc 版本一致时无需重复安装；
    // 版本或以其他形式不满足时仍走标准安装路径，不放宽工具链校验（ADR-073／141）。
    if let Some((version, host)) = parse_version_and_host(toolchain) {
        for candidate in installed_names_with_host(&list.stdout, host) {
            let probe = child::run(
                Path::new("rustc"),
                &[format!("+{candidate}"), "-vV".to_string()],
                TIMEOUT,
            );
            if probe.code == Some(0)
                && probe
                    .stdout
                    .lines()
                    .any(|line| line.trim() == format!("release: {version}"))
            {
                println!("复用已有等价 rustup 工具链 {candidate}（rustc {version}，宿主 {host}）");
                return Ok(candidate);
            }
        }
    }
    println!("安装 rustup 工具链 {toolchain}");
    let args: [String; 9] = [
        "toolchain".to_string(),
        "install".to_string(),
        toolchain.to_string(),
        "--profile".to_string(),
        "minimal".to_string(),
        "--component".to_string(),
        "rustfmt".to_string(),
        "--component".to_string(),
        "clippy".to_string(),
    ];
    let install = child::run(Path::new("rustup"), &args, TIMEOUT);
    if install.spawn_error.is_some() || install.code != Some(0) {
        return Err(format!(
            "rustup 安装 {toolchain} 失败：{}",
            describe_outcome(&install)
        ));
    }
    Ok(toolchain.to_string())
}

/// 为目标三元组补装 std（ARM64 交叉用：宿主机 msvc，目标是 gnullvm，ADR-074）。
fn ensure_target(toolchain: &str, target: Option<&str>) -> Result<(), String> {
    let Some(target) = target else {
        return Ok(());
    };
    let add = child::run(
        Path::new("rustup"),
        &[
            "target".to_string(),
            "add".to_string(),
            target.to_string(),
            "--toolchain".to_string(),
            toolchain.to_string(),
        ],
        TIMEOUT,
    );
    if add.spawn_error.is_some() || add.code != Some(0) {
        return Err(format!(
            "rustup target add {target}（工具链 {toolchain}）失败：{}",
            describe_outcome(&add)
        ));
    }
    println!("目标 std 就位：{target}（工具链 {toolchain}）");
    Ok(())
}

/// 把值写入 Actions 的环境文件；不在 Actions 中（环境变量缺失）时返回 false（同 Python）。
/// 以 LF 追加，不引入 CRLF。
fn append_env_file(name: &str, value: &str) -> bool {
    let Some(path) = std::env::var_os(name) else {
        return false;
    };
    if path.is_empty() {
        return false;
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return false;
    };
    if file.write_all(value.as_bytes()).is_err() {
        return false;
    }
    if file.write_all(b"\n").is_err() {
        return false;
    }
    true
}

/// 串联下载→解包→rustup→环境写入；成功返回 0，内部失败以 `Err(消息)` 呈现（gate 转为退出码 1）。
fn do_install(cache: &Path, options: &Options) -> Result<i32, String> {
    let profile = host_profile();
    let archive = ensure_archive(cache, profile, options.mirror.as_deref())?;
    let bin_dir = install_toolchain_dir(cache, profile, &archive)?;
    let effective_toolchain = ensure_rustup_toolchain(&options.toolchain)?;
    ensure_target(&effective_toolchain, options.target.as_deref())?;
    println!("llvm-mingw bin: {}", bin_dir.display());
    println!("rustup 工具链: {effective_toolchain}");
    if let Some(target) = &options.target {
        println!("std 目标: {target}");
    }
    if options.print_env {
        print!("{}", render_print_env(&bin_dir, &effective_toolchain));
        return Ok(0);
    }
    let wrote_path = append_env_file("GITHUB_PATH", &bin_dir.to_string_lossy());
    let wrote_env = append_env_file(
        "GITHUB_ENV",
        &format!("RUSTUP_TOOLCHAIN={effective_toolchain}"),
    );
    if !(wrote_path && wrote_env) {
        println!();
        println!(
            "不在 GitHub Actions 中：本进程无法修改父 shell 环境，请用 --print-env 取导出命令。"
        );
    }
    Ok(0)
}

/// 打印 `FAIL:` 前缀并返回退出码 1（对齐 Python `fail`）。
fn fail(message: &str) -> i32 {
    println!("FAIL: {message}");
    1
}

/// 纯逻辑自检（§4.1）：不下载、不解包，跑安全闸／host 白名单／rustup 名白名单／参数解析的
/// 正负样本，以及 `--print-env` 渲染形态。全部通过返回 0，任一失败返回 1（内部失败）。
fn run_selftest() -> i32 {
    let mut failures = 0_usize;

    // 成员名安全闸：负样本应被拒，正样本应放行。
    let reject_samples = ["../x", "/abs", "C:\\x", "a\\b", "..\\evil", "foo/../../bar"];
    for sample in reject_samples {
        if reject_unsafe_member(sample).is_ok() {
            println!("SELFTEST FAIL：不安全成员未被拒：{sample}");
            failures += 1;
        }
    }
    let accept_samples = [
        "a/b",
        "llvm-mingw-20261215-ucrt-x86_64/bin/x86_64-w64-mingw32-clang.exe",
        "llvm-mingw-20261215-ucrt-x86_64/bin/x86_64-w64-mingw32-clang++.exe",
        "llvm-mingw-20261215-ucrt-aarch64/bin/aarch64-w64-mingw32-clang.exe",
        "llvm-mingw-20261215-ucrt-x86_64/",
    ];
    for sample in accept_samples {
        if let Err(err) = reject_unsafe_member(sample) {
            println!("SELFTEST FAIL：合法成员被拒：{sample}（{err}）");
            failures += 1;
        }
    }

    // host 白名单：https 受信 host 放行，http／非受信 host 拒绝。
    let host_ok = [
        "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/x.zip",
        "https://objects.githubusercontent.com/x",
        "https://ghfast.top/https://github.com/x",
    ];
    for url in host_ok {
        if let Err(err) = check_host_allowed(url) {
            println!("SELFTEST FAIL：受信 URL 被拒：{url}（{err}）");
            failures += 1;
        }
    }
    let host_bad = [
        "http://github.com/x",
        "https://evil.example/x",
        "ftp://github.com/x",
        "x",
    ];
    for url in host_bad {
        if check_host_allowed(url).is_ok() {
            println!("SELFTEST FAIL：非受信 URL 未被拒：{url}");
            failures += 1;
        }
    }

    // rustup 名白名单：拒绝前导 `-` 与分隔符，放行合法名。
    let name_ok = [
        X86_64_PROFILE.toolchain,
        "stable",
        AARCH64_PROFILE.toolchain,
    ];
    for name in name_ok {
        if !is_valid_rustup_name(name) {
            println!("SELFTEST FAIL：合法工具链名被拒：{name}");
            failures += 1;
        }
    }
    let name_bad = [
        "",
        "-bad",
        ".bad",
        "bad name",
        "bad/name",
        "bad\\name",
        "a:b",
    ];
    for name in name_bad {
        if is_valid_rustup_name(name) {
            println!("SELFTEST FAIL：非法工具链名未被拒：{name}");
            failures += 1;
        }
    }

    // 参数解析：缺值应报错；--print-env／--selftest／--rustup-toolchain 应被识别。
    if parse_args(&["--rustup-toolchain".to_string()]).is_ok() {
        println!("SELFTEST FAIL：--rustup-toolchain 缺值未报错");
        failures += 1;
    }
    match parse_args(&[
        "--print-env".to_string(),
        "--selftest".to_string(),
        "--rustup-toolchain".to_string(),
        "1.101.0-aarch64-pc-windows-gnullvm".to_string(),
    ]) {
        Ok(parsed) if parsed.print_env && parsed.selftest => {}
        Ok(_) => {
            println!("SELFTEST FAIL：--print-env／--selftest 未被识别");
            failures += 1;
        }
        Err(err) => {
            println!("SELFTEST FAIL：合法参数被拒：{err}");
            failures += 1;
        }
    }
    if parse_args(&["--bogus".to_string()]).is_ok() {
        println!("SELFTEST FAIL：未知参数未被拒");
        failures += 1;
    }

    // --print-env 渲染：四行形态（占位 bin_dir／toolchain），与 Python 逐字一致。
    let rendered = render_print_env(
        Path::new(r"C:\cache\llvm-mingw-20261215-ucrt-x86_64\bin"),
        X86_64_PROFILE.toolchain,
    );
    let expected = format!(
        "\n# 复制到当前 shell（PowerShell）：\n\
         $env:Path = \"C:\\cache\\llvm-mingw-20261215-ucrt-x86_64\\bin;$env:Path\"\n\
         $env:RUSTUP_TOOLCHAIN = \"{}\"\n",
        X86_64_PROFILE.toolchain
    );
    if rendered != expected {
        println!("SELFTEST FAIL：--print-env 渲染与预期不符");
        failures += 1;
    }

    if failures == 0 {
        println!("SELFTEST PASS：安全闸／白名单／参数解析全部通过");
        0
    } else {
        fail(&format!("自检 {failures} 项失败"))
    }
}

/// 子命令入口（`whcode-xtask setup-windows-llvm`）。参数错误以 `Err` 呈现（顶层退出码 2），
/// 内部失败落退出码 1（对齐 Python），`--selftest` 通过落 0。
///
/// # Errors
///
/// 用法错误（未知参数、缺少取值）返回错误文本，由 `whcode-xtask` 顶层以退出码 2 处理。
pub(crate) fn gate_setup_windows_llvm(root: &Path, args: &[String]) -> Result<i32, String> {
    let options = parse_args(args)?;
    if options.selftest {
        return Ok(run_selftest());
    }
    if std::env::consts::OS != "windows" {
        return Ok(fail(&format!(
            "本工具只为 Windows 平台准备工具链，当前为 {}（ADR-013）",
            std::env::consts::OS
        )));
    }
    if !is_valid_rustup_name(&options.toolchain) {
        return Ok(fail(&format!(
            "--rustup-toolchain 含非法字符：{}",
            options.toolchain
        )));
    }
    if let Some(target) = &options.target
        && !is_valid_rustup_name(target)
    {
        return Ok(fail(&format!("--rustup-target 含非法字符：{target}")));
    }
    let cache = resolve_cache_dir(root, options.cache_dir.as_deref());
    match do_install(&cache, &options) {
        Ok(code) => Ok(code),
        Err(message) => Ok(fail(&message)),
    }
}
