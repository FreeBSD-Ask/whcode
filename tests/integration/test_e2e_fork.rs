//! E2E 场景：分叉（005 REC-005，ZR-009）。
//!
//! 走真实 turn 产生事件后经命令门面 `SessionFork` 分叉，验证：
//! 1. 分叉点是 turn 边界（`TurnFinished`）才被接受；非边界与越界序号显式拒绝；
//! 2. 子会话继承边界内的全部事件（子会话重新编号但 `kind` 序列与源前缀同构）；
//! 3. 源会话事件不变、源会话仍在列表；子会话带给定标题并进入列表。

#[path = "e2e_support.rs"]
mod e2e_support;

use duckdb::Connection;
use e2e_support::{
    StubFactory, cleanup, context, migrated_memory, registry, request, session, temp_dir,
};
use whcode_app::turn::run_turn;
use whcode_app::{
    CommandOutcome, DefaultPolicy, FrontendCommand, actor_with_all_capabilities, execute_command,
    list_sessions,
};
use whcode_domain::ErrorCode;
use whcode_llm::StubProvider;
use whcode_llm::provider::StubStep;

fn event_count(conn: &Connection, session_id: &str) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM events WHERE session_id=?",
        [session_id],
        |row| row.get(0),
    )
    .expect("统计事件")
}

fn event_kinds(conn: &Connection, session_id: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT kind FROM events WHERE session_id=? ORDER BY seq")
        .expect("准备查询");
    let rows = stmt
        .query_map([session_id], |row| row.get::<_, String>(0))
        .expect("查询事件");
    rows.map(|item| item.expect("读事件 kind")).collect()
}

#[test]
fn fork_copies_prefix_events_and_keeps_source_intact() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-fork");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        StubStep::simple("首轮回答", "stop"),
        StubStep::simple("次轮回答", "stop"),
    ]));
    let dir = temp_dir("e2e-fork");
    let ctx = context(&registry, &factory, &dir);
    let source_id = session(&mut conn);
    for (index, prompt) in ["第一轮", "第二轮"].iter().enumerate() {
        let req = request(&source_id, prompt);
        run_turn(
            &mut conn,
            &policy,
            &actor,
            &ctx,
            &req,
            1_700_000_000_020 + index as u64,
        )
        .expect("前置 turn");
    }
    let source_events = event_count(&conn, &source_id);
    assert!(source_events >= 4, "两轮 turn 应产生多条事件");

    let boundary: i64 = conn
        .query_row(
            "SELECT MAX(seq) FROM events WHERE session_id=? AND kind='TurnFinished'",
            [&source_id],
            |row| row.get(0),
        )
        .expect("turn 边界");
    let first_seq: i64 = conn
        .query_row(
            "SELECT MIN(seq) FROM events WHERE session_id=?",
            [&source_id],
            |row| row.get(0),
        )
        .expect("首事件序号");
    assert!(boundary > first_seq, "边界应在首事件之后");

    // 非边界拒绝：分叉点是 TurnStarted 等非 TurnFinished 事件。
    let err = execute_command(
        &mut conn,
        &policy,
        &actor,
        &FrontendCommand::SessionFork {
            source_session: source_id.clone(),
            at_seq: first_seq,
            title: None,
            now_ms: 1_700_000_000_030,
        },
    )
    .expect_err("非 turn 边界不得分叉");
    assert_eq!(
        err.code,
        ErrorCode::InvalidState,
        "非边界应为 invalid_state"
    );

    // 越界拒绝：序号超过源会话最新事件。
    let err = execute_command(
        &mut conn,
        &policy,
        &actor,
        &FrontendCommand::SessionFork {
            source_session: source_id.clone(),
            at_seq: source_events + 10,
            title: None,
            now_ms: 1_700_000_000_031,
        },
    )
    .expect_err("越界序号不得分叉");
    assert_eq!(err.code, ErrorCode::InvalidState, "越界应为 invalid_state");

    // 正常分叉：边界内事件前缀继承到子会话。
    let forked = execute_command(
        &mut conn,
        &policy,
        &actor,
        &FrontendCommand::SessionFork {
            source_session: source_id.clone(),
            at_seq: boundary,
            title: Some("分叉会话".to_string()),
            now_ms: 1_700_000_000_032,
        },
    )
    .expect("边界分叉应成功");
    let CommandOutcome::SessionForked(fork) = forked else {
        panic!("SessionFork 应返回 SessionForked");
    };
    assert_eq!(fork.source_session, source_id);
    assert_eq!(fork.forked_at_seq, boundary);
    assert_eq!(fork.session.title, "分叉会话");
    let child_id = fork.session.id.clone();
    assert_ne!(child_id, source_id, "子会话必须是新会话");
    assert!(fork.inherited_events > 0, "继承事件数必须为正");
    assert_eq!(
        fork.inherited_events as i64,
        event_count(&conn, &child_id),
        "子会话事件数必须等于继承数"
    );

    // 前缀同构：子会话 kind 序列 == 源会话 seq<=boundary 的 kind 序列（子会话重编号）。
    let source_kinds: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT kind FROM events WHERE session_id=? AND seq<=? ORDER BY seq")
            .expect("准备查询");
        let rows = stmt
            .query_map(duckdb::params![&source_id, boundary], |row| {
                row.get::<_, String>(0)
            })
            .expect("查询源前缀");
        rows.map(|item| item.expect("读源前缀")).collect()
    };
    assert_eq!(
        source_kinds,
        event_kinds(&conn, &child_id),
        "子会话事件前缀必须与源会话同构"
    );

    // 源会话不变：事件总数不变、仍在活跃列表。
    assert_eq!(
        event_count(&conn, &source_id),
        source_events,
        "源会话不得增删事件"
    );
    let listed = list_sessions(&conn, &policy, &actor, false, 50).expect("列表");
    assert!(
        listed.iter().any(|entry| entry.id == source_id),
        "源会话仍在列表"
    );
    assert!(
        listed.iter().any(|entry| entry.id == child_id),
        "子会话进入列表"
    );
    cleanup(&dir);
}
