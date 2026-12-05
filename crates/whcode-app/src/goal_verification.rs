//! # Goal 验证分界与迭代归属（T447／FR-818／ADR-105）
//!
//! 对齐 whcode `v4.0.0` 的 `docs/chat/goal-verification-divider.md`：验证是 turn 后的
//! 合成分界，不是助手工作日志。本模块只做**状态与行身份**语义：
//!
//! - 行身份 `goal:<targetId>:iteration:<n>`：同一次迭代的 `started` 与终态更新同一行；
//! - 迭代只在 `start` 时递增；用户中断、普通 turn 与 todo 快照都不推进迭代；
//! - 终态：`completed`／`failed_closed`／`cancelled`；前两者 `passed = true` 表示目标完成，
//!   `failed_closed` 是验证器设施失败但按“失败开放”判定完成；
//! - 畸形验证结果按契约失败开放（`passed = true`），保留解析失败原因；
//! - `cancelled` 表示中断，不判定完成。
//!
//! 边界：不跑验证器、不写事件、不建线程；验证器后端与投影接线未取（登记缺口）。

use whcode_domain::{ErrorCode, WhError};

/// 保留的最大迭代数（超出后拒绝新迭代，丢弃历史不做静默回绕）。
pub const MAX_VERIFICATIONS: usize = 32;

/// 验证状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationStatus {
    /// 验证进行中。
    Started,
    /// 正常完成。
    Completed,
    /// 验证器设施失败（失败关闭／开放口径由 `passed` 决定）。
    FailedClosed,
    /// 被中断。
    Cancelled,
}

/// 一条验证分界（每次迭代一行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationEntry {
    /// 目标 ID。
    pub target_id: String,
    /// 迭代序号（从 1 起）。
    pub iteration: u32,
    /// 状态。
    pub status: VerificationStatus,
    /// 是否通过（未终结为 `None`）。
    pub passed: Option<bool>,
    /// 原因（中断、畸形或失败说明；可为空）。
    pub reason: Option<String>,
    /// 锚定的 turn ID（可选）。
    pub anchor_turn_id: Option<String>,
}

impl VerificationEntry {
    /// 行身份 `goal:<target>:iteration:<n>`。
    #[must_use]
    pub fn row_id(&self) -> String {
        format!("goal:{}:iteration:{}", self.target_id, self.iteration)
    }
}

/// 验证时间线（单会话内）。
#[derive(Debug, Clone)]
pub struct VerificationTimeline {
    target_id: String,
    entries: Vec<VerificationEntry>,
    next_iteration: u32,
}

fn verification_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

impl VerificationTimeline {
    /// 新建时间线（目标 ID 非空；迭代从 1 起）。
    ///
    /// # Errors
    ///
    /// 目标 ID 为空时返回 [`WhError`]。
    pub fn new(target_id: &str) -> Result<Self, WhError> {
        let target_id = target_id.trim();
        if target_id.is_empty() {
            return Err(verification_err("Goal 验证的目标 ID 不能为空"));
        }
        Ok(Self {
            target_id: target_id.to_string(),
            entries: Vec::new(),
            next_iteration: 1,
        })
    }

    /// 开始一次验证；已有未终结迭代时返回该迭代（不重复建行、不推进迭代）。
    ///
    /// # Errors
    ///
    /// 迭代数达到 [`MAX_VERIFICATIONS`] 时返回 [`WhError`]。
    pub fn start(&mut self, anchor_turn_id: Option<&str>) -> Result<u32, WhError> {
        if let Some(open) = self
            .entries
            .iter()
            .find(|entry| entry.status == VerificationStatus::Started && entry.passed.is_none())
        {
            return Ok(open.iteration);
        }
        if self.entries.len() >= MAX_VERIFICATIONS {
            return Err(verification_err(format!(
                "Goal 验证迭代数达到上限 {MAX_VERIFICATIONS}，未创建新迭代"
            )));
        }
        let iteration = self.next_iteration;
        self.next_iteration = self.next_iteration.saturating_add(1);
        self.entries.push(VerificationEntry {
            target_id: self.target_id.clone(),
            iteration,
            status: VerificationStatus::Started,
            passed: None,
            reason: None,
            anchor_turn_id: anchor_turn_id.map(str::to_string),
        });
        Ok(iteration)
    }

    /// 正常完成验证。
    ///
    /// # Errors
    ///
    /// 没有进行中的验证时返回 [`WhError`]。
    pub fn complete(&mut self, passed: bool, reason: Option<&str>) -> Result<(), WhError> {
        self.finish(VerificationStatus::Completed, passed, reason)
    }

    /// 验证器设施失败：`passed = true` 表示失败开放并判定完成。
    ///
    /// # Errors
    ///
    /// 没有进行中的验证时返回 [`WhError`]。
    pub fn failed_closed(&mut self, passed: bool, reason: Option<&str>) -> Result<(), WhError> {
        self.finish(VerificationStatus::FailedClosed, passed, reason)
    }

    /// 中断验证；不判定完成。
    ///
    /// # Errors
    ///
    /// 没有进行中的验证时返回 [`WhError`]。
    pub fn cancel(&mut self, reason: Option<&str>) -> Result<(), WhError> {
        self.finish(VerificationStatus::Cancelled, false, reason)
    }

    /// 畸形验证 JSON：按契约失败开放（`passed = true`），保留解析失败原因。
    ///
    /// # Errors
    ///
    /// 没有进行中的验证时返回 [`WhError`]。
    pub fn malformed(&mut self, reason: &str) -> Result<(), WhError> {
        self.finish(VerificationStatus::Completed, true, Some(reason))
    }

    /// 目标是否已判定完成：存在终态行且最后一行 `passed = true`，且无进行中验证。
    #[must_use]
    pub fn goal_complete(&self) -> bool {
        if self
            .entries
            .iter()
            .any(|entry| entry.status == VerificationStatus::Started && entry.passed.is_none())
        {
            return false;
        }
        self.entries
            .last()
            .is_some_and(|entry| entry.passed == Some(true))
    }

    /// 当前迭代序号（下一次 `start` 将使用）；无验证时为 1。
    #[must_use]
    pub fn current_iteration(&self) -> u32 {
        self.next_iteration
    }

    /// 是否已有未终结的验证。
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.status == VerificationStatus::Started && entry.passed.is_none())
    }

    /// 分界行（只读，按迭代顺序）。
    #[must_use]
    pub fn entries(&self) -> &[VerificationEntry] {
        &self.entries
    }

    fn finish(
        &mut self,
        status: VerificationStatus,
        passed: bool,
        reason: Option<&str>,
    ) -> Result<(), WhError> {
        let Some(open) = self
            .entries
            .iter_mut()
            .find(|entry| entry.status == VerificationStatus::Started && entry.passed.is_none())
        else {
            return Err(verification_err("没有进行中的 Goal 验证，无法记录终态"));
        };
        open.status = status;
        open.passed = Some(passed);
        open.reason = reason.map(str::to_string);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iteration_advances_only_on_new_start() {
        let mut timeline = VerificationTimeline::new("T-1").expect("时间线");
        let first = timeline.start(Some("turn-1")).expect("开始");
        assert_eq!(first, 1);
        assert_eq!(
            timeline.start(None).expect("重复开始"),
            1,
            "同一迭代不建新行"
        );
        assert_eq!(timeline.entries().len(), 1);
        assert_eq!(timeline.entries()[0].row_id(), "goal:T-1:iteration:1");

        timeline.complete(false, Some("未完成")).expect("完成");
        let second = timeline.start(None).expect("下次迭代");
        assert_eq!(second, 2, "只有新 start 推进迭代");
        assert_eq!(timeline.entries().len(), 2);
    }

    #[test]
    fn passed_true_completes_and_false_continues() {
        let mut timeline = VerificationTimeline::new("T-2").expect("时间线");
        timeline.start(None).expect("开始");
        timeline.complete(false, None).expect("未通过");
        assert!(!timeline.goal_complete(), "未通过则继续");

        timeline.start(None).expect("下一迭代");
        timeline.complete(true, None).expect("通过");
        assert!(timeline.goal_complete(), "通过即完成");
        assert!(!timeline.is_running());
    }

    #[test]
    fn failed_closed_fails_open_and_cancel_stays_incomplete() {
        let mut timeline = VerificationTimeline::new("T-3").expect("时间线");
        timeline.start(None).expect("开始");
        timeline
            .failed_closed(true, Some("verifier down"))
            .expect("失败开放");
        assert!(
            timeline.goal_complete(),
            "failed_closed + passed=true 判定完成"
        );
        assert_eq!(
            timeline.entries()[0].status,
            VerificationStatus::FailedClosed
        );

        let mut cancelled = VerificationTimeline::new("T-4").expect("时间线");
        cancelled.start(None).expect("开始");
        cancelled.cancel(Some("用户中断")).expect("取消");
        assert!(!cancelled.goal_complete(), "取消不判定完成");
        assert_eq!(cancelled.entries()[0].status, VerificationStatus::Cancelled);
    }

    #[test]
    fn malformed_result_fails_open_with_reason() {
        let mut timeline = VerificationTimeline::new("T-5").expect("时间线");
        timeline.start(None).expect("开始");
        timeline.malformed("验证 JSON 解析失败").expect("畸形");
        assert!(timeline.goal_complete(), "契约失败开放");
        assert_eq!(
            timeline.entries()[0].reason.as_deref(),
            Some("验证 JSON 解析失败")
        );
    }

    #[test]
    fn terminal_without_running_and_bounds_are_rejected() {
        let mut timeline = VerificationTimeline::new("T-6").expect("时间线");
        assert!(timeline.complete(true, None).is_err(), "无进行中验证");
        assert!(VerificationTimeline::new("   ").is_err(), "空目标 ID");

        for _ in 0..MAX_VERIFICATIONS {
            timeline.start(None).expect("开始");
            timeline.complete(false, None).expect("完成");
        }
        assert!(
            timeline.start(None).is_err(),
            "达到迭代上限必须拒绝而不是静默回绕"
        );
        assert_eq!(timeline.entries().len(), MAX_VERIFICATIONS);
    }
}
