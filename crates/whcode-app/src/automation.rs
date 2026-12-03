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

use whcode_domain::{ErrorCode, WhError};

/// 任务总数上限。
pub const MAX_TASKS: usize = 16;

/// 单次 `tick` 的最大产出数（唤醒预算）。
pub const WAKEUP_BUDGET: usize = 4;

/// 单任务重试上限（连续失败次数）。
pub const MAX_RETRIES: u32 = 3;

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

    fn spec(id: &str, interval_ms: u64, first_run_ms: u64) -> AutomationTaskSpec {
        AutomationTaskSpec {
            id: id.to_string(),
            interval_ms,
            first_run_ms,
            idle_only: false,
            max_retries: 2,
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
}
