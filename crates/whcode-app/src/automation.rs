//! # 自动化与定时任务调度状态机（T450／FR-821／ADR-106）
//!
//! 只做**语义**：任务定义、到期判定、幂等键、重试上限与空闲时段门控。不创建线程、
//! 不常驻轮询——调用方（serve 循环／前端刷新）显式 `tick`；无到期任务时零开销。
//!
//! 关键口径：
//! - **幂等**：同一任务同一时间槽只产出一次，`idempotency_key = <task>:<slot>`；
//! - **有界**：任务数 ≤ [`MAX_TASKS`]，单次 `tick` 产出 ≤ [`WAKEUP_BUDGET`]；
//! - **空闲时段**：`idle_only` 任务仅在调用方声明空闲时触发；
//! - **重试上限**：连续失败达到 `max_retries` 自动停用；成功清零；
//! - **撤销**：停用/移除立即生效；重新启用跳过积压槽，不补跑历史。

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};

/// 任务总数上限。
pub const MAX_TASKS: usize = 16;

/// 单次 `tick` 的最大产出数（唤醒预算）。
pub const WAKEUP_BUDGET: usize = 4;

/// 单任务重试上限（连续失败次数）。
pub const MAX_RETRIES: u32 = 3;

/// 单条提示字符上限（与 store 侧同值；ADR-117）。
pub const MAX_PROMPT_CHARS: usize = 4000;

/// 任务定义（添加时冻结）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationTaskSpec {
    /// 任务 ID（唯一）。
    pub id: String,
    /// 间隔（毫秒，> 0）。
    pub interval_ms: u64,
    /// 首次到期时间（毫秒时间戳）。
    pub first_run_ms: u64,
    /// 是否仅在空闲时段运行。
    pub idle_only: bool,
    /// 连续失败上限（1..=[`MAX_RETRIES`]）。
    pub max_retries: u32,
    /// 到期后执行的提示（T450／ADR-117；空＝尚无动作，不伪造）。
    pub prompt: String,
}

/// 任务运行态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationTask {
    /// 定义。
    pub spec: AutomationTaskSpec,
    /// 是否启用。
    pub enabled: bool,
    /// 已产出的最后时间槽（防重复）。
    pub last_slot: Option<u64>,
    /// 连续失败次数。
    pub attempts: u32,
}

/// 一次到期产出（幂等键稳定）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSlot {
    /// 任务 ID。
    pub task_id: String,
    /// 时间槽序号（从 0 起）。
    pub slot: u64,
    /// 幂等键（`<task>:<slot>`）。
    pub idempotency_key: String,
}

/// 一次执行结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// 成功：清零连续失败计数。
    Succeeded,
    /// 失败：累计；达到上限自动停用。
    Failed,
}

fn automation_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 调度器（单线程独占；调用方串行化）。
#[derive(Debug, Clone)]
pub struct AutomationScheduler {
    tasks: Vec<AutomationTask>,
    wakeup_budget: usize,
}

impl Default for AutomationScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl AutomationScheduler {
    /// 默认配置（唤醒预算 4）。
    #[must_use]
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            wakeup_budget: WAKEUP_BUDGET,
        }
    }

    /// 显式唤醒预算（钳到 `1..=WAKEUP_BUDGET`）。
    #[must_use]
    pub fn with_budget(wakeup_budget: usize) -> Self {
        Self {
            tasks: Vec::new(),
            wakeup_budget: wakeup_budget.clamp(1, WAKEUP_BUDGET),
        }
    }

    /// 覆盖唤醒预算（钳制到 `1..=[WAKEUP_BUDGET]`）；供 serve 按可用 turn 槽位认领，
    /// 避免认领多于派发而漏投（ADR-119）。
    pub fn set_budget(&mut self, wakeup_budget: usize) {
        self.wakeup_budget = wakeup_budget.clamp(1, WAKEUP_BUDGET);
    }

    /// 添加任务。
    ///
    /// # Errors
    ///
    /// 空 ID／重复 ID、间隔为 0、重试上限越界或任务数满载时返回错误。
    pub fn add(&mut self, mut spec: AutomationTaskSpec) -> Result<(), WhError> {
        let id = spec.id.trim().to_string();
        if id.is_empty() {
            return Err(automation_err("任务 ID 不能为空"));
        }
        if spec.interval_ms == 0 {
            return Err(automation_err("任务间隔必须大于 0"));
        }
        if spec.max_retries == 0 || spec.max_retries > MAX_RETRIES {
            return Err(automation_err(format!(
                "重试上限必须在 1..={MAX_RETRIES} 之间"
            )));
        }
        if spec.prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(automation_err(format!(
                "任务提示超过 {MAX_PROMPT_CHARS} 字符"
            )));
        }
        if self.tasks.iter().any(|task| task.spec.id == id) {
            return Err(automation_err(format!("任务 ID 重复：{id}")));
        }
        if self.tasks.len() >= MAX_TASKS {
            return Err(automation_err(format!(
                "任务总数上限 {MAX_TASKS} 已达；未接收新任务"
            )));
        }
        spec.id = id;
        self.tasks.push(AutomationTask {
            spec,
            enabled: true,
            last_slot: None,
            attempts: 0,
        });
        Ok(())
    }

    /// 启用/停用任务。重新启用时跳过积压槽（不补跑历史）。
    ///
    /// # Errors
    ///
    /// 任务不存在时返回错误。
    pub fn set_enabled(&mut self, id: &str, enabled: bool, now_ms: u64) -> Result<(), WhError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|task| task.spec.id == id)
            .ok_or_else(|| automation_err(format!("任务不存在：{id}")))?;
        task.enabled = enabled;
        if enabled {
            task.attempts = 0;
            task.last_slot = current_slot(&task.spec, now_ms);
        }
        Ok(())
    }

    /// 移除任务；返回是否存在。
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|task| task.spec.id != id);
        self.tasks.len() != before
    }

    /// 推进一步：返回本次到期的槽位（按任务添加顺序，受唤醒预算约束）。
    ///
    /// `idle` 由调用方判定（无交互、无运行中 turn 等）；`idle_only` 任务只在
    /// `idle = true` 时触发。重复调用同一 `now_ms` 不会重复产出。
    pub fn tick(&mut self, now_ms: u64, idle: bool) -> Vec<DueSlot> {
        let mut due = Vec::new();
        for task in &mut self.tasks {
            if due.len() >= self.wakeup_budget {
                break;
            }
            if !task.enabled {
                continue;
            }
            if task.spec.idle_only && !idle {
                continue;
            }
            let Some(slot) = current_slot(&task.spec, now_ms) else {
                continue;
            };
            if task.last_slot.is_some_and(|last| slot <= last) {
                continue;
            }
            task.last_slot = Some(slot);
            due.push(DueSlot {
                task_id: task.spec.id.clone(),
                slot,
                idempotency_key: format!("{}:{slot}", task.spec.id),
            });
        }
        due
    }

    /// 记录一次执行结果：失败累计，达到上限自动停用；成功清零。
    ///
    /// # Errors
    ///
    /// 任务不存在时返回错误。
    pub fn complete(&mut self, id: &str, outcome: RunOutcome) -> Result<(), WhError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|task| task.spec.id == id)
            .ok_or_else(|| automation_err(format!("任务不存在：{id}")))?;
        match outcome {
            RunOutcome::Succeeded => task.attempts = 0,
            RunOutcome::Failed => {
                task.attempts = task.attempts.saturating_add(1);
                if task.attempts >= task.spec.max_retries {
                    task.enabled = false;
                }
            }
        }
        Ok(())
    }

    /// 任务视图（只读，按添加顺序）。
    #[must_use]
    pub fn tasks(&self) -> &[AutomationTask] {
        &self.tasks
    }

    /// 任务数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    /// 是否没有任务。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// 从任务集合恢复调度器（校验上限、ID 唯一性与字段范围）。
    ///
    /// 重启后的任务以持久化状态（启用位、最后时间槽、连续失败计数）原样恢复；
    /// 重新启用跳过积压的语义由 [`AutomationScheduler::set_enabled`] 保证。
    ///
    /// # Errors
    ///
    /// 任务超 [`MAX_TASKS`]、ID 为空/重复、间隔为 0 或重试上限越界时返回 [`WhError`]。
    pub fn restore(tasks: impl IntoIterator<Item = AutomationTask>) -> Result<Self, WhError> {
        let mut scheduler = Self::new();
        for task in tasks {
            if scheduler.tasks.len() >= MAX_TASKS {
                return Err(automation_err(format!(
                    "任务总数上限 {MAX_TASKS} 已达；未接收历史任务"
                )));
            }
            let id = task.spec.id.trim().to_string();
            if id.is_empty() {
                return Err(automation_err("任务 ID 不能为空"));
            }
            if scheduler
                .tasks
                .iter()
                .any(|existing| existing.spec.id == id)
            {
                return Err(automation_err(format!("任务 ID 重复：{id}")));
            }
            if task.spec.interval_ms == 0 {
                return Err(automation_err("任务间隔必须大于 0"));
            }
            if task.spec.max_retries == 0 || task.spec.max_retries > MAX_RETRIES {
                return Err(automation_err(format!(
                    "重试上限必须在 1..={MAX_RETRIES} 之间"
                )));
            }
            if task.spec.prompt.chars().count() > MAX_PROMPT_CHARS {
                return Err(automation_err(format!(
                    "任务提示超过 {MAX_PROMPT_CHARS} 字符"
                )));
            }
            let mut spec = task.spec.clone();
            spec.id = id;
            scheduler.tasks.push(AutomationTask { spec, ..task });
        }
        Ok(scheduler)
    }
}

/// 从数据库加载调度器（持久化配置与恢复状态）。
///
/// # Errors
///
/// 数据库读取、持久化值损坏或恢复校验失败时返回 [`WhError`]。
pub fn load(conn: &Connection) -> Result<AutomationScheduler, WhError> {
    let tasks = whcode_store::automation::list(conn)?
        .into_iter()
        .map(|row| AutomationTask {
            spec: AutomationTaskSpec {
                id: row.id,
                interval_ms: row.interval_ms,
                first_run_ms: row.first_run_ms,
                idle_only: row.idle_only,
                max_retries: row.max_retries,
                prompt: row.prompt,
            },
            enabled: row.enabled,
            last_slot: row.last_slot,
            attempts: row.attempts,
        });
    AutomationScheduler::restore(tasks)
}

/// 保存调度器（事务整体替换，保持有界）。
///
/// # Errors
///
/// 任务校验失败或数据库写入失败时返回 [`WhError`]。
pub fn persist(conn: &mut Connection, scheduler: &AutomationScheduler) -> Result<(), WhError> {
    let rows: Vec<whcode_store::automation::AutomationRow> = scheduler
        .tasks()
        .iter()
        .map(|task| whcode_store::automation::AutomationRow {
            id: task.spec.id.clone(),
            interval_ms: task.spec.interval_ms,
            first_run_ms: task.spec.first_run_ms,
            idle_only: task.spec.idle_only,
            max_retries: task.spec.max_retries,
            prompt: task.spec.prompt.clone(),
            enabled: task.enabled,
            last_slot: task.last_slot,
            attempts: task.attempts,
        })
        .collect();
    whcode_store::automation::replace_all(conn, &rows)
}

/// 加载 → 取到期 → 执行回调 → 记录结果 → 持久化；返回本次产出槽位。
///
/// 调用方（serve 循环／前端刷新）显式驱动，本函数不建线程、不轮询。回调按产出顺序
/// 串行执行（单写者语义），拿到槽位与该任务的完整定义（含提示词，见 ADR-117）；
/// [`RunOutcome`] 决定重试计数与自动停用。执行结果与 `last_slot` 在同一次持久化中
/// 落库，重启后同一槽位不会重复产出。
///
/// # Errors
///
/// 加载、校验或持久化失败时返回 [`WhError`]；回调本身不返回错误（失败即
/// [`RunOutcome::Failed`]，由调度器累计）。
pub fn run_due<F>(
    conn: &mut Connection,
    now_ms: u64,
    idle: bool,
    mut execute: F,
) -> Result<Vec<DueSlot>, WhError>
where
    F: FnMut(&DueSlot, &AutomationTaskSpec) -> RunOutcome,
{
    // 委托给认领/完成两段（ADR-119）：执行与结果仍按产出顺序串行，语义与历史一致。
    let claims = claim_due(conn, now_ms, idle, WAKEUP_BUDGET)?;
    for (slot, spec) in &claims {
        let outcome = execute(slot, spec);
        complete_due(conn, &slot.task_id, outcome)?;
    }
    Ok(claims.into_iter().map(|(slot, _)| slot).collect())
}

/// 认领本次到期槽位并**立即持久化推进 `last_slot`**（认领即消费，跨重启不重复），
/// 但**不**记录执行结果——结果由 [`complete_due`] 在后台执行完成后落库。
///
/// 与 [`run_due`] 共用幂等键（`<task>:<slot>`）与唤醒预算（[`WAKEUP_BUDGET`]）。
/// 把“到期判定与持久化”从“执行与完成”分离，使 serve 循环能异步派发：Reactor
/// 的 timer 事件在循环内认领槽位，实际 turn 交 Active Object worker（ADR-119），
/// 循环不阻塞、不重复产出。
///
/// 返回认领槽位与对应任务定义快照（含提示词）。
///
/// # Errors
///
/// 加载、校验、持久化或到期任务缺失时返回 [`WhError`]；回调不在调用方（由
/// [`complete_due`] 异步完成）。
pub fn claim_due(
    conn: &mut Connection,
    now_ms: u64,
    idle: bool,
    wakeup_budget: usize,
) -> Result<Vec<(DueSlot, AutomationTaskSpec)>, WhError> {
    let mut scheduler = load(conn)?;
    scheduler.set_budget(wakeup_budget);
    let due = scheduler.tick(now_ms, idle);
    if due.is_empty() {
        return Ok(Vec::new());
    }
    // 先推进并落 `last_slot` 再返回：认领即消费，即便后续派发或完成失败也不会重复产出。
    persist(conn, &scheduler)?;
    due.iter()
        .map(|slot| {
            scheduler
                .tasks()
                .iter()
                .find(|task| task.spec.id == slot.task_id)
                .map(|task| (slot.clone(), task.spec.clone()))
                .ok_or_else(|| automation_err(format!("到期任务不存在：{}", slot.task_id)))
        })
        .collect()
}

/// 后台执行完成后记录一次结果（成功清零、失败累计、达上限停用）并持久化。
///
/// 由 serve 循环在 Active Object worker 完成后调用（worker panic／完成通道断开按
/// [`RunOutcome::Failed`]）。只更新目标任务的 `attempts`／`enabled` 并重跑一次
/// `replace_all`，不重算到期槽位（认领时已消费）。
///
/// # Errors
///
/// 加载、任务不存在或持久化失败时返回 [`WhError`]。
pub fn complete_due(
    conn: &mut Connection,
    task_id: &str,
    outcome: RunOutcome,
) -> Result<(), WhError> {
    let mut scheduler = load(conn)?;
    scheduler.complete(task_id, outcome)?;
    persist(conn, &scheduler)
}

/// 当前时间槽：未到首次时间返回 `None`；否则 `(now - first_run) / interval`。
fn current_slot(spec: &AutomationTaskSpec, now_ms: u64) -> Option<u64> {
    if now_ms < spec.first_run_ms {
        return None;
    }
    Some((now_ms - spec.first_run_ms) / spec.interval_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use duckdb::Connection;

    fn spec(id: &str, interval_ms: u64, first_run_ms: u64) -> AutomationTaskSpec {
        AutomationTaskSpec {
            id: id.to_string(),
            interval_ms,
            first_run_ms,
            idle_only: false,
            max_retries: 2,
            prompt: String::new(),
        }
    }

    #[test]
    fn tick_is_idempotent_per_slot_and_key_is_stable() {
        let mut scheduler = AutomationScheduler::new();
        scheduler.add(spec("nightly", 1_000, 1_000)).expect("添加");
        assert!(scheduler.tick(999, false).is_empty(), "未到首次时间");
        let first = scheduler.tick(1_000, false);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].idempotency_key, "nightly:0");
        assert!(
            scheduler.tick(1_000, false).is_empty(),
            "同一时间槽必须幂等"
        );
        assert!(
            scheduler.tick(1_500, false).is_empty(),
            "同一槽内重复推进不得重复产出"
        );
        let second = scheduler.tick(2_000, false);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].idempotency_key, "nightly:1");
    }

    #[test]
    fn wakeup_budget_bounds_each_tick_and_resumes_next_tick() {
        let mut scheduler = AutomationScheduler::with_budget(2);
        for index in 0..5 {
            scheduler
                .add(spec(&format!("t{index}"), 1_000, 0))
                .expect("添加");
        }
        let first = scheduler.tick(0, false);
        assert_eq!(first.len(), 2, "单次最多 2 个产出");
        let second = scheduler.tick(0, false);
        assert_eq!(second.len(), 2);
        let third = scheduler.tick(0, false);
        assert_eq!(third.len(), 1, "剩余任务在后续 tick 继续");
        assert!(scheduler.tick(0, false).is_empty());
    }

    #[test]
    fn idle_only_tasks_wait_for_idle_window() {
        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                idle_only: true,
                ..spec("cleanup", 1_000, 0)
            })
            .expect("添加");
        assert!(scheduler.tick(5_000, false).is_empty(), "忙碌时不触发");
        let due = scheduler.tick(5_000, true);
        assert_eq!(due.len(), 1, "空闲时补一个最新槽");
        assert!(scheduler.tick(5_000, true).is_empty(), "重复推进幂等");
    }

    #[test]
    fn retries_are_capped_and_success_resets() {
        let mut scheduler = AutomationScheduler::new();
        scheduler.add(spec("job", 1_000, 0)).expect("添加");
        scheduler.tick(0, false);
        scheduler.complete("job", RunOutcome::Failed).expect("失败");
        scheduler.complete("job", RunOutcome::Failed).expect("失败");
        let task = &scheduler.tasks()[0];
        assert!(!task.enabled, "达到重试上限必须停用");
        assert_eq!(task.attempts, 2);
        assert!(scheduler.tick(10_000, false).is_empty(), "停用后不再触发");

        // 重新启用跳过积压；成功清零计数。
        scheduler.set_enabled("job", true, 10_000).expect("启用");
        assert!(scheduler.tick(10_000, false).is_empty(), "不得补跑积压槽");
        scheduler
            .complete("job", RunOutcome::Succeeded)
            .expect("成功");
        assert_eq!(scheduler.tasks()[0].attempts, 0);
    }

    #[test]
    fn disable_and_remove_take_effect_immediately() {
        let mut scheduler = AutomationScheduler::new();
        scheduler.add(spec("a", 1_000, 0)).expect("添加");
        scheduler.add(spec("b", 1_000, 0)).expect("添加");
        scheduler.set_enabled("a", false, 0).expect("停用");
        let due = scheduler.tick(0, false);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].task_id, "b");
        assert!(scheduler.remove("b"));
        assert!(scheduler.tick(10_000, false).is_empty());
        assert_eq!(scheduler.len(), 1);
    }

    #[test]
    fn add_rejects_invalid_and_overflow() {
        let mut scheduler = AutomationScheduler::new();
        assert!(scheduler.add(spec("", 1_000, 0)).is_err(), "空 ID");
        assert!(scheduler.add(spec("x", 0, 0)).is_err(), "间隔 0");
        assert!(
            scheduler
                .add(AutomationTaskSpec {
                    max_retries: MAX_RETRIES + 1,
                    ..spec("y", 1_000, 0)
                })
                .is_err(),
            "重试上限越界"
        );
        assert!(
            scheduler
                .add(AutomationTaskSpec {
                    prompt: "x".repeat(MAX_PROMPT_CHARS + 1),
                    ..spec("p", 1_000, 0)
                })
                .is_err(),
            "提示超长"
        );
        scheduler.add(spec("a", 1_000, 0)).expect("添加");
        assert!(scheduler.add(spec("a", 1_000, 0)).is_err(), "重复 ID");
        for index in 1..MAX_TASKS {
            scheduler
                .add(spec(&format!("t{index}"), 1_000, 0))
                .expect("添加到上限");
        }
        assert!(
            scheduler.add(spec("overflow", 1_000, 0)).is_err(),
            "任务总数上限"
        );
    }

    #[test]
    fn persist_roundtrips_through_the_store() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");

        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                prompt: "夜巡".to_string(),
                ..spec("nightly", 1_000, 0)
            })
            .expect("添加");
        scheduler.tick(2_000, false);
        persist(&mut conn, &scheduler).expect("写入");

        let restored = load(&conn).expect("读取");
        assert_eq!(restored.tasks().len(), 1);
        assert_eq!(restored.tasks()[0].spec.id, "nightly");
        assert_eq!(
            restored.tasks()[0].spec.prompt,
            "夜巡",
            "提示须随持久化保真"
        );
        assert_eq!(
            restored.tasks()[0].last_slot,
            scheduler.tasks()[0].last_slot
        );
    }

    #[test]
    fn restore_rejects_overflow_duplicate_and_invalid_specs() {
        assert!(
            AutomationScheduler::restore(Vec::new()).is_ok(),
            "空调度器可恢复"
        );
        let duplicate = vec![
            AutomationTask {
                spec: spec("dup", 1_000, 0),
                enabled: true,
                last_slot: None,
                attempts: 0,
            },
            AutomationTask {
                spec: spec("dup", 2_000, 0),
                enabled: true,
                last_slot: None,
                attempts: 0,
            },
        ];
        assert!(
            AutomationScheduler::restore(duplicate).is_err(),
            "重复 ID 必须拒绝"
        );
        let too_many = (0..=MAX_TASKS)
            .map(|index| AutomationTask {
                spec: spec(&format!("t{index}"), 1_000, 0),
                enabled: true,
                last_slot: None,
                attempts: 0,
            })
            .collect::<Vec<_>>();
        assert!(
            AutomationScheduler::restore(too_many).is_err(),
            "超过总数上限必须拒绝"
        );
    }

    #[test]
    fn run_due_executes_once_per_slot_across_reloads() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let mut scheduler = AutomationScheduler::new();
        scheduler.add(spec("job", 1_000, 0)).expect("添加");
        persist(&mut conn, &scheduler).expect("写入");

        let mut calls = 0;
        let due = run_due(&mut conn, 0, true, |_slot, task| {
            assert_eq!(task.id, "job");
            calls += 1;
            RunOutcome::Succeeded
        })
        .expect("首次驱动");
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].idempotency_key, "job:0");
        assert_eq!(calls, 1);

        // 同槽再次驱动：从库重载后仍幂等，不重复执行（重复投递的安全边界）。
        let due = run_due(&mut conn, 0, true, |_slot, _task| {
            calls += 1;
            RunOutcome::Succeeded
        })
        .expect("再次驱动");
        assert!(due.is_empty(), "同一槽位不得重复产出");
        assert_eq!(calls, 1);

        // 下一槽恢复产出。
        let due = run_due(&mut conn, 1_000, true, |_slot, _task| {
            calls += 1;
            RunOutcome::Succeeded
        })
        .expect("下一槽");
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].idempotency_key, "job:1");
    }

    #[test]
    fn run_due_persists_failure_and_auto_disable() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                max_retries: 1,
                ..spec("job", 1_000, 0)
            })
            .expect("添加");
        persist(&mut conn, &scheduler).expect("写入");

        let due = run_due(&mut conn, 0, true, |_slot, _task| RunOutcome::Failed).expect("驱动");
        assert_eq!(due.len(), 1);
        let reloaded = load(&conn).expect("重载");
        assert!(!reloaded.tasks()[0].enabled, "达到重试上限必须停用");
        assert_eq!(reloaded.tasks()[0].attempts, 1);
        assert!(
            run_due(&mut conn, 5_000, true, |_slot, _task| RunOutcome::Failed)
                .expect("停用后驱动")
                .is_empty(),
            "停用后不得再产出"
        );
    }

    #[test]
    fn run_due_delivers_prompt_to_executor() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                prompt: "巡检并汇报".to_string(),
                ..spec("job", 1_000, 0)
            })
            .expect("添加");
        persist(&mut conn, &scheduler).expect("写入");

        // 模拟执行侧：拿到提示即视为已投递提示 turn（空串＝尚无动作）。
        let mut delivered = String::new();
        run_due(&mut conn, 0, true, |_slot, task| {
            assert_eq!(task.prompt, "巡检并汇报");
            delivered = task.prompt.clone();
            RunOutcome::Succeeded
        })
        .expect("驱动");
        assert_eq!(delivered, "巡检并汇报", "提示必须随槽位送达执行侧");
    }

    /// ADR-119：认领即消费——`claim_due` 推进并落 `last_slot`、跨重载不重复，认领返回
    /// 任务定义快照（含提示），且**不**推进 `attempts`（运行态由 `complete_due` 负责）。
    #[test]
    fn claim_due_consumes_slot_without_advancing_attempts_and_returns_spec() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                prompt: "巡检".to_string(),
                ..spec("job", 1_000, 0)
            })
            .expect("添加");
        persist(&mut conn, &scheduler).expect("写入");

        let claims = claim_due(&mut conn, 0, true, WAKEUP_BUDGET).expect("认领");
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].0.idempotency_key, "job:0");
        assert_eq!(claims[0].1.prompt, "巡检", "认领须带出提示");

        // 认领不推进 attempts（异步完成前不动运行态）。
        let after_claim = load(&conn).expect("重载");
        assert_eq!(after_claim.tasks()[0].attempts, 0, "认领不得改动 attempts");

        // 同槽二次认领：跨重载仍幂等，不再产出。
        assert!(
            claim_due(&mut conn, 0, true, WAKEUP_BUDGET)
                .expect("二次认领")
                .is_empty(),
            "认领即消费"
        );
    }

    /// ADR-119：`complete_due` 按结果落库——失败累计、达上限自动停用并持久化；成功清零。
    #[test]
    fn complete_due_records_outcome_persists_failure_disable() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let mut scheduler = AutomationScheduler::new();
        scheduler.add(spec("job", 1_000, 0)).expect("添加"); // max_retries=2
        persist(&mut conn, &scheduler).expect("写入");

        complete_due(&mut conn, "job", RunOutcome::Failed).expect("失败1");
        assert_eq!(load(&conn).expect("重载").tasks()[0].attempts, 1);
        complete_due(&mut conn, "job", RunOutcome::Failed).expect("失败2");
        let done = load(&conn).expect("重载");
        let done = &done.tasks()[0];
        assert_eq!(done.attempts, 2, "累计达上限");
        assert!(!done.enabled, "达上限自动停用");

        complete_due(&mut conn, "job", RunOutcome::Succeeded).expect("成功");
        let revived = load(&conn).expect("重载");
        let revived = &revived.tasks()[0];
        assert_eq!(revived.attempts, 0, "成功清零");
        assert!(!revived.enabled, "成功不自动重新启用（需显式 set_enabled）");
    }
}
