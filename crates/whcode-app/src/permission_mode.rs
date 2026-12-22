//! # 权限模式应用面（T442／FR-813／ADR-064 修订）
//!
//! 权限模式是**会话状态**：`PermissionModeChanged` 事件是日志（log-only，可重放），
//! 而**授权事实**在用户级清单 `workspace_auth`（ADR-135）：只有事件与清单一致时模式
//! 才生效，仓库自带的 yolo 事件不生效。`ask` 是默认；`yolo` 让审批闸门把 `ask` 规则
//! 自动批准（仍成对落审计，`deny` 规则不受影响）。
//!
//! 语义边界：
//! - 只能由用户切换（前端命令面）；模型没有切换工具，`source` 只接受 `user`；
//! - 可立即撤销：切回 `ask` 后下一次工具调用重新逐次审批；
//! - 不绕过硬拒绝（`deny` 规则与无应答者的失败语义保持不变）。
//!
//! 边界：SQL 只在 `whcode-store`（`permission_mode::record_mode`／`current_mode`）；
//! 本模块只做权限判定、会话存在性校验与视图封装。

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};

use crate::authz::{Actor, Capability, Policy, require};

/// 默认权限模式（从未切换时的等价语义）。
pub const DEFAULT_PERMISSION_MODE: &str = "ask";

/// 权限模式视图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionModeView {
    /// 当前模式稳定名（`ask`／`yolo`）。
    pub mode: String,
    /// 决定当前状态的事件序号（`None`＝该会话从未切换过，等价默认 `ask`）。
    pub seq: Option<i64>,
    /// 是否处于 yolo（便捷判定）。
    pub yolo: bool,
}

/// 读取会话权限模式（最新一条 `PermissionModeChanged`）。
///
/// # Errors
///
/// 权限拒绝（`permission_denied`）、会话不存在（`not_found`）、载荷损坏（`parse_error`）。
pub fn current(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<PermissionModeView, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}；用 session list 查看现存会话"),
        ));
    }
    // 事件是日志，授权在用户级清单（ADR-135）：仓库自带的 yolo 事件不生效。
    let authorized = authorized_mode(conn, session_id)?;
    match whcode_store::permission_mode::current_mode(conn, session_id)? {
        Some((seq, mode)) if authorized.as_deref() == Some(mode.as_str()) => {
            Ok(PermissionModeView {
                yolo: mode == "yolo",
                mode,
                seq: Some(seq),
            })
        }
        _ => Ok(PermissionModeView {
            mode: DEFAULT_PERMISSION_MODE.to_string(),
            seq: None,
            yolo: false,
        }),
    }
}

/// 用户级清单里该会话的授权模式（授权来源单一；工作区库不参与）。
fn authorized_mode(conn: &Connection, session_id: &str) -> Result<Option<String>, WhError> {
    let store = crate::workspace_auth::WorkspaceAuthStore::for_connection(conn)?;
    Ok(store.load()?.permission_modes.get(session_id).cloned())
}

/// 用户侧切换权限模式（CUI `session permission-mode`／Web `POST /api/permission-mode`）。
///
/// 用户即决策者，切换本身不经审批；仍落 `PermissionModeChanged`（`source = user`），
/// 因此切换可重放、可审计、可撤销。
///
/// # Errors
///
/// 权限拒绝、模式非法、会话不存在、写入失败或读回不一致时返回错误（不伪造成功）。
pub fn set(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    mode: &str,
) -> Result<PermissionModeView, WhError> {
    require(policy, actor, Capability::SessionPermissionMode)?;
    if !whcode_store::permission_mode::PERMISSION_MODES.contains(&mode) {
        return Err(WhError::invalid_state(format!(
            "权限模式只能是 ask／yolo，实际 {mode}"
        )));
    }
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}；用 session list 查看现存会话"),
        ));
    }
    // 双写：事件保留可重放日志，用户级清单是授权事实（ADR-135）。
    whcode_store::permission_mode::record_mode(conn, session_id, mode, "user")?;
    crate::workspace_auth::WorkspaceAuthStore::for_connection(conn)?.update(|auth| {
        auth.permission_modes
            .insert(session_id.to_string(), mode.to_string());
    })?;
    current(conn, policy, actor, session_id)
}

/// 会话是否处于 yolo（审批闸门与 turn 的判定入口）。
///
/// 读取失败按“非 yolo”处理并保留错误可归因：调用方在装配缺口时记录后继续，
/// 不得因读取失败静默放宽审批。
///
/// # Errors
///
/// 存储读取或载荷解析失败。
pub fn is_yolo(conn: &Connection, session_id: &str) -> Result<bool, WhError> {
    // 只认用户级清单：工作区库里的 yolo 事件不足以放宽审批（ADR-135）。
    Ok(authorized_mode(conn, session_id)?.as_deref() == Some("yolo"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::{DefaultPolicy, actor_with_all_capabilities};
    use whcode_store::{apply_migrations, create_session_with_id};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        create_session_with_id(&conn, "S-1", "权限", "active", 1_000).expect("创建");
        conn
    }

    #[test]
    fn current_defaults_to_ask_and_tracks_switches() {
        let conn = migrated();
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("user");
        let view = current(&conn, &policy, &actor, "S-1").expect("读");
        assert_eq!(view.mode, DEFAULT_PERMISSION_MODE);
        assert_eq!(view.seq, None, "从未切换是正确的空");
        assert!(!view.yolo);

        let view = set(&conn, &policy, &actor, "S-1", "yolo").expect("开");
        assert!(view.yolo);
        assert!(view.seq.is_some());
        assert!(is_yolo(&conn, "S-1").expect("判定"));

        let view = set(&conn, &policy, &actor, "S-1", "ask").expect("关");
        assert!(!view.yolo, "可立即撤销");
        assert!(!is_yolo(&conn, "S-1").expect("判定"));
    }

    #[test]
    fn set_rejects_unknown_mode_and_missing_session() {
        let conn = migrated();
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("user");
        assert_eq!(
            set(&conn, &policy, &actor, "S-1", "auto")
                .expect_err("非法模式")
                .code,
            ErrorCode::InvalidState,
            "非法模式"
        );
        assert_eq!(
            set(&conn, &policy, &actor, "S-404", "yolo")
                .expect_err("会话不存在")
                .code,
            ErrorCode::NotFound,
            "会话不存在"
        );
    }

    /// ADR-135：工作区库自带的 yolo 事件不生效（授权只在用户清单）。
    #[test]
    fn workspace_db_yolo_event_does_not_grant_yolo() {
        let conn = migrated();
        whcode_store::permission_mode::record_mode(&conn, "S-1", "yolo", "user").expect("写事件");
        assert!(!is_yolo(&conn, "S-1").expect("判定"), "库内事件不构成授权");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("user");
        let view = current(&conn, &policy, &actor, "S-1").expect("读");
        assert_eq!(view.mode, DEFAULT_PERMISSION_MODE, "未授权时回到默认");
        assert!(view.seq.is_none());
    }

    #[test]
    fn set_requires_permission_mode_capability() {
        let conn = migrated();
        let policy = DefaultPolicy;
        let actor = crate::authz::Actor::new("restricted", [Capability::SessionRead]);
        let error = set(&conn, &policy, &actor, "S-1", "yolo").expect_err("缺能力");
        assert_eq!(error.code, ErrorCode::PermissionDenied);
        assert!(
            !is_yolo(&conn, "S-1").expect("判定"),
            "被拒绝的切换不得生效"
        );
    }
}
