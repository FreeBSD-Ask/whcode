//! GUI 设置面板定时任务只读状态来源（T450／FR-821）。
//!
//! 装配根职责：复用 `prepare_frontend` 共享的工作区连接（互斥串行化），经
//! [`whcode_app::automation::load`] 读出持久化任务，映射为展示行（`has_prompt`
//! 只记录“是否已有提示”，不含提示正文）。本模块**只读**：不调度、不 tick、不写库，
//! 与 CUI `automation list`／Web `GET /api/automation` 同口径。

use std::sync::{Arc, Mutex};

use duckdb::Connection;
use whcode_domain::WhError;
use whcode_gui::{AutomationSource, AutomationTaskRow};

/// 工作区定时任务只读状态来源（与视图数据源、Hook 来源共用同一条工作区连接）。
pub(crate) struct WorkspaceAutomationSource {
    /// 工作区数据库连接（经互斥锁串行化；装配根唯一连接纪律不变）。
    connection: Arc<Mutex<Connection>>,
}

impl WorkspaceAutomationSource {
    /// 以共享连接构造（库已在装配根打开；本模块不打开库、不新建连接）。
    pub(crate) fn new(connection: Arc<Mutex<Connection>>) -> Self {
        Self { connection }
    }
}

impl AutomationSource for WorkspaceAutomationSource {
    fn tasks(&self) -> Result<Vec<AutomationTaskRow>, WhError> {
        // 锁不可用（持有线程已中断）必须显式报错，不伪造空列表。
        let connection = self.connection.lock().map_err(|_| {
            WhError::invalid_state("工作区数据库连接锁不可用（持有线程已中断），无法读取定时任务")
        })?;
        // 纯读：load 只做 SELECT 与恢复校验，不写库、不推进调度器。
        let scheduler = whcode_app::automation::load(&connection)?;
        Ok(scheduler
            .tasks()
            .iter()
            .map(|task| AutomationTaskRow {
                id: task.spec.id.clone(),
                enabled: task.enabled,
                interval_ms: task.spec.interval_ms,
                idle_only: task.spec.idle_only,
                max_retries: task.spec.max_retries,
                has_prompt: !task.spec.prompt.is_empty(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::sync::MutexExt as _;

    fn migrated_connection() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn source(connection: &Arc<Mutex<Connection>>) -> WorkspaceAutomationSource {
        WorkspaceAutomationSource::new(Arc::clone(connection))
    }

    /// 插一条合法任务（含提示正文）并校验展示行字段（提示正文不进行）。
    fn insert_task(connection: &Connection, id: &str, prompt: &str, enabled: bool) {
        connection
            .execute(
                "INSERT INTO automation_tasks
                    (id, interval_ms, first_run_ms, idle_only, max_retries, prompt,
                     enabled, last_slot, attempts)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                duckdb::params![
                    id,
                    3_000_i64,
                    1_000_i64,
                    false,
                    2_i64,
                    prompt,
                    enabled,
                    Option::<i64>::None,
                    0_i64,
                ],
            )
            .expect("插入任务");
    }

    /// 有任务：返回一行且字段正确；空目录：空列表；坏持久化值：显式报错。
    #[test]
    fn automation_source_reads_tasks_only_without_prompt_body() {
        let connection = Arc::new(Mutex::new(migrated_connection()));
        {
            let guard = connection.lock_or_recover();
            insert_task(&guard, "nightly", "夜巡提示", true);
            insert_task(&guard, "quiet", "", false);
        }

        let rows = source(&connection).tasks().expect("读取任务");
        assert_eq!(rows.len(), 2, "两条任务全量列出");
        let nightly = rows
            .iter()
            .find(|row| row.id == "nightly")
            .expect("nightly");
        assert!(nightly.enabled, "启用位如实反映");
        assert_eq!(nightly.interval_ms, 3_000);
        assert!(!nightly.idle_only);
        assert_eq!(nightly.max_retries, 2);
        assert!(nightly.has_prompt, "有提示即标记");
        let quiet = rows.iter().find(|row| row.id == "quiet").expect("quiet");
        assert!(!quiet.enabled, "停用位如实反映");
        assert!(!quiet.has_prompt, "空提示不得伪装成有提示");
        // 展示行不含任何提示正文字段（类型层面已排除；此断言锁定 id 列不含正文泄漏）。
        assert!(
            rows.iter().all(|row| !row.id.contains("夜巡")),
            "展示行只含 ID／数值字段，不含提示正文"
        );

        // 空目录（无任务）：正确的空，不是缺数据。
        let empty = Arc::new(Mutex::new(migrated_connection()));
        assert!(
            source(&empty).tasks().expect("读取空工作区").is_empty(),
            "无任务应为空列表"
        );

        // 坏持久化值（行数超应用上限 16，库侧无行数 CHECK）：显式报错，不伪造空列表。
        let broken = Arc::new(Mutex::new(migrated_connection()));
        {
            let guard = broken.lock_or_recover();
            for index in 0..=whcode_app::automation::MAX_TASKS {
                insert_task(&guard, &format!("job{index}"), "", true);
            }
        }
        let err = source(&broken).tasks().expect_err("坏持久化值必须显式报错");
        assert!(
            err.message.contains("上限"),
            "错误须说明持久化值校验失败（实际：{err}）"
        );

        // 锁不可用：显式报错（持有线程已中断场景用 poison 模拟）。
        let poisoned = Arc::new(Mutex::new(migrated_connection()));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = poisoned.lock_or_recover();
            panic!("poison the lock");
        }))
        .expect_err("应 panic 以投毒");
        let err = source(&poisoned).tasks().expect_err("锁不可用必须显式报错");
        assert!(
            err.message.contains("锁不可用"),
            "错误须说明连接锁不可用（实际：{err}）"
        );
    }
}
