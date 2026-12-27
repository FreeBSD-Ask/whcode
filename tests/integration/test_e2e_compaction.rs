//! E2E 场景：上下文压缩（005 REC-005，ZR-009）。
//!
//! 走真实 turn 落库后调用 `compact_now`，验证：
//! 1. 模型摘要成功：`applied == "model_summary"`、三事件（Started→Summary→Finished）按序落库、
//!    折叠中段消息但原文仍在消息历史中可查；
//! 2. 摘要过短（失败路径）：不伪造成功——返回 `invalid_state`，事件留下 `applied=none` 与
//!    `failure_code=invalid_state`，消息历史不变。

#[path = "e2e_support.rs"]
mod e2e_support;

use duckdb::Connection;
use e2e_support::{
    StubFactory, cleanup, context, migrated_memory, registry, request, session, temp_dir,
};
use whcode_app::compaction::compact_now;
use whcode_app::turn::run_turn;
use whcode_app::{DefaultPolicy, actor_with_all_capabilities};
use whcode_domain::ErrorCode;
use whcode_llm::StubProvider;
use whcode_llm::provider::StubStep;

fn user_message_count(conn: &Connection, session_id: &str) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE session_id=? AND role='user'",
        [session_id],
        |row| row.get(0),
    )
    .expect("统计用户消息")
}

#[test]
fn manual_compaction_records_events_and_folds_middle() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-compact");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("e2e-compact");

    // 两轮模型回复：产生 4 条消息（user/assistant × 2），使中段可折叠。
    let turn_factory = StubFactory(StubProvider::with_script(vec![
        StubStep::simple("第一轮回答", "stop"),
        StubStep::simple("第二轮回答", "stop"),
    ]));
    let turn_ctx = context(&registry, &turn_factory, &dir);
    let session_id = session(&mut conn);
    for (index, prompt) in ["任务锚点：修复构建", "继续排查"].iter().enumerate() {
        let req = request(&session_id, prompt);
        run_turn(
            &mut conn,
            &policy,
            &actor,
            &turn_ctx,
            &req,
            1_700_000_000_010 + index as u64,
        )
        .expect("前置 turn");
    }
    let before_messages = user_message_count(&conn, &session_id);
    assert!(before_messages >= 2, "前置 turn 必须产生用户消息");

    // 摘要桩：正文满足下限（≥8 字符）。
    let summary_factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "会话摘要：修复构建依赖，两轮排查已完成。",
        "stop",
    )]));
    let summary_ctx = context(&registry, &summary_factory, &dir);
    let outcome = compact_now(
        &mut conn,
        &policy,
        &actor,
        &summary_ctx,
        &session_id,
        "p",
        None,
        1_700_000_000_100,
    )
    .expect("手动压缩应成功");
    assert_eq!(outcome.applied, "model_summary", "应走模型摘要路径");
    assert!(outcome.folded > 0, "中段必须被折叠");
    assert!(!outcome.summary.is_empty(), "摘要正文必须回显");
    assert_eq!(outcome.provider, "p");

    // 三事件按序落库（同一个 request_id）。
    let mut stmt = conn
        .prepare(
            "SELECT kind, CAST(CAST(payload_json AS JSON)->>'$.request_id' AS VARCHAR)
             FROM events
             WHERE session_id=? AND kind IN
               ('CompactionStarted','CompactionSummary','CompactionFinished')
             ORDER BY seq",
        )
        .expect("准备查询");
    let rows: Vec<(String, String)> = stmt
        .query_map([&session_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("查询压缩事件")
        .map(|item| item.expect("读压缩事件"))
        .collect();
    let kinds: Vec<&str> = rows.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "CompactionStarted",
            "CompactionSummary",
            "CompactionFinished"
        ],
        "压缩事件必须按开始→摘要→结束顺序落库"
    );
    assert!(
        rows.iter()
            .all(|(_, request_id)| request_id == &outcome.request_id),
        "三事件必须共享同一个 request_id"
    );

    // 折叠不删除原文：用户消息仍在消息历史中。
    assert!(
        user_message_count(&conn, &session_id) >= before_messages,
        "折叠后原文消息仍应在消息历史中可查"
    );
    cleanup(&dir);
}

#[test]
fn short_summary_fails_without_faking_success() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-compact");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("e2e-compact-short");

    let turn_factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "回答内容",
        "stop",
    )]));
    let turn_ctx = context(&registry, &turn_factory, &dir);
    let session_id = session(&mut conn);
    let req = request(&session_id, "唯一提示");
    run_turn(
        &mut conn,
        &policy,
        &actor,
        &turn_ctx,
        &req,
        1_700_000_000_011,
    )
    .expect("前置 turn");
    let before_messages = user_message_count(&conn, &session_id);

    // 过短摘要（1 字符 < 下限 8）且预算充足：不得伪造成功，必须显式报错。
    let short_factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "好", "stop",
    )]));
    let short_ctx = context(&registry, &short_factory, &dir);
    let err = compact_now(
        &mut conn,
        &policy,
        &actor,
        &short_ctx,
        &session_id,
        "p",
        None,
        1_700_000_000_101,
    )
    .expect_err("短摘要且无预算压力时必须显式失败");
    assert_eq!(
        err.code,
        ErrorCode::InvalidState,
        "失败码应为 invalid_state"
    );

    let (applied, failure_code): (String, Option<String>) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.applied' AS VARCHAR),
                    CAST(CAST(payload_json AS JSON)->>'$.failure_code' AS VARCHAR)
             FROM events WHERE session_id=? AND kind='CompactionFinished' LIMIT 1",
            [&session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("CompactionFinished 事件");
    assert_eq!(applied, "none", "失败不得标记为已应用");
    assert_eq!(
        failure_code.as_deref(),
        Some("invalid_state"),
        "事件须记录归一化失败码"
    );
    assert_eq!(
        user_message_count(&conn, &session_id),
        before_messages,
        "失败路径不得改动消息历史"
    );
    cleanup(&dir);
}
