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
    if !matches!(action, "set" | "replace" | "resume") {
        return Err(WhError::invalid_state(format!(
            "目标动作只能是 set／replace／resume，实际 {action}"
        )));
    }
    if source != "user" && source != "model" {
        return Err(WhError::invalid_state(format!(
            "目标来源只能是 user 或 model，实际 {source}"
        )));
    }
    let payload = serde_json::json!({
        "text": text,
        "status": status,
        "action": action,
        "source": source,
    });
    let seq: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM events", [], |row| {
            row.get(0)
        })
        .map_err(|err| store_err("读取事件序号", err))?;
    let id = format!("EV-{seq}");
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                             kind, payload_json, ts, persistence_level)
         VALUES (?, ?, ?, NULL, NULL, NULL, 'GoalChanged', CAST(? AS JSON)::VARIANT,
                 current_timestamp, 'redacted')",
        params![seq, id, session_id, payload.to_string()],
    )
    .map_err(|err| store_err("写入目标状态", err))?;
    Ok((seq, id))
}

/// 当前目标 `(seq, text, status)`；无记录返回 `None`（正确的空：从未设置）。
///
/// # Errors
///
/// 数据库查询失败或载荷损坏时返回错误。
pub fn current_goal(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<(i64, String, String)>, WhError> {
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
    Ok(Some((seq, text.to_string(), status.to_string())))
}

fn store_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::IoError, format!("{context}失败：{err}"))
}
