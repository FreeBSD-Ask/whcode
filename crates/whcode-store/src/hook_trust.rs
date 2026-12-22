//! # Hook 信任清单持久化（T449／FR-820／ADR-114 修订）
//!
//! 只存**信任绑定**：hook id 与定义指纹。信任不绑定 ID 而是绑定指纹——配置（命令／
//! matcher／事件）改动后指纹失配，加载侧自动回到未信任（配置不构成授权，改动即重新
//! 审批）。信任是工作区级安全配置，随导出（旧导出缺表按无信任导入，ADR-095）。
//!
//! 边界：
//! - **有界**：行数上限 [`MAX_TRUST_ROWS`]，超限在写入前显式拒绝；
//! - **整体替换**：`replace_all` 在一个事务内清空并重写，避免半更新；
//! - **不写审计**：审计由 `whcode-app` 的持久信任函数写入（含操作者与指纹）。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 信任清单行数上限。
pub const MAX_TRUST_ROWS: usize = 64;

/// 一行信任绑定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTrustRow {
    /// Hook ID（与配置中的 id 对应）。
    pub hook_id: String,
    /// 定义指纹（64 位小写十六进制；见 `whcode_app::hooks::HookDefinition::fingerprint`）。
    pub fingerprint: String,
}

fn trust_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(
        ErrorCode::IoError,
        format!("hook_trust {context}失败：{err}"),
    )
}

fn invalid(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 校验一行（ID 非空且有界、指纹为 64 位小写十六进制）。
fn validate_row(row: &HookTrustRow) -> Result<(), WhError> {
    let id = row.hook_id.trim();
    if id.is_empty() {
        return Err(invalid("Hook ID 不能为空"));
    }
    if id.len() > 128 {
        return Err(invalid(format!("Hook ID 超过 128 字符：{id}")));
    }
    let fingerprint = row.fingerprint.trim();
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid(format!("Hook {id} 的指纹必须是 64 位十六进制")));
    }
    Ok(())
}

/// 全量读取（按 ID 排序；清单规模有界）。
///
/// # Errors
///
/// 数据库查询失败或持久化值非法时返回 [`WhError`]。
pub fn list(conn: &Connection) -> Result<Vec<HookTrustRow>, WhError> {
    let mut statement = conn
        .prepare("SELECT hook_id, fingerprint FROM hook_trust ORDER BY hook_id")
        .map_err(|err| trust_err("读取", err))?;
    let rows = statement
        .query_map([], |row| {
            Ok(HookTrustRow {
                hook_id: row.get::<_, String>(0)?,
                fingerprint: row.get::<_, String>(1)?,
            })
        })
        .map_err(|err| trust_err("查询", err))?;
    let mut output = Vec::new();
    for row in rows {
        let mapped = row.map_err(|err| trust_err("读取行", err))?;
        validate_row(&mapped)?;
        output.push(mapped);
    }
    Ok(output)
}

/// 写入一行信任（upsert，按 ID 覆盖指纹）。
///
/// # Errors
///
/// 行非法或新增行超 [`MAX_TRUST_ROWS`] 时返回 [`WhError`]；失败不留半更新。
pub fn upsert(conn: &mut Connection, row: &HookTrustRow) -> Result<(), WhError> {
    validate_row(row)?;
    let existing = list(conn)?;
    if existing
        .iter()
        .all(|item| item.hook_id != row.hook_id.trim())
        && existing.len() >= MAX_TRUST_ROWS
    {
        return Err(invalid(format!(
            "信任清单上限 {MAX_TRUST_ROWS} 已达；未写入"
        )));
    }
    conn.execute(
        "INSERT INTO hook_trust (hook_id, fingerprint) VALUES (?, ?) \
         ON CONFLICT (hook_id) DO UPDATE SET fingerprint = excluded.fingerprint",
        params![row.hook_id.trim(), row.fingerprint.trim()],
    )
    .map(|_| ())
    .map_err(|err| trust_err("写", err))
}

/// 整体替换信任清单（事务内 DELETE＋INSERT）。
///
/// # Errors
///
/// 任一行非法、ID 重复或行数超 [`MAX_TRUST_ROWS`] 时返回 [`WhError`]；失败不留半更新。
pub fn replace_all(conn: &mut Connection, rows: &[HookTrustRow]) -> Result<(), WhError> {
    if rows.len() > MAX_TRUST_ROWS {
        return Err(invalid(format!(
            "信任清单 {} 行超过上限 {MAX_TRUST_ROWS}",
            rows.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        validate_row(row)?;
        if !seen.insert(row.hook_id.trim().to_string()) {
            return Err(invalid(format!("Hook ID 重复：{}", row.hook_id)));
        }
    }
    let tx = conn
        .transaction()
        .map_err(|err| trust_err("开始事务", err))?;
    tx.execute("DELETE FROM hook_trust", [])
        .map_err(|err| trust_err("清空信任表", err))?;
    for row in rows {
        tx.execute(
            "INSERT INTO hook_trust (hook_id, fingerprint) VALUES (?, ?)",
            params![row.hook_id.trim(), row.fingerprint.trim()],
        )
        .map_err(|err| trust_err("写入信任行", err))?;
    }
    tx.commit().map_err(|err| trust_err("提交事务", err))
}

/// 删除一行的信任；返回此前是否存在。
///
/// # Errors
///
/// 数据库删除失败时返回 [`WhError`]。
pub fn remove(conn: &mut Connection, hook_id: &str) -> Result<bool, WhError> {
    let removed = conn
        .execute(
            "DELETE FROM hook_trust WHERE hook_id = ?",
            params![hook_id.trim()],
        )
        .map_err(|err| trust_err("删除", err))?;
    Ok(removed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::apply_migrations;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn row(id: &str, fingerprint: &str) -> HookTrustRow {
        HookTrustRow {
            hook_id: id.to_string(),
            fingerprint: fingerprint.to_string(),
        }
    }

    fn fingerprint_of(index: usize) -> String {
        let hex = "0123456789abcdef";
        (0..64)
            .map(|position| hex.as_bytes()[(index + position) % 16] as char)
            .collect()
    }

    #[test]
    fn replace_all_roundtrips_and_rejects_invalid() {
        let mut conn = migrated();
        let trust = vec![row("a", &fingerprint_of(0)), row("b", &fingerprint_of(1))];
        replace_all(&mut conn, &trust).expect("写入");
        assert_eq!(list(&conn).expect("读取"), trust);

        replace_all(&mut conn, &[row("solo", &fingerprint_of(2))]).expect("替换");
        assert_eq!(
            list(&conn).expect("读取"),
            vec![row("solo", &fingerprint_of(2))]
        );

        let mut bad = row("bad", &fingerprint_of(0));
        bad.fingerprint = "xyz".to_string();
        let err = replace_all(&mut conn, &[bad]).expect_err("非十六进制指纹");
        assert_eq!(err.code, ErrorCode::InvalidState, "非十六进制指纹：{err}");
        assert_eq!(
            list(&conn).expect("读取"),
            vec![row("solo", &fingerprint_of(2))],
            "失败不得留下半更新"
        );
        let err = replace_all(
            &mut conn,
            &[row("a", &fingerprint_of(0)), row("a", &fingerprint_of(1))],
        )
        .expect_err("重复 ID");
        assert_eq!(err.code, ErrorCode::InvalidState, "重复 ID：{err}");
        let err = replace_all(&mut conn, &[row("", &fingerprint_of(0))]).expect_err("空 ID");
        assert_eq!(err.code, ErrorCode::InvalidState, "空 ID：{err}");
        let too_many: Vec<_> = (0..=MAX_TRUST_ROWS)
            .map(|i| row(&format!("t{i}"), &fingerprint_of(i)))
            .collect();
        let err = replace_all(&mut conn, &too_many).expect_err("行数上限");
        assert_eq!(err.code, ErrorCode::InvalidState, "行数上限：{err}");
    }

    #[test]
    fn upsert_overwrites_fingerprint_and_remove_reports_absence() {
        let mut conn = migrated();
        upsert(&mut conn, &row("a", &fingerprint_of(0))).expect("写入");
        upsert(&mut conn, &row("a", &fingerprint_of(3))).expect("覆盖");
        assert_eq!(
            list(&conn).expect("读取"),
            vec![row("a", &fingerprint_of(3))]
        );
        assert!(remove(&mut conn, "a").expect("删除"));
        assert!(!remove(&mut conn, "a").expect("再次删除"));
        assert!(list(&conn).expect("读取").is_empty());
    }

    #[test]
    fn upsert_rejects_overflow_without_writing() {
        let mut conn = migrated();
        for index in 0..MAX_TRUST_ROWS {
            upsert(
                &mut conn,
                &row(&format!("t{index}"), &fingerprint_of(index)),
            )
            .expect("写满");
        }
        let err = upsert(&mut conn, &row("overflow", &fingerprint_of(MAX_TRUST_ROWS)))
            .expect_err("新增超上限");
        assert_eq!(err.code, ErrorCode::InvalidState, "新增超上限：{err}");
        assert_eq!(list(&conn).expect("读取").len(), MAX_TRUST_ROWS);
        // 已存在 ID 的覆盖不受上限限制。
        upsert(&mut conn, &row("t0", &fingerprint_of(MAX_TRUST_ROWS + 1))).expect("覆盖不占新行");
        let mut expected: Vec<_> = (0..MAX_TRUST_ROWS)
            .map(|i| row(&format!("t{i}"), &fingerprint_of(i)))
            .collect();
        expected[0] = row("t0", &fingerprint_of(MAX_TRUST_ROWS + 1));
        expected.sort_by(|a, b| a.hook_id.cmp(&b.hook_id));
        assert_eq!(list(&conn).expect("读取"), expected);
    }
}
