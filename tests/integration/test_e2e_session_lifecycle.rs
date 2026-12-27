//! E2E 场景：会话创建与恢复（005 REC-005，ZR-009）。
//!
//! 走应用层命令门面（`execute_command`）与文件库重开，验证：
//! 1. `SessionNew` 建会话并出现在活跃列表；
//! 2. `SessionArchive` 预览不写库、确认才归档（归档后退出活跃列表、含归档列表可见）；
//! 3. 取消归档预览／确认把会话恢复到活跃列表（“恢复”路径）；
//! 4. 重开库后会话仍在（持久化）；对不存在会话归档返回 `NotFound`（失败路径）。

#[path = "e2e_support.rs"]
mod e2e_support;

use duckdb::Connection;
use e2e_support::{cleanup, temp_db};
use whcode_app::{
    CommandOutcome, DefaultPolicy, FrontendCommand, actor_with_all_capabilities, execute_command,
    list_sessions, show_session,
};
use whcode_domain::ErrorCode;
use whcode_store::apply_migrations;

#[test]
fn session_create_archive_restore_survives_reopen() {
    let db = temp_db("session-lifecycle");
    let dir = db.parent().expect("库父目录").to_path_buf();
    let policy = DefaultPolicy;
    let actor = actor_with_all_capabilities("e2e-session");
    let now = 1_700_000_000_000_u64;
    let session_id;
    {
        let mut conn = Connection::open(&db).expect("打开库");
        apply_migrations(&conn).expect("迁移");

        // 创建：命令门面返回会话行并进入活跃列表。
        let created = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionNew {
                title: "端到端会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建会话");
        let CommandOutcome::Session(row) = created else {
            panic!("SessionNew 应返回 Session 结果");
        };
        assert_eq!(row.title, "端到端会话");
        assert!(!row.archived, "新会话不得处于归档态");
        session_id = row.id.clone();
        assert!(
            list_sessions(&conn, &policy, &actor, false, 50)
                .expect("列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "新会话必须出现在活跃列表"
        );

        // 归档预览：不写库（列表不变、仍非归档态）。
        let preview = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionArchive {
                session_id: session_id.clone(),
                archived: true,
                confirm: false,
                now_ms: now,
            },
        )
        .expect("归档预览");
        match preview {
            CommandOutcome::SessionArchivePreview {
                session,
                target_archived,
            } => {
                assert!(!session.archived, "预览不得改变归档状态");
                assert!(target_archived, "预览必须声明目标归档态");
            }
            other => panic!("归档预览应返回 SessionArchivePreview，实际：{other:?}"),
        }
        assert!(
            list_sessions(&conn, &policy, &actor, false, 50)
                .expect("列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "预览不得把会话移出活跃列表"
        );

        // 确认归档：退出活跃列表，含归档列表可见。
        let archived = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionArchive {
                session_id: session_id.clone(),
                archived: true,
                confirm: true,
                now_ms: now,
            },
        )
        .expect("确认归档");
        let CommandOutcome::Session(row) = archived else {
            panic!("确认归档应返回 Session 结果");
        };
        assert!(row.archived, "确认后必须处于归档态");
        assert!(
            !list_sessions(&conn, &policy, &actor, false, 50)
                .expect("列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "归档后不得出现在活跃列表"
        );
        assert!(
            list_sessions(&conn, &policy, &actor, true, 50)
                .expect("含归档列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "含归档列表必须能看到归档会话"
        );

        // 取消归档（恢复）：预览不写库，确认后回到活跃列表。
        let restore_preview = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionArchive {
                session_id: session_id.clone(),
                archived: false,
                confirm: false,
                now_ms: now,
            },
        )
        .expect("恢复预览");
        match restore_preview {
            CommandOutcome::SessionArchivePreview {
                session,
                target_archived,
            } => {
                assert!(session.archived, "预览不得改变归档状态");
                assert!(!target_archived, "恢复预览必须声明目标为活跃态");
            }
            other => panic!("恢复预览应返回 SessionArchivePreview，实际：{other:?}"),
        }
        let restored = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionArchive {
                session_id: session_id.clone(),
                archived: false,
                confirm: true,
                now_ms: now,
            },
        )
        .expect("确认恢复");
        let CommandOutcome::Session(row) = restored else {
            panic!("确认恢复应返回 Session 结果");
        };
        assert!(!row.archived, "恢复后必须为活跃态");
        assert!(
            list_sessions(&conn, &policy, &actor, false, 50)
                .expect("列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "恢复后必须回到活跃列表"
        );

        // 失败路径：不存在的会话归档返回 NotFound，不伪造成功。
        let err = execute_command(
            &mut conn,
            &policy,
            &actor,
            &FrontendCommand::SessionArchive {
                session_id: "S-nonexistent".to_string(),
                archived: true,
                confirm: true,
                now_ms: now,
            },
        )
        .expect_err("不存在会话不得归档成功");
        assert_eq!(err.code, ErrorCode::NotFound, "缺失会话应为 NotFound");
    }

    // 重开库：会话与活跃态持久化。
    {
        let conn = Connection::open(&db).expect("重开库");
        let row = show_session(&conn, &policy, &actor, &session_id).expect("会话仍在");
        assert_eq!(row.title, "端到端会话");
        assert!(!row.archived, "恢复后的活跃态必须持久化");
        assert!(
            list_sessions(&conn, &policy, &actor, false, 50)
                .expect("列表")
                .iter()
                .any(|entry| entry.id == session_id),
            "重开后会话仍在活跃列表"
        );
    }
    cleanup(&dir);
}
