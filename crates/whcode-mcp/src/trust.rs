//! 工作区 MCP 信任清单（2026-11-28，CWE-829；2026-11-29 绑定配置内容）。
//!
//! 工作区 `.whcode/mcp.json` 由仓库作者控制。只有使用者在工作区之外显式登记后，
//! 其中的服务器命令才允许被启动；未登记时 [`is_trusted`] 返回 `false`，调用方必须
//! fail closed。清单放在用户配置目录（[`whcode_platform::paths::user_config_dir`]），
//! 不放在工作区内，避免仓库自带文件给自己授权。
//!
//! 信任条目同时记录 `mcp.json` 的 SHA-256：登记后 `git pull` 或上游更新替换配置时，
//! 哈希不匹配即视为未信任，必须重新执行 `whcode mcp trust`。

use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use whcode_domain::{ErrorCode, WhError};

/// 信任清单文件名（用户配置目录下）。
pub const TRUST_FILE: &str = "trusted-workspaces.json";
/// 当前清单格式版本。
pub const TRUST_FILE_VERSION: u32 = 2;
/// 清单条目上限：超过即拒绝写入，避免无界增长。
pub const MAX_TRUSTED_WORKSPACES: usize = 4096;
/// 清单文件字节上限（用户级文件也可能被破坏）。
pub const MAX_TRUST_FILE_BYTES: usize = 1024 * 1024;

/// 一条信任记录：工作区 canonical path 与登记时配置内容的 SHA-256。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TrustEntry {
    /// canonical path 的比较键。
    path: String,
    /// 登记时 `.whcode/mcp.json` 的 SHA-256；空串表示旧版 v1 记录，视为未信任。
    config_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct TrustFile {
    version: u32,
    workspaces: Vec<TrustEntry>,
}

impl Default for TrustFile {
    fn default() -> Self {
        Self {
            version: TRUST_FILE_VERSION,
            workspaces: Vec::new(),
        }
    }
}

/// 兼容 v1（仅 path 字符串）与 v2（path + hash 对象）的读取形态。
#[derive(Deserialize)]
#[serde(untagged)]
enum RawEntry {
    V2(TrustEntry),
    V1(String),
}

#[derive(Deserialize)]
struct RawTrustFile {
    version: u32,
    workspaces: Vec<RawEntry>,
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

/// 工作区是否已登记信任。清单缺失、损坏、路径无法规范化或配置内容已变化时一律返回 `false`。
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
/// 工作区路径无法规范化、没有 `.whcode/mcp.json`、用户配置目录不可用、清单损坏或
/// 写入失败时返回 [`WhError`]。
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

fn lexical_absolute(path: &Path) -> Result<PathBuf, WhError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("无法确定当前目录以解析 {}：{err}", path.display()),
                )
            })?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

/// 撤销信任用的键：工作区已删除/移动时无法 canonicalize 整个路径，但父目录
/// 通常仍存在——先规范化父目录再拼回文件名，才能与登记时的 canonical 键一致
/// （Windows 短路径、FreeBSD 临时目录符号链接都会让纯词法键与 canonical 键不同）。
fn untrust_key(workspace: &Path) -> Result<String, WhError> {
    match workspace.canonicalize() {
        Ok(canonical) => Ok(whcode_platform::paths::path_key(&canonical)),
        Err(_) => {
            let absolute = lexical_absolute(workspace)?;
            let resolved_parent = absolute
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .and_then(|parent| absolute.file_name().map(|name| parent.join(name)));
            let key_path = resolved_parent.unwrap_or(absolute);
            Ok(whcode_platform::paths::path_key(&key_path))
        }
    }
}

fn store_inside_workspace(store: &Path, workspace: &Path) -> bool {
    // 两边都先取词法绝对路径，避免 target 不存在时 canonicalize 失败后
    // 退回相对路径，导致 starts_with 比较失效。
    let store_abs = std::path::absolute(store).unwrap_or_else(|_| store.to_path_buf());
    let workspace_abs = std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    store_abs.starts_with(workspace_abs)
}

fn config_hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn workspace_config_hash(workspace: &Path) -> Result<Option<String>, WhError> {
    match crate::config::McpConfig::read_bytes(workspace)? {
        Some(bytes) => Ok(Some(config_hash(&bytes))),
        None => Ok(None),
    }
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
    if bytes.len() > MAX_TRUST_FILE_BYTES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 信任清单超过 {MAX_TRUST_FILE_BYTES} 字节上限，拒绝使用 {}",
                store.display()
            ),
        ));
    }
    let raw: RawTrustFile = serde_json::from_slice(&bytes).map_err(|err| {
        WhError::new(
            ErrorCode::ParseError,
            format!("MCP 信任清单损坏，拒绝覆盖 {}：{err}", store.display()),
        )
    })?;
    if raw.version == 0 || raw.version > TRUST_FILE_VERSION {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 信任清单版本 {} 不受支持，拒绝使用 {}（本版本支持 version=1..={TRUST_FILE_VERSION}）",
                raw.version,
                store.display()
            ),
        ));
    }
    if raw.workspaces.len() > MAX_TRUSTED_WORKSPACES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 信任清单条目 {} 超过上限 {MAX_TRUSTED_WORKSPACES}，拒绝使用 {}",
                raw.workspaces.len(),
                store.display()
            ),
        ));
    }
    let workspaces = raw
        .workspaces
        .into_iter()
        .map(|entry| match entry {
            RawEntry::V2(entry) => entry,
            // v1 只有 path，没有内容哈希；保留条目但视为未信任，等待重新 trust。
            RawEntry::V1(path) => TrustEntry {
                path,
                config_sha256: String::new(),
            },
        })
        .collect();
    Ok(TrustFile {
        version: TRUST_FILE_VERSION,
        workspaces,
    })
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
    let mut tmp = store.with_extension(format!("json.tmp.{}", std::process::id()));
    let mut suffix = 0u32;
    let mut handle = loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(handle) => break handle,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && suffix < 32 => {
                suffix += 1;
                tmp = store.with_extension(format!("json.tmp.{}.{}", std::process::id(), suffix));
            }
            Err(err) => {
                return Err(WhError::new(
                    ErrorCode::IoError,
                    format!("写入 MCP 信任清单失败 {}：{err}", tmp.display()),
                ));
            }
        }
    };
    if let Err(err) = handle.write_all(&body).and_then(|()| handle.sync_all()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(WhError::new(
            ErrorCode::IoError,
            format!("写入 MCP 信任清单失败 {}：{err}", tmp.display()),
        ));
    }
    drop(handle);
    match std::fs::rename(&tmp, store) {
        Ok(()) => Ok(()),
        // Windows 的 rename 不覆盖既有目标：失败时再移除替换；中间缺失即 fail closed。
        Err(_) if store.exists() => {
            std::fs::remove_file(store).map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("替换 MCP 信任清单失败 {}：{err}", store.display()),
                )
            })?;
            std::fs::rename(&tmp, store).map_err(|err| {
                let _ = std::fs::remove_file(&tmp);
                WhError::new(
                    ErrorCode::IoError,
                    format!("落盘 MCP 信任清单失败 {}：{err}", store.display()),
                )
            })
        }
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(WhError::new(
                ErrorCode::IoError,
                format!("落盘 MCP 信任清单失败 {}：{err}", store.display()),
            ))
        }
    }
}

/// 指定清单文件时的信任判断（测试与显式路径复用）。
#[must_use]
pub fn is_trusted_in(store: &Path, workspace: &Path) -> bool {
    let Ok(canonical) = workspace.canonicalize() else {
        return false;
    };
    is_trusted_key_in(store, &canonical)
}

/// canonical workspace 已解析时的信任判断。
#[must_use]
pub fn is_trusted_key_in(store: &Path, canonical_workspace: &Path) -> bool {
    // 清单位于工作区内时，仓库可以自带清单给自己授权；一律 fail closed。
    if store_inside_workspace(store, canonical_workspace) {
        return false;
    }
    let key = whcode_platform::paths::path_key(canonical_workspace);
    let Ok(file) = read_store(store) else {
        return false;
    };
    let Some(entry) = file.workspaces.iter().find(|entry| entry.path == key) else {
        return false;
    };
    // v1 记录没有内容哈希，不能据此授予信任。
    if entry.config_sha256.is_empty() {
        return false;
    }
    let Ok(Some(hash)) = workspace_config_hash(canonical_workspace) else {
        return false;
    };
    entry.config_sha256 == hash
}

/// 指定清单文件时登记信任。
///
/// # Errors
///
/// 与 [`trust`] 相同。
pub fn trust_in(store: &Path, workspace: &Path) -> Result<(), WhError> {
    let key = canonical_key(workspace)?;
    if store_inside_workspace(store, workspace) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "信任清单不得位于工作区内：仓库不能给自己授权",
        ));
    }
    let Some(hash) = workspace_config_hash(workspace)? else {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!(
                "工作区没有 {}，无法登记信任：{}",
                crate::config::CONFIG_PATH,
                workspace.display()
            ),
        ));
    };
    let mut file = read_store(store)?;
    if let Some(entry) = file.workspaces.iter_mut().find(|entry| entry.path == key) {
        if entry.config_sha256 == hash {
            return Ok(());
        }
        // 工作区仍被信任，但配置内容已变：更新哈希，等价于对当前内容重新确认。
        entry.config_sha256 = hash;
        file.version = TRUST_FILE_VERSION;
        return write_store(store, &file);
    }
    if file.workspaces.len() >= MAX_TRUSTED_WORKSPACES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("MCP 信任清单已达 {MAX_TRUSTED_WORKSPACES} 条上限，拒绝继续写入"),
        ));
    }
    file.workspaces.push(TrustEntry {
        path: key,
        config_sha256: hash,
    });
    file.workspaces
        .sort_by(|left, right| left.path.cmp(&right.path));
    file.version = TRUST_FILE_VERSION;
    write_store(store, &file)
}

/// 指定清单文件时撤销信任。
///
/// # Errors
///
/// 与 [`untrust`] 相同。
pub fn untrust_in(store: &Path, workspace: &Path) -> Result<bool, WhError> {
    let key = untrust_key(workspace)?;
    if store_inside_workspace(store, workspace) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "信任清单不得位于工作区内：拒绝从工作区内的清单撤销",
        ));
    }
    let mut file = read_store(store)?;
    let before = file.workspaces.len();
    file.workspaces.retain(|entry| entry.path != key);
    if file.workspaces.len() == before {
        return Ok(false);
    }
    file.version = TRUST_FILE_VERSION;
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

    fn temp_store(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("whcode-mcp-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建清单目录");
        dir.join("trust-store.json")
    }

    fn cleanup_store(store: &Path) {
        if let Some(parent) = store.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    fn write_config(workspace: &Path, body: &[u8]) {
        let cfg_dir = workspace.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建配置目录");
        std::fs::write(cfg_dir.join("mcp.json"), body).expect("写配置");
    }

    #[test]
    fn workspace_is_untrusted_until_explicitly_trusted() {
        let workspace = temp_workspace("roundtrip");
        let store = temp_store("roundtrip");
        write_config(&workspace, br#"{"servers":[]}"#);
        assert!(!is_trusted_in(&store, &workspace), "默认必须未信任");
        trust_in(&store, &workspace).expect("登记信任");
        assert!(is_trusted_in(&store, &workspace), "登记后应信任");
        assert!(untrust_in(&store, &workspace).expect("撤销信任"));
        assert!(!is_trusted_in(&store, &workspace), "撤销后必须未信任");
        assert!(!untrust_in(&store, &workspace).expect("重复撤销不报错"));
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn untrust_succeeds_after_workspace_is_removed() {
        let workspace = temp_workspace("removed");
        let store = temp_store("removed");
        write_config(&workspace, br#"{"servers":[]}"#);
        trust_in(&store, &workspace).expect("登记信任");
        std::fs::remove_dir_all(&workspace).expect("删除工作区");
        assert!(
            untrust_in(&store, &workspace).expect("删除后仍应能撤销旧条目"),
            "旧条目应被移除，避免同路径复用后自动信任"
        );
        cleanup_store(&store);
    }

    #[test]
    fn store_inside_workspace_is_rejected() {
        let workspace = temp_workspace("inside");
        let store = workspace.join("trust-store.json");
        assert!(
            trust_in(&store, &workspace).is_err(),
            "工作区内的清单不得给自己授权"
        );
        assert!(!is_trusted_in(&store, &workspace));
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn config_change_requires_retrust() {
        let workspace = temp_workspace("config-change");
        let store = temp_store("config-change");
        write_config(&workspace, br#"{"servers":[]}"#);
        trust_in(&store, &workspace).expect("登记信任");
        assert!(is_trusted_in(&store, &workspace));
        // 内容变化（如 git pull 替换 mcp.json）必须使信任失效。
        write_config(&workspace, br#"{"servers":[{"name":"x","command":"c"}]}"#);
        assert!(!is_trusted_in(&store, &workspace), "配置变化必须失效");
        trust_in(&store, &workspace).expect("重新登记新内容");
        assert!(is_trusted_in(&store, &workspace), "重新登记后应信任");
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn corrupt_store_fails_closed_and_is_not_overwritten() {
        let workspace = temp_workspace("corrupt");
        let store = temp_store("corrupt");
        write_config(&workspace, br#"{"servers":[]}"#);
        std::fs::write(&store, b"{not json").expect("写坏清单");
        assert!(!is_trusted_in(&store, &workspace), "损坏清单不得授予信任");
        assert!(
            trust_in(&store, &workspace).is_err(),
            "不得静默覆盖损坏清单"
        );
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn missing_workspace_is_not_trusted() {
        let workspace = temp_workspace("missing");
        let store = temp_store("missing");
        let missing = workspace.join("does-not-exist");
        assert!(!is_trusted_in(&store, &missing));
        assert!(trust_in(&store, &missing).is_err(), "不存在的路径不得登记");
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn trust_requires_workspace_config() {
        let workspace = temp_workspace("no-config");
        let store = temp_store("no-config");
        let err = trust_in(&store, &workspace).expect_err("没有配置不得登记信任");
        assert!(err.message.contains("没有"), "指名缺配置：{err}");
        assert!(!is_trusted_in(&store, &workspace));
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn v1_store_requires_retrust() {
        let workspace = temp_workspace("v1");
        let store = temp_store("v1");
        write_config(&workspace, br#"{"servers":[]}"#);
        let key = canonical_key(&workspace).expect("规范化");
        let v1 = format!(
            "{{\"version\":1,\"workspaces\":[{}]}}",
            serde_json::to_string(&key).expect("序列化")
        );
        std::fs::write(&store, v1).expect("写 v1 清单");
        assert!(!is_trusted_in(&store, &workspace), "v1 记录不得授予信任");
        trust_in(&store, &workspace).expect("重新登记");
        assert!(is_trusted_in(&store, &workspace));
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&store).expect("读清单")).expect("解析清单");
        assert_eq!(
            stored["version"].as_u64(),
            Some(u64::from(TRUST_FILE_VERSION)),
            "应升级到 v2"
        );
        assert!(
            stored["workspaces"][0]["config_sha256"]
                .as_str()
                .is_some_and(|hash| !hash.is_empty()),
            "应记录配置哈希"
        );
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn unsupported_version_and_oversized_store_fail_closed() {
        let workspace = temp_workspace("version");
        let store = temp_store("version");
        write_config(&workspace, br#"{"servers":[]}"#);
        std::fs::write(&store, br#"{"version":99,"workspaces":[]}"#).expect("写未知版本清单");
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
        cleanup_store(&store);
        let _ = std::fs::remove_dir_all(&workspace);
    }
}
