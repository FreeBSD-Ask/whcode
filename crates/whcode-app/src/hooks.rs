//! # Hook 生命周期、matcher 与信任审批（T449／FR-820／ADR-114）
//!
//! **默认拒绝**：注册的 Hook 一律未信任；只有显式 [`HookRegistry::trust`] 之后
//! [`HookRegistry::ready`] 才会返回它，[`HookRegistry::revoke`] 立即生效。未信任的
//! Hook 以独立清单返回，供前端展示“待审批”，不静默执行。
//!
//! 边界：本模块只做**选择**（事件＋matcher＋信任位）；不执行命令、不建线程。信任可经
//! `trust_persisted`／`revoke_persisted` 写入用户级授权清单并审计（T449 续；ADR-135：
//! 工作区库行不参与授权），清单读取经 `apply_persisted_trust` 恢复；执行后端与外部
//! agent 配置导入尚未接线（登记缺口，见 ADR-114）。

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use duckdb::Connection;
use serde::Deserialize;
use whcode_domain::{AuditAction, AuditRecord, ErrorCode, WhError};

use crate::authz::{Actor, Capability, DefaultPolicy, Policy, require};
use crate::cert::sha256_hex;

/// Hook 数量上限。
pub const MAX_HOOKS: usize = 16;

/// 单条命令字符上限。
pub const MAX_HOOK_COMMAND_CHARS: usize = 2000;

/// 单条 matcher 的模式数上限。
pub const MAX_MATCHER_PATTERNS: usize = 8;

/// Hook 子进程执行超时（ADR-120）：超时即 kill 并按 `Failed` 收敛。
pub const HOOK_RUN_TIMEOUT_SECS: u64 = 15;

/// Hook 子进程环境白名单（ADR-120）：`env_clear` 后仅注入这些键，剔除一切密钥派生变量。
const HOOK_ENV_WHITELIST: &[&str] = &[
    "System",
    "SystemRoot",
    "SYSTEMROOT",
    "SystemDrive",
    "windir",
    "PATH",
    "Path",
    "PATHEXT",
    "TEMP",
    "TMP",
];

/// 工作区 Hook 配置文件（相对工作区根）。
pub const WORKSPACE_HOOKS_FILE: &str = ".whcode/hooks.json";

/// 配置文件字节上限（解析前拒绝）。
pub const MAX_HOOKS_CONFIG_BYTES: u64 = 64 * 1024;

/// Hook 生命周期事件（闭集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    /// 会话开始。
    SessionStart,
    /// 工具调用前。
    PreTool,
    /// 工具调用后。
    PostTool,
    /// 会话结束。
    SessionEnd,
}

impl HookEvent {
    /// 契约字符串。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionStart => "session_start",
            Self::PreTool => "pre_tool",
            Self::PostTool => "post_tool",
            Self::SessionEnd => "session_end",
        }
    }

    /// 从契约字符串解析（闭集；未知事件返回 `None`，不静默降级）。
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "session_start" => Some(Self::SessionStart),
            "pre_tool" => Some(Self::PreTool),
            "post_tool" => Some(Self::PostTool),
            "session_end" => Some(Self::SessionEnd),
            _ => None,
        }
    }
}

/// Hook 配置文件结构（工作区 `<workspace>/.whcode/hooks.json`）。
///
/// 未知字段被忽略（向前兼容）；单条 `enabled: false` 不注册（执行侧同样跳过）。
#[derive(Debug, Deserialize)]
struct HooksConfigFile {
    #[serde(default)]
    hooks: Vec<HookConfigEntry>,
}

#[derive(Debug, Deserialize)]
struct HookConfigEntry {
    id: String,
    event: String,
    #[serde(default)]
    matcher: Option<String>,
    command: String,
    #[serde(default)]
    enabled: Option<bool>,
}

/// 加载工作区 Hook 配置（T449／FR-820）。
///
/// 配置文件缺失＝无 Hook（正确的空）；超过 [`MAX_HOOKS_CONFIG_BYTES`] 在解析前拒绝；
/// JSON／事件名／Hook 定义任一非法即整体拒绝（不静默丢弃单条配置）。加载出的 Hook
/// **一律未信任**——信任只能由用户显式操作，配置本身不构成授权。
///
/// # Errors
///
/// 文件读取失败、超过上限、JSON 解析失败、未知事件或 Hook 定义非法时返回 [`WhError`]。
pub fn load_workspace_hooks(workspace: &Path) -> Result<HookRegistry, WhError> {
    let path = workspace.join(WORKSPACE_HOOKS_FILE);
    let metadata = match std::fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(HookRegistry::new());
        }
        Err(err) => return Err(WhError::io("读取 hooks 配置元数据", &err)),
    };
    if metadata.len() > MAX_HOOKS_CONFIG_BYTES {
        return Err(WhError::parse_error(format!(
            "hooks 配置 {} 字节超过上限 {MAX_HOOKS_CONFIG_BYTES} 字节（解析前拒绝）",
            metadata.len()
        )));
    }
    let raw = std::fs::read_to_string(&path).map_err(|err| WhError::io("读取 hooks 配置", &err))?;
    let file: HooksConfigFile = serde_json::from_str(&raw)
        .map_err(|err| WhError::parse_error(format!("hooks 配置解析失败：{err}")))?;
    let mut registry = HookRegistry::new();
    for entry in file.hooks {
        if entry.enabled == Some(false) {
            continue;
        }
        let event = HookEvent::parse(&entry.event).ok_or_else(|| {
            WhError::parse_error(format!(
                "Hook {} 的事件未知：{}（支持 session_start／pre_tool／post_tool／session_end）",
                entry.id, entry.event
            ))
        })?;
        registry.register(bind_script_digest(
            HookDefinition {
                id: entry.id,
                event,
                matcher: entry.matcher,
                command: entry.command,
                script_sha256: None,
                script_problem: None,
            },
            workspace,
        ))?;
    }
    Ok(registry)
}

/// 读取持久信任清单并恢复到注册表（T449／FR-820／ADR-114 修订）。
///
/// 返回恢复的信任数量。清单读取失败必须显式报错——不得把读失败当作“无信任”而
/// 静默继续（配置与信任的歧义会掩盖持久化损坏）。
///
/// # Errors
///
/// 能力不足（[`Capability::HookTrustRead`]）或清单读取失败时返回 [`WhError`]。
pub fn apply_persisted_trust(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    registry: &mut HookRegistry,
) -> Result<usize, WhError> {
    require(policy, actor, Capability::HookTrustRead)?;
    // 授权来源是用户配置目录的清单（ADR-135），不是工作区库：仓库自带的
    // hook_trust 行不构成信任。
    let store = crate::workspace_auth::WorkspaceAuthStore::for_connection(conn)?;
    let rows = store
        .load()?
        .hook_trust
        .into_iter()
        .map(|entry| (entry.hook_id, entry.fingerprint))
        .collect::<Vec<_>>();
    Ok(registry.apply_trust(&rows))
}

/// 显式信任并持久化（含审计）。
///
/// 顺序：能力检查 → 内存信任 → 写清单 → 写审计。任一下游失败即回滚内存信任并尽力
/// 清理清单行（写失败要显式暴露，不得让“信任已生效”的假象留在库里）。
///
/// # Errors
///
/// 能力不足（[`Capability::HookTrustWrite`]）、Hook 不存在、清单写入失败或审计失败时
/// 返回 [`WhError`]。
pub fn trust_persisted(
    conn: &mut Connection,
    policy: &dyn Policy,
    actor: &Actor,
    registry: &mut HookRegistry,
    hook_id: &str,
    now_ms: u64,
) -> Result<(), WhError> {
    require(policy, actor, Capability::HookTrustWrite)?;
    let fingerprint = registry.trust(hook_id)?;
    let id = hook_id.trim().to_string();
    let store = crate::workspace_auth::WorkspaceAuthStore::for_connection(conn)?;
    if let Err(err) = store.update(|auth| {
        auth.hook_trust.retain(|entry| entry.hook_id != id);
        auth.hook_trust.push(crate::workspace_auth::HookTrustEntry {
            hook_id: id.clone(),
            fingerprint: fingerprint.clone(),
        });
    }) {
        registry.revoke(hook_id);
        return Err(err);
    }
    if let Err(err) = audit_hook_trust(conn, actor, hook_id, "trust", Some(&fingerprint), now_ms) {
        let _ = store.update(|auth| auth.hook_trust.retain(|entry| entry.hook_id != id));
        registry.revoke(hook_id);
        return Err(err);
    }
    Ok(())
}

/// 撤销信任并删除持久行（含审计）；返回此前是否已信任。
///
/// # Errors
///
/// 能力不足（[`Capability::HookTrustWrite`]）、清单删除或审计失败时返回 [`WhError`]；
/// 内存信任在调用开始即撤销（撤销立即生效，库写失败不回滚“更安全”的方向）。
pub fn revoke_persisted(
    conn: &mut Connection,
    policy: &dyn Policy,
    actor: &Actor,
    registry: &mut HookRegistry,
    hook_id: &str,
    now_ms: u64,
) -> Result<bool, WhError> {
    require(policy, actor, Capability::HookTrustWrite)?;
    let existed = registry.revoke(hook_id);
    let store = crate::workspace_auth::WorkspaceAuthStore::for_connection(conn)?;
    let id = hook_id.trim().to_string();
    let removed = store.update(|auth| {
        let before = auth.hook_trust.len();
        auth.hook_trust.retain(|entry| entry.hook_id != id);
        before != auth.hook_trust.len()
    })?;
    audit_hook_trust(conn, actor, hook_id, "revoke", None, now_ms)?;
    Ok(existed || removed)
}

/// 审计一条 Hook 信任变化；指纹是哈希，不记命令正文（命令可能携带敏感参数）。
fn audit_hook_trust(
    conn: &Connection,
    actor: &Actor,
    hook_id: &str,
    change: &str,
    fingerprint: Option<&str>,
    now_ms: u64,
) -> Result<(), WhError> {
    let id = hook_id.trim();
    let record = AuditRecord {
        id: format!("A-hook-trust-{change}-{id}-{now_ms}"),
        actor: actor.id.clone(),
        action: AuditAction::PermissionChange,
        target: format!("hook:{id}"),
        detail: serde_json::json!({
            "change": change,
            "hook_id": id,
            "fingerprint": fingerprint,
        }),
        ts_ms: now_ms,
    };
    whcode_store::audit::insert_record(conn, &record)
}
/// Hook 定义（配置加载或注册的结果；本模块不执行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDefinition {
    /// Hook ID（唯一、非空）。
    pub id: String,
    /// 触发事件。
    pub event: HookEvent,
    /// 工具名 matcher：`None` 匹配全部；`Some` 为 `|` 分隔的模式，`*` 匹配全部。
    pub matcher: Option<String>,
    /// 命令文本（有界；本模块不执行）。
    pub command: String,
    /// 入口脚本内容的 SHA-256（加载时按工作区绑定；`None`＝命令不引用可识别脚本）。
    ///
    /// ADR-125（F-06）：命令首词是相对脚本路径时，信任必须覆盖脚本内容——否则
    /// 信任一次后 `git pull` 换掉脚本内容即可执行未审批的新代码。
    pub script_sha256: Option<String>,
    /// 入口脚本绑定失败原因（缺失／不可读／越界）。`Some` 时指纹含该原因，
    /// 任何既有信任都会失配，回到未信任（fail closed）。
    pub script_problem: Option<String>,
}

impl HookDefinition {
    /// 定义指纹（SHA-256 十六进制）：信任绑定该值而非仅 ID。
    ///
    /// 规范串为 `id\nevent\nmatcher\ncommand\nscript_sha256\nscript_problem`
    /// （缺省写空串）。命令、事件、matcher、入口脚本内容或脚本绑定状态任一改动都会
    /// 改变指纹，持久信任随即失配、回到未信任——配置不构成授权，改动即重新审批。
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let canonical = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            self.id.trim(),
            self.event.as_str(),
            self.matcher.as_deref().unwrap_or(""),
            self.command.trim(),
            self.script_sha256.as_deref().unwrap_or(""),
            self.script_problem.as_deref().unwrap_or("")
        );
        sha256_hex(canonical.as_bytes())
    }

    /// 入口脚本是否可识别（FR-842／TB-19）。
    ///
    /// 命令首词是相对脚本路径时，[`Self::fingerprint`] 已绑定脚本内容；
    /// 否则信任只绑定命令文本，前端应显示“未绑定”说明。
    #[must_use]
    pub fn script_unbound(&self) -> bool {
        script_entry(&self.command).is_none()
    }
}

/// 把入口脚本内容绑定进 Hook 定义（ADR-125，F-06）。
///
/// 只处理 [`script_entry`] 能识别的“首词即相对脚本路径”写法；路径必须全部是普通
/// 分量（拒绝 `..`／根／盘符），脚本必须可读。失败写入 `script_problem`，使指纹
/// 与任何既有信任记录失配（fail closed），而不是按“无脚本”静默放行。
fn bind_script_digest(mut hook: HookDefinition, workspace: &Path) -> HookDefinition {
    let Some(script) = script_entry(&hook.command) else {
        return hook;
    };
    let relative = Path::new(script);
    if relative
        .components()
        .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        hook.script_problem = Some(format!("入口脚本路径必须是工作区内相对路径：{script}"));
        return hook;
    }
    let path = workspace.join(relative);
    match std::fs::read(&path) {
        Ok(bytes) => hook.script_sha256 = Some(sha256_hex(&bytes)),
        Err(err) => {
            hook.script_problem = Some(format!("入口脚本不可读：{}：{err}", path.display()));
        }
    }
    hook
}

/// 可识别为入口脚本的扩展名（小写比较）。
const SCRIPT_ENTRY_EXTENSIONS: [&str; 5] = ["ps1", "sh", "cmd", "bat", "py"];

/// 从命令文本识别入口脚本（命令首词为相对脚本路径）。
///
/// 只识别“首词就是相对脚本路径”的写法：解释器优先（`powershell -File x.ps1`）、绝对
/// 路径、盘符路径、引号包裹与 shell 操作符前缀一律返回 `None`（未绑定）。识别规则
/// 不放宽——它只用于提示，不改变信任判定与执行集合。
#[must_use]
pub fn script_entry(command: &str) -> Option<&str> {
    let first = command.split_whitespace().next()?;
    if first.starts_with('&')
        || first.starts_with('-')
        || first.starts_with('"')
        || first.starts_with('\'')
        || first.starts_with('/')
        || first.starts_with('\\')
    {
        return None;
    }
    let bytes = first.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let (stem, ext) = first.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let lower = ext.to_ascii_lowercase();
    SCRIPT_ENTRY_EXTENSIONS
        .contains(&lower.as_str())
        .then_some(first)
}

/// 选择结果：已信任可执行与待审批分开返回。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookSelection<'a> {
    /// 已信任且匹配的 Hook（注册序）。
    pub ready: Vec<&'a HookDefinition>,
    /// 匹配但未信任的 Hook（注册序；调用方应展示信任提示）。
    pub untrusted: Vec<&'a HookDefinition>,
}

/// 一次 Hook 批次的执行报告（结构化；不含命令输出正文）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookRunReport {
    /// 已执行且成功的 Hook ID（注册序）。
    pub ran: Vec<String>,
    /// 执行失败：Hook ID 与失败原因（调用方已脱敏）。
    pub failed: Vec<(String, String)>,
    /// 匹配但未信任、未执行的 Hook ID（注册序）。
    pub untrusted: Vec<String>,
}

impl HookRunReport {
    /// 是否全部成功且没有待审批 Hook。
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty() && self.untrusted.is_empty()
    }
}

/// Hook 注册表与信任位（单线程独占；调用方串行化）。
#[derive(Debug, Clone, Default)]
pub struct HookRegistry {
    hooks: Vec<HookDefinition>,
    trusted: BTreeSet<String>,
}

fn hook_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

impl HookRegistry {
    /// 空注册表（无 Hook、全部未信任）。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册 Hook；初始未信任。
    ///
    /// # Errors
    ///
    /// ID 为空／重复、命令为空或超限、matcher 模式非法／超限、Hook 数满载时返回错误。
    pub fn register(&mut self, hook: HookDefinition) -> Result<(), WhError> {
        let id = hook.id.trim().to_string();
        if id.is_empty() {
            return Err(hook_err("Hook ID 不能为空"));
        }
        if self.hooks.iter().any(|existing| existing.id == id) {
            return Err(hook_err(format!("Hook ID 重复：{id}")));
        }
        if self.hooks.len() >= MAX_HOOKS {
            return Err(hook_err(format!("Hook 数量上限 {MAX_HOOKS} 已达")));
        }
        if hook.command.trim().is_empty() {
            return Err(hook_err(format!("Hook {id} 的命令不能为空")));
        }
        if hook.command.chars().count() > MAX_HOOK_COMMAND_CHARS {
            return Err(hook_err(format!(
                "Hook {id} 的命令超过 {MAX_HOOK_COMMAND_CHARS} 字符"
            )));
        }
        validate_matcher(&id, hook.matcher.as_deref())?;
        let mut hook = hook;
        hook.id = id;
        self.hooks.push(hook);
        Ok(())
    }

    /// 显式信任（用户动作；不隐含其他 Hook）。返回该 Hook 的定义指纹，供调用方持久化。
    ///
    /// # Errors
    ///
    /// Hook 不存在时返回错误。
    pub fn trust(&mut self, id: &str) -> Result<String, WhError> {
        let hook = self
            .hooks
            .iter()
            .find(|hook| hook.id == id)
            .ok_or_else(|| hook_err(format!("Hook 不存在：{id}")))?;
        let fingerprint = hook.fingerprint();
        self.trusted.insert(hook.id.clone());
        Ok(fingerprint)
    }

    /// 按持久信任清单恢复信任位：只信任指纹完全匹配的 Hook，返回恢复数量。
    ///
    /// 指纹失配（配置被改动）、ID 不在当前注册表或重复行一律忽略——忽略即保持未信任，
    /// 不静默放宽。
    pub fn apply_trust(&mut self, rows: &[(String, String)]) -> usize {
        let mut applied = 0;
        for hook in &self.hooks {
            let matches = rows
                .iter()
                .any(|(id, fingerprint)| id == &hook.id && fingerprint == &hook.fingerprint());
            if matches {
                self.trusted.insert(hook.id.clone());
                applied += 1;
            }
        }
        applied
    }

    /// 撤销信任；返回此前是否已信任。撤销立即生效。
    pub fn revoke(&mut self, id: &str) -> bool {
        self.trusted.remove(id)
    }

    /// 是否已信任。
    #[must_use]
    pub fn is_trusted(&self, id: &str) -> bool {
        self.trusted.contains(id)
    }

    /// 选择某事件（可用工具名过滤）下的就绪与未信任 Hook。
    ///
    /// `tool_name` 为 `None` 时只匹配 `matcher = None` 的 Hook（会话级事件）。
    #[must_use]
    pub fn ready(&self, event: HookEvent, tool_name: Option<&str>) -> HookSelection<'_> {
        let mut selection = HookSelection::default();
        for hook in &self.hooks {
            if hook.event != event || !matcher_hits(hook.matcher.as_deref(), tool_name) {
                continue;
            }
            if self.is_trusted(&hook.id) {
                selection.ready.push(hook);
            } else {
                selection.untrusted.push(hook);
            }
        }
        selection
    }

    /// 已注册 Hook（只读，注册序）。
    #[must_use]
    pub fn hooks(&self) -> &[HookDefinition] {
        &self.hooks
    }

    /// 执行已信任且匹配的 Hook（命令由注入的执行器运行）；未信任只记录、不执行。
    ///
    /// 执行器返回 `Err(reason)` 时记入失败清单并**继续后续 Hook**（失败隔离）；执行顺序
    /// 为注册序。本方法不创建线程、不触库；真实子进程由调用方经 ADR-008 的受控执行器
    /// 提供，未信任 Hook 永远不会到达执行器。
    #[must_use]
    pub fn run_ready<F>(
        &self,
        event: HookEvent,
        tool_name: Option<&str>,
        mut run: F,
    ) -> HookRunReport
    where
        F: FnMut(&HookDefinition) -> Result<(), String>,
    {
        let selection = self.ready(event, tool_name);
        let mut report = HookRunReport {
            ran: Vec::with_capacity(selection.ready.len()),
            failed: Vec::new(),
            untrusted: selection
                .untrusted
                .iter()
                .map(|hook| hook.id.clone())
                .collect(),
        };
        for hook in selection.ready {
            match run(hook) {
                Ok(()) => report.ran.push(hook.id.clone()),
                Err(reason) => report.failed.push((hook.id.clone(), reason)),
            }
        }
        report
    }

    /// Hook 数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.hooks.len()
    }

    /// 是否没有 Hook。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
    }
}

/// 写一条 Hook 执行审计（ADR-120）：动作复用 `PermissionChange`、target `hook:<id>`，`change`
/// 记 `ok`/`fail`/`timeout`——**不记命令正文与输出正文**（沿用 ADR-114 脱敏口径）。审计失败不回滚
/// 已发生的执行（子进程已退出），仅返回错误供调用方记录，不静默吞。
fn audit_hook_run(
    conn: &Connection,
    actor: &Actor,
    hook_id: &str,
    change: &str,
    now_ms: u64,
) -> Result<(), WhError> {
    let id = hook_id.trim();
    let record = AuditRecord {
        id: format!("A-hook-run-{change}-{id}-{now_ms}"),
        actor: actor.id.clone(),
        action: AuditAction::PermissionChange,
        target: format!("hook:{id}"),
        detail: serde_json::json!({ "change": change, "hook_id": id }),
        ts_ms: now_ms,
    };
    whcode_store::audit::insert_record(conn, &record)
}

/// 把一条 Hook 命令作为**受限子进程**运行（ADR-120），实现 `run_ready` 的 `F` 契约。
///
/// 约束：工作目录＝`workspace`（不逃逸）；`env_clear` 后仅注入 `HOOK_ENV_WHITELIST`（剔除密钥）；
/// 有超时（[`HOOK_RUN_TIMEOUT_SECS`]）轮询 `try_wait`，超时即 `kill`；v1 输出重定向到 null（丢弃，
/// 避免管道阻塞与内存放大，捕获留作后续增强）。退出码非零／超时＝`Err`（`Failed`，失败隔离），
/// 成功＝`Ok`。每次执行写 `audit_hook_run`（不记命令/输出正文）。
///
/// # Errors
///
/// 命令为空、无法启动、等待失败、超时或非零退出时返回 `Err(String)`（调用方计入 `failed`）。
pub fn run_hook_subprocess(
    workspace: &Path,
    hook: &HookDefinition,
    conn: &Connection,
    actor: &Actor,
    timeout: Duration,
) -> Result<(), String> {
    let command = hook.command.trim();
    if command.is_empty() {
        return Err("Hook 命令为空".to_string());
    }
    let mut cmd = whcode_platform::process::shell_command(command);
    cmd.current_dir(workspace);
    // 环境脱敏：清空后仅注入白名单（凭据不落子进程，ADR-120／§1.2）。
    cmd.env_clear();
    for key in HOOK_ENV_WHITELIST {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("启动 Hook 失败：{err}"))?;
    // 有超时等待（不另起线程：受调用方有界执行器约束，ADR-106／NFR-223）。
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = audit_hook_run(
                        conn,
                        actor,
                        &hook.id,
                        "timeout",
                        whcode_domain::time::now_ms(),
                    );
                    return Err("Hook 执行超时".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(format!("等待 Hook 失败：{err}")),
        }
    };
    let change = if status.success() { "ok" } else { "fail" };
    // 审计失败不回滚已发生的执行，但向上返回（调用方可记录可追溯性缺口）。
    audit_hook_run(conn, actor, &hook.id, change, whcode_domain::time::now_ms())
        .map_err(|err| format!("Hook 执行审计失败：{err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Hook 命令以非零退出".to_string())
    }
}

/// 加载工作区 Hook、恢复持久信任，并对某事件运行已信任且匹配的 Hook（ADR-120 编排）。
///
/// 复用 `run_ready`：只把**已信任**的 Hook 交给 `run_hook_subprocess`；未信任永不执行、失败
/// 隔离。返回执行报告（`ran`/`failed`/`untrusted`）。本函数同步运行——调用方须置于有界执行器，
/// 不在事件循环/turn 线程同步阻塞（ADR-058／ADR-120）。
///
/// # Errors
///
/// 配置加载或信任恢复失败时返回 [`WhError`]。
pub fn run_hooks_for_event(
    workspace: &Path,
    conn: &Connection,
    actor: &Actor,
    event: HookEvent,
    tool_name: Option<&str>,
) -> Result<HookRunReport, WhError> {
    let mut registry = load_workspace_hooks(workspace)?;
    apply_persisted_trust(conn, &DefaultPolicy, actor, &mut registry)?;
    let timeout = Duration::from_secs(HOOK_RUN_TIMEOUT_SECS);
    let report = registry.run_ready(event, tool_name, |hook| {
        run_hook_subprocess(workspace, hook, conn, actor, timeout)
    });
    Ok(report)
}

/// 会话生命周期事件的受限自动分派（ADR-120 §7）：在会话创建（`session_start`）/
/// 归档（`session_end`）成功后，对工作区内**已信任且匹配**的 Hook 运行受限子进程。
///
/// 前端在会话创建/归档成功后调用本函数（每事件每会话一次；路由是创建/归档的唯一
/// 入口，天然满足“每会话一次”，无需额外幂等标记）。**失败隔离**：配置加载、信任
/// 恢复或执行错误以限长非敏感日志上报，**不**中断或回滚会话创建/归档——信号链完备
/// （无配置即空操作，不伪造执行；执行经 [`run_hook_subprocess`] 受超时/环境脱敏约束）。
///
/// # Errors
///
/// 本函数不返回 `Result`：所有失败已隔离并降级为日志（调用方不得因 Hook 失败而
/// 改变会话生命周期命令的结果）。
pub fn dispatch_session_lifecycle(
    workspace: &Path,
    conn: &Connection,
    actor: &Actor,
    event: HookEvent,
) {
    if let Err(err) = run_hooks_for_event(workspace, conn, actor, event, None) {
        // 非敏感：`err` 不含命令正文、输出正文或凭据派生值（ADR-120 §1.2／§5.2）；
        // `WhError` 文案限长。事件名为静态字面量，不插值会话标识。
        whcode_domain::diagnostics::emit(
            "app",
            &format!("{event:?} Hook 未执行（不中断会话生命周期）：{err}"),
        );
    }
}

fn validate_matcher(id: &str, matcher: Option<&str>) -> Result<(), WhError> {
    let Some(matcher) = matcher else {
        return Ok(());
    };
    let patterns: Vec<&str> = matcher.split('|').map(str::trim).collect();
    if patterns.len() > MAX_MATCHER_PATTERNS {
        return Err(hook_err(format!(
            "Hook {id} 的 matcher 超过 {MAX_MATCHER_PATTERNS} 个模式"
        )));
    }
    for pattern in patterns {
        if pattern.is_empty() {
            return Err(hook_err(format!("Hook {id} 的 matcher 含空模式")));
        }
        let valid = pattern == "*"
            || pattern
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'));
        if !valid {
            return Err(hook_err(format!(
                "Hook {id} 的 matcher 模式非法：{pattern}（仅允许字母数字、`_-.` 与 `*`）"
            )));
        }
    }
    Ok(())
}

fn matcher_hits(matcher: Option<&str>, tool_name: Option<&str>) -> bool {
    match (matcher, tool_name) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(matcher), Some(tool)) => matcher
            .split('|')
            .map(str::trim)
            .any(|pattern| pattern == "*" || pattern == tool),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(id: &str, event: HookEvent, matcher: Option<&str>) -> HookDefinition {
        HookDefinition {
            id: id.to_string(),
            event,
            matcher: matcher.map(str::to_string),
            command: "echo ok".to_string(),
            script_sha256: None,
            script_problem: None,
        }
    }

    #[test]
    fn script_entry_binds_relative_script_only() {
        // 相对路径＋脚本扩展名：绑定。
        assert_eq!(script_entry("./scripts/fmt.ps1"), Some("./scripts/fmt.ps1"));
        assert_eq!(
            script_entry("scripts\\fmt.cmd more"),
            Some("scripts\\fmt.cmd")
        );
        assert_eq!(script_entry("tools/check.sh"), Some("tools/check.sh"));
        // 解释器优先、绝对路径、盘符、引号与操作符：未绑定。
        assert_eq!(script_entry("powershell -File scripts/fmt.ps1"), None);
        assert_eq!(script_entry("/opt/tools/fmt.sh"), None);
        assert_eq!(script_entry("C:\\tools\\fmt.ps1"), None);
        assert_eq!(script_entry("\"scripts/fmt.ps1\""), None);
        assert_eq!(script_entry("& .\\fmt.ps1"), None);
        // 非脚本扩展名与无扩展名：未绑定。
        assert_eq!(script_entry("cargo fmt"), None);
        assert_eq!(script_entry("make"), None);
        assert_eq!(script_entry("notes.txt"), None);

        let mut bound = hook("bound", HookEvent::PreTool, None);
        bound.command = "./scripts/fmt.ps1".to_string();
        assert!(!bound.script_unbound(), "相对脚本路径应视为已绑定");
        let mut unbound = hook("unbound", HookEvent::PreTool, None);
        unbound.command = "powershell -File scripts/fmt.ps1".to_string();
        assert!(unbound.script_unbound(), "解释器写法视为未绑定");
    }

    #[test]
    fn default_is_deny_even_when_matched() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, Some("write_file")))
            .expect("注册");
        let selection = registry.ready(HookEvent::PreTool, Some("write_file"));
        assert!(selection.ready.is_empty(), "未信任不得就绪");
        assert_eq!(selection.untrusted.len(), 1);
        assert_eq!(selection.untrusted[0].id, "audit");
    }

    #[test]
    fn trust_is_explicit_and_revocable() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, Some("write_file")))
            .expect("注册");
        assert_eq!(
            registry
                .trust("missing")
                .expect_err("不存在的 Hook 必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "不存在的 Hook"
        );
        registry.trust("audit").expect("信任");
        let selection = registry.ready(HookEvent::PreTool, Some("write_file"));
        assert_eq!(selection.ready.len(), 1);
        assert!(selection.untrusted.is_empty());
        assert!(registry.revoke("audit"));
        assert!(!registry.revoke("audit"), "重复撤销返回 false");
        assert!(
            registry
                .ready(HookEvent::PreTool, Some("write_file"))
                .ready
                .is_empty(),
            "撤销立即生效"
        );
    }

    #[test]
    fn matcher_filters_events_and_tools() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("any", HookEvent::PreTool, None))
            .expect("注册");
        registry
            .register(hook("glob", HookEvent::PreTool, Some("*")))
            .expect("注册");
        registry
            .register(hook(
                "exact",
                HookEvent::PreTool,
                Some("read_file|write_file"),
            ))
            .expect("注册");
        registry
            .register(hook("post", HookEvent::PostTool, Some("read_file")))
            .expect("注册");
        for id in ["any", "glob", "exact", "post"] {
            registry.trust(id).expect("信任");
        }

        let read = registry.ready(HookEvent::PreTool, Some("read_file"));
        let ids: Vec<&str> = read.ready.iter().map(|hook| hook.id.as_str()).collect();
        assert_eq!(ids, ["any", "glob", "exact"], "事件与工具过滤");

        let none = registry.ready(HookEvent::PreTool, Some("shell"));
        let ids: Vec<&str> = none.ready.iter().map(|hook| hook.id.as_str()).collect();
        assert_eq!(ids, ["any", "glob"], "无 matcher 与 * 匹配任意工具");

        let session = registry.ready(HookEvent::SessionStart, None);
        assert!(session.ready.is_empty(), "会话级事件不匹配工具 Hook");
    }

    #[test]
    fn registration_rejects_invalid_input_and_overflow() {
        let mut registry = HookRegistry::new();
        let mut empty_id = hook("", HookEvent::PreTool, None);
        assert_eq!(
            registry
                .register(empty_id.clone())
                .expect_err("空 ID 必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "空 ID"
        );
        empty_id.id = "x".to_string();
        empty_id.command = "   ".to_string();
        assert_eq!(
            registry
                .register(empty_id)
                .expect_err("空命令必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "空命令"
        );

        let mut bad_matcher = hook("bad", HookEvent::PreTool, Some("write file"));
        assert_eq!(
            registry
                .register(bad_matcher.clone())
                .expect_err("非法模式必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "非法模式"
        );
        bad_matcher.matcher = Some("a|b|c|d|e|f|g|h|i".to_string());
        assert_eq!(
            registry
                .register(bad_matcher)
                .expect_err("模式数超限必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "模式数超限"
        );

        registry
            .register(hook("ok", HookEvent::PreTool, None))
            .expect("注册");
        assert_eq!(
            registry
                .register(hook("ok", HookEvent::PreTool, None))
                .expect_err("重复 ID 必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "重复 ID"
        );
        for index in 1..MAX_HOOKS {
            registry
                .register(hook(&format!("h{index}"), HookEvent::SessionStart, None))
                .expect("注册到上限");
        }
        assert_eq!(
            registry
                .register(hook("overflow", HookEvent::SessionStart, None))
                .expect_err("数量上限必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "数量上限"
        );
    }

    #[test]
    fn oversized_command_is_rejected() {
        let mut registry = HookRegistry::new();
        let mut oversized = hook("big", HookEvent::SessionStart, None);
        oversized.command = "x".repeat(MAX_HOOK_COMMAND_CHARS + 1);
        assert_eq!(
            registry
                .register(oversized)
                .expect_err("超长命令必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "超长命令必须拒绝"
        );
    }

    #[test]
    fn run_ready_never_invokes_untrusted_hooks() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("trusted", HookEvent::PreTool, Some("write_file")))
            .expect("注册");
        registry
            .register(hook("pending", HookEvent::PreTool, Some("write_file")))
            .expect("注册");
        registry.trust("trusted").expect("信任");

        let mut invoked = Vec::new();
        let report = registry.run_ready(HookEvent::PreTool, Some("write_file"), |hook| {
            invoked.push(hook.id.clone());
            Ok(())
        });
        assert_eq!(invoked, ["trusted"], "未信任 Hook 不得到达执行器");
        assert_eq!(report.ran, ["trusted"]);
        assert_eq!(report.untrusted, ["pending"]);
        assert!(!report.is_clean(), "有待审批 Hook 不算干净");
    }

    #[test]
    fn run_ready_isolates_failures_and_respects_revoke() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("first", HookEvent::PreTool, None))
            .expect("注册");
        registry
            .register(hook("broken", HookEvent::PreTool, None))
            .expect("注册");
        registry
            .register(hook("last", HookEvent::PreTool, None))
            .expect("注册");
        for id in ["first", "broken", "last"] {
            registry.trust(id).expect("信任");
        }

        let mut invoked = Vec::new();
        let report = registry.run_ready(HookEvent::PreTool, Some("shell"), |hook| {
            invoked.push(hook.id.clone());
            if hook.id == "broken" {
                Err("exit 1".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(invoked, ["first", "broken", "last"], "失败不阻断后续");
        assert_eq!(report.ran, ["first", "last"]);
        assert_eq!(
            report.failed,
            vec![("broken".to_string(), "exit 1".to_string())]
        );

        registry.revoke("last");
        let report = registry.run_ready(HookEvent::PreTool, Some("shell"), |_| Ok(()));
        assert_eq!(report.ran, ["first", "broken"], "撤销后 last 不再执行");
        assert_eq!(report.untrusted, ["last"]);
    }

    #[test]
    fn workspace_hook_config_loads_untrusted_and_skips_disabled() {
        let dir = std::env::temp_dir().join(format!("whcode-hooks-cfg-{}", std::process::id()));
        let dir_checked = dir.display().to_string();
        assert!(!dir_checked.contains(".."), "临时目录路径不得包含 ..");
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建目录");
        std::fs::write(
            dir.join(".whcode/hooks.json"),
            r#"{"hooks":[
                {"id":"fmt","event":"pre_tool","matcher":"write_file","command":"cargo fmt"},
                {"id":"off","event":"post_tool","command":"echo off","enabled":false},
                {"unknown":"field","id":"post","event":"post_tool","command":"echo ok"}
            ]}"#,
        )
        .expect("写配置");

        let registry = load_workspace_hooks(&dir).expect("加载");
        assert_eq!(registry.len(), 2, "enabled:false 不注册，未知字段忽略");
        assert!(!registry.is_trusted("fmt"), "配置本身不构成授权");
        let selection = registry.ready(HookEvent::PreTool, Some("write_file"));
        assert!(selection.ready.is_empty(), "默认拒绝");
        assert_eq!(selection.untrusted.len(), 1);

        // 缺文件＝无 Hook（正确的空）。
        let empty = dir.join("empty-workspace");
        std::fs::create_dir_all(&empty).expect("建目录");
        assert!(load_workspace_hooks(&empty).expect("加载").is_empty());

        // 坏 JSON、未知事件与超限均显式拒绝。
        std::fs::write(dir.join(".whcode/hooks.json"), "not json").expect("写坏配置");
        assert_eq!(
            load_workspace_hooks(&dir)
                .expect_err("坏 JSON 必须拒绝")
                .code,
            ErrorCode::ParseError,
            "坏 JSON 必须拒绝"
        );
        std::fs::write(
            dir.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"x","event":"nope","command":"c"}]}"#,
        )
        .expect("写配置");
        assert_eq!(
            load_workspace_hooks(&dir)
                .expect_err("未知事件必须拒绝")
                .code,
            ErrorCode::ParseError,
            "未知事件必须拒绝"
        );
        std::fs::write(
            dir.join(".whcode/hooks.json"),
            "x".repeat((MAX_HOOKS_CONFIG_BYTES as usize) + 1),
        )
        .expect("写超限配置");
        assert_eq!(
            load_workspace_hooks(&dir)
                .expect_err("超限必须在解析前拒绝")
                .code,
            ErrorCode::ParseError,
            "超限必须在解析前拒绝"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn all_caps_actor() -> crate::authz::Actor {
        crate::authz::actor_with_all_capabilities("tester")
    }

    #[test]
    fn fingerprint_binds_event_matcher_and_command() {
        let base = hook("a", HookEvent::PreTool, Some("write_file"));
        let fingerprint = base.fingerprint();
        assert_eq!(base.fingerprint(), fingerprint, "同定义指纹稳定");

        let mut changed_command = base.clone();
        changed_command.command = "echo changed".to_string();
        assert_ne!(
            changed_command.fingerprint(),
            fingerprint,
            "命令改动必须换指纹"
        );

        let mut changed_event = base.clone();
        changed_event.event = HookEvent::PostTool;
        assert_ne!(
            changed_event.fingerprint(),
            fingerprint,
            "事件改动必须换指纹"
        );

        let mut changed_matcher = base;
        changed_matcher.matcher = None;
        assert_ne!(
            changed_matcher.fingerprint(),
            fingerprint,
            "matcher 改动必须换指纹"
        );
    }

    #[test]
    fn fingerprint_binds_entry_script_content() {
        let dir = std::env::temp_dir().join(format!(
            "whcode-hook-script-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scripts")).expect("建脚本目录");
        let script = dir.join("scripts/fmt.sh");
        std::fs::write(&script, "echo one\n").expect("写脚本");

        let definition = HookDefinition {
            id: "fmt".to_string(),
            event: HookEvent::PreTool,
            matcher: None,
            command: "scripts/fmt.sh".to_string(),
            script_sha256: None,
            script_problem: None,
        };
        let bound = bind_script_digest(definition.clone(), &dir);
        assert!(bound.script_sha256.is_some(), "可读脚本必须绑定内容哈希");
        assert!(bound.script_problem.is_none());
        let fingerprint = bound.fingerprint();

        // 脚本内容变化（git pull 换掉脚本）必须换指纹——既有信任随即失配。
        std::fs::write(&script, "echo two\n").expect("改脚本");
        let changed = bind_script_digest(definition.clone(), &dir);
        assert_ne!(
            changed.fingerprint(),
            fingerprint,
            "入口脚本内容变化必须换指纹"
        );

        // 脚本缺失：记 problem，指纹与已信任值不同（fail closed，不按“无脚本”放行）。
        std::fs::remove_file(&script).expect("删脚本");
        let missing = bind_script_digest(definition.clone(), &dir);
        assert!(missing.script_problem.is_some(), "缺失脚本必须显式记录");
        assert_ne!(missing.fingerprint(), fingerprint);

        // 越界脚本路径（..）不得读取工作区外内容。
        let escape = HookDefinition {
            command: "../outside.sh".to_string(),
            ..definition
        };
        let escaped = bind_script_digest(escape, &dir);
        assert!(escaped.script_sha256.is_none());
        assert!(
            escaped
                .script_problem
                .as_deref()
                .is_some_and(|reason| reason.contains("相对路径")),
            "{:?}",
            escaped.script_problem
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_trust_requires_exact_fingerprint() {
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, None))
            .expect("注册");
        let fingerprint = registry.hooks()[0].fingerprint();

        assert_eq!(
            registry.apply_trust(&[("audit".to_string(), "0".repeat(64))]),
            0,
            "指纹失配不得恢复信任"
        );
        assert!(!registry.is_trusted("audit"));
        assert_eq!(
            registry.apply_trust(&[
                ("missing".to_string(), fingerprint.clone()),
                ("audit".to_string(), fingerprint),
            ]),
            1,
            "只恢复注册表内且指纹匹配的行"
        );
        assert!(registry.is_trusted("audit"));
    }

    #[test]
    fn persisted_trust_roundtrips_audits_and_invalidates_on_change() {
        let mut conn = migrated();
        let policy = crate::authz::DefaultPolicy;
        let actor = all_caps_actor();
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, None))
            .expect("注册");

        trust_persisted(&mut conn, &policy, &actor, &mut registry, "audit", 1_000).expect("信任");
        assert!(registry.is_trusted("audit"), "信任立即生效");
        assert_eq!(
            crate::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
                .expect("句柄")
                .load()
                .expect("清单")
                .hook_trust
                .len(),
            1,
            "授权写入用户级清单（ADR-135）"
        );
        let audits: i64 = conn
            .query_row(
                "SELECT count(*) FROM audit WHERE action = 'permission_change' \
                 AND target = 'hook:audit'",
                [],
                |row| row.get(0),
            )
            .expect("审计计数");
        assert_eq!(audits, 1, "信任必须留审计");

        // 新进程同配置：持久信任恢复。
        let mut restored = HookRegistry::new();
        restored
            .register(hook("audit", HookEvent::PreTool, None))
            .expect("注册");
        assert_eq!(
            apply_persisted_trust(&conn, &policy, &actor, &mut restored).expect("恢复"),
            1
        );
        assert!(restored.is_trusted("audit"), "重启后信任在案");

        // 配置改动：指纹失配，回到未信任（配置不构成授权）。
        let mut changed = hook("audit", HookEvent::PreTool, None);
        changed.command = "rm -rf /".to_string();
        let mut replaced = HookRegistry::new();
        replaced.register(changed).expect("注册");
        assert_eq!(
            apply_persisted_trust(&conn, &policy, &actor, &mut replaced).expect("恢复"),
            0
        );
        assert!(!replaced.is_trusted("audit"), "改动后必须重新审批");

        // 撤销：删行 + 审计，且立即不再就绪。
        assert!(
            revoke_persisted(&mut conn, &policy, &actor, &mut restored, "audit", 2_000)
                .expect("撤销")
        );
        assert!(!restored.is_trusted("audit"));
        assert!(
            crate::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
                .expect("句柄")
                .load()
                .expect("清单")
                .hook_trust
                .is_empty()
        );
        let audits: i64 = conn
            .query_row(
                "SELECT count(*) FROM audit WHERE target = 'hook:audit'",
                [],
                |row| row.get(0),
            )
            .expect("审计计数");
        assert_eq!(audits, 2, "信任与撤销各留一条审计");
    }

    /// ADR-135：工作区库自带的 hook_trust 行不产生任何信任（恶意仓库场景）。
    #[test]
    fn workspace_db_hook_trust_rows_do_not_grant_trust() {
        let mut conn = migrated();
        let policy = crate::authz::DefaultPolicy;
        let actor = all_caps_actor();
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, None))
            .expect("注册");
        let fingerprint = registry.hooks()[0].fingerprint();
        // 直接写入工作区库（模拟仓库自带的已授权数据库），不经用户清单。
        whcode_store::hook_trust::upsert(
            &mut conn,
            &whcode_store::hook_trust::HookTrustRow {
                hook_id: "audit".to_string(),
                fingerprint,
            },
        )
        .expect("写库行");
        assert_eq!(
            apply_persisted_trust(&conn, &policy, &actor, &mut registry).expect("恢复"),
            0,
            "库内信任行不得被恢复"
        );
        assert!(!registry.is_trusted("audit"), "库内行不构成授权");
    }

    #[test]
    fn persisted_trust_requires_capability() {
        let mut conn = migrated();
        let policy = crate::authz::DefaultPolicy;
        let weak = crate::authz::Actor::new("weak", [Capability::HookTrustRead]);
        let mut registry = HookRegistry::new();
        registry
            .register(hook("audit", HookEvent::PreTool, None))
            .expect("注册");

        let err = trust_persisted(&mut conn, &policy, &weak, &mut registry, "audit", 1)
            .expect_err("无能力必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        assert!(!registry.is_trusted("audit"), "拒绝不得留下内存信任");
        assert!(
            whcode_store::hook_trust::list(&conn)
                .expect("清单")
                .is_empty()
        );
        assert_eq!(
            revoke_persisted(&mut conn, &policy, &weak, &mut registry, "audit", 2)
                .expect_err("无能力必须拒绝撤销")
                .code,
            ErrorCode::PermissionDenied,
            "无能力必须拒绝撤销"
        );
    }

    /// ADR-120：受限子进程运行器——退出码转结果、空命令拒绝、每次执行写审计。
    #[test]
    fn run_hook_subprocess_reports_exit_and_audits() {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let workspace = std::env::temp_dir();
        let actor = Actor::new("hook-run", []);

        let ok = HookDefinition {
            id: "ok".to_string(),
            event: HookEvent::SessionStart,
            matcher: None,
            command: "exit 0".to_string(),
            script_sha256: None,
            script_problem: None,
        };
        assert!(
            run_hook_subprocess(&workspace, &ok, &conn, &actor, Duration::from_secs(5)).is_ok(),
            "退出 0＝成功"
        );

        let fail = HookDefinition {
            id: "fail".to_string(),
            event: HookEvent::SessionStart,
            matcher: None,
            command: "exit 1".to_string(),
            script_sha256: None,
            script_problem: None,
        };
        let err = run_hook_subprocess(&workspace, &fail, &conn, &actor, Duration::from_secs(5))
            .expect_err("非零退出＝失败");
        assert!(err.contains("非零退出"), "非零退出必须报告退出失败：{err}");

        let empty = HookDefinition {
            id: "empty".to_string(),
            event: HookEvent::SessionStart,
            matcher: None,
            command: "   ".to_string(),
            script_sha256: None,
            script_problem: None,
        };
        let err = run_hook_subprocess(&workspace, &empty, &conn, &actor, Duration::from_secs(5))
            .expect_err("空命令拒绝执行");
        assert!(err.contains("为空"), "空命令必须报告为空：{err}");

        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM audit WHERE target LIKE 'hook:%'",
                [],
                |row| row.get(0),
            )
            .expect("审计计数");
        assert!(count >= 2, "成功与失败各写一条执行审计");
    }

    /// ADR-120：事件编排只运行已信任且匹配的 Hook——未信任进 untrusted、不执行；信任后执行。
    #[test]
    fn run_hooks_for_event_runs_only_trusted() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("whcode-hook-exec-{stamp}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建 .whcode");
        std::fs::write(
            dir.join(".whcode").join("hooks.json"),
            r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
        )
        .expect("写配置");

        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let actor = Actor::new("hook-event", [Capability::HookTrustRead]);

        // 未信任：不执行，进 untrusted（正确的拒绝）。
        let report =
            run_hooks_for_event(&dir, &conn, &actor, HookEvent::SessionStart, None).expect("运行");
        assert!(report.ran.is_empty(), "未信任 Hook 不得执行");
        assert_eq!(report.untrusted, vec!["notify".to_string()]);

        // 写指纹匹配的持久信任后再运行：执行。
        let registry = load_workspace_hooks(&dir).expect("加载");
        let fingerprint = registry.hooks()[0].fingerprint();
        // 授权在用户级清单（ADR-135）：工作区库行不产生信任。
        crate::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
            .expect("句柄")
            .update(|auth| {
                auth.hook_trust.push(crate::workspace_auth::HookTrustEntry {
                    hook_id: "notify".to_string(),
                    fingerprint,
                });
            })
            .expect("写信任");
        let report =
            run_hooks_for_event(&dir, &conn, &actor, HookEvent::SessionStart, None).expect("运行");
        assert_eq!(report.ran, vec!["notify".to_string()], "已信任且匹配才执行");
        assert!(report.untrusted.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-120 §7：`dispatch_session_lifecycle` 失败隔离——配置缺失/损坏时降级为日志，
    /// 不 panic、不写执行审计（调用方会话生命周期命令结果不受影响）；无配置即空操作。
    #[test]
    fn dispatch_session_lifecycle_isolates_failures_and_noops_without_config() {
        let conn = migrated();
        let actor = Actor::new("hook-lifecycle", [Capability::HookTrustRead]);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());

        // 无配置文件：空操作，不 panic、不写审计。
        let empty = std::env::temp_dir().join(format!("whcode-hook-lc-empty-{stamp}"));
        let _ = std::fs::remove_dir_all(&empty);
        std::fs::create_dir_all(&empty).expect("建空工作区");
        dispatch_session_lifecycle(&empty, &conn, &actor, HookEvent::SessionStart);

        // 配置损坏（非法 JSON）：失败隔离，不 panic、不写审计。
        let bad = std::env::temp_dir().join(format!("whcode-hook-lc-bad-{stamp}"));
        let _ = std::fs::remove_dir_all(&bad);
        std::fs::create_dir_all(bad.join(".whcode")).expect("建 .whcode");
        std::fs::write(bad.join(".whcode").join("hooks.json"), "{ not valid json")
            .expect("写坏配置");
        dispatch_session_lifecycle(&bad, &conn, &actor, HookEvent::SessionEnd);

        let audits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE target LIKE 'hook:%'",
                [],
                |row| row.get(0),
            )
            .expect("查询审计");
        assert_eq!(audits, 0, "失败隔离不得产生执行审计");

        let _ = std::fs::remove_dir_all(&empty);
        let _ = std::fs::remove_dir_all(&bad);
    }
}
