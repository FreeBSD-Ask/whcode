//! # 工作区自授权状态的可信来源（ADR-135）
//!
//! **问题**：`hook_trust`、`approval_rules` 与 `PermissionModeChanged`（yolo）决定
//! “是否跳过审批、是否自动执行进程”，却存放在工作区 DuckDB 内。工作区数据库位于仓库
//! 目录（`<workspace>/whcode.duckdb`），恶意仓库可以自带一个已授权的数据库，
//! 使用户在打开仓库后即自动批准工具、执行 Hook 或进入 yolo（CWE-829／CWE-15）。
//!
//! **决策**：授权状态归使用者所有，存放在用户配置目录 `workspace-auth/` 下
//! （每个工作区一个 JSON 文件，按 canonical 键的摘要命名）；工作区库中的同名行与
//! 事件只作为审计／导出数据，**不参与授权判定**。设计模型与 `whcode-mcp::trust`、
//! `workspace_trust`（ADR-125）同构：清单在工作区之外、损坏即 fail closed、
//! 键为规范化路径。
//!
//! 边界：本模块只读写用户级清单，不触工作区库、不解析 Hook 配置、不判定能力。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use whcode_domain::{ErrorCode, WhError};

/// 授权清单目录名（用户配置目录下，每工作区一个文件）。
pub const AUTH_DIR: &str = "workspace-auth";
/// 系统临时目录下的清单目录名（仅测试与一次性会话）：带 `whcode-` 前缀，
/// 由 `whcode-xtask clean --scope temp` 随测试残留一并回收（A31-19）。
pub const TEMP_AUTH_DIR: &str = "whcode-workspace-auth";
/// 当前清单格式版本。
pub const AUTH_FILE_VERSION: u32 = 1;
/// 清单文件字节上限（用户级文件也可能被破坏）。
pub const MAX_AUTH_FILE_BYTES: usize = 1024 * 1024;
/// 记录的工作区数量上限。
pub const MAX_WORKSPACES: usize = 4096;
/// 单个工作区的 Hook 信任条数上限（与 `whcode_store::hook_trust::MAX_TRUST_ROWS` 同值）。
pub const MAX_HOOK_TRUST: usize = 64;
/// 单个工作区的审批规则条数上限（与 `whcode_store::approval_rules::MAX_APPROVAL_RULES` 同值）。
pub const MAX_APPROVAL_RULES: usize = 256;
/// 单个工作区的权限模式条数上限（每个会话至多一条）。
pub const MAX_PERMISSION_MODES: usize = 4096;
/// Hook ID 字符上限。
pub const MAX_HOOK_ID_LEN: usize = 128;
/// 工具名／会话 ID 字符上限。
pub const MAX_KEY_LEN: usize = 128;

/// 一条 Hook 信任绑定（ID ＋ 定义指纹）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookTrustEntry {
    /// Hook ID。
    pub hook_id: String,
    /// 定义指纹（64 位十六进制）。
    pub fingerprint: String,
}

/// 一个工作区的授权状态。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceAuth {
    /// Hook 信任（按 ID 唯一）。
    pub hook_trust: Vec<HookTrustEntry>,
    /// 工具审批规则（工具名 → `allow`／`deny`）。
    pub approval_rules: std::collections::BTreeMap<String, String>,
    /// 会话权限模式（会话 ID → `ask`／`yolo`）。
    pub permission_modes: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthFile {
    version: u32,
    workspaces: std::collections::BTreeMap<String, WorkspaceAuth>,
}

impl Default for AuthFile {
    fn default() -> Self {
        Self {
            version: AUTH_FILE_VERSION,
            workspaces: std::collections::BTreeMap::new(),
        }
    }
}

/// 进程内的内存授权表：用于没有工作区路径的内存数据库（测试与嵌入式场景）。
///
/// 键为调试格式的线程 ID：测试夹具每个线程一个数据库，互不串扰；生产环境总是
/// 有文件路径，不使用此表。
static MEMORY_AUTH: Mutex<std::collections::BTreeMap<String, WorkspaceAuth>> =
    Mutex::new(std::collections::BTreeMap::new());

fn auth_err(context: &str, err: impl std::fmt::Display) -> WhError {
    WhError::new(
        ErrorCode::IoError,
        format!("工作区授权清单{context}：{err}"),
    )
}

fn invalid(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 一个工作区的授权清单句柄。
#[derive(Debug, Clone)]
pub struct WorkspaceAuthStore {
    /// 清单文件路径；`None` 表示内存后端（无工作区路径的内存数据库）。
    path: Option<PathBuf>,
    /// canonical 工作区比较键。
    key: String,
}

impl WorkspaceAuthStore {
    /// 由工作区连接构造：库文件所在目录即工作区根。
    ///
    /// # Errors
    ///
    /// 无法确定用户配置目录时返回 `invalid_state`（调用方据此 fail closed）。
    pub fn for_connection(conn: &duckdb::Connection) -> Result<Self, WhError> {
        // 内存数据库的 `path()` 是 `None` 或空串：没有工作区可绑定，走内存后端。
        match conn
            .path()
            .filter(|path| !path.as_os_str().is_empty())
            .and_then(|path| {
                path.parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
            }) {
            Some(workspace) => {
                let canonical = workspace.canonicalize().map_err(|err| {
                    WhError::new(
                        ErrorCode::IoError,
                        format!("工作区路径无法规范化：{}：{err}", workspace.display()),
                    )
                })?;
                let path = default_store_path(&canonical)?;
                Self::at(path, &canonical)
            }
            None => Ok(Self::memory()),
        }
    }

    /// 显式清单路径与工作区（测试与迁移工具用）。
    ///
    /// # Errors
    ///
    /// 工作区路径无法规范化时返回 `io_error`。
    pub fn at(path: PathBuf, workspace: &Path) -> Result<Self, WhError> {
        let canonical = workspace.canonicalize().map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("工作区路径无法规范化：{}：{err}", workspace.display()),
            )
        })?;
        // 清单位于工作区内即等于仓库可控：拒绝使用（与 workspace_trust 同口径）。
        // 比较走 `is_within`：Windows 的 canonicalize 带 `\\?\` 前缀，直接
        // `starts_with` 会把同一路径判成不同，守卫会失效（2026-12-26 由测试发现）。
        let store_abs = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
        if whcode_platform::paths::is_within(&store_abs, &canonical) {
            return Err(invalid(format!(
                "工作区授权清单不得位于工作区内：{}（工作区 {}）",
                path.display(),
                canonical.display()
            )));
        }
        Ok(Self {
            path: Some(path),
            key: whcode_platform::paths::path_key(&canonical),
        })
    }

    /// 内存后端（仅用于无路径的内存数据库）。
    #[must_use]
    pub fn memory() -> Self {
        Self {
            path: None,
            key: format!("memory-{:?}", std::thread::current().id()),
        }
    }

    /// 清单路径（诊断用）。
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 读取本工作区的授权状态；文件缺失＝空，损坏／超限／版本未知＝错误（fail closed）。
    ///
    /// # Errors
    ///
    /// 清单不可读、超限、损坏或含非法值时返回 [`WhError`]。
    pub fn load(&self) -> Result<WorkspaceAuth, WhError> {
        let Some(path) = &self.path else {
            return Ok(MEMORY_AUTH
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&self.key)
                .cloned()
                .unwrap_or_default());
        };
        let file = read_file(path)?;
        let auth = file.workspaces.get(&self.key).cloned().unwrap_or_default();
        validate_workspace_auth(&auth)?;
        Ok(auth)
    }

    /// 读取失败时按“无授权”处理（fail closed；用于只读判定）。
    #[must_use]
    pub fn load_or_empty(&self) -> WorkspaceAuth {
        self.load().unwrap_or_default()
    }

    /// 读改写：在同一临界区内修改并持久化本工作区的条目。
    ///
    /// # Errors
    ///
    /// 读取、修改结果非法或写入失败时返回 [`WhError`]。
    pub fn update<T>(&self, apply: impl FnOnce(&mut WorkspaceAuth) -> T) -> Result<T, WhError> {
        let Some(path) = &self.path else {
            let mut guard = MEMORY_AUTH
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = guard.entry(self.key.clone()).or_default();
            let value = apply(entry);
            validate_workspace_auth(entry)?;
            return Ok(value);
        };
        let mut file = read_file(path)?;
        let entry = file.workspaces.entry(self.key.clone()).or_default();
        let value = apply(entry);
        validate_workspace_auth(entry)?;
        if file.workspaces.len() > MAX_WORKSPACES {
            return Err(invalid(format!(
                "工作区授权清单条目超过上限 {MAX_WORKSPACES}：拒绝写入"
            )));
        }
        write_file(path, &file)?;
        Ok(value)
    }

    /// 工作区当前是否已登记任意授权（迁移提示用）。
    #[must_use]
    pub fn has_any_grant(&self) -> bool {
        let auth = self.load_or_empty();
        !auth.hook_trust.is_empty()
            || !auth.approval_rules.is_empty()
            || !auth.permission_modes.is_empty()
    }
}

/// 默认清单路径：每个工作区一个文件，按 canonical 键的摘要命名。
///
/// 工作区位于系统临时目录时（测试夹具、一次性会话），清单放在临时目录下：
/// 既不污染用户配置，也让并行测试各自独立（同一文件上的读改写会互相覆盖）。
/// 该目录名为 [`TEMP_AUTH_DIR`]（`whcode-` 前缀），以便 `whcode-xtask clean --scope temp`
/// 随测试残留一并回收；旧版本遗留的 `workspace-auth` 目录由 clean 的兼容前缀扫描。
/// 两种位置都在工作区之外，仓库内容无法提供清单（ADR-135）。
///
/// # Errors
///
/// 用户配置目录不可用时返回 `invalid_state`。
fn default_store_path(workspace_canonical: &Path) -> Result<PathBuf, WhError> {
    use sha2::{Digest as _, Sha256};
    let key = whcode_platform::paths::path_key(workspace_canonical);
    let digest: String = Sha256::digest(key.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let name = format!("{digest}.json");
    let temp = std::env::temp_dir();
    let temp_canonical = temp.canonicalize().unwrap_or(temp);
    if workspace_canonical.starts_with(&temp_canonical) {
        return Ok(temp_canonical.join(TEMP_AUTH_DIR).join(name));
    }
    whcode_platform::paths::user_config_dir()
        .map(|dir| dir.join(AUTH_DIR).join(name))
        .ok_or_else(|| {
            invalid(
                "无法确定用户配置目录（WHCODE_CONFIG_DIR 必须是绝对路径；或使用平台默认的 \
                 %APPDATA%／XDG_CONFIG_HOME）；授权状态保持为空（fail closed）",
            )
        })
}

fn read_file(path: &Path) -> Result<AuthFile, WhError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(AuthFile::default()),
        Err(err) => return Err(auth_err(&format!("读取 {} 失败", path.display()), err)),
    };
    if bytes.len() > MAX_AUTH_FILE_BYTES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "工作区授权清单超过 {MAX_AUTH_FILE_BYTES} 字节上限，拒绝使用 {}",
                path.display()
            ),
        ));
    }
    let file: AuthFile = serde_json::from_slice(&bytes)
        .map_err(|err| WhError::parse_error(format!("工作区授权清单不是合法 JSON：{err}")))?;
    if file.version != AUTH_FILE_VERSION {
        return Err(invalid(format!(
            "工作区授权清单版本 {} 不受支持（当前 {AUTH_FILE_VERSION}）；请升级或手工迁移",
            file.version
        )));
    }
    for (key, auth) in &file.workspaces {
        validate_workspace_auth(auth).map_err(|err| {
            WhError::new(
                err.code,
                format!("工作区授权清单条目 {key} 非法：{}", err.message),
            )
        })?;
    }
    Ok(file)
}

fn write_file(path: &Path, file: &AuthFile) -> Result<(), WhError> {
    if let Some(parent) = path.parent() {
        // 普通建目录：父目录是用户的配置目录（可能已有其他文件），不对整棵树重写 ACL；
        // 清单文件本身以私有权限创建。
        std::fs::create_dir_all(parent)
            .map_err(|err| auth_err(&format!("创建配置目录 {}", parent.display()), err))?;
    }
    let bytes = serde_json::to_vec_pretty(file).map_err(|err| auth_err("序列化", err))?;
    if bytes.len() > MAX_AUTH_FILE_BYTES {
        return Err(invalid(format!(
            "工作区授权清单写入后超过 {MAX_AUTH_FILE_BYTES} 字节上限：拒绝写入"
        )));
    }
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let mut handle = whcode_platform::create_private_file(&temp)?;
    std::io::Write::write_all(&mut handle, &bytes)
        .map_err(|err| auth_err(&format!("写入 {}", temp.display()), err))?;
    std::io::Write::flush(&mut handle)
        .map_err(|err| auth_err(&format!("刷新 {}", temp.display()), err))?;
    drop(handle);
    std::fs::rename(&temp, path).map_err(|err| {
        let _cleanup = std::fs::remove_file(&temp);
        auth_err(
            &format!("改名 {} → {}", temp.display(), path.display()),
            err,
        )
    })
}

fn validate_workspace_auth(auth: &WorkspaceAuth) -> Result<(), WhError> {
    if auth.hook_trust.len() > MAX_HOOK_TRUST {
        return Err(invalid(format!(
            "Hook 信任条数 {} 超过上限 {MAX_HOOK_TRUST}",
            auth.hook_trust.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for entry in &auth.hook_trust {
        let id = entry.hook_id.trim();
        if id.is_empty() || id.len() > MAX_HOOK_ID_LEN {
            return Err(invalid(format!(
                "Hook ID 为空或超过 {MAX_HOOK_ID_LEN} 字符"
            )));
        }
        if !seen.insert(id) {
            return Err(invalid(format!("Hook 信任重复：{id}")));
        }
        if entry.fingerprint.len() != 64
            || !entry
                .fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(invalid(format!("Hook {id} 的指纹必须是 64 位十六进制")));
        }
    }
    if auth.approval_rules.len() > MAX_APPROVAL_RULES {
        return Err(invalid(format!(
            "审批规则条数 {} 超过上限 {MAX_APPROVAL_RULES}",
            auth.approval_rules.len()
        )));
    }
    for (tool, rule) in &auth.approval_rules {
        if tool.trim().is_empty() || tool.len() > MAX_KEY_LEN {
            return Err(invalid("审批规则的工具名为空或超长"));
        }
        if !matches!(rule.as_str(), "allow" | "deny") {
            return Err(invalid(format!(
                "审批规则 {tool} 的值只能是 allow／deny，实际 {rule}"
            )));
        }
    }
    if auth.permission_modes.len() > MAX_PERMISSION_MODES {
        return Err(invalid(format!(
            "权限模式条数 {} 超过上限 {MAX_PERMISSION_MODES}",
            auth.permission_modes.len()
        )));
    }
    for (session, mode) in &auth.permission_modes {
        if session.trim().is_empty() || session.len() > MAX_KEY_LEN {
            return Err(invalid("权限模式的会话 ID 为空或超长"));
        }
        if !matches!(mode.as_str(), "ask" | "yolo") {
            return Err(invalid(format!(
                "权限模式 {session} 只能是 ask／yolo，实际 {mode}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(_tag: &str) -> (WorkspaceAuthStore, PathBuf, PathBuf) {
        let root =
            whcode_platform::testing::temp_dir_path("whcode-auth-test").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&root);
        let workspace = root.join("ws");
        std::fs::create_dir_all(&workspace).expect("建工作区");
        // 显式清单路径（不经过默认路径推导）：两层目录便于测试“父目录不存在时自动创建”。
        let store_path = root.join("config").join("auth-test.json");
        let store = WorkspaceAuthStore::at(store_path.clone(), &workspace).expect("句柄");
        (store, workspace, store_path)
    }

    #[test]
    fn missing_file_means_empty_and_round_trips() {
        let (store, _workspace, store_path) = temp_store("roundtrip");
        assert_eq!(store.load().expect("缺省"), WorkspaceAuth::default());
        store
            .update(|auth| {
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "audit".to_string(),
                    fingerprint: "a".repeat(64),
                });
                auth.approval_rules
                    .insert("shell".to_string(), "allow".to_string());
                auth.permission_modes
                    .insert("S-1".to_string(), "yolo".to_string());
            })
            .expect("写");
        assert!(store_path.is_file());
        let reloaded = store.load().expect("读");
        assert_eq!(reloaded.hook_trust.len(), 1);
        assert_eq!(
            reloaded.approval_rules.get("shell").map(String::as_str),
            Some("allow")
        );
        assert_eq!(
            reloaded.permission_modes.get("S-1").map(String::as_str),
            Some("yolo")
        );
        let _cleanup =
            std::fs::remove_dir_all(store_path.parent().and_then(|p| p.parent()).expect("根"));
    }

    #[test]
    fn workspace_keys_are_isolated() {
        let (store_a, workspace_a, store_path) = temp_store("isolation");
        store_a
            .update(|auth| {
                auth.approval_rules
                    .insert("shell".to_string(), "allow".to_string());
            })
            .expect("写 A");
        let other = workspace_a.parent().expect("父").join("ws-b");
        std::fs::create_dir_all(&other).expect("建 B");
        let store_b = WorkspaceAuthStore::at(store_path.clone(), &other).expect("句柄 B");
        assert!(
            store_b.load().expect("读 B").approval_rules.is_empty(),
            "工作区之间不得串扰"
        );
        let _cleanup =
            std::fs::remove_dir_all(store_path.parent().and_then(|p| p.parent()).expect("根"));
    }

    #[test]
    fn corrupt_or_unknown_version_fails_closed() {
        let (store, _workspace, store_path) = temp_store("corrupt");
        std::fs::create_dir_all(store_path.parent().expect("父")).expect("建目录");
        std::fs::write(&store_path, b"{not json").expect("写坏文件");
        assert_eq!(
            store.load().expect_err("损坏清单必须报错").code,
            ErrorCode::ParseError,
            "损坏清单必须报错"
        );
        std::fs::write(&store_path, br#"{"version":99,"workspaces":{}}"#).expect("写版本");
        let err = store.load().expect_err("未知版本必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _cleanup =
            std::fs::remove_dir_all(store_path.parent().and_then(|p| p.parent()).expect("根"));
    }

    #[test]
    fn invalid_values_are_rejected_on_load_and_write() {
        let (store, _workspace, store_path) = temp_store("invalid");
        let err = store
            .update(|auth| {
                auth.approval_rules
                    .insert("shell".to_string(), "always".to_string());
            })
            .expect_err("非法规则值必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = store
            .update(|auth| {
                auth.permission_modes
                    .insert("S-1".to_string(), "root".to_string());
            })
            .expect_err("非法模式必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _cleanup =
            std::fs::remove_dir_all(store_path.parent().and_then(|p| p.parent()).expect("根"));
    }

    #[test]
    fn memory_backend_is_isolated_per_thread() {
        let store = WorkspaceAuthStore::memory();
        store
            .update(|auth| {
                auth.approval_rules
                    .insert("shell".to_string(), "deny".to_string());
            })
            .expect("写");
        assert_eq!(
            store
                .load()
                .expect("读")
                .approval_rules
                .get("shell")
                .map(String::as_str),
            Some("deny")
        );
        let other = std::thread::spawn(|| {
            WorkspaceAuthStore::memory()
                .load()
                .expect("读")
                .approval_rules
                .len()
        })
        .join()
        .expect("线程");
        assert_eq!(other, 0, "其他线程不得看到本线程的授权");
    }

    fn remove_root(store_path: &Path) {
        let _cleanup = std::fs::remove_dir_all(
            store_path
                .parent()
                .and_then(Path::parent)
                .expect("测试根目录"),
        );
    }

    /// 构造含 `count` 个空工作区条目的清单 JSON（工作区数上限用例）。
    fn auth_file_with(count: usize) -> Vec<u8> {
        let mut text = String::from("{\"version\":1,\"workspaces\":{");
        for index in 0..count {
            if index > 0 {
                text.push(',');
            }
            text.push_str(&format!("\"filler-{index}\":{{}}"));
        }
        text.push_str("}}");
        text.into_bytes()
    }

    #[test]
    fn for_connection_maps_memory_and_file_workspaces() {
        let memory = duckdb::Connection::open_in_memory().expect("内存库");
        let memory_store = WorkspaceAuthStore::for_connection(&memory).expect("内存库句柄");
        assert!(
            memory_store.path().is_none(),
            "内存数据库没有工作区路径，必须走内存后端"
        );

        let root =
            whcode_platform::testing::temp_dir_path("whcode-auth-conn").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("建目录");
        let file = duckdb::Connection::open(root.join("whcode.duckdb")).expect("文件库");
        let store = WorkspaceAuthStore::for_connection(&file).expect("文件库句柄");
        let path = store.path().expect("文件库应有清单路径").to_path_buf();
        assert!(
            !path.starts_with(&root),
            "清单不得落在工作区内（仓库不能给自己授权）"
        );
        let parent = path.parent().expect("清单应有父目录");
        assert_eq!(
            parent.file_name().and_then(|name| name.to_str()),
            Some(TEMP_AUTH_DIR),
            "临时工作区的清单目录必须带 whcode- 前缀（clean 可回收）"
        );
        assert!(
            parent
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("whcode-")),
            "临时目录名以 whcode- 开头"
        );
        store
            .update(|auth| {
                auth.approval_rules
                    .insert("shell".to_string(), "allow".to_string());
            })
            .expect("写");
        assert!(store.has_any_grant(), "写入后必须报告已登记授权");
        drop(file);
        drop(memory);
        let _cleanup = std::fs::remove_file(&path);
        {
            let _value = std::fs::remove_dir(path.parent().unwrap_or(&root));
        }
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn at_rejects_missing_workspace_and_store_inside_it() {
        let root = whcode_platform::testing::temp_dir_path("whcode-auth-at").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("建目录");
        let missing = root.join("gone");
        assert_eq!(
            WorkspaceAuthStore::at(root.join("auth.json"), &missing)
                .expect_err("不存在的路径不得建句柄")
                .code,
            ErrorCode::IoError
        );
        let inside = root.join("ws");
        std::fs::create_dir_all(&inside).expect("建工作区");
        assert_eq!(
            WorkspaceAuthStore::at(inside.join("auth.json"), &inside)
                .expect_err("工作区内的清单必须拒绝")
                .code,
            ErrorCode::InvalidState
        );
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_store_reports_no_grants() {
        let (store, _workspace, store_path) = temp_store("empty-grant");
        assert!(!store.has_any_grant(), "空清单不得报告授权");
        assert_eq!(store.path(), Some(store_path.as_path()));
        remove_root(&store_path);
    }

    #[test]
    fn oversize_auth_file_is_rejected_and_reads_as_empty() {
        let (store, _workspace, store_path) = temp_store("oversize");
        std::fs::create_dir_all(store_path.parent().expect("父")).expect("建目录");
        std::fs::write(&store_path, vec![b'x'; MAX_AUTH_FILE_BYTES + 1]).expect("写超限清单");
        assert_eq!(
            store.load().expect_err("超限清单必须报错").code,
            ErrorCode::ParseError
        );
        assert!(
            !store.has_any_grant(),
            "读取失败按无授权处理（fail closed）"
        );
        remove_root(&store_path);
    }

    #[test]
    fn invalid_entry_on_load_names_the_workspace_key() {
        let (store, _workspace, store_path) = temp_store("named");
        std::fs::create_dir_all(store_path.parent().expect("父")).expect("建目录");
        std::fs::write(
            &store_path,
            br#"{"version":1,"workspaces":{"other":{"approval_rules":{"shell":"always"}}}}"#,
        )
        .expect("写非法条目");
        let err = store.load().expect_err("非法条目必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("other"),
            "错误信息必须指出是哪个工作区键"
        );
        remove_root(&store_path);
    }

    #[test]
    fn workspace_count_limit_is_enforced() {
        let (store, _workspace, store_path) = temp_store("workspaces");
        std::fs::create_dir_all(store_path.parent().expect("父")).expect("建目录");
        std::fs::write(&store_path, auth_file_with(MAX_WORKSPACES)).expect("写满清单");
        assert_eq!(
            store
                .update(|auth| {
                    auth.approval_rules
                        .insert("shell".to_string(), "allow".to_string());
                })
                .expect_err("工作区数超限必须拒绝写入")
                .code,
            ErrorCode::InvalidState
        );
        remove_root(&store_path);
    }

    #[test]
    fn validation_limits_are_enforced() {
        let (store, _workspace, store_path) = temp_store("limits");
        let fingerprint = "a".repeat(64);

        let too_many = store
            .update(|auth| {
                for index in 0..=MAX_HOOK_TRUST {
                    auth.hook_trust.push(HookTrustEntry {
                        hook_id: format!("h{index}"),
                        fingerprint: fingerprint.clone(),
                    });
                }
            })
            .expect_err("Hook 条数超限");
        assert_eq!(too_many.code, ErrorCode::InvalidState);

        let blank = store
            .update(|auth| {
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "   ".to_string(),
                    fingerprint: fingerprint.clone(),
                });
            })
            .expect_err("空 Hook ID");
        assert_eq!(blank.code, ErrorCode::InvalidState);

        let long = store
            .update(|auth| {
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "x".repeat(MAX_HOOK_ID_LEN + 1),
                    fingerprint: fingerprint.clone(),
                });
            })
            .expect_err("超长 Hook ID");
        assert_eq!(long.code, ErrorCode::InvalidState);

        let duplicate = store
            .update(|auth| {
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "dup".to_string(),
                    fingerprint: fingerprint.clone(),
                });
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "dup".to_string(),
                    fingerprint: fingerprint.clone(),
                });
            })
            .expect_err("重复 Hook ID");
        assert_eq!(duplicate.code, ErrorCode::InvalidState);

        let bad_fingerprint = store
            .update(|auth| {
                auth.hook_trust.push(HookTrustEntry {
                    hook_id: "fp".to_string(),
                    fingerprint: "z".repeat(64),
                });
            })
            .expect_err("指纹必须是十六进制");
        assert_eq!(bad_fingerprint.code, ErrorCode::InvalidState);

        let too_many_rules = store
            .update(|auth| {
                for index in 0..=MAX_APPROVAL_RULES {
                    auth.approval_rules
                        .insert(format!("tool-{index}"), "allow".to_string());
                }
            })
            .expect_err("审批规则条数超限");
        assert_eq!(too_many_rules.code, ErrorCode::InvalidState);

        let blank_tool = store
            .update(|auth| {
                auth.approval_rules
                    .insert("  ".to_string(), "allow".to_string());
            })
            .expect_err("空工具名");
        assert_eq!(blank_tool.code, ErrorCode::InvalidState);

        let long_tool = store
            .update(|auth| {
                auth.approval_rules
                    .insert("t".repeat(MAX_KEY_LEN + 1), "deny".to_string());
            })
            .expect_err("超长工具名");
        assert_eq!(long_tool.code, ErrorCode::InvalidState);

        let too_many_modes = store
            .update(|auth| {
                for index in 0..=MAX_PERMISSION_MODES {
                    auth.permission_modes
                        .insert(format!("S-{index}"), "ask".to_string());
                }
            })
            .expect_err("权限模式条数超限");
        assert_eq!(too_many_modes.code, ErrorCode::InvalidState);

        let blank_session = store
            .update(|auth| {
                auth.permission_modes
                    .insert(String::new(), "ask".to_string());
            })
            .expect_err("空会话 ID");
        assert_eq!(blank_session.code, ErrorCode::InvalidState);

        let long_session = store
            .update(|auth| {
                auth.permission_modes
                    .insert("s".repeat(MAX_KEY_LEN + 1), "yolo".to_string());
            })
            .expect_err("超长会话 ID");
        assert_eq!(long_session.code, ErrorCode::InvalidState);

        remove_root(&store_path);
    }
}
