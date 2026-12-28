//! 输入区逻辑（草稿、目标队列、技能提及、提交与取消、steer）。

use crate::*;

use iced::Task;
use iced::futures::StreamExt;
use iced::futures::channel::mpsc;
use iced::futures::channel::oneshot;
use whcode_app::commands::FrontendCommand;
use whcode_app::view_source::ViewId;
use whcode_domain::WhError;
use whcode_domain::time::now_ms;

/// composer prompt 历史条数上限（z.M.084／FR-811；与 Web `localStorage` 同口径）。
pub(crate) const PROMPT_HISTORY_LIMIT: usize = 30;

/// 追加一条 prompt 历史（z.M.084／FR-811）：trim 后为空不追加；与末条 trim 后相同不追加
/// （只过滤连续重复，非连续重复保留）；超过上限丢最旧；追加即落盘。
pub(crate) fn prompt_history_push(state: &mut State, text: &str) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    if state.prompt_history.last().map(String::as_str) == Some(trimmed) {
        return;
    }
    state.prompt_history.push(trimmed.to_string());
    if state.prompt_history.len() > PROMPT_HISTORY_LIMIT {
        let drop = state.prompt_history.len() - PROMPT_HISTORY_LIMIT;
        state.prompt_history.drain(0..drop);
    }
    state.save_prompt_history();
}

/// `↑/↓` 历史导航（z.M.084／FR-811）：仅对话视图、非运行态、未开面板，且空输入或已处于
/// 浏览态时接管（不破坏非空草稿的光标导航）。`delta < 0` 上翻到更早条目，`delta > 0`
/// 下翻，越过末条恢复进入浏览前的原草稿并退出浏览态。返回 `true` 表示按键已被消费。
pub(crate) fn prompt_history_move(state: &mut State, delta: i32) -> bool {
    if state.view != ViewId::Chat || state.panels_open || state.palette.open || state.turn_running {
        return false;
    }
    let browsing = state.prompt_history_index.is_some();
    if !browsing && !state.chat_input.trim().is_empty() {
        return false;
    }
    if state.prompt_history.is_empty() {
        return false;
    }
    if delta < 0 {
        match state.prompt_history_index {
            None => {
                state.prompt_history_draft = std::mem::take(&mut state.chat_input);
                state.prompt_history_index = Some(state.prompt_history.len() - 1);
            }
            Some(index) if index > 0 => state.prompt_history_index = Some(index - 1),
            Some(_) => {}
        }
    } else if let Some(index) = state.prompt_history_index {
        if index + 1 < state.prompt_history.len() {
            state.prompt_history_index = Some(index + 1);
        } else {
            state.prompt_history_index = None;
            state.chat_input = std::mem::take(&mut state.prompt_history_draft);
            return true;
        }
    } else {
        return false;
    }
    if let Some(index) = state.prompt_history_index {
        state.chat_input = state.prompt_history[index].clone();
    }
    true
}

/// 提交时退出浏览态并记录快照（z.M.084）：成功完成后由 [`commit_prompt_history`]
/// 写入历史，失败不污染（与上游“发送失败不新增历史”同口径）。
pub(crate) fn begin_prompt_history(state: &mut State, prompt: &str) {
    state.prompt_history_index = None;
    state.prompt_history_draft.clear();
    state.pending_prompt_history = Some(prompt.to_string());
}

/// turn 成功完成后的历史收口（z.M.084）：写入提交时快照并复位浏览态。
pub(crate) fn commit_prompt_history(state: &mut State) {
    if let Some(prompt) = state.pending_prompt_history.take() {
        prompt_history_push(state, &prompt);
    }
    state.prompt_history_index = None;
    state.prompt_history_draft.clear();
}

/// 进度经有界通道 `try_send` 送达（满即丢弃——进度是有损信号）；完成消息经 oneshot
/// 保证送达。执行期间 `turn_running` 冻结其余交互。
/// 草稿晋升标题（首发输入首行截断 60 字符；空输入回默认）。
pub(crate) fn draft_title(input: &str) -> String {
    let first = input.lines().next().unwrap_or_default().trim();
    let title: String = first.chars().take(60).collect();
    if title.trim().is_empty() {
        "新任务".to_string()
    } else {
        title
    }
}

/// T447：聊天输入中的 `/goal`／`/target` 路由——不落模型；运行时入队保序。
pub(crate) fn handle_goal_input(state: &mut State, parsed: whcode_app::ParsedGoal) {
    state.chat_input.clear();
    match parsed {
        whcode_app::ParsedGoal::NotGoal => {}
        whcode_app::ParsedGoal::Empty => {
            state.chat_last = Some(state.texts.resolve("gui.goal.empty").to_string());
        }
        whcode_app::ParsedGoal::Unsupported(action) => {
            state.chat_last = Some(
                state
                    .texts
                    .resolve_fmt("gui.goal.unsupported", &[("action", action)]),
            );
        }
        whcode_app::ParsedGoal::Invalid(reason) => {
            state.chat_last = Some(
                state
                    .texts
                    .resolve_fmt("gui.goal.invalid", &[("reason", reason)]),
            );
        }
        whcode_app::ParsedGoal::Resume => dispatch_goal(state, PendingGoalCommand::Resume),
        whcode_app::ParsedGoal::Set { text, verify, .. } => {
            dispatch_goal(state, PendingGoalCommand::Set { text, verify });
        }
        whcode_app::ParsedGoal::SetVerify { command } => {
            dispatch_goal(state, PendingGoalCommand::SetVerify(command));
        }
        whcode_app::ParsedGoal::Verify => dispatch_goal(state, PendingGoalCommand::Verify),
    }
}

/// 目标命令落点：运行中入队（有界、保序），空闲直接执行。
pub(crate) fn dispatch_goal(state: &mut State, command: PendingGoalCommand) {
    let Some(session) = state.selected_session().as_deref().map(str::to_string) else {
        state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
        return;
    };
    if state.turn_running {
        if state.pending_goal.len() >= GOAL_QUEUE_CAPACITY {
            state.chat_last = Some(state.texts.resolve_fmt(
                "gui.goal.queue_full",
                &[("max", &GOAL_QUEUE_CAPACITY.to_string())],
            ));
            return;
        }
        state.pending_goal.push_back(command);
        let position = state.pending_goal.len();
        state.chat_last = Some(
            state
                .texts
                .resolve_fmt("gui.goal.queued", &[("n", &position.to_string())]),
        );
        return;
    }
    execute_goal(state, session, command);
}

/// 经命令门面执行一条目标命令（与面板／Web 同一路径）。
pub(crate) fn execute_goal(state: &mut State, session_id: String, command: PendingGoalCommand) {
    let command = match command {
        PendingGoalCommand::Set { text, verify } => FrontendCommand::GoalSet {
            session_id,
            text,
            verify,
        },
        PendingGoalCommand::SetVerify(command) => FrontendCommand::GoalVerifySet {
            session_id,
            command,
        },
        PendingGoalCommand::Resume => FrontendCommand::GoalResume { session_id },
        PendingGoalCommand::Verify => {
            // 用户驱动验证（ADR-122 §2.2）：经装配根执行器（持连接、工作区与 shell 治理）。
            let Some(executor) = state.executor.clone() else {
                state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
                return;
            };
            match executor.verify_goal(&session_id) {
                Ok(outcome) => {
                    let key = if outcome.passed {
                        "gui.goal.verify_passed"
                    } else {
                        "gui.goal.verify_failed"
                    };
                    state.chat_last = Some(
                        state
                            .texts
                            .resolve_fmt(key, &[("n", &outcome.iteration.to_string())]),
                    );
                }
                Err(err) => {
                    state.chat_last = Some(
                        state
                            .texts
                            .resolve_fmt("gui.goal.verify_error", &[("error", &err.to_string())]),
                    );
                }
            }
            state.prepare();
            return;
        }
    };
    execute(state, command);
}

/// 草稿 pane 首发晋升（T442／G2-06）：创建正式会话并原地绑定；失败显式提示。
///
/// 返回 `false` 时调用方不继续提交（未接入执行器、门面拒绝或返回形状不符）。
pub(crate) fn promote_draft(state: &mut State) -> bool {
    let Some(executor) = state.executor.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return false;
    };
    let title = draft_title(&state.chat_input);
    match executor.execute(FrontendCommand::SessionNew {
        title,
        model: None,
        now_ms: now_ms(),
    }) {
        Ok(whcode_app::commands::CommandOutcome::Session(row)) => {
            if let Some(index) = state.session_ids.iter().position(|id| *id == row.id) {
                state.selected = Some(index);
            }
            state.draft_active = false;
            state.assign_focused_pane(Some(row.id.clone()));
            state.prepare();
            true
        }
        Ok(_) => {
            state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
            false
        }
        Err(err) => {
            state.chat_last = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
            false
        }
    }
}

/// 技能目录摘要（T449／FR-820）：`/skills` 显式触发一次扫描；只读列出前 8 项，
/// 不执行 Hook、不注入正文、不发送模型。
pub(crate) fn skill_catalog_line(state: &State) -> String {
    let panels = state.source.panels(state.selected_session().as_deref());
    if panels.skills.is_empty() {
        return state.texts.resolve("gui.skill.empty").to_string();
    }
    let names: Vec<String> = panels
        .skills
        .iter()
        .take(8)
        .map(|skill| format!("${}", skill.name))
        .collect();
    state.texts.resolve_fmt(
        "gui.skill.list",
        &[
            ("count", &panels.skills.len().to_string()),
            ("names", &names.join(" · ")),
        ],
    )
}

/// `$` mention 查询（T449／FR-820）：取输入末尾 token；以 `$` 开头时返回其后的前缀。
pub(crate) fn skill_mention_query(input: &str) -> Option<&str> {
    input.split_whitespace().last()?.strip_prefix('$')
}

/// 按前缀过滤技能名（大小写不敏感；最多 8 项，与 `/skills` 摘要同界）。
pub(crate) fn skill_mention_candidates(state: &State, query: &str) -> Vec<String> {
    let panels = state.source.panels(state.selected_session().as_deref());
    let lower = query.to_lowercase();
    panels
        .skills
        .iter()
        .filter(|skill| lower.is_empty() || skill.name.to_lowercase().starts_with(&lower))
        .take(8)
        .map(|skill| skill.name.clone())
        .collect()
}

/// GUI 本地斜杠命令目录（z.M.083／FR-815）：名称＋描述文案键（顺序即展示顺序；
/// 与 `chat_submit` 的本地命令集同源）。
pub(crate) const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("new", "gui.slash.desc.new"),
    ("rename", "gui.slash.desc.rename"),
    ("archive", "gui.slash.desc.archive"),
    ("unarchive", "gui.slash.desc.unarchive"),
    ("delete", "gui.slash.desc.delete"),
    ("models", "gui.slash.desc.models"),
    ("skill", "gui.slash.desc.skill"),
    ("theme", "gui.slash.desc.theme"),
    ("compact", "gui.slash.desc.compact"),
    ("side", "gui.slash.desc.side"),
    ("goal", "gui.slash.desc.goal"),
    ("help", "gui.slash.desc.help"),
];

/// `/` 查询（z.M.083／FR-815）：输入以 `/` 开头且尚未进入参数（首个空白前）时返回
/// 命令前缀；出现空白后不再接管（用户已在填参数，面板关闭）。
pub(crate) fn slash_query(input: &str) -> Option<&str> {
    let rest = input.trim_start().strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// 按前缀过滤斜杠命令（大小写不敏感；目录为静态有界 12 条，全量展示不截断）。
pub(crate) fn slash_command_matches(query: &str) -> Vec<(&'static str, &'static str)> {
    let lower = query.to_lowercase();
    SLASH_COMMANDS
        .iter()
        .copied()
        .filter(|(name, _)| name.starts_with(&lower))
        .collect()
}

/// `/` 面板技能候选（z.M.083／FR-820）：与 `$` 面板同源（`panels.skills`）与前缀过滤，
/// 附本地化描述；未注入为空。
pub(crate) fn slash_skill_matches(state: &State, query: &str) -> Vec<(String, String)> {
    let panels = state.source.panels(state.selected_session().as_deref());
    let lower = query.to_lowercase();
    panels
        .skills
        .iter()
        .filter(|skill| lower.is_empty() || skill.name.to_lowercase().starts_with(&lower))
        .take(8)
        .map(|skill| (skill.name.clone(), skill.description.clone()))
        .collect()
}

/// `/` 面板子代理候选（z.M.083）：内置代理名（`subagent_rows`，来自子代理模型源），
/// 前缀过滤、最多 8 项；未注入为空（不伪造代理名）。
pub(crate) fn slash_subagent_matches(state: &State, query: &str) -> Vec<String> {
    let lower = query.to_lowercase();
    state
        .subagent_rows
        .as_ref()
        .map(|rows| {
            rows.iter()
                .map(|row| row.agent.clone())
                .filter(|name| lower.is_empty() || name.to_lowercase().starts_with(&lower))
                .take(8)
                .collect()
        })
        .unwrap_or_default()
}

/// 把输入末尾的 `$query` 替换为 `$name `；末尾没有 mention 时追加（不误改历史 `$`）。
pub(crate) fn apply_skill_mention(input: &mut String, name: &str) {
    let mention = format!("${name}");
    if let Some(pos) = input.rfind('$') {
        let tail = &input[pos + 1..];
        if !tail.contains(char::is_whitespace) {
            input.truncate(pos);
            input.push_str(&mention);
            input.push(' ');
            return;
        }
    }
    if !input.is_empty() && !input.ends_with(' ') {
        input.push(' ');
    }
    input.push_str(&mention);
    input.push(' ');
}

/// `#` 会话 mention 查询（z.M.082／FR-811）：取输入末尾 token；以 `#` 开头时返回其后的前缀。
pub(crate) fn session_mention_query(input: &str) -> Option<&str> {
    input.split_whitespace().last()?.strip_prefix('#')
}

/// 按前缀过滤会话候选（标题或 ID，大小写不敏感；最多 8 项）。返回 `(标题, ID)`；
/// 候选来自已加载的会话清单（`all_sessions`），空 query 列最近 8 条。
pub(crate) fn session_mention_candidates(state: &State, query: &str) -> Vec<(String, String)> {
    let lower = query.to_lowercase();
    state
        .all_sessions
        .iter()
        .filter(|row| {
            lower.is_empty()
                || row.title.to_lowercase().contains(&lower)
                || row.id.to_lowercase().contains(&lower)
        })
        .take(8)
        .map(|row| (row.title.clone(), row.id.clone()))
        .collect()
}

/// 把输入末尾的 `#query` 替换为 `#标题 `；末尾没有 mention 时追加（不误改历史 `#`）。
pub(crate) fn apply_session_mention(input: &mut String, title: &str) {
    let mention = format!("#{title}");
    if let Some(pos) = input.rfind('#') {
        let tail = &input[pos + 1..];
        if !tail.contains(char::is_whitespace) {
            input.truncate(pos);
            input.push_str(&mention);
            input.push(' ');
            return;
        }
    }
    if !input.is_empty() && !input.ends_with(' ') {
        input.push(' ');
    }
    input.push_str(&mention);
    input.push(' ');
}

/// 编辑提交（T464／FR-834）：先按编辑计划回退到目标轮次之前，再重发新文本。
///
/// 回退失败不发送、不勾销编辑态；回退成功后清空编辑态并复用普通发送。
pub(crate) fn edit_submit(state: &mut State, ordinal: usize) -> Task<Message> {
    let Some(session) = state.selected_session() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
        return Task::none();
    };
    let Some(plan) = state.source.edit_plan(&session, ordinal) else {
        state.chat_last = Some(state.texts.resolve("gui.chat.edit_failed").to_string());
        return Task::none();
    };
    let Some(executor) = state.executor.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return Task::none();
    };
    // T463／FR-833：勾选“同时重置文件”走装配根的先恢复后回退；未勾选保持原回退。
    let reset_files = state.edit_reset_files;
    let outcome = if reset_files {
        match executor.edit_replace(&session, plan.message_seq, true) {
            Ok(applied) => Some(format!(
                "{}：{}",
                state.texts.resolve("gui.chat.edited"),
                state.texts.resolve_fmt(
                    "gui.chat.edit_restored",
                    &[("n", &applied.restored_files.to_string())],
                )
            )),
            Err(err) => {
                state.chat_last = Some(format!(
                    "{}: {err}",
                    state.texts.resolve("gui.chat.edit_failed")
                ));
                return Task::none();
            }
        }
    } else {
        match executor.execute(FrontendCommand::SessionRewind {
            session_id: session,
            to_seq: plan.rewind_to_seq,
        }) {
            Ok(rewound) => Some(op_outcome_text(&rewound)),
            Err(err) => {
                state.chat_last = Some(format!(
                    "{}: {err}",
                    state.texts.resolve("gui.chat.edit_failed")
                ));
                return Task::none();
            }
        }
    };
    state.op_feedback = outcome;
    state.editing_user = None;
    state.edit_reset_files = false;
    state.prepare();
    chat_submit(state)
}

/// 运行中提交普通提示（z.A.002／FR-808，ADR-100）：入队投喂进当前 turn 的有界队列，
/// 不新起 turn。成功才清空输入；满队列／无队列显式提示，不静默丢弃。
pub(crate) fn steer_from_input(state: &mut State) {
    let text = state.chat_input.trim().to_string();
    if text.is_empty() {
        return;
    }
    let Some(handle) = state.steer.as_ref() else {
        state.chat_last = Some(state.texts.resolve("gui.palette.busy").to_string());
        return;
    };
    let queued = handle.len();
    match handle.send(&text) {
        Ok(()) => {
            state.chat_input.clear();
            state.prompt_history_index = None;
            prompt_history_push(state, &text);
            state.chat_last = Some(format!(
                "已投喂（队列 {}/{}，将在下一步生效）",
                queued,
                whcode_app::turn::STEER_QUEUE_CAPACITY
            ));
        }
        Err(err) => {
            state.chat_last = Some(format!("投喂被拒绝：{err}"));
        }
    }
}

pub(crate) fn chat_submit(state: &mut State) -> Task<Message> {
    // 斜杠命令（ADR-102 功能对齐）：GUI 本地动作，不经模型、不写事件。
    // whcode composer 支持 `/` 唤起命令；这里给出等价的最小命令集，全部对应既有动作。
    let typed = state.chat_input.trim().to_string();
    // T447／FR-818：`/goal`／`/target` 是会话状态命令，不落模型、不降级为普通提示。
    let goal = whcode_app::parse_goal_command(&typed);
    if !matches!(goal, whcode_app::ParsedGoal::NotGoal) {
        handle_goal_input(state, goal);
        return Task::none();
    }
    if let Some(rest) = typed.strip_prefix('/') {
        let name = rest.split_whitespace().next().unwrap_or_default();
        let action = match name {
            "new" => Some(Message::OpStart(OpMode::SessionNew)),
            "rename" => Some(Message::OpStart(OpMode::SessionRename)),
            "archive" => Some(Message::OpStart(OpMode::SessionArchive { archived: true })),
            "unarchive" => Some(Message::OpStart(OpMode::SessionArchive { archived: false })),
            "delete" => Some(Message::OpStart(OpMode::SessionDelete)),
            "models" => Some(Message::ShowModels),
            "skill" | "skills" => Some(Message::ShowSkills),
            "theme" => Some(Message::CycleTheme),
            "help" => None,
            "compact" | "compress" => {
                state.chat_input.clear();
                if state.turn_running {
                    state.chat_last = Some(state.texts.resolve("gui.plan.busy").to_string());
                    return Task::none();
                }
                let Some(llm) = state.llm.clone() else {
                    state.chat_last =
                        Some(state.texts.resolve("gui.chat.not_supported").to_string());
                    return Task::none();
                };
                let Some(session) = state.selected_session() else {
                    state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                    return Task::none();
                };
                let provider = if state.chat_provider.trim().is_empty() {
                    llm.profiles().into_iter().next()
                } else {
                    Some(state.chat_provider.clone())
                };
                let Some(provider) = provider else {
                    state.chat_last = Some("压缩：没有可用剖面".to_string());
                    return Task::none();
                };
                state.chat_last = Some("压缩中…".to_string());
                let (tx, rx) = oneshot::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(llm.compact(&session, &provider));
                });
                return Task::stream(iced::futures::stream::once(async move {
                    match rx.await {
                        Ok(result) => Message::CompactDone(result),
                        Err(_) => Message::CompactDone(Err(WhError::invalid_state(
                            "压缩完成通道关闭（后台线程提前终止）",
                        ))),
                    }
                }));
            }
            "side" | "btw" => {
                state.chat_input.clear();
                if state.turn_running {
                    state.chat_last = Some(state.texts.resolve("gui.plan.busy").to_string());
                    return Task::none();
                }
                let objective = rest
                    .split_once(char::is_whitespace)
                    .map(|(_, args)| args.trim().to_string())
                    .unwrap_or_default();
                if objective.is_empty() {
                    state.chat_last = Some("副会话需要选区或提示正文（/side <内容>）".to_string());
                    return Task::none();
                }
                let Some(llm) = state.llm.clone() else {
                    state.chat_last =
                        Some(state.texts.resolve("gui.chat.not_supported").to_string());
                    return Task::none();
                };
                let Some(session) = state.selected_session() else {
                    state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                    return Task::none();
                };
                state.chat_last = Some("创建副会话中…".to_string());
                let (tx, rx) = oneshot::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(llm.side_session(&session, &objective));
                });
                return Task::stream(iced::futures::stream::once(async move {
                    match rx.await {
                        Ok(result) => Message::SideSessionDone(result),
                        Err(_) => Message::SideSessionDone(Err(WhError::invalid_state(
                            "副会话完成通道关闭（后台线程提前终止）",
                        ))),
                    }
                }));
            }
            _ => {
                state.chat_input.clear();
                state.chat_last = Some(
                    state
                        .texts
                        .resolve_fmt("gui.chat.slash.unknown", &[("name", name)]),
                );
                return Task::none();
            }
        };
        state.chat_input.clear();
        match action {
            Some(message) => return update(state, message),
            None => {
                state.chat_last = Some(state.texts.resolve("gui.chat.slash.help").to_string());
                return Task::none();
            }
        }
    }
    let Some(llm) = state.llm.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return Task::none();
    };
    if state.chat_input.trim().is_empty() {
        state.chat_last = Some(state.texts.resolve("gui.chat.empty").to_string());
        return Task::none();
    }
    let session = match state.selected_session() {
        Some(session) => session,
        None => {
            // 任务草稿首发：未持久草稿 pane 在此刻晋升为正式会话（whcode draft 语义）。
            if !state.draft_active {
                state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            }
            if !promote_draft(state) {
                return Task::none();
            }
            let Some(session) = state.selected_session() else {
                state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            session
        }
    };
    let provider = if state.chat_provider.trim().is_empty() {
        llm.profiles().into_iter().next().unwrap_or_default()
    } else {
        state.chat_provider.trim().to_string()
    };
    // T469／FR-839：模型与思考档位取提交时快照（None = 剖面默认／自动档位）；
    // 后台线程只持有这两个字符串，不再读界面状态。
    let model = state
        .chat_model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let thinking_level = state
        .chat_thinking
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let prompt = std::mem::take(&mut state.chat_input);
    // z.M.084／FR-811：提交成功完成后才写入历史（失败不污染），并退出历史浏览态。
    begin_prompt_history(state, &prompt);
    // 草稿已转为正式提示：清空持久化草稿（保留 draft_owner，后续输入继续归属本会话）。
    state.save_draft();
    state.active_turn_session = state.selected_session();
    // 提交前最后一次读历史（连接锁仍空闲；turn 运行期间不再触库）。
    state.refresh_chat_history();
    // ADR-087 修订：request_id 提交前预生成（确定性取消），运行中存于状态供
    // Esc／取消按钮直达执行器，不再从完成摘要反解析。
    let request_id = whcode_app::llm::generate_request_id(&session, &provider, &prompt, now_ms());
    // 附件（T463／ADR-128）：GUI 只传工作区相对路径，字节读取与上限裁决在应用层。
    let attachment_specs: Vec<whcode_app::attachments::AttachmentSpec> = state
        .attachments
        .iter()
        .map(|item| whcode_app::attachments::AttachmentSpec::WorkspaceFile(item.name.clone()))
        .collect();
    // z.A.002／FR-808（ADR-100）：界面持有投喂队列，执行器拿到同一队列；
    // 运行中提交普通提示投喂进它，ChatDone 收口释放。
    let steer = whcode_app::turn::SteerHandle::new();
    state.steer = Some(steer.clone());
    // z.B.012／FR-810：工具搜索开关随本 turn 快照进执行器（缺省关）。
    let controls = whcode_app::turn::TurnControls {
        steer: Some(steer),
        tool_search: state.tool_search,
    };
    state.turn_running = true;
    state.active_request_id = Some(request_id.clone());
    state.chat_progress = 0;
    state.chat_streaming.clear();
    state.tool_cards.clear();
    state.approval = None;
    state.approval_status = None;
    let (progress_tx, progress_rx) = mpsc::channel::<Message>(8);
    // 工具信号与审批走同一条有界通道（64）：卡片丢帧可接受；审批发送失败按不可用处理。
    let (signal_tx, signal_rx) = mpsc::channel::<Message>(64);
    let approvals = std::sync::Arc::new(GuiApprovals {
        inner: whcode_app::approval::InteractiveApprovals::new(),
        tx: signal_tx.clone(),
    });
    state.approvals = Some(std::sync::Arc::clone(&approvals));
    let (done_tx, done_rx) = oneshot::channel::<Result<String, WhError>>();
    std::thread::spawn(move || {
        let progress = |count: u64, delta: &str| {
            // 有界通道 try_send（&mut self，故每次克隆 Sender 保持 Fn）；满即丢弃
            // （进度是有损信号；完成消息走 oneshot 保证送达）。
            let mut sender = progress_tx.clone();
            let _ = sender.try_send(Message::ChatProgress(count, delta.to_string()));
        };
        let observer = |signal: whcode_app::turn::TurnSignal| {
            let mut sender = signal_tx.clone();
            let _ = sender.try_send(Message::ToolSignal(signal));
        };
        let result = llm.run_with_progress(
            &session,
            &provider,
            model.as_deref(),
            thinking_level.as_deref(),
            &prompt,
            &request_id,
            &attachment_specs,
            &controls,
            &progress,
            Some(&observer),
            Some(approvals.as_ref() as &dyn whcode_app::approval::ApprovalAnswerer),
        );
        let _ = done_tx.send(result);
    });
    let done_stream = iced::futures::stream::once(async move {
        match done_rx.await {
            Ok(result) => Message::ChatDone(result),
            Err(_) => Message::ChatDone(Err(WhError::invalid_state(
                "对话完成通道关闭（后台线程提前终止）",
            ))),
        }
    });
    Task::stream(progress_rx.chain(signal_rx).chain(done_stream))
}

/// 取消正在运行的调用（ADR-087 修订：请求 ID 取提交前预生成的
/// `active_request_id`——不再从完成摘要反解析，运行中取消才真正可达）。
pub(crate) fn chat_cancel(state: &mut State) {
    let Some(llm) = state.llm.as_ref() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return;
    };
    let Some(request_id) = state.active_request_id.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.no_request").to_string());
        return;
    };
    match llm.cancel(&request_id) {
        Ok(summary) => state.chat_last = Some(summary),
        Err(err) => {
            state.chat_last = Some(format!("{}: {err}", state.texts.resolve("gui.chat.error")));
        }
    }
}
