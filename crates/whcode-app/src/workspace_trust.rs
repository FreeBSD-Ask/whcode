//! # 统一工作区信任清单（ADR-125，2026-12-08）
//!
//! 收敛 F-01／F-02／F-04／F-05 的同一类缺陷（CWE-829）：**仓库作者控制的工作区配置
//! 不得自行决定凭据来源、进程命令与外送对象**。四类配置（模型剖面 `profiles.json`、
//! `.whcode/lsp.json`、`.whcode/webhooks.json`、`.whcode/shell.json`）只有在使用者
//! 于**工作区之外**显式登记后才生效；未登记一律 fail closed。
//!
//! 设计要点与 `whcode-mcp::trust`（2026-11-28 的先行实现）同构：
//! - 清单放用户配置目录（[`whcode_platform::paths::user_config_dir`]），不放在工作区内；
//! - 每条记录＝（工作区 canonical 键，配置种类，登记时配置内容的 SHA-256）；
//! - 内容一变（`git pull`／上游更新／本地编辑）即失信任，必须重新登记；
//! - 清单损坏、版本未知、超限、位于工作区内：一律视为未信任，且拒绝静默覆盖。
//!
//! 边界：本模块只读写信任清单，不解析被信任的配置、不启动进程、不触库。MCP 的既有
//! 清单（`trusted-workspaces.json`）保持不变——语义等价，暂不迁移（ADR-125 正负和解）。

use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use whcode_domain::{ErrorCode, WhError};

/// 信任清单文件名（用户配置目录下）。
pub const TRUST_FILE: &str = "whcode-trust.json";
/// 当前清单格式版本。
pub const TRUST_FILE_VERSION: u32 = 1;
/// 清单条目上限：超过即拒绝写入，避免无界增长。
pub const MAX_TRUST_ENTRIES: usize = 4096;
/// 清单文件字节上限（用户级文件也可能被破坏）。
pub const MAX_TRUST_FILE_BYTES: usize = 1024 * 1024;

/// 需要工作区信任的配置种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrustKind {
    /// 工作区根 `profiles.json`（模型剖面：端点与凭据来源）。
    Profiles,
    /// `.whcode/lsp.json`（语言服务器命令与参数）。
    Lsp,
    /// `.whcode/webhooks.json`（出站端点与令牌变量名）。
    Webhooks,
    /// `.whcode/shell.json`（shell 工具的 opt-in；免审批白名单另由用户级来源提供）。
    Shell,
}

impl TrustKind {
    /// 全部种类（状态命令与测试枚举用）。
    pub const ALL: [TrustKind; 4] = [
        TrustKind::Profiles,
        TrustKind::Lsp,
        TrustKind::Webhooks,
        TrustKind::Shell,
    ];

    /// 稳定名（JSON 与 CLI 共用）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TrustKind::Profiles => "profiles",
            TrustKind::Lsp => "lsp",
            TrustKind::Webhooks => "webhooks",
            TrustKind::Shell => "shell",
        }
    }

    /// 该种类配置文件相对工作区根的路径。
    #[must_use]
    pub fn config_relative_path(self) -> &'static str {
        match self {
            TrustKind::Profiles => "profiles.json",
            TrustKind::Lsp => ".whcode/lsp.json",
            TrustKind::Webhooks => ".whcode/webhooks.json",
            TrustKind::Shell => ".whcode/shell.json",
        }
    }
}

/// 一条信任记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TrustEntry {
    /// canonical path 的比较键。
    path: String,
    /// 配置种类（[`TrustKind::as_str`]）。
    kind: String,
    /// 登记时配置内容的 SHA-256。
    config_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct TrustFile {
    version: u32,
    entries: Vec<TrustEntry>,
}

impl Default for TrustFile {
    fn default() -> Self {
        Self {
            version: TRUST_FILE_VERSION,
            entries: Vec::new(),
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
                 %APPDATA%／XDG_CONFIG_HOME）；工作区配置保持未信任",
            )
        })
}

/// 工作区某类配置是否已登记信任。清单缺失、损坏、路径无法规范化、配置缺失或内容
/// 已变化时一律返回 `false`（fail closed）。
#[must_use]
pub fn is_trusted(workspace: &Path, kind: TrustKind) -> bool {
    match trust_file_path() {
        Ok(store) => is_trusted_in(&store, workspace, kind),
        Err(_) => false,
    }
}

/// 登记工作区某类配置的信任，返回写入的清单路径。
///
/// # Errors
///
/// 工作区路径无法规范化、目标配置不存在或不可读、用户配置目录不可用、清单损坏或
/// 写入失败时返回 [`WhError`]。
pub fn trust(workspace: &Path, kind: TrustKind) -> Result<PathBuf, WhError> {
    let store = trust_file_path()?;
    trust_in(&store, workspace, kind)?;
    Ok(store)
}

/// 撤销工作区某类配置的信任；返回是否真的移除了一条记录。
///
/// # Errors
///
/// 工作区路径解析失败、用户配置目录不可用、清单损坏或写入失败时返回 [`WhError`]。
pub fn untrust(workspace: &Path, kind: TrustKind) -> Result<bool, WhError> {
    let store = trust_file_path()?;
    untrust_in(&store, workspace, kind)
}

/// 工作区四类配置的信任状态（状态命令用；只读，不授予任何东西）。
#[must_use]
pub fn status(workspace: &Path) -> Vec<(TrustKind, bool)> {
    TrustKind::ALL
        .into_iter()
        .map(|kind| (kind, is_trusted(workspace, kind)))
        .collect()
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

/// 撤销信任用的键：工作区已删除/移动时无法 canonicalize 整个路径，但父目录通常仍
/// 存在——先规范化父目录再拼回文件名（与 MCP 清单同一处理）。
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
    let store_abs = std::path::absolute(store).unwrap_or_else(|_| store.to_path_buf());
    let workspace_abs = std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    // 走 `is_within`：调用方常把 canonicalize 的结果（Windows 带 `\\?\` 前缀）与
    // 绝对化的字面路径混用，直接 `starts_with` 会判成不同而放过工作区内的清单。
    whcode_platform::paths::is_within(&store_abs, &workspace_abs)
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

/// 读取目标配置文件并计算内容哈希；文件不存在返回 `Ok(None)`（正确的空：未配置）。
fn workspace_config_hash(workspace: &Path, kind: TrustKind) -> Result<Option<String>, WhError> {
    let path = workspace.join(kind.config_relative_path());
    read_bounded(&path, MAX_TRUST_FILE_BYTES)
        .map(|bytes| bytes.map(|bytes| config_hash(&bytes)))
        .map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("读取工作区配置失败 {}：{err}", path.display()),
            )
        })
}

/// 有界读取：先按元数据判大小，超限即拒绝（不把超大文件读进内存，NFR-215）。
fn read_bounded(path: &Path, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read as _;
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    if metadata.len() > limit as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("文件超过 {limit} 字节上限"),
        ));
    }
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("文件超过 {limit} 字节上限"),
        ));
    }
    Ok(Some(bytes))
}

fn read_store(store: &Path) -> Result<TrustFile, WhError> {
    let bytes = match read_bounded(store, MAX_TRUST_FILE_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(TrustFile::default()),
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!(
                    "工作区信任清单超过 {MAX_TRUST_FILE_BYTES} 字节上限，拒绝使用 {}",
                    store.display()
                ),
            ));
        }
        Err(err) => {
            return Err(WhError::new(
                ErrorCode::IoError,
                format!("读取工作区信任清单失败 {}：{err}", store.display()),
            ));
        }
    };
    if bytes.len() > MAX_TRUST_FILE_BYTES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "工作区信任清单超过 {MAX_TRUST_FILE_BYTES} 字节上限，拒绝使用 {}",
                store.display()
            ),
        ));
    }
    let parsed: TrustFile = serde_json::from_slice(&bytes).map_err(|err| {
        WhError::new(
            ErrorCode::ParseError,
            format!("工作区信任清单损坏，拒绝覆盖 {}：{err}", store.display()),
        )
    })?;
    if parsed.version == 0 || parsed.version > TRUST_FILE_VERSION {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "工作区信任清单版本 {} 不受支持，拒绝使用 {}（本版本支持 version=1..={TRUST_FILE_VERSION}）",
                parsed.version,
                store.display()
            ),
        ));
    }
    if parsed.entries.len() > MAX_TRUST_ENTRIES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "工作区信任清单条目 {} 超过上限 {MAX_TRUST_ENTRIES}，拒绝使用 {}",
                parsed.entries.len(),
                store.display()
            ),
        ));
    }
    Ok(TrustFile {
        version: TRUST_FILE_VERSION,
        entries: parsed.entries,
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
            format!("序列化工作区信任清单失败：{err}"),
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
                    format!("写入工作区信任清单失败 {}：{err}", tmp.display()),
                ));
            }
        }
    };
    if let Err(err) = handle.write_all(&body).and_then(|()| handle.sync_all()) {
        let _cleanup = std::fs::remove_file(&tmp);
        return Err(WhError::new(
            ErrorCode::IoError,
            format!("写入工作区信任清单失败 {}：{err}", tmp.display()),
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
                    format!("替换工作区信任清单失败 {}：{err}", store.display()),
                )
            })?;
            std::fs::rename(&tmp, store).map_err(|err| {
                let _cleanup = std::fs::remove_file(&tmp);
                WhError::new(
                    ErrorCode::IoError,
                    format!("落盘工作区信任清单失败 {}：{err}", store.display()),
                )
            })
        }
        Err(err) => {
            let _cleanup = std::fs::remove_file(&tmp);
            Err(WhError::new(
                ErrorCode::IoError,
                format!("落盘工作区信任清单失败 {}：{err}", store.display()),
            ))
        }
    }
}

/// 指定清单文件时的信任判断（测试与显式路径复用）。
#[must_use]
pub fn is_trusted_in(store: &Path, workspace: &Path, kind: TrustKind) -> bool {
    let Ok(canonical) = workspace.canonicalize() else {
        return false;
    };
    // 清单位于工作区内时，仓库可以自带清单给自己授权；一律 fail closed。
    if store_inside_workspace(store, &canonical) {
        return false;
    }
    let key = whcode_platform::paths::path_key(&canonical);
    let Ok(file) = read_store(store) else {
        return false;
    };
    let Some(entry) = file
        .entries
        .iter()
        .find(|entry| entry.path == key && entry.kind == kind.as_str())
    else {
        return false;
    };
    if entry.config_sha256.is_empty() {
        return false;
    }
    let Ok(Some(hash)) = workspace_config_hash(&canonical, kind) else {
        return false;
    };
    entry.config_sha256 == hash
}

/// 指定清单文件时登记信任。
///
/// # Errors
///
/// 与 [`trust`] 相同。
pub fn trust_in(store: &Path, workspace: &Path, kind: TrustKind) -> Result<(), WhError> {
    let key = canonical_key(workspace)?;
    if store_inside_workspace(store, workspace) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "信任清单不得位于工作区内：仓库不能给自己授权",
        ));
    }
    let Some(hash) = workspace_config_hash(workspace, kind)? else {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!(
                "工作区没有 {}，无法登记信任：{}",
                kind.config_relative_path(),
                workspace.display()
            ),
        ));
    };
    let mut file = read_store(store)?;
    if let Some(entry) = file
        .entries
        .iter_mut()
        .find(|entry| entry.path == key && entry.kind == kind.as_str())
    {
        if entry.config_sha256 == hash {
            return Ok(());
        }
        // 仍被信任但内容已变：更新哈希，等价于对当前内容重新确认。
        entry.config_sha256 = hash;
        file.version = TRUST_FILE_VERSION;
        return write_store(store, &file);
    }
    if file.entries.len() >= MAX_TRUST_ENTRIES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("工作区信任清单已达 {MAX_TRUST_ENTRIES} 条上限，拒绝继续写入"),
        ));
    }
    file.entries.push(TrustEntry {
        path: key,
        kind: kind.as_str().to_string(),
        config_sha256: hash,
    });
    file.entries
        .sort_by(|left, right| (&left.path, &left.kind).cmp(&(&right.path, &right.kind)));
    file.version = TRUST_FILE_VERSION;
    write_store(store, &file)
}

/// 指定清单文件时撤销信任。
///
/// # Errors
///
/// 与 [`untrust`] 相同。
pub fn untrust_in(store: &Path, workspace: &Path, kind: TrustKind) -> Result<bool, WhError> {
    let key = untrust_key(workspace)?;
    if store_inside_workspace(store, workspace) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "信任清单不得位于工作区内：拒绝从工作区内的清单撤销",
        ));
    }
    let mut file = read_store(store)?;
    let before = file.entries.len();
    file.entries
        .retain(|entry| !(entry.path == key && entry.kind == kind.as_str()));
    if file.entries.len() == before {
        return Ok(false);
    }
    file.version = TRUST_FILE_VERSION;
    write_store(store, &file)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(_name: &str) -> std::path::PathBuf {
        let dir = whcode_platform::testing::temp_dir_path("whcode-trust").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建工作区");
        dir
    }

    fn temp_store(_name: &str) -> std::path::PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-trust-store").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建清单目录");
        dir.join("whcode-trust.json")
    }

    fn write_profiles(workspace: &Path, body: &[u8]) {
        std::fs::write(workspace.join("profiles.json"), body).expect("写剖面");
    }

    fn write_lsp(workspace: &Path, body: &[u8]) {
        let dir = workspace.join(".whcode");
        std::fs::create_dir_all(&dir).expect("建配置目录");
        std::fs::write(dir.join("lsp.json"), body).expect("写配置");
    }

    #[test]
    fn untrusted_until_explicitly_trusted_and_kind_scoped() {
        let workspace = temp_workspace("roundtrip");
        let store = temp_store("roundtrip");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        write_lsp(&workspace, br#"{"servers":[]}"#);
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Lsp));

        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记 profiles");
        assert!(is_trusted_in(&store, &workspace, TrustKind::Profiles));
        assert!(
            !is_trusted_in(&store, &workspace, TrustKind::Lsp),
            "信任按种类隔离，不得连带"
        );

        trust_in(&store, &workspace, TrustKind::Lsp).expect("登记 lsp");
        assert!(is_trusted_in(&store, &workspace, TrustKind::Lsp));

        assert!(untrust_in(&store, &workspace, TrustKind::Lsp).expect("撤销"));
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Lsp));
        assert!(
            is_trusted_in(&store, &workspace, TrustKind::Profiles),
            "撤销一类不得影响其他类"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn config_change_requires_retrust() {
        let workspace = temp_workspace("config-change");
        let store = temp_store("config-change");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记");
        write_profiles(&workspace, br#"{"profiles":[{"name":"x"}]}"#);
        assert!(
            !is_trusted_in(&store, &workspace, TrustKind::Profiles),
            "配置内容变化必须失效"
        );
        trust_in(&store, &workspace, TrustKind::Profiles).expect("重新登记");
        assert!(is_trusted_in(&store, &workspace, TrustKind::Profiles));
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn missing_config_cannot_be_trusted() {
        let workspace = temp_workspace("missing");
        let store = temp_store("missing");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Webhooks)
                .expect_err("没有配置不得登记信任")
                .code,
            ErrorCode::InvalidState,
            "没有配置不得登记信任"
        );
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Webhooks));
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn store_inside_workspace_is_rejected() {
        let workspace = temp_workspace("inside");
        let store = workspace.join("whcode-trust.json");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("工作区内的清单不得给自己授权")
                .code,
            ErrorCode::InvalidState,
            "工作区内的清单不得给自己授权"
        );
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn corrupt_store_fails_closed_and_is_not_overwritten() {
        let workspace = temp_workspace("corrupt");
        let store = temp_store("corrupt");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        std::fs::write(&store, b"{not json").expect("写坏清单");
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("不得静默覆盖损坏清单")
                .code,
            ErrorCode::ParseError,
            "不得静默覆盖损坏清单"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn untrust_succeeds_after_workspace_is_removed() {
        let workspace = temp_workspace("removed");
        let store = temp_store("removed");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记");
        std::fs::remove_dir_all(&workspace).expect("删除工作区");
        assert!(
            untrust_in(&store, &workspace, TrustKind::Profiles).expect("删除后仍可撤销"),
            "旧条目应被移除，避免同路径复用后自动信任"
        );
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn status_reports_all_kinds_fail_closed() {
        let workspace = temp_workspace("status");
        let store = temp_store("status");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记");
        let rows = TrustKind::ALL
            .into_iter()
            .map(|kind| (kind, is_trusted_in(&store, &workspace, kind)))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 4);
        assert!(
            rows.iter()
                .any(|(kind, ok)| *kind == TrustKind::Profiles && *ok)
        );
        assert!(
            rows.iter()
                .filter(|(kind, _)| *kind != TrustKind::Profiles)
                .all(|(_, ok)| !*ok),
            "未登记的种类必须未信任"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn store_inside_workspace_is_ignored_even_with_matching_entry() {
        // `is_trusted_in` 传的是 canonicalize 结果（Windows 带 `\\?\` 前缀），而清单
        // 路径常来自绝对化的字面值：守卫必须仍认出“在工作区内”，否则仓库自带清单
        // 就能给自己授权（2026-12-26 由 workspace_auth 测试发现的同类缺陷）。
        let workspace = temp_workspace("inside-copy");
        let store = temp_store("inside-copy");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记");
        let canonical = workspace.canonicalize().expect("规范化工作区");
        let inside = canonical.join("whcode-trust.json");
        std::fs::copy(&store, &inside).expect("把清单搬进工作区");
        assert!(
            !is_trusted_in(&inside, &canonical, TrustKind::Profiles),
            "工作区内的清单即使条目匹配也不得生效"
        );
        assert_eq!(
            trust_in(&inside, &canonical, TrustKind::Profiles)
                .expect_err("工作区内的清单不得登记")
                .code,
            ErrorCode::InvalidState
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn shell_kind_reads_its_own_config_path() {
        let workspace = temp_workspace("shell");
        let store = temp_store("shell");
        let config_dir = workspace.join(".whcode");
        std::fs::create_dir_all(&config_dir).expect("建配置目录");
        std::fs::write(config_dir.join("shell.json"), br#"{"enabled":true}"#).expect("写配置");
        trust_in(&store, &workspace, TrustKind::Shell).expect("登记 shell");
        assert!(is_trusted_in(&store, &workspace, TrustKind::Shell));
        assert!(
            !is_trusted_in(&store, &workspace, TrustKind::Profiles),
            "shell 信任不得连带其他种类"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn repeated_trust_with_unchanged_content_is_idempotent() {
        let workspace = temp_workspace("idempotent");
        let store = temp_store("idempotent");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("首次登记");
        let first = std::fs::read_to_string(&store).expect("读清单");
        trust_in(&store, &workspace, TrustKind::Profiles).expect("重复登记");
        let second = std::fs::read_to_string(&store).expect("读清单");
        assert_eq!(first, second, "内容未变的重复登记不得改写清单");
        assert_eq!(read_store(&store).expect("解析").entries.len(), 1);
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn missing_workspace_path_fails_closed() {
        let workspace = temp_workspace("gone");
        let store = temp_store("gone");
        std::fs::remove_dir_all(&workspace).expect("删除工作区");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("不存在的路径不得登记信任")
                .code,
            ErrorCode::IoError
        );
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn relative_missing_workspace_is_normalized_lexically() {
        // 撤销信任允许工作区已不存在：相对路径走 `lexical_absolute`（含 `.` 与 `..` 归一）。
        let store = temp_store("relative");
        let relative = Path::new("./whcode-trust-missing/../whcode-trust-missing");
        assert!(
            !untrust_in(&store, relative, TrustKind::Profiles).expect("无条目不算失败"),
            "清单里没有该键时返回 false"
        );
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn unreadable_config_surfaces_io_error() {
        let workspace = temp_workspace("unreadable");
        let store = temp_store("unreadable");
        // 用目录冒充配置文件：读取必然失败，不得当成“内容为空”而登记信任。
        std::fs::create_dir_all(workspace.join("profiles.json")).expect("以目录冒充配置");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("配置不可读")
                .code,
            ErrorCode::IoError
        );
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn oversize_config_is_rejected() {
        let workspace = temp_workspace("oversize-config");
        let store = temp_store("oversize-config");
        let big = vec![b'x'; MAX_TRUST_FILE_BYTES + 1];
        write_profiles(&workspace, &big);
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("配置超过字节上限")
                .code,
            ErrorCode::IoError
        );
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn oversize_store_is_rejected_as_parse_error() {
        let workspace = temp_workspace("oversize-store");
        let store = temp_store("oversize-store");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        std::fs::write(&store, vec![b'x'; MAX_TRUST_FILE_BYTES + 1]).expect("写超限清单");
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("清单超过字节上限")
                .code,
            ErrorCode::ParseError
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn unsupported_version_and_entry_overflow_are_rejected() {
        let workspace = temp_workspace("store-limits");
        let store = temp_store("store-limits");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        std::fs::write(&store, br#"{"version":999,"entries":[]}"#).expect("写未知版本");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("版本不受支持")
                .code,
            ErrorCode::ParseError
        );
        std::fs::write(&store, overflow_store(MAX_TRUST_ENTRIES + 1)).expect("写超限清单");
        assert!(!is_trusted_in(&store, &workspace, TrustKind::Profiles));
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("条目超过上限")
                .code,
            ErrorCode::ParseError
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn full_store_refuses_new_entries_but_allows_existing() {
        let workspace = temp_workspace("store-full");
        let store = temp_store("store-full");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("先登记本工作区");
        // 补满到上限：其余键是别的工作区，不参与本工作区判定。
        let mut file = read_store(&store).expect("读清单");
        while file.entries.len() < MAX_TRUST_ENTRIES {
            file.entries.push(TrustEntry {
                path: format!("filler-{}", file.entries.len()),
                kind: TrustKind::Profiles.as_str().to_string(),
                config_sha256: "h".to_string(),
            });
        }
        write_store(&store, &file).expect("写满清单");
        assert!(is_trusted_in(&store, &workspace, TrustKind::Profiles));
        // 已存在的条目可更新哈希（重新确认），不占用新名额。
        write_profiles(&workspace, br#"{"profiles":[{"name":"y"}]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("满清单仍可重新确认");
        // 新种类占新名额：满清单必须拒绝，而不是静默截断。
        let config_dir = workspace.join(".whcode");
        std::fs::create_dir_all(&config_dir).expect("建配置目录");
        std::fs::write(config_dir.join("lsp.json"), br#"{"servers":[]}"#).expect("写配置");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Lsp)
                .expect_err("满清单不得再追加")
                .code,
            ErrorCode::InvalidState
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn empty_or_mismatched_hash_fails_closed() {
        let workspace = temp_workspace("hash");
        let store = temp_store("hash");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        trust_in(&store, &workspace, TrustKind::Profiles).expect("登记");
        let mut file = read_store(&store).expect("读清单");
        file.entries[0].config_sha256.clear();
        write_store(&store, &file).expect("写空哈希清单");
        assert!(
            !is_trusted_in(&store, &workspace, TrustKind::Profiles),
            "空哈希不得视为已信任"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn untrust_without_entry_and_inside_workspace_are_reported() {
        let workspace = temp_workspace("untrust-edges");
        let store = temp_store("untrust-edges");
        assert!(
            !untrust_in(&store, &workspace, TrustKind::Profiles).expect("无条目"),
            "没有条目时返回 false"
        );
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        assert_eq!(
            untrust_in(
                &workspace.join("whcode-trust.json"),
                &workspace,
                TrustKind::Profiles
            )
            .expect_err("工作区内的清单不得撤销")
            .code,
            ErrorCode::InvalidState
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(store.parent().expect("清单目录"));
    }

    #[test]
    fn store_parent_that_is_a_file_is_reported() {
        let workspace = temp_workspace("store-parent");
        write_profiles(&workspace, br#"{"profiles":[]}"#);
        let blocker = whcode_platform::testing::temp_file_path("whcode-trust-blocker", "")
            .expect("创建临时路径");
        let _cleanup = std::fs::remove_dir_all(&blocker);
        std::fs::write(&blocker, b"x").expect("占位文件");
        let store = blocker.join("whcode-trust.json");
        assert_eq!(
            trust_in(&store, &workspace, TrustKind::Profiles)
                .expect_err("父路径是文件，无法建目录")
                .code,
            ErrorCode::IoError
        );
        let _cleanup = std::fs::remove_file(&blocker);
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    /// 构造 `count` 条互不相同条目的清单 JSON（超限与满清单用例共用）。
    fn overflow_store(count: usize) -> Vec<u8> {
        let mut text = String::from("{\"version\":1,\"entries\":[");
        for index in 0..count {
            if index > 0 {
                text.push(',');
            }
            text.push_str(&format!(
                "{{\"path\":\"filler-{index}\",\"kind\":\"profiles\",\"config_sha256\":\"h\"}}"
            ));
        }
        text.push_str("]}");
        text.into_bytes()
    }
}
