//! # 会话级 Prompt Snapshot（z.A.005／FR-810）
//!
//! 每个会话至多一行：记录冻结的领先 system 消息与适用的 provider／model。
//! 无行表示“无快照”（历史会话、compaction 成功后、读取失败均落此态）。
//! 本模块只提供存储原语；读取失败由调用方按“无快照”处理，不得阻断会话恢复。
//!
//! 设计依据：4.2.0 基线 z.A.005 的 prompt-snapshot 规格。本库独立成表而非复用会话条目表：会话条目
//! 表在 WHCode 的语义是“会话生命周期记录”，快照是“可丢弃的缓存提示”，
//! 混表会让清理与导出边界变模糊。
//!
//! 上限：单会话 system 正文上限 [`MAX_SNAPSHOT_BYTES`]，超出显式拒绝——快照是
//! 有界缓存，不是无界累积。截断不安全（半截 system 会改变协议语义），因此只拒绝。

use duckdb::{Connection, OptionalExt, params};
use whcode_domain::{ErrorCode, WhError};

/// 单会话快照 JSON 的字节上限（64 KiB）。
///
/// 口径：领先 system 消息只含静态段（工具契约、技能摘要 ≤10 条、记忆索引等），
/// 动态公告（MCP 状态、计划模式引导）按上游设计不进入快照，见
/// `crates/whcode-app/src/prompt_snapshot.rs`。64 KiB 是这些静态段合计的宽松上界；
/// 超出说明上下文组装混入了动态内容，属缺陷，必须显式暴露而不是静默截断。
pub const MAX_SNAPSHOT_BYTES: usize = 64 * 1024;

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
            format!("会话不存在，Prompt Snapshot 未执行：{session_id}"),
        ));
    }
    Ok(())
}

/// 已持久化的 Prompt Snapshot（`system_json` 列为 VARIANT，读取时显式转 JSON 文本，由调用方解析／序列化）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSnapshotRow {
    /// 会话标识。
    pub session_id: String,
    /// Prompt Snapshot 来源的 provider 名称。
    pub provider: String,
    /// Prompt Snapshot 来源的 model 标识。
    pub model: String,
    /// 系统消息的 JSON 文本（列类型为 VARIANT，读取时 `CAST(CAST(system_json AS JSON) AS VARCHAR)`）。
    pub system_json: String,
}

/// 读取会话的 Prompt Snapshot；无行返回 `None`。读取失败返回错误，由调用方决定降级。
pub fn load_prompt_snapshot(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<PromptSnapshotRow>, WhError> {
    conn.query_row(
        "SELECT session_id, provider, model, CAST(CAST(system_json AS JSON) AS VARCHAR)
         FROM session_prompt_snapshots WHERE session_id = ?",
        params![session_id],
        |row| {
            Ok(PromptSnapshotRow {
                session_id: row.get(0)?,
                provider: row.get(1)?,
                model: row.get(2)?,
                system_json: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|err| db_err("读取 Prompt Snapshot", err))
}

/// 覆写会话的 Prompt Snapshot（provider／model／system_json）。
///
/// # Errors
///
/// 会话不存在（`NotFound`）、`system_json` 超出 [`MAX_SNAPSHOT_BYTES`]
/// （`InvalidState`）、存储失败（`Internal`）。
pub fn save_prompt_snapshot(
    conn: &mut Connection,
    session_id: &str,
    provider: &str,
    model: &str,
    system_json: &str,
) -> Result<(), WhError> {
    // 上限先于任何写：拒绝而不是截断，避免写入语义不完整的 system。
    if system_json.len() > MAX_SNAPSHOT_BYTES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!(
                "Prompt Snapshot 正文 {} 字节超上限 {}；快照只应含静态 system 段",
                system_json.len(),
                MAX_SNAPSHOT_BYTES
            ),
        ));
    }
    ensure_session(conn, session_id)?;
    conn.execute(
        "INSERT INTO session_prompt_snapshots (session_id, provider, model, system_json, updated_at)
         VALUES (?, ?, ?, CAST(? AS JSON)::VARIANT, now())
         ON CONFLICT (session_id) DO UPDATE SET
             provider = excluded.provider,
             model = excluded.model,
             system_json = excluded.system_json,
             updated_at = now()",
        params![session_id, provider, model, system_json],
    )
    .map_err(|err| db_err("写入 Prompt Snapshot", err))?;
    Ok(())
}

/// 清除会话的 Prompt Snapshot（compaction 成功后调用）。返回是否确实删除了一行。
///
/// 会话不存在时同样返回 `NotFound`：与 [`save_prompt_snapshot`] 同口径，
/// 避免调用方把“会话已删除”误当成“快照已清”。
pub fn clear_prompt_snapshot(conn: &mut Connection, session_id: &str) -> Result<bool, WhError> {
    ensure_session(conn, session_id)?;
    let removed = conn
        .execute(
            "DELETE FROM session_prompt_snapshots WHERE session_id = ?",
            params![session_id],
        )
        .map_err(|err| db_err("清除 Prompt Snapshot", err))?;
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

    #[test]
    fn prompt_snapshot_roundtrip_and_clear() {
        let mut conn = migrated();
        let session = create_session(&conn, "ps", None, "active", 1_000).expect("创建");
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_none(),
            "新会话必须无快照（正确的缺席）"
        );

        let body = r#"[{"role":"system","content":"frozen"}]"#;
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", body).expect("保存");
        let row = load_prompt_snapshot(&conn, &session.id)
            .expect("读取")
            .expect("存在");
        assert_eq!(row.provider, "p");
        assert_eq!(row.model, "m");
        let got: serde_json::Value = serde_json::from_str(&row.system_json).expect("JSON");
        let want: serde_json::Value = serde_json::from_str(body).expect("JSON");
        assert_eq!(got, want);

        // 覆写：同一会话只有一行，写入即替换。
        save_prompt_snapshot(
            &mut conn,
            &session.id,
            "p2",
            "m2",
            r#"[{"role":"system","content":"v2"}]"#,
        )
        .expect("覆写");
        let row = load_prompt_snapshot(&conn, &session.id)
            .expect("读取")
            .expect("存在");
        assert_eq!(row.provider, "p2");
        let rows: i64 = conn
            .query_row(
                "SELECT count(*) FROM session_prompt_snapshots WHERE session_id = ?",
                params![session.id.clone()],
                |r| r.get(0),
            )
            .expect("计数");
        assert_eq!(rows, 1, "覆写不得产生第二行");

        assert!(clear_prompt_snapshot(&mut conn, &session.id).expect("清除"));
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_none()
        );
        assert!(
            !clear_prompt_snapshot(&mut conn, &session.id).expect("重复清除"),
            "重复清除是 no-op，不是错误"
        );
    }

    #[test]
    fn save_rejects_missing_session_and_oversized_body() {
        let mut conn = migrated();
        let err = save_prompt_snapshot(&mut conn, "S-missing", "p", "m", "[]")
            .expect_err("缺失会话必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);

        let session = create_session(&conn, "ps-big", None, "active", 1_000).expect("创建");
        let oversized = format!("[\"{}\"]", "x".repeat(MAX_SNAPSHOT_BYTES));
        let err = save_prompt_snapshot(&mut conn, &session.id, "p", "m", &oversized)
            .expect_err("超上限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_none(),
            "被拒绝的写入不得留下任何行"
        );

        // 边界：恰好等于上限的正文允许写入（上限是闭区间）。
        let exact = format!(r#"["{}"]"#, "x".repeat(MAX_SNAPSHOT_BYTES - 4));
        assert_eq!(exact.len(), MAX_SNAPSHOT_BYTES);
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", &exact).expect("边界值必须接受");
    }

    /// 无外键（v50）：直接删会话不会失败，快照行会留成孤儿；清理顺序由 `purge` 清单负责。
    ///
    /// 本表在迁移 0050 去掉了外键：DuckDB 的外键检查不认本事务已删的子行，带快照的
    /// 会话无法在单个事务内清理。代价是漏删不会由数据库兜底，故用本用例固化两条边界：
    /// 无外键时删父行成功且保留子行；按清单先删子行再删父行则无残留。
    #[test]
    fn deleting_session_without_clearing_snapshot_leaves_orphan_row() {
        let mut conn = migrated();
        let session = create_session(&conn, "ps-nofk", None, "active", 1_000).expect("创建");
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", "[]").expect("保存");

        // 无外键：直接删会话成功，快照行保留（孤儿）——数据库不再拦住顺序错误。
        conn.execute(
            "DELETE FROM sessions WHERE id = ?",
            params![session.id.clone()],
        )
        .expect("无外键时直接删除会话不得被拒绝");
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_some(),
            "未先删快照时父行删除不连带子行；该孤儿只能由清理清单避免"
        );

        // 正确顺序：先删快照再删会话，清理后无残留。
        let session = create_session(&conn, "ps-nofk-clean", None, "active", 1_000).expect("创建");
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", "[]").expect("保存");
        clear_prompt_snapshot(&mut conn, &session.id).expect("清除");
        conn.execute(
            "DELETE FROM sessions WHERE id = ?",
            params![session.id.clone()],
        )
        .expect("清除后删除会话必须成功");
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_none(),
            "按清单顺序清理后不得留下快照行"
        );
    }

    /// 事务内先删子表再删父表必须成功。
    ///
    /// 历史背景：v50 曾以本用例验证“外键检查不认本事务已删子行”；迁移 0050 去掉
    /// 外键后，顺序责任移到 `purge` 的显式清单，本用例保留为“单个事务内按
    /// 子表 → sessions 顺序删除仍可提交”的回归。
    #[test]
    fn deleting_child_then_parent_inside_one_transaction_succeeds() {
        let mut conn = migrated();
        let session = create_session(&conn, "ps-tx", None, "active", 1_000).expect("创建");
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", "[]").expect("保存");

        let tx = conn.transaction().expect("开启事务");
        tx.execute(
            "DELETE FROM session_prompt_snapshots WHERE session_id = ?",
            params![session.id.clone()],
        )
        .expect("事务内删除子表行");
        tx.execute(
            "DELETE FROM sessions WHERE id = ?",
            params![session.id.clone()],
        )
        .expect("事务内删除父表行（子行已删）");
        tx.commit().expect("提交");
    }
}
