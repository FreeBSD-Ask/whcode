//! # 计划模式状态存储原语（T287／FR-774／ADR-067）
//!
//! `PlanModeChanged` 是**整值替换**的 log-only 事件：最新一条即当前状态（`active`）。
//! 本模块只提供“落一条状态事件”的原语；读取走 [`crate::query::latest_event_of_kind`]，
//! 状态派生与权限判定在应用层（`whcode-app::plan`）。
//!
//! 边界：序号沿用全局 `events` 序号（与 `append_turn`、分叉同一不变量），单条插入、
//! 无批量累积；载荷由调用方给定时长有界（三个短字段）。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 记录一次计划模式状态（整值替换；`source` 为 `user`／`model`）。
///
/// 返回新事件的 `(seq, id)`，便于调用方回填与审计对照。
///
/// # Errors
///
/// `source` 非 `user`／`model`、`session_id` 为空或数据库写入失败时返回错误
/// （`session` 外键缺失由数据库拒绝，不静默伪造成功）。
pub fn record_mode(
    conn: &Connection,
    session_id: &str,
    active: bool,
    source: &str,
    tool_call_id: Option<&str>,
) -> Result<(i64, String), WhError> {
    if session_id.trim().is_empty() {
        return Err(WhError::invalid_state("计划模式状态需要非空会话 ID"));
    }
    if source != "user" && source != "model" {
        return Err(WhError::invalid_state(format!(
            "计划模式来源只能是 user 或 model，实际 {source}"
        )));
    }
    let mut payload = serde_json::json!({ "active": active, "source": source });
    if let Some(tool_call_id) = tool_call_id {
        payload["tool_call_id"] = serde_json::Value::String(tool_call_id.to_string());
    }
    let seq: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM events", [], |row| {
            row.get(0)
        })
        .map_err(|err| store_err("读取事件序号", err))?;
    let id = format!("EV-{seq}");
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                             kind, payload_json, ts, persistence_level)
         VALUES (?, ?, ?, NULL, NULL, ?, 'PlanModeChanged', CAST(? AS JSON)::VARIANT,
                 current_timestamp, 'redacted')",
        params![seq, id, session_id, tool_call_id, payload.to_string()],
    )
    .map_err(|err| store_err("写入计划模式状态", err))?;
    Ok((seq, id))
}

/// 读取会话当前计划模式状态（最新一条 `PlanModeChanged`）；无记录返回 `None`。
///
/// # Errors
///
/// 数据库查询失败或载荷损坏时返回错误（`None` 只表示从未写入，是正确的空）。
pub fn current_mode(conn: &Connection, session_id: &str) -> Result<Option<(i64, bool)>, WhError> {
    let Some((seq, payload)) =
        crate::query::latest_event_of_kind(conn, session_id, "PlanModeChanged")?
    else {
        return Ok(None);
    };
    let value: serde_json::Value = serde_json::from_str(&payload)
        .map_err(|err| WhError::parse_error(format!("计划模式事件载荷损坏：{err}")))?;
    let active = value
        .get("active")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| {
            WhError::new(
                ErrorCode::InvalidState,
                "计划模式事件缺少 active 布尔值（状态不可判定）",
            )
        })?;
    Ok(Some((seq, active)))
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
    fn record_mode_validates_inputs() {
        let conn = fixture();
        assert_eq!(
            record_mode(&conn, " ", true, "user", None)
                .expect_err("空会话")
                .code,
            ErrorCode::InvalidState
        );
        let err = record_mode(&conn, "S-1", true, "system", None).expect_err("非法来源");
        assert!(
            err.message.contains("user 或 model"),
            "消息须列出合法值：{}",
            err.message
        );
    }

    #[test]
    fn current_mode_tracks_latest_and_tool_call() {
        let conn = fixture();
        assert_eq!(current_mode(&conn, "S-1").expect("空会话"), None);
        let (seq, id) = record_mode(&conn, "S-1", true, "user", Some("TC-1")).expect("开启");
        assert!(id.starts_with("EV-"));
        assert_eq!(current_mode(&conn, "S-1").expect("读取"), Some((seq, true)));

        let payload: String = conn
            .query_row(
                "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events WHERE id = ?",
                params![id],
                |row| row.get(0),
            )
            .expect("载荷");
        let value: serde_json::Value = serde_json::from_str(&payload).expect("解析");
        assert_eq!(value["tool_call_id"], "TC-1", "工具调用标识随载荷落表");

        let (seq2, _) = record_mode(&conn, "S-1", false, "model", None).expect("关闭");
        assert_eq!(
            current_mode(&conn, "S-1").expect("读取"),
            Some((seq2, false)),
            "最新一条即当前状态"
        );
    }

    #[test]
    fn current_mode_rejects_unreadable_payload() {
        let conn = fixture();
        conn.execute(
            "INSERT INTO events (seq, id, session_id, kind, payload_json, ts, persistence_level)
             VALUES (1, 'EV-1', 'S-1', 'PlanModeChanged', CAST(? AS JSON)::VARIANT,
                     current_timestamp, 'redacted')",
            params![r#"{"source":"user"}"#],
        )
        .expect("缺 active");
        let err = current_mode(&conn, "S-1").expect_err("缺 active 必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("active"),
            "消息须点名缺失字段：{}",
            err.message
        );

        conn.execute(
            "UPDATE events SET payload_json = CAST('{\"active\":\"yes\"}' AS JSON)::VARIANT \
             WHERE id = 'EV-1'",
            [],
        )
        .expect("active 非布尔");
        assert_eq!(
            current_mode(&conn, "S-1").expect_err("非布尔必须报错").code,
            ErrorCode::InvalidState
        );
    }
}
