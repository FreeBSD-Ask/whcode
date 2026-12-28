//! # 平台凭据存储辅助（ADR-145）
//!
//! 两档后端：
//!
//! 1. **OS 凭据库**（仅 Windows）：经 `keyring` 4.2.0 写入 Windows 凭据管理器；
//!    目标名与账户名可明文显示，值绝不进入日志、错误与 `Debug`。
//! 2. **私有文件回退**：用户配置目录下的 `mcp-oauth` 文件；创建时立即收紧
//!    权限（Unix `0600`、Windows 私有 ACL），读取有大小上限且拒绝非常规文件。
//!
//! 本模块只搬运不透明字节串，不解释令牌结构；调用方负责构造不传秘密的目标名。

use std::io::{Read, Write};
use std::path::Path;

use whcode_domain::{ErrorCode, WhError};

use crate::host::{create_private_dir, create_private_file};

/// 单个秘密值的字节上限（读取与写入都拒绝超限，防无界状态）。
pub const MAX_SECRET_BYTES: usize = 64 * 1024;

/// 当前平台是否具备 OS 凭据库实现。
#[must_use]
pub fn keyring_available() -> bool {
    cfg!(windows)
}

/// 从 OS 凭据库读取秘密；不存在返回 `Ok(None)`。
///
/// # Errors
///
/// 平台能力不可用或凭据库操作失败时返回 [`ErrorCode::IoError`]；错误消息不插值秘密值。
pub fn keyring_get(target: &str, account: &str) -> Result<Option<String>, WhError> {
    #[cfg(windows)]
    {
        use keyring::Entry;
        let entry = Entry::new(target, account)
            .map_err(|_| WhError::new(ErrorCode::IoError, "打开 Windows 凭据库条目失败"))?;
        match entry.get_password() {
            Ok(secret) => {
                if secret.len() > MAX_SECRET_BYTES {
                    return Err(WhError::new(
                        ErrorCode::IoError,
                        "Windows 凭据库秘密超过读取上限",
                    ));
                }
                Ok(Some(secret))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(WhError::new(
                ErrorCode::IoError,
                "读取 Windows 凭据库条目失败",
            )),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (target, account);
        Err(WhError::new(
            ErrorCode::NotSupported,
            "当前平台未启用 OS 凭据库（请使用显式文件回退）",
        ))
    }
}

/// 写入 OS 凭据库条目；值不得超过 [`MAX_SECRET_BYTES`]。
///
/// # Errors
///
/// 平台能力不可用、值超限或写入失败时返回 [`ErrorCode::IoError`]／
/// [`ErrorCode::NotSupported`]。
pub fn keyring_put(target: &str, account: &str, secret: &str) -> Result<(), WhError> {
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "OS 凭据库秘密为空或超过上限",
        ));
    }
    #[cfg(windows)]
    {
        use keyring::Entry;
        let entry = Entry::new(target, account)
            .map_err(|_| WhError::new(ErrorCode::IoError, "打开 Windows 凭据库条目失败"))?;
        entry
            .set_password(secret)
            .map_err(|_| WhError::new(ErrorCode::IoError, "写入 Windows 凭据库条目失败"))
    }
    #[cfg(not(windows))]
    {
        let _ = (target, account, secret);
        Err(WhError::new(
            ErrorCode::NotSupported,
            "当前平台未启用 OS 凭据库（请使用显式文件回退）",
        ))
    }
}

/// 删除 OS 凭据库条目；返回是否确实删除（不存在返回 `Ok(false)`）。
///
/// # Errors
///
/// 平台能力不可用或删除失败时返回错误。
pub fn keyring_delete(target: &str, account: &str) -> Result<bool, WhError> {
    #[cfg(windows)]
    {
        use keyring::Entry;
        let entry = Entry::new(target, account)
            .map_err(|_| WhError::new(ErrorCode::IoError, "打开 Windows 凭据库条目失败"))?;
        match entry.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(_) => Err(WhError::new(
                ErrorCode::IoError,
                "删除 Windows 凭据库条目失败",
            )),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (target, account);
        Err(WhError::new(
            ErrorCode::NotSupported,
            "当前平台未启用 OS 凭据库（请使用显式文件回退）",
        ))
    }
}

/// 从私有文件读取秘密；不存在返回 `Ok(None)`。
///
/// # Errors
///
/// 非普通文件、超过 [`MAX_SECRET_BYTES`]、非 UTF-8 或 IO 失败时返回
/// [`ErrorCode::IoError`]／[`ErrorCode::ParseError`]。
pub fn file_secret_read(path: &Path) -> Result<Option<String>, WhError> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => {
            return Err(WhError::new(
                ErrorCode::IoError,
                "读取凭据回退文件元数据失败",
            ));
        }
    };
    if !meta.file_type().is_file() {
        return Err(WhError::new(
            ErrorCode::IoError,
            "凭据回退路径不是普通文件（拒绝符号链接、设备与 FIFO）",
        ));
    }
    if meta.len() > u64::try_from(MAX_SECRET_BYTES).unwrap_or(u64::MAX) {
        return Err(WhError::new(ErrorCode::IoError, "凭据回退文件超过大小上限"));
    }
    let mut file = std::fs::File::open(path)
        .map_err(|_| WhError::new(ErrorCode::IoError, "打开凭据回退文件失败"))?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(u64::try_from(MAX_SECRET_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(|_| WhError::new(ErrorCode::IoError, "读取凭据回退文件失败"))?;
    if bytes.len() > MAX_SECRET_BYTES {
        return Err(WhError::new(ErrorCode::IoError, "凭据回退文件超过大小上限"));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| WhError::new(ErrorCode::ParseError, "凭据回退文件不是 UTF-8"))
}

/// 写入私有回退文件；Unix 用同目录临时文件＋原子替换，Windows 经私有 ACL 截断写入。
///
/// # Errors
///
/// 值为空、超限、路径非常规或写入失败时返回错误。
pub fn file_secret_write(path: &Path, secret: &str) -> Result<(), WhError> {
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "凭据回退文件内容为空或超过上限",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| WhError::new(ErrorCode::InvalidState, "凭据回退文件缺父目录"))?;
    create_private_dir(parent)?;
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && !meta.file_type().is_file()
    {
        return Err(WhError::new(
            ErrorCode::IoError,
            "凭据回退路径不是普通文件（拒绝符号链接、设备与 FIFO）",
        ));
    }
    #[cfg(unix)]
    {
        use crate::host::create_private_file_new;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "token".to_string());
        let tmp = parent.join(format!(".{name}.{}.{stamp}.tmp", std::process::id()));
        let mut file = create_private_file_new(&tmp)?;
        if file.write_all(secret.as_bytes()).is_err() || file.sync_all().is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(WhError::new(ErrorCode::IoError, "写入凭据回退临时文件失败"));
        }
        drop(file);
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(WhError::new(ErrorCode::IoError, "替换凭据回退文件失败"));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let mut file = create_private_file(path)?;
        file.write_all(secret.as_bytes())
            .map_err(|_| WhError::new(ErrorCode::IoError, "写入凭据回退文件失败"))?;
        file.sync_all()
            .map_err(|_| WhError::new(ErrorCode::IoError, "同步凭据回退文件失败"))
    }
}

/// 删除私有回退文件；返回是否确实删除（不存在返回 `Ok(false)`）。
///
/// # Errors
///
/// 非常规文件或删除失败时返回错误。
pub fn file_secret_delete(path: &Path) -> Result<bool, WhError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => Err(WhError::new(
            ErrorCode::IoError,
            "凭据回退路径不是普通文件，拒绝删除",
        )),
        Ok(_) => match std::fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(WhError::new(ErrorCode::IoError, "删除凭据回退文件失败")),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(WhError::new(
            ErrorCode::IoError,
            "读取凭据回退文件元数据失败",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "whcode-credentials-{tag}-{}-{stamp}",
            std::process::id()
        ));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        std::path::PathBuf::from(dir_checked).join("token.json")
    }

    #[test]
    fn file_secret_roundtrip_and_limits() {
        let path = temp_path("roundtrip");
        assert!(file_secret_read(&path).expect("缺文件=无令牌").is_none());
        file_secret_write(&path, "fixture-token").expect("写入");
        assert_eq!(
            file_secret_read(&path).expect("读取").as_deref(),
            Some("fixture-token")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("元数据")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "回退文件必须 0600");
        }
        assert!(file_secret_delete(&path).expect("删除"));
        assert!(!file_secret_delete(&path).expect("重复删除返回 false"));
        assert!(file_secret_write(&path, "").is_err(), "空值拒绝");
        let oversized = "x".repeat(MAX_SECRET_BYTES + 1);
        assert!(file_secret_write(&path, &oversized).is_err(), "超限拒绝");
        let _ = std::fs::remove_dir_all(path.parent().unwrap_or(Path::new(".")));
    }

    #[test]
    fn keyring_availability_matches_platform() {
        #[cfg(windows)]
        assert!(keyring_available());
        #[cfg(not(windows))]
        assert!(!keyring_available());
    }
}
