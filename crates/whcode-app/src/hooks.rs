//! # Hook 生命周期、matcher 与信任审批（T449／FR-820／ADR-114）
//!
//! **默认拒绝**：注册的 Hook 一律未信任；只有显式 [`HookRegistry::trust`] 之后
//! [`HookRegistry::ready`] 才会返回它，[`HookRegistry::revoke`] 立即生效。未信任的
//! Hook 以独立清单返回，供前端展示“待审批”，不静默执行。
//!
//! 边界：本模块只做**选择**（事件＋matcher＋信任位），不执行命令、不建线程、不触库；
//! 执行后端与外部 agent 配置导入尚未接线（登记缺口，见 ADR-114）。

use std::collections::BTreeSet;

use whcode_domain::{ErrorCode, WhError};

/// Hook 数量上限。
pub const MAX_HOOKS: usize = 16;

/// 单条命令字符上限。
pub const MAX_HOOK_COMMAND_CHARS: usize = 2000;

/// 单条 matcher 的模式数上限。
pub const MAX_MATCHER_PATTERNS: usize = 8;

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
}

/// Hook 定义（注册时冻结）。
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
}
