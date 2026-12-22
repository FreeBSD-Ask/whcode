//! # 后台子代理编排状态机（T448／FR-819／ADR-111）
//!
//! 本模块只负责**语义**：任务阶段、有界上限、看门狗、取消与 join 顺序。真实子 turn
//! 的后台接线、事件镜像与 UI 徽标在后续批次完成；当前不新开线程、不触库，确保单写者
//! （ADR-001／018）与“每会话不得新增常驻线程”（NFR-211）不被破坏。
//!
//! 并发档案：`docs/analysis/subagent-orchestration-2026-12-03.md`。

use std::collections::BTreeSet;

use whcode_domain::{ErrorCode, WhError};

/// 每会话在途任务上限（ADR-052 既有硬上限）。
pub const MAX_IN_FLIGHT: usize = 2;

/// 每会话累计任务上限（含已终结；防止无界累积）。
pub const MAX_TASKS: usize = 16;

/// 子代理递归深度上限（子代理不得再 spawn）。
pub const MAX_DEPTH: u32 = 1;

/// 单条子任务提示词字符上限（超出显式拒绝，不静默截断）。
pub const MAX_PROMPT_CHARS: usize = 4000;

/// 看门狗默认时长（毫秒）。
pub const DEFAULT_WATCHDOG_MS: u64 = 120_000;

/// 看门狗硬上限（毫秒）：配置超过此值按上限钳制。
pub const MAX_WATCHDOG_MS: u64 = 600_000;

/// 任务阶段（稳定码）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentPhase {
    /// 已受理、尚未开始。
    Queued,
    /// 运行中。
    Running,
    /// 完成（成功）。
    Completed,
    /// 失败（结构化结果）。
    Failed,
    /// 看门狗到期。
    TimedOut,
    /// 取消。
    Cancelled,
    /// 父会话当前运行时登记表里已没有该后台任务（上一代运行时遗留）。
    Lost,
}

impl SubagentPhase {
    /// 稳定码（事件与 UI 共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Lost => "lost",
        }
    }

    /// 是否终态。
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::TimedOut | Self::Cancelled | Self::Lost
        )
    }
}

/// 结构化失败（不吞错、不无限重试）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentFailure {
    /// 稳定错误码。
    pub code: String,
    /// 可操作说明。
    pub message: String,
}

/// 子任务结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentResult {
    /// 成功：产出摘要（有界文本由调用方负责）。
    Completed {
        /// 摘要。
        summary: String,
    },
    /// 失败。
    Failed(SubagentFailure),
}

/// 单条子任务记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRecord {
    /// 任务 ID（会话内唯一）。
    pub id: String,
    /// 子任务提示词（≤ [`MAX_PROMPT_CHARS`]）。
    pub prompt: String,
    /// 递归深度（根代理为 1；子代理为 2 时拒绝）。
    pub depth: u32,
    /// 阶段。
    pub phase: SubagentPhase,
    /// 看门狗截止（`running` 期间存在）。
    pub deadline_ms: Option<u64>,
    /// 终态结果（仅 completed／failed）。
    pub result: Option<SubagentResult>,
    /// 是否在等待自己的后台工作（只在 `running` 阶段有意义；不是新的阶段值）。
    pub parked: bool,
}

/// join 行（按提交顺序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRow {
    /// 任务 ID。
    pub id: String,
    /// 阶段。
    pub phase: SubagentPhase,
    /// 结果（终态且成功／失败时有值）。
    pub result: Option<SubagentResult>,
    /// 是否在等待自己的后台工作（`running` 加可选字段，旧消费方忽略即按运行中处理）。
    pub parked: bool,
}

fn subagent_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

fn backpressure(message: impl Into<String>) -> WhError {
    WhError::backpressure(message)
}

/// 编排状态机（单线程独占；接线时由外层串行化）。
#[derive(Debug, Clone)]
pub struct SubagentOrchestrator {
    records: Vec<SubagentRecord>,
    max_in_flight: usize,
    watchdog_ms: u64,
}

impl Default for SubagentOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl SubagentOrchestrator {
    /// 默认配置（在途 2、看门狗 120 s）。
    #[must_use]
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            max_in_flight: MAX_IN_FLIGHT,
            watchdog_ms: DEFAULT_WATCHDOG_MS,
        }
    }

    /// 显式配置（在途上限钳到 `1..=MAX_IN_FLIGHT`；看门狗钳到 `1..=MAX_WATCHDOG_MS`）。
    #[must_use]
    pub fn with_limits(max_in_flight: usize, watchdog_ms: u64) -> Self {
        Self {
            records: Vec::new(),
            max_in_flight: max_in_flight.clamp(1, MAX_IN_FLIGHT),
            watchdog_ms: watchdog_ms.clamp(1, MAX_WATCHDOG_MS),
        }
    }

    /// 受理一个子任务；`now_ms` 仅用于记录，不启动执行。
    ///
    /// # Errors
    ///
    /// 空 ID／空提示词、提示词超限、重复 ID、深度超限返回 `invalid_state`；
    /// 在途或累计满载返回 `backpressure`（不丢弃既有任务）。
    pub fn spawn(
        &mut self,
        id: &str,
        prompt: &str,
        depth: u32,
        _now_ms: u64,
    ) -> Result<usize, WhError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(subagent_err("子任务 ID 不能为空"));
        }
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err(subagent_err("子任务提示词不能为空"));
        }
        if prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(subagent_err(format!(
                "子任务提示词超过 {MAX_PROMPT_CHARS} 字符上限"
            )));
        }
        if depth > MAX_DEPTH {
            return Err(subagent_err(format!(
                "子代理递归深度不得超过 {MAX_DEPTH}（子代理不得再 spawn）"
            )));
        }
        if self.records.iter().any(|record| record.id == id) {
            return Err(subagent_err(format!("子任务 ID 重复：{id}")));
        }
        if self.records.len() >= MAX_TASKS {
            return Err(backpressure(format!(
                "子任务累计上限 {MAX_TASKS} 已达；未接收新任务"
            )));
        }
        if self.in_flight() >= self.max_in_flight {
            return Err(backpressure(format!(
                "子任务在途上限 {} 已达；未接收新任务",
                self.max_in_flight
            )));
        }
        self.records.push(SubagentRecord {
            id: id.to_string(),
            prompt: prompt.to_string(),
            depth,
            phase: SubagentPhase::Queued,
            deadline_ms: None,
            result: None,
            parked: false,
        });
        Ok(self.records.len() - 1)
    }

    /// 标记任务开始运行并设置看门狗截止。
    ///
    /// # Errors
    ///
    /// 任务不存在、非 `queued` 阶段时返回错误。
    pub fn mark_running(&mut self, id: &str, now_ms: u64) -> Result<(), WhError> {
        let record = self
            .records
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| subagent_err(format!("子任务不存在：{id}")))?;
        if record.phase != SubagentPhase::Queued {
            return Err(subagent_err(format!(
                "子任务 {id} 非 queued 阶段（当前 {}），不能开始",
                record.phase.as_str()
            )));
        }
        record.phase = SubagentPhase::Running;
        record.deadline_ms = Some(now_ms.saturating_add(self.watchdog_ms));
        Ok(())
    }

    /// 记录终态结果。
    ///
    /// # Errors
    ///
    /// 任务不存在、非 `running`、或结果与阶段不符时返回错误；终态不可回退。
    pub fn complete(&mut self, id: &str, result: SubagentResult) -> Result<(), WhError> {
        let record = self
            .records
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| subagent_err(format!("子任务不存在：{id}")))?;
        if record.phase != SubagentPhase::Running {
            return Err(subagent_err(format!(
                "子任务 {id} 非 running 阶段（当前 {}），不能完成",
                record.phase.as_str()
            )));
        }
        record.phase = match result {
            SubagentResult::Completed { .. } => SubagentPhase::Completed,
            SubagentResult::Failed(_) => SubagentPhase::Failed,
        };
        record.deadline_ms = None;
        record.result = Some(result);
        record.parked = false;
        Ok(())
    }

    /// 标记运行中的任务是否在等待自己的后台工作（`parked`）。
    ///
    /// `parked` 不是新的阶段值：阶段仍是 `running`，在途计数不变。旧消费方忽略该字段即按
    /// 运行中处理。
    ///
    /// # Errors
    ///
    /// 任务不存在或不是 `running` 阶段时返回错误。
    pub fn mark_parked(&mut self, id: &str, parked: bool) -> Result<(), WhError> {
        let record = self
            .records
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| subagent_err(format!("子任务不存在：{id}")))?;
        if record.phase != SubagentPhase::Running {
            return Err(subagent_err(format!(
                "子任务 {id} 非 running 阶段（当前 {}），不能设置 parked",
                record.phase.as_str()
            )));
        }
        record.parked = parked;
        Ok(())
    }

    /// 把当前运行时登记表里已不存在的运行中任务判为 `lost`（上一代运行时遗留），
    /// 返回被标记的任务 ID（按提交顺序）。
    ///
    /// `alive` 是父会话当前运行时仍登记的后台任务 ID 集合；只影响 `running` 记录，
    /// 已终结记录保持原终态。`lost` 是终态，立即释放槽位。
    pub fn mark_orphans_lost(&mut self, alive: &BTreeSet<String>) -> Vec<String> {
        let mut lost = Vec::new();
        for record in &mut self.records {
            if record.phase != SubagentPhase::Running || alive.contains(&record.id) {
                continue;
            }
            record.phase = SubagentPhase::Lost;
            record.deadline_ms = None;
            record.parked = false;
            record.result = Some(SubagentResult::Failed(SubagentFailure {
                code: "subagent_lost".to_string(),
                message: "父会话当前运行时登记表里已没有该后台任务".to_string(),
            }));
            lost.push(record.id.clone());
        }
        lost
    }

    /// 看门狗推进：把到达截止时间的 `running` 任务置 `timed_out`，返回被终止的任务 ID
    /// （按提交顺序）。
    pub fn tick(&mut self, now_ms: u64) -> Vec<String> {
        let mut timed_out = Vec::new();
        for record in &mut self.records {
            if record.phase != SubagentPhase::Running {
                continue;
            }
            if record
                .deadline_ms
                .is_some_and(|deadline| now_ms >= deadline)
            {
                record.phase = SubagentPhase::TimedOut;
                record.deadline_ms = None;
                record.parked = false;
                timed_out.push(record.id.clone());
            }
        }
        timed_out
    }

    /// 取消所有未终结任务（父作用域取消），返回被取消的任务 ID（按提交顺序）。
    pub fn cancel_all(&mut self) -> Vec<String> {
        let mut cancelled = Vec::new();
        for record in &mut self.records {
            if record.phase.is_terminal() {
                continue;
            }
            record.phase = SubagentPhase::Cancelled;
            record.deadline_ms = None;
            record.parked = false;
            cancelled.push(record.id.clone());
        }
        cancelled
    }

    /// 在途任务数（queued＋running）。
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.records
            .iter()
            .filter(|record| !record.phase.is_terminal())
            .count()
    }

    /// 累计任务数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// 是否没有任务。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// join：按提交顺序返回全部行；`pending` 为尚未终结的数量。
    #[must_use]
    pub fn join(&self) -> (Vec<JoinRow>, usize) {
        let rows = self
            .records
            .iter()
            .map(|record| JoinRow {
                id: record.id.clone(),
                phase: record.phase,
                result: record.result.clone(),
                parked: record.parked,
            })
            .collect();
        (rows, self.in_flight())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_is_bounded_by_in_flight_and_total() {
        let mut orchestrator = SubagentOrchestrator::new();
        assert!(orchestrator.spawn("a", "探索模块", 1, 0).is_ok());
        assert!(orchestrator.spawn("b", "整理测试", 1, 0).is_ok());
        let err = orchestrator
            .spawn("c", "第三路", 1, 0)
            .expect_err("在途上限必须拒绝");
        assert_eq!(err.code, ErrorCode::Backpressure);
        assert!(err.retryable);

        // 完结一个后槽位释放；累计上限仍生效。
        orchestrator.mark_running("a", 0).expect("开始");
        orchestrator
            .complete(
                "a",
                SubagentResult::Completed {
                    summary: "ok".to_string(),
                },
            )
            .expect("完成");
        assert!(orchestrator.spawn("c", "第三路", 1, 0).is_ok());

        let mut orchestrator = SubagentOrchestrator::new();
        for index in 0..MAX_TASKS {
            let id = format!("t-{index}");
            orchestrator
                .spawn(&id, "任务", 1, 0)
                .unwrap_or_else(|err| panic!("第 {index} 条应受理：{err}"));
            orchestrator.mark_running(&id, 0).expect("开始");
            orchestrator
                .complete(
                    &id,
                    SubagentResult::Completed {
                        summary: String::new(),
                    },
                )
                .expect("完成");
        }
        assert_eq!(orchestrator.len(), MAX_TASKS);
        let err = orchestrator
            .spawn("overflow", "任务", 1, 0)
            .expect_err("累计上限必须拒绝");
        assert_eq!(err.code, ErrorCode::Backpressure);
    }

    #[test]
    fn spawn_rejects_duplicate_depth_and_invalid_prompt() {
        let mut orchestrator = SubagentOrchestrator::new();
        orchestrator.spawn("a", "任务", 1, 0).expect("受理");
        assert_eq!(
            orchestrator
                .spawn("a", "任务", 1, 0)
                .expect_err("重复 ID")
                .code,
            ErrorCode::InvalidState,
            "重复 ID"
        );
        assert_eq!(
            orchestrator
                .spawn("b", "任务", MAX_DEPTH + 1, 0)
                .expect_err("深度超限")
                .code,
            ErrorCode::InvalidState,
            "深度超限"
        );
        assert!(orchestrator.spawn("c", "   ", 1, 0).is_err(), "空提示词");
        assert!(orchestrator.spawn("", "任务", 1, 0).is_err(), "空 ID");
        assert_eq!(
            orchestrator
                .spawn("d", &"x".repeat(MAX_PROMPT_CHARS + 1), 1, 0)
                .expect_err("提示词超限")
                .code,
            ErrorCode::InvalidState,
            "提示词超限"
        );
    }

    #[test]
    fn watchdog_times_out_running_and_join_keeps_order() {
        let mut orchestrator = SubagentOrchestrator::with_limits(2, 100);
        orchestrator.spawn("a", "任务 A", 1, 0).expect("受理");
        orchestrator.spawn("b", "任务 B", 1, 0).expect("受理");
        orchestrator.mark_running("a", 0).expect("开始 A");
        orchestrator.mark_running("b", 0).expect("开始 B");

        assert!(orchestrator.tick(99).is_empty(), "未到截止不终止");
        let timed_out = orchestrator.tick(100);
        assert_eq!(timed_out, vec!["a".to_string(), "b".to_string()]);

        // 终态不可回退。
        assert!(orchestrator.mark_running("a", 200).is_err());
        assert!(
            orchestrator
                .complete(
                    "a",
                    SubagentResult::Completed {
                        summary: "late".to_string()
                    }
                )
                .is_err(),
            "超时后不得再完成"
        );

        let (rows, pending) = orchestrator.join();
        assert_eq!(pending, 0);
        assert_eq!(rows[0].id, "a");
        assert_eq!(rows[1].id, "b");
        assert!(rows.iter().all(|row| row.phase == SubagentPhase::TimedOut));
    }

    #[test]
    fn cancel_all_marks_unfinished_and_keeps_terminal_results() {
        let mut orchestrator = SubagentOrchestrator::new();
        orchestrator.spawn("a", "任务 A", 1, 0).expect("受理");
        orchestrator.spawn("b", "任务 B", 1, 0).expect("受理");
        orchestrator.mark_running("a", 0).expect("开始");
        orchestrator
            .complete(
                "a",
                SubagentResult::Failed(SubagentFailure {
                    code: "provider_error".to_string(),
                    message: "上游失败".to_string(),
                }),
            )
            .expect("失败终结");

        let cancelled = orchestrator.cancel_all();
        assert_eq!(cancelled, vec!["b".to_string()], "已终结任务不重复取消");
        let (rows, pending) = orchestrator.join();
        assert_eq!(pending, 0);
        assert_eq!(rows[0].phase, SubagentPhase::Failed);
        assert_eq!(rows[1].phase, SubagentPhase::Cancelled);
    }

    #[test]
    fn state_codes_are_stable() {
        assert_eq!(SubagentPhase::Queued.as_str(), "queued");
        assert_eq!(SubagentPhase::Running.as_str(), "running");
        assert_eq!(SubagentPhase::Completed.as_str(), "completed");
        assert_eq!(SubagentPhase::Failed.as_str(), "failed");
        assert_eq!(SubagentPhase::TimedOut.as_str(), "timed_out");
        assert_eq!(SubagentPhase::Cancelled.as_str(), "cancelled");
        assert_eq!(SubagentPhase::Lost.as_str(), "lost");
        assert!(SubagentPhase::Lost.is_terminal());
    }

    #[test]
    fn parked_is_running_only_and_clears_on_completion() {
        let mut orchestrator = SubagentOrchestrator::new();
        orchestrator.spawn("a", "探索", 1, 0).expect("受理");
        assert!(
            orchestrator.mark_parked("a", true).is_err(),
            "排队阶段不能 parked"
        );
        orchestrator.mark_running("a", 0).expect("开始");
        orchestrator.mark_parked("a", true).expect("等待后台");
        assert_eq!(orchestrator.in_flight(), 1, "parked 不改变在途计数");
        let (rows, _) = orchestrator.join();
        assert!(rows[0].parked, "join 行带 parked 字段");
        assert_eq!(rows[0].phase, SubagentPhase::Running);

        orchestrator
            .complete(
                "a",
                SubagentResult::Completed {
                    summary: "ok".to_string(),
                },
            )
            .expect("完成");
        let (rows, _) = orchestrator.join();
        assert!(!rows[0].parked, "终态清除 parked");
        assert!(orchestrator.mark_parked("a", true).is_err(), "终态不可再设");
    }

    #[test]
    fn orphans_are_lost_and_release_slots() {
        let mut orchestrator = SubagentOrchestrator::new();
        orchestrator.spawn("a", "保留", 1, 0).expect("受理");
        orchestrator.spawn("b", "遗留", 1, 0).expect("受理");
        orchestrator.mark_running("a", 0).expect("开始 a");
        orchestrator.mark_running("b", 0).expect("开始 b");
        orchestrator.mark_parked("b", true).expect("b 等待中");

        let alive: BTreeSet<String> = ["a".to_string()].into_iter().collect();
        assert_eq!(orchestrator.mark_orphans_lost(&alive), vec!["b"]);
        assert_eq!(orchestrator.in_flight(), 1, "lost 是终态，释放槽位");
        let (rows, _) = orchestrator.join();
        let lost = rows.iter().find(|row| row.id == "b").expect("b 行");
        assert_eq!(lost.phase, SubagentPhase::Lost);
        assert!(!lost.parked);
        assert!(matches!(
            &lost.result,
            Some(SubagentResult::Failed(failure)) if failure.code == "subagent_lost"
        ));
        assert!(
            orchestrator.mark_orphans_lost(&alive).is_empty(),
            "已判 lost 的不重复处理"
        );
    }
}
