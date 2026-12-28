//! turn 工具执行（006 SA-002 从 `turn.rs` 按面拆出）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};
use whcode_domain::RuntimeExecutionStatus;
use whcode_domain::WhError;
use whcode_domain::approval::ApprovalOutcome;
use whcode_llm::CancelToken;
use whcode_llm::provider::LlmToolCall;
use whcode_store::tool_exec::{mark_running, record_intent, record_result};
use whcode_tools::{
    DEFERRED_TOOL_CALL_NAME, MAX_REACHABILITY_TOOLS, ReachabilityPolicy, ReachabilitySnapshot,
    TOOL_SEARCH_NAME, ToolSearchOutcome, ToolSearchQuery, parse_search_query,
    resolve_deferred_call, search_tools,
};

use crate::approval::ApprovalGate;
use crate::authz::{Actor, Capability, Policy, require};

/// 前像目标路径（T289／FR-776）：写类工具执行前要抓前像的文件清单。
///
/// `write_file`／`edit_file` 取 `path`；`apply_patch`（REC-003 增量二）取 patch
/// 规范化解析后的每个文件路径——解析失败返回空表（工具本身会以解析错误失败且
/// 不写盘，这里不把解析错误改写成前像错误）。其它工具无前像。
pub(crate) fn preimage_targets_for(tool: &str, arguments: &serde_json::Value) -> Vec<String> {
    match tool {
        whcode_tools::WRITE_FILE_TOOL | whcode_tools::EDIT_FILE_TOOL => {
            let raw = arguments
                .get("path")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            vec![raw.trim().to_string()]
        }
        whcode_tools::APPLY_PATCH_TOOL => {
            let patch = arguments
                .get("patch")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            whcode_tools::parse_patch(patch)
                .map(|files| files.into_iter().map(|file| file.path).collect())
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// 工具输入哈希（三步登记的 input_hash；name + arguments 的 FNV 视图）。
pub(crate) fn tool_input_hash(name: &str, arguments: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    arguments.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// 重复调用提醒阈值（T355／FR-790／ADR-044 修订）：同工具＋同参数＋同输出到第 3 次提醒。
pub(crate) const REPEAT_HINT_THRESHOLD: u32 = 3;

/// 单 turn 跟踪上限（有界：超出后丢弃最旧条目，不随调用次数增长）。
pub(crate) const MAX_TRACKED_REPEATS: usize = 16;

/// 单 turn 的重复调用跟踪（纯内存、有界、无锁）。
#[derive(Default)]
pub(crate) struct RepeatTracker {
    pub(crate) entries: std::collections::VecDeque<RepeatEntry>,
}

pub(crate) struct RepeatEntry {
    /// 工具名＋参数哈希＋输出哈希。
    fingerprint: String,
    /// 命中次数。
    repeats: u32,
    /// 是否已提醒过（每个指纹每 turn 至多一次）。
    hinted: bool,
}

impl RepeatTracker {
    /// 记录一次调用；返回 `Some(次数)` 表示本次应发一次提醒。
    pub(crate) fn observe(&mut self, tool: &str, arguments: &str, output: &str) -> Option<u32> {
        let fingerprint = format!(
            "{}:{}:{}",
            tool,
            tool_input_hash(tool, arguments),
            text_hash(output)
        );
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.fingerprint == fingerprint)
        {
            entry.repeats = entry.repeats.saturating_add(1);
            if entry.repeats >= REPEAT_HINT_THRESHOLD && !entry.hinted {
                entry.hinted = true;
                return Some(entry.repeats);
            }
            return None;
        }
        if self.entries.len() >= MAX_TRACKED_REPEATS {
            self.entries.pop_front();
        }
        self.entries.push_back(RepeatEntry {
            fingerprint,
            repeats: 1,
            hinted: false,
        });
        None
    }
}

/// 文本指纹（进程内比较用；与 [`tool_input_hash`] 同一种哈希，不落库）。
pub(crate) fn text_hash(text: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// 工具搜索开启时保持常驻（始终携带完整 schema）的内建工具。
///
/// 映射依据上游常驻名单（Read／Write／Edit／Glob／Grep／Bash／Skill／ToolSearch 等，
/// 见 004 盘点卡 z.B.012 引用的设计规格）：基础读写、检索与 shell 是执行任何任务的
/// 最低集；其余（后台任务、目标验证、LSP、子代理）按需搜索后再加载，
/// 以节省上下文并保持首轮清单稳定。名单里不存在的工具由构造时过滤。
pub(crate) const RESIDENT_TOOL_NAMES: [&str; 8] = [
    "read_file",
    "write_file",
    "edit_file",
    "list_dir",
    "glob",
    "grep",
    "shell",
    "skill",
];

/// 本 turn 的工具搜索状态：策略、发现集合与检索提示。
///
/// 发现集合只来自真实搜索命中，活在本 turn 内；不写库、不跨请求缓存。
pub(crate) struct ReachabilityState {
    enabled: bool,
    policy: ReachabilityPolicy,
    pub(crate) discovered: BTreeSet<String>,
    hints: BTreeMap<String, String>,
}

impl ReachabilityState {
    pub(crate) fn new(
        enabled: bool,
        registry: &whcode_tools::ToolRegistry,
    ) -> Result<Self, WhError> {
        let mut policy = ReachabilityPolicy::new();
        if enabled {
            policy.add_control(&[TOOL_SEARCH_NAME, DEFERRED_TOOL_CALL_NAME])?;
            let resident: Vec<&str> = RESIDENT_TOOL_NAMES
                .iter()
                .copied()
                .filter(|name| registry.get(name).is_some())
                .collect();
            policy.add_resident(&resident)?;
        }
        Ok(Self {
            enabled,
            policy,
            discovered: BTreeSet::new(),
            hints: BTreeMap::new(),
        })
    }

    /// 当前发现集合下的可达性快照；未开启时为 `None`（调用方沿用全量清单）。
    ///
    /// `external` 是本步的 MCP 工具目录（名＋描述）：并入快照后，ToolSearch 能搜到它们，
    /// DeferredToolCall 也按“延迟工具”准入；它们默认延迟（上游同口径）。
    pub(crate) fn snapshot(
        &self,
        registry: &whcode_tools::ToolRegistry,
        external: &[whcode_tools::ExternalTool],
    ) -> Result<Option<ReachabilitySnapshot>, WhError> {
        if !self.enabled {
            return Ok(None);
        }
        ReachabilitySnapshot::build_with_external(
            registry,
            &self.policy,
            &self.discovered,
            external,
        )
        .map(Some)
    }
}

/// 工具搜索的空匹配说明（自有措辞；不复制上游文案）。
pub(crate) const TOOL_SEARCH_EMPTY_TEXT: &str = "没有匹配的延迟工具。已加载的工具不需再搜索；\
     请检查拼写、改用别名，或换更宽的关键词。";

/// 工具搜索结果的模型面正文：命中工具的定义＋调用指引（Local 语义）。
///
/// `external` 是注册表之外的工具条目（MCP 工具名 → provider 清单条目）：它们的定义
/// 不在 `ToolRegistry` 里，必须从本步清单取，否则搜索命中了却展开不出 schema。
pub(crate) fn render_tool_search(
    outcome: &ToolSearchOutcome,
    registry: &whcode_tools::ToolRegistry,
    external: &BTreeMap<String, Value>,
) -> String {
    if outcome.matches.is_empty() {
        return TOOL_SEARCH_EMPTY_TEXT.to_string();
    }
    let mut functions = String::new();
    let mut names: Vec<String> = Vec::new();
    for hit in &outcome.matches {
        let entry = if let Some(tool) = registry.get(&hit.name) {
            let descriptor = tool.descriptor();
            json!({
                "description": descriptor.description,
                "name": descriptor.name,
                "parameters": descriptor.parameters_schema(),
            })
        } else if let Some(entry) = external.get(&hit.name) {
            entry.clone()
        } else {
            continue;
        };
        functions.push_str(&format!("<function>{entry}</function>\n"));
        names.push(hit.name.clone());
    }
    let mut text = String::new();
    if !functions.is_empty() {
        text.push_str("<functions>\n");
        text.push_str(&functions);
        text.push_str("</functions>\n");
        text.push_str(&format!(
            "已加载：{}。现在用 DeferredToolCall 调用（{{\"name\":\"<工具名>\",\"input\":{{...}}}}），\
             按上方 schema 填写参数；调用前无需再次 ToolSearch。",
            names.join("、")
        ));
    }
    if outcome.truncated {
        text.push_str(&format!(
            "\n（关键词命中超过结果上限，只显示前 {} 条；可缩小关键词或提高 max_results）",
            outcome.matches.len()
        ));
    }
    text
}

/// 展示面文本的有界化（与 [`whcode_tools::registry::MAX_OUTPUT_VALUE_BYTES`] 同口径）。
///
/// 事件载荷不得承载无界正文（NFR-215）：超出上限按字符边界截断并显式标记。
pub(crate) fn bound_display_text(text: &str) -> String {
    let limit = whcode_tools::registry::MAX_OUTPUT_VALUE_BYTES;
    if text.len() <= limit {
        return text.to_string();
    }
    let mut cut = limit;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…[truncated]", &text[..cut])
}

/// 工具搜索的结构化失败结果（turn 继续，不中断）。
pub(crate) fn tool_failure(
    text: String,
    code: Option<&str>,
) -> (
    RuntimeExecutionStatus,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    (
        RuntimeExecutionStatus::Failed,
        text,
        None,
        None,
        None,
        code.map(str::to_string),
    )
}

/// 执行一次 `ToolSearch`：解析 query → 有界搜索 → 记录发现 → 渲染结果。
pub(crate) fn execute_tool_search(
    registry: &whcode_tools::ToolRegistry,
    snapshot: &ReachabilitySnapshot,
    state: &mut ReachabilityState,
    arguments: &Value,
    external: &BTreeMap<String, Value>,
) -> (
    RuntimeExecutionStatus,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let raw_query = arguments.get("query").and_then(Value::as_str).unwrap_or("");
    let query: ToolSearchQuery = match parse_search_query(raw_query) {
        Ok(query) => query,
        Err(err) => return tool_failure(format!("ToolSearch 参数非法：{}", err.message), None),
    };
    let max_results = arguments
        .get("max_results")
        .and_then(Value::as_u64)
        .map(|value| usize::try_from(value).unwrap_or(usize::MAX));
    let outcome = search_tools(registry, snapshot, &state.hints, &query, max_results);
    // 记录发现：只记真实命中，集合与目录同上限（不无界增长）。
    for hit in &outcome.matches {
        if state.discovered.len() >= MAX_REACHABILITY_TOOLS {
            return tool_failure(
                format!("已发现工具超过 {MAX_REACHABILITY_TOOLS} 项上限，拒绝继续记录"),
                None,
            );
        }
        state.discovered.insert(hit.name.clone());
    }
    let text = render_tool_search(&outcome, registry, external);
    // ToolSearch 的展示面就是“已加载”清单：前端卡片据 output_text 显示发现结果。
    let display = bound_display_text(&text);
    (
        RuntimeExecutionStatus::Completed,
        text,
        None,
        None,
        Some(display),
        None,
    )
}

/// 执行单个工具调用：权限面 → 校验 → **审批闸门** → 三步登记（prepared→running→终态）→
/// 执行 → role:tool 结果文本。任何失败都转为**结构化失败结果**回填给模型（turn 继续），
/// 不中断循环、不伪造成功（FR-718/ADR-048 §2.4—2.7）。
///
/// 第五个返回值是结构化错误码（`permission_denied`／`approval_unavailable`／
/// `approval_cancelled`／`approval_audit_failed` 等，进 `ToolCallFinished` 事件；
/// ADR-064）。`allow` 规则与未注入闸门时错误码恒为 `None`。
///
/// `mcp__` 前缀的调用走 MCP 投影路径（FR-737、ADR-054 §2.8/2.10）。
/// `ToolSearch`／`DeferredToolCall` 两个控制入口在本函数内分派（z.B.012）：
/// 前者更新发现集合，后者解包后递归一次普通执行（禁止再包装）。
#[expect(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、上下文、请求、进度、观察者、审批、时间等各自独立）；收敛为参数结构体属独立重构"
)]
pub(crate) fn execute_tool_call(
    conn: &mut duckdb::Connection,
    policy: &dyn Policy,
    actor: &Actor,
    registry: &whcode_tools::ToolRegistry,
    mcp: &mut whcode_mcp::McpManager,
    cancel: &CancelToken,
    session: &str,
    workspace_root: Option<&Path>,
    exec_id: &str,
    tool_call: &LlmToolCall,
    mut approval: Option<&mut ApprovalGate<'_>>,
    shell: Option<&whcode_tools::ShellGovernance>,
    now_ms: u64,
    reachability: &mut ReachabilityState,
    reachability_snapshot: Option<&ReachabilitySnapshot>,
    external_tools: &BTreeMap<String, Value>,
) -> (
    RuntimeExecutionStatus,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    // 权限面（T217 v1 和解）：读工具 SessionRead、写工具 SessionCreate——
    // 专用 WorkspaceWrite 能力归 P2-1 动态权限 broker（ADR-048 §2.7 注记）。
    let capability_for = |scope| match scope {
        whcode_tools::SideEffectScope::ReadOnly => Capability::SessionRead,
        // 会话状态写与工作区写同属写类（v1 和解，ADR-048 §2.7 注记）。
        whcode_tools::SideEffectScope::WorkspaceWrite
        | whcode_tools::SideEffectScope::SessionState => Capability::SessionCreate,
        // 进程执行（shell 工具，T290／ADR-070）按写类授权——真正的闸门是审批层
        // （per-tool Ask 种子＋白名单降级），能力面只回答"会话内可执行"。
        whcode_tools::SideEffectScope::ProcessSpawn => Capability::SessionCreate,
    };
    let fail = |status, text: String, side_effect: Option<String>| {
        (status, text, side_effect, None, None, None)
    };
    let fail_code =
        |status, text: String, code: &str| (status, text, None, None, None, Some(code.to_string()));

    // FR-737：MCP 投影工具——动态名不进内置注册表，命名空间前缀分派。
    if let Some((server, tool_name)) = whcode_mcp::parse_tool_name(&tool_call.name) {
        return execute_mcp_tool_call(
            conn, policy, actor, mcp, cancel, &server, &tool_name, exec_id, tool_call, approval,
            now_ms,
        );
    }

    // z.B.012：两个控制入口在注册表查找之前分派。
    // ToolSearch 更新本 turn 的发现集合；DeferredToolCall 解包后递归一次普通执行
    // （目标必为延迟工具，因此不会再次进入包装分支；权限、审批、Hook、结果登记全复用）。
    if let Some(snapshot) = reachability_snapshot {
        if tool_call.name == TOOL_SEARCH_NAME {
            let arguments = match serde_json::from_str::<serde_json::Value>(&tool_call.arguments) {
                Ok(value) => value,
                Err(err) => {
                    return tool_failure(format!("ToolSearch 参数不是合法 JSON：{err}"), None);
                }
            };
            return execute_tool_search(
                registry,
                snapshot,
                reachability,
                &arguments,
                external_tools,
            );
        }
        if tool_call.name == DEFERRED_TOOL_CALL_NAME {
            let arguments = match serde_json::from_str::<serde_json::Value>(&tool_call.arguments) {
                Ok(value) => value,
                Err(err) => {
                    return tool_failure(
                        format!("DeferredToolCall 参数不是合法 JSON：{err}"),
                        Some("deferred_invalid_input"),
                    );
                }
            };
            let call = match resolve_deferred_call(snapshot, &arguments) {
                Ok(call) => call,
                Err(rejection) => {
                    return tool_failure(rejection.message().to_string(), Some(rejection.code()));
                }
            };
            let inner = LlmToolCall {
                id: tool_call.id.clone(),
                name: call.name().to_string(),
                arguments: call.input().to_string(),
                thought_signature: tool_call.thought_signature.clone(),
            };
            return execute_tool_call(
                conn,
                policy,
                actor,
                registry,
                mcp,
                cancel,
                session,
                workspace_root,
                exec_id,
                &inner,
                approval,
                shell,
                now_ms,
                reachability,
                None,
                external_tools,
            );
        }
    }

    let Some(tool) = registry.get(tool_call.name.as_str()) else {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("工具 {} 不存在：可用工具见注册表清单", tool_call.name),
            None,
        );
    };
    let descriptor = tool.descriptor();
    if let Err(err) = require(policy, actor, capability_for(descriptor.side_effect_scope)) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("工具 {} 被权限面拒绝：{err}", tool_call.name),
            None,
        );
    }
    let arguments: serde_json::Value = match serde_json::from_str(&tool_call.arguments) {
        Ok(value) => value,
        Err(err) => {
            return fail(
                RuntimeExecutionStatus::Failed,
                format!("工具 {} 参数不是合法 JSON：{err}", tool_call.name),
                None,
            );
        }
    };
    if let Err(err) = whcode_tools::validate_arguments(&descriptor, &arguments) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("工具 {} 参数校验失败：{err}", tool_call.name),
            None,
        );
    }
    let Some(workspace) = workspace_root else {
        return fail(
            RuntimeExecutionStatus::Failed,
            "工具执行未绑定工作区（装配缺口）：本轮工具调用全部拒绝".to_string(),
            None,
        );
    };

    // ── 计划模式退出复核（T287／FR-774／ADR-067 决策 3）─────────────────
    // 进入计划模式不需审批；**退出**必须经人复核：伪工具名 `plan_mode_exit` 在交互装配
    // 登记为内置 `ask`。无应答者（CUI／TUI 非交互）一律 fail-closed 并指明用户通道，
    // 不得把“没人可问”当成“已允许”。该判定在通用审批闸门之前，避免被默认规则放过。
    if tool_call.name == whcode_tools::PLAN_MODE_TOOL {
        match whcode_tools::plan_active_from_arguments(&arguments) {
            Ok(true) => {}
            Ok(false) => {
                let Some(gate) = approval.as_deref_mut() else {
                    return fail_code(
                        RuntimeExecutionStatus::Failed,
                        "计划模式退出需要人工确认：当前前端没有审批应答面；请由用户执行 \
                         `whcode session plan --session <ID> --off` 或经 Web `POST /api/plan` 关闭"
                            .to_string(),
                        "approval_unavailable",
                    );
                };
                let decision = match gate.authorize_with_conn(
                    conn,
                    exec_id,
                    whcode_tools::PLAN_MODE_EXIT_RULE,
                    descriptor.side_effect_scope,
                    now_ms,
                ) {
                    Ok(decision) => decision,
                    Err(err) => {
                        return fail_code(
                            RuntimeExecutionStatus::Failed,
                            format!("计划模式退出审批登记失败：{err}；本次调用未执行"),
                            "approval_audit_failed",
                        );
                    }
                };
                if !decision.is_allowed() {
                    let (code, reason) = match decision.outcome {
                        ApprovalOutcome::Rejected => (
                            "permission_denied",
                            "退出计划模式被用户拒绝（不要重复调用；请按用户反馈修订计划）",
                        ),
                        ApprovalOutcome::Cancelled => {
                            ("approval_cancelled", "退出审批被撤回（本次调用未执行）")
                        }
                        _ => (
                            "approval_unavailable",
                            "退出计划模式需要人工审批但当前无可用应答者（本次调用未执行）",
                        ),
                    };
                    return fail_code(
                        RuntimeExecutionStatus::Failed,
                        format!("{reason}；命中规则 {}", decision.rule.as_str()),
                        code,
                    );
                }
                // ── 充分性前置（FR-795／ADR-085）──────────────────────────
                // 计划模式退出是“执行前”的最后一个可判定点：用户已批准动手，三元组
                // （要求＝当前任务标题、检查点＝验收条件、手段＝注册表工具）须先算出
                // 无反例。会话没有未完成任务时返回 None（正确的空），不阻断。
                // 审计过程本身失败按 fail-closed 处理，不把“查不了”当成“没问题”。
                let available_refs: Vec<&str> = registry
                    .descriptors()
                    .iter()
                    .map(|item| item.name)
                    .collect();
                if let Err(err) = crate::coherence::preflight(
                    conn,
                    policy,
                    actor,
                    session,
                    &available_refs,
                    now_ms,
                ) {
                    let code = if matches!(err.code, whcode_domain::ErrorCode::InvalidState) {
                        "sufficiency_incomplete"
                    } else {
                        "coherence_audit_failed"
                    };
                    return fail_code(
                        RuntimeExecutionStatus::Failed,
                        format!("充分性前置未通过：{err}；本次退出未执行，请先补齐计划"),
                        code,
                    );
                }
            }
            Err(err) => {
                return fail_code(
                    RuntimeExecutionStatus::Failed,
                    format!("计划模式参数校验失败：{err}"),
                    "invalid_state",
                );
            }
        }
    }

    // ── 审批闸门（T255／FR-744／ADR-064）──────────────────────────────
    // 位置固定在“参数校验之后、三步登记之前”：受理前拒绝不产生登记行（ADR-048 §2.4），
    // 且被拒绝的调用不进入执行面。审计失败同样阻断执行（沿用 T264 口径）。
    if let Some(gate) = approval {
        // shell（T290／ADR-070）：白名单降级在规则层预解析——Allow 仅对白名单命中的
        // 单命令生效，其余一律 Ask；闸门只负责请求、应答与成对审计。
        let authorized = if tool_call.name == whcode_tools::SHELL_TOOL {
            // arguments 是 JSON 字符串：解析失败按不命中处理（工具层随后会显式拒绝）。
            let arguments = serde_json::from_str::<serde_json::Value>(&tool_call.arguments).ok();
            let whitelist_ok = shell
                .is_some_and(|governance| arguments.as_ref().is_some_and(|a| governance.allows(a)));
            // REC-003：命令只读分级只拼进审批展示（display_reason），不参与规则判定——
            // 分级是情报，不是授权；放宽审批须用户批准 + ADR。
            let display_hint = arguments
                .as_ref()
                .and_then(|arguments| arguments.get("script"))
                .and_then(serde_json::Value::as_str)
                .map(whcode_tools::describe_command_risk);
            let rule = gate.shell_rule(whitelist_ok);
            gate.authorize_shell_with_conn(conn, exec_id, rule, now_ms, display_hint)
        } else {
            gate.authorize_with_conn(
                conn,
                exec_id,
                &tool_call.name,
                descriptor.side_effect_scope,
                now_ms,
            )
        };
        let decision = match authorized {
            Ok(decision) => decision,
            Err(err) => {
                return fail_code(
                    RuntimeExecutionStatus::Failed,
                    format!(
                        "工具 {} 审批登记失败：{err}；本次调用未执行（审计失败阻断执行）",
                        tool_call.name
                    ),
                    "approval_audit_failed",
                );
            }
        };
        if !decision.is_allowed() {
            let (code, reason) = match decision.outcome {
                ApprovalOutcome::Rejected => (
                    "permission_denied",
                    "被审批规则拒绝（不可重试：不要重复调用同一工具）",
                ),
                ApprovalOutcome::Cancelled => {
                    ("approval_cancelled", "审批被撤回（本次调用未执行）")
                }
                _ => (
                    "approval_unavailable",
                    "需要人工审批但当前无可用应答者（本次调用未执行，不得视为已允许）",
                ),
            };
            return fail_code(
                RuntimeExecutionStatus::Failed,
                format!(
                    "工具 {} {reason}；命中规则 {}",
                    tool_call.name,
                    decision.rule.as_str()
                ),
                code,
            );
        }
    }

    // 三步登记（T215）：prepared → running → 终态；登记失败转为执行失败（不伪造）。
    let input_hash = tool_input_hash(&tool_call.name, &tool_call.arguments);
    if let Err(err) = record_intent(conn, exec_id, &tool_call.id, &input_hash) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("工具 {} 登记意图失败：{err}", tool_call.name),
            None,
        );
    }
    if let Err(err) = mark_running(conn, exec_id, now_ms) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("工具 {} 标记运行失败：{err}", tool_call.name),
            None,
        );
    }
    // 协作式预算（T267／FR-757）：只对声明 `timeout_ms` 的工具生效；执行器不强杀代码，
    // 由工具在自有循环里检查截止时间并主动返回 `ToolTimeout`。声明值按
    // `MAX_TOOL_TIMEOUT_MS` 截断（effective_deadline 统一收口）。
    let deadline =
        whcode_tools::effective_deadline(descriptor.timeout_ms, std::time::Instant::now());
    // ── 文件前像抓取（T289／FR-776／ADR-068 决策 5）────────────────────
    // 抓取在执行**之前**（前像 = 改前内容）；登记在执行**成功之后**（见 Ok 分支）。
    // 抓取失败＝装配缺口，显式失败；新建文件 Absent、超限／非 UTF-8 显式跳过登记。
    // apply_patch 是多文件写（REC-003 增量二）：目标路径取自 patch 的规范化解析结果，
    // 任一文件抓取失败即整体不执行（与 write_file 同口径，fail-closed）。
    let preimage_targets = preimage_targets_for(&tool_call.name, &arguments);
    let mut preimages: Vec<(String, crate::preimage::PreimageCapture)> =
        Vec::with_capacity(preimage_targets.len());
    for path in &preimage_targets {
        match crate::preimage::capture(workspace, path) {
            Ok(capture) => preimages.push((path.clone(), capture)),
            Err(err) => {
                // 已 mark_running：必须落终态，否则留“运行中”孤儿（信号链完备）。
                if let Err(record_err) = record_result(
                    conn,
                    exec_id,
                    RuntimeExecutionStatus::Failed,
                    None,
                    None,
                    now_ms,
                ) {
                    return fail(
                        RuntimeExecutionStatus::Failed,
                        format!(
                            "工具 {} 前像抓取失败且终态登记失败：{err}；{record_err}；本次调用未执行",
                            tool_call.name
                        ),
                        None,
                    );
                }
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!(
                        "工具 {} 前像抓取失败：{err}；本次调用未执行",
                        tool_call.name
                    ),
                    None,
                );
            }
        }
    }
    match tool.execute_with_deadline(workspace, &arguments, deadline) {
        Ok(output) => {
            // 输出契约（T269／FR-759）：schema 校验 → 模型面投影 → 统一截断。
            // 纯文本工具（无结构值）原样通过；校验失败按**结构化错误**失败，不当作成功。
            let output = match tool.finalize(&arguments, output) {
                Ok(output) => output,
                Err(err) => {
                    if let Err(record_err) = record_result(
                        conn,
                        exec_id,
                        RuntimeExecutionStatus::Failed,
                        None,
                        None,
                        now_ms,
                    ) {
                        return fail(
                            RuntimeExecutionStatus::Failed,
                            format!(
                                "工具 {} 输出违约且结果登记失败：{err}；{record_err}",
                                tool_call.name
                            ),
                            None,
                        );
                    }
                    return fail(
                        RuntimeExecutionStatus::Failed,
                        format!(
                            "工具 {} 输出不符合声明契约（output_schema）：{err}",
                            tool_call.name
                        ),
                        None,
                    );
                }
            };
            let display_value = output.display_value();
            // 前像登记（T289／FR-776）：只在执行成功后落，且先于 Completed 终态——
            // 登记失败时该调用以 Failed 收口（文件改动已发生，不得伪装成“没写过”）。
            // apply_patch 逐文件登记（REC-003 增量二），任一失败同样收口为 Failed。
            for (path, capture) in preimages {
                if let Err(err) =
                    crate::preimage::record_after_success(conn, session, exec_id, &path, capture)
                {
                    if let Err(record_err) = record_result(
                        conn,
                        exec_id,
                        RuntimeExecutionStatus::Failed,
                        None,
                        None,
                        now_ms,
                    ) {
                        return fail_code(
                            RuntimeExecutionStatus::Failed,
                            format!(
                                "工具 {} 已执行，但前像登记失败（{path}）且终态登记失败：{err}；{record_err}；文件改动已保留",
                                tool_call.name
                            ),
                            "preimage_record_failed",
                        );
                    }
                    return fail_code(
                        RuntimeExecutionStatus::Failed,
                        format!(
                            "工具 {} 已执行，但前像登记失败（{path}）：{err}；文件改动已保留，该次调用不可恢复",
                            tool_call.name
                        ),
                        "preimage_record_failed",
                    );
                }
            }
            if let Err(err) = record_result(
                conn,
                exec_id,
                RuntimeExecutionStatus::Completed,
                output.truncated.then_some("output:truncated"),
                None,
                now_ms,
            ) {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!("工具 {} 登记结果失败：{err}", tool_call.name),
                    None,
                );
            }
            let marker = if output.truncated { "[已截断] " } else { "" };
            (
                RuntimeExecutionStatus::Completed,
                format!(
                    "工具 {} 执行成功：\n{}{}",
                    tool_call.name, marker, output.content
                ),
                None,
                display_value,
                output.display_text(),
                None,
            )
        }
        Err(err) => {
            let timed_out = err.code == whcode_domain::ErrorCode::ToolTimeout;
            // timed_out=true 的结构化载体是 `TimedOut` 终态（store 恢复语义早已接受）；
            // 超时无输出也无副作用，两个引用槽位都保持 None（不塞魔法字符串）。
            let status = if timed_out {
                RuntimeExecutionStatus::TimedOut
            } else {
                RuntimeExecutionStatus::Failed
            };
            if let Err(record_err) = record_result(conn, exec_id, status, None, None, now_ms) {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!(
                        "工具 {} 执行失败且结果登记失败：{err}；{record_err}",
                        tool_call.name
                    ),
                    None,
                );
            }
            if timed_out {
                (
                    RuntimeExecutionStatus::TimedOut,
                    format!(
                        "工具 {} 执行超时（tool_timeout：已停止等待，本次结果作废，不得重试同一调用）",
                        tool_call.name
                    ),
                    None,
                    None,
                    None,
                    Some("tool_timeout".to_string()),
                )
            } else {
                (
                    RuntimeExecutionStatus::Failed,
                    format!("工具 {} 执行失败：{err}", tool_call.name),
                    None,
                    None,
                    None,
                    Some(err.code.as_str().to_string()),
                )
            }
        }
    }
}

/// MCP 投影工具执行（FR-737、ADR-054 §2.8/2.10）：权限面 **fail-closed**（外部服务
/// 器代码不可信，一律按 SessionCreate 写权限判定）→ 参数只验 JSON 对象形态
/// （inputSchema 契约由服务器侧执行）→ **审批闸门**（ADR-064：MCP 工具按
/// `WorkspaceWrite` 范围解析规则，规则面对外部工具同样生效，不留审批绕过口）→
/// 三步登记与内置工具同一条管线 → tools/call（超时看门狗 + 取消感知）→ `role:tool`
/// 回填。isError 按失败回填，不伪造成功。
#[expect(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、上下文、请求、进度、观察者、审批、时间等各自独立）；收敛为参数结构体属独立重构"
)]
pub(crate) fn execute_mcp_tool_call(
    conn: &mut duckdb::Connection,
    policy: &dyn Policy,
    actor: &Actor,
    mcp: &mut whcode_mcp::McpManager,
    cancel: &CancelToken,
    server: &str,
    tool_name: &str,
    exec_id: &str,
    tool_call: &LlmToolCall,
    approval: Option<&mut ApprovalGate<'_>>,
    now_ms: u64,
) -> (
    RuntimeExecutionStatus,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let fail = |status, text: String| {
        (
            status,
            text,
            Some("mcp:external".to_string()),
            None,
            None,
            None,
        )
    };
    let fail_code = |status, text: String| {
        (
            status,
            text,
            Some("mcp:external".to_string()),
            None,
            None,
            Some("permission_denied".to_string()),
        )
    };
    // 权限面 fail-closed（ADR-054 §2.8）：MCP 工具不区分读写，统一按写权限。
    if let Err(err) = require(policy, actor, Capability::SessionCreate) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("MCP 工具 {} 被权限面拒绝：{err}", tool_call.name),
        );
    }
    let arguments: serde_json::Value =
        match serde_json::from_str::<serde_json::Value>(&tool_call.arguments) {
            Ok(value) if value.is_object() => value,
            Ok(_) => {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!("MCP 工具 {} 参数必须是 JSON 对象", tool_call.name),
                );
            }
            Err(err) => {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!("MCP 工具 {} 参数不是合法 JSON：{err}", tool_call.name),
                );
            }
        };
    // 审批闸门（ADR-064）：外部工具按写范围解析规则（fail-closed），受理前拒绝不登记。
    if let Some(gate) = approval {
        let decision = match gate.authorize_with_conn(
            conn,
            exec_id,
            &tool_call.name,
            whcode_tools::SideEffectScope::WorkspaceWrite,
            now_ms,
        ) {
            Ok(decision) => decision,
            Err(err) => {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!(
                        "MCP 工具 {} 审批登记失败：{err}；本次调用未执行（审计失败阻断执行）",
                        tool_call.name
                    ),
                );
            }
        };
        if !decision.is_allowed() {
            return fail_code(
                RuntimeExecutionStatus::Failed,
                format!(
                    "MCP 工具 {} 需要人工审批但未获批准（outcome={}；命中规则 {}；本次调用未执行）",
                    tool_call.name,
                    decision.outcome.as_str(),
                    decision.rule.as_str()
                ),
            );
        }
    }
    // 三步登记：prepared → running → 终态（与内置工具同一条管线，FR-737）。
    let input_hash = tool_input_hash(&tool_call.name, &tool_call.arguments);
    if let Err(err) = record_intent(conn, exec_id, &tool_call.id, &input_hash) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("MCP 工具 {} 登记意图失败：{err}", tool_call.name),
        );
    }
    if let Err(err) = mark_running(conn, exec_id, now_ms) {
        return fail(
            RuntimeExecutionStatus::Failed,
            format!("MCP 工具 {} 标记运行失败：{err}", tool_call.name),
        );
    }
    let cancel_flag = whcode_mcp::CancelFlag::from_shared(cancel.shared_flag());
    match mcp.call_tool(server, tool_name, &arguments, Some(cancel_flag)) {
        Ok(output) => {
            let status = if output.is_error {
                RuntimeExecutionStatus::Failed
            } else {
                RuntimeExecutionStatus::Completed
            };
            if let Err(err) = record_result(
                conn,
                exec_id,
                status,
                output.truncated.then_some("output:truncated"),
                None,
                now_ms,
            ) {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!("MCP 工具 {} 登记结果失败：{err}", tool_call.name),
                );
            }
            let marker = if output.truncated { "[已截断] " } else { "" };
            let error_note = if output.is_error {
                "（服务器报告执行失败）"
            } else {
                ""
            };
            let non_text = if output.non_text_count > 0 {
                format!("（非文本内容块 ×{} 已省略）", output.non_text_count)
            } else {
                String::new()
            };
            let error_code = if output.is_error {
                Some("mcp_tool_error".to_string())
            } else {
                None
            };
            (
                status,
                format!(
                    "MCP 工具 {} 执行{}：\n{}{}{}{}",
                    tool_call.name,
                    if output.is_error { "失败" } else { "成功" },
                    marker,
                    output.text,
                    error_note,
                    non_text
                ),
                Some("mcp:external".to_string()),
                None,
                Some(bound_display_text(&output.text)),
                error_code,
            )
        }
        Err(err) => {
            if let Err(record_err) = record_result(
                conn,
                exec_id,
                RuntimeExecutionStatus::Failed,
                None,
                None,
                now_ms,
            ) {
                return fail(
                    RuntimeExecutionStatus::Failed,
                    format!(
                        "MCP 工具 {} 执行失败且结果登记失败：{err}；{record_err}",
                        tool_call.name
                    ),
                );
            }
            fail(
                RuntimeExecutionStatus::Failed,
                format!("MCP 工具 {} 执行失败：{err}", tool_call.name),
            )
        }
    }
}
