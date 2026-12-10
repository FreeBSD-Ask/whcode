//! # 编辑用户消息的裁决（FR-834／FR-833；TB-17）
//!
//! 编辑＝“回退到目标轮次之前，再执行新的输入意图”（ZCode 4.2 语义）。本模块只给出
//! 可执行计划：目标用户消息、合法的回退边界与待编辑草稿；不写回退事件、不改消息、
//! 不执行 turn。GUI／CUI 拿到计划后先走既有 `session rewind` 再发送新输入。
//!
//! 回退边界必须是目标消息之前最近的 `TurnFinished`（或 0＝会话起点）——半截 turn
//! 不得成为回退点（与 `whcode-store::rewind` 的判定同一口径）。
//!
//! 边界：SQL 只在 `whcode-store`；本模块经查询 API 扫描，有上限，不缓存、不建线程。

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};
use whcode_store::query::{self, Direction, EventPage, MessagePage, MessageRow};

use crate::authz::{Actor, Capability, Policy, require};
use crate::rewind;

/// 查找目标消息的最大扫描条数（有界；超出显式报错）。
pub const MAX_EDIT_SCAN_MESSAGES: usize = 1_000;
/// 查找前一 turn 边界的最大扫描事件数。
pub const MAX_EDIT_SCAN_EVENTS: usize = 2_000;
/// 单页条数。
const PAGE_LIMIT: usize = 200;

/// 编辑计划：目标消息、回退边界与草稿正文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditPlan {
    /// 被编辑的用户消息序号（`MSG-<seq>` 的 seq）。
    pub message_seq: i64,
    /// 回退目标（0＝会话起点；否则为前一 `TurnFinished` 的 seq）。
    pub rewind_to_seq: i64,
    /// 草稿正文（原消息内容；编辑后由调用方替换）。
    pub draft: String,
}

fn edit_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 生成编辑计划。
///
/// # Errors
///
/// 权限拒绝（需 `session.rewind`）、会话不存在、目标不是有效区内的用户消息、
/// 扫描超过上限或查询失败时返回 [`WhError`]。
pub fn plan_edit(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    message_seq: i64,
) -> Result<EditPlan, WhError> {
    require(policy, actor, Capability::SessionRewind)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}；用 session list 查看现存会话"),
        ));
    }
    if message_seq < 0 {
        return Err(edit_err("编辑目标序号不得为负"));
    }
    let boundary = rewind::active_boundary(conn, session_id)?;
    if !rewind::seq_is_active(message_seq, boundary) {
        return Err(edit_err(format!(
            "消息 {message_seq} 不在有效对话区（已被回退），不能编辑"
        )));
    }
    let id = format!("MSG-{message_seq}");
    let message = find_message(conn, session_id, &id)?.ok_or_else(|| {
        WhError::new(
            ErrorCode::NotFound,
            format!("消息不存在：{id}；只能编辑已落库的用户消息"),
        )
    })?;
    if message.role != "user" {
        return Err(edit_err(format!(
            "只能编辑用户消息，{id} 的角色是 {}",
            message.role
        )));
    }
    let rewind_to_seq = previous_turn_finished(conn, session_id, message_seq)?.unwrap_or(0);
    Ok(EditPlan {
        message_seq,
        rewind_to_seq,
        draft: message.content_ref,
    })
}

fn find_message(
    conn: &Connection,
    session_id: &str,
    target: &str,
) -> Result<Option<MessageRow>, WhError> {
    let mut cursor = None;
    let mut scanned = 0_usize;
    loop {
        let MessagePage { items, next } =
            query::messages_page(conn, session_id, Direction::Backward, cursor, PAGE_LIMIT)?;
        if items.is_empty() {
            return Ok(None);
        }
        scanned += items.len();
        if let Some(row) = items.into_iter().find(|row| row.id == target) {
            return Ok(Some(row));
        }
        if scanned >= MAX_EDIT_SCAN_MESSAGES {
            return Err(edit_err(format!(
                "查找编辑目标超过 {MAX_EDIT_SCAN_MESSAGES} 条消息上限；请缩小会话或检查序号"
            )));
        }
        match next {
            Some(next) => cursor = Some(next),
            None => return Ok(None),
        }
    }
}

fn previous_turn_finished(
    conn: &Connection,
    session_id: &str,
    before_seq: i64,
) -> Result<Option<i64>, WhError> {
    let mut cursor = Some(query::EventCursor { seq: before_seq });
    let mut scanned = 0_usize;
    loop {
        let EventPage { items, next } =
            query::events_page(conn, session_id, Direction::Backward, cursor, PAGE_LIMIT)?;
        if items.is_empty() {
            return Ok(None);
        }
        scanned += items.len();
        if let Some(event) = items.into_iter().find(|event| event.kind == "TurnFinished") {
            return Ok(Some(event.seq));
        }
        if scanned >= MAX_EDIT_SCAN_EVENTS {
            return Err(edit_err(format!(
                "查找回退边界超过 {MAX_EDIT_SCAN_EVENTS} 条事件上限；请用 events list 手工确认边界"
            )));
        }
        match next {
            Some(next) => cursor = Some(next),
            None => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::{DefaultPolicy, actor_with_all_capabilities};
    use serde_json::json;
    use whcode_domain::EventKind;
    use whcode_store::apply_migrations;
    use whcode_store::create_session_with_id;
    use whcode_store::turn::{TurnEventDraft, TurnMessageDraft, append_turn};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    /// 追加一轮：TurnStarted＋用户消息先落，TurnFinished 后落（真实交错顺序）。
    /// 返回用户消息的 seq。
    fn seed_turn(conn: &mut Connection, request: &str, prompt: &str, role: &'static str) -> i64 {
        let started = append_turn(
            conn,
            "S-1",
            &[TurnEventDraft {
                kind: EventKind::TurnStarted,
                request_id: Some(request.to_string()),
                tool_call_id: None,
                payload: json!({}),
            }],
            &[TurnMessageDraft {
                role,
                content: prompt.to_string(),
                token_count: None,
                parent_id: None,
                tool_call_id: None,
                tool_calls_json: None,
            }],
        )
        .expect("追加开始");
        append_turn(
            conn,
            "S-1",
            &[TurnEventDraft {
                kind: EventKind::TurnFinished,
                request_id: Some(request.to_string()),
                tool_call_id: None,
                payload: json!({"termination_reason": "completed"}),
            }],
            &[],
        )
        .expect("追加结束");
        *started.seqs.last().expect("用户消息 seq")
    }

    #[test]
    fn plan_edit_points_at_previous_turn_boundary() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let plan = plan_edit(&conn, &policy, &actor, "S-1", second).expect("第二轮计划");
        assert_eq!(plan.message_seq, second);
        assert_eq!(plan.draft, "第二轮");
        assert!(plan.rewind_to_seq > 0, "第二轮之前有 turn 边界");
        assert!(
            plan.rewind_to_seq > first && plan.rewind_to_seq < second,
            "边界落在第一轮结束之后、被编辑消息之前"
        );

        let plan = plan_edit(&conn, &policy, &actor, "S-1", first).expect("首轮计划");
        assert_eq!(plan.rewind_to_seq, 0, "首轮回退到会话起点");
    }

    #[test]
    fn plan_edit_rejects_non_user_and_inactive_messages() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let _first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let assistant = seed_turn(&mut conn, "req-2", "回答", "assistant");
        let second = seed_turn(&mut conn, "req-3", "第三轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let err = plan_edit(&conn, &policy, &actor, "S-1", assistant).expect_err("非用户消息");
        assert!(err.to_string().contains("只能编辑用户消息"), "{err}");

        // 回退到第二轮之前：第三轮消息进入无效区。
        let boundary = plan_edit(&conn, &policy, &actor, "S-1", second)
            .expect("边界")
            .rewind_to_seq;
        whcode_store::rewind::record_rewind(&conn, "S-1", boundary, "user").expect("回退");
        let err = plan_edit(&conn, &policy, &actor, "S-1", second).expect_err("已回退消息");
        assert!(err.to_string().contains("有效对话区"), "{err}");
    }

    #[test]
    fn plan_edit_requires_capability_and_existing_session() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let weak = crate::authz::Actor::new("weak", Vec::new());
        let err = plan_edit(&conn, &DefaultPolicy, &weak, "S-1", 1).expect_err("缺能力");
        assert_eq!(err.code, ErrorCode::PermissionDenied);

        let actor = actor_with_all_capabilities("tester");
        let err = plan_edit(&conn, &DefaultPolicy, &actor, "S-missing", 1).expect_err("会话不存在");
        assert_eq!(err.code, ErrorCode::NotFound);
    }
}
