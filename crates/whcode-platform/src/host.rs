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

/// 收紧私钥文件权限：Unix 设 `0600`，Windows 返回 `Ok(())`（继承 ACL）。
///
/// # Errors
///
/// Unix 上读取元数据或设置权限失败时返回 [`whcode_domain::ErrorCode::IoError`]，消息含文件路径与
/// 补救方向（检查文件是否仍存在、当前用户是否为文件所有者）。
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
    #[cfg(not(unix))]
    {
        // Windows 依赖文件继承 ACL（ADR-040 决策 1）；此处不引入平台专有 ACL 改写，
        // 以与工作区数据库同一信任边界为准。
        let _ = path;
    }
    Ok(())
}

/// 以最小权限创建私有文件（Unix 创建时即 `0600`；Windows 依赖继承 ACL）。
///
/// 与 [`restrict_private_file`] 的区别：权限在创建时生效，不存在“先按 umask 落盘、
/// 后收紧”的窗口（安全审计 2026-12-20）。
///
/// # Errors
///
/// 创建文件失败时返回 [`whcode_domain::ErrorCode::IoError`]，消息含路径与补救方向。
pub fn create_private_file(path: &Path) -> Result<std::fs::File, WhError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "创建私有文件 {} 失败：{err}；确认目录可写且当前用户可创建文件",
                path.display()
            ),
        )
    })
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
    options.open(path).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "新建私有文件 {} 失败：{err}；确认路径不存在、目录可写且当前用户可创建文件",
                path.display()
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    #[cfg(unix)]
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

    /// 不存在的路径在 Unix 上返回可操作 `io_error`（不 panic）；Windows 返回 `Ok`。
    #[test]
    fn restrict_private_file_reports_missing_path_on_unix() {
        let path = temp_file("missing");
        let result = restrict_private_file(&path);
        #[cfg(unix)]
        {
            let err = result.expect_err("Unix 上缺失文件必须报错");
            assert_eq!(err.code, ErrorCode::IoError);
            assert!(err.message.contains("私钥文件"), "{}", err.message);
            assert!(
                err.message.contains(&path.display().to_string()),
                "错误须含路径：{}",
                err.message
            );
        }
        #[cfg(not(unix))]
        {
            result.expect("Windows 不读取文件，直接返回 Ok");
        }
    }
}
