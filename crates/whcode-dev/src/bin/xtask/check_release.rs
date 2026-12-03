//! `check-release` 门禁：发布包 tag／版本／SHA256 校验（ADR-039 修订／ADR-043／ADR-083，T183）。
//!
//! 等价目标：`.github/scripts/check-release.py`（迁移批次 B2，T457／FR-828）。构建、打包、
//! 上传、发布是不同进程，任何一步都可能让“文件名里的版本”“tag 版本”“实际字节”三者脱钩；
//! 上传前用一次独立复算把三者对齐（FR：发布资产四方一致）。
//!
//! 与 Python 版的实现差异（判定语义不弱化，均为确定性字节判定、不联网）：
//! - 归档有效性由本地字节判定而非 `zipfile`／`tarfile`：zip 扫描末尾 EOCD 记录
//!   （与 `zipfile.is_zipfile` 的 `_EndRecData` 同口径），tar 按 gzip 魔数解压后读首个
//!   tar 头，未压缩路径按 POSIX 头校验和判定（与 `tarfile.is_tarfile` 同口径）；
//!   空 tar（首块全零）视为有效，`tar::Archive` 读不到条目同样视为有效；
//!   `tag` 模式的归档问题按 Python 版重复包名前缀一次（保留原输出形态，见 `tag_mode` 注释）；
//! - `--record` 路径限制在 cwd 内（原 `_safe_path`，SonarCloud S8707），改用路径分量比较，
//!   不做字符串前缀拼接；越界在 Python 版以 `SystemExit`（退出码 1）终止，Rust 版按
//!   `whcode-xtask` 的既有约定以退出码 2 ＋ stderr 提示表达同类失败（CI 只判定零／非零）；
//! - 不新增 crate 依赖（`sha2`／`flate2`／`tar` 已在 `whcode-dev`）。
//!
//! 用法：
//!   whcode-xtask check-release --dir target/dist --write
//!   whcode-xtask check-release --dir dist --tag v0.1.0
//!   whcode-xtask check-release --dir dist --tag v0.1.0 --arch amd64 \
//!       --record artifacts/install-verify-windows-amd64.txt

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use tar::Archive;

const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const EOCD_SIGNATURE: [u8; 4] = *b"PK\x05\x06";
const EOCD_SIZE: usize = 22;
const SCAN_WINDOW: usize = 65_536 + EOCD_SIZE;

struct Package {
    name: String,
    version: String,
    /// 平台键：windows-amd64／windows-arm64／freebsd-amd64。
    platform: String,
}

/// 包名解析：Windows zip（ADR-043）与 FreeBSD tar.gz（ADR-083）两种形态。
fn parse_package_name(name: &str) -> Option<Package> {
    for (suffix, platform) in [
        ("-windows-amd64.zip", "windows-amd64"),
        ("-windows-arm64.zip", "windows-arm64"),
        ("-freebsd-amd64.tar.gz", "freebsd-amd64"),
    ] {
        if let Some(version) = name.strip_prefix("whcode-")?.strip_suffix(suffix)
            // 与 Python 正则的 `(.+)` 一致：版本号至少一位。
            && !version.is_empty()
        {
            return Some(Package {
                name: name.to_string(),
                version: version.to_string(),
                platform: platform.to_string(),
            });
        }
    }
    None
}

/// tag 前缀 `v` 只用于人类可读；版本比对一律用去前缀后的字符串。
fn tag_version_matches(tag: &str, version: &str) -> bool {
    let stripped = tag.strip_prefix('v').unwrap_or(tag);
    stripped == version || stripped.starts_with(&format!("{version}-"))
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|err| format!("{}：{err}", path.display()))?;
    let mut hasher = Sha256::new();
    // 堆缓冲：1 MiB 的栈数组会在 Windows 主线程溢出栈（真实发布包复现）。
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| format!("{}：{err}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// 在目录中定位发布包；`arch` 取 windows 架构（amd64／arm64）或 freebsd-amd64 时只筛该平台，
/// None 时取全部平台并断言每平台唯一。
fn find_packages(directory: &Path, arch: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let scope = match arch {
        Some("amd64") => "windows-amd64",
        Some("arm64") => "windows-arm64",
        Some("freebsd-amd64") => "freebsd-amd64",
        _ => "windows-<amd64|arm64>／freebsd-amd64",
    };
    if !directory.is_dir() {
        return Err(format!(
            "{} 不存在（打包产物目录缺失）",
            directory.display()
        ));
    }
    let mut named: Vec<(String, PathBuf)> = Vec::new();
    for entry in
        std::fs::read_dir(directory).map_err(|err| format!("{}：{err}", directory.display()))?
    {
        let entry = entry.map_err(|err| format!("{}：{err}", directory.display()))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(package) = parse_package_name(&name) else {
            continue;
        };
        match arch {
            Some(value @ ("amd64" | "arm64")) if package.platform != format!("windows-{value}") => {
                continue;
            }
            Some("freebsd-amd64") if package.platform != "freebsd-amd64" => continue,
            _ => {}
        }
        named.push((name, path));
    }
    named.sort_by(|left, right| left.0.cmp(&right.0));
    if named.is_empty() {
        return Err(format!(
            "{} 下未找到 whcode-*-{scope} 发布包（打包是否已执行？）",
            directory.display()
        ));
    }
    if arch.is_none() {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for (name, _) in &named {
            let platform = parse_package_name(name)
                .expect("条目已按发布包名解析过")
                .platform;
            *counts.entry(platform).or_insert(0) += 1;
        }
        let duplicates: Vec<String> = counts
            .iter()
            .filter(|(_, count)| **count > 1)
            .map(|(platform, _)| platform.clone())
            .collect();
        if !duplicates.is_empty() {
            let names: Vec<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
            return Err(format!(
                "{} 下同一平台存在多个发布包，必须唯一：{}（重复平台：{}）",
                directory.display(),
                names.join("、"),
                duplicates.join("、")
            ));
        }
    }
    Ok(named.into_iter().map(|(_, path)| path).collect())
}

fn checksum_path(package_path: &Path) -> PathBuf {
    let mut name = package_path
        .file_name()
        .expect("发布包路径必含文件名")
        .to_string_lossy()
        .into_owned();
    name.push_str(".sha256");
    package_path.with_file_name(name)
}

/// 发布包必须非空且是有效归档：0 字节与损坏文件都不得冒充发布产物。
fn validate_archive(package_path: &Path) -> Vec<String> {
    let name = package_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let metadata = match package_path.metadata() {
        Ok(metadata) => metadata,
        Err(err) => return vec![format!("{name}：无法读取包文件（{err}）")],
    };
    if metadata.len() == 0 {
        return vec![format!("{name}：发布包为空（0 字节），拒绝作为发布产物")];
    }
    let valid = if name.ends_with(".zip") {
        is_zip(package_path)
    } else {
        is_tar(package_path)
    };
    if valid {
        Vec::new()
    } else if name.ends_with(".zip") {
        // 文案保持 Python 版原样（含其提及的 `zipfile.is_zipfile`），迁移批次要求逐字节等价。
        vec![format!(
            "{name}：发布包 zip 不是有效归档（zipfile.is_zipfile 为假）"
        )]
    } else {
        vec![format!(
            "{name}：发布包不是有效 tar 归档（tarfile.is_tarfile 为假）"
        )]
    }
}

/// zip 有效性：与 `zipfile.is_zipfile` 同口径——末尾存在 EOCD 记录，且其声明的注释长度
/// 恰好到达文件末尾（从末尾反向扫描，取最后一个候选）。
fn is_zip(path: &Path) -> bool {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let length = match file.metadata() {
        Ok(metadata) => metadata.len(),
        Err(_) => return false,
    };
    if length < EOCD_SIZE as u64 {
        return false;
    }
    let window_size = std::cmp::min(length, SCAN_WINDOW as u64) as usize;
    let mut window = vec![0u8; window_size];
    let start = match length.checked_sub(window_size as u64) {
        Some(start) => start as i64,
        None => return false,
    };
    if file.seek(SeekFrom::Start(start as u64)).is_err() {
        return false;
    }
    if file.read_exact(&mut window).is_err() {
        return false;
    }
    for index in (0..=window.len() - EOCD_SIZE).rev() {
        if window[index..index + EOCD_SIZE].starts_with(&EOCD_SIGNATURE) {
            let comment =
                u16::from_le_bytes([window[index + EOCD_SIZE - 2], window[index + EOCD_SIZE - 1]])
                    as usize;
            return index + EOCD_SIZE + comment == window.len();
        }
    }
    false
}

/// tar 有效性：gzip 魔数开头时解压后读首个 tar 头；否则按 POSIX 头校验和判定。
/// 与 `tarfile.is_tarfile` 一致，空归档（读不到条目）视为有效。
fn is_tar(path: &Path) -> bool {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut magic = [0u8; 2];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    if magic == GZIP_MAGIC {
        let Ok(file) = File::open(path) else {
            return false;
        };
        let mut decoder = GzDecoder::new(file);
        let mut archive = Archive::new(&mut decoder);
        return match archive.entries() {
            Ok(entries) => match entries.into_iter().next() {
                None => true,
                Some(entry) => entry.is_ok(),
            },
            Err(_) => false,
        };
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 512];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    if header.iter().all(|byte| *byte == 0) {
        return true;
    }
    tar_header_checksum_ok(&header)
}

/// POSIX ustar 头校验和：校验和字段按空格计，与有符号／无符号求和任一相等即通过。
fn tar_header_checksum_ok(header: &[u8; 512]) -> bool {
    let stored = match std::str::from_utf8(&header[148..156]) {
        Ok(text) => text.trim_matches(|character| character == ' ' || character == '\0'),
        Err(_) => return false,
    };
    let Ok(stored) = u64::from_str_radix(stored, 8) else {
        return false;
    };
    let mut unsigned = 0u64;
    let mut signed = 0i64;
    for (index, byte) in header.iter().enumerate() {
        if (148..156).contains(&index) {
            continue;
        }
        unsigned += u64::from(*byte);
        signed += (*byte as i8) as i64;
    }
    let signed_matches = i64::try_from(stored).is_ok_and(|value| signed == value);
    unsigned == stored || signed_matches
}

/// 安装验证记录首部行（package-windows.py／package-freebsd.sh 的 write_record() 决定此格式）。
struct RecordLine {
    name: String,
    bytes: u64,
    digest: String,
}

fn parse_record_line(line: &str) -> Option<RecordLine> {
    let rest = line.strip_prefix("package")?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let open = rest.find('（')?;
    if !rest.ends_with('）') {
        return None;
    }
    let name = rest[..open].trim();
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return None;
    }
    let inner = &rest[open + '（'.len_utf8()..rest.len() - '）'.len_utf8()];
    let digits = inner
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let bytes = inner[..digits].parse::<u64>().ok()?;
    let inner = inner[digits..].trim_start().strip_prefix("字节，sha256=")?;
    if inner.len() != 64 || !inner.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(RecordLine {
        name: name.to_string(),
        bytes,
        digest: inner.to_string(),
    })
}

fn record_problems(record_path: &Path, package_path: &Path, digest: &str) -> Vec<String> {
    let record_name = record_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if !record_path.is_file() {
        return vec![format!(
            "缺少安装验证记录 {record_name}（--record 指定的文件不存在）"
        )];
    }
    let text = match std::fs::read_to_string(record_path) {
        Ok(text) => text,
        Err(err) => return vec![format!("无法读取安装验证记录 {record_name}：{err}")],
    };
    let line = text
        .lines()
        .map(str::trim)
        .find(|item| item.starts_with("package ="));
    let Some(line) = line else {
        return vec![format!(
            "{record_name} 缺少 package = … 首部行，无法交叉校验包名、字节数与 sha256"
        )];
    };
    let Some(recorded) = parse_record_line(line) else {
        return vec![format!("{record_name} 的 package 首部行无法解析：{line}")];
    };
    let package_name = package_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut problems = Vec::new();
    if recorded.name != package_name {
        problems.push(format!(
            "安装验证记录包名 {} 与当前包 {package_name} 不一致",
            recorded.name
        ));
    }
    let actual_bytes = package_path
        .metadata()
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if recorded.bytes != actual_bytes {
        problems.push(format!(
            "安装验证记录字节数 {} 与实测 {actual_bytes} 不一致",
            recorded.bytes
        ));
    }
    if recorded.digest.to_lowercase() != digest {
        problems.push(format!(
            "安装验证记录 sha256 {} 与实测 {digest} 不一致",
            recorded.digest.to_lowercase()
        ));
    }
    problems
}

/// 与 Python `pathlib` 的构造口径一致：`/` 归一为平台分隔符，门禁输出文案因此同形
/// （Windows 上 `--dir D:/dist` 的提示行也写作 `D:\\dist`）。
fn native_separators(raw: &str) -> String {
    if std::path::MAIN_SEPARATOR == '/' {
        raw.to_string()
    } else {
        raw.replace('/', std::path::MAIN_SEPARATOR_STR)
    }
}

/// 把 CLI 输入路径限制在 base 内（原 `_safe_path`，SonarCloud S8707）。
///
/// 已存在的路径按真实路径解析；不存在的路径把最后一个已存在的祖先目录解析后
/// 拼回文件名，保持与基准目录同为规范化形式（Windows 下避免 `\\?\` 前缀不一致）。
fn safe_path(raw: &str, base: &Path) -> Result<PathBuf, String> {
    let resolved = resolve_path(raw);
    let base_dir = std::fs::canonicalize(base)
        .or_else(|_| std::path::absolute(base))
        .map_err(|err| format!("无法解析基准目录 {}：{err}", base.display()))?;
    if resolved != base_dir && !resolved.starts_with(&base_dir) {
        return Err(format!(
            "路径越界（必须在 {} 内）：{raw}",
            base_dir.display()
        ));
    }
    Ok(resolved)
}

fn resolve_path(raw: &str) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(raw) {
        return resolved;
    }
    let path = Path::new(raw);
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(file)) if !parent.as_os_str().is_empty() => {
            match std::fs::canonicalize(parent) {
                Ok(parent) => parent.join(file),
                Err(_) => std::path::absolute(raw).unwrap_or_else(|_| path.to_path_buf()),
            }
        }
        _ => std::path::absolute(raw).unwrap_or_else(|_| path.to_path_buf()),
    }
}

fn write_mode(directory: &Path) -> Result<i32, String> {
    let packages = match find_packages(directory, None) {
        Ok(packages) => packages,
        // 打包未执行／目录缺失是门禁失败而非工具错误：与 Python 版同口径退出 1。
        Err(problem) => {
            println!("FAIL: {problem}");
            return Ok(1);
        }
    };
    let mut problems: Vec<String> = Vec::new();
    for package_path in &packages {
        problems.extend(validate_archive(package_path));
    }
    if !problems.is_empty() {
        for problem in &problems {
            println!("FAIL: {problem}");
        }
        return Ok(1);
    }
    for package_path in &packages {
        let digest = sha256_file(package_path)?;
        let target = checksum_path(package_path);
        std::fs::write(
            &target,
            format!("{digest}  {}\n", package_name(package_path)),
        )
        .map_err(|err| format!("{}：{err}", target.display()))?;
        println!("package = {}", package_name(package_path));
        println!("sha256 = {digest}");
        println!("已写入：{}", target.display());
    }
    Ok(0)
}

fn package_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn tag_mode(
    directory: &Path,
    tag: Option<&str>,
    arch: Option<&str>,
    record: Option<&Path>,
) -> Result<i32, String> {
    let packages = match find_packages(directory, arch) {
        Ok(packages) => packages,
        Err(problem) => {
            println!("FAIL: {problem}");
            println!("tag = {}", tag.unwrap_or("未取得"));
            return Ok(1);
        }
    };
    if record.is_some() && arch.is_none() {
        println!("FAIL: --record 需与 --arch 同用（安装验证记录按平台一一对应，ADR-043／ADR-083）");
        println!("tag = {}", tag.unwrap_or("未取得"));
        return Ok(1);
    }
    let mut all_problems: Vec<String> = Vec::new();
    let mut summaries: Vec<String> = Vec::new();
    for package_path in &packages {
        let package = parse_package_name(&package_name(package_path))
            .expect("列表中的条目均已按发布包名解析过");
        // 与 Python 版同口径：`validate_archive` 的消息自带包名前缀，这里再前缀一次。
        // 该重复前缀是原脚本的输出形态（ADR-107 迁移批次要求逐字节等价），按文案匹配的
        // 下游因此不受影响；若要清理需另开变更，不在迁移批次内顺手改。
        let mut package_problems: Vec<String> = validate_archive(package_path)
            .into_iter()
            .map(|item| format!("{}：{item}", package.name))
            .collect();
        let mut digest = String::new();
        if package_problems.is_empty() {
            digest = sha256_file(package_path)?;

            if !tag_version_matches(tag.unwrap_or_default(), &package.version) {
                let tag_version = tag
                    .map(|value| value.strip_prefix('v').unwrap_or(value))
                    .unwrap_or("未取得");
                package_problems.push(format!(
                    "{}：tag 版本 {tag_version} 与包版本 {} 不一致（预发布须为 {}-…）",
                    package.name, package.version, package.version
                ));
            }

            let recorded_file = checksum_path(package_path);
            if !recorded_file.is_file() {
                package_problems.push(format!(
                    "{}：缺少 {}（先用 --write 生成）",
                    package.name,
                    package_name(&recorded_file)
                ));
            } else {
                let text = std::fs::read_to_string(&recorded_file)
                    .map_err(|err| format!("{}：{err}", recorded_file.display()))?;
                let parts: Vec<&str> = text.split_whitespace().collect();
                if parts.len() != 2 {
                    package_problems.push(format!(
                        "{}：不是 sha256sum 格式（应恰为 64 位十六进制与文件名两个字段，实际 {} 个）",
                        package_name(&recorded_file),
                        parts.len()
                    ));
                } else {
                    let (recorded, recorded_name) = (parts[0], parts[1]);
                    if recorded.len() != 64
                        || !recorded.bytes().all(|byte| byte.is_ascii_hexdigit())
                    {
                        package_problems.push(format!(
                            "{}：首字段非 64 位十六进制",
                            package_name(&recorded_file)
                        ));
                    } else if recorded.to_lowercase() != digest.to_lowercase() {
                        package_problems.push(format!(
                            "{}：SHA256 不一致（记录 {recorded}，实测 {digest}）",
                            package_name(&recorded_file)
                        ));
                    }
                    if recorded_name.trim_start_matches('*') != package.name {
                        package_problems.push(format!(
                            "{}：记录的文件名 {} 不是 {}",
                            package_name(&recorded_file),
                            recorded_name,
                            package.name
                        ));
                    }
                }
            }

            if let Some(record_path) = record {
                package_problems.extend(
                    record_problems(record_path, package_path, &digest)
                        .into_iter()
                        .map(|problem| format!("{}：{problem}", package.name)),
                );
            }
        }
        all_problems.extend(package_problems);
        summaries.push(format!("package = {}（{}）", package.name, package.version));
        summaries.push(format!(
            "sha256 = {}",
            if digest.is_empty() {
                "未取得".to_string()
            } else {
                digest
            }
        ));
    }
    for problem in &all_problems {
        println!("FAIL: {problem}");
    }
    println!("tag = {}", tag.unwrap_or("未取得"));
    for line in &summaries {
        println!("{line}");
    }
    if all_problems.is_empty() {
        // 与 Python 版同口径：成功文案只写记录文件名，不写完整路径。
        let suffix = match record {
            Some(record) => format!(
                "，安装验证记录 {} 与包一致",
                record.file_name().unwrap_or_default().to_string_lossy()
            ),
            None => String::new(),
        };
        println!(
            "发布校验通过：tag={} 与各包版本一致，SHA256 与记录一致{suffix}",
            tag.unwrap_or("未取得")
        );
        return Ok(0);
    }
    Ok(1)
}

/// 解析参数：`--dir` 必填，`--write` 与 `--tag` 二选一，`--arch` 限定平台，
/// `--record` 仅与 `--tag --arch` 同用。
type ReleaseArgs = (
    // --dir
    Option<String>,
    // --arch
    Option<String>,
    // --tag
    Option<String>,
    // --record
    Option<String>,
    // --write
    bool,
);

fn parse_args(args: &[String]) -> Result<ReleaseArgs, String> {
    let mut dir: Option<String> = None;
    let mut arch: Option<String> = None;
    let mut tag: Option<String> = None;
    let mut record: Option<String> = None;
    let mut write = false;
    let mut index = 0;
    while index < args.len() {
        let name = args[index].clone();
        let mut value = |flag: &str| -> Result<String, String> {
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| format!("{flag} 缺少取值"))
        };
        match name.as_str() {
            "--write" => {
                if write || tag.is_some() {
                    return Err("--write 与 --tag 互斥（同一模式组）".to_string());
                }
                write = true;
            }
            "--dir" => dir = Some(value("--dir")?),
            "--arch" => {
                arch = Some(value("--arch")?);
                if !matches!(
                    arch.as_deref(),
                    Some("amd64") | Some("arm64") | Some("freebsd-amd64")
                ) {
                    return Err(format!(
                        "--arch 仅接受 amd64／arm64／freebsd-amd64，实际 {}",
                        arch.unwrap_or_default()
                    ));
                }
            }
            "--tag" => {
                if write {
                    return Err("--write 与 --tag 互斥（同一模式组）".to_string());
                }
                tag = Some(value("--tag")?);
            }
            "--record" => record = Some(value("--record")?),
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    if dir.is_none() {
        return Err("缺少必填参数 --dir".to_string());
    }
    if !write && tag.is_none() {
        return Err("缺少模式：--write 与 --tag 二选一".to_string());
    }
    Ok((dir, arch, tag, record, write))
}

pub fn gate_check_release(_root: &Path, args: &[String]) -> Result<i32, String> {
    let (dir, arch, tag, record, write) = parse_args(args)?;
    // 与 Python `pathlib` 的构造口径一致：`/` 归一为平台分隔符，门禁输出文案因此同形
    // （Windows 上 `--dir D:/dist` 的提示行也写作 `D:\dist`）。
    let directory = PathBuf::from(match dir {
        Some(dir) => native_separators(&dir),
        None => return Err("缺少必填参数 --dir".to_string()),
    });
    if write {
        return write_mode(&directory);
    }
    let record = match record {
        Some(raw) => Some(
            safe_path(&raw, Path::new("."))
                .map_err(|err| format!("{err}（--record 必须在当前工作目录内）"))?,
        ),
        None => None,
    };
    tag_mode(
        &directory,
        tag.as_deref(),
        arch.as_deref(),
        record.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: OnceLock<AtomicUsize> = OnceLock::new();
        let counter = COUNTER.get_or_init(|| AtomicUsize::new(0));
        let id = counter.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("whcode-check-release-{tag}-{id}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    /// 最小 zip 骨架：仅 EOCD 记录、无条目（`zipfile.is_zipfile` 判定为真）。
    fn minimal_zip() -> Vec<u8> {
        let mut bytes = vec![0u8; EOCD_SIZE];
        bytes[0..4].copy_from_slice(&EOCD_SIGNATURE);
        bytes[20..22].copy_from_slice(&[0, 0]);
        bytes
    }

    fn gzip_of(data: &[u8]) -> Vec<u8> {
        use flate2::Compression;
        use flate2::write::GzEncoder as WriteGzEncoder;
        let mut encoder = WriteGzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(data).expect("gzip 写入");
        encoder.finish().expect("gzip 结束")
    }

    fn write_package(dir: &Path, name: &str, body: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("写包");
        path
    }

    #[test]
    fn package_names_parse_for_both_platforms() {
        let package = parse_package_name("whcode-0.1.0-windows-amd64.zip").expect("windows amd64");
        assert_eq!(package.version, "0.1.0");
        assert_eq!(package.platform, "windows-amd64");
        let package =
            parse_package_name("whcode-0.1.0-rc.1-windows-arm64.zip").expect("windows arm64");
        assert_eq!(package.version, "0.1.0-rc.1");
        assert_eq!(package.platform, "windows-arm64");
        let package = parse_package_name("whcode-1.2.3-freebsd-amd64.tar.gz").expect("freebsd");
        assert_eq!(package.version, "1.2.3");
        assert_eq!(package.platform, "freebsd-amd64");
    }

    #[test]
    fn package_names_reject_unknown_platforms_and_empty_versions() {
        assert!(parse_package_name("whcode-0.1.0-windows-x86_64.zip").is_none());
        assert!(parse_package_name("whcode-0.1.0-linux-amd64.tar.gz").is_none());
        assert!(parse_package_name("whcode-.zip").is_none());
        assert!(parse_package_name("whcode-0.1.0-windows-amd64.tar.gz").is_none());
        assert!(parse_package_name("whcode-0.1.0-windows-amd64.zip.sha256").is_none());
        assert!(parse_package_name("whcode-0.1.0-freebsd-arm64.tar.gz").is_none());
    }

    #[test]
    fn tag_version_prefix_v_and_prerelease_compare_as_expected() {
        assert!(tag_version_matches("v0.1.0", "0.1.0"));
        assert!(tag_version_matches("0.1.0", "0.1.0"));
        assert!(tag_version_matches("v0.1.0-rc.1", "0.1.0"));
        assert!(!tag_version_matches("v0.1.1", "0.1.0"));
        assert!(!tag_version_matches("v0.1", "0.1.0"));
    }

    #[test]
    fn record_line_parses_full_width_format() {
        let line = "package = whcode-0.1.0-windows-amd64.zip（1060864 字节，sha256=ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789）";
        let parsed = parse_record_line(line).expect("记录行");
        assert_eq!(parsed.name, "whcode-0.1.0-windows-amd64.zip");
        assert_eq!(parsed.bytes, 1_060_864);
        assert_eq!(parsed.digest.len(), 64);
    }

    #[test]
    fn record_line_rejects_malformed_shapes() {
        let digest = "a".repeat(64);
        assert!(parse_record_line("package = x（1 字节，sha256=abc）").is_none());
        assert!(parse_record_line(&format!("package = x（1 字节，sha256={digest}")).is_none());
        assert!(parse_record_line(&format!("package =（1 字节，sha256={digest}）")).is_none());
        assert!(parse_record_line(&format!("package = x 字节，sha256={digest}）")).is_none());
        assert!(parse_record_line(&format!("package = x（ 字节，sha256={digest}）")).is_none());
        assert!(
            parse_record_line(&format!("package = x（1 字节，sha256={}）", "z".repeat(65)))
                .is_none()
        );
        assert!(parse_record_line(&format!("package = x（1 字节，{}）", "sha256=abc")).is_none());
    }

    #[test]
    fn zip_detection_needs_eocd_reaching_eof() {
        let dir = temp_dir("zip");
        let good = write_package(&dir, "good.zip", &minimal_zip());
        assert!(is_zip(&good));
        let mut truncated = minimal_zip();
        truncated.truncate(EOCD_SIZE - 1);
        let short = write_package(&dir, "short.zip", &truncated);
        assert!(!is_zip(&short));
        let empty = write_package(&dir, "empty.zip", b"");
        assert!(!is_zip(&empty));
        let text = write_package(&dir, "text.zip", b"not an archive");
        assert!(!is_zip(&text));
    }

    #[test]
    fn tar_detection_accepts_gzip_empty_and_rejects_noise() {
        let dir = temp_dir("tar");
        let empty_tar = vec![0u8; 1024];
        let good = write_package(&dir, "good.tar.gz", &gzip_of(&empty_tar));
        assert!(is_tar(&good));
        let noise = write_package(
            &dir,
            "noise.tar.gz",
            &gzip_of(b"definitely not a tar header at all!"),
        );
        assert!(!is_tar(&noise));
        let plain_empty = write_package(&dir, "plain.tar", &empty_tar);
        assert!(is_tar(&plain_empty));
        let plain_noise = write_package(&dir, "plain2.tar", b"nope");
        assert!(!is_tar(&plain_noise));
    }

    #[test]
    fn find_packages_requires_unique_platform_across_all() {
        let dir = temp_dir("dup");
        write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &minimal_zip());
        write_package(&dir, "whcode-0.2.0-windows-amd64.zip", &minimal_zip());
        let error = find_packages(&dir, None).expect_err("重复平台应失败");
        assert!(error.contains("同一平台存在多个发布包"), "{error}");
        let missing = find_packages(&dir.join("dist"), None).expect_err("目录缺失应失败");
        assert!(missing.contains("不存在"), "{missing}");
    }

    #[test]
    fn find_packages_filters_by_arch() {
        let dir = temp_dir("filter");
        write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &minimal_zip());
        write_package(&dir, "whcode-0.1.0-windows-arm64.zip", &minimal_zip());
        write_package(
            &dir,
            "whcode-0.1.0-freebsd-amd64.tar.gz",
            &gzip_of(&[0u8; 1024]),
        );
        let only_amd = find_packages(&dir, Some("amd64")).expect("筛选");
        assert_eq!(only_amd.len(), 1);
        assert!(
            only_amd[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains("amd64.zip")
        );
        let freebsd = find_packages(&dir, Some("freebsd-amd64")).expect("筛选");
        assert_eq!(freebsd.len(), 1);
        assert!(freebsd[0].extension().unwrap() == "gz");
        let all = find_packages(&dir, None).expect("全部");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn sha256_file_reads_whole_stream_in_blocks() {
        let dir = temp_dir("sha");
        let body: Vec<u8> = (0..200_000).map(|index| (index % 251) as u8).collect();
        let path = write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &body);
        let digest = sha256_file(&path).expect("复算");
        let mut hasher = Sha256::new();
        hasher.update(&body);
        assert_eq!(digest, hex(&hasher.finalize()));
    }

    #[test]
    fn validate_archive_rejects_empty_and_corrupt() {
        let dir = temp_dir("validate");
        let empty = write_package(&dir, "whcode-0.1.0-windows-amd64.zip", b"");
        let problems = validate_archive(&empty);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("发布包为空"), "{}", problems[0]);
        let corrupt = write_package(&dir, "whcode-0.1.0-windows-amd64.zip", b"broken zip");
        let problems = validate_archive(&corrupt);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("不是有效归档"), "{}", problems[0]);
        let valid = write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &minimal_zip());
        assert!(validate_archive(&valid).is_empty());
    }

    #[test]
    fn write_then_tag_round_trip_passes_four_way_consistency() {
        let dir = temp_dir("roundtrip");
        let package = write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &minimal_zip());
        let code = write_mode(&dir).expect("write 模式");
        assert_eq!(code, 0);
        let recorded = std::fs::read_to_string(checksum_path(&package)).expect("读回 sha256");
        let parts: Vec<&str> = recorded.split_whitespace().collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1], "whcode-0.1.0-windows-amd64.zip");
        assert_eq!(parts[0].len(), 64);
        let digest = parts[0].to_string();
        let record = dir.join("install-verify.txt");
        std::fs::write(
            &record,
            format!(
                "package = whcode-0.1.0-windows-amd64.zip（{} 字节，sha256={digest}）\n",
                package.metadata().unwrap().len()
            ),
        )
        .expect("写验证记录");
        let code = tag_mode(&dir, Some("v0.1.0"), Some("amd64"), Some(&record)).expect("tag 模式");
        assert_eq!(code, 0);
    }

    #[test]
    fn tag_mode_fails_on_version_mismatch_and_missing_record() {
        let dir = temp_dir("mismatch");
        write_package(&dir, "whcode-0.1.0-windows-amd64.zip", &minimal_zip());
        write_package(
            &dir,
            "whcode-0.1.0-freebsd-amd64.tar.gz",
            &gzip_of(&[0u8; 1024]),
        );
        write_mode(&dir).expect("write 模式");
        let code = tag_mode(&dir, Some("v0.2.0"), Some("amd64"), None).expect("tag 模式");
        assert_eq!(code, 1);
        let code = tag_mode(&dir, Some("v0.1.0"), None, Some(&dir.join("absent.txt")))
            .expect("record 需与 --arch 同用");
        assert_eq!(code, 1);
    }

    #[test]
    fn safe_path_rejects_escape_from_cwd() {
        let dir = temp_dir("safepath");
        let base = dir.join("base");
        std::fs::create_dir_all(&base).expect("建 base");
        assert!(safe_path(&dir.join("base/ok.txt").to_string_lossy(), &base).is_ok());
        let outside = dir.join("outside.txt");
        let error = safe_path(&outside.to_string_lossy(), &base).expect_err("越界应失败");
        assert!(error.contains("路径越界"), "{error}");
    }
}
