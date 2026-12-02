//! # 会话草稿（T442／FR-813）
//!
//! 草稿是**会话级本地暂存**：每个会话至多一行，正文有上限（[`MAX_DRAFT_BYTES`]），
//! 超出显式拒绝而不是静默截断。草稿不进入事件与消息事实源，也不参与投影；
//! 清空是显式动作（可撤销指重新输入，不保留历史版本）。
//!
//! 写入留审计（`session_draft`）：只记字节数与清空标记，**不记正文**——草稿可能含
//! 未提交的提示词与路径，审计不应成为第二份正文存储。读取不写审计（高频、无副作用）。

use duckdb::{Connection, OptionalExt, params};
use whcode_domain::{AuditAction, ErrorCode, WhError};

use crate::schema::checksum;

/// 草稿正文上限（UTF-8 字节；超出显式拒绝）。
pub const MAX_DRAFT_BYTES: usize = 16 * 1024;

fn db_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::Internal, format!("{context}：{err}"))
}

fn ensure_session(conn: &Connection, session_id: &str) -> Result<(), WhError> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM sessions WHERE id = ?",
            params![session_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|err| db_err("核对会话存在性", err))?;
    if exists.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在，草稿未执行：{session_id}"),
        ));
    }
    Ok(())
}

/// 保存（覆写）会话草稿；`body` 为空等价于清空。
///
/// # Errors
///
/// 会话不存在、正文超过 [`MAX_DRAFT_BYTES`] 或数据库写入失败时返回 [`WhError`]。
pub fn save_draft(
    conn: &mut Connection,
    session_id: &str,
    body: &str,
    actor: &str,
) -> Result<(), WhError> {
    if body.len() > MAX_DRAFT_BYTES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!("草稿超过上限 {MAX_DRAFT_BYTES} 字节，未保存"),
        ));
    }
    ensure_session(conn, session_id)?;
    // 同内容重存是 no-op：既避免审计主键冲突，也不制造无意义的审计行。
    if load_draft(conn, session_id)?.as_deref() == Some(body) {
        return Ok(());
    }
    let cleared = body.is_empty();
    let tx = conn
        .transaction()
        .map_err(|err| db_err("开始草稿事务", err))?;
    tx.execute(
        "DELETE FROM session_drafts WHERE session_id = ?",
        params![session_id],
    )
    .map_err(|err| db_err("覆写草稿", err))?;
    if !cleared {
        tx.execute(
            "INSERT INTO session_drafts (session_id, body, updated_at)
             VALUES (?, ?, current_timestamp)",
            params![session_id, body],
        )
        .map_err(|err| db_err("写入草稿", err))?;
    }
    let audit_id = format!(
        "draft-{}-{}-{}",
        if cleared { "clear" } else { "save" },
        checksum(session_id),
        checksum(body)
    );
    let detail = serde_json::json!({
        "cleared": cleared,
        "bytes": body.len(),
    });
    tx.execute(
        "INSERT INTO audit (id, actor, action, target, detail_json, ts)
         VALUES (?, ?, ?, ?, CAST(? AS JSON)::VARIANT, current_timestamp)",
        params![
            audit_id,
            actor,
            AuditAction::SessionDraft.as_str(),
            format!(
                "session by id ({session_id}) [session] (draft {})",
                if cleared { "clear" } else { "save" }
            ),
            detail.to_string(),
        ],
    )
    .map_err(|err| db_err("写入草稿审计", err))?;
    tx.commit().map_err(|err| db_err("提交草稿事务", err))?;
    Ok(())
}

/// 读取会话草稿；不存在返回 `None`（空草稿与未保存不区分——两者都是“没有内容”）。
///
/// # Errors
///
/// 数据库读取失败时返回 [`WhError`]。
pub fn load_draft(conn: &Connection, session_id: &str) -> Result<Option<String>, WhError> {
    conn.query_row(
        "SELECT body FROM session_drafts WHERE session_id = ?",
        params![session_id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|err| db_err("读取草稿", err))
}

/// 清空会话草稿（显式动作；审计与保存同口径）。返回是否确实删除了一行。
///
/// # Errors
///
/// 会话不存在或数据库写入失败时返回 [`WhError`]。
pub fn clear_draft(conn: &mut Connection, session_id: &str, actor: &str) -> Result<bool, WhError> {
    ensure_session(conn, session_id)?;
    let tx = conn
        .transaction()
        .map_err(|err| db_err("开始清空草稿事务", err))?;
    let removed = tx
        .execute(
            "DELETE FROM session_drafts WHERE session_id = ?",
            params![session_id],
        )
        .map_err(|err| db_err("清空草稿", err))?;
    if removed == 0 {
        return Ok(false);
    }
    let audit_id = format!("draft-clear-{}", checksum(session_id));
    let detail = serde_json::json!({ "cleared": true, "removed": removed });
    tx.execute(
        "INSERT INTO audit (id, actor, action, target, detail_json, ts)
         VALUES (?, ?, ?, ?, CAST(? AS JSON)::VARIANT, current_timestamp)",
        params![
            audit_id,
            actor,
            AuditAction::SessionDraft.as_str(),
            format!("session by id ({session_id}) [session] (draft clear)"),
            detail.to_string(),
        ],
    )
    .map_err(|err| db_err("写入草稿审计", err))?;
    tx.commit().map_err(|err| db_err("提交清空草稿事务", err))?;
    Ok(removed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directory::create_session;
    use crate::schema::apply_migrations;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    /// T442／FR-813：草稿持久、覆写、清空与撤销；写入留审计但不含正文。
    #[test]
    fn draft_roundtrip_and_bounds() {
        let mut conn = migrated();
        let session = create_session(&conn, "草稿", None, "active", 1_000).expect("创建");
        assert!(load_draft(&conn, &session.id).expect("读取").is_none());

        save_draft(&mut conn, &session.id, "半句提示词", "tester").expect("保存");
        assert_eq!(
            load_draft(&conn, &session.id).expect("读取").as_deref(),
            Some("半句提示词")
        );
        save_draft(&mut conn, &session.id, "改过的草稿", "tester").expect("覆写");
        assert_eq!(
            load_draft(&conn, &session.id).expect("读取").as_deref(),
            Some("改过的草稿")
        );

        let (action, detail): (String, String) = conn
            .query_row(
                "SELECT action, CAST(detail_json AS VARCHAR) FROM audit
                 WHERE target LIKE 'session by id%' ORDER BY ts DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("草稿审计");
        assert_eq!(action, "session_draft");
        assert!(
            !detail.contains("改过的草稿"),
            "审计不得记录草稿正文：{detail}"
        );

        assert!(clear_draft(&mut conn, &session.id, "tester").expect("清空"));
        assert!(load_draft(&conn, &session.id).expect("读取").is_none());
        assert!(!clear_draft(&mut conn, &session.id, "tester").expect("重复清空"));

        let oversized = "x".repeat(MAX_DRAFT_BYTES + 1);
        let err =
            save_draft(&mut conn, &session.id, &oversized, "tester").expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = save_draft(&mut conn, "S-missing", "x", "tester").expect_err("缺失会话");
        assert_eq!(err.code, ErrorCode::NotFound);
    }
}
