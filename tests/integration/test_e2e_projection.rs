//! E2E 场景：投影迟到帧（005 REC-005，ZR-009）。
//!
//! 从真实 turn 落库后的 `projection_snapshot` 出发，验证订阅端 `ProjectionStore` 的帧语义：
//! 1. 快照原子替换后，迟到帧（`to_seq <= 水位`）判 `Duplicate` 且不覆盖新状态；
//! 2. 连续帧 `Applied` 并推进水位；gap→`Gap`、epoch 变化→`EpochMismatch`、无 base→`NoBase`、
//!    未知 schema→`SchemaMismatch`；
//! 3. 失败路径均不修改 store 状态（不留半帧）。

#[path = "e2e_support.rs"]
mod e2e_support;

use e2e_support::{
    StubFactory, cleanup, context, migrated_memory, registry, request, session, temp_dir,
};
use whcode_app::projection::{
    ApplyOutcome, DeltaOp, PROJECTION_SCHEMA_VERSION, ProjectionDelta, ProjectionRow,
    ProjectionStore, projection_snapshot,
};
use whcode_app::turn::run_turn;
use whcode_app::{DefaultPolicy, actor_with_all_capabilities};
use whcode_llm::StubProvider;
use whcode_llm::provider::StubStep;

fn user_row(message_id: &str, text: &str) -> ProjectionRow {
    ProjectionRow::UserInput {
        message_id: message_id.to_string(),
        text: text.to_string(),
        ts_us: 1_700_000_000_000,
        can_edit: false,
        replacement_kind: None,
        attachments: Vec::new(),
    }
}

#[test]
fn projection_store_ignores_late_frames_and_resyncs_on_gap() {
    let mut conn = migrated_memory();
    let actor = actor_with_all_capabilities("e2e-projection");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "投影回答",
        "stop",
    )]));
    let dir = temp_dir("e2e-projection");
    let ctx = context(&registry, &factory, &dir);
    let session_id = session(&mut conn);
    let req = request(&session_id, "投影请求");
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 1_700_000_000_050).expect("前置 turn");

    let snapshot = projection_snapshot(&conn, &policy, &actor, &session_id, 50).expect("真实快照");
    assert_eq!(snapshot.schema_version, PROJECTION_SCHEMA_VERSION);
    assert!(snapshot.seq > 0, "真实快照水位应大于 0");
    assert!(!snapshot.rows.is_empty(), "真实快照应有投影行");

    let mut store = ProjectionStore::new();
    let baseline = snapshot.rows.clone();
    assert_eq!(store.apply_snapshot(&snapshot), ApplyOutcome::Applied);
    assert_eq!(store.rows(), baseline.as_slice());
    assert_eq!(
        store.base(),
        Some((snapshot.epoch.as_str(), snapshot.seq)),
        "快照后水位应为 (epoch, seq)"
    );

    // 迟到帧：to_seq <= 水位，即使内容不同也必须丢弃且不覆盖。
    let late_row = user_row("MSG-late", "迟到旧值");
    let late = ProjectionDelta {
        epoch: snapshot.epoch.clone(),
        from_seq: snapshot.seq.saturating_sub(1),
        to_seq: snapshot.seq,
        ops: vec![DeltaOp::Upsert {
            row_id: late_row.row_id(),
            row: late_row,
        }],
        active_input_client_id: None,
        active_input_interrupted: false,
    };
    assert_eq!(store.apply_delta(&late), ApplyOutcome::Duplicate);
    assert_eq!(store.rows(), baseline.as_slice(), "迟到帧不得覆盖新状态");
    assert_eq!(store.base(), Some((snapshot.epoch.as_str(), snapshot.seq)));

    // gap：from_seq 与已应用水位不连续。
    let gap = ProjectionDelta {
        epoch: snapshot.epoch.clone(),
        from_seq: snapshot.seq + 2,
        to_seq: snapshot.seq + 3,
        ops: Vec::new(),
        active_input_client_id: None,
        active_input_interrupted: false,
    };
    assert_eq!(store.apply_delta(&gap), ApplyOutcome::Gap);
    assert_eq!(store.base(), Some((snapshot.epoch.as_str(), snapshot.seq)));

    // epoch 变化：必须快照重同步。
    let wrong_epoch = ProjectionDelta {
        epoch: "epoch-other".to_string(),
        from_seq: snapshot.seq,
        to_seq: snapshot.seq + 1,
        ops: Vec::new(),
        active_input_client_id: None,
        active_input_interrupted: false,
    };
    assert_eq!(store.apply_delta(&wrong_epoch), ApplyOutcome::EpochMismatch);
    assert_eq!(store.base(), Some((snapshot.epoch.as_str(), snapshot.seq)));

    // 无 base 就收到增量。
    let mut fresh = ProjectionStore::new();
    let delta = ProjectionDelta {
        epoch: snapshot.epoch.clone(),
        from_seq: snapshot.seq,
        to_seq: snapshot.seq + 1,
        ops: Vec::new(),
        active_input_client_id: None,
        active_input_interrupted: false,
    };
    assert_eq!(fresh.apply_delta(&delta), ApplyOutcome::NoBase);
    assert_eq!(fresh.base(), None);
    assert!(fresh.rows().is_empty());

    // 未知 schema 版本：拒绝且不修改 store。
    let mut bad_snapshot = snapshot.clone();
    bad_snapshot.schema_version = PROJECTION_SCHEMA_VERSION.saturating_sub(1);
    assert_eq!(
        fresh.apply_snapshot(&bad_snapshot),
        ApplyOutcome::SchemaMismatch
    );
    assert_eq!(fresh.base(), None, "拒绝的快照不得改变 store");
    assert!(fresh.rows().is_empty());

    // 连续帧：Applied → 新行进入、水位推进到 to_seq。
    let next_row = user_row("MSG-next", "新帧");
    let next_delta = ProjectionDelta {
        epoch: snapshot.epoch.clone(),
        from_seq: snapshot.seq,
        to_seq: snapshot.seq + 1,
        ops: vec![DeltaOp::Upsert {
            row_id: next_row.row_id(),
            row: next_row.clone(),
        }],
        active_input_client_id: None,
        active_input_interrupted: false,
    };
    assert_eq!(store.apply_delta(&next_delta), ApplyOutcome::Applied);
    assert_eq!(
        store.base(),
        Some((snapshot.epoch.as_str(), snapshot.seq + 1)),
        "连续帧后水位应推进"
    );
    assert!(
        store.rows().iter().any(|row| row == &next_row),
        "连续帧的新行必须进入 store"
    );
    cleanup(&dir);
}
