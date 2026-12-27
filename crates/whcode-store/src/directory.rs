//! # 会话目录存储原语（M2/T046 支撑、ADR-018）
//!
//! 会话 CRUD 的 SQL **只**在本模块；`whcode-app` 的会话命令经这些原语编排，
//! 不内嵌 SQL（ADR-018）。归档复用 [`crate::purge::set_archived`]，删除复用
//! [`crate::purge`] 的预览/确认/审计/活跃保护全链（FR-509），本模块不做删除。
//!
//! 会话 ID 由 schema v4 的序列 `whcode_session_id_seq` 自动分配（`S-` 前缀），
//! 单调且跨重启不重复；调用方不提供 ID。
//!
//! 边界：只接受 [`duckdb::Connection`]；业务规则与权限判定属 `whcode-app`。

use duckdb::{Connection, params, params_from_iter};
use whcode_domain::{ErrorCode, WhError};

use crate::query;

/// 会话行（`sessions` 表只读投影；时间戳以 Unix 毫秒暴露）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SessionRow {
    /// 会话 ID（`S-` 前缀，序列自动分配）。
    pub id: String,
    /// 标题。
    pub title: String,
    /// 创建时间（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 最近活跃时间（Unix 毫秒）。
    pub last_active_at_ms: i64,
    /// 模型标识（M2 允许为空）。
    pub model: Option<String>,
    /// 是否已归档；归档会话不参与活跃尾部（data-model.md §1）。
    pub archived: bool,
    /// 状态原文（M2 取值 `active`；状态机属 SDD/M4）。
    pub status: String,
    /// SDD 阶段（v5 列；稳定名由 `whcode-speckit::workflow::SddStage` 定义，M4）。
    /// v5 列为可空（DuckDB ALTER 限制），NULL 由本层兜底为 `specify`。
    pub stage: String,
    /// 是否置顶（v19 列；可逆组织态，排序时置顶优先）。
    pub pinned: bool,
    /// 未读事件数（v20 读取游标之后的事件数；0 表示已读）。
    pub unread: u64,
    /// 会话任务总数（读取层 join `tasks`；不复制任务事实）。
    pub tasks_total: u64,
    /// 进行中任务数（`running`／`ready`／`blocked`；读取层 join）。
    pub tasks_active: u64,
    /// 会话 cwd（v26／T466／FR-836：`worktree` 只是会话 cwd；`None` 或空＝项目主目录）。
    pub cwd: Option<String>,
}

fn dir_err(context: &str, err: impl std::fmt::Display) -> WhError {
    WhError::new(ErrorCode::IoError, format!("{context}：{err}"))
}

fn invalid(context: &str) -> WhError {
    WhError::new(ErrorCode::InvalidState, context.to_string())
}

fn row_to_session(row: &duckdb::Row<'_>) -> duckdb::Result<SessionRow> {
    Ok(SessionRow {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at_ms: row.get::<_, i64>(2)?.div_euclid(1000),
        last_active_at_ms: row.get::<_, i64>(3)?.div_euclid(1000),
        model: row.get(4)?,
        archived: row.get(5)?,
        status: row.get(6)?,
        stage: row
            .get::<_, Option<String>>(7)?
            .unwrap_or_else(|| "specify".to_string()),
        pinned: row.get::<_, Option<bool>>(8)?.unwrap_or(false),
        unread: u64::try_from(row.get::<_, i64>(9)?.max(0)).unwrap_or(0),
        tasks_total: u64::try_from(row.get::<_, i64>(10)?.max(0)).unwrap_or(0),
        tasks_active: u64::try_from(row.get::<_, i64>(11)?.max(0)).unwrap_or(0),
        cwd: row
            .get::<_, Option<String>>(12)?
            .map(|cwd| cwd.trim().to_string())
            .filter(|cwd| !cwd.is_empty()),
    })
}

const SESSION_COLUMNS: &str = "id, title, epoch_us(created_at), epoch_us(last_active_at), \
                                model, archived, status, stage, COALESCE(pinned, FALSE), \
                                (SELECT count(*) FROM events e WHERE e.session_id = sessions.id \
                                 AND e.seq > COALESCE(sessions.last_read_seq, 0)), \
                                (SELECT count(*) FROM tasks t WHERE t.session_id = sessions.id), \
                                (SELECT count(*) FROM tasks t WHERE t.session_id = sessions.id \
                                 AND t.status IN ('running', 'ready', 'blocked')), \
                                cwd";

/// 创建会话，返回含自动分配 ID 的完整行。
///
/// # Errors
///
/// 标题或状态为空、数据库写入失败时返回 [`WhError`]。
pub fn create_session(
    conn: &Connection,
    title: &str,
    model: Option<&str>,
    status: &str,
    now_ms: u64,
) -> Result<SessionRow, WhError> {
    if title.trim().is_empty() {
        return Err(invalid("会话标题不得为空"));
    }
    if status.trim().is_empty() {
        return Err(invalid("会话状态不得为空"));
    }
    let now = i64::try_from(now_ms).map_err(|_| invalid("now_ms 超出可表示范围"))?;
    let id: String = conn
        .query_row(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status)
             VALUES ('S-' || nextval('whcode_session_id_seq'), ?, epoch_ms(?), epoch_ms(?), ?, FALSE, ?)
             RETURNING id",
            params![title, now, now, model, status],
            |row| row.get(0),
        )
        .map_err(|err| dir_err("创建会话", err))?;
    Ok(SessionRow {
        id,
        title: title.to_string(),
        created_at_ms: now,
        last_active_at_ms: now,
        model: model.map(str::to_string),
        archived: false,
        status: status.to_string(),
        stage: "specify".to_string(),
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
        cwd: None,
    })
}

/// 写会话父链（v51／z.A.001）：选区副会话指向父会话；父会话必须存在（不伪造孤链）。
///
/// # Errors
///
/// 会话或父会话不存在、数据库写入失败时返回 [`WhError`]。
pub fn set_session_parent(
    conn: &Connection,
    session_id: &str,
    parent_id: Option<&str>,
) -> Result<(), WhError> {
    if let Some(parent) = parent_id {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions WHERE id = ?",
                [parent],
                |row| row.get(0),
            )
            .map_err(|err| dir_err("读取父会话", err))?;
        if exists == 0 {
            return Err(WhError::new(
                ErrorCode::NotFound,
                format!("父会话不存在：{parent}"),
            ));
        }
    }
    let updated = conn
        .execute(
            "UPDATE sessions SET parent_session_id = ? WHERE id = ?",
            params![parent_id, session_id],
        )
        .map_err(|err| dir_err("写会话父链", err))?;
    if updated == 0 {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}"),
        ));
    }
    Ok(())
}

/// 读会话父链（v51／z.A.001）；普通会话返回 `None`。
///
/// # Errors
///
/// 会话不存在或数据库读取失败时返回 [`WhError`]。
pub fn get_session_parent(conn: &Connection, session_id: &str) -> Result<Option<String>, WhError> {
    let parent: Option<Option<String>> = conn
        .query_row(
            "SELECT parent_session_id FROM sessions WHERE id = ?",
            [session_id],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            duckdb::Error::QueryReturnedNoRows => Ok(None),
            other => Err(dir_err("读会话父链", other)),
        })?;
    match parent {
        Some(parent) => Ok(parent),
        None => Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}"),
        )),
    }
}

/// 写会话 cwd（v26／T466）：`None` 或空串＝项目主目录；其余为工作区相对路径
/// （由应用层校验受管根内）。
///
/// # Errors
///
/// 会话不存在或数据库写入失败时返回 [`WhError`]。
pub fn set_session_cwd(
    conn: &Connection,
    session_id: &str,
    cwd: Option<&str>,
) -> Result<(), WhError> {
    let normalized = cwd.map(str::trim).filter(|value| !value.is_empty());
    let changed = conn
        .execute(
            "UPDATE sessions SET cwd = ? WHERE id = ?",
            params![normalized, session_id],
        )
        .map_err(|err| dir_err("写会话 cwd", err))?;
    if changed == 0 {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}"),
        ));
    }
    Ok(())
}

/// 以调用方给定的 ID 创建会话（数据集夹具/导入路径）；ID 重复即约束错误。
///
/// # Errors
///
/// ID/标题/状态为空或数据库写入失败时返回 [`WhError`]。
pub fn create_session_with_id(
    conn: &Connection,
    id: &str,
    title: &str,
    status: &str,
    now_ms: u64,
) -> Result<SessionRow, WhError> {
    if id.trim().is_empty() {
        return Err(invalid("会话 ID 不得为空"));
    }
    if title.trim().is_empty() {
        return Err(invalid("会话标题不得为空"));
    }
    if status.trim().is_empty() {
        return Err(invalid("会话状态不得为空"));
    }
    let now = i64::try_from(now_ms).map_err(|_| invalid("now_ms 超出可表示范围"))?;
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status)
         VALUES (?, ?, epoch_ms(?), epoch_ms(?), NULL, FALSE, ?)",
        params![id, title, now, now, status],
    )
    .map_err(|err| dir_err("创建会话", err))?;
    Ok(SessionRow {
        id: id.to_string(),
        title: title.to_string(),
        created_at_ms: now,
        last_active_at_ms: now,
        model: None,
        archived: false,
        status: status.to_string(),
        stage: "specify".to_string(),
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
        cwd: None,
    })
}

fn load_one(conn: &Connection, sql: &str, id: &str) -> Result<Option<SessionRow>, WhError> {
    let mut stmt = conn.prepare(sql).map_err(|err| dir_err("查询会话", err))?;
    let mut rows = stmt
        .query(params![id])
        .map_err(|err| dir_err("查询会话", err))?;
    match rows.next().map_err(|err| dir_err("查询会话", err))? {
        Some(row) => Ok(Some(
            row_to_session(row).map_err(|err| dir_err("读取会话", err))?,
        )),
        None => Ok(None),
    }
}

/// 读取单个会话；不存在返回 `None`。
///
/// # Errors
///
/// 数据库查询失败时返回 [`WhError`]。
pub fn get_session(conn: &Connection, id: &str) -> Result<Option<SessionRow>, WhError> {
    load_one(
        conn,
        &format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE id = ?"),
        id,
    )
}

/// 会话列表行数上限（列表有界，不做全量兜底）。
pub const MAX_LIST_LIMIT: usize = 1000;

/// 列出会话（元数据级行，最新在前），`include_archived` 控制是否含归档会话。
///
/// `limit` 由调用方给定并受 [`MAX_LIST_LIMIT`] 约束。
///
/// # Errors
///
/// `limit` 越界或查询失败时返回 [`WhError`]。
pub fn list_sessions(
    conn: &Connection,
    include_archived: bool,
    limit: usize,
) -> Result<Vec<SessionRow>, WhError> {
    if limit == 0 || limit > MAX_LIST_LIMIT {
        return Err(invalid(&format!(
            "list limit 须在 1..={MAX_LIST_LIMIT}，实际 {limit}"
        )));
    }
    let filter = if include_archived {
        ""
    } else {
        " WHERE archived = FALSE"
    };
    let sql = format!(
        "SELECT {SESSION_COLUMNS} FROM sessions{filter}
         ORDER BY COALESCE(pinned, FALSE) DESC, created_at DESC, id DESC LIMIT {limit}"
    );
    let mut stmt = conn.prepare(&sql).map_err(|err| dir_err("列出会话", err))?;
    let mut rows = stmt.query([]).map_err(|err| dir_err("列出会话", err))?;
    let mut sessions = Vec::new();
    while let Some(row) = rows.next().map_err(|err| dir_err("列出会话", err))? {
        sessions.push(row_to_session(row).map_err(|err| dir_err("读取会话", err))?);
    }
    Ok(sessions)
}

/// 仅未读会话（T442／FR-813；Web“按未读”视图）。
///
/// 未读判据与 `SESSION_COLUMNS` 同源：游标之后仍有事件。过滤在 SQL 层完成，
/// 先过滤再 `LIMIT`，避免已读会话占满窗口导致未读被截掉。
///
/// # Errors
///
/// `limit` 越界或查询失败时返回 [`WhError`]。
pub fn list_unread_sessions(
    conn: &Connection,
    include_archived: bool,
    limit: usize,
) -> Result<Vec<SessionRow>, WhError> {
    if limit == 0 || limit > MAX_LIST_LIMIT {
        return Err(invalid(&format!(
            "list limit 须在 1..={MAX_LIST_LIMIT}，实际 {limit}"
        )));
    }
    let unread = "(SELECT count(*) FROM events e WHERE e.session_id = sessions.id \
                  AND e.seq > COALESCE(sessions.last_read_seq, 0)) > 0";
    let filter = if include_archived {
        format!(" WHERE {unread}")
    } else {
        format!(" WHERE archived = FALSE AND {unread}")
    };
    let sql = format!(
        "SELECT {SESSION_COLUMNS} FROM sessions{filter}
         ORDER BY COALESCE(pinned, FALSE) DESC, created_at DESC, id DESC LIMIT {limit}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|err| dir_err("列出未读会话", err))?;
    let mut rows = stmt.query([]).map_err(|err| dir_err("列出未读会话", err))?;
    let mut sessions = Vec::new();
    while let Some(row) = rows.next().map_err(|err| dir_err("列出未读会话", err))? {
        sessions.push(row_to_session(row).map_err(|err| dir_err("读取会话", err))?);
    }
    Ok(sessions)
}

/// 判定给定会话中哪些存在**未结束的 turn**（活泼性，FR-813；只读）。
///
/// 判据：该会话 `TurnStarted` 的最大 `seq` 大于 `TurnFinished` 的最大 `seq`
/// （最后动作是开始而非结束）。只查询传入的 `ids`（有界），不扫全表，避免长
/// 事件表上的全量 GROUP BY（NFR-209）。
///
/// # Errors
///
/// 查询失败时返回 [`WhError`]（io_error）。
pub fn active_session_ids(
    conn: &Connection,
    ids: &[String],
) -> Result<std::collections::BTreeSet<String>, WhError> {
    let mut active = std::collections::BTreeSet::new();
    if ids.is_empty() {
        return Ok(active);
    }
    // 占位符数量由 ids 长度决定（非用户数据），值全部参数绑定（ADR-018 参数化纪律）。
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT session_id FROM events WHERE session_id IN ({placeholders}) \
         AND kind IN ('TurnStarted', 'TurnFinished') GROUP BY session_id \
         HAVING MAX(CASE WHEN kind = 'TurnStarted' THEN seq END) > \
                COALESCE(MAX(CASE WHEN kind = 'TurnFinished' THEN seq END), -1)"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|err| dir_err("准备活跃 turn 查询", err))?;
    let mut rows = stmt
        .query(params_from_iter(ids.iter()))
        .map_err(|err| dir_err("查询活跃 turn", err))?;
    while let Some(row) = rows
        .next()
        .map_err(|err| dir_err("读取活跃 turn 行", err))?
    {
        let id: String = row.get(0).map_err(|err| dir_err("读取活跃会话 ID", err))?;
        active.insert(id);
    }
    Ok(active)
}

/// 重命名会话；不存在返回 `not_found`。
///
/// # Errors
///
/// 会话不存在、标题为空或数据库更新失败时返回 [`WhError`]。
pub fn rename_session(conn: &Connection, id: &str, new_title: &str) -> Result<(), WhError> {
    if new_title.trim().is_empty() {
        return Err(invalid("会话标题不得为空"));
    }
    let affected = conn
        .execute(
            "UPDATE sessions SET title = ? WHERE id = ?",
            params![new_title, id],
        )
        .map_err(|err| dir_err("重命名会话", err))?;
    if affected == 0 {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{id}"),
        ));
    }
    Ok(())
}

/// 更新会话最近活跃时间；不存在返回 `not_found`。
///
/// # Errors
///
/// 会话不存在或数据库更新失败时返回 [`WhError`]。
pub fn touch_session(conn: &Connection, id: &str, now_ms: u64) -> Result<(), WhError> {
    let now = i64::try_from(now_ms).map_err(|_| invalid("now_ms 超出可表示范围"))?;
    let affected = conn
        .execute(
            "UPDATE sessions SET last_active_at = epoch_ms(?) WHERE id = ?",
            params![now, id],
        )
        .map_err(|err| dir_err("更新会话活跃时间", err))?;
    if affected == 0 {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{id}"),
        ));
    }
    Ok(())
}

/// 更新会话 SDD 阶段（M4/T074 状态机转换的存储原语）。
///
/// 阶段取值的合法性由调用方（`whcode-speckit::workflow::SddStage::parse`）校验，
/// 本原语只做持久化；不存在返回 `not_found`。
///
/// # Errors
///
/// 会话不存在或数据库更新失败时返回 [`WhError`]。
pub fn update_stage(conn: &Connection, id: &str, stage: &str) -> Result<(), WhError> {
    let affected = conn
        .execute(
            "UPDATE sessions SET stage = ? WHERE id = ?",
            params![stage, id],
        )
        .map_err(|err| dir_err("更新会话阶段", err))?;
    if affected == 0 {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{id}"),
        ));
    }
    Ok(())
}

/// 工作区事件游标：`events.seq` 的当前最大值；空表为 0。
///
/// 快照的 `event_cursor`（FR-314）与断线补拉（FR-605）以该值为基线。
///
/// # Errors
///
/// 数据库查询失败时返回 [`WhError`]。
pub fn event_cursor(conn: &Connection) -> Result<i64, WhError> {
    query::latest_seq(conn)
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

    #[test]
    fn create_assigns_monotonic_prefixed_ids() {
        let conn = migrated();
        let first = create_session(&conn, "一", None, "active", 1_000).expect("创建");
        let second = create_session(&conn, "二", Some("gpt-x"), "active", 2_000).expect("创建");
        assert!(first.id.starts_with("S-"), "{first:?}");
        assert!(second.id.starts_with("S-"));
        assert_ne!(first.id, second.id, "序列必须保证 ID 唯一");
        assert_eq!(first.created_at_ms, 1_000);
        assert_eq!(second.model.as_deref(), Some("gpt-x"));

        let loaded = get_session(&conn, &first.id).expect("读取").expect("存在");
        assert_eq!(loaded.title, "一");
        assert_eq!(loaded.status, "active");
        assert!(!loaded.archived);
        assert!(!loaded.pinned, "新会话默认不置顶");
    }

    /// T442／FR-813：置顶是持久组织态——置顶会话排在列表最前，取消后恢复原序。
    #[test]
    fn pinning_persists_and_orders_first() {
        let mut conn = migrated();
        let older = create_session(&conn, "旧", None, "active", 1_000).expect("创建");
        let newer = create_session(&conn, "新", None, "active", 2_000).expect("创建");
        let ordered = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(ordered[0].id, newer.id, "默认按创建时间倒序");

        assert_eq!(
            crate::set_pinned(&mut conn, &[older.id.as_str()], true, "tester").expect("置顶"),
            1
        );
        let ordered = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(ordered[0].id, older.id, "置顶会话必须排最前");
        assert!(ordered[0].pinned);
        assert!(!ordered[1].pinned);

        // 审计留痕（可逆动作同样记账）。
        let (action, detail): (String, String) = conn
            .query_row(
                "SELECT action, CAST(detail_json AS VARCHAR) FROM audit WHERE target LIKE 'sessions by id%'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("读取置顶审计");
        assert_eq!(action, "session_pin");
        // VARIANT 转 VARCHAR 的键不带引号（DuckDB 结构文本），按子串判定字段与取值。
        assert!(detail.contains("pinned"), "审计须含 pinned 字段：{detail}");
        assert!(detail.contains("true"), "审计须记录置顶取值：{detail}");

        crate::set_pinned(&mut conn, &[older.id.as_str()], false, "tester").expect("取消置顶");
        let ordered = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(ordered[0].id, newer.id, "取消置顶后恢复创建时间序");
        assert!(!ordered[1].pinned);
    }

    /// T442／FR-813：未读＝游标之后的会话事件数；标记已读推进游标，撤销回到未读。
    #[test]
    fn unread_counts_follow_read_cursor() {
        let mut conn = migrated();
        let session = create_session(&conn, "未读", None, "active", 1_000).expect("创建");
        for seq in 1..=3 {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, ?, NULL, NULL, NULL, 'TurnStarted', CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                params![seq, format!("E-{seq}"), session.id],
            )
            .expect("插入事件");
        }
        let listed = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(listed[0].unread, 3, "三条事件均未读");

        let cursor = crate::set_session_read(&mut conn, &session.id, true, "tester").expect("已读");
        assert_eq!(cursor, 3, "游标推进到最大 seq");
        let listed = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(listed[0].unread, 0, "标记已读后未读清零");

        let (action,): (String,) = conn
            .query_row(
                "SELECT action FROM audit WHERE target LIKE 'session by id%'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("已读审计");
        assert_eq!(action, "session_read_mark");

        let cursor =
            crate::set_session_read(&mut conn, &session.id, false, "tester").expect("撤销");
        assert_eq!(cursor, 0, "撤销回到未读基线");
        let listed = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(listed[0].unread, 3, "撤销后未读恢复");

        let err = crate::set_session_read(&mut conn, "S-missing", true, "tester")
            .expect_err("缺失会话必须 not_found");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    /// T442／FR-813：会话行的任务计数由读取层 join 派生（不复制任务状态）。
    #[test]
    fn session_rows_join_task_counts() {
        let conn = migrated();
        let session = create_session(&conn, "任务计数", None, "active", 1_000).expect("创建");
        for (id, status) in [
            ("T-1", "running"),
            ("T-2", "blocked"),
            ("T-3", "completed"),
            ("T-4", "pending"),
        ] {
            conn.execute(
                "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                    acceptance_json, updated_at)
                 VALUES (?, ?, '任务', 'implement', ?, NULL, '[]', current_timestamp)",
                params![id, session.id, status],
            )
            .expect("插入任务");
        }
        let listed = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(listed[0].tasks_total, 4, "任务总数含全状态");
        assert_eq!(listed[0].tasks_active, 2, "进行中＝running／ready／blocked");
        let loaded = get_session(&conn, &session.id)
            .expect("读取")
            .expect("存在");
        assert_eq!(loaded.tasks_total, 4);
        assert_eq!(loaded.tasks_active, 2);
    }

    #[test]
    fn create_rejects_empty_title_and_status() {
        let conn = migrated();
        for (title, status) in [("", "active"), ("  ", "active"), ("x", "")] {
            let err =
                create_session(&conn, title, None, status, 1).expect_err("空标题/状态必须拒绝");
            assert_eq!(err.code, ErrorCode::InvalidState);
        }
    }

    #[test]
    fn list_orders_newest_first_and_filters_archived() {
        let mut conn = migrated();
        let a = create_session(&conn, "a", None, "active", 1_000).expect("a");
        let b = create_session(&conn, "b", None, "active", 2_000).expect("b");
        crate::purge::set_archived(&mut conn, &[a.id.as_str()], true, "directory-test")
            .expect("归档");

        let visible = list_sessions(&conn, false, 10).expect("列表");
        assert_eq!(
            visible.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec![b.id.as_str()]
        );

        let all = list_sessions(&conn, true, 10).expect("含归档列表");
        assert_eq!(all.len(), 2, "归档会话须在 include_archived 时出现");
        assert_eq!(all[0].id, b.id, "最新在前");

        let err = list_sessions(&conn, true, 0).expect_err("limit=0 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = list_sessions(&conn, true, MAX_LIST_LIMIT + 1).expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    #[test]
    fn unread_sessions_filter_by_read_cursor() {
        let mut conn = migrated();
        let a = create_session(&conn, "a", None, "active", 1_000).expect("a");
        let _b = create_session(&conn, "b", None, "active", 2_000).expect("b");
        for (seq, id) in [(1_i64, "E-1"), (2_i64, "E-2")] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, ?, NULL, NULL, NULL, 'SessionStarted',
                         CAST('{}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
                params![seq, id, a.id],
            )
            .expect("插入事件");
        }
        let unread = list_unread_sessions(&conn, true, 10).expect("未读列表");
        assert_eq!(unread.len(), 1, "仅游标后有事件的会话");
        assert_eq!(unread[0].id, a.id);
        assert_eq!(unread[0].unread, 2);

        crate::purge::set_session_read(&mut conn, &a.id, true, "directory-test").expect("标记已读");
        assert!(
            list_unread_sessions(&conn, true, 10)
                .expect("未读列表")
                .is_empty(),
            "标记已读后不再出现"
        );
        let err = list_unread_sessions(&conn, true, 0).expect_err("limit=0 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    #[test]
    fn rename_and_touch_report_missing_sessions() {
        let conn = migrated();
        let s = create_session(&conn, "旧名", None, "active", 1_000).expect("创建");

        rename_session(&conn, &s.id, "新名").expect("重命名");
        let loaded = get_session(&conn, &s.id).expect("读取").expect("存在");
        assert_eq!(loaded.title, "新名");

        touch_session(&conn, &s.id, 9_000).expect("更新活跃时间");
        let loaded = get_session(&conn, &s.id).expect("读取").expect("存在");
        assert_eq!(loaded.last_active_at_ms, 9_000);

        let err = rename_session(&conn, "S-missing", "x").expect_err("缺失会话必须 not_found");
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = touch_session(&conn, "S-missing", 1).expect_err("缺失会话必须 not_found");
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = rename_session(&conn, &s.id, "  ").expect_err("空标题必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    #[test]
    fn event_cursor_reflects_max_seq() {
        let conn = migrated();
        assert_eq!(event_cursor(&conn).expect("空库游标"), 0);
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (7, 'E-7', NULL, NULL, NULL, NULL, 'SessionStarted', CAST('{}' AS JSON)::VARIANT,
                     current_timestamp, 'redacted')",
            [],
        )
        .expect("插入事件");
        assert_eq!(event_cursor(&conn).expect("游标"), 7);
    }

    #[test]
    fn active_session_ids_detects_open_turn_only() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status, stage)
             VALUES ('S-a', '活跃', current_timestamp, current_timestamp, 'active', 'specify'),
                    ('S-b', '已完成', current_timestamp, current_timestamp, 'active', 'specify')",
            [],
        )
        .expect("建会话");
        // S-a：只开始不结束 → 活跃。S-b：开始后结束 → 非活跃。
        for (seq, session, kind) in [
            (1, "S-a", "TurnStarted"),
            (2, "S-b", "TurnStarted"),
            (3, "S-b", "TurnFinished"),
        ] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, ?, NULL, NULL, NULL, ?, CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                params![seq, format!("E-{seq}"), session, kind],
            )
            .expect("插事件");
        }
        let active =
            active_session_ids(&conn, &["S-a".to_string(), "S-b".to_string()]).expect("活跃查询");
        assert!(active.contains("S-a"), "开始未结束应为活跃");
        assert!(!active.contains("S-b"), "开始后结束不应活跃");
        assert!(active_session_ids(&conn, &[]).expect("空查询").is_empty());
    }

    /// T466／FR-836＋z.A.001：副会话父链、会话 cwd 与阶段更新的读写与失败面。
    #[test]
    fn parent_cwd_and_stage_updates_roundtrip_and_fail_closed() {
        let conn = migrated();
        let parent = create_session(&conn, "父会话", None, "active", 1_000).expect("父");
        let child = create_session(&conn, "子会话", None, "active", 1_001).expect("子");

        // 父链：默认无父；设置后可读回；父会话不存在拒绝；清空回到无父。
        assert_eq!(
            get_session_parent(&conn, &child.id).expect("读父链"),
            None,
            "新建会话默认无父"
        );
        set_session_parent(&conn, &child.id, Some(&parent.id)).expect("设父");
        assert_eq!(
            get_session_parent(&conn, &child.id).expect("读父链"),
            Some(parent.id.clone())
        );
        assert_eq!(
            set_session_parent(&conn, &child.id, Some("S-missing"))
                .expect_err("父会话不存在必须拒绝")
                .code,
            ErrorCode::NotFound
        );
        set_session_parent(&conn, &child.id, None).expect("清父");
        assert_eq!(get_session_parent(&conn, &child.id).expect("读父链"), None);
        assert_eq!(
            get_session_parent(&conn, "S-missing")
                .expect_err("会话不存在必须报错")
                .code,
            ErrorCode::NotFound
        );

        // cwd：写入时裁空白；全空白等同清空；会话不存在拒绝。
        set_session_cwd(&conn, &child.id, Some("  .whcode/worktrees/3f2a  ")).expect("写 cwd");
        let loaded = get_session(&conn, &child.id)
            .expect("读会话")
            .expect("存在");
        assert_eq!(loaded.cwd.as_deref(), Some(".whcode/worktrees/3f2a"));
        set_session_cwd(&conn, &child.id, Some("   ")).expect("空白等同清空");
        let loaded = get_session(&conn, &child.id)
            .expect("读会话")
            .expect("存在");
        assert_eq!(loaded.cwd, None);
        assert_eq!(
            set_session_cwd(&conn, "S-missing", None)
                .expect_err("会话不存在必须报错")
                .code,
            ErrorCode::NotFound
        );

        // 阶段：更新后可读回；会话不存在拒绝（不得静默成功）。
        update_stage(&conn, &child.id, "plan").expect("更新阶段");
        let loaded = get_session(&conn, &child.id)
            .expect("读会话")
            .expect("存在");
        assert_eq!(loaded.stage, "plan");
        assert_eq!(
            update_stage(&conn, "S-missing", "plan")
                .expect_err("会话不存在必须报错")
                .code,
            ErrorCode::NotFound
        );
    }
}
