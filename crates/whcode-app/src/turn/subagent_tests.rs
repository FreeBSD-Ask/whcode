//! turn 子代理与工具搜索测试（从 `turn.rs` 的 `mod subagent_tests` 拆出，SA-002）。
//!
//! 覆盖：steer 队列、`/goal` 护栏、spawn 子代理派发意图、配额与深度上限、非法参数、
//! verify_goal 验证与工具搜索可达性／包装准入。

use super::*;
use std::collections::BTreeMap;

use serde_json::json;
use whcode_domain::{RuntimeExecutionStatus, WhError};
use whcode_tools::{TOOL_SEARCH_NAME, resolve_deferred_call};

use crate::llm::LlmContext;
use crate::llm::{ProviderFactory, ProviderRegistry};
use crate::{DefaultPolicy, NewSession, actor_with_all_capabilities, new_session};
use whcode_llm::StubProvider;
use whcode_llm::http::profile::ProviderProfile;
use whcode_llm::provider::{LlmToolCall, StubStep};
use whcode_store::apply_migrations;

struct StubFactory(StubProvider);

impl ProviderFactory for StubFactory {
    fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn whcode_llm::Provider>, WhError> {
        Ok(Box::new(self.0.clone()))
    }
}

static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn fixture(
    script: Vec<StubStep>,
) -> (
    duckdb::Connection,
    String,
    &'static std::path::PathBuf,
    LlmContext<'static>,
) {
    let conn = duckdb::Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    let id = new_session(
        &conn,
        &DefaultPolicy,
        &actor_with_all_capabilities("sub-test"),
        NewSession {
            title: "子代理测试".to_string(),
            model: None,
            cwd: None,
        },
        1_700_000_000_000,
    )
    .expect("会话")
    .id;
    let profile: ProviderProfile = serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
            "model":"test-model","auth":{"type":"none"}}"#,
    )
    .expect("剖面");
    let registry = ProviderRegistry::from_profiles(vec![profile]).expect("注册表");
    let provider = StubProvider::with_script(script);
    let factory = StubFactory(provider);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("whcode-sub-test-{}-{seq}", std::process::id()));
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let dir_checked = dir.display().to_string();
    if dir_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_checked);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("临时目录");
    let registry: &'static ProviderRegistry = Box::leak(Box::new(registry));
    let factory: &'static StubFactory = Box::leak(Box::new(factory));
    let dir: &'static std::path::PathBuf = Box::leak(Box::new(dir));
    let context = LlmContext {
        registry: Some(registry),
        registry_error: None,
        factory,
        cancel_dir: dir,
        shell: None,
        lsp: None,
        subagents: false,
        mcp_cache: None,
    };
    (conn, id, dir, context)
}

fn spawn_step(id: &str) -> StubStep {
    StubStep {
        chunks: vec!["委派".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: id.to_string(),
            name: "spawn_subagent".to_string(),
            arguments: r#"{"prompt":"子任务描述"}"#.to_string(),
            thought_signature: None,
        }],
    }
}

fn request(session_id: &str, prompt: &str, depth: u32) -> TurnRequest {
    TurnRequest {
        session_id: session_id.to_string(),
        provider: "p".to_string(),
        prompt: prompt.to_string(),
        model: None,
        max_tokens: None,
        thinking_level: None,
        request_id: None,
        iterations_limit: None,
        budget_tokens: None,
        workspace_root: None,
        depth,
        steer: None,
        attachments: Vec::new(),
        client_id: None,
        tool_search: false,
        replacement_kind: None,
    }
}

#[test]
fn steer_handle_send_rejects_empty_and_enforces_capacity() {
    let handle = crate::turn::SteerHandle::new();
    assert!(handle.send("   ").is_err(), "空白投喂须拒绝");
    for index in 0..crate::turn::STEER_QUEUE_CAPACITY {
        handle
            .send(format!("投喂-{index}"))
            .expect("容量内投喂须成功");
    }
    assert!(
        handle.send("溢出").is_err(),
        "满队列须拒绝（不阻塞、不丢弃已有）"
    );
    assert_eq!(handle.drain_one().as_deref(), Some("投喂-0"), "先入先出");
    assert!(
        handle.send("补位").is_ok(),
        "取出一条后须可再投喂（容量按当前长度）"
    );
}

#[test]
fn steer_handle_drain_one_is_empty_when_unset() {
    let handle = crate::turn::SteerHandle::new();
    assert_eq!(handle.drain_one(), None, "无投喂是正确的空，不产生事件");
}

/// T447／FR-818：`/goal` 系列绝不作为普通提示词落入模型（负极性：命令必须
/// 经命令门面处理）。护栏在解析剖面之前触发，故无需可用剖面即可断言拒绝。
#[test]
fn goal_command_is_rejected_as_prompt() {
    let (mut conn, id, _dir, context) = fixture(vec![]);
    let actor = actor_with_all_capabilities("goal-guard");
    let policy = DefaultPolicy;
    for prompt in ["/goal 完成 G4", "/target 完成 G4", "/goal resume"] {
        let err = run_turn(
            &mut conn,
            &policy,
            &actor,
            &context,
            &request(&id, prompt, 0),
            21,
        )
        .expect_err("目标命令不得作为提示词进入 turn");
        assert_eq!(
            err.code,
            whcode_domain::ErrorCode::InvalidState,
            "{prompt}：{err}"
        );
        assert!(err.message.contains("目标命令"), "{prompt}：{err}");
    }
    // 确认未产生任何对话事件：护栏在任何写入之前返回。
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id = ? AND kind = 'TurnStarted'",
            duckdb::params![id],
            |row| row.get(0),
        )
        .expect("计数");
    assert_eq!(count, 0, "目标命令被拒后不得残留对话事件");
}

#[test]
fn spawn_delegates_subagent_as_background_intent_and_parent_continues() {
    // ADR-111 v2：父 turn 不再内联跑子 turn——spawn 只登记后台派发意图（写入
    // TurnOutcome::subagent_spawns），子 turn 由 serve 循环在边界经子会话派发。
    let (mut conn, id, dir, context) = fixture(vec![
        spawn_step("call-spawn"),
        StubStep::simple("父任务完成", "stop"),
    ]);
    let actor = actor_with_all_capabilities("sub-test");
    let policy = DefaultPolicy;
    let outcome = run_turn(
        &mut conn,
        &policy,
        &actor,
        &context,
        &request(&id, "委派子任务", 0),
        21,
    )
    .expect("父 turn 完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 2, "父两轮（委派 + 收尾）");
    // 派发意图落 TurnOutcome（父不内联跑子 turn）。
    assert_eq!(outcome.subagent_spawns.len(), 1, "一个子代理派发意图");
    let spawn = &outcome.subagent_spawns[0];
    assert_eq!(spawn.parent_request_id, outcome.request_id);
    assert_eq!(spawn.parent_session, id);
    assert_eq!(spawn.tool_call_id, "call-spawn");
    assert!(
        spawn.subagent_id.ends_with("-sub-1"),
        "{}",
        spawn.subagent_id
    );
    assert_eq!(spawn.prompt, "子任务描述");
    assert_eq!(spawn.provider, "p");
    // 异步语义：父会话只落 spawn 的 ToolCallStarted（面板“运行中”），不落 queued Finished——
    // 终态由 serve 循环 join 点据子会话结果落 ToolCallFinished。
    let started_events: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallStarted'
             AND tool_call_id='call-spawn'",
            [&id],
            |row| row.get(0),
        )
        .expect("spawn 开始事件");
    assert_eq!(started_events, 1, "spawn 的 ToolCallStarted 必须落表");
    let finished_events: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallFinished'
             AND tool_call_id='call-spawn'",
            [&id],
            |row| row.get(0),
        )
        .expect("spawn 完成事件");
    assert_eq!(finished_events, 0, "父 turn 不写 spawn 终态（join 点才落）");
    // role:tool 回填告知模型子代理已登记为后台任务（不伪造已完成、不含子 turn 正文）。
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool' LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("后台"), "{tool_msg}");
    assert!(
        !tool_msg.contains("model_finished"),
        "不回填子 turn 终止态：{tool_msg}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quota_and_depth_limits_reject_structurally() {
    // 数量上限：前 2 次 spawn 登记意图，第 3、4 次 quota_exceeded（ADR-111 §2.2 每会话在途
    // ≤2；此处父 turn 内 per-turn 上限 MAX_SUBAGENTS_PER_TURN=2）。父 turn 不内联跑子 turn，
    // 故脚本只需 spawn 步＋收尾步，不再穿插子 turn 的 stop 步。
    let mut script = Vec::new();
    for i in 1..=4 {
        script.push(spawn_step(&format!("call-{i}")));
    }
    script.push(StubStep::simple("收尾", "stop"));
    let (mut conn, id, dir, context) = fixture(script);
    let actor = actor_with_all_capabilities("sub-test");
    let policy = DefaultPolicy;
    let mut req = request(&id, "超量委派", 0);
    req.iterations_limit = Some(12);
    let _outcome = run_turn(&mut conn, &policy, &actor, &context, &req, 31).expect("上限后收尾");
    let quota_rejects: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallFinished'
             AND CAST(CAST(payload_json AS JSON)->>'$.reason' AS VARCHAR)='quota_exceeded'",
            [&id],
            |row| row.get(0),
        )
        .expect("配额拒绝");
    assert!(quota_rejects >= 1, "至少一次配额拒绝：{quota_rejects}");
    let _ = std::fs::remove_dir_all(dir);

    // 深度：depth=1 的 turn 再 spawn → depth_exceeded，循环继续至上限。
    let script2 = vec![spawn_step("call-d"); 3];
    let (conn, id2, dir2, context2) = fixture(script2);
    let mut conn = conn;
    let mut req = request(&id2, "深度超限", 1);
    req.iterations_limit = Some(3);
    let outcome =
        run_turn(&mut conn, &policy, &actor, &context2, &req, 33).expect("深度拒绝后继续");
    let depth_rejects: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallFinished'
             AND CAST(CAST(payload_json AS JSON)->>'$.reason' AS VARCHAR)='depth_exceeded'",
            [&id2],
            |row| row.get(0),
        )
        .expect("深度拒绝");
    assert!(depth_rejects >= 1, "深度超限必须结构化拒绝");
    assert_eq!(outcome.termination_reason, "iteration_limit");
    let _ = std::fs::remove_dir_all(dir2);
}

#[test]
fn invalid_spawn_arguments_reject_structurally() {
    let (mut conn, id, dir, context) = fixture(vec![
        StubStep {
            chunks: vec!["坏参数".to_string()],
            finish_reason: "tool_call".to_string(),
            tool_calls: vec![LlmToolCall {
                id: "call-bad".to_string(),
                name: "spawn_subagent".to_string(),
                arguments: r#"{"no_prompt": true}"#.to_string(),
                thought_signature: None,
            }],
        },
        StubStep::simple("收尾", "stop"),
    ]);
    let actor = actor_with_all_capabilities("sub-test");
    let policy = DefaultPolicy;
    let outcome = run_turn(
        &mut conn,
        &policy,
        &actor,
        &context,
        &request(&id, "坏参数", 0),
        35,
    )
    .expect("结构化拒绝后继续");
    assert_eq!(outcome.termination_reason, "model_finished");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("prompt"), "{tool_msg}");
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-122：模型经 verify_goal 触发对当前目标的验证命令，结果回填 role:tool，
/// `GoalVerification*` 事件落库（批 2 触发接线）。
#[test]
fn verify_goal_turn_runs_verification_and_reports() {
    struct FakeExec;
    impl whcode_tools::ShellExecutor for FakeExec {
        fn execute(
            &self,
            _request: whcode_tools::ShellRequest,
        ) -> Result<whcode_tools::ShellOutcome, WhError> {
            Ok(whcode_tools::ShellOutcome {
                exit_code: Some(0),
                stdout_tail: String::new(),
                stderr_tail: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                timed_out: false,
                terminate_error: None,
                readers_detached: false,
                script_hash: "fake".to_string(),
                runtime_fingerprint: "fake".to_string(),
                workdir_policy: "workspace".to_string(),
            })
        }
    }
    let (mut conn, id, dir, context) = fixture(vec![
        StubStep {
            chunks: vec!["验证".to_string()],
            finish_reason: "tool_call".to_string(),
            tool_calls: vec![LlmToolCall {
                id: "call-verify".to_string(),
                name: "verify_goal".to_string(),
                arguments: "{}".to_string(),
                thought_signature: None,
            }],
        },
        StubStep::simple("完成", "stop"),
    ]);
    let actor = actor_with_all_capabilities("sub-test");
    let policy = DefaultPolicy;
    crate::goal::set(&conn, &policy, &actor, &id, "完成目标").expect("设目标");
    crate::goal::set_verify_command(&conn, &policy, &actor, &id, "cargo test").expect("设验证命令");
    // 用 shell 治理（fake 执行器退出 0）重建 context：verify_goal 需 shell 治理与工作区。
    let LlmContext {
        registry,
        registry_error,
        factory,
        cancel_dir,
        shell: _,
        lsp,
        subagents,
        mcp_cache,
    } = context;
    let shell = std::sync::Arc::new(whcode_tools::ShellGovernance {
        executor: std::sync::Arc::new(FakeExec),
        allowed_commands: vec!["cargo".to_string()],
    });
    let context = LlmContext {
        registry,
        registry_error,
        factory,
        cancel_dir,
        shell: Some(shell),
        lsp,
        subagents,
        mcp_cache,
    };
    let mut req = request(&id, "跑一次验证", 0);
    req.workspace_root = Some(dir.to_path_buf());
    let outcome = run_turn(&mut conn, &policy, &actor, &context, &req, 21).expect("turn 完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    // role:tool 回填验证结论（通过）。
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool' LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(
        tool_msg.contains("验证") && tool_msg.contains("通过"),
        "{tool_msg}"
    );
    // 验证事件落库（Started + Finished）。
    let finished: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='GoalVerificationFinished'",
            [&id],
            |row| row.get(0),
        )
        .expect("验证事件");
    assert_eq!(finished, 1, "一次验证落一条终态事件");
    let _ = std::fs::remove_dir_all(dir);
}

// ── z.B.012：工具搜索接线（可达性状态、发现、包装分派）──────────────────

fn reachability_registry() -> whcode_tools::ToolRegistry {
    whcode_tools::registry_with_turn_tools(None, None, None, false).expect("工具注册表")
}

/// 关闭时：不注册控制入口，快照为 `None`（调用方沿用全量清单），发现集合不增长。
#[test]
fn reachability_state_off_keeps_full_manifest() {
    let registry = reachability_registry();
    let state = ReachabilityState::new(false, &registry).expect("状态");
    assert!(
        state.snapshot(&registry, &[]).expect("快照").is_none(),
        "关闭时不得产生快照"
    );
    assert!(state.discovered.is_empty());
    assert!(
        registry.get(TOOL_SEARCH_NAME).is_none(),
        "关闭时不得注册控制入口"
    );
}

/// 开启时：首轮只有常驻与控制入口，延迟工具不带 schema；搜索命中后下一步带上。
#[test]
fn reachability_state_on_hides_and_reveals_deferred_tools() {
    let mut registry = reachability_registry();
    registry
        .register(std::sync::Arc::new(whcode_tools::ToolSearchControl))
        .and_then(|()| {
            registry.register(std::sync::Arc::new(whcode_tools::DeferredToolCallControl))
        })
        .expect("控制入口");
    let mut state = ReachabilityState::new(true, &registry).expect("状态");

    let snapshot = state
        .snapshot(&registry, &[])
        .expect("快照")
        .expect("开启即有快照");
    let names: Vec<&str> = snapshot.schema_included_names();
    for resident in ["read_file", "write_file", "shell"] {
        if registry.get(resident).is_some() {
            assert!(
                names.contains(&resident),
                "常驻工具必须有 schema：{resident}"
            );
        }
    }
    assert!(
        !names.contains(&"todo_write"),
        "未发现的延迟工具不得带 schema：{names:?}"
    );
    assert_eq!(
        snapshot.deferred_total(),
        4,
        "默认注册表有 4 个延迟工具（apply_patch／todo_write／present_deliverables／plan_mode）"
    );
    assert!(
        snapshot
            .announced_names()
            .contains(&"todo_write".to_string()),
        "延迟工具必须公告名称"
    );

    // 真实搜索：命中 todo_write，并把它记入发现集合。
    let (status, text, _, _, _, code) = execute_tool_search(
        &registry,
        &snapshot,
        &mut state,
        &json!({"query": "todo"}),
        &BTreeMap::new(),
    );
    assert_eq!(status, RuntimeExecutionStatus::Completed, "{code:?}");
    assert!(text.contains("<functions>"), "结果内必须展开定义：{text}");
    assert!(text.contains("todo_write"), "{text}");
    assert!(
        text.contains("DeferredToolCall"),
        "必须给出调用指引：{text}"
    );
    assert!(state.discovered.contains("todo_write"));

    let next = state.snapshot(&registry, &[]).expect("快照").expect("快照");
    assert!(
        next.schema_included_names().contains(&"todo_write"),
        "发现后下一步必须带 schema"
    );
}

/// 空匹配给固定说明；关键词搜索不越界到常驻工具。
#[test]
fn tool_search_empty_and_resident_boundaries() {
    let mut registry = reachability_registry();
    registry
        .register(std::sync::Arc::new(whcode_tools::ToolSearchControl))
        .expect("控制入口");
    registry
        .register(std::sync::Arc::new(whcode_tools::DeferredToolCallControl))
        .expect("控制入口");
    let mut state = ReachabilityState::new(true, &registry).expect("状态");
    let snapshot = state.snapshot(&registry, &[]).expect("快照").expect("快照");

    let (_, text, _, _, _, _) = execute_tool_search(
        &registry,
        &snapshot,
        &mut state,
        &json!({"query": "不存在的词"}),
        &BTreeMap::new(),
    );
    assert_eq!(text, TOOL_SEARCH_EMPTY_TEXT);
    assert!(state.discovered.is_empty(), "空匹配不得记发现");

    // 关键词只搜“未发现的延迟工具”：常驻 read_file 不参与关键词匹配。
    let (_, text, _, _, _, _) = execute_tool_search(
        &registry,
        &snapshot,
        &mut state,
        &json!({"query": "read"}),
        &BTreeMap::new(),
    );
    assert_eq!(text, TOOL_SEARCH_EMPTY_TEXT, "{text}");

    // select 可精确选择目录内任意工具（含常驻），但不改变其分类。
    let (_, text, _, _, _, _) = execute_tool_search(
        &registry,
        &snapshot,
        &mut state,
        &json!({"query": "select:todo_write"}),
        &BTreeMap::new(),
    );
    assert!(text.contains("todo_write"), "{text}");
    assert!(state.discovered.contains("todo_write"));
}

/// 非法 query 参数：结构化失败，不 panic、不记发现。
#[test]
fn tool_search_rejects_invalid_query_without_discovery() {
    let mut registry = reachability_registry();
    registry
        .register(std::sync::Arc::new(whcode_tools::ToolSearchControl))
        .and_then(|()| {
            registry.register(std::sync::Arc::new(whcode_tools::DeferredToolCallControl))
        })
        .expect("控制入口");
    let mut state = ReachabilityState::new(true, &registry).expect("状态");
    let snapshot = state.snapshot(&registry, &[]).expect("快照").expect("快照");
    let (status, text, _, _, _, _) = execute_tool_search(
        &registry,
        &snapshot,
        &mut state,
        &json!({"query": "select:"}),
        &BTreeMap::new(),
    );
    assert_eq!(status, RuntimeExecutionStatus::Failed);
    assert!(text.contains("ToolSearch 参数非法"), "{text}");
    assert!(state.discovered.is_empty());
}

/// 包装准入：常驻目标、未知目标、非法入参各自被拒绝，且不执行目标。
#[test]
fn deferred_call_admission_rejects_non_deferred_targets() {
    let mut registry = reachability_registry();
    registry
        .register(std::sync::Arc::new(whcode_tools::ToolSearchControl))
        .and_then(|()| {
            registry.register(std::sync::Arc::new(whcode_tools::DeferredToolCallControl))
        })
        .expect("控制入口");
    let state = ReachabilityState::new(true, &registry).expect("状态");
    let snapshot = state.snapshot(&registry, &[]).expect("快照").expect("快照");

    let reject = |input: Value, expected: &str| {
        let rejection = resolve_deferred_call(&snapshot, &input).expect_err("必须拒绝");
        assert_eq!(rejection.code(), expected, "{input}");
    };
    reject(
        json!({"name": "read_file", "input": {"path": "a.txt"}}),
        "deferred_not_deferred",
    );
    reject(
        json!({"name": TOOL_SEARCH_NAME, "input": {"query": "x"}}),
        "deferred_not_deferred",
    );
    reject(
        json!({"name": "nonexistent_tool", "input": {}}),
        "deferred_unknown_tool",
    );
    reject(
        json!({"name": "todo_write", "input": "not-an-object"}),
        "deferred_invalid_input",
    );
    // 合法形态：延迟工具通过准入（执行由 turn 递归调度）。
    let call = resolve_deferred_call(
        &snapshot,
        &json!({"name": "todo_write", "input": {"items": []}}),
    )
    .expect("延迟工具应通过准入");
    assert_eq!(call.name(), "todo_write");
    assert_eq!(call.input(), &json!({"items": []}));
}
