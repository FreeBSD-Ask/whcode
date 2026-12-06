//! # 会话目标与 Goal 命令（T447／FR-818）
//!
//! 目标是**会话状态**：最新一条 `GoalChanged` 事件即当前值与状态（log-only、可重放，
//! 分叉与恢复自动继承）。本模块负责命令分类、权限判定与视图封装；存储原语在
//! `whcode-store::goal`。
//!
//! 命令语义对齐 whcode v4：`/goal <文本>` 与 `/target <文本>` 设置或替换目标；
//! `/goal replace <文本>` 显式替换；`/goal resume` 恢复既有目标；空 `/goal` 显式提示，
//! **不得**降级为普通提示词。`/goal show|pause|clear` 在 v4 协议中尚无对应命令载荷，
//! 本实现显式拒绝而不是猜语义。

use duckdb::Connection;
use serde::Serialize;
use whcode_domain::{ErrorCode, WhError};

use crate::authz::{Actor, Capability, Policy, require};

/// 目标文本上限（字符数；超出显式拒绝，不静默截断）。
pub const MAX_GOAL_CHARS: usize = 2000;

/// 验证命令上限（字符数；与脚本体量同纪律，超出显式拒绝，ADR-122）。
pub const MAX_GOAL_VERIFY_CHARS: usize = 4096;

/// 目标视图（只读）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoalView {
    /// 目标文本。
    pub text: String,
    /// 状态：`active`／`paused`。
    pub status: String,
    /// 决定当前状态的事件序号。
    pub seq: i64,
    /// 验证命令（ADR-122：用户显式给定；`None` 表示目标未设验证门）。
    pub verify: Option<String>,
}

/// 命令分类结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedGoal {
    /// 不是 Goal 命令（按普通提示词处理）。
    NotGoal,
    /// 设置或替换目标；`replace = true` 表示显式 `/goal replace`。
    Set {
        /// 目标正文。
        text: String,
        /// 是否显式替换语义（否则为设置或更新）。
        replace: bool,
    },
    /// 恢复既有目标。
    Resume,
    /// 空命令：提示用法，不创建普通提示。
    Empty,
    /// 已知但 v4 协议尚无载荷的动作（`show`／`pause`／`clear`）。
    Unsupported(&'static str),
    /// 命令形态非法（给出可操作原因）。
    Invalid(&'static str),
}

/// 解析输入文本的 Goal 命令分类（纯函数；大小写敏感的命令字面量）。
#[must_use]
pub fn parse_command(input: &str) -> ParsedGoal {
    let trimmed = input.trim();
    let (command, rest) = if let Some(rest) = trimmed.strip_prefix("/target") {
        ("target", rest)
    } else if let Some(rest) = trimmed.strip_prefix("/goal") {
        ("goal", rest)
    } else {
        return ParsedGoal::NotGoal;
    };
    // 命令字面量必须后接空白或结束，`/goalkeeper` 不是命令。
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        // `/goalkeeper`、`/targetx` 不是命令。
        return ParsedGoal::NotGoal;
    }
    let body = rest.trim();
    if body.is_empty() {
        return ParsedGoal::Empty;
    }
    if command == "target" {
        return goal_text(body, false);
    }
    let lower = body.to_ascii_lowercase();
    if lower == "resume" {
        return ParsedGoal::Resume;
    }
    if lower
        .strip_prefix("replace")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        return goal_text(body[7..].trim(), true);
    }
    for action in ["show", "pause", "clear"] {
        if lower == action {
            return ParsedGoal::Unsupported(match action {
                "show" => "show",
                "pause" => "pause",
                _ => "clear",
            });
        }
    }
    goal_text(body, false)
}

fn goal_text(text: &str, replace: bool) -> ParsedGoal {
    if text.is_empty() {
        return ParsedGoal::Invalid("目标文本不能为空");
    }
    if text.chars().count() > MAX_GOAL_CHARS {
        return ParsedGoal::Invalid("目标文本超过 2000 字符上限");
    }
    ParsedGoal::Set {
        text: text.to_string(),
        replace,
    }
}

fn not_found(session_id: &str) -> WhError {
    WhError::new(
        ErrorCode::NotFound,
        format!("会话不存在：{session_id}；用 session list 查看现存会话"),
    )
}

/// 读取当前目标；从未设置返回 `None`（正确的空）。
///
/// # Errors
///
/// 权限拒绝、会话不存在或存储读取失败时返回错误。
pub fn current(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<Option<GoalView>, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(not_found(session_id));
    }
    match whcode_store::current_goal(conn, session_id)? {
        Some((seq, text, status, verify)) => Ok(Some(GoalView {
            text,
            status,
            seq,
            verify,
        })),
        None => Ok(None),
    }
}

/// 设置或替换目标。
///
/// 首次设置为 `set`，已有目标为 `replace`；显式 `replace` 与普通写法同义（whcode 的
/// `sendGoalCommand` 亦为“设置或更新”）。目标状态置 `active`。
///
/// # Errors
///
/// 权限拒绝、会话不存在、文本为空或超限、写入失败时返回错误。
pub fn set(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    text: &str,
) -> Result<GoalView, WhError> {
    require(policy, actor, Capability::SessionPlan)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(not_found(session_id));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(WhError::invalid_state("目标文本不能为空"));
    }
    if trimmed.chars().count() > MAX_GOAL_CHARS {
        return Err(WhError::invalid_state(format!(
            "目标文本超过 {MAX_GOAL_CHARS} 字符上限"
        )));
    }
    let existing = whcode_store::current_goal(conn, session_id)?;
    let action = if existing.is_some() { "replace" } else { "set" };
    // 设置或替换目标即换目标：新目标默认不带验证门（验证命令须显式另设，ADR-122）。
    let (seq, _) =
        whcode_store::record_goal(conn, session_id, trimmed, "active", action, "user", None)?;
    Ok(GoalView {
        text: trimmed.to_string(),
        status: "active".to_string(),
        seq,
        verify: None,
    })
}

/// 设/改当前目标的验证命令（ADR-122：用户显式给定，不开放模型合成）。
///
/// 在目标已设的前提下，以新命令重记一条 `GoalChanged`（文本不变、`verify` 更新）；
/// 目标不存在时显式报错（先设目标）。命令非空、不超 [`MAX_GOAL_VERIFY_CHARS`]。
///
/// # Errors
///
/// 权限拒绝、会话不存在、无当前目标、命令为空或超限、写入失败时返回错误。
pub fn set_verify_command(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    command: &str,
) -> Result<GoalView, WhError> {
    require(policy, actor, Capability::SessionPlan)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(not_found(session_id));
    }
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(WhError::invalid_state("验证命令不能为空"));
    }
    if trimmed.chars().count() > MAX_GOAL_VERIFY_CHARS {
        return Err(WhError::invalid_state(format!(
            "验证命令超过 {MAX_GOAL_VERIFY_CHARS} 字符上限"
        )));
    }
    let Some((_seq, text, _status, _verify)) = whcode_store::current_goal(conn, session_id)? else {
        return Err(WhError::invalid_state(
            "当前会话没有可设置验证命令的目标；先用 /goal <目标> 设置",
        ));
    };
    let (seq, _) = whcode_store::record_goal(
        conn,
        session_id,
        &text,
        "active",
        "verify",
        "user",
        Some(trimmed),
    )?;
    Ok(GoalView {
        text,
        status: "active".to_string(),
        seq,
        verify: Some(trimmed.to_string()),
    })
}

/// 恢复既有目标（`/goal resume`）；没有目标时显式报错。
///
/// # Errors
///
/// 权限拒绝、会话不存在、没有可恢复目标或写入失败时返回错误。
pub fn resume(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<GoalView, WhError> {
    require(policy, actor, Capability::SessionPlan)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(not_found(session_id));
    }
    let Some((_seq, text, _status, verify)) = whcode_store::current_goal(conn, session_id)? else {
        return Err(WhError::invalid_state(
            "当前会话没有可恢复的目标；先用 /goal <目标> 设置",
        ));
    };
    let (seq, _) = whcode_store::record_goal(
        conn,
        session_id,
        &text,
        "active",
        "resume",
        "user",
        verify.as_deref(),
    )?;
    Ok(GoalView {
        text,
        status: "active".to_string(),
        seq,
        verify,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_goal_and_target_forms() {
        assert_eq!(parse_command("hello"), ParsedGoal::NotGoal);
        assert_eq!(parse_command("/goalkeeper x"), ParsedGoal::NotGoal);
        assert_eq!(parse_command("/goal"), ParsedGoal::Empty);
        assert_eq!(parse_command("  /goal  "), ParsedGoal::Empty);
        assert_eq!(
            parse_command("/goal 完成 G4"),
            ParsedGoal::Set {
                text: "完成 G4".to_string(),
                replace: false
            }
        );
        assert_eq!(
            parse_command("/target 完成 G4"),
            ParsedGoal::Set {
                text: "完成 G4".to_string(),
                replace: false
            }
        );
        assert_eq!(parse_command("/goal resume"), ParsedGoal::Resume);
        assert_eq!(
            parse_command("/goal replace 新目标"),
            ParsedGoal::Set {
                text: "新目标".to_string(),
                replace: true
            }
        );
        assert_eq!(parse_command("/goal show"), ParsedGoal::Unsupported("show"));
        assert_eq!(
            parse_command("/goal pause"),
            ParsedGoal::Unsupported("pause")
        );
        assert_eq!(
            parse_command("/goal clear"),
            ParsedGoal::Unsupported("clear")
        );
        assert!(matches!(
            parse_command(&format!("/goal {}", "x".repeat(MAX_GOAL_CHARS + 1))),
            ParsedGoal::Invalid(_)
        ));
    }

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn session(conn: &Connection) -> String {
        crate::new_session(
            conn,
            &crate::DefaultPolicy,
            &crate::actor_with_all_capabilities("goal-tester"),
            crate::NewSession {
                title: "目标会话".to_string(),
                model: None,
            },
            1_700_000_000_000,
        )
        .expect("会话")
        .id
    }

    #[test]
    fn goal_set_replaces_and_resumes() {
        let conn = migrated();
        let policy = crate::DefaultPolicy;
        let actor = crate::actor_with_all_capabilities("goal-tester");
        let session_id = session(&conn);
        assert!(
            current(&conn, &policy, &actor, &session_id)
                .expect("读")
                .is_none()
        );

        let first = set(&conn, &policy, &actor, &session_id, "完成 G4").expect("设置");
        assert_eq!(first.status, "active");
        let second = set(&conn, &policy, &actor, &session_id, "改成收尾").expect("替换");
        assert!(second.seq > first.seq, "替换产生新事件");
        assert_eq!(
            current(&conn, &policy, &actor, &session_id)
                .expect("读")
                .expect("存在")
                .text,
            "改成收尾"
        );

        let resumed = resume(&conn, &policy, &actor, &session_id).expect("恢复");
        assert_eq!(resumed.text, "改成收尾");
        assert_eq!(resumed.status, "active");

        // 空文本与超限显式拒绝。
        assert!(set(&conn, &policy, &actor, &session_id, "  ").is_err());
        assert!(
            set(
                &conn,
                &policy,
                &actor,
                &session_id,
                &"x".repeat(MAX_GOAL_CHARS + 1)
            )
            .is_err()
        );
    }

    #[test]
    fn resume_without_goal_is_explicit() {
        let conn = migrated();
        let policy = crate::DefaultPolicy;
        let actor = crate::actor_with_all_capabilities("goal-tester");
        let session_id = session(&conn);
        let err = resume(&conn, &policy, &actor, &session_id).expect_err("无目标不能恢复");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("没有可恢复的目标"), "{err}");
    }
}
