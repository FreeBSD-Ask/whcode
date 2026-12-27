//! E2E 场景：steer 背压（005 REC-005，ZR-009）。
//!
//! 验证：
//! 1. 队列有界（`STEER_QUEUE_CAPACITY`）：容量内投喂成功，满则显式拒绝且不丢弃已有条目；
//!    空文本拒绝；
//! 2. 注册表登记后端点取到同一队列；清理后不可取；
//! 3. 带 steer 的 turn 每步消费至多一条并落 `SteerAccepted` 事件（只含步号与字符数、不含正文），
//!    投喂正文以 `[用户在执行中追加]` 前缀进入消息历史；空队列不产生事件（正确的空）。

#[path = "e2e_support.rs"]
mod e2e_support;

use e2e_support::{
    StubFactory, cleanup, context, migrated_memory, registry, request, session, temp_dir,
};
use whcode_app::steer::SteerRegistry;
use whcode_app::turn::{STEER_QUEUE_CAPACITY, SteerHandle, run_turn};
use whcode_app::{DefaultPolicy, actor_with_all_capabilities};
use whcode_domain::ErrorCode;
use whcode_llm::StubProvider;
use whcode_llm::provider::StubStep;

#[test]
fn steer_queue_is_bounded_and_registry_clears() {
    let registry = SteerRegistry::new();
    let handle = registry.register("S-e2e-steer");
    for index in 0..STEER_QUEUE_CAPACITY {
        handle.send(format!("纠偏{index}")).expect("容量内投喂成功");
    }
    assert_eq!(handle.len(), STEER_QUEUE_CAPACITY);

    // 满则拒绝：显式错误、不阻塞、不丢弃已有条目。
    let err = handle.send("第五条").expect_err("队列满必须拒绝");
    assert_eq!(
        err.code,
        ErrorCode::InvalidState,
        "满队列应为 invalid_state"
    );
    assert!(err.message.contains("投喂队列已满"), "错误信息须可操作");
    assert_eq!(handle.len(), STEER_QUEUE_CAPACITY, "拒绝不得丢弃已有条目");

    // 空文本拒绝。
    let empty = handle.send("   ").expect_err("空文本必须拒绝");
    assert_eq!(empty.code, ErrorCode::InvalidState);

    // 注册表取到同一队列。
    let from_registry = registry.handle("S-e2e-steer").expect("登记后必须可取");
    assert_eq!(from_registry.len(), STEER_QUEUE_CAPACITY);

    // 清理后不可取（不跨 turn 保留）。
    registry.clear("S-e2e-steer");
    assert!(registry.handle("S-e2e-steer").is_none(), "清理后不得可取");
}

#[test]
fn turn_drains_one_steer_per_step_and_emits_event() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-steer");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "已回应",
        "stop",
    )]));
    let dir = temp_dir("e2e-steer");
    let ctx = context(&registry, &factory, &dir);
    let session_id = session(&mut conn);

    let steer_registry = SteerRegistry::new();
    let handle = steer_registry.register(session_id.clone());
    handle.send("纠偏一").expect("投喂成功");
    handle.send("纠偏二").expect("投喂成功");

    let mut req = request(&session_id, "初始请求");
    req.steer = Some(steer_registry.handle(&session_id).expect("句柄"));
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 1_700_000_000_040)
        .expect("带 steer 的 turn 应成功");
    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(handle.len(), 1, "单步 turn 只消费一条投喂");

    // 事件：SteerAccepted 一条，只有步号与字符数，不含正文。
    let accepted: Vec<(i64, i64, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT CAST(CAST(payload_json AS JSON)->>'$.step' AS BIGINT),
                        CAST(CAST(payload_json AS JSON)->>'$.text_chars' AS BIGINT),
                        CAST(payload_json AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='SteerAccepted' ORDER BY seq",
            )
            .expect("准备查询");
        let rows = stmt
            .query_map([&session_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("查询 SteerAccepted");
        rows.map(|item| item.expect("读 SteerAccepted")).collect()
    };
    assert_eq!(accepted.len(), 1, "一步 turn 只能产生一条 SteerAccepted");
    assert_eq!(accepted[0].0, 0, "首步步号为 0");
    assert_eq!(
        accepted[0].1,
        "纠偏一".chars().count() as i64,
        "事件只记录字符数"
    );
    assert!(!accepted[0].2.contains("纠偏一"), "事件不得承载投喂正文");

    // 投喂正文进入消息历史（带执行中追加前缀）。
    let injected: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='user'
             ORDER BY id DESC LIMIT 1",
            [&session_id],
            |row| row.get(0),
        )
        .expect("用户消息");
    assert!(
        injected.contains("[用户在执行中追加] 纠偏一"),
        "投喂必须作为用户消息进入历史：{injected}"
    );

    // 空队列再跑一轮：不产生新的 SteerAccepted（正确的空）。
    let mut req2 = request(&session_id, "继续");
    req2.steer = Some(SteerHandle::new());
    let outcome2 =
        run_turn(&mut conn, &policy, &actor, &ctx, &req2, 1_700_000_000_041).expect("第二轮 turn");
    assert_eq!(outcome2.termination_reason, "model_finished");
    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='SteerAccepted'",
            [&session_id],
            |row| row.get(0),
        )
        .expect("计数");
    assert_eq!(total, 1, "空队列不得产生 SteerAccepted 事件");
    cleanup(&dir);
}
