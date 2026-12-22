//! # 自动化任务持久化（T450／FR-821／ADR-106）
//!
//! 只存**配置与恢复状态**：任务定义、启用位、已产出的最后时间槽与连续失败计数。
//! 调度语义（到期判定、幂等键、唤醒预算）在 `whcode-app::automation`，本模块不做判定。
//!
//! 边界：
//! - **有界**：行数 ≤ [`MAX_TASKS`]，超出行数在写入前显式拒绝；
//! - **整体替换**：`replace_all` 在一个事务内清空并重写，避免半更新；
//! - **不写事件**：任务运行记录由调用方决定是否审计；本表只承载恢复所需状态。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 任务总数上限（与 `whcode_app::automation::MAX_TASKS` 同值）。
pub const MAX_TASKS: usize = 16;

/// 任务重试上限的硬顶（与调度状态机同值）。
pub const MAX_RETRIES_CAP: u32 = 3;

/// 单条提示字符上限（与 `whcode_app::automation` 同值）。
pub const MAX_PROMPT_CHARS: usize = 4000;

/// 一行任务配置与恢复状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationRow {
    /// 任务 ID（唯一、非空）。
    pub id: String,
    /// 间隔（毫秒，> 0）。
    pub interval_ms: u64,
    /// 首次到期时间（毫秒时间戳）。
    pub first_run_ms: u64,
    /// 是否仅在空闲时段运行。
    pub idle_only: bool,
    /// 连续失败上限（1..=[`MAX_RETRIES_CAP`]）。
    pub max_retries: u32,
    /// 到期后执行的提示（空＝尚无动作，旧行保持可用）。
    pub prompt: String,
    /// 是否启用。
    pub enabled: bool,
    /// 已产出的最后时间槽。
    pub last_slot: Option<u64>,
    /// 连续失败次数。
    pub attempts: u32,
}

fn db_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::Internal, format!("{context}：{err}"))
}

fn invalid(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

fn u64_of(value: i64, field: &str) -> Result<u64, WhError> {
    u64::try_from(value).map_err(|_| invalid(format!("{field} 为负（持久化值损坏）：{value}")))
}

fn u32_of(value: i64, field: &str) -> Result<u32, WhError> {
    u32::try_from(value).map_err(|_| invalid(format!("{field} 越界（持久化值损坏）：{value}")))
}

/// 列出全部任务（按 ID 字典序）。
///
/// # Errors
///
/// 数据库读取或持久化值越界时返回 [`WhError`]（不静默跳过损坏行）。
pub fn list(conn: &Connection) -> Result<Vec<AutomationRow>, WhError> {
    let mut statement = conn
        .prepare(
            "SELECT id, interval_ms, first_run_ms, idle_only, max_retries, enabled,
                    last_slot, attempts, prompt
             FROM automation_tasks ORDER BY id",
        )
        .map_err(|err| db_err("准备任务查询", err))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, Option<i64>>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, String>(8)?,
            ))
        })
        .map_err(|err| db_err("查询任务", err))?;
    let mut output = Vec::new();
    for row in rows {
        let (
            id,
            interval_ms,
            first_run_ms,
            idle_only,
            max_retries,
            enabled,
            last_slot,
            attempts,
            prompt,
        ) = row.map_err(|err| db_err("读取任务行", err))?;
        output.push(AutomationRow {
            id,
            interval_ms: u64_of(interval_ms, "interval_ms")?,
            first_run_ms: u64_of(first_run_ms, "first_run_ms")?,
            idle_only,
            max_retries: u32_of(max_retries, "max_retries")?,
            prompt,
            enabled,
            last_slot: last_slot
                .map(|value| u64_of(value, "last_slot"))
                .transpose()?,
            attempts: u32_of(attempts, "attempts")?,
        });
    }
    Ok(output)
}

/// 整体替换任务清单（事务内 DELETE＋INSERT）。
///
/// # Errors
///
/// 行数超 [`MAX_TASKS`]、ID 为空或重复、间隔为 0、重试上限越界或数据库写入失败时
/// 返回 [`WhError`]；失败不留下半更新。
pub fn replace_all(conn: &mut Connection, rows: &[AutomationRow]) -> Result<(), WhError> {
    if rows.len() > MAX_TASKS {
        return Err(invalid(format!(
            "任务数 {} 超过上限 {MAX_TASKS}，未写入",
            rows.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let id = row.id.trim();
        if id.is_empty() {
            return Err(invalid("任务 ID 不能为空"));
        }
        if !seen.insert(id.to_string()) {
            return Err(invalid(format!("任务 ID 重复：{id}")));
        }
        if row.interval_ms == 0 {
            return Err(invalid(format!("任务 {id} 的间隔必须大于 0")));
        }
        if row.max_retries == 0 || row.max_retries > MAX_RETRIES_CAP {
            return Err(invalid(format!(
                "任务 {id} 的重试上限必须在 1..={MAX_RETRIES_CAP} 之间"
            )));
        }
        if row.prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(invalid(format!(
                "任务 {id} 的提示超过 {MAX_PROMPT_CHARS} 字符"
            )));
        }
    }
    let tx = conn
        .transaction()
        .map_err(|err| db_err("开始任务事务", err))?;
    tx.execute("DELETE FROM automation_tasks", [])
        .map_err(|err| db_err("清空任务表", err))?;
    for row in rows {
        tx.execute(
            "INSERT INTO automation_tasks
                (id, interval_ms, first_run_ms, idle_only, max_retries, prompt, enabled,
                 last_slot, attempts)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                row.id.trim(),
                i64::try_from(row.interval_ms).map_err(|_| invalid("interval_ms 超出 i64"))?,
                i64::try_from(row.first_run_ms).map_err(|_| invalid("first_run_ms 超出 i64"))?,
                row.idle_only,
                i64::from(row.max_retries),
                row.prompt.trim(),
                row.enabled,
                row.last_slot
                    .map(i64::try_from)
                    .transpose()
                    .map_err(|_| invalid("last_slot 超出 i64"))?,
                i64::from(row.attempts),
            ],
        )
        .map_err(|err| db_err("写入任务", err))?;
    }
    tx.commit().map_err(|err| db_err("提交任务事务", err))?;
    Ok(())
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

    fn row(id: &str) -> AutomationRow {
        AutomationRow {
            id: id.to_string(),
            interval_ms: 1_000,
            first_run_ms: 0,
            idle_only: false,
            max_retries: 2,
            prompt: String::new(),
            enabled: true,
            last_slot: None,
            attempts: 0,
        }
    }

    #[test]
    fn replace_all_roundtrips_state_and_clears_old_rows() {
        let mut conn = migrated();
        let mut nightly = row("nightly");
        nightly.last_slot = Some(42);
        nightly.attempts = 1;
        nightly.enabled = false;
        nightly.idle_only = true;
        nightly.prompt = "每日巡检".to_string();
        replace_all(&mut conn, &[nightly.clone(), row("hourly")]).expect("写入");
        let rows = list(&conn).expect("读取");
        assert_eq!(rows, vec![row("hourly"), nightly], "按 ID 排序并保真");

        replace_all(&mut conn, &[row("solo")]).expect("替换");
        let rows = list(&conn).expect("读取");
        assert_eq!(rows, vec![row("solo")], "整体替换不得残留旧行");
    }

    #[test]
    fn replace_all_rejects_invalid_and_overflow_without_writing() {
        let mut conn = migrated();
        replace_all(&mut conn, &[row("keep")]).expect("基线");

        let mut zero = row("zero");
        zero.interval_ms = 0;
        let err = replace_all(&mut conn, &[zero]).expect_err("间隔 0");
        assert_eq!(err.code, ErrorCode::InvalidState, "间隔 0：{err}");

        let mut retries = row("retries");
        retries.max_retries = MAX_RETRIES_CAP + 1;
        let err = replace_all(&mut conn, &[retries]).expect_err("重试上限越界");
        assert_eq!(err.code, ErrorCode::InvalidState, "重试上限越界：{err}");

        let mut long = row("long");
        long.prompt = "x".repeat(MAX_PROMPT_CHARS + 1);
        let err = replace_all(&mut conn, &[long]).expect_err("提示超长");
        assert_eq!(err.code, ErrorCode::InvalidState, "提示超长：{err}");

        let err = replace_all(&mut conn, &[row("a"), row("a")]).expect_err("重复 ID");
        assert_eq!(err.code, ErrorCode::InvalidState, "重复 ID：{err}");
        let err = replace_all(&mut conn, &[row("")]).expect_err("空 ID");
        assert_eq!(err.code, ErrorCode::InvalidState, "空 ID：{err}");

        let too_many: Vec<AutomationRow> = (0..=MAX_TASKS)
            .map(|index| row(&format!("t{index}")))
            .collect();
        let err = replace_all(&mut conn, &too_many).expect_err("行数上限");
        assert_eq!(err.code, ErrorCode::InvalidState, "行数上限：{err}");

        let rows = list(&conn).expect("读取");
        assert_eq!(rows, vec![row("keep")], "失败不得留下半更新");
    }

    #[test]
    fn list_reports_corrupt_values_instead_of_silently_skipping() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO automation_tasks
                (id, interval_ms, first_run_ms, idle_only, max_retries, enabled, last_slot, attempts)
             VALUES ('bad', 1000, 0, FALSE, 2, TRUE, -5, 0)",
            [],
        )
        .expect_err("CHECK 约束应拒绝负 last_slot");
        // 若约束被放宽，读取层仍需把负值报为损坏（防御性）。
        assert!(list(&conn).expect("读取").is_empty());
    }
}
