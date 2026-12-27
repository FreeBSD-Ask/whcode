//! # 本机标识与文件权限小工具（T187、ADR-040 决策 1／3）
//!
//! 两个平台差异必须收敛在本 crate（NFR-101）：
//!
//! 1. [`hostname`]：本机名的读取顺序与空值判定。入站自签证书的 SAN 集合需要本机名
//!    （ADR-040 决策 3）；读取失败时返回 `None`，由调用方决定是否省略该 SAN，不得以
//!    空串冒充“已知本机名”。
//! 2. [`restrict_private_file`]：私钥文件的最小权限。Unix 上设为 `0600`；Windows 依赖
//!    文件继承 ACL（与工作区数据库同一信任边界，ADR-040 威胁模型），因此返回 `Ok(())`
//!    而不做平台专有 ACL 改写。
//!
//! 边界：不创建文件、不读取文件内容；调用方负责先写入再收紧权限。

use std::path::Path;

use whcode_domain::WhError;

/// 本机名（优先 `COMPUTERNAME`，其次 `HOSTNAME`；trim 后为空视为缺失）。
///
/// 返回 `None` 表示两个环境变量都缺失或为空。本函数不做 DNS 解析、不保证可路由。
#[must_use]
pub fn hostname() -> Option<String> {
    for key in ["COMPUTERNAME", "HOSTNAME"] {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        let text = value.to_string_lossy();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// 收紧私有文件权限：Unix 设 `0600`；Windows 移除继承并只保留当前用户、
/// SYSTEM 与 Administrators（ADR-134，经内置 `icacls`，不引入 `unsafe`）。
///
/// # Errors
///
/// 读取元数据、设置权限或 ACL 收紧失败时返回 [`whcode_domain::ErrorCode::IoError`]，
/// 消息含文件路径与补救方向。非 NTFS 卷没有可收紧的 ACL：显式提示后返回 `Ok`。
pub fn restrict_private_file(path: &Path) -> Result<(), WhError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let metadata = std::fs::metadata(path).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "读取私钥文件 {} 的权限失败：{err}；确认文件已写入且当前用户可访问",
                    path.display()
                ),
            )
        })?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(path, permissions).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "设置私钥文件 {} 权限为 0600 失败：{err}；确认当前用户为文件所有者",
                    path.display()
                ),
            )
        })?;
    }
    #[cfg(windows)]
    {
        tighten_windows_acl(path, false)?;
    }
    #[cfg(all(not(unix), not(windows)))]
    {
        // 其他平台无 ACL 收紧能力：保持继承语义（当前无验收平台）。
        let _ = path;
    }
    Ok(())
}

/// Windows：移除继承 ACL，只保留当前用户、SYSTEM 与 Administrators 的完全控制。
///
/// 用系统内置 `icacls`（Microsoft 工具，非 GNU），以 SID 形式授权避免本地化名称
/// 解析问题；不引入 `unsafe` 的 Win32 FFI（NFR-215）。
///
/// `recursive` 用于目录：移除继承会使**既有子项**失去全部 ACE（它们只有继承来的
/// 授权），必须 `/T` 一并重写，否则目录内的旧文件变得不可访问。系统工具优先取
/// `%SystemRoot%\System32` 的绝对路径，避免 PATH 上的同名程序被劫持。
#[cfg(windows)]
fn tighten_windows_acl(path: &Path, recursive: bool) -> Result<(), WhError> {
    // 先判对象存在：`icacls` 对缺失路径返回 exit 2 且输出“Failed processing 1 files”，
    // 而失败分支会落到 `volume_supports_acl` 的“非 NTFS 卷跳过”兜底并返回 `Ok`——
    // 于是“路径不存在”被静默当成成功（2026-12-23 实测：exit 2；既有测试
    // `restrict_private_file_reports_missing_path` 因此长期红）。存在性必须在调用前判，
    // 且不得与“卷不支持 ACL”混为一谈：前者是调用方错误，后者是平台能力缺席。
    let metadata = std::fs::metadata(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "收紧私有对象 ACL 前无法访问 {}：{err}；确认对象已创建且当前用户可访问",
                path.display()
            ),
        )
    })?;
    if !(metadata.is_file() || metadata.is_dir()) {
        return Err(WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "私有对象 {} 既不是常规文件也不是目录，拒绝收紧 ACL",
                path.display()
            ),
        ));
    }
    let user_grant = current_user_principal();
    let mut command = std::process::Command::new(system_tool("icacls.exe"));
    command.arg(path).arg("/inheritance:r");
    // SYSTEM 与 Administrators 保留完全控制：服务账户与管理员本来就可绕过 ACL，
    // 移除它们只会破坏备份/杀毒/服务场景，不带来安全收益。
    for grant in [
        user_grant,
        "*S-1-5-18:F".to_string(),
        "*S-1-5-32-544:F".to_string(),
    ] {
        command.arg("/grant:r").arg(grant);
    }
    if recursive {
        command.arg("/T");
    }
    crate::process::configure_child_window(&mut command);
    // 错误文案不插值路径：证书库路径被静态分析判为敏感值（AGENTS §5.2；
    // 路径本身不是秘密，但任由“敏感命名的值进日志”的先例扩散比少一条路径更糟）。
    // icacls 失败时其 stderr（detail）通常已含目标路径，可诊断性由它承担。
    let output = command.output().map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!("执行 icacls 收紧私有对象 ACL 失败：{err}"),
        )
    })?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !volume_supports_acl(path) {
        // 非 NTFS 卷没有 ACL 概念：权限由文件系统本身决定，收紧不可能也无损失。
        whcode_domain::diagnostics::emit(
            "platform",
            &format!("卷不支持 ACL，跳过权限收紧：{detail}"),
        );
        return Ok(());
    }
    Err(WhError::new(
        whcode_domain::ErrorCode::IoError,
        format!("收紧 Windows ACL 失败：{detail}；确认当前用户为对象所有者且卷为 NTFS"),
    ))
}

/// 系统工具路径：`%SystemRoot%\System32` 下存在则用绝对路径，否则退回名字。
#[cfg(windows)]
fn system_tool(name: &str) -> std::ffi::OsString {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .map(|root| root.join("System32").join(name))
        .filter(|path| path.is_file())
        .map_or_else(|| std::ffi::OsString::from(name), std::ffi::OsString::from)
}

/// 当前用户的主体串（`*SID` 优先；`whoami` 不可用时退回用户名）。
#[cfg(windows)]
fn current_user_principal() -> String {
    let sid = std::process::Command::new(system_tool("whoami.exe"))
        .arg("/user")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .and_then(|text| {
            text.split_whitespace()
                .find(|token| token.starts_with("S-1-5-"))
                .map(str::to_string)
        });
    match sid {
        Some(sid) => format!("*{sid}:F"),
        None => {
            let user = std::env::var("USERNAME").unwrap_or_else(|_| "Users".to_string());
            format!("{user}:F")
        }
    }
}

/// 卷是否支持 ACL（NTFS／ReFS）。`fsutil` 不可用时按“支持”处理（fail closed）。
///
/// `fsutil` 接受卷根或挂载点而不是任意文件路径，因此取路径的根前缀。
#[cfg(windows)]
fn volume_supports_acl(path: &Path) -> bool {
    // fsutil 接受卷前缀（`C:`）而不是带反斜杠的根（实测 `C:\` 报 Error 3）。
    let volume = match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => std::path::PathBuf::from(prefix.as_os_str()),
        _ => path.to_path_buf(),
    };
    let mut command = std::process::Command::new(system_tool("fsutil.exe"));
    command.arg("fsinfo").arg("volumeinfo").arg(&volume);
    crate::process::configure_child_window(&mut command);
    command
        .output()
        .ok()
        .map(|output| {
            let text = String::from_utf8_lossy(&output.stdout).into_owned()
                + &String::from_utf8_lossy(&output.stderr);
            // 文件系统名是专有名词（NTFS／ReFS），不随系统语言本地化。
            text.contains("NTFS") || text.contains("ReFS")
        })
        .unwrap_or(true)
}

/// 以最小权限创建私有文件（Unix 创建时即 `0600`；Windows 创建后立即收紧 ACL）。
///
/// 与 [`restrict_private_file`] 的区别：权限在创建时生效，不存在“先按 umask 落盘、
/// 后收紧”的窗口（安全审计 2026-12-20）。
///
/// # Errors
///
/// 创建文件或收紧 ACL 失败时返回 [`whcode_domain::ErrorCode::IoError`]，消息含路径与
/// 补救方向。
pub fn create_private_file(path: &Path) -> Result<std::fs::File, WhError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "创建私有文件 {} 失败：{err}；确认目录可写且当前用户可创建文件",
                path.display()
            ),
        )
    })?;
    #[cfg(windows)]
    tighten_windows_acl(path, false)?;
    Ok(file)
}

/// 以最小权限**新建**私有文件：目标已存在即失败（`create_new`），不跟随符号链接。
///
/// 用于名字可预测的临时文件（stdin 转存、原子写临时文件）：调用方应先删除陈旧
/// 临时文件；若对手在删除与新建之间重新放置链接，`create_new` 直接失败（fail closed）。
///
/// # Errors
///
/// 文件已存在、路径是链接或创建失败时返回 [`whcode_domain::ErrorCode::IoError`]。
pub fn create_private_file_new(path: &Path) -> Result<std::fs::File, WhError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "新建私有文件 {} 失败：{err}；确认路径不存在、目录可写且当前用户可创建文件",
                path.display()
            ),
        )
    })?;
    #[cfg(windows)]
    tighten_windows_acl(path, false)?;
    Ok(file)
}

/// 创建（或收紧）私有目录：Unix `0700`，Windows 收紧 ACL（与文件同口径）。
///
/// 已存在时同样收紧权限：目录里放的是私钥、证书与凭据清单，不能让同机其他用户
/// 通过旧权限进入（2026-12-20 安全审计）。
///
/// # Errors
///
/// 创建目录或设置权限失败时返回 [`whcode_domain::ErrorCode::IoError`]。
pub fn create_private_dir(path: &Path) -> Result<(), WhError> {
    std::fs::create_dir_all(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "创建私有目录 {} 失败：{err}；确认父目录存在且当前用户可写",
                path.display()
            ),
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("读取私有目录 {} 权限失败：{err}", path.display()),
            )
        })?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(path, permissions).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "设置私有目录 {} 权限为 0700 失败：{err}；确认当前用户为目录所有者",
                    path.display()
                ),
            )
        })?;
    }
    #[cfg(windows)]
    tighten_windows_acl(path, true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use whcode_domain::ErrorCode;

    fn temp_file(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("whcode-host-test-{}-{stamp}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        std::fs::create_dir_all(&dir).expect("创建测试临时目录");
        dir.join(format!("{tag}.pem"))
    }

    /// 私有文件创建：Unix 创建时即 `0600`（不留先宽后紧的窗口）；Windows 不报错。
    #[test]
    fn create_private_file_applies_mode_at_creation_on_unix() {
        let path = temp_file("private-created");
        let mut file = create_private_file(&path).expect("创建私有文件");
        std::io::Write::write_all(&mut file, b"test-only").expect("写入");
        drop(file);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("读取元数据")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "创建时权限必须已是 0600");
        }
        let _ = std::fs::remove_file(&path);
    }

    /// 本机名：缺失或非空，且已 trim（不出现首尾空白）。
    #[test]
    fn hostname_is_absent_or_trimmed_nonempty() {
        match hostname() {
            Some(name) => {
                assert!(!name.is_empty(), "本机名不得为空串");
                assert_eq!(name.trim(), name, "本机名必须已 trim");
            }
            None => {
                let source_missing = ["COMPUTERNAME", "HOSTNAME"]
                    .iter()
                    .all(|key| std::env::var_os(key).is_none_or(|value| value.is_empty()));
                assert!(
                    source_missing,
                    "仅当两个环境变量都缺失或为空时才允许返回 None"
                );
            }
        }
    }

    /// 私钥权限：Unix 断言 `0600`；Windows 断言不报错（依赖继承 ACL）。
    #[test]
    fn restrict_private_file_sets_mode_on_unix_and_is_noop_on_windows() {
        let path = temp_file("key");
        std::fs::write(&path, b"test-only").expect("写测试文件");
        restrict_private_file(&path).expect("收紧权限必须成功");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("读取元数据")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "私钥文件权限必须为 0600");
        }

        let _ = std::fs::remove_file(&path);
    }

    /// 不存在的路径返回可操作错误（不 panic）；两个平台都不伪造成功。
    #[test]
    fn restrict_private_file_reports_missing_path() {
        let path = temp_file("missing");
        let err = restrict_private_file(&path).expect_err("缺失文件必须报错");
        assert_eq!(err.code, ErrorCode::IoError);
        assert!(
            err.message.contains(&path.display().to_string()),
            "错误须含路径：{}",
            err.message
        );
    }

    /// 私有目录：创建成功且再次调用幂等（已存在时同样收紧）。
    #[test]
    fn create_private_dir_is_idempotent() {
        let dir = temp_file("dir");
        let _ = std::fs::remove_file(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        create_private_dir(&dir).expect("创建私有目录");
        create_private_dir(&dir).expect("已存在时收紧");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dir)
                .expect("读取元数据")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700, "私有目录权限必须为 0700");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
