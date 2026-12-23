//! # 编辑用户消息的裁决（FR-834／FR-833；TB-17）
//!
//! 编辑＝“回退到目标轮次之前，再执行新的输入意图”（4.2.0 上游语义）。本模块只给出
//! 可执行计划：目标用户消息、合法的回退边界与待编辑草稿；不写回退事件、不改消息、
//! 不执行 turn。GUI／CUI 拿到计划后先走既有 `session rewind` 再发送新输入。
//!
//! 回退边界必须是目标消息之前最近的 `TurnFinished`（或 0＝会话起点）——半截 turn
//! 不得成为回退点（与 `whcode-store::rewind` 的判定同一口径）。
//!
//! 边界：SQL 只在 `whcode-store`；本模块经查询 API 扫描，有上限，不缓存、不建线程。

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};
use whcode_store::query::{self, Direction, EventPage, MessagePage, MessageRow};

use crate::authz::{Actor, Capability, Policy, require};
use crate::rewind;

/// 查找目标消息的最大扫描条数（有界；超出显式报错）。
pub const MAX_EDIT_SCAN_MESSAGES: usize = 1_000;
/// 查找前一 turn 边界的最大扫描事件数。
pub const MAX_EDIT_SCAN_EVENTS: usize = 2_000;
/// 单页条数。
const PAGE_LIMIT: usize = 200;

/// 用户消息是否可编辑（T464／FR-834；与上游 CLI 投影 `actions.canEdit` 同口径的
/// **单一裁决点**：只开放给最后一条用户消息，且当前无进行中的回合）。
///
/// 前端不得另立规则：本函数是 `canEdit` 的唯一来源，GUI／CUI／Web 均按它决定。
#[must_use]
pub fn can_edit_user_message(
    user_ordinal: usize,
    total_user_messages: usize,
    turn_running: bool,
) -> bool {
    total_user_messages > 0 && user_ordinal + 1 == total_user_messages && !turn_running
}

/// 可见 slash 命令的解析结果（4.2.0 `parseV4VisibleSlashCommand` 的 WHCode 子集）。
///
/// 只解析纯文本；带附件或上下文附件时上游不解析，调用方应直接按普通文本处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibleSlashCommand {
    /// `/compact` 或 `/compress`。
    Compact,
    /// `/goal <目标>`、`/target <目标>` 或 `/goal replace <目标>`。
    SendGoalCommand {
        /// 目标正文（已去掉 `replace` 前缀与首尾空白）。
        objective: String,
    },
    /// `/goal resume`。
    ResumeGoal,
    /// `/goal` 或 `/target` 无参数，或 `replace` 后为空。
    EmptyGoal,
    /// `/goal pause|clear|show`：上游不支持的 Goal 动作。
    UnsupportedGoal {
        /// 动作名。
        action: String,
    },
}

/// 解析纯文本输入中的可见 slash 命令；非命令或未知命令返回 `None`。
#[must_use]
pub fn parse_visible_slash_command(text: &str) -> Option<VisibleSlashCommand> {
    let rest = text.trim().strip_prefix('/')?;
    let (command, args) = match rest.split_once(char::is_whitespace) {
        Some((command, args)) => (command.to_ascii_lowercase(), args.trim()),
        None => (rest.to_ascii_lowercase(), ""),
    };
    match command.as_str() {
        "compact" | "compress" => Some(VisibleSlashCommand::Compact),
        "goal" | "target" => {
            if args.is_empty() {
                return Some(VisibleSlashCommand::EmptyGoal);
            }
            let action = args
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            match action.as_str() {
                "resume" => Some(VisibleSlashCommand::ResumeGoal),
                "pause" | "clear" | "show" => Some(VisibleSlashCommand::UnsupportedGoal { action }),
                "replace" => {
                    let offset = args.find(char::is_whitespace).unwrap_or(args.len());
                    let objective = args[offset..].trim();
                    if objective.is_empty() {
                        Some(VisibleSlashCommand::EmptyGoal)
                    } else {
                        Some(VisibleSlashCommand::SendGoalCommand {
                            objective: objective.to_string(),
                        })
                    }
                }
                _ => Some(VisibleSlashCommand::SendGoalCommand {
                    objective: args.to_string(),
                }),
            }
        }
        _ => None,
    }
}

/// 被编辑消息的原始输入类型（上游 `originalKind` 只有两种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginalInputKind {
    /// 普通文本。
    SendText,
    /// Goal 命令（含 bare objective）。
    SendGoalCommand,
}

/// 编辑后新输入的替换类型（4.2.0 `ReplacementInputKind` 的对齐子集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplacementInputKind {
    /// 普通文本。
    SendText,
    /// Goal 命令。
    SendGoalCommand,
    /// 压缩摘要。
    Compact,
    /// 恢复 Goal。
    ResumeGoal,
    /// 选区副会话（`/side`、`/btw`）。
    CreateSelectionSideSession,
}

/// 由原消息正文判定原始输入类型。
#[must_use]
pub fn original_input_kind(text: &str) -> OriginalInputKind {
    match parse_visible_slash_command(text) {
        Some(VisibleSlashCommand::SendGoalCommand { .. }) => OriginalInputKind::SendGoalCommand,
        _ => OriginalInputKind::SendText,
    }
}

/// 解析编辑后新输入的最终类型（4.2.0 `resolveReplacementSubmission` 的对齐子集）。
///
/// 未显式给出替换类型时：`/compact` 优先；原消息是 Goal 命令则保持 Goal（bare objective
/// 兼容）；否则为普通文本。显式给出时按新文本重新解析；只有显式要求副会话时才识别
/// `/side`／`/btw`。
#[must_use]
pub fn resolve_replacement_kind(
    text: &str,
    explicit: Option<ReplacementInputKind>,
    original: OriginalInputKind,
) -> ReplacementInputKind {
    if explicit.is_none() {
        return match parse_visible_slash_command(text) {
            Some(VisibleSlashCommand::Compact) => ReplacementInputKind::Compact,
            _ if original == OriginalInputKind::SendGoalCommand => {
                ReplacementInputKind::SendGoalCommand
            }
            _ => ReplacementInputKind::SendText,
        };
    }
    if explicit == Some(ReplacementInputKind::CreateSelectionSideSession) {
        let command = text
            .trim()
            .strip_prefix('/')
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or("")
            .to_ascii_lowercase();
        if command == "side" || command == "btw" {
            return ReplacementInputKind::CreateSelectionSideSession;
        }
    }
    match parse_visible_slash_command(text) {
        Some(VisibleSlashCommand::Compact) => ReplacementInputKind::Compact,
        Some(VisibleSlashCommand::SendGoalCommand { .. }) => ReplacementInputKind::SendGoalCommand,
        Some(VisibleSlashCommand::ResumeGoal) => ReplacementInputKind::ResumeGoal,
        _ => ReplacementInputKind::SendText,
    }
}

/// 编辑计划：目标消息、回退边界与草稿正文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditPlan {
    /// 被编辑的用户消息序号（`MSG-<seq>` 的 seq）。
    pub message_seq: i64,
    /// 回退目标（0＝会话起点；否则为前一 `TurnFinished` 的 seq）。
    pub rewind_to_seq: i64,
    /// 草稿正文（原消息内容；编辑后由调用方替换）。
    pub draft: String,
    /// 原消息的输入类型，供编辑后解析替换类型。
    pub original_kind: OriginalInputKind,
}

fn edit_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 生成编辑计划。
///
/// # Errors
///
/// 权限拒绝（需 `session.rewind`）、会话不存在、目标不是有效区内的用户消息、
/// 扫描超过上限或查询失败时返回 [`WhError`]。
pub fn plan_edit(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    message_seq: i64,
) -> Result<EditPlan, WhError> {
    require(policy, actor, Capability::SessionRewind)?;
    if whcode_store::get_session(conn, session_id)?.is_none() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}；用 session list 查看现存会话"),
        ));
    }
    if message_seq < 0 {
        return Err(edit_err("编辑目标序号不得为负"));
    }
    let boundary = rewind::active_boundary(conn, session_id)?;
    if !rewind::seq_is_active(message_seq, boundary) {
        return Err(edit_err(format!(
            "消息 {message_seq} 不在有效对话区（已被回退），不能编辑"
        )));
    }
    let id = format!("MSG-{message_seq}");
    let message = find_message(conn, session_id, &id)?.ok_or_else(|| {
        WhError::new(
            ErrorCode::NotFound,
            format!("消息不存在：{id}；只能编辑已落库的用户消息"),
        )
    })?;
    if message.role != "user" {
        return Err(edit_err(format!(
            "只能编辑用户消息，{id} 的角色是 {}",
            message.role
        )));
    }
    let rewind_to_seq = previous_turn_finished(conn, session_id, message_seq)?.unwrap_or(0);
    Ok(EditPlan {
        message_seq,
        rewind_to_seq,
        original_kind: original_input_kind(&message.content_ref),
        draft: message.content_ref,
    })
}

/// 编辑执行结果（T463／FR-833）：回退视图与被重置的文件数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditApplied {
    /// 回退视图（边界与回退事件序号）。
    pub rewind: rewind::RewindView,
    /// 按前像写回的文件数（含恢复、删除与跳过行；`0` 表示没有可重置文件）。
    pub restored_files: usize,
}

/// 编辑入口的判定（T464／FR-834）：以消息 ID（`MSG-<seq>`）为输入，先按投影的
/// `can_edit` 单一裁决点判定，再给出回退计划。
///
/// Web／CUI 的编辑入口都经本函数消费 `can_edit`：非最后一条用户消息或回合进行中
/// 一律拒绝，不进入回退、不改消息与游标。
///
/// # Errors
///
/// 消息 ID 非法、投影不可读、消息不在有效对话区、不可编辑（含回合进行中）或
/// [`plan_edit`] 的拒绝条件时返回 [`WhError`]。
pub fn chat_edit_plan(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    message_id: &str,
) -> Result<EditPlan, WhError> {
    let Some(seq) = rewind::message_seq(message_id) else {
        return Err(edit_err(format!(
            "消息 ID 形如 MSG-<seq>（实际 {message_id}）"
        )));
    };
    let snapshot = crate::projection::projection_snapshot(
        conn,
        policy,
        actor,
        session_id,
        MAX_EDIT_SCAN_MESSAGES,
    )?;
    let mut found = None;
    for row in &snapshot.rows {
        if let crate::projection::ProjectionRow::UserInput {
            message_id: id,
            can_edit,
            ..
        } = row
            && id == message_id
        {
            found = Some(*can_edit);
            break;
        }
    }
    match found {
        None => Err(edit_err(format!(
            "消息 {message_id} 不在有效对话区（已回退或不是用户消息），不能编辑"
        ))),
        Some(false) => Err(edit_err(
            "只有最后一条用户消息可编辑，且当前回合不得进行中（can_edit=false）",
        )),
        Some(true) => plan_edit(conn, policy, actor, session_id, seq),
    }
}

/// 执行编辑：先按需重置被回退轮次改过的文件，再回退对话到目标边界。
///
/// 顺序固定为“先文件、后对话”：文件恢复失败即中止，不产生回退事件（对话保持原样）；
/// 已写入的文件保留在逐文件结果里，由调用方显式上报（不做静默回滚）。
/// 未勾选重置文件时与 [`plan_edit`] ＋回退同语义。
///
/// # Errors
///
/// 权限拒绝（重置文件另需 `session.restore`）、会话不存在、目标不可编辑、扫描超限、
/// 前像恢复失败（写入中止）或回退写入失败时返回 [`WhError`]。
pub fn apply_edit(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    message_seq: i64,
    reset_files: bool,
    workspace: &std::path::Path,
) -> Result<EditApplied, WhError> {
    let plan = plan_edit(conn, policy, actor, session_id, message_seq)?;
    let mut restored_files = 0_usize;
    if reset_files {
        require(policy, actor, Capability::SessionRestore)?;
        // 新到旧：先撤销最新的写入，避免同一路径多次写到中间态。
        for exec_id in exec_ids_after(conn, session_id, plan.rewind_to_seq)? {
            if whcode_store::preimage::by_exec(conn, session_id, &exec_id)?.is_empty() {
                continue;
            }
            let rows =
                crate::preimage::restore(conn, policy, actor, session_id, workspace, &exec_id)?;
            restored_files += rows.len();
        }
    }
    let rewind = crate::rewind_session(conn, policy, actor, session_id, plan.rewind_to_seq)?;
    Ok(EditApplied {
        rewind,
        restored_files,
    })
}

/// 回退边界之后产生过工具执行的执行 ID（新到旧，去重，有界扫描）。
fn exec_ids_after(
    conn: &Connection,
    session_id: &str,
    boundary: i64,
) -> Result<Vec<String>, WhError> {
    let mut cursor = None;
    let mut scanned = 0_usize;
    let mut seen = std::collections::BTreeSet::new();
    let mut exec_ids: Vec<String> = Vec::new();
    loop {
        let EventPage { items, next } =
            query::events_page(conn, session_id, Direction::Backward, cursor, PAGE_LIMIT)?;
        if items.is_empty() {
            break;
        }
        for event in items {
            if event.seq <= boundary {
                return Ok(exec_ids);
            }
            scanned += 1;
            if event.kind != "ToolCallStarted" {
                continue;
            }
            let value: serde_json::Value =
                serde_json::from_str(&event.payload_json).unwrap_or(serde_json::Value::Null);
            let Some(exec_id) = value.get("exec_id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if seen.insert(exec_id.to_string()) {
                exec_ids.push(exec_id.to_string());
            }
        }
        if scanned >= MAX_EDIT_SCAN_EVENTS {
            return Err(edit_err(format!(
                "查找回退区工具执行超过 {MAX_EDIT_SCAN_EVENTS} 条事件上限；请先手工回退再编辑"
            )));
        }
        match next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    Ok(exec_ids)
}

fn find_message(
    conn: &Connection,
    session_id: &str,
    target: &str,
) -> Result<Option<MessageRow>, WhError> {
    let mut cursor = None;
    let mut scanned = 0_usize;
    loop {
        let MessagePage { items, next } =
            query::messages_page(conn, session_id, Direction::Backward, cursor, PAGE_LIMIT)?;
        if items.is_empty() {
            return Ok(None);
        }
        scanned += items.len();
        if let Some(row) = items.into_iter().find(|row| row.id == target) {
            return Ok(Some(row));
        }
        if scanned >= MAX_EDIT_SCAN_MESSAGES {
            return Err(edit_err(format!(
                "查找编辑目标超过 {MAX_EDIT_SCAN_MESSAGES} 条消息上限；请缩小会话或检查序号"
            )));
        }
        match next {
            Some(next) => cursor = Some(next),
            None => return Ok(None),
        }
    }
}

fn previous_turn_finished(
    conn: &Connection,
    session_id: &str,
    before_seq: i64,
) -> Result<Option<i64>, WhError> {
    let mut cursor = Some(query::EventCursor { seq: before_seq });
    let mut scanned = 0_usize;
    loop {
        let EventPage { items, next } =
            query::events_page(conn, session_id, Direction::Backward, cursor, PAGE_LIMIT)?;
        if items.is_empty() {
            return Ok(None);
        }
        scanned += items.len();
        if let Some(event) = items.into_iter().find(|event| event.kind == "TurnFinished") {
            return Ok(Some(event.seq));
        }
        if scanned >= MAX_EDIT_SCAN_EVENTS {
            return Err(edit_err(format!(
                "查找回退边界超过 {MAX_EDIT_SCAN_EVENTS} 条事件上限；请用 events list 手工确认边界"
            )));
        }
        match next {
            Some(next) => cursor = Some(next),
            None => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::{DefaultPolicy, actor_with_all_capabilities};
    use serde_json::json;
    use whcode_domain::EventKind;
    use whcode_store::apply_migrations;
    use whcode_store::create_session_with_id;
    use whcode_store::turn::{TurnEventDraft, TurnMessageDraft, append_turn};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    /// 追加一轮：TurnStarted＋用户消息先落，TurnFinished 后落（真实交错顺序）。
    /// 返回用户消息的 seq。
    fn seed_turn(conn: &mut Connection, request: &str, prompt: &str, role: &'static str) -> i64 {
        let started = append_turn(
            conn,
            "S-1",
            &[TurnEventDraft {
                kind: EventKind::TurnStarted,
                request_id: Some(request.to_string()),
                tool_call_id: None,
                client_id: None,
                payload: json!({}),
            }],
            &[TurnMessageDraft {
                role,
                content: prompt.to_string(),
                token_count: None,
                parent_id: None,
                tool_call_id: None,
                tool_calls_json: None,
            }],
        )
        .expect("追加开始");
        append_turn(
            conn,
            "S-1",
            &[TurnEventDraft {
                kind: EventKind::TurnFinished,
                request_id: Some(request.to_string()),
                tool_call_id: None,
                client_id: None,
                payload: json!({"termination_reason": "completed"}),
            }],
            &[],
        )
        .expect("追加结束");
        *started.seqs.last().expect("用户消息 seq")
    }

    #[test]
    fn plan_edit_points_at_previous_turn_boundary() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let plan = plan_edit(&conn, &policy, &actor, "S-1", second).expect("第二轮计划");
        assert_eq!(plan.message_seq, second);
        assert_eq!(plan.draft, "第二轮");
        assert!(plan.rewind_to_seq > 0, "第二轮之前有 turn 边界");
        assert!(
            plan.rewind_to_seq > first && plan.rewind_to_seq < second,
            "边界落在第一轮结束之后、被编辑消息之前"
        );

        let plan = plan_edit(&conn, &policy, &actor, "S-1", first).expect("首轮计划");
        assert_eq!(plan.rewind_to_seq, 0, "首轮回退到会话起点");
    }

    #[test]
    fn plan_edit_rejects_non_user_and_inactive_messages() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let _first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let assistant = seed_turn(&mut conn, "req-2", "回答", "assistant");
        let second = seed_turn(&mut conn, "req-3", "第三轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let err = plan_edit(&conn, &policy, &actor, "S-1", assistant).expect_err("非用户消息");
        assert!(err.to_string().contains("只能编辑用户消息"), "{err}");

        // 回退到第二轮之前：第三轮消息进入无效区。
        let boundary = plan_edit(&conn, &policy, &actor, "S-1", second)
            .expect("边界")
            .rewind_to_seq;
        whcode_store::rewind::record_rewind(&conn, "S-1", boundary, "user").expect("回退");
        let err = plan_edit(&conn, &policy, &actor, "S-1", second).expect_err("已回退消息");
        assert!(err.to_string().contains("有效对话区"), "{err}");
    }

    /// T463／FR-833：勾选“同时重置文件”时先写回被回退轮次的前像，再回退对话；
    /// 未勾选时文件不动，只回退。
    #[test]
    fn apply_edit_resets_files_before_rewind() {
        use std::path::PathBuf;

        let dir: PathBuf =
            std::env::temp_dir().join(format!("whcode-edit-apply-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("临时工作区");
        let file = dir.join("a.txt");
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        whcode_store::preimage::record(
            &conn,
            "S-1",
            "TX-1",
            "a.txt",
            "旧内容".len() as i64,
            Some("旧内容"),
            None,
        )
        .expect("前像");
        append_turn(
            &mut conn,
            "S-1",
            &[whcode_store::turn::TurnEventDraft {
                kind: EventKind::ToolCallStarted,
                request_id: Some("req-2".to_string()),
                tool_call_id: Some("TC-1".to_string()),
                client_id: None,
                payload: json!({"tool_name": "write_file", "exec_id": "TX-1"}),
            }],
            &[],
        )
        .expect("工具开始");
        std::fs::write(&file, "新内容").expect("写入");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let applied = apply_edit(&conn, &policy, &actor, "S-1", second, true, &dir).expect("执行");
        assert!(applied.rewind.rewind_seq.is_some(), "回退事件已落");
        assert_eq!(applied.restored_files, 1, "一次前像恢复");
        assert_eq!(
            std::fs::read_to_string(&file).expect("读回"),
            "旧内容",
            "被回退轮次写入的文件已写回前像"
        );

        let keep =
            apply_edit(&conn, &policy, &actor, "S-1", first, false, &dir).expect("不勾选重置");
        assert_eq!(keep.restored_files, 0);
        assert_eq!(std::fs::read_to_string(&file).expect("读回"), "旧内容");
        assert!(keep.rewind.rewind_seq.is_some());

        let _ = std::fs::remove_dir_all(&dir);
        assert!(first >= 0);
    }

    /// T464／FR-834：canEdit 单一裁决点——最后一条用户消息、无进行中回合。
    #[test]
    fn can_edit_user_message_requires_last_message_and_idle_turn() {
        assert!(can_edit_user_message(2, 3, false));
        assert!(!can_edit_user_message(1, 3, false), "非最后一条不可编辑");
        assert!(!can_edit_user_message(2, 3, true), "回合进行中不可编辑");
        assert!(!can_edit_user_message(0, 0, false), "无用户消息不可编辑");
        assert!(!can_edit_user_message(0, 1, true));
    }

    /// 可见 slash 命令按 4.2.0 语义解析；未知命令与普通文本不认。
    #[test]
    fn visible_slash_command_parses_goal_family() {
        assert_eq!(
            parse_visible_slash_command("/compact"),
            Some(VisibleSlashCommand::Compact)
        );
        assert_eq!(
            parse_visible_slash_command("/compress"),
            Some(VisibleSlashCommand::Compact)
        );
        assert_eq!(
            parse_visible_slash_command("/goal resume"),
            Some(VisibleSlashCommand::ResumeGoal)
        );
        assert_eq!(
            parse_visible_slash_command("/goal replace 新目标"),
            Some(VisibleSlashCommand::SendGoalCommand {
                objective: "新目标".to_string()
            })
        );
        assert_eq!(
            parse_visible_slash_command("/target 做 X"),
            Some(VisibleSlashCommand::SendGoalCommand {
                objective: "做 X".to_string()
            })
        );
        assert_eq!(
            parse_visible_slash_command("/goal"),
            Some(VisibleSlashCommand::EmptyGoal)
        );
        assert_eq!(parse_visible_slash_command("普通文本"), None);
        assert_eq!(parse_visible_slash_command("/unknown"), None);
    }

    /// 未显式给替换类型时：compact 优先，Goal 保持 Goal，其他为普通文本。
    #[test]
    fn replacement_kind_resolution_matches_42_semantics() {
        assert_eq!(
            resolve_replacement_kind("继续", None, OriginalInputKind::SendGoalCommand),
            ReplacementInputKind::SendGoalCommand,
            "Goal 的 bare objective 保持 Goal"
        );
        assert_eq!(
            resolve_replacement_kind("继续", None, OriginalInputKind::SendText),
            ReplacementInputKind::SendText
        );
        assert_eq!(
            resolve_replacement_kind("/compact", None, OriginalInputKind::SendText),
            ReplacementInputKind::Compact
        );
        assert_eq!(
            resolve_replacement_kind(
                "/side 看看",
                Some(ReplacementInputKind::CreateSelectionSideSession),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::CreateSelectionSideSession
        );
        assert_eq!(
            resolve_replacement_kind(
                "普通文本",
                Some(ReplacementInputKind::CreateSelectionSideSession),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::SendText,
            "显式副会话但文本不是 side／btw 时退回普通文本"
        );
        assert_eq!(
            resolve_replacement_kind(
                "/goal 做 Y",
                Some(ReplacementInputKind::SendText),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::SendGoalCommand,
            "显式类型不阻止新文本本身是 Goal 命令"
        );
    }

    /// 回退区内没有工具执行时不恢复文件，只回退（不伪造改动）。
    #[test]
    fn apply_edit_without_tool_calls_only_rewinds() {
        let dir: std::path::PathBuf =
            std::env::temp_dir().join(format!("whcode-edit-apply-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        let applied = apply_edit(
            &conn,
            &DefaultPolicy,
            &actor_with_all_capabilities("tester"),
            "S-1",
            second,
            true,
            &dir,
        )
        .expect("执行");
        assert_eq!(applied.restored_files, 0);
        assert!(applied.rewind.rewind_seq.is_some());
        let _ = first;
    }

    #[test]
    fn plan_edit_requires_capability_and_existing_session() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let weak = crate::authz::Actor::new("weak", Vec::new());
        let err = plan_edit(&conn, &DefaultPolicy, &weak, "S-1", 1).expect_err("缺能力");
        assert_eq!(err.code, ErrorCode::PermissionDenied);

        let actor = actor_with_all_capabilities("tester");
        let err = plan_edit(&conn, &DefaultPolicy, &actor, "S-missing", 1).expect_err("会话不存在");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    /// T464／FR-834：Web／CUI 编辑入口按投影 `can_edit` 裁决——只有最后一条用户
    /// 消息可进入回退计划；更早的消息与非法 ID 一律拒绝。
    #[test]
    fn chat_edit_plan_consumes_can_edit() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let plan = chat_edit_plan(&conn, &policy, &actor, "S-1", &format!("MSG-{second}"))
            .expect("最后一条用户消息可编辑");
        assert_eq!(plan.message_seq, second);
        assert_eq!(plan.draft, "第二轮");
        assert!(plan.rewind_to_seq < second, "回退边界必须在目标消息之前");

        let older = chat_edit_plan(&conn, &policy, &actor, "S-1", &format!("MSG-{first}"));
        assert!(older.is_err(), "非最后一条用户消息必须拒绝");

        assert!(
            chat_edit_plan(&conn, &policy, &actor, "S-1", "MSG-x").is_err(),
            "非法消息 ID 必须拒绝"
        );
        assert!(
            chat_edit_plan(&conn, &policy, &actor, "S-1", "MSG-999").is_err(),
            "不存在的消息必须拒绝"
        );
    }

    /// T464／FR-834：编辑只移动回退边界——原消息全部保留、事件表不改写；
    /// 回退后继续追加的新轮次仍在有效区内（游标不漂移）。
    #[test]
    fn apply_edit_preserves_messages_and_cursor() {
        let mut conn = migrated();
        create_session_with_id(&conn, "S-1", "编辑会话", "active", 1_000).expect("创建");
        let first = seed_turn(&mut conn, "req-1", "第一轮", "user");
        let second = seed_turn(&mut conn, "req-2", "第二轮", "user");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let before =
            crate::llm::conversation_tail(&conn, &policy, &actor, "S-1", 100).expect("编辑前历史");
        let applied = apply_edit(
            &conn,
            &policy,
            &actor,
            "S-1",
            second,
            false,
            std::path::Path::new("."),
        )
        .expect("回退");
        assert_eq!(applied.restored_files, 0, "未勾选重置文件不改工作区");
        assert!(applied.rewind.rewind_seq.is_some(), "回退落事件");
        let after =
            crate::llm::conversation_tail(&conn, &policy, &actor, "S-1", 100).expect("编辑后历史");
        assert_eq!(after.len(), 1, "回退只移出上下文：有效区仅剩第一轮");
        assert_eq!(after[0].content, "第一轮");
        // 消息表不改写：被移出有效区的消息仍在存储里。
        let raw = whcode_store::query::messages_page(
            &conn,
            "S-1",
            whcode_store::query::Direction::Forward,
            None,
            100,
        )
        .expect("原始消息页");
        assert_eq!(raw.items.len(), before.len(), "回退不删消息");
        assert!(
            raw.items.iter().any(|row| row.content_ref == "第二轮"),
            "被编辑的消息仍保留在存储"
        );
        let boundary = crate::rewind::active_boundary(&conn, "S-1").expect("边界");
        assert!(boundary.is_some(), "回退后有边界");
        assert!(
            crate::rewind::seq_is_active(first, boundary),
            "被编辑轮次之前的消息仍在有效区"
        );
        assert!(
            !crate::rewind::seq_is_active(second, boundary),
            "被编辑的用户消息移出有效区（事件仍保留）"
        );
    }
}
