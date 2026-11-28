//! 工作区 MCP 信任清单（2026-11-28，CWE-829）。
//!
//! 工作区 `.whcode/mcp.json` 由仓库作者控制。只有使用者在工作区之外显式登记后，
//! 其中的服务器命令才允许被启动；未登记时 [`is_trusted`] 返回 `false`，调用方必须
//! fail closed。清单放在用户配置目录（[`whcode_platform::paths::user_config_dir`]），
//! 不放在工作区内，避免仓库自带文件给自己授权。

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use whcode_domain::{ErrorCode, WhError};

/// 信任清单文件名（用户配置目录下）。
pub const TRUST_FILE: &str = "trusted-workspaces.json";
/// 清单条目上限：超过即拒绝写入，避免无界增长。
pub const MAX_TRUSTED_WORKSPACES: usize = 4096;

#[derive(Debug, Serialize, Deserialize)]
struct TrustFile {
    version: u32,
    workspaces: Vec<String>,
}

impl Default for TrustFile {
    fn default() -> Self {
        Self {
            version: 1,
            workspaces: Vec::new(),
        }
    }
}

/// 信任清单路径；用户配置目录不可用时返回结构化错误（调用方据此 fail closed）。
///
/// # Errors
///
/// 无法确定用户配置目录时返回 `InvalidState`。
pub fn trust_file_path() -> Result<PathBuf, WhError> {
    whcode_platform::paths::user_config_dir()
        .map(|dir| dir.join(TRUST_FILE))
        .ok_or_else(|| {
            WhError::new(
                ErrorCode::InvalidState,
                "无法确定用户配置目录（WHCODE_CONFIG_DIR 必须是绝对路径；或使用平台默认的 \
                 %APPDATA%／XDG_CONFIG_HOME）；工作区 MCP 配置保持未信任",
            )
        })
}

/// 工作区是否已登记信任。清单缺失、损坏或路径无法规范化时一律返回 `false`。
#[must_use]
pub fn is_trusted(workspace: &Path) -> bool {
    match trust_file_path() {
        Ok(store) => is_trusted_in(&store, workspace),
        Err(_) => false,
    }
}

/// 把工作区登记为信任，返回写入的清单路径。
///
/// # Errors
///
/// 工作区路径无法规范化、用户配置目录不可用、清单损坏或写入失败时返回 [`WhError`]。
pub fn trust(workspace: &Path) -> Result<PathBuf, WhError> {
    let store = trust_file_path()?;
    trust_in(&store, workspace)?;
    Ok(store)
}

/// 撤销工作区信任；返回是否真的移除了一条记录。
///
/// # Errors
///
/// 工作区路径无法规范化、用户配置目录不可用、清单损坏或写入失败时返回 [`WhError`]。
pub fn untrust(workspace: &Path) -> Result<bool, WhError> {
    let store = trust_file_path()?;
    untrust_in(&store, workspace)
}

fn canonical_key(workspace: &Path) -> Result<String, WhError> {
    let canonical = workspace.canonicalize().map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("工作区路径无法规范化：{}：{err}", workspace.display()),
        )
    })?;
    Ok(whcode_platform::paths::path_key(&canonical))
}

fn read_store(store: &Path) -> Result<TrustFile, WhError> {
    let bytes = match std::fs::read(store) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(TrustFile::default()),
        Err(err) => {
            return Err(WhError::new(
                ErrorCode::IoError,
                format!("读取 MCP 信任清单失败 {}：{err}", store.display()),
            ));
        }
    };
    let file: TrustFile = serde_json::from_slice(&bytes).map_err(|err| {
        WhError::new(
            ErrorCode::ParseError,
            format!("MCP 信任清单损坏，拒绝覆盖 {}：{err}", store.display()),
        )
    })?;
    if file.version != 1 {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 信任清单版本 {} 不受支持，拒绝使用 {}（本版本只认 version=1）",
                file.version,
                store.display()
            ),
        ));
    }
    if file.workspaces.len() > MAX_TRUSTED_WORKSPACES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 信任清单条目 {} 超过上限 {MAX_TRUSTED_WORKSPACES}，拒绝使用 {}",
                file.workspaces.len(),
                store.display()
            ),
        ));
    }
    Ok(file)
}

fn write_store(store: &Path, file: &TrustFile) -> Result<(), WhError> {
    if let Some(parent) = store.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("创建用户配置目录失败 {}：{err}", parent.display()),
            )
        })?;
    }
    let body = serde_json::to_vec_pretty(file).map_err(|err| {
        WhError::new(
            ErrorCode::Internal,
            format!("序列化 MCP 信任清单失败：{err}"),
        )
    })?;
    let tmp = store.with_extension("json.tmp");
    {
        let mut handle = std::fs::File::create(&tmp).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("写入 MCP 信任清单失败 {}：{err}", tmp.display()),
            )
        })?;
        handle.write_all(&body).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("写入 MCP 信任清单失败 {}：{err}", tmp.display()),
            )
        })?;
        handle.flush().map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("刷新 MCP 信任清单失败 {}：{err}", tmp.display()),
            )
        })?;
    }
    // Windows 的 rename 不覆盖既有目标：先移除再替换；失败时清单缺失即 fail closed。
    if store.exists() {
        std::fs::remove_file(store).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("替换 MCP 信任清单失败 {}：{err}", store.display()),
            )
        })?;
    }
    std::fs::rename(&tmp, store).map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("落盘 MCP 信任清单失败 {}：{err}", store.display()),
        )
    })
}

/// 指定清单文件时的信任判断（测试与显式路径复用）。
#[must_use]
pub fn is_trusted_in(store: &Path, workspace: &Path) -> bool {
    let Ok(key) = canonical_key(workspace) else {
        return false;
    };
    let Ok(file) = read_store(store) else {
        return false;
    };
    file.workspaces.iter().any(|entry| entry == &key)
}

/// 指定清单文件时登记信任。
///
/// # Errors
///
/// 与 [`trust`] 相同。
pub fn trust_in(store: &Path, workspace: &Path) -> Result<(), WhError> {
    let key = canonical_key(workspace)?;
    let mut file = read_store(store)?;
    if file.workspaces.iter().any(|entry| entry == &key) {
        return Ok(());
    }
    if file.workspaces.len() >= MAX_TRUSTED_WORKSPACES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("MCP 信任清单已达 {MAX_TRUSTED_WORKSPACES} 条上限，拒绝继续写入"),
        ));
    }
    file.workspaces.push(key);
    file.workspaces.sort();
    write_store(store, &file)
}

/// 指定清单文件时撤销信任。
///
/// # Errors
///
/// 与 [`untrust`] 相同。
pub fn untrust_in(store: &Path, workspace: &Path) -> Result<bool, WhError> {
    let key = canonical_key(workspace)?;
    let mut file = read_store(store)?;
    let before = file.workspaces.len();
    file.workspaces.retain(|entry| entry != &key);
    if file.workspaces.len() == before {
        return Ok(false);
    }
    write_store(store, &file)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("whcode-mcp-trust-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建工作区");
        dir
    }

    #[test]
    fn workspace_is_untrusted_until_explicitly_trusted() {
        let workspace = temp_workspace("roundtrip");
        let store = workspace.join("trust-store.json");
        assert!(!is_trusted_in(&store, &workspace), "默认必须未信任");
        trust_in(&store, &workspace).expect("登记信任");
        assert!(is_trusted_in(&store, &workspace), "登记后应信任");
        assert!(untrust_in(&store, &workspace).expect("撤销信任"));
        assert!(!is_trusted_in(&store, &workspace), "撤销后必须未信任");
        assert!(!untrust_in(&store, &workspace).expect("重复撤销不报错"));
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn corrupt_store_fails_closed_and_is_not_overwritten() {
        let workspace = temp_workspace("corrupt");
        let store = workspace.join("trust-store.json");
        std::fs::write(&store, b"{not json").expect("写坏清单");
        assert!(!is_trusted_in(&store, &workspace), "损坏清单不得授予信任");
        assert!(
            trust_in(&store, &workspace).is_err(),
            "不得静默覆盖损坏清单"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn missing_workspace_is_not_trusted() {
        let workspace = temp_workspace("missing");
        let store = workspace.join("trust-store.json");
        let missing = workspace.join("does-not-exist");
        assert!(!is_trusted_in(&store, &missing));
        assert!(trust_in(&store, &missing).is_err(), "不存在的路径不得登记");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn unsupported_version_and_oversized_store_fail_closed() {
        let workspace = temp_workspace("version");
        let store = workspace.join("trust-store.json");
        std::fs::write(&store, br#"{"version":2,"workspaces":[]}"#).expect("写新版本清单");
        assert!(!is_trusted_in(&store, &workspace), "未知版本不得授予信任");
        assert!(
            trust_in(&store, &workspace).is_err(),
            "不得静默覆盖未知版本清单"
        );

        let entries = (0..=MAX_TRUSTED_WORKSPACES)
            .map(|index| format!("\"ws-{index}\""))
            .collect::<Vec<_>>()
            .join(",");
        let oversized = format!("{{\"version\":1,\"workspaces\":[{entries}]}}");
        std::fs::write(&store, oversized).expect("写超限清单");
        assert!(!is_trusted_in(&store, &workspace), "超限清单不得授予信任");
        assert!(
            trust_in(&store, &workspace).is_err(),
            "超限清单不得继续写入"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }
}
