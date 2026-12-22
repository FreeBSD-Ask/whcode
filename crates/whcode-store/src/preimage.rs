//! # 文件前像存储（T289／FR-776／ADR-068）
//!
//! 每次成功的 `write_file`／`edit_file` 调用登记一条“改前内容”：
//!
//! - 文本文件且 ≤ [`MAX_PREIMAGE_BYTES`]：存内容；
//! - 超限或非 UTF-8：只登记 `skipped_reason`（不静默丢弃，恢复时可见“不可恢复”）。
//!
//! ## 有界性（资源铁律）
//!
//! 每会话最多 [`MAX_PREIMAGES_PER_SESSION`] 条、内容合计 ≤ [`MAX_PREIMAGE_TOTAL_BYTES`]；
//! 写入后按创建顺序裁剪最旧。裁剪只删前像行，不影响工作区文件与 `events`。
//!
//! ## 边界
//!
//! SQL 只在本 crate；文件系统读写由应用层承担（恢复是破坏族，见 `whcode-app::preimage`）。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 单文件前像内容上限（字节）。超出不存内容，只登记跳过原因。
pub const MAX_PREIMAGE_BYTES: usize = 256 * 1024;

/// 每会话前像条数上限（含跳过登记）。
pub const MAX_PREIMAGES_PER_SESSION: usize = 50;

/// 每会话前像内容合计上限（字节）。
pub const MAX_PREIMAGE_TOTAL_BYTES: usize = 8 * 1024 * 1024;

/// 文件变更摘要的路径上限（T442／FR-813；有界展示，超出标记截断）。
pub const MAX_FILE_CHANGE_PATHS: usize = 64;

/// 单个文件的变更计数（文件变更摘要行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChangeRow {
    /// 工作区内相对路径。
    pub path: String,
    /// 该路径被写入的次数。
    pub changes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// 一条前像（读取视图）。
pub struct PreimageRow {
    /// 行 ID（`PI-<n>`）。
    pub id: String,
    /// 产生该前像的工具执行 ID（`TX-...`）。
    pub exec_id: String,
    /// 工作区内相对路径。
    pub path: String,
    /// 改前大小（字节；跳过行记录原始大小）。
    pub size_bytes: i64,
    /// 改前内容（跳过行与 `skipped_reason.is_some()` 互斥）。
    pub content: Option<String>,
    /// 跳过原因（`too_large`／`not_utf8`）；`None` 表示有内容。
    pub skipped_reason: Option<String>,
}

/// 会话的文件变更摘要（T442／FR-813）：按路径聚合前像记录，最近写入优先，有界。
///
/// 只返回路径与次数，不返回内容——摘要用于侧栏／对话区的“已修改文件”提示，
/// 内容仍走前像列表（授权与截断规则不变）。
///
/// # Errors
///
/// `limit` 不在 `1..=MAX_FILE_CHANGE_PATHS`、会话不存在或数据库读取失败时返回 [`WhError`]。
pub fn file_changes(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<FileChangeRow>, WhError> {
    if limit == 0 || limit > MAX_FILE_CHANGE_PATHS {
        return Err(WhError::invalid_state(format!(
            "文件变更 limit 必须在 1..={MAX_FILE_CHANGE_PATHS}"
        )));
    }
    if crate::directory::get_session(conn, session_id)?.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}"),
        ));
    }
    let mut stmt = conn
        .prepare(
            "SELECT path, count(*) AS changes, max(created_at) AS last_at
             FROM file_preimages WHERE session_id = ?
             GROUP BY path ORDER BY last_at DESC, path LIMIT ?",
        )
        .map_err(|err| store_err("读取文件变更摘要", err))?;
    let rows = stmt
        .query_map(params![session_id, limit as i64], |row| {
            Ok(FileChangeRow {
                path: row.get(0)?,
                changes: row.get(1)?,
            })
        })
        .map_err(|err| store_err("读取文件变更摘要", err))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| store_err("读取文件变更摘要", err))?);
    }
    Ok(out)
}

/// 登记一条前像（内容或跳过原因恰有一个）。
///
/// # Errors
///
/// `content` 与 `skipped_reason` 同时为空／同时给定时 `invalid_state`；会话不存在或写入
/// 失败时返回错误。裁剪失败按写入失败处理（前像表不得无界增长）。
pub fn record(
    conn: &Connection,
    session_id: &str,
    exec_id: &str,
    path: &str,
    size_bytes: i64,
    content: Option<&str>,
    skipped_reason: Option<&str>,
) -> Result<String, WhError> {
    if session_id.trim().is_empty() || exec_id.trim().is_empty() || path.trim().is_empty() {
        return Err(WhError::invalid_state(
            "文件前像需要非空会话、执行 ID 与路径",
        ));
    }
    match (content, skipped_reason) {
        (Some(_), None) | (None, Some(_)) => {}
        _ => {
            return Err(WhError::invalid_state(
                "文件前像必须且只能提供 content 或 skipped_reason 之一",
            ));
        }
    }
    if let Some(text) = content
        && text.len() > MAX_PREIMAGE_BYTES
    {
        return Err(WhError::invalid_state(format!(
            "前像内容 {} 字节超过单文件上限 {MAX_PREIMAGE_BYTES}；应以 skipped_reason 登记",
            text.len()
        )));
    }
    // 畸形 ID（第三方构造的导入文件）不得让整条查询失败；序号耗尽显式报错，
    // 不静默回绕（2026-12-20 安全审计）。
    let max: Option<i64> = conn
        .query_row(
            "SELECT max(TRY_CAST(SUBSTRING(id FROM 4) AS BIGINT)) FROM file_preimages",
            [],
            |row| row.get(0),
        )
        .map_err(|err| store_err("读取前像序号", err))?;
    let next = max
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| WhError::invalid_state("前像序号已耗尽（i64 上限）"))?;
    let id = format!("PI-{next}");
    // 插入与裁剪同一事务：裁剪失败时插入回滚，不留下超限行（NFR-215）。
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| store_err("开始前像事务", err))?;
    tx.execute(
        "INSERT INTO file_preimages (id, session_id, exec_id, path, size_bytes, content,
                                     skipped_reason, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, current_timestamp)",
        params![
            id,
            session_id,
            exec_id,
            path,
            size_bytes,
            content,
            skipped_reason
        ],
    )
    .map_err(|err| store_err("写入文件前像", err))?;
    prune(&tx, session_id)?;
    tx.commit().map_err(|err| store_err("提交前像事务", err))?;
    Ok(id)
}

/// 按创建顺序裁剪到上限（条数＋内容字节）。
fn prune(conn: &Connection, session_id: &str) -> Result<(), WhError> {
    let mut stmt = conn
        .prepare(
            // `strlen` 按字节计（`length` 按字符计）：CJK 前像不得把 8 MiB 上限
            // 实际放大到 2—4 倍（2026-12-20 安全审计）。
            "SELECT id, COALESCE(strlen(content), 0) FROM file_preimages
             WHERE session_id = ? ORDER BY created_at ASC, id ASC",
        )
        .map_err(|err| store_err("读取前像清单", err))?;
    let rows: Vec<(String, i64)> = stmt
        .query_map([session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|err| store_err("读取前像清单", err))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| store_err("读取前像清单", err))?;
    let mut drop_ids: Vec<String> = Vec::new();
    let mut count = rows.len();
    let mut total: i64 = rows.iter().map(|(_, len)| *len).sum();
    for (id, len) in &rows {
        if count <= MAX_PREIMAGES_PER_SESSION && total <= MAX_PREIMAGE_TOTAL_BYTES as i64 {
            break;
        }
        drop_ids.push(id.clone());
        count -= 1;
        total -= len;
    }
    for id in drop_ids {
        conn.execute("DELETE FROM file_preimages WHERE id = ?", [id])
            .map_err(|err| store_err("裁剪前像", err))?;
    }
    Ok(())
}

/// 列出会话前像（新→旧，`limit` 有界；含跳过登记）。
///
/// # Errors
///
/// `limit` 为 0、超过 [`MAX_PREIMAGES_PER_SESSION`] 或查询失败。
pub fn list(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<PreimageRow>, WhError> {
    if limit == 0 || limit > MAX_PREIMAGES_PER_SESSION {
        return Err(WhError::invalid_state(format!(
            "前像读取 limit 必须在 1..={MAX_PREIMAGES_PER_SESSION}"
        )));
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, exec_id, path, size_bytes, content, skipped_reason
             FROM file_preimages WHERE session_id = ?
             ORDER BY created_at DESC, id DESC LIMIT ?",
        )
        .map_err(|err| store_err("读取前像", err))?;
    let rows = stmt
        .query_map(params![session_id, limit as i64], |row| {
            Ok(PreimageRow {
                id: row.get(0)?,
                exec_id: row.get(1)?,
                path: row.get(2)?,
                size_bytes: row.get(3)?,
                content: row.get(4)?,
                skipped_reason: row.get(5)?,
            })
        })
        .map_err(|err| store_err("读取前像", err))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| store_err("读取前像", err))?;
    Ok(rows)
}

/// 按执行 ID 取一组前像（同一次工具调用内的全部写；按登记顺序）。
///
/// # Errors
///
/// 查询失败。
pub fn by_exec(
    conn: &Connection,
    session_id: &str,
    exec_id: &str,
) -> Result<Vec<PreimageRow>, WhError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, exec_id, path, size_bytes, content, skipped_reason
             FROM file_preimages WHERE session_id = ? AND exec_id = ?
             ORDER BY created_at ASC, id ASC",
        )
        .map_err(|err| store_err("读取执行前像", err))?;
    let rows = stmt
        .query_map(params![session_id, exec_id], |row| {
            Ok(PreimageRow {
                id: row.get(0)?,
                exec_id: row.get(1)?,
                path: row.get(2)?,
                size_bytes: row.get(3)?,
                content: row.get(4)?,
                skipped_reason: row.get(5)?,
            })
        })
        .map_err(|err| store_err("读取执行前像", err))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| store_err("读取执行前像", err))?;
    Ok(rows)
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
        conn
    }

    /// T442／FR-813：文件变更摘要按路径聚合、最近写入优先、有界且不含内容。
    #[test]
    fn file_changes_aggregate_paths_without_content() {
        let conn = migrated();
        let session =
            crate::directory::create_session(&conn, "摘要", None, "active", 1_000).expect("会话");
        record(&conn, &session.id, "X-1", "src/b.rs", 1, Some("old"), None).expect("b");
        record(&conn, &session.id, "X-2", "src/a.rs", 2, Some("old"), None).expect("a");
        record(&conn, &session.id, "X-3", "src/b.rs", 2, Some("old"), None).expect("b again");

        let rows = file_changes(&conn, &session.id, 64).expect("摘要");
        assert_eq!(rows.len(), 2, "两个路径");
        assert_eq!(rows[0].path, "src/b.rs", "最近写入优先");
        assert_eq!(rows[0].changes, 2, "同路径计数聚合");
        assert_eq!(rows[1].changes, 1);

        let limited = file_changes(&conn, &session.id, 1).expect("limit");
        assert_eq!(limited.len(), 1, "limit 生效");
        let err = file_changes(&conn, &session.id, MAX_FILE_CHANGE_PATHS + 1).expect_err("超限");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = file_changes(&conn, "S-missing", 8).expect_err("缺失会话");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn record_requires_non_empty_session_exec_and_path() {
        let conn = migrated();
        for (session, exec, path) in [
            ("", "X-1", "src/a.rs"),
            ("S-1", "   ", "src/a.rs"),
            ("S-1", "X-1", ""),
        ] {
            let err = record(&conn, session, exec, path, 3, Some("abc"), None)
                .expect_err("空会话/执行 ID/路径必须拒绝");
            assert_eq!(
                err.code,
                ErrorCode::InvalidState,
                "错误码须为 invalid_state"
            );
        }
    }

    #[test]
    fn record_requires_exactly_one_of_content_and_skipped_reason() {
        let conn = migrated();
        let both = record(
            &conn,
            "S-1",
            "X-1",
            "src/a.rs",
            3,
            Some("abc"),
            Some("too_large"),
        )
        .expect_err("内容与跳过原因不得同时给出");
        assert_eq!(both.code, ErrorCode::InvalidState);
        let neither = record(&conn, "S-1", "X-1", "src/a.rs", 0, None, None)
            .expect_err("内容与跳过原因不得同时缺失");
        assert_eq!(neither.code, ErrorCode::InvalidState);
    }

    #[test]
    fn record_rejects_content_over_single_file_limit() {
        let conn = migrated();
        let big = "x".repeat(MAX_PREIMAGE_BYTES + 1);
        let err = record(
            &conn,
            "S-1",
            "X-1",
            "src/a.rs",
            big.len() as i64,
            Some(&big),
            None,
        )
        .expect_err("超限内容必须拒绝，调用方改登记跳过原因");
        assert_eq!(err.code, ErrorCode::InvalidState);

        let id = record(
            &conn,
            "S-1",
            "X-1",
            "src/a.rs",
            big.len() as i64,
            None,
            Some("too_large"),
        )
        .expect("超限文件以跳过原因登记");
        assert!(id.starts_with("PI-"), "前像标识必须带 PI- 前缀");
        let rows = by_exec(&conn, "S-1", "X-1").expect("按执行读取");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].skipped_reason.as_deref(), Some("too_large"));
        assert!(rows[0].content.is_none(), "跳过登记不得存内容");
    }

    #[test]
    fn list_rejects_limit_outside_bounds() {
        let conn = migrated();
        let err = list(&conn, "S-1", 0).expect_err("limit 为 0 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "limit 为 0：{err}");
        let err = list(&conn, "S-1", MAX_PREIMAGES_PER_SESSION + 1)
            .expect_err("limit 超过会话上限必须拒绝");
        assert_eq!(
            err.code,
            ErrorCode::InvalidState,
            "limit 超过会话上限：{err}"
        );
        list(&conn, "S-1", MAX_PREIMAGES_PER_SESSION).expect("上限本身是合法取值");
    }
}
