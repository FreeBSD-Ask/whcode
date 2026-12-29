//! # 上下文加载与压缩摘要指针（T060/T061、FR-105/107/108/505、§4.1）
//!
//! [`load_context`] 按**预算**有界迭代会话历史（`messages` 稳定游标 `(ts, id)`，
//! FR-505/FR-106），返回契约四元组：`items + next_cursor + consumed_budget +
//! truncated_reason`（FR-105、§4.1）——不把整个历史一次性载入内存（FR-105 禁止）。
//!
//! [`compress_context`] 记录压缩摘要指针（`context_windows` 表：窗口边界 +
//! `summary_ref`）；**不删除任何原始历史**——压缩后原始历史仍可完整查询（FR-107）。
//! 摘要正文由 LLM 调用生成（属后续接入），本模块只记录指针。
//!
//! 一致性口径：`token_count` 为空的消息按 0 计入预算（历史数据无 token 计量时
//! 不阻塞加载；偏差已记录）。装入来源固定为 `messages`（FR-108）。

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};
use whcode_llm::provider::{LlmMessage, LlmToolCall};
use whcode_store::query::{self, MessageCursor};

use crate::authz::{Actor, Capability, Policy, require};

/// 默认上下文预算（token 数；state-snapshot 契约示例值）。
pub const DEFAULT_CONTEXT_BUDGET_TOKENS: usize = 128_000;

/// 单页迭代上限（继承 store 分页上限，有界）。
pub const CONTEXT_PAGE_SIZE: usize = 1000;

/// 上下文条目（`content_ref` 引用化，不载入正文，R-05）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    /// 消息 ID。
    pub id: String,
    /// 角色。
    pub role: String,
    /// 正文引用（大正文走内容表/引用）。
    pub content_ref: String,
    /// token 数（历史数据可空，按 0 计）。
    pub token_count: usize,
    /// 时间（Unix 微秒）。
    pub ts_us: i64,
}

/// 上下文加载结果（契约四元组，FR-105）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextWindow {
    /// 装入的条目（按时间升序）。
    pub items: Vec<ContextItem>,
    /// 继续装入的游标；`None` 表示历史已到头。
    pub next_cursor: Option<MessageCursor>,
    /// 本次装入消耗的预算（token 数，空计量按 0）。
    pub consumed_budget: usize,
    /// 截断原因；`None` 表示未截断（FR-108：截断必须可查原因）。
    pub truncated_reason: Option<&'static str>,
    /// 装入来源（FR-108；M3 固定为 `messages`）。
    pub sources: Vec<&'static str>,
}

/// 预算耗尽的截断原因（FR-108 可查）。
pub const REASON_BUDGET_EXHAUSTED: &str = "budget_exhausted";

fn invalid(context: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, context.into())
}

/// 按预算有界加载上下文（FR-105）。
///
/// # Errors
///
/// 权限拒绝或存储失败时返回 [`WhError`]。
/// 跨轮历史注入（T389／FR-797／ADR-088）：按预算装载会话尾部消息为请求视图。
///
/// 与 [`load_context`] 的差异：`load_context` 是表口径压力信号（正序、预算耗尽即截），
/// 本函数是**请求视图**——取**最近的**历史（倒序装载到预算耗尽为止，再转正序），
/// 供 turn 循环在装配 system 消息之后、新 prompt 之前注入；assistant 的模型工具
/// 调用与 tool 结果按落表链路成对重载（`tool_calls_json`／`tool_call_id`）。
/// 剪枝边界与 [`load_context`] 同口径（被剪掉的消息不进历史）；tool_calls_json
/// 解析失败按无调用处理（不伪造链路，落表侧有 integrity 通道）。
///
/// # Errors
///
/// 查询失败返回 [`WhError`]。
pub fn history_messages(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    budget_tokens: usize,
) -> Result<Vec<LlmMessage>, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let boundary = crate::rewind::active_boundary(conn, session_id)?;
    let mut collected: Vec<(i64, String, LlmMessage)> = Vec::new();
    let mut consumed = 0usize;
    let mut cursor: Option<MessageCursor> = None;
    loop {
        let page = query::messages_page(
            conn,
            session_id,
            whcode_store::Direction::Backward,
            cursor.take(),
            CONTEXT_PAGE_SIZE,
        )?;
        if page.items.is_empty() {
            break;
        }
        for message in &page.items {
            if let Some(seq) = crate::rewind::message_seq(&message.id)
                && !crate::rewind::seq_is_active(seq, boundary)
            {
                continue;
            }
            let tokens = message.token_count.unwrap_or(0).max(0) as usize;
            if consumed + tokens > budget_tokens {
                // 预算耗尽：更早的历史不再装载（尾部优先）。
                return Ok(finish_seed(std::mem::take(&mut collected)));
            }
            consumed += tokens;
            cursor = Some(MessageCursor {
                ts_us: message.ts_us,
                id: message.id.clone(),
            });
            collected.push((message.ts_us, message.id.clone(), message_to_llm(message)));
        }
    }
    Ok(finish_seed(collected))
}

/// 把倒序收集的历史转正序（收集时自带时间与 ID，按原顺序反转即可）。
fn finish_seed(collected: Vec<(i64, String, LlmMessage)>) -> Vec<LlmMessage> {
    let mut items: Vec<LlmMessage> = collected
        .into_iter()
        .map(|(_, _, message)| message)
        .collect();
    items.reverse();
    items
}

/// 单条消息行 → 请求消息（含工具链路重载；解析失败按无调用处理，不伪造）。
fn message_to_llm(message: &whcode_store::MessageRow) -> LlmMessage {
    match message.role.as_str() {
        "tool" => LlmMessage::tool_result(
            message.tool_call_id.clone().unwrap_or_default(),
            message.content_ref.clone(),
        ),
        "assistant" => {
            let calls: Vec<LlmToolCall> = message
                .tool_calls_json
                .as_deref()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
            if calls.is_empty() {
                LlmMessage::assistant(message.content_ref.clone())
            } else {
                LlmMessage::assistant_with_tool_calls(message.content_ref.clone(), calls)
            }
        }
        _ => LlmMessage::user(message.content_ref.clone()),
    }
}

/// 按预算有界加载会话上下文（见模块文档）；缺预算／无历史返回空四元组（正确的空）。
///
/// # Errors
///
/// 权限拒绝、预算越界或查询失败时返回 [`WhError`]。
pub fn load_context(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    budget_tokens: usize,
) -> Result<ContextWindow, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let mut items = Vec::new();
    let mut consumed = 0usize;
    let mut truncated = false;
    let mut cursor: Option<MessageCursor> = None;
    let mut last_cursor: Option<MessageCursor> = None;
    // ADR-068 决策 2：剪枝边界决定有效区（被剪掉的消息不进入历史，也不消耗预算）。
    let boundary = crate::rewind::active_boundary(conn, session_id)?;

    loop {
        let page = query::messages_page(
            conn,
            session_id,
            whcode_store::Direction::Forward,
            cursor,
            CONTEXT_PAGE_SIZE,
        )?;
        for message in &page.items {
            if let Some(seq) = crate::rewind::message_seq(&message.id)
                && !crate::rewind::seq_is_active(seq, boundary)
            {
                continue;
            }
            let tokens = message.token_count.unwrap_or(0).max(0) as usize;
            if consumed + tokens > budget_tokens {
                truncated = true;
                break;
            }
            consumed += tokens;
            items.push(ContextItem {
                id: message.id.clone(),
                role: message.role.clone(),
                content_ref: message.content_ref.clone(),
                token_count: tokens,
                ts_us: message.ts_us,
            });
            last_cursor = Some(MessageCursor {
                ts_us: message.ts_us,
                id: message.id.clone(),
            });
        }
        if truncated || page.next.is_none() {
            break;
        }
        cursor = page.next;
    }

    Ok(ContextWindow {
        next_cursor: if truncated { last_cursor } else { None },
        items,
        consumed_budget: consumed,
        truncated_reason: truncated.then_some(REASON_BUDGET_EXHAUSTED),
        sources: vec!["messages"],
    })
}

/// 压缩摘要指针（`context_windows` 表行投影）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryPointer {
    /// 指针行 ID。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 窗口起点 `seq`。
    pub window_start_seq: i64,
    /// 窗口终点 `seq`。
    pub window_end_seq: i64,
    /// 窗口内 token 总数。
    pub total_tokens: i64,
    /// 摘要引用（正文由 LLM 生成，属后续接入）。
    pub summary_ref: String,
}

/// 压缩参数（窗口边界 + 摘要引用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCompression<'a> {
    /// 所属会话。
    pub session_id: &'a str,
    /// 窗口起点 `seq`。
    pub window_start_seq: i64,
    /// 窗口终点 `seq`。
    pub window_end_seq: i64,
    /// 窗口内 token 总数。
    pub total_tokens: i64,
    /// 摘要引用。
    pub summary_ref: &'a str,
}

/// 记录压缩摘要指针（T061、FR-107）：**不删除原始历史**，压缩后原文仍可查。
///
/// # Errors
///
/// 权限拒绝、边界非法或存储失败时返回 [`WhError`]。
pub fn compress_context(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    compression: &ContextCompression<'_>,
) -> Result<SummaryPointer, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if compression.window_end_seq < compression.window_start_seq {
        return Err(invalid(format!(
            "上下文窗口边界非法：start {} > end {}（FR-107 校验）",
            compression.window_start_seq, compression.window_end_seq
        )));
    }
    if compression.summary_ref.trim().is_empty() {
        return Err(invalid("summary_ref 不得为空：压缩指针必须可定位摘要"));
    }
    let session_id = compression.session_id;
    let window_start_seq = compression.window_start_seq;
    let window_end_seq = compression.window_end_seq;
    let total_tokens = compression.total_tokens;
    let summary_ref = compression.summary_ref;
    let id = format!("CW-{session_id}-{window_end_seq}");
    conn.execute(
        "INSERT INTO context_windows (id, session_id, window_start_seq, window_end_seq,
                                      total_tokens, summary_ref, created_at)
         VALUES (?, ?, ?, ?, ?, ?, current_timestamp)",
        duckdb::params![
            id,
            session_id,
            window_start_seq,
            window_end_seq,
            total_tokens,
            summary_ref
        ],
    )
    .map_err(|err| WhError::new(ErrorCode::IoError, format!("写入压缩指针失败：{err}")))?;
    Ok(SummaryPointer {
        id,
        session_id: session_id.to_string(),
        window_start_seq,
        window_end_seq,
        total_tokens,
        summary_ref: summary_ref.to_string(),
    })
}

/// 读取会话的最新压缩指针；不存在返回 `None`。
///
/// # Errors
///
/// 数据库查询失败时返回 [`WhError`]。
pub fn load_summary_pointer(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<SummaryPointer>, WhError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, window_start_seq, window_end_seq, total_tokens, summary_ref
             FROM context_windows WHERE session_id = ?
             ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("查询压缩指针失败：{err}")))?;
    let mut rows = stmt
        .query(duckdb::params![session_id])
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("查询压缩指针失败：{err}")))?;
    let Some(row) = rows
        .next()
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?
    else {
        return Ok(None);
    };
    Ok(Some(SummaryPointer {
        id: row
            .get(0)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
        session_id: row
            .get(1)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
        window_start_seq: row
            .get(2)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
        window_end_seq: row
            .get(3)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
        total_tokens: row
            .get(4)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
        summary_ref: row
            .get(5)
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("{err}")))?,
    }))
}

/// 折叠报告（ADR-051 §2.2）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldReport {
    /// 折叠后的消息数组（模型请求视图；表历史不受影响）。
    pub messages: Vec<whcode_llm::provider::LlmMessage>,
    /// 被折叠的中段消息数。
    pub folded_count: usize,
    /// 折叠摘要正文（与数组中的摘要消息一致）。
    pub summary: String,
}

/// 启发式 token 估算（每 token 字符数见 [`HEURISTIC_CHARS_PER_TOKEN`]；至少 1）。
fn heuristic_tokens(chars: usize) -> usize {
    ((chars as f64 / HEURISTIC_CHARS_PER_TOKEN).floor() as usize).max(1)
}

/// 单条消息的 token 估算（4 字符/token 启发式，FR-207 口径；至少 1）。
#[must_use]
pub(crate) fn estimate_tokens(content: &str) -> usize {
    heuristic_tokens(content.chars().count())
}

/// 启发式的每 token 字符数（锚点缺失时的回退基线，FR-207／FR-758）。
pub const HEURISTIC_CHARS_PER_TOKEN: f64 = 4.0;
/// 校准比例的合理下限（低于此值视为锚点异常 → 回退启发式）。
pub const MIN_CALIBRATED_CHARS_PER_TOKEN: f64 = 0.5;
/// 校准比例的合理上限（高于此值视为锚点异常 → 回退启发式）。
pub const MAX_CALIBRATED_CHARS_PER_TOKEN: f64 = 16.0;

/// 由实测锚点导出预算判断用的字符/token 比（FR-758／T268／ADR-060 项 E）。
///
/// 返回 `None` 的三种情形，均回退启发式（行为与引入锚点前一致）：
/// ① 从未有成功请求（无锚点）；② 锚点来自别的供应商或模型（不做多供应商混用，
/// ADR-060 §2.4）；③ 比例越出 [0.5, 16] 的合理区间（单次异常测量不扭曲预算）。
#[must_use]
pub fn calibrated_chars_per_token(
    provider: &str,
    model: &str,
    anchor: Option<&whcode_store::UsageAnchor>,
) -> Option<f64> {
    let anchor = anchor?;
    if anchor.provider != provider || anchor.model != model {
        return None;
    }
    let ratio = anchor.chars_per_token()?;
    if !ratio.is_finite()
        || !(MIN_CALIBRATED_CHARS_PER_TOKEN..=MAX_CALIBRATED_CHARS_PER_TOKEN).contains(&ratio)
    {
        return None;
    }
    Some(ratio)
}

/// 单条消息的 token 估算：校准比例优先，缺失回退 4 字符启发式（至少 1）。
#[must_use]
pub(crate) fn estimate_tokens_with(content: &str, chars_per_token: Option<f64>) -> usize {
    let chars = content.chars().count();
    match chars_per_token {
        Some(ratio) if ratio.is_finite() && ratio > 0.0 => {
            let estimated = (chars as f64 / ratio).ceil();
            if estimated < 1.0 {
                1
            } else if estimated > usize::MAX as f64 {
                usize::MAX
            } else {
                estimated as usize
            }
        }
        _ => heuristic_tokens(chars),
    }
}

/// 折叠的预算下限：摘要自身开销（头部 + ≤5 行样例）约 75 token，低于此值折叠
/// 无法构造出 ≤ 预算的结果（直接终止比无效折叠诚实）。
pub(crate) const FOLD_MIN_BUDGET_TOKENS: usize = 256;
/// 摘要样例行数上限。
const FOLD_SAMPLE_LINES: usize = 5;
/// 摘要样例行字符上限。
const FOLD_SAMPLE_CHARS: usize = 40;

/// 把 turn 内存消息数组按预算折叠一次（FR-731、ADR-051 §2.2）。
///
/// 形态：**锚点 + 全量摘要**——保留最早一条 user 消息（任务锚点），其余全部折叠为
/// 一条 user 角色摘要（折叠计数 + 边界说明 + 首行样例 ≤5 行）。摘要估算有上界
/// （约 75 token），配合锚点守卫（锚点自身超预算 → `None`）构造上保证折叠后
/// ≤ 预算。数组已在预算内、预算低于下限、锚点超预算或无可折叠中段时返回 `None`
/// （不折叠，调用方终止）。messages 表历史不删不改（FR-107）。
#[must_use]
pub fn fold_messages_for_budget(
    messages: &[whcode_llm::provider::LlmMessage],
    budget_tokens: usize,
) -> Option<FoldReport> {
    use whcode_llm::provider::{LlmMessage, Role};
    if budget_tokens < FOLD_MIN_BUDGET_TOKENS {
        return None;
    }
    let total: usize = messages.iter().map(|m| estimate_tokens(&m.content)).sum();
    if total <= budget_tokens {
        return None; // 已在预算内：无需折叠。
    }
    let anchor_index = messages.iter().position(|m| m.role == Role::User);
    let anchor_est = anchor_index.map_or(0, |i| estimate_tokens(&messages[i].content));
    if anchor_est + 75 >= budget_tokens {
        return None; // 锚点自身（+摘要开销）就超预算：任何折叠都无法救。
    }
    let fold_start = anchor_index.map_or(0, |i| i + 1);
    let folded_count = messages.len() - fold_start;
    if folded_count == 0 {
        return None; // 无可折叠中段。
    }
    let folded_tokens: usize = messages[fold_start..]
        .iter()
        .map(|m| estimate_tokens(&m.content))
        .sum();
    let mut samples = Vec::new();
    for message in &messages[fold_start..] {
        if samples.len() == FOLD_SAMPLE_LINES {
            break;
        }
        let first_line = message.content.lines().next().unwrap_or("");
        let head: String = first_line.chars().take(FOLD_SAMPLE_CHARS).collect();
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
            Role::System => "system",
        };
        samples.push(format!("- [{role}] {head}"));
    }
    let summary = format!(
        "[上下文已折叠] 中段 {folded_count} 条消息（约 {folded_tokens} token，起点序          {fold_start}）折叠为本摘要；原文仍在事件与消息历史中可查。样例：
{}",
        samples.join("
")
    );
    let mut result = Vec::with_capacity(fold_start + 1);
    result.extend(messages[..fold_start].iter().cloned());
    result.push(LlmMessage {
        tool_calls: Vec::new(),
        tool_call_id: None,
        role: Role::User,
        content: summary.clone(),
        images: Vec::new(),
    });
    Some(FoldReport {
        messages: result,
        folded_count,
        summary,
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::authz::{DefaultPolicy, actor_with_all_capabilities};
    use duckdb::params;
    use whcode_store::{apply_migrations, create_session_with_id};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn seed_messages(conn: &Connection, session_id: &str, count: usize, tokens_each: usize) {
        for index in 0..count {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, ?, 'user', ?, ?, current_timestamp, NULL)",
                params![
                    format!("M-{index}"),
                    session_id,
                    format!("ref-{index}"),
                    tokens_each as i64
                ],
            )
            .expect("插入消息");
        }
    }

    #[test]
    fn load_context_returns_contract_tuple_and_reports_truncation_reason() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "上下文", "active", 1_000).expect("创建");
        seed_messages(&conn, "S-1", 10, 100);

        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        // 预算 350：装入 3 条（300），第 4 条会超 → 截断原因 budget_exhausted。
        let window = load_context(&conn, &policy, &actor, "S-1", 350).expect("加载");
        assert_eq!(window.items.len(), 3);
        assert_eq!(window.consumed_budget, 300);
        assert_eq!(window.truncated_reason, Some(REASON_BUDGET_EXHAUSTED));
        let cursor = window.next_cursor.expect("续装游标");
        assert_eq!(cursor.id, "M-2", "游标指向最后装入条目");

        // 全量预算：10 条全部装入后到头（无截断）。
        let remaining = load_context(&conn, &policy, &actor, "S-1", 1_000_000).expect("全量");
        assert_eq!(remaining.items.len(), 10);
        assert_eq!(remaining.truncated_reason, None);
        assert!(remaining.next_cursor.is_none());
        assert_eq!(remaining.sources, vec!["messages"]);

        // items 引用化：不携带正文。
        assert_eq!(remaining.items[0].content_ref, "ref-0");
    }

    /// T288／FR-775／ADR-068：剪枝边界决定派生历史——被剪消息不进入上下文、不消耗预算；
    /// 回退事件之后新增的消息重新属于有效区。
    #[test]
    fn rewind_boundary_filters_context_and_releases_budget() {
        let conn = migrated();
        create_session_with_id(&conn, "S-R", "剪枝", "active", 1_000).expect("创建");
        for seq in 1..=4i64 {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, 'S-R', 'user', ?, 100, current_timestamp, NULL)",
                params![format!("MSG-{seq}"), format!("ref-{seq}")],
            )
            .expect("消息");
        }
        for (seq, kind) in [
            (1, "TurnStarted"),
            (2, "TurnFinished"),
            (3, "TurnStarted"),
            (4, "TurnFinished"),
        ] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, 'S-R', NULL, NULL, NULL, ?, CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                params![seq, format!("EV-{seq}"), kind],
            )
            .expect("事件");
        }
        whcode_store::rewind::record_rewind(&conn, "S-R", 2, "user").expect("回退到 turn 边界 2");

        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let window = load_context(&conn, &policy, &actor, "S-R", 1_000_000).expect("加载");
        let ids: Vec<&str> = window.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["MSG-1", "MSG-2"], "只保留回退边界内的消息");
        assert_eq!(window.consumed_budget, 200, "被剪消息不消耗预算");
        assert!(window.next_cursor.is_none());

        // 回退事件本身是 seq 5；新增 MSG-6 属于有效区（s > rewind_seq）。
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('MSG-6', 'S-R', 'user', 'ref-6', 100, current_timestamp, NULL)",
            [],
        )
        .expect("新消息");
        let window = load_context(&conn, &policy, &actor, "S-R", 1_000_000).expect("再加载");
        let ids: Vec<&str> = window.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["MSG-1", "MSG-2", "MSG-6"],
            "回退后的新消息重新可见"
        );
    }

    #[test]
    fn empty_session_loads_nothing_and_permission_is_enforced() {
        let conn = migrated();
        create_session_with_id(&conn, "S-empty", "空", "active", 1_000).expect("创建");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let window = load_context(&conn, &policy, &actor, "S-empty", 1_000).expect("空加载");
        assert!(window.items.is_empty());
        assert_eq!(window.truncated_reason, None);
        assert_eq!(window.consumed_budget, 0);

        let err = load_context(
            &conn,
            &policy,
            &crate::authz::Actor::new("无能力", []),
            "S-empty",
            1_000,
        )
        .expect_err("无能力必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        assert!(!err.retryable);
    }

    #[test]
    fn compress_records_pointer_without_deleting_history() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "压缩", "active", 1_000).expect("创建");
        seed_messages(&conn, "S-1", 5, 100);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let pointer = compress_context(
            &conn,
            &policy,
            &actor,
            &ContextCompression {
                session_id: "S-1",
                window_start_seq: 1,
                window_end_seq: 5,
                total_tokens: 500,
                summary_ref: "summary:A-1",
            },
        )
        .expect("记录指针");
        assert_eq!(pointer.window_start_seq, 1);
        assert_eq!(pointer.summary_ref, "summary:A-1");

        let loaded = load_summary_pointer(&conn, "S-1")
            .expect("读取指针")
            .expect("存在");
        assert_eq!(loaded.id, pointer.id);
        assert_eq!(loaded.total_tokens, 500);

        // 压缩后原始历史仍可完整查询（FR-107）。
        let window = load_context(&conn, &policy, &actor, "S-1", 1_000_000).expect("原文可查");
        assert_eq!(window.items.len(), 5, "压缩不删除原始历史");

        let err = compress_context(
            &conn,
            &policy,
            &actor,
            &ContextCompression {
                session_id: "S-1",
                window_start_seq: 9,
                window_end_seq: 5,
                total_tokens: 1,
                summary_ref: "s",
            },
        )
        .expect_err("边界非法必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = compress_context(
            &conn,
            &policy,
            &actor,
            &ContextCompression {
                session_id: "S-1",
                window_start_seq: 1,
                window_end_seq: 5,
                total_tokens: 1,
                summary_ref: "  ",
            },
        )
        .expect_err("空 summary_ref 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            load_summary_pointer(&conn, "S-none")
                .expect("无指针")
                .is_none()
        );
    }
}

#[cfg(test)]
mod history_tests {
    use super::history_messages;
    use whcode_llm::provider::Role;
    use whcode_store::turn::{TurnMessageDraft, append_turn};

    fn migrated() -> duckdb::Connection {
        let conn = duckdb::Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    /// T389／FR-797：历史注入按落表链路成对重载——assistant 携带模型工具调用，
    /// tool 消息携带关联 ID；空会话为正确的空。
    #[test]
    fn history_seeds_tool_linkage_pairs() {
        let mut conn = migrated();
        whcode_store::directory::create_session_with_id(&conn, "S-1", "工具链路", "active", 1_000)
            .expect("创建会话");
        let drafts = [
            TurnMessageDraft {
                role: "user",
                content: "读文件".to_string(),
                token_count: Some(2),
                parent_id: None,
                tool_call_id: None,
                tool_calls_json: None,
            },
            TurnMessageDraft {
                role: "assistant",
                content: String::new(),
                token_count: Some(1),
                parent_id: None,
                tool_call_id: None,
                tool_calls_json: Some(
                    r#"[{"id":"call-1","name":"read_file","arguments":"{}"}]"#.to_string(),
                ),
            },
            TurnMessageDraft {
                role: "tool",
                content: "文件内容".to_string(),
                token_count: Some(4),
                parent_id: None,
                tool_call_id: Some("call-1".to_string()),
                tool_calls_json: None,
            },
        ];
        let events = Vec::new();
        append_turn(&mut conn, "S-1", &events, &drafts).expect("落表");
        let policy = crate::authz::DefaultPolicy;
        let actor = crate::authz::actor_with_all_capabilities("tester");
        let history = history_messages(&conn, &policy, &actor, "S-1", 4_000).expect("装载");
        assert_eq!(history.len(), 3, "三条历史全部装载");
        assert_eq!(history[0].role, Role::User);
        assert_eq!(history[1].role, Role::Assistant);
        assert_eq!(history[1].tool_calls.len(), 1, "assistant 重载声明调用");
        assert_eq!(history[1].tool_calls[0].id, "call-1");
        assert_eq!(history[2].role, Role::Tool);
        assert_eq!(
            history[2].tool_call_id.as_deref(),
            Some("call-1"),
            "tool 结果重载关联 ID"
        );
    }

    /// T389：预算尾部语义——预算只够最近两条时，最早一条不进历史（正确的空）。
    #[test]
    fn history_budget_keeps_recent_tail() {
        let mut conn = migrated();
        whcode_store::directory::create_session_with_id(&conn, "S-2", "尾部", "active", 1_000)
            .expect("创建会话");
        let drafts: Vec<TurnMessageDraft> = (0..3)
            .map(|_index| TurnMessageDraft {
                role: "user",
                content: "x".repeat(40),
                token_count: Some(10),
                parent_id: None,
                tool_call_id: None,
                tool_calls_json: None,
            })
            .collect();
        let events = Vec::new();
        append_turn(&mut conn, "S-2", &events, &drafts).expect("落表");
        let policy = crate::authz::DefaultPolicy;
        let actor = crate::authz::actor_with_all_capabilities("tester");
        let history = history_messages(&conn, &policy, &actor, "S-2", 20).expect("装载");
        assert_eq!(history.len(), 2, "预算 20 只装两条最近历史");
        assert_eq!(history[0].role, Role::User);
    }
}

#[cfg(test)]
mod fold_tests {
    use super::fold_messages_for_budget;
    use whcode_llm::provider::LlmMessage;
    fn user(text: &str) -> LlmMessage {
        LlmMessage::user(text)
    }

    fn assistant(text: &str) -> LlmMessage {
        LlmMessage::assistant(text)
    }

    #[test]
    fn within_budget_returns_none() {
        let messages = vec![user("短"), assistant("短")];
        assert!(fold_messages_for_budget(&messages, 256).is_none());
    }

    #[test]
    fn below_floor_returns_none() {
        let messages = vec![user(&"长".repeat(400)), assistant(&"长".repeat(400))];
        assert!(
            fold_messages_for_budget(&messages, 100).is_none(),
            "预算 < 256 不折叠"
        );
    }

    #[test]
    fn anchor_alone_busting_budget_returns_none() {
        let messages = vec![user(&"q".repeat(4000)), assistant(&"q".repeat(400))];
        assert!(
            fold_messages_for_budget(&messages, 300).is_none(),
            "锚点自身超预算：任何折叠都无法救"
        );
    }

    #[test]
    fn folds_everything_after_anchor_into_bounded_summary() {
        let messages = vec![
            user("任务锚点"),
            assistant(&"x".repeat(1200)),
            assistant(&"y".repeat(1200)),
            assistant("最近的收尾"),
        ];
        let report = fold_messages_for_budget(&messages, 300).expect("应折叠");
        assert_eq!(report.folded_count, 3, "锚点之后全部折叠");
        assert_eq!(report.messages.len(), 2, "锚点 + 摘要");
        assert_eq!(report.messages[0], user("任务锚点"));
        assert!(report.messages[1].content.contains("[上下文已折叠]"));
        assert!(report.messages[1].content.contains("3 条消息"));
        assert!(
            report.messages[1].content.contains("[assistant] "),
            "样例带角色标注"
        );
        // 构造保证：折叠后 ≤ 预算。
        let total: usize = report
            .messages
            .iter()
            .map(|m| (m.content.chars().count() / 4).max(1))
            .sum();
        assert!(total <= 300, "折叠后必须 ≤ 预算：{total}");
    }

    #[test]
    fn no_foldable_middle_returns_none() {
        // 锚点缺失（首条即 assistant）：fold_start=0、无中段 → 不折叠。
        let messages = vec![assistant(&"x".repeat(1200)), user("后续")];
        assert!(fold_messages_for_budget(&messages, 300).is_none());
    }
}

#[cfg(test)]
mod calibration_tests {
    use super::{MAX_CALIBRATED_CHARS_PER_TOKEN, calibrated_chars_per_token, estimate_tokens_with};
    use whcode_store::UsageAnchor;

    fn anchor(provider: &str, model: &str, tokens: u64, chars: u64) -> UsageAnchor {
        UsageAnchor {
            provider: provider.to_string(),
            model: model.to_string(),
            prompt_tokens: tokens,
            completion_tokens: 1,
            prompt_chars: chars,
            cached_prompt_tokens: None,
            ts_ms: 1_700_000_000_000,
        }
    }

    #[test]
    fn anchor_hit_calibrates_estimate() {
        // 实测 2.5 字符/token（中文较多）：250 字符 → 100 token，而非启发式的 62。
        let anchor = anchor("p", "m", 100, 250);
        let ratio = calibrated_chars_per_token("p", "m", Some(&anchor)).expect("锚点命中");
        assert_eq!(ratio, 2.5);
        assert_eq!(estimate_tokens_with(&"字".repeat(250), Some(ratio)), 100);
        assert_eq!(
            estimate_tokens_with(&"字".repeat(250), None),
            62,
            "同一内容在启发式下是 62（250/4）——校准确实改变了判断依据"
        );
    }

    #[test]
    fn missing_anchor_keeps_heuristic_behavior() {
        assert!(
            calibrated_chars_per_token("p", "m", None).is_none(),
            "无锚点 → 回退"
        );
        assert_eq!(
            estimate_tokens_with("abcdefgh", None),
            estimate_tokens_with("abcdefgh", calibrated_chars_per_token("p", "m", None)),
            "锚点缺失时行为与现行完全一致"
        );
    }

    #[test]
    fn anchor_from_other_provider_or_out_of_range_is_ignored() {
        let base = anchor("p", "m", 100, 250);
        assert!(
            calibrated_chars_per_token("p2", "m", Some(&base)).is_none(),
            "换供应商不混用"
        );
        assert!(
            calibrated_chars_per_token("p", "m2", Some(&base)).is_none(),
            "换模型不混用"
        );
        let absurd_dense = anchor("p", "m", 1000, 100);
        assert!(
            calibrated_chars_per_token("p", "m", Some(&absurd_dense)).is_none(),
            "低于下限（0.5）= 异常测量，回退"
        );
        let absurd_sparse = anchor("p", "m", 10, 5000);
        assert!(
            calibrated_chars_per_token("p", "m", Some(&absurd_sparse)).is_none(),
            "高于上限（{}）= 异常测量，回退",
            MAX_CALIBRATED_CHARS_PER_TOKEN
        );
        let zero_tokens = anchor("p", "m", 0, 250);
        assert!(
            calibrated_chars_per_token("p", "m", Some(&zero_tokens)).is_none(),
            "token 数 0 无法导出比例"
        );
    }

    #[test]
    fn calibration_never_returns_zero_tokens() {
        assert_eq!(estimate_tokens_with("", Some(2.5)), 1, "空内容至少 1");
        assert_eq!(estimate_tokens_with("a", Some(1.0)), 1);
        assert_eq!(
            estimate_tokens_with("abc", Some(16.0)),
            1,
            "稀疏比例向上取整"
        );
    }
}
