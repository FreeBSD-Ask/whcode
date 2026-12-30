//! # 会话目标与 Goal 命令（T447／FR-818）
//!
//! 目标是**会话状态**：最新一条 `GoalChanged` 事件即当前值与状态（log-only、可重放，
//! 分叉与恢复自动继承）。本模块负责命令分类、权限判定与视图封装；存储原语在
//! `whcode-store::goal`。
//!
//! 命令语义对齐 4.2.0 基线：`/goal <文本>` 与 `/target <文本>` 设置或替换目标；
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
        /// 随目标一并设置的验证命令（`--verify "<命令>"`；ADR-122 §2.1）。
        verify: Option<String>,
    },
    /// 单独设／改当前目标的验证命令（`/goal verify "<命令>"`；ADR-122 §2.1）。
    SetVerify {
        /// 用户显式给定的验证命令。
        command: String,
    },
    /// 立即用已设验证命令跑一次验证（`/goal verify`；ADR-122 §2.2 用户驱动触发）。
    Verify,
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
    // `/goal verify`：无载荷＝立即验证（用户驱动触发）；有载荷＝设／改验证命令（ADR-122）。
    if command == "goal"
        && let Some(after) = strip_action(body, "verify")
    {
        let payload = after.trim();
        if payload.is_empty() {
            return ParsedGoal::Verify;
        }
        return match parse_verify_payload(payload) {
            Ok(command) => ParsedGoal::SetVerify { command },
            Err(reason) => ParsedGoal::Invalid(reason),
        };
    }
    if command == "target" {
        return goal_text_with_verify(body, false);
    }
    let lower = body.to_ascii_lowercase();
    if lower == "resume" {
        return ParsedGoal::Resume;
    }
    if let Some(after) = strip_action(body, "replace") {
        return goal_text_with_verify(after.trim(), true);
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
    goal_text_with_verify(body, false)
}

/// 去掉开头的一个动作词（大小写不敏感，动作词后必须是空白或结束）。
fn strip_action<'a>(body: &'a str, action: &str) -> Option<&'a str> {
    let head = body.get(..action.len())?;
    if !head.eq_ignore_ascii_case(action) {
        return None;
    }
    let tail = &body[action.len()..];
    if tail.is_empty() || tail.starts_with(char::is_whitespace) {
        Some(tail)
    } else {
        None
    }
}

/// 解析 `--verify "<命令>"` 尾部旗标（ADR-122 §2.1）：旗标前是目标文本，旗标后是用户
/// 显式给定的验证命令；命令可带一对引号，去引号后非空且不超 [`MAX_GOAL_VERIFY_CHARS`]。
fn goal_text_with_verify(body: &str, replace: bool) -> ParsedGoal {
    let mut flag_at = None;
    for (index, _) in body.match_indices("--verify") {
        let before_ok = index == 0 || body[..index].ends_with(char::is_whitespace);
        let after = &body[index + "--verify".len()..];
        let after_ok = after.is_empty() || after.starts_with(char::is_whitespace);
        if before_ok && after_ok {
            flag_at = Some(index);
            break;
        }
    }
    let Some(index) = flag_at else {
        return goal_text(body, replace, None);
    };
    let text = body[..index].trim();
    if text.is_empty() {
        return ParsedGoal::Invalid("--verify 前缺少目标文本");
    }
    match parse_verify_payload(&body[index + "--verify".len()..]) {
        Ok(command) => goal_text(text, replace, Some(command)),
        Err(reason) => ParsedGoal::Invalid(reason),
    }
}

/// 验证命令载荷：去首尾空白与一对匹配引号；空命令与超限显式拒绝。
fn parse_verify_payload(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    let unquoted = if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let command = unquoted.trim();
    if command.is_empty() {
        return Err("验证命令不能为空");
    }
    if command.chars().count() > MAX_GOAL_VERIFY_CHARS {
        return Err("验证命令超过长度上限");
    }
    Ok(command.to_string())
}

fn goal_text(text: &str, replace: bool, verify: Option<String>) -> ParsedGoal {
    if text.is_empty() {
        return ParsedGoal::Invalid("目标文本不能为空");
    }
    if text.chars().count() > MAX_GOAL_CHARS {
        return ParsedGoal::Invalid("目标文本超过 2000 字符上限");
    }
    ParsedGoal::Set {
        text: text.to_string(),
        replace,
        verify,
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
/// 首次设置为 `set`，已有目标为 `replace`；显式 `replace` 与普通写法同义（4.2.0 基线的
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
    set_with_verify(conn, policy, actor, session_id, text, None)
}

/// 设置或替换目标，并可选一并设置验证命令（ADR-122 §2.1：`/goal <目标> --verify "<命令>"`）。
///
/// `verify = None` 表示新目标不带验证门（验证命令须显式给出）；`Some` 时按
/// [`MAX_GOAL_VERIFY_CHARS`] 校验并随 `GoalChanged` 落库。
///
/// # Errors
///
/// 权限拒绝、会话不存在、文本／命令为空或超限、写入失败时返回错误。
pub fn set_with_verify(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    text: &str,
    verify: Option<&str>,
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
    let verify = verify.map(str::trim);
    if let Some(command) = verify {
        if command.is_empty() {
            return Err(WhError::invalid_state("验证命令不能为空"));
        }
        if command.chars().count() > MAX_GOAL_VERIFY_CHARS {
            return Err(WhError::invalid_state(format!(
                "验证命令超过 {MAX_GOAL_VERIFY_CHARS} 字符上限"
            )));
        }
    }
    let existing = whcode_store::current_goal(conn, session_id)?;
    let action = if existing.is_some() { "replace" } else { "set" };
    // 设置或替换目标即换目标：未显式给验证命令时新目标默认不带验证门（ADR-122）。
    let (seq, _) =
        whcode_store::record_goal(conn, session_id, trimmed, "active", action, "user", verify)?;
    Ok(GoalView {
        text: trimmed.to_string(),
        status: "active".to_string(),
        seq,
        verify: verify.map(str::to_string),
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

/// 摘要里目标文本的字符上限（超出截断并加省略号）。
pub const GOAL_SUMMARY_CHARS: usize = 60;

/// 目标摘要行（T447／FR-818／z.G.032）：当前 Goal 文本、待办完成／总数（有进行中时
/// 追加计数）与验证徽标（按事件重放取末行状态；读失败不伪造）。
///
/// 无目标或读取失败返回空串——辅助显示不阻断主流程，也不伪造“0 个目标”。
#[must_use]
pub fn summary_line(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session: &str,
    texts: &whcode_domain::i18n::I18n,
) -> String {
    let Ok(Some(goal)) = crate::current_goal(conn, policy, actor, session) else {
        return String::new();
    };
    let mut text = goal.text.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    if text.chars().count() > GOAL_SUMMARY_CHARS {
        text = text.chars().take(GOAL_SUMMARY_CHARS).collect();
        text.push('…');
    }
    let todos = crate::current_todos(conn, policy, actor, session).ok();
    let mut line = match todos {
        Some(view) if !view.items.is_empty() => {
            let counts = crate::counts_by_status(&view.items);
            let done = counts.get("completed").copied().unwrap_or(0);
            let active = counts.get("in_progress").copied().unwrap_or(0);
            let mut line = texts.resolve_fmt(
                "tui.goal.summary",
                &[
                    ("goal", &text),
                    ("done", &done.to_string()),
                    ("total", &view.items.len().to_string()),
                ],
            );
            // 分组摘要（z.G.032）：有进行中条目时追加计数；0 不占位（正确的空）。
            if active > 0 {
                line.push_str(
                    &texts.resolve_fmt("tui.goal.active", &[("active", &active.to_string())]),
                );
            }
            line
        }
        _ => texts.resolve_fmt("tui.goal.summary_no_todos", &[("goal", &text)]),
    };
    // 验证徽标（ADR-122 §2.7）：按事件重放取末行状态；读失败不伪造（不加徽标）。
    if let Ok(rows) = whcode_store::goal_verification_rows(conn, session)
        && let Ok(timeline) = crate::goal_verification::from_events(session, rows)
    {
        let badge = if timeline.goal_complete() {
            Some("tui.goal.verify_passed")
        } else {
            timeline.entries().last().map(|entry| {
                if entry.status == crate::goal_verification::VerificationStatus::Started {
                    "tui.goal.verify_running"
                } else {
                    "tui.goal.verify_failed"
                }
            })
        };
        if let Some(key) = badge {
            line.push_str(" · ");
            line.push_str(texts.resolve(key));
        }
    }
    line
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
                replace: false,
                verify: None
            }
        );
        assert_eq!(
            parse_command("/target 完成 G4"),
            ParsedGoal::Set {
                text: "完成 G4".to_string(),
                replace: false,
                verify: None
            }
        );
        assert_eq!(parse_command("/goal resume"), ParsedGoal::Resume);
        assert_eq!(
            parse_command("/goal replace 新目标"),
            ParsedGoal::Set {
                text: "新目标".to_string(),
                replace: true,
                verify: None
            }
        );
        // --verify 与 /goal verify 命令（ADR-122 §2.1／§2.2）。
        assert_eq!(
            parse_command("/goal 完成 G4 --verify \"cargo test\""),
            ParsedGoal::Set {
                text: "完成 G4".to_string(),
                replace: false,
                verify: Some("cargo test".to_string())
            }
        );
        assert_eq!(
            parse_command("/target 完成 G4 --verify 'npm test'"),
            ParsedGoal::Set {
                text: "完成 G4".to_string(),
                replace: false,
                verify: Some("npm test".to_string())
            }
        );
        assert_eq!(
            parse_command("/goal replace 新目标 --verify make check"),
            ParsedGoal::Set {
                text: "新目标".to_string(),
                replace: true,
                verify: Some("make check".to_string())
            }
        );
        assert_eq!(
            parse_command("/goal verify \"cargo test\""),
            ParsedGoal::SetVerify {
                command: "cargo test".to_string()
            }
        );
        assert_eq!(parse_command("/goal verify"), ParsedGoal::Verify);
        assert_eq!(
            parse_command("/goal 完成 --verify"),
            ParsedGoal::Invalid("验证命令不能为空")
        );
        assert_eq!(
            parse_command("/goal --verify \"cargo test\""),
            ParsedGoal::Invalid("--verify 前缺少目标文本")
        );
        // 普通文本里的 --verify 不是旗标（词边界不成立）。
        assert_eq!(
            parse_command("/goal 解释 --verify-flag 的含义"),
            ParsedGoal::Set {
                text: "解释 --verify-flag 的含义".to_string(),
                replace: false,
                verify: None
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
                cwd: None,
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

    #[test]
    fn set_with_verify_records_and_validates_command() {
        let conn = migrated();
        let policy = crate::DefaultPolicy;
        let actor = crate::actor_with_all_capabilities("goal-tester");
        let session_id = session(&conn);

        let goal = set_with_verify(
            &conn,
            &policy,
            &actor,
            &session_id,
            "完成 G4",
            Some("cargo test"),
        )
        .expect("目标＋验证命令");
        assert_eq!(goal.verify.as_deref(), Some("cargo test"));
        let current_goal = current(&conn, &policy, &actor, &session_id)
            .expect("读")
            .expect("存在");
        assert_eq!(current_goal.verify.as_deref(), Some("cargo test"));

        // 单独设／改验证命令（`/goal verify "<命令>"`）。
        let changed = set_verify_command(&conn, &policy, &actor, &session_id, "cargo test --all")
            .expect("改验证命令");
        assert_eq!(changed.verify.as_deref(), Some("cargo test --all"));
        assert_eq!(changed.text, "完成 G4", "改命令不改目标文本");

        // 空命令、超限与无目标显式拒绝。
        assert!(
            set_with_verify(&conn, &policy, &actor, &session_id, "目标", Some("  ")).is_err(),
            "空验证命令拒绝"
        );
        assert!(
            set_with_verify(
                &conn,
                &policy,
                &actor,
                &session_id,
                "目标",
                Some(&"x".repeat(MAX_GOAL_VERIFY_CHARS + 1))
            )
            .is_err(),
            "超限验证命令拒绝"
        );
        let other = session(&conn);
        assert!(
            set_verify_command(&conn, &policy, &actor, &other, "cargo test").is_err(),
            "无目标不能设验证命令"
        );
    }
}
