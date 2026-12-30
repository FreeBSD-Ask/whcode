//! `fetch-duckdb` 子命令实现（任务书 v3.1 TB-02／FR-853）：不链接 DuckDB。
//!
//! 职责：下载并校验 DuckDB 预编译载荷与 FTS 扩展、安全解包到
//! `vendor/duckdb/<版本>/<载荷三元组>/`、写 `PROVENANCE.txt`。该逻辑必须在链接
//! `libduckdb` 之前可独立构建，因此不依赖 workspace 内任何 crate，也不依赖 DuckDB。
//!
//! 用法（两条入口共用同一实现）：
//!   cargo run -p whcode-dev -- fetch-duckdb [--check] [--target <三元组>]
//!   cargo run -p whcode-dev --bin whcode-xtask -- fetch-duckdb [--check] [--target <三元组>]
//!
//! 安全约束：只接受 HTTPS；下载有字节上限；归档成员拒绝绝对路径、`..`、反斜杠与盘符；
//! 只解包普通文件；哈希与字节数不匹配即中止，不写半成品。

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

use crate::build_info::DUCKDB_VERSION;
use crate::util;

const RELEASE_URL: &str = "https://github.com/duckdb/duckdb/releases/download/v{version}/{archive}";
const FTS_BASE_URL: &str = "https://extensions.duckdb.org";
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FTS_DECOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;

struct Package {
    archive: &'static str,
    sha256: &'static str,
    size: u64,
}

struct FtsExtension {
    platform: &'static str,
    sha256: &'static str,
    size: u64,
}

const PACKAGES: &[(&str, Package)] = &[
    (
        "x86_64-pc-windows-msvc",
        Package {
            archive: "duckdb-shared-libs-windows-amd64.tar.gz",
            sha256: "d51f23831423b82418ee1d5bae324484f9fbe4a2c2424fa5b6be3392453c62ce",
            size: 20_136_584,
        },
    ),
    (
        "aarch64-pc-windows-msvc",
        Package {
            archive: "duckdb-shared-libs-windows-arm64.tar.gz",
            sha256: "8b5a2b23f78f96bcf8b22204629f02f6b49e08383717338c6b5f951874d1f09e",
            size: 18_730_993,
        },
    ),
];

const FTS_EXTENSIONS: &[(&str, FtsExtension)] = &[
    (
        "x86_64-pc-windows-msvc",
        FtsExtension {
            platform: "windows_amd64",
            sha256: "b25483393c06b6b3f32f9749c1006ee162d7f37d58ab8ee82a772df7b614ede5",
            size: 14_929_373,
        },
    ),
    (
        "aarch64-pc-windows-msvc",
        FtsExtension {
            platform: "windows_arm64",
            sha256: "1eb7c689b9eccc8ecdbaca8a250bb738629d304852e0a1946e77da760d316373",
            size: 13_992_691,
        },
    ),
];

const REQUIRED_MEMBERS: &[&str] = &["duckdb.h", "duckdb.dll", "duckdb.lib"];
const PROVENANCE_MEMBERS: &[&str] = &[
    "duckdb.dll",
    "duckdb.lib",
    "duckdb.h",
    "duckdb_v2.h",
    "duckdb_extension.h",
    "duckdb_extension_v2.h",
    "duckdb_static_extension.h",
];

fn repo_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "无法定位仓库根（CARGO_MANIFEST_DIR 层级不足）".to_string())
}

fn validate_target(target: &str) -> Result<(), String> {
    let valid = !target.is_empty()
        && !target.contains("..")
        && !target.contains('/')
        && !target.contains('\\')
        && !target.contains(':')
        && target
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "非法目标三元组（只允许字母、数字、-、_）：{target}"
        ))
    }
}

fn payload_target(requested: Option<&str>) -> Result<String, String> {
    let target = match requested {
        Some(value) if !value.is_empty() => value.to_string(),
        Some(_) => return Err("--target 不得为空".to_string()),
        None => host_target()?,
    };
    let target = match target.as_str() {
        "x86_64-pc-windows-gnullvm" => "x86_64-pc-windows-msvc".to_string(),
        "aarch64-pc-windows-gnullvm" => "aarch64-pc-windows-msvc".to_string(),
        other => other.to_string(),
    };
    validate_target(&target)?;
    Ok(target)
}

fn host_target() -> Result<String, String> {
    if std::env::consts::OS != "windows" {
        return Err(
            "当前主机不是 Windows；Windows 之外的平台无官方预编译包，请用系统 pkg/ports 或源码构建"
                .to_string(),
        );
    }
    match std::env::consts::ARCH {
        "x86_64" => Ok("x86_64-pc-windows-msvc".to_string()),
        "aarch64" => Ok("aarch64-pc-windows-msvc".to_string()),
        other => Err(format!("未登记的 Windows 架构：{other}")),
    }
}

fn package(target: &str) -> Result<&'static Package, String> {
    PACKAGES
        .iter()
        .find(|(name, _)| *name == target)
        .map(|(_, package)| package)
        .ok_or_else(|| {
            format!(
                "未登记预编译来源的目标 {target}；已登记：{}",
                PACKAGES
                    .iter()
                    .map(|(name, _)| *name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

fn fts_extension(target: &str) -> Option<&'static FtsExtension> {
    FTS_EXTENSIONS
        .iter()
        .find(|(name, _)| *name == target)
        .map(|(_, extension)| extension)
}

fn vendor_dir(root: &Path, target: &str) -> std::path::PathBuf {
    root.join("vendor")
        .join("duckdb")
        .join(DUCKDB_VERSION)
        .join(target)
}

fn cache_dir(root: &Path) -> std::path::PathBuf {
    root.join("vendor").join("duckdb").join(".cache")
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("打开 {} 失败：{error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} 超过 {limit} 字节上限", path.display()));
    }
    Ok(bytes)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    println!("下载 {url}");
    // 传输交给系统 curl（Windows 10+ 自带；BSD 与 CI 亦有）。工具本身仍是 Rust：校验、
    // 安全解包与 PROVENANCE 不依赖外部程序。这样避免在 ARM64 runner 上编译 ring 的 C 代码。
    // `--max-filesize` 让 curl 在超限时中止，而不是先把整个响应读进内存再检查。
    let max_size = MAX_ARCHIVE_BYTES.to_string();
    let output = std::process::Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-time",
            "600",
            "--max-filesize",
            max_size.as_str(),
            "--url",
            url,
        ])
        .output()
        .map_err(|error| {
            format!("需要系统 curl 才能下载 DuckDB 载荷（Windows 10+ 自带）：{error}")
        })?;
    if !output.status.success() {
        return Err(format!(
            "curl 下载失败 {url}：退出码 {:?}；stderr：{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(format!("{url} 超过 {MAX_ARCHIVE_BYTES} 字节上限"));
    }
    Ok(output.stdout)
}

fn verify(bytes: &[u8], expected_sha: &str, expected_size: u64, label: &str) -> Result<(), String> {
    let actual_sha = util::sha256_hex(bytes);
    let actual_size = bytes.len() as u64;
    if actual_sha != expected_sha || actual_size != expected_size {
        return Err(format!(
            "{label} 校验失败：期望 SHA256 {expected_sha} / {expected_size} 字节，实际 {actual_sha} / {actual_size} 字节；已中止，未解包"
        ));
    }
    Ok(())
}

fn cached_bytes(
    root: &Path,
    archive: &str,
    url: &str,
    expected_sha: &str,
    expected_size: u64,
) -> Result<Vec<u8>, String> {
    let cache = cache_dir(root).join(archive);
    if cache.is_file() {
        let bytes = read_bounded(&cache, MAX_ARCHIVE_BYTES)?;
        if verify(&bytes, expected_sha, expected_size, archive).is_ok() {
            println!("复用已校验缓存 {}", cache.display());
            return Ok(bytes);
        }
        println!("缓存 {} 校验不匹配，重新下载", cache.display());
    }
    let bytes = download(url)?;
    verify(&bytes, expected_sha, expected_size, archive)?;
    let parent = cache
        .parent()
        .ok_or_else(|| format!("缓存路径无父目录：{}", cache.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("创建缓存目录 {} 失败：{error}", parent.display()))?;
    let tmp = cache.with_extension("part");
    fs::write(&tmp, &bytes).map_err(|error| format!("写缓存 {} 失败：{error}", tmp.display()))?;
    // Windows 的 rename 不覆盖已存在目标；校验失败后重下时必须先移除旧缓存。
    if cache.exists() {
        fs::remove_file(&cache)
            .map_err(|error| format!("移除旧缓存 {} 失败：{error}", cache.display()))?;
    }
    fs::rename(&tmp, &cache)
        .map_err(|error| format!("替换缓存 {} 失败：{error}", cache.display()))?;
    println!(
        "SHA256 校验通过：{}（{} 字节）",
        expected_sha, expected_size
    );
    Ok(bytes)
}

fn reject_unsafe_member(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        return Err(format!("拒绝绝对路径成员：{}", path.display()));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(format!("拒绝路径穿越成员：{}", path.display()));
        }
    }
    let raw = path.to_string_lossy();
    if raw.contains('\\') || raw.contains(':') {
        return Err(format!("拒绝含反斜杠或盘符的成员：{raw}"));
    }
    Ok(())
}

fn extract_tar_gz(bytes: &[u8], dest: &Path) -> Result<Vec<(String, u64)>, String> {
    let decoder = GzDecoder::new(Cursor::new(bytes));
    let mut archive = tar::Archive::new(decoder);
    let mut members = Vec::new();
    let entries = archive
        .entries()
        .map_err(|error| format!("读取归档条目失败：{error}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|error| format!("读取归档条目失败：{error}"))?;
        let path = entry
            .path()
            .map_err(|error| format!("读取成员路径失败：{error}"))?
            .into_owned();
        reject_unsafe_member(&path)?;
        if !entry.header().entry_type().is_file() {
            println!("跳过非普通文件成员：{}", path.display());
            continue;
        }
        let size = entry.size();
        let target = dest.join(&path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("创建目录 {} 失败：{error}", parent.display()))?;
        }
        entry
            .unpack(&target)
            .map_err(|error| format!("解包 {} 失败：{error}", target.display()))?;
        members.push((path.to_string_lossy().into_owned(), size));
    }
    Ok(members)
}

fn write_provenance(
    dest: &Path,
    archive: &str,
    url: &str,
    expected_sha: &str,
    size: u64,
    target: &str,
    members: &[(String, u64)],
) -> Result<(), String> {
    let mut text = String::new();
    text.push_str("来源（官方发布物，MIT 许可）\n");
    text.push_str(&format!("  版本: DuckDB {DUCKDB_VERSION}\n"));
    text.push_str(&format!("  归档: {archive}\n"));
    text.push_str(&format!("  URL : {url}\n"));
    text.push_str(&format!("  SHA256: {expected_sha}\n"));
    text.push_str(&format!("  字节数: {size}\n"));
    text.push_str(&format!("  目标三元组: {target}\n"));
    text.push_str("\n归档成员（名称: 解包后字节数）\n");
    for name in PROVENANCE_MEMBERS {
        let found = members
            .iter()
            .find(|(member, _)| member == name)
            .map(|(_, bytes)| bytes.to_string())
            .unwrap_or_else(|| "缺失".to_string());
        text.push_str(&format!("  {name}: {found}\n"));
    }
    text.push_str("\n由 crates/whcode-dev 生成；本目录不入库。\n");
    fs::write(dest.join("PROVENANCE.txt"), text)
        .map_err(|error| format!("写 PROVENANCE.txt 失败：{error}"))
}

fn verify_extracted(root: &Path, target: &str) -> Result<(), String> {
    let dest = vendor_dir(root, target);
    if !dest.is_dir() {
        return Err(format!(
            "未找到 {}：请先执行 cargo run -p whcode-dev -- fetch-duckdb --target {target}",
            dest.display()
        ));
    }
    for member in ["duckdb.h", "duckdb.dll"] {
        if !dest.join(member).is_file() {
            return Err(format!("{} 缺少必需文件 {member}", dest.display()));
        }
    }
    println!("已解包目录可用：{}", dest.display());
    Ok(())
}

fn fetch_fts(root: &Path, target: &str, dest: &Path) -> Result<(), String> {
    let Some(extension) = fts_extension(target) else {
        eprintln!(
            "fts 扩展未登记平台 {target}；检索将回退到子串路径（ADR-099 决策 4），不阻断构建。"
        );
        return Ok(());
    };
    let url = format!(
        "{FTS_BASE_URL}/v{DUCKDB_VERSION}/{}/fts.duckdb_extension.gz",
        extension.platform
    );
    let cache_name = format!(
        "fts-{}-{DUCKDB_VERSION}.duckdb_extension.gz",
        extension.platform
    );
    let compressed = cached_bytes(root, &cache_name, &url, extension.sha256, extension.size)?;
    let decoder = GzDecoder::new(Cursor::new(&compressed));
    let mut decompressed = Vec::new();
    decoder
        .take(MAX_FTS_DECOMPRESSED_BYTES + 1)
        .read_to_end(&mut decompressed)
        .map_err(|error| format!("解压 fts 扩展失败：{error}"))?;
    if decompressed.len() as u64 > MAX_FTS_DECOMPRESSED_BYTES {
        return Err(format!(
            "fts 扩展解压后超过 {MAX_FTS_DECOMPRESSED_BYTES} 字节上限"
        ));
    }
    let out = dest.join("fts.duckdb_extension");
    fs::write(&out, &decompressed)
        .map_err(|error| format!("写 fts 扩展 {} 失败：{error}", out.display()))?;
    println!(
        "fts 扩展已就位：{}（{} 字节）",
        out.display(),
        decompressed.len()
    );
    Ok(())
}

fn fetch_target(root: &Path, target: &str, check: bool) -> Result<(), String> {
    validate_target(target)?;
    if check {
        return verify_extracted(root, target);
    }
    let package = package(target)?;
    let url = RELEASE_URL
        .replace("{version}", DUCKDB_VERSION)
        .replace("{archive}", package.archive);
    let bytes = cached_bytes(root, package.archive, &url, package.sha256, package.size)?;

    let dest = vendor_dir(root, target);
    if dest.exists() {
        fs::remove_dir_all(&dest)
            .map_err(|error| format!("清理旧目录 {} 失败：{error}", dest.display()))?;
    }
    fs::create_dir_all(&dest)
        .map_err(|error| format!("创建目录 {} 失败：{error}", dest.display()))?;
    let members = extract_tar_gz(&bytes, &dest)?;
    println!("解包到 {}（{} 个成员）", dest.display(), members.len());

    for required in REQUIRED_MEMBERS {
        if !members.iter().any(|(name, _)| name == required) {
            return Err(format!("归档缺少必需成员 {required}"));
        }
    }
    verify_extracted(root, target)?;
    write_provenance(
        &dest,
        package.archive,
        &url,
        package.sha256,
        package.size,
        target,
        &members,
    )?;
    fetch_fts(root, target, &dest)?;
    Ok(())
}

fn usage() {
    println!(
        "用法：cargo run -p whcode-dev -- fetch-duckdb [--check] [--target <三元组>]\n\
         \n\
         三元组：x86_64-pc-windows-msvc、aarch64-pc-windows-msvc；gnullvm 会映射到官方 MSVC 载荷。\n\
         --check 只校验已解包目录，不下载。"
    );
}

/// `whcode-dev` 入口：解析顶层命令（空参数或 `--help` 打印用法并成功返回）。
///
/// # Errors
///
/// 未知子命令或抓取失败时返回错误文本，由上层打印到 stderr 并按旧约定以退出码 1 结束。
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        usage();
        return Ok(());
    };
    if command == "--help" || command == "-h" {
        usage();
        return Ok(());
    }
    if command != "fetch-duckdb" {
        return Err(format!("未知子命令 {command}；仅支持 fetch-duckdb"));
    }
    run_fetch_cli(&args[1..])
}

/// `fetch-duckdb` 子命令体（`whcode-dev` 与 `whcode-xtask fetch-duckdb` 共用）。
///
/// # Errors
///
/// 参数错误、目标不支持、下载或校验失败时返回错误文本。
pub fn run_fetch_cli(args: &[String]) -> Result<(), String> {
    let mut target_arg: Option<String> = None;
    let mut check = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--check" => check = true,
            "--target" => {
                index += 1;
                let value = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| "--target 缺少值".to_string())?;
                target_arg = Some(value);
            }
            other => return Err(format!("未知参数 {other}")),
        }
        index += 1;
    }
    let target = payload_target(target_arg.as_deref())?;
    let root = repo_root()?;
    if !PACKAGES.iter().any(|(name, _)| *name == target) {
        return Err(format!(
            "{target} 无官方预编译包：请改用系统包（pkg/ports）或以 bundled-cmake 源码构建，并在 docs/adr/ADR-DB-BUILD.md 记录结论"
        ));
    }
    fetch_target(&root, &target, check)
}
