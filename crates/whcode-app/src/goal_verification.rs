//! # Goal 验证分界与迭代归属（T447／FR-818／ADR-105）
//!
//! 对齐 4.2.0 矩阵 z.G.056 的 `docs/chat/goal-verification-divider.md`：验证是 turn 后的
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

/// 从事务日志的验证事件重建时间线（事件溯源归约器，ADR-122 §2.6）。
///
/// 按 `seq` 升序回放：每条 `GoalVerificationStarted` 经 [`VerificationTimeline::start`]（同迭代
/// 不重复建行的既有口径），每条 `GoalVerificationFinished` 据 `state` 经 `complete`／
/// `failed_closed`／`cancel` 终结。畸形事件（未知 `state`）按契约忽略，不让单条坏数据毁掉整条
/// 时间线（错误的空不静默，但也不放大）。
///
/// # Errors
///
/// 目标 ID 为空或事件与既有状态机冲突时返回 [`WhError`]。
pub fn from_events(
    target_id: &str,
    events: Vec<whcode_store::GoalVerificationEvent>,
) -> Result<VerificationTimeline, WhError> {
    let mut timeline = VerificationTimeline::new(target_id)?;
    for event in events {
        match event.kind.as_str() {
            whcode_store::GOAL_VERIFICATION_STARTED => {
                // start 复用“已有未终结迭代则复用”口径：回放天然成对（started 先于 finished）。
                timeline.start(event.anchor_turn_id.as_deref())?;
            }
            whcode_store::GOAL_VERIFICATION_FINISHED => {
                let Some(passed) = event.passed else {
                    continue;
                };
                let result = match event.state.as_deref() {
                    Some("completed") => timeline.complete(passed, None),
                    Some("failed_closed") => timeline.failed_closed(passed, None),
                    Some("cancelled") => timeline.cancel(None),
                    // 未知终态：忽略（不毁时间线；畸形由写入侧校验，回放侧保守）。
                    _ => continue,
                };
                if let Err(err) = result {
                    whcode_domain::diagnostics::emit(
                        "app",
                        &format!("验证事件回放跳过（与状态机冲突）：{err}"),
                    );
                }
            }
            _ => {}
        }
    }
    Ok(timeline)
}

/// 一次验证执行的结果（ADR-122 §2.5）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationOutcome {
    /// 本次迭代序号。
    pub iteration: u32,
    /// 是否判定通过。
    pub passed: bool,
    /// 目标是否已据此判定完成。
    pub goal_complete: bool,
    /// 本次终态。
    pub status: VerificationStatus,
}

/// 验证器后端（ADR-122 §2.3/§2.5）：用目标所附的**用户显式**验证命令，经**治理化 shell**
/// 执行器跑一次，把结果落 `GoalVerificationStarted`／`Finished` 事件（事件溯源），并据退出码
/// 更新时间线。**不开放模型合成命令**（§2.4 T4）；不在白名单／无法执行按 `failed_closed`
/// （`passed=false`，验证门 fail-closed，不伪造达成）。
///
/// # Errors
///
/// 权限拒绝、目标未设验证命令、迭代上限、事件写入失败时返回错误。
#[allow(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、会话、执行器、工作区、锚点）；收敛为参数结构体属独立重构；当前参数数未达 lint 阈值，保留 allow 以防后续扩展"
)]
pub fn run_verification(
    conn: &duckdb::Connection,
    policy: &dyn crate::authz::Policy,
    actor: &crate::authz::Actor,
    session_id: &str,
    governance: &whcode_tools::ShellGovernance,
    workspace: &std::path::Path,
    anchor_turn_id: Option<&str>,
) -> Result<VerificationOutcome, WhError> {
    use crate::authz::{Capability, require};
    use std::time::Duration;
    use whcode_tools::{
        DEFAULT_TOOL_TIMEOUT_MS, MAX_TOOL_OUTPUT_BYTES, ShellRequest, whitelist_allows,
    };

    require(policy, actor, Capability::SessionPlan)?;
    // 目标须设验证命令（用户显式给定；ADR-122 §2.1）。
    let verify = whcode_store::current_goal(conn, session_id)?
        .and_then(|(_seq, _text, _status, verify)| verify)
        .ok_or_else(|| {
            WhError::invalid_state("目标未设验证命令；先用 /goal <目标> --verify \"<命令>\" 设置")
        })?;
    let target_id = session_id.to_string();
    // 事件溯源：先重建时间线，再开始新迭代。
    let rows = whcode_store::goal_verification_rows(conn, session_id)?;
    let mut timeline = from_events(&target_id, rows)?;
    let iteration = timeline.start(anchor_turn_id)?;
    // 先落 Started（先于执行：崩溃时该迭代按未闭合处理，不伪造完成）。
    whcode_store::record_goal_verification_started(
        conn,
        session_id,
        &target_id,
        iteration,
        anchor_turn_id,
    )?;

    // 白名单治理（§2.3/§2.4 T2）：不在白名单 → failed_closed(passed=false)。
    let (state, passed, reason, exit_code): (&str, bool, Option<&str>, Option<i32>) =
        if !whitelist_allows(&governance.allowed_commands, &verify) {
            (
                "failed_closed",
                false,
                Some("验证命令不在 shell 白名单"),
                None,
            )
        } else {
            match governance.executor.execute(ShellRequest {
                script: verify.clone(),
                workdir: workspace.to_path_buf(),
                timeout: Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS),
                max_output_bytes: MAX_TOOL_OUTPUT_BYTES,
            }) {
                Err(_) => (
                    "failed_closed",
                    false,
                    Some("验证命令执行失败（执行器错误）"),
                    None,
                ),
                Ok(outcome) if outcome.timed_out => {
                    ("failed_closed", false, Some("验证命令超时被终止"), None)
                }
                Ok(outcome) => match outcome.exit_code {
                    Some(0) => ("completed", true, None, Some(0)),
                    Some(code) => ("completed", false, Some("验证命令退出码非零"), Some(code)),
                    None => (
                        "failed_closed",
                        false,
                        Some("验证命令被终止（无退出码）"),
                        None,
                    ),
                },
            }
        };

    // 更新时间线 + 落 Finished 事件。
    match state {
        "completed" => timeline.complete(passed, reason)?,
        "failed_closed" => timeline.failed_closed(passed, reason)?,
        _ => unreachable!("验证终态已由上方限定为 completed／failed_closed"),
    }
    whcode_store::record_goal_verification_finished(
        conn, session_id, &target_id, iteration, state, passed, reason, exit_code,
    )?;

    let last = timeline.entries().last();
    Ok(VerificationOutcome {
        iteration,
        passed,
        goal_complete: timeline.goal_complete(),
        status: last.map_or(VerificationStatus::Started, |entry| entry.status),
    })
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

    // ── ADR-122 后端：事件溯源重建 + 验证器后端 ───────────────────────────

    use duckdb::Connection;

    /// 测试用假执行器：返回可配置的退出码/超时，不真跑子进程（确定性）。
    struct FakeExecutor {
        exit: Option<i32>,
        timed_out: bool,
    }

    impl whcode_tools::ShellExecutor for FakeExecutor {
        fn execute(
            &self,
            _request: whcode_tools::ShellRequest,
        ) -> Result<whcode_tools::ShellOutcome, WhError> {
            Ok(whcode_tools::ShellOutcome {
                exit_code: self.exit,
                stdout_tail: String::new(),
                stderr_tail: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                timed_out: self.timed_out,
                terminate_error: None,
                readers_detached: false,
                script_hash: "fake".to_string(),
                runtime_fingerprint: "fake".to_string(),
                workdir_policy: "workspace".to_string(),
            })
        }
    }

    fn governance(
        allowed: &[&str],
        exit: Option<i32>,
        timed_out: bool,
    ) -> whcode_tools::ShellGovernance {
        whcode_tools::ShellGovernance {
            executor: std::sync::Arc::new(FakeExecutor { exit, timed_out }),
            allowed_commands: allowed.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn make_session(conn: &Connection) -> String {
        crate::new_session(
            conn,
            &crate::DefaultPolicy,
            &crate::actor_with_all_capabilities("verify-tester"),
            crate::NewSession {
                title: "验证会话".to_string(),
                model: None,
                cwd: None,
            },
            1_700_000_000_000,
        )
        .expect("会话")
        .id
    }

    fn set_goal_with_verify(conn: &Connection, session: &str, verify: &str) {
        let actor = crate::actor_with_all_capabilities("verify-tester");
        crate::goal::set(conn, &crate::DefaultPolicy, &actor, session, "完成验证目标")
            .expect("设目标");
        crate::goal::set_verify_command(conn, &crate::DefaultPolicy, &actor, session, verify)
            .expect("设验证命令");
    }

    #[test]
    fn from_events_reconstructs_timeline_in_order() {
        // 两次迭代：第一次未通过，第二次通过 → 时间线可重建、goal_complete。
        let conn = migrated();
        let session = make_session(&conn);
        set_goal_with_verify(&conn, &session, "cargo test");
        let actor = crate::actor_with_all_capabilities("verify-tester");
        let policy = crate::DefaultPolicy;
        let gov = governance(&["cargo"], Some(1), false);
        // 第一次：退出码 1（未通过）。
        let first = run_verification(
            &conn,
            &policy,
            &actor,
            &session,
            &gov,
            std::path::Path::new("."),
            None,
        )
        .expect("首次验证");
        assert!(!first.passed, "退出码非零则未通过");
        assert!(!first.goal_complete);
        // 第二次：退出码 0（通过）。
        let gov2 = governance(&["cargo"], Some(0), false);
        let second = run_verification(
            &conn,
            &policy,
            &actor,
            &session,
            &gov2,
            std::path::Path::new("."),
            None,
        )
        .expect("二次验证");
        assert!(second.passed);
        assert!(second.goal_complete, "末行 passed=true 判定完成");
        assert_eq!(second.iteration, 2, "第二次迭代推进序号");

        // 事件溯源重建：从日志重放得到与内存一致的终态。
        let rows = whcode_store::goal_verification_rows(&conn, &session).expect("读事件");
        assert_eq!(rows.len(), 4, "两迭代 ×（started+finished）");
        let rebuilt = from_events(&session, rows).expect("重建");
        assert!(rebuilt.goal_complete(), "重建时间线判定完成");
        assert_eq!(rebuilt.entries().len(), 2);
        assert_eq!(rebuilt.entries()[1].iteration, 2);
    }

    #[test]
    fn command_not_in_whitelist_fails_closed() {
        // ADR-122 §2.4 T2：命令不在白名单 → failed_closed(passed=false)，不伪造完成。
        let conn = migrated();
        let session = make_session(&conn);
        set_goal_with_verify(&conn, &session, "rm -rf /");
        let actor = crate::actor_with_all_capabilities("verify-tester");
        let policy = crate::DefaultPolicy;
        // 白名单不含 rm → 拒绝执行。
        let gov = governance(&["cargo"], Some(0), false);
        let outcome = run_verification(
            &conn,
            &policy,
            &actor,
            &session,
            &gov,
            std::path::Path::new("."),
            None,
        )
        .expect("白名单拒绝也回送结果");
        assert!(!outcome.passed, "未执行即未通过（fail-closed）");
        assert!(!outcome.goal_complete);
        assert_eq!(outcome.status, VerificationStatus::FailedClosed);
    }

    #[test]
    fn timeout_and_missing_command_are_handled() {
        // 超时 → failed_closed(passed=false)。
        let conn = migrated();
        let session = make_session(&conn);
        set_goal_with_verify(&conn, &session, "cargo test");
        let actor = crate::actor_with_all_capabilities("verify-tester");
        let policy = crate::DefaultPolicy;
        let gov = governance(&["cargo"], None, true);
        let outcome = run_verification(
            &conn,
            &policy,
            &actor,
            &session,
            &gov,
            std::path::Path::new("."),
            None,
        )
        .expect("超时回送");
        assert!(!outcome.passed);
        assert_eq!(outcome.status, VerificationStatus::FailedClosed);

        // 目标未设验证命令 → 显式错误，不静默。
        let conn2 = migrated();
        let session2 = make_session(&conn2);
        let actor2 = crate::actor_with_all_capabilities("verify-tester");
        let gov2 = governance(&["cargo"], Some(0), false);
        let err = run_verification(
            &conn2,
            &policy,
            &actor2,
            &session2,
            &gov2,
            std::path::Path::new("."),
            None,
        )
        .expect_err("无验证命令必须显式错误");
        assert!(err.message.contains("验证命令"), "{err}");
    }
}
