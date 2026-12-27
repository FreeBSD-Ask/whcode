//! E2E 场景：工具执行与审批（005 REC-005，ZR-009）。
//!
//! 走 `run_turn_with_approval` 与真实 `InteractiveApprovals` 应答面（turn 在独立线程阻塞
//! 等待，主线程轮询 `pending()` 后投递四态答案），验证：
//! 1. 批准一次：工具执行三步登记完成、`tool_executions` 为 completed、事件无错误码；
//! 2. 拒绝：结构化失败 `permission_denied`、无登记行、turn 继续到模型收尾；
//! 3. 两种路径均成对落审批审计（asked＋decided）且判定后无残留待审批。

#[path = "e2e_support.rs"]
mod e2e_support;

use std::time::{Duration, Instant};

use e2e_support::{
    StubFactory, cleanup, context, migrated_memory, registry, request, session, tool_call_step,
    workspace_with_file,
};
use whcode_app::approval::InteractiveApprovals;
use whcode_app::turn::run_turn_with_approval;
use whcode_app::{
    ApprovalGate, ApprovalPolicy, DEFAULT_APPROVAL_WAIT_MS, DefaultPolicy,
    actor_with_all_capabilities,
};
use whcode_domain::approval::{ApprovalAnswer, ApprovalRule};
use whcode_domain::audit::CollectingAuditSink;
use whcode_llm::StubProvider;
use whcode_llm::provider::StubStep;

/// 有界轮询等待待审批请求出现；超时返回空仍由调用方断言失败。
fn wait_pending(approvals: &InteractiveApprovals) -> Vec<whcode_domain::approval::ApprovalRequest> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let pending = approvals.pending();
        if !pending.is_empty() || Instant::now() >= deadline {
            return pending;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn tool_call_requires_and_follows_interactive_approval() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-approval");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("批准后完成", "stop"),
    ]));
    let dir = workspace_with_file("e2e-approval");
    let session_id = session(&mut conn);
    let mut req = request(&session_id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let approvals = InteractiveApprovals::new();
    let conn_ref = &mut conn;
    let sink_ref = &sink;
    let approvals_ref = &approvals;
    let policy_ref = &policy;
    let actor_ref = &actor;
    let registry_ref = &registry;
    let factory_ref = &factory;
    let dir_ref = dir.as_path();
    let req_ref = &req;
    let outcome = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let ctx = context(registry_ref, factory_ref, dir_ref);
            let approval_policy = ApprovalPolicy::default()
                .with_tool_rule("read_file", ApprovalRule::Ask)
                .expect("规则合法");
            let mut gate = ApprovalGate::new(
                "e2e-approval",
                approval_policy,
                sink_ref,
                Some(approvals_ref),
                DEFAULT_APPROVAL_WAIT_MS,
            );
            run_turn_with_approval(
                conn_ref, policy_ref, actor_ref, &ctx, req_ref, None, None, &mut gate, 17,
            )
        });
        let pending = wait_pending(&approvals);
        assert_eq!(pending.len(), 1, "ask 规则必须产生一个待审批请求");
        assert_eq!(pending[0].tool, "read_file", "审批请求应对应实际工具");
        approvals
            .decide(&pending[0].id, ApprovalAnswer::Approve)
            .expect("投递批准");
        handle.join().expect("turn 线程不应 panic")
    })
    .expect("批准后 turn 应成功");

    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 2, "工具返回后必须继续下一轮");
    let (state, error_code): (String, Option<String>) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.state' AS VARCHAR),
                    CAST(CAST(payload_json AS JSON)->>'$.error_code' AS VARCHAR)
             FROM events WHERE session_id=? AND kind='ToolCallFinished' LIMIT 1",
            [&session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("工具终态事件");
    assert_eq!(state, "completed", "批准后工具应完成");
    assert_eq!(error_code, None, "成功调用不得带错误码");
    let completed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tool_executions WHERE state='completed'",
            [],
            |row| row.get(0),
        )
        .expect("登记计数");
    assert_eq!(completed, 1, "批准后必须走完三步登记");
    let records = sink.records();
    assert_eq!(records.len(), 2, "审批必须成对落 asked＋decided 审计");
    assert_eq!(approvals.pending_len(), 0, "判定后不得残留待审批");
    cleanup(&dir);
}

#[test]
fn tool_call_rejection_is_permission_denied_and_turn_continues() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-approval");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("拒绝已回填", "stop"),
    ]));
    let dir = workspace_with_file("e2e-approval-reject");
    let session_id = session(&mut conn);
    let mut req = request(&session_id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let approvals = InteractiveApprovals::new();
    let conn_ref = &mut conn;
    let sink_ref = &sink;
    let approvals_ref = &approvals;
    let policy_ref = &policy;
    let actor_ref = &actor;
    let registry_ref = &registry;
    let factory_ref = &factory;
    let dir_ref = dir.as_path();
    let req_ref = &req;
    let outcome = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let ctx = context(registry_ref, factory_ref, dir_ref);
            let approval_policy = ApprovalPolicy::default()
                .with_tool_rule("read_file", ApprovalRule::Ask)
                .expect("规则合法");
            let mut gate = ApprovalGate::new(
                "e2e-approval",
                approval_policy,
                sink_ref,
                Some(approvals_ref),
                DEFAULT_APPROVAL_WAIT_MS,
            );
            run_turn_with_approval(
                conn_ref, policy_ref, actor_ref, &ctx, req_ref, None, None, &mut gate, 19,
            )
        });
        let pending = wait_pending(&approvals);
        assert_eq!(pending.len(), 1, "ask 规则必须产生一个待审批请求");
        approvals
            .decide(&pending[0].id, ApprovalAnswer::Reject)
            .expect("投递拒绝");
        handle.join().expect("turn 线程不应 panic")
    })
    .expect("审批拒绝不得中断 turn");

    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 2, "工具失败后必须继续下一轮");
    let (state, error_code): (String, Option<String>) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.state' AS VARCHAR),
                    CAST(CAST(payload_json AS JSON)->>'$.error_code' AS VARCHAR)
             FROM events WHERE session_id=? AND kind='ToolCallFinished' LIMIT 1",
            [&session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("工具终态事件");
    assert_ne!(state, "completed", "拒绝不得记为完成");
    assert_eq!(
        error_code.as_deref(),
        Some("permission_denied"),
        "结构化错误码必须进事件"
    );
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&session_id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("被审批规则拒绝"), "回填须说明拒绝");
    let registered: i64 = conn
        .query_row("SELECT COUNT(*) FROM tool_executions", [], |row| row.get(0))
        .expect("登记计数");
    assert_eq!(registered, 0, "审批拒绝不得产生登记行");
    assert_eq!(sink.records().len(), 2, "拒绝也须成对落审批审计");
    assert_eq!(approvals.pending_len(), 0, "判定后不得残留待审批");
    cleanup(&dir);
}
