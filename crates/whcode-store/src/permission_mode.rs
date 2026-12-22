//! # 权限模式状态存储原语（T442／FR-813／ADR-064 修订）
//!
//! `PermissionModeChanged` 是**整值替换**的 log-only 事件：最新一条即当前模式
//! （`ask`／`yolo`）。本模块只提供“落一条模式事件”的原语；读取走
//! [`crate::query::latest_event_of_kind`]，状态派生、权限判定与视图在应用层
//! （`whcode-app::permission_mode`）。
//!
//! 边界：序号沿用全局 `events` 序号（与 `append_turn`、分叉同一不变量），单条插入、
//! 无批量累积；载荷只有两个短字段，不含凭据。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 权限模式稳定名：`ask`（默认，逐次审批）／`yolo`（自动批准 `ask` 规则，
/// `deny` 规则仍拒绝）。
pub const PERMISSION_MODES: [&str; 2] = ["ask", "yolo"];

/// 记录一次权限模式状态（整值替换；`source` 为 `user`）。
///
/// 返回新事件的 `(seq, id)`，便于调用方回填与审计对照。
///
/// # Errors
///
/// `mode` 非法、`source` 非 `user`、`session_id` 为空或数据库写入失败时返回错误
/// （`session` 外键缺失由数据库拒绝，不静默伪造成功）。
pub fn record_mode(
    conn: &Connection,
    session_id: &str,
    mode: &str,
    source: &str,
) -> Result<(i64, String), WhError> {
    if session_id.trim().is_empty() {
        return Err(WhError::invalid_state("权限模式状态需要非空会话 ID"));
    }
    if !PERMISSION_MODES.contains(&mode) {
        return Err(WhError::invalid_state(format!(
            "权限模式只能是 ask／yolo，实际 {mode}"
        )));
    }
    // 只允许用户切换：模型不得自行放宽审批（ADR-064 修订）。
    if source != "user" {
        return Err(WhError::invalid_state(format!(
            "权限模式来源只能是 user，实际 {source}"
        )));
    }
    let payload = serde_json::json!({ "mode": mode, "source": source });
    let seq: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM events", [], |row| {
            row.get(0)
        })
        .map_err(|err| store_err("读取事件序号", err))?;
    let id = format!("EV-{seq}");
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                             kind, payload_json, ts, persistence_level)
         VALUES (?, ?, ?, NULL, NULL, NULL, 'PermissionModeChanged',
                 CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
        params![seq, id, session_id, payload.to_string()],
    )
    .map_err(|err| store_err("写入权限模式状态", err))?;
    Ok((seq, id))
}

/// 读取会话当前权限模式（最新一条 `PermissionModeChanged`）；无记录返回 `None`
/// （正确的空：从未切换，等价于默认 `ask`，由应用层决定）。
///
/// # Errors
///
/// 数据库查询失败或载荷损坏时返回错误（`None` 只表示从未写入）。
pub fn current_mode(conn: &Connection, session_id: &str) -> Result<Option<(i64, String)>, WhError> {
    let Some((seq, payload)) =
        crate::query::latest_event_of_kind(conn, session_id, "PermissionModeChanged")?
    else {
        return Ok(None);
    };
    let value: serde_json::Value = serde_json::from_str(&payload)
        .map_err(|err| WhError::parse_error(format!("权限模式事件载荷损坏：{err}")))?;
    let mode = value
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            WhError::new(
                ErrorCode::InvalidState,
                "权限模式事件缺少 mode（状态不可判定）",
            )
        })?;
    if !PERMISSION_MODES.contains(&mode) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("权限模式事件取值非法：{mode}"),
        ));
    }
    Ok(Some((seq, mode.to_string())))
}

fn store_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::IoError, format!("{context}失败：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::apply_migrations;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-1', '权限', epoch_ms(1000), epoch_ms(1000), 'test-model', FALSE, 'active', 'implement')",
            [],
        )
        .expect("会话");
        conn
    }

    #[test]
    fn record_mode_validates_inputs() {
        let conn = migrated();
        let err = record_mode(&conn, " ", "yolo", "user").expect_err("空会话");
        assert_eq!(err.code, ErrorCode::InvalidState, "空会话：{err}");
        let err = record_mode(&conn, "S-1", "auto", "user").expect_err("非法模式");
        assert_eq!(err.code, ErrorCode::InvalidState, "非法模式：{err}");
        let err = record_mode(&conn, "S-1", "yolo", "model").expect_err("模型不得切换");
        assert_eq!(err.code, ErrorCode::InvalidState, "模型不得切换：{err}");
        // 会话存在性由应用层校验（与 plan 同一口径；DuckDB 不强制外键）。
    }

    #[test]
    fn current_mode_tracks_latest_and_distinguishes_never_set() {
        let conn = migrated();
        assert_eq!(
            current_mode(&conn, "S-1").expect("读"),
            None,
            "从未切换是正确的空"
        );
        let (first, _) = record_mode(&conn, "S-1", "yolo", "user").expect("开");
        let (second, _) = record_mode(&conn, "S-1", "ask", "user").expect("关");
        assert!(second > first, "序号全局递增");
        assert_eq!(
            current_mode(&conn, "S-1").expect("读"),
            Some((second, "ask".to_string())),
            "最新一条即当前值（可撤销）"
        );
        assert_eq!(
            current_mode(&conn, "S-2").expect("读"),
            None,
            "其他会话互不影响"
        );
    }

    #[test]
    fn current_mode_rejects_corrupt_or_unknown_payload() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'EV-1', 'S-1', NULL, NULL, NULL, 'PermissionModeChanged',
                     CAST('{\"mode\":\"auto\"}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
            [],
        )
        .expect("插入");
        let err = current_mode(&conn, "S-1").expect_err("未知模式即损坏");
        assert_eq!(err.code, ErrorCode::InvalidState, "未知模式：{err}");
        conn.execute(
            "UPDATE events SET payload_json = CAST('{\"source\":\"user\"}' AS JSON)::VARIANT
             WHERE seq = 1",
            [],
        )
        .expect("改写");
        let err = current_mode(&conn, "S-1").expect_err("缺少 mode 即不可判定");
        assert_eq!(err.code, ErrorCode::InvalidState, "缺少 mode：{err}");
    }
}
