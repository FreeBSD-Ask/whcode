//! # Hook 生命周期、matcher 与信任审批（T449／FR-820／ADR-114）
//!
//! **默认拒绝**：注册的 Hook 一律未信任；只有显式 [`HookRegistry::trust`] 之后
//! [`HookRegistry::ready`] 才会返回它，[`HookRegistry::revoke`] 立即生效。未信任的
//! Hook 以独立清单返回，供前端展示“待审批”，不静默执行。
//!
//! 边界：本模块只做**选择**（事件＋matcher＋信任位），不执行命令、不建线程、不触库；
//! 执行后端与外部 agent 配置导入尚未接线（登记缺口，见 ADR-114）。

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use whcode_domain::{ErrorCode, WhError};

/// Hook 数量上限。
pub const MAX_HOOKS: usize = 16;

/// 单条命令字符上限。
pub const MAX_HOOK_COMMAND_CHARS: usize = 2000;

/// 单条 matcher 的模式数上限。
pub const MAX_MATCHER_PATTERNS: usize = 8;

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
        registry.register(HookDefinition {
            id: entry.id,
            event,
            matcher: entry.matcher,
            command: entry.command,
        })?;
    }
    Ok(registry)
}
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

    /// 显式信任（用户动作；不隐含其他 Hook）。
    ///
    /// # Errors
    ///
    /// Hook 不存在时返回错误。
    pub fn trust(&mut self, id: &str) -> Result<(), WhError> {
        if !self.hooks.iter().any(|hook| hook.id == id) {
            return Err(hook_err(format!("Hook 不存在：{id}")));
        }
        self.trusted.insert(id.to_string());
        Ok(())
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
        }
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
        assert!(registry.trust("missing").is_err(), "不存在的 Hook");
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
        assert!(registry.register(empty_id.clone()).is_err(), "空 ID");
        empty_id.id = "x".to_string();
        empty_id.command = "   ".to_string();
        assert!(registry.register(empty_id).is_err(), "空命令");

        let mut bad_matcher = hook("bad", HookEvent::PreTool, Some("write file"));
        assert!(registry.register(bad_matcher.clone()).is_err(), "非法模式");
        bad_matcher.matcher = Some("a|b|c|d|e|f|g|h|i".to_string());
        assert!(registry.register(bad_matcher).is_err(), "模式数超限");

        registry
            .register(hook("ok", HookEvent::PreTool, None))
            .expect("注册");
        assert!(
            registry
                .register(hook("ok", HookEvent::PreTool, None))
                .is_err(),
            "重复 ID"
        );
        for index in 1..MAX_HOOKS {
            registry
                .register(hook(&format!("h{index}"), HookEvent::SessionStart, None))
                .expect("注册到上限");
        }
        assert!(
            registry
                .register(hook("overflow", HookEvent::SessionStart, None))
                .is_err(),
            "数量上限"
        );
    }

    #[test]
    fn oversized_command_is_rejected() {
        let mut registry = HookRegistry::new();
        let mut oversized = hook("big", HookEvent::SessionStart, None);
        oversized.command = "x".repeat(MAX_HOOK_COMMAND_CHARS + 1);
        assert!(registry.register(oversized).is_err());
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
        assert!(load_workspace_hooks(&dir).is_err());
        std::fs::write(
            dir.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"x","event":"nope","command":"c"}]}"#,
        )
        .expect("写配置");
        assert!(load_workspace_hooks(&dir).is_err(), "未知事件必须拒绝");
        std::fs::write(
            dir.join(".whcode/hooks.json"),
            "x".repeat((MAX_HOOKS_CONFIG_BYTES as usize) + 1),
        )
        .expect("写超限配置");
        assert!(load_workspace_hooks(&dir).is_err(), "超限必须在解析前拒绝");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
