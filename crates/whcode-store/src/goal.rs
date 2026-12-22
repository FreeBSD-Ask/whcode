//! # 会话目标状态存储原语（T447／FR-818）
//!
//! `GoalChanged` 是**整值替换**的 log-only 事件：最新一条即当前目标（文本＋状态）。
//! 本模块只提供“落一条目标事件”的原语；读取走 [`crate::query::latest_event_of_kind`]，
//! 权限判定与命令解析在应用层（`whcode-app::goal`）。
//!
//! 边界：序号沿用全局 `events` 序号（与 `append_turn`、分叉同一不变量），单条插入；
//! 载荷三个短字段（文本上限由应用层钳制），不含凭据。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 目标状态稳定名：`active`（生效）／`paused`（暂停，保留目标）。
pub const GOAL_STATUSES: [&str; 2] = ["active", "paused"];

/// 记录一次目标状态（整值替换；`action` 为 `set`／`replace`／`resume`）。
/// `verify` 为可选的验证命令（ADR-122：用户显式给定；`None` 表示不设验证门）。
///
/// # Errors
///
/// 会话为空、状态或动作非法、数据库写入失败时返回错误。
pub fn record_goal(
    conn: &Connection,
    session_id: &str,
    text: &str,
    status: &str,
    action: &str,
    source: &str,
    verify: Option<&str>,
) -> Result<(i64, String), WhError> {
    if session_id.trim().is_empty() {
        return Err(WhError::invalid_state("目标状态需要非空会话 ID"));
    }
    if text.trim().is_empty() {
        return Err(WhError::invalid_state("目标文本不得为空"));
    }
    if !GOAL_STATUSES.contains(&status) {
        return Err(WhError::invalid_state(format!(
            "目标状态只能是 active／paused，实际 {status}"
        )));
    }
    if !matches!(action, "set" | "replace" | "resume" | "verify") {
        return Err(WhError::invalid_state(format!(
            "目标动作只能是 set／replace／resume／verify，实际 {action}"
        )));
    }
    if source != "user" && source != "model" {
        return Err(WhError::invalid_state(format!(
            "目标来源只能是 user 或 model，实际 {source}"
        )));
    }
    // 验证命令（ADR-122）：仅在有值时落载荷；缺省不写键，保持旧事件形态兼容。
    let mut payload = serde_json::json!({
        "text": text,
        "status": status,
        "action": action,
        "source": source,
    });
    if let Some(command) = verify.map(str::trim).filter(|value| !value.is_empty()) {
        payload
            .as_object_mut()
            .expect("json! 恒为对象")
            .insert("verify".to_string(), serde_json::Value::from(command));
    }
    insert_event(conn, session_id, "GoalChanged", &payload)
}

/// 当前目标读视图：`(seq, text, status, verify)`（ADR-122 增 verify）。
pub type CurrentGoal = (i64, String, String, Option<String>);

/// 当前目标 `(seq, text, status, verify)`；无记录返回 `None`（正确的空：从未设置）。
/// `verify` 为 `None` 表示目标未设验证命令（ADR-122）。
///
/// # Errors
///
/// 数据库查询失败或载荷损坏时返回错误。
pub fn current_goal(conn: &Connection, session_id: &str) -> Result<Option<CurrentGoal>, WhError> {
    let Some((seq, payload)) = crate::query::latest_event_of_kind(conn, session_id, "GoalChanged")?
    else {
        return Ok(None);
    };
    let value: serde_json::Value = serde_json::from_str(&payload)
        .map_err(|err| WhError::parse_error(format!("目标事件载荷损坏：{err}")))?;
    let text = value
        .get("text")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            WhError::new(ErrorCode::InvalidState, "目标事件缺少 text（状态不可判定）")
        })?;
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            WhError::new(
                ErrorCode::InvalidState,
                "目标事件缺少 status（状态不可判定）",
            )
        })?;
    if !GOAL_STATUSES.contains(&status) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("目标事件状态非法：{status}"),
        ));
    }
    let verify = value
        .get("verify")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    Ok(Some((seq, text.to_string(), status.to_string(), verify)))
}

/// 目标验证事件稳定名：一次验证迭代的开始与终态（ADR-122，事件溯源）。
pub const GOAL_VERIFICATION_STARTED: &str = "GoalVerificationStarted";
/// 目标验证终态事件稳定名（`state` 为 `completed`／`failed_closed`／`cancelled`）。
pub const GOAL_VERIFICATION_FINISHED: &str = "GoalVerificationFinished";

/// 记录一次验证迭代开始（行身份 `goal:<target_id>:iteration:<n>`，ADR-122）。
///
/// # Errors
///
/// 会话为空、迭代为 0、数据库写入失败时返回错误。
pub fn record_goal_verification_started(
    conn: &Connection,
    session_id: &str,
    target_id: &str,
    iteration: u32,
    anchor_turn_id: Option<&str>,
) -> Result<i64, WhError> {
    if session_id.trim().is_empty() {
        return Err(WhError::invalid_state("验证事件需要非空会话 ID"));
    }
    if iteration == 0 {
        return Err(WhError::invalid_state("验证迭代序号从 1 起"));
    }
    let payload = serde_json::json!({
        "target_id": target_id,
        "iteration": iteration,
        "anchor_turn_id": anchor_turn_id,
    });
    insert_event(conn, session_id, GOAL_VERIFICATION_STARTED, &payload).map(|(seq, _)| seq)
}

/// 记录一次验证迭代终态（`state`／`passed`／`reason`／`exit_code`，ADR-122）。
///
/// # Errors
///
/// 会话为空、终态非法、数据库写入失败时返回错误。
#[allow(
    clippy::too_many_arguments,
    reason = "验证终态事件的字段与事件载荷一一对应（ADR-122）；拆成结构体会给所有调用方增加样板，且字段本身有独立语义"
)]
pub fn record_goal_verification_finished(
    conn: &Connection,
    session_id: &str,
    target_id: &str,
    iteration: u32,
    state: &str,
    passed: bool,
    reason: Option<&str>,
    exit_code: Option<i32>,
) -> Result<i64, WhError> {
    if session_id.trim().is_empty() {
        return Err(WhError::invalid_state("验证事件需要非空会话 ID"));
    }
    if iteration == 0 {
        return Err(WhError::invalid_state("验证迭代序号从 1 起"));
    }
    if !matches!(state, "completed" | "failed_closed" | "cancelled") {
        return Err(WhError::invalid_state(format!(
            "验证终态只能是 completed／failed_closed／cancelled，实际 {state}"
        )));
    }
    let payload = serde_json::json!({
        "target_id": target_id,
        "iteration": iteration,
        "state": state,
        "passed": passed,
        "reason": reason,
        "exit_code": exit_code,
    });
    insert_event(conn, session_id, GOAL_VERIFICATION_FINISHED, &payload).map(|(seq, _)| seq)
}

/// 一条验证事件原貌（从事务日志重建时间线用，ADR-122）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalVerificationEvent {
    /// 事件稳定名（`GoalVerificationStarted`／`GoalVerificationFinished`）。
    pub kind: String,
    /// 目标标识（行身份 `goal:<target_id>:iteration:<n>` 的段）。
    pub target_id: String,
    /// 迭代序号（1 起）。
    pub iteration: u32,
    /// 开始事件携带的锚定 turn ID（终态行为 `None`）。
    pub anchor_turn_id: Option<String>,
    /// 终态行才有：`completed`／`failed_closed`／`cancelled`。
    pub state: Option<String>,
    /// 终态行才有：是否判定通过。
    pub passed: Option<bool>,
}

/// 读取会话全部验证事件（按 `seq` 升序），供 `whcode_app::goal_verification::from_events` 重建时间线。
///
/// # Errors
///
/// 数据库查询失败时返回错误。
pub fn goal_verification_rows(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<GoalVerificationEvent>, WhError> {
    let mut statement = conn
        .prepare(
            "SELECT kind, CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
             WHERE session_id = ? AND kind IN (?, ?)
             ORDER BY seq ASC",
        )
        .map_err(|err| store_err("准备验证事件查询", err))?;
    let rows = statement
        .query_map(
            params![
                session_id,
                GOAL_VERIFICATION_STARTED,
                GOAL_VERIFICATION_FINISHED
            ],
            |row| {
                let kind: String = row.get(0)?;
                let payload: String = row.get(1)?;
                Ok((kind, payload))
            },
        )
        .map_err(|err| store_err("查询验证事件", err))?;
    let mut events = Vec::new();
    for row in rows {
        let (kind, payload) = row.map_err(|err| store_err("读取验证事件行", err))?;
        let value: serde_json::Value = serde_json::from_str(&payload)
            .map_err(|err| WhError::parse_error(format!("验证事件载荷损坏：{err}")))?;
        let target_id = value
            .get("target_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let iteration = value
            .get("iteration")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0);
        let anchor_turn_id = value
            .get("anchor_turn_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        events.push(GoalVerificationEvent {
            kind,
            target_id,
            iteration,
            anchor_turn_id,
            state: value
                .get("state")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            passed: value.get("passed").and_then(serde_json::Value::as_bool),
        });
    }
    Ok(events)
}

/// 落一条 log-only 事件（全局 `events` 序号；单条插入；不含凭据）。
fn insert_event(
    conn: &Connection,
    session_id: &str,
    kind: &str,
    payload: &serde_json::Value,
) -> Result<(i64, String), WhError> {
    let seq: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM events", [], |row| {
            row.get(0)
        })
        .map_err(|err| store_err("读取事件序号", err))?;
    let id = format!("EV-{seq}");
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                             kind, payload_json, ts, persistence_level)
         VALUES (?, ?, ?, NULL, NULL, NULL, ?, CAST(? AS JSON)::VARIANT,
                 current_timestamp, 'redacted')",
        params![seq, id, session_id, kind, payload.to_string()],
    )
    .map_err(|err| store_err("写入事件", err))?;
    Ok((seq, id))
}

fn store_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::IoError, format!("{context}失败：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::apply_migrations;

    fn fixture() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    #[test]
    fn record_goal_validates_every_field() {
        let conn = fixture();
        let err = record_goal(&conn, "  ", "目标", "active", "set", "user", None)
            .expect_err("空会话必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = record_goal(&conn, "S-1", "  ", "active", "set", "user", None)
            .expect_err("空文本必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = record_goal(&conn, "S-1", "目标", "done", "set", "user", None)
            .expect_err("非法状态必须拒绝");
        assert!(
            err.message.contains("active／paused"),
            "消息须列出合法值：{}",
            err.message
        );
        let err = record_goal(&conn, "S-1", "目标", "active", "drop", "user", None)
            .expect_err("非法动作必须拒绝");
        assert!(
            err.message.contains("set／replace／resume／verify"),
            "消息须列出合法值：{}",
            err.message
        );
        let err = record_goal(&conn, "S-1", "目标", "active", "set", "system", None)
            .expect_err("非法来源必须拒绝");
        assert!(
            err.message.contains("user 或 model"),
            "消息须列出合法值：{}",
            err.message
        );
    }

    #[test]
    fn goal_roundtrip_tracks_latest_value_and_verify() {
        let conn = fixture();
        assert_eq!(
            current_goal(&conn, "S-1").expect("空会话"),
            None,
            "从未设置＝正确的空"
        );
        let (seq, id) = record_goal(
            &conn,
            "S-1",
            "修好测试",
            "active",
            "set",
            "user",
            Some("  cargo test  "),
        )
        .expect("登记");
        assert!(id.starts_with("EV-"));
        assert_eq!(
            current_goal(&conn, "S-1").expect("读取"),
            Some((
                seq,
                "修好测试".to_string(),
                "active".to_string(),
                Some("cargo test".to_string())
            )),
            "验证命令去空白后落载荷"
        );
        let (seq2, _) = record_goal(
            &conn,
            "S-1",
            "暂停一下",
            "paused",
            "replace",
            "model",
            Some("   "),
        )
        .expect("整值替换");
        assert!(seq2 > seq, "序号全局递增");
        let current = current_goal(&conn, "S-1").expect("读取").expect("有值");
        assert_eq!(current.1, "暂停一下");
        assert_eq!(current.2, "paused");
        assert_eq!(current.3, None, "空白验证命令不落载荷");
        assert_eq!(current_goal(&conn, "S-2").expect("其他会话"), None);
    }

    #[test]
    fn current_goal_rejects_unreadable_payloads() {
        let conn = fixture();
        insert_event(
            &conn,
            "S-1",
            "GoalChanged",
            &serde_json::json!({"status": "active"}),
        )
        .expect("缺 text");
        let err = current_goal(&conn, "S-1").expect_err("缺 text 必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("text"),
            "消息须点名缺失字段：{}",
            err.message
        );

        insert_event(
            &conn,
            "S-2",
            "GoalChanged",
            &serde_json::json!({"text": "目标"}),
        )
        .expect("缺 status");
        let err = current_goal(&conn, "S-2").expect_err("缺 status 必须报错");
        assert!(
            err.message.contains("status"),
            "消息须点名缺失字段：{}",
            err.message
        );

        insert_event(
            &conn,
            "S-3",
            "GoalChanged",
            &serde_json::json!({"text": "目标", "status": "done"}),
        )
        .expect("非法状态");
        let err = current_goal(&conn, "S-3").expect_err("非法状态必须报错");
        assert!(
            err.message.contains("非法"),
            "消息须说明取值非法：{}",
            err.message
        );

        insert_event(&conn, "S-4", "GoalChanged", &serde_json::json!(42)).expect("非对象载荷");
        assert_eq!(
            current_goal(&conn, "S-4").expect_err("非对象必须报错").code,
            ErrorCode::InvalidState
        );
    }

    #[test]
    fn verification_events_validate_and_rebuild_rows() {
        let conn = fixture();
        assert_eq!(
            record_goal_verification_started(&conn, " ", "G-1", 1, None)
                .expect_err("空会话")
                .code,
            ErrorCode::InvalidState
        );
        assert_eq!(
            record_goal_verification_started(&conn, "S-1", "G-1", 0, None)
                .expect_err("迭代从 1 起")
                .code,
            ErrorCode::InvalidState
        );
        let started = record_goal_verification_started(&conn, "S-1", "G-1", 1, Some("T-9"))
            .expect("开始事件");
        assert_eq!(
            record_goal_verification_finished(&conn, "S-1", "G-1", 1, "done", true, None, None)
                .expect_err("非法终态")
                .code,
            ErrorCode::InvalidState
        );
        assert_eq!(
            record_goal_verification_finished(&conn, " ", "G-1", 1, "completed", true, None, None)
                .expect_err("空会话")
                .code,
            ErrorCode::InvalidState
        );
        assert_eq!(
            record_goal_verification_finished(
                &conn,
                "S-1",
                "G-1",
                0,
                "completed",
                true,
                None,
                None
            )
            .expect_err("迭代从 1 起")
            .code,
            ErrorCode::InvalidState
        );
        let finished = record_goal_verification_finished(
            &conn,
            "S-1",
            "G-1",
            1,
            "completed",
            true,
            Some("全部通过"),
            Some(0),
        )
        .expect("终态事件");
        assert!(finished > started, "终态排在开始之后");

        let rows = goal_verification_rows(&conn, "S-1").expect("重建时间线");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, GOAL_VERIFICATION_STARTED);
        assert_eq!(rows[0].target_id, "G-1");
        assert_eq!(rows[0].iteration, 1);
        assert_eq!(rows[0].anchor_turn_id.as_deref(), Some("T-9"));
        assert_eq!(rows[0].state, None);
        assert_eq!(rows[1].kind, GOAL_VERIFICATION_FINISHED);
        assert_eq!(rows[1].state.as_deref(), Some("completed"));
        assert_eq!(rows[1].passed, Some(true));
        assert!(rows[1].anchor_turn_id.is_none(), "终态行不带锚定 turn");
        assert!(
            goal_verification_rows(&conn, "S-404")
                .expect("无记录")
                .is_empty(),
            "无记录＝正确的空"
        );
    }

    #[test]
    fn verification_rows_default_missing_fields() {
        let conn = fixture();
        insert_event(
            &conn,
            "S-1",
            GOAL_VERIFICATION_STARTED,
            &serde_json::json!({}),
        )
        .expect("空载荷");
        insert_event(
            &conn,
            "S-1",
            GOAL_VERIFICATION_FINISHED,
            &serde_json::json!({"iteration": 5_000_000_000_u64, "target_id": 7}),
        )
        .expect("越界迭代");
        let rows = goal_verification_rows(&conn, "S-1").expect("读取");
        assert_eq!(rows[0].target_id, "", "缺 target_id 用默认值");
        assert_eq!(rows[0].iteration, 0);
        assert_eq!(rows[1].iteration, 0, "超出 u32 的迭代按默认 0");
        assert_eq!(rows[1].passed, None);
    }
}
