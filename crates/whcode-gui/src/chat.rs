//! 会话工作区（分屏、活动摘要、聊天面板、op 面板、检查点）。

use crate::*;

use iced::widget::{
    button, column, container, mouse_area, pick_list, row, scrollable, stack, text_input, tooltip,
};
use iced::{Element, Length, Padding};
use whcode_app::SessionSort;
use whcode_app::diff_fold::{DiffRenderRow, fold_diff_lines};
use whcode_app::view_source::ViewId;
use whcode_domain::i18n::is_rtl_locale;
use whcode_domain::time::now_ms;

/// 分屏工作区（T443／FR-814）：1 个窗格走既有单栏；2—4 个窗格按宽度比例并排。
///
/// 焦点窗格沿用完整对话面板（历史＋composer），非焦点窗格只读最近若干条预览——
/// 输入焦点唯一，避免同一份 `chat_input` 被多个窗格同时改写。关闭窗格不发会话命令，
/// 会话继续在后台运行。
pub(crate) fn chat_workspace(state: &State) -> Element<'_, Message> {
    let workspace: Element<'_, Message> = if state.pane_count <= 1 {
        chat_panel(state)
    } else {
        let mut columns: Vec<Element<'_, Message>> = Vec::new();
        for index in 0..usize::from(state.pane_count) {
            let focused = index == usize::from(state.pane_focus);
            let body: Element<'_, Message> = if focused {
                chat_panel(state)
            } else {
                pane_transcript(state, index)
            };
            let portion = (state.pane_widths[index].clamp(0.05, 1.0) * 1000.0).round() as u16;
            columns.push(
                container(column![pane_header(state, index, focused), body])
                    .width(Length::FillPortion(portion))
                    .height(Length::Fill)
                    .into(),
            );
        }
        row(columns).spacing(SPF_2).height(Length::Fill).into()
    };
    column![pane_count_strip(state), workspace]
        .spacing(SPF_1)
        .height(Length::Fill)
        .into()
}

/// 窗格数快捷条（T443）：四个小按钮直达 1—4 窗格；当前值高亮。
pub(crate) fn pane_count_strip(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut buttons: Vec<Element<'_, Message>> = Vec::new();
    for count in 1..=MAX_PANES {
        let current = state.pane_count == count;
        let button = button(colored_line(
            &format!("{count}"),
            current,
            if current { FONT_SM } else { FONT_BASE },
            control_colors(theme).subtle,
        ))
        .on_press_maybe(
            state
                .executor
                .is_some()
                .then_some(Message::PaneCount(count)),
        )
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        buttons.push(button.into());
    }
    container(row(buttons).spacing(SPF_1))
        .width(Length::Fill)
        .into()
}

/// 窗格标题栏：序号、焦点标记、会话标题与关闭按钮（焦点点击切换）。
/// 窗格会话选择项（T443）：显示标题，值保持稳定会话标识。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PaneChoice {
    id: String,
    title: String,
}

impl std::fmt::Display for PaneChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.title)
    }
}

pub(crate) fn pane_header(state: &State, index: usize, focused: bool) -> Element<'_, Message> {
    let theme = state.theme;
    let session_id = state.pane_sessions[index].as_deref();
    let title = session_id
        .and_then(|id| {
            state
                .sidebar_sessions
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.title.clone())
        })
        .unwrap_or_else(|| state.texts.resolve("gui.pane.empty").to_string());
    let marker = if focused { "> " } else { "  " };
    let label = format!("{marker}{}. {title}", index + 1);
    let focus_button = button(rich_line(&label, focused, FONT_SM))
        .on_press(Message::PaneFocus(index as u8))
        .padding([SP_1, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut row_items: Vec<Element<'_, Message>> = vec![focus_button.into()];
    if state.pane_count > 1 {
        // 窗格内切换会话（T443）：选择器直接改本窗格绑定，不先移动焦点。
        let choices: Vec<PaneChoice> = state
            .sidebar_sessions
            .iter()
            .map(|row| PaneChoice {
                id: row.id.clone(),
                title: row.title.clone(),
            })
            .collect();
        let selected =
            session_id.and_then(|id| choices.iter().find(|choice| choice.id == id).cloned());
        let selector = pick_list(choices, selected, move |choice: PaneChoice| {
            Message::PaneSelect(index as u8, Some(choice.id))
        })
        .text_size(FONT_XS)
        .width(Length::Fixed(110.0))
        .placeholder(state.texts.resolve("gui.pane.select"));
        row_items.push(selector.into());
        let close = button(colored_line(
            "×",
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ))
        .on_press(Message::PaneClose(index as u8))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        row_items.push(close.into());
    }
    container(row(row_items).spacing(SPF_1))
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 非焦点窗格：只读对话预览（有界条数与字符数；空会话不伪造历史）。
pub(crate) fn pane_transcript(state: &State, index: usize) -> Element<'_, Message> {
    let entries = &state.pane_previews[index];
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    if entries.is_empty() {
        lines.push(colored_line(
            state.texts.resolve("gui.pane.empty"),
            false,
            FONT_SM,
            control_colors(state.theme).subtle,
        ));
    } else {
        for (role, content) in entries {
            let mut text = String::new();
            for (count, ch) in content.chars().enumerate() {
                if count >= PANE_PREVIEW_CHARS {
                    text.push('…');
                    break;
                }
                text.push(ch);
            }
            lines.push(rich_line(&format!("[{role}] {text}"), false, FONT_SM));
        }
    }
    scrollable(column(lines).spacing(SPF_1))
        .height(Length::Fill)
        .into()
}

/// Activity 胶囊与详情（T462／FR-832）：主数字与失败数分列，停止只在详情。
///
/// 只读 `tool_cards` 快照；详情行数有界（[`ACTIVITY_PANEL_ROWS`]），超出注总数。
/// Activity 胶囊文案（T462／FR-832）：有运行项显示运行数，否则显示已结束数；失败单独追加。
pub(crate) fn activity_label(state: &State, activity: ActivitySummary) -> String {
    let base = match activity.primary() {
        Some(number) if activity.running > 0 => state
            .texts
            .resolve_fmt("gui.activity.active", &[("n", &number.to_string())]),
        Some(number) => state
            .texts
            .resolve_fmt("gui.activity.finished", &[("n", &number.to_string())]),
        None => state.texts.resolve("gui.activity.title").to_string(),
    };
    if activity.failed > 0 {
        format!(
            "{base} · {}",
            state.texts.resolve_fmt(
                "gui.activity.failed",
                &[("n", &activity.failed.to_string())]
            )
        )
    } else {
        base
    }
}

/// 会话摘要的胶囊顺序与文案（T462／FR-832）：Goal → Todo → Changes → Activity。
/// 空类别不占位，顺序固定；Todo 只读最近一次整表快照。
pub(crate) fn summary_capsule_labels(state: &State) -> Vec<(&'static str, String)> {
    let mut labels = Vec::new();
    if !state.snapshot.goal_summary.is_empty() {
        labels.push(("goal", state.snapshot.goal_summary.clone()));
    }
    if let Some(view) = state.todos.as_ref().filter(|view| !view.items.is_empty()) {
        let counts = whcode_app::counts_by_status(&view.items);
        let done = counts.get("completed").copied().unwrap_or(0);
        labels.push((
            "todo",
            state.texts.resolve_fmt(
                "gui.todo.count",
                &[
                    ("done", &done.to_string()),
                    ("total", &view.items.len().to_string()),
                ],
            ),
        ));
    }
    if let Some(changes) = state
        .file_changes
        .as_deref()
        .filter(|changes| !changes.is_empty())
    {
        labels.push((
            "changes",
            state
                .texts
                .resolve_fmt("gui.changes.count", &[("n", &changes.len().to_string())]),
        ));
    }
    let activity = activity_summary(&state.tool_cards);
    if activity.is_visible() {
        labels.push(("activity", activity_label(state, activity)));
    }
    labels
}

/// 活动历史目录（z.M.107）：只读子代理运行历史（`panels.subagents`），有界；不触库。
pub(crate) const ACTIVITY_CATALOG_ROWS: usize = 32;

/// 活动历史目录（z.M.107）：头部＋有界子代理运行历史，只在展开时调用。
pub(crate) fn activity_catalog(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    let header: Vec<Element<'_, Message>> = vec![
        rich_line(
            state.texts.resolve("settings.panels.subagents.title"),
            false,
            FONT_XS,
        ),
        container(column![]).width(Length::Fill).into(),
        button(rich_line(
            state.texts.resolve("gui.activity.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ActivityCatalogClose)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    ];
    lines.push(row(header).align_y(iced::Alignment::Center).into());
    if state.panels.subagents.is_empty() {
        lines.push(colored_line(
            state.texts.resolve("settings.panels.subagents.empty"),
            false,
            FONT_XS,
            subtle,
        ));
    } else {
        for run in state.panels.subagents.iter().take(ACTIVITY_CATALOG_ROWS) {
            let mut line = format!(
                "{} · {}",
                run.exec_id,
                state.texts.resolve(subagent_state_key(run.state))
            );
            if let Some(reason) = run.termination.as_deref() {
                line.push_str(&format!(" · {reason}"));
            }
            if let Some(iterations) = run.iterations {
                line.push_str(" · ");
                line.push_str(&state.texts.resolve_fmt(
                    "settings.panels.subagents.iterations",
                    &[("n", &iterations.to_string())],
                ));
            }
            if let Some(ms) = run.duration_ms {
                line.push_str(&format!(" · {ms} ms"));
            }
            if let Some(code) = run.error_code.as_deref() {
                line.push_str(&format!(" · {code}"));
            }
            lines.push(colored_line(&line, false, FONT_XS, subtle));
            if let Some(summary) = run.output_summary.as_deref() {
                lines.push(colored_line(summary, false, FONT_XS, subtle));
            }
        }
    }
    container(column(lines).spacing(SPF_0_5))
        .width(Length::Fill)
        .into()
}

/// Activity 详情（T462／FR-832）：头部＋有界列表，只在展开时调用。
pub(crate) fn activity_details(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    let header: Vec<Element<'_, Message>> = vec![
        rich_line(state.texts.resolve("gui.activity.title"), false, FONT_XS),
        container(column![]).width(Length::Fill).into(),
        button(rich_line(
            state.texts.resolve("gui.activity.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ActivityClose)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    ];
    lines.push(row(header).align_y(iced::Alignment::Center).into());
    if state.tool_cards.is_empty() {
        lines.push(colored_line(
            state.texts.resolve("gui.activity.empty"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
    } else {
        for card in state.tool_cards.iter().take(ACTIVITY_PANEL_ROWS) {
            let status = card
                .state
                .as_deref()
                .unwrap_or(state.texts.resolve("gui.tool.running"));
            let suffix = card
                .error_code
                .as_deref()
                .map(|code| format!(" · {code}"))
                .unwrap_or_default();
            lines.push(colored_line(
                &format!("{} [{status}]{suffix}", card.tool_name),
                false,
                FONT_XS,
                control_colors(theme).subtle,
            ));
        }
        let more = state.tool_cards.len().saturating_sub(ACTIVITY_PANEL_ROWS);
        if more > 0 {
            lines.push(colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.activity.more", &[("n", &more.to_string())]),
                false,
                FONT_XS,
                control_colors(theme).subtle,
            ));
        }
    }
    // z.M.107：活动历史目录入口（只读子代理运行历史）。
    lines.push(
        row(vec![
            button(rich_line(
                state.texts.resolve("gui.activity.catalog"),
                false,
                FONT_XS,
            ))
            .on_press(Message::ActivityCatalogOpen)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        ])
        .into(),
    );
    container(column(lines).spacing(SPF_0_5))
        .width(Length::Fill)
        .into()
}

/// 待办状态文案（T462／FR-832）：三态翻译，未知状态原样显示（有界，不丢信息）。
pub(crate) fn todo_status_label(state: &State, status: &str) -> String {
    match status {
        "pending" => state.texts.resolve("gui.todo.pending").to_string(),
        "in_progress" => state.texts.resolve("gui.todo.in_progress").to_string(),
        "completed" => state.texts.resolve("gui.todo.completed").to_string(),
        other => other.to_string(),
    }
}

/// Todo 详情（T462／FR-832）：头部＋有界列表，只在展开时调用。
pub(crate) fn todo_details(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    let header: Vec<Element<'_, Message>> = vec![
        rich_line(state.texts.resolve("gui.todo.title"), false, FONT_XS),
        container(column![]).width(Length::Fill).into(),
        button(rich_line(
            state.texts.resolve("gui.todo.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::TodoClose)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    ];
    lines.push(row(header).align_y(iced::Alignment::Center).into());
    let items = state.todos.as_ref().map(|view| &view.items);
    match items {
        Some(items) if !items.is_empty() => {
            for item in items.iter().take(TODO_PANEL_ROWS) {
                let status = todo_status_label(state, &item.status);
                lines.push(colored_line(
                    &format!("[{status}] {}", item.content.replace(['\n', '\r'], " ")),
                    false,
                    FONT_XS,
                    control_colors(theme).subtle,
                ));
            }
            let more = items.len().saturating_sub(TODO_PANEL_ROWS);
            if more > 0 {
                lines.push(colored_line(
                    &state
                        .texts
                        .resolve_fmt("gui.todo.more", &[("n", &more.to_string())]),
                    false,
                    FONT_XS,
                    control_colors(theme).subtle,
                ));
            }
        }
        _ => lines.push(colored_line(
            state.texts.resolve("gui.todo.empty"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        )),
    }
    container(column(lines).spacing(SPF_0_5))
        .width(Length::Fill)
        .into()
}

/// 错误横幅行（z.M.079／FR-812）：错误消息＋关闭按钮；关闭只记录指纹。
fn error_banner_row<'a>(
    state: &'a State,
    banner: &'a whcode_app::error_banner::BannerError,
) -> Element<'a, Message> {
    let theme = state.theme;
    row![
        colored_line(
            &format!(
                "{}: {}",
                state.texts.resolve("gui.op.error"),
                banner.message
            ),
            true,
            FONT_SM,
            control_colors(theme).tag,
        ),
        button(rich_line(
            state.texts.resolve("gui.changes.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ErrorBannerDismiss)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
    ]
    .spacing(SPF_2)
    .align_y(iced::Alignment::Center)
    .into()
}

/// 思考档位展示文案（z.K.123／FR-839；对齐上游 `thoughtLevelLabels` 词表）：
/// 已知档位值取本地化词条；未知值回退剖面提供的档位名，档位名为空时回退原始 `value`。
/// 选中与提交始终使用原始 `value`，不合并同名选项。
pub(crate) fn thought_level_label(state: &State, level: &whcode_app::llm::ThoughtLevel) -> String {
    if let Some(key) = whcode_app::llm::thought_level_label_key(&level.value)
        && let Some(label) = state.texts.try_resolve(key)
    {
        return label.to_string();
    }
    if level.label.trim().is_empty() {
        level.value.clone()
    } else {
        level.label.clone()
    }
}

/// 思考档位阶梯条（z.K.123／FR-839；上游 `chat-thought-level-control`）：竖向分段进度，
/// 关闭类与未选／失效值零进度并保留占位；单档有效选择满条（只读）。
pub(crate) fn thinking_ladder<'a>(
    theme: GuiTheme,
    value: Option<&str>,
    levels: &[whcode_app::llm::ThoughtLevel],
) -> Element<'a, Message> {
    let (step, total) = whcode_app::llm::thought_level_ladder(value, levels);
    let mut segments: Vec<Element<'a, Message>> = Vec::new();
    for index in (0..total).rev() {
        segments.push(
            container(column![])
                .width(Length::Fixed(3.0))
                .height(Length::Fixed(3.0))
                .style(move |_theme| ladder_segment_style(theme, index < step))
                .into(),
        );
    }
    column(segments)
        .spacing(SPF_0_5)
        .align_x(iced::Alignment::Center)
        .into()
}

/// 子代理并发徽标文案（z.F.028／FR-826）：`子代理 {in_flight}/{max}`；未接线返回 `None`。
pub(crate) fn subagent_concurrency_label(state: &State) -> Option<String> {
    state.subagent_concurrency.map(|(in_flight, max)| {
        state.texts.resolve_fmt(
            "gui.subagent.concurrency",
            &[
                ("in_flight", &in_flight.to_string()),
                ("max", &max.to_string()),
            ],
        )
    })
}

/// 任务空结果态（上游 `task-empty-result-state`）：已绑定会话、没有可展示消息、
/// 没有可见错误、且不在运行／流式阶段时，聊天区展示轻量空结果提示，不把欢迎空态
/// 或 mode 胶囊解释成本轮内容；新建草稿仍展示欢迎空态。
pub(crate) fn chat_empty_result_state(state: &State) -> bool {
    state.chat_history.is_empty()
        && state.chat_last.is_none()
        && state.chat_streaming.is_empty()
        && !state.turn_running
        && state.selected_session().is_some()
        && state.error_banner.is_none()
}

pub(crate) fn chat_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    // 模型：从注册表里选（ADR-102 修正）——此前是自由文本，用户既看不见有哪些模型，
    // 也无从添加。选项来自 LLM 执行器的剖面清单。
    let model_options = state.model_options();
    let model_selected = (!state.chat_provider.is_empty()).then(|| state.chat_provider.clone());
    let model_picker = pick_list(model_options, model_selected, Message::ChatProviderChanged)
        .placeholder(state.texts.resolve("gui.chat.model.choose"))
        .padding([SP_1, SP_2])
        .text_size(FONT_SM)
        .width(Length::Fixed(210.0));
    // 模型级选择（T469／FR-839）：当前剖面的模型目录；未声明目录时不渲染，
    // 不伪造空清单。选中值未选择时显示剖面默认模型（与提交口径一致）。
    let profile_models: Vec<String> = state
        .current_profile_catalogue()
        .map(|profile| {
            profile
                .models
                .iter()
                .map(|option| option.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let chat_model_selected = state
        .effective_chat_model()
        .filter(|id| profile_models.contains(id));
    let chat_model_picker = (!profile_models.is_empty()).then(|| {
        pick_list(
            profile_models,
            chat_model_selected,
            Message::ChatModelChanged,
        )
        .placeholder(state.texts.resolve("gui.chat.model.choose"))
        .padding([SP_1, SP_2])
        .text_size(FONT_SM)
        .width(Length::Fixed(180.0))
    });
    // 思考档位（T469／FR-839）：只渲染当前模型声明的档位（顺序即声明顺序）；
    // “自动”= 未请求（协议层取模型默认）；失效档位已在状态切换时留空，不在此补。
    let thought_levels = state.current_thought_levels();
    let thinking_chip = |value: Option<String>, label: String| {
        let active = state.chat_thinking == value;
        button(rich_line(&label, false, FONT_XS))
            .on_press_maybe(
                (!state.turn_running).then_some(Message::ChatThinkingChanged(value.clone())),
            )
            .padding([SP_1, SP_2])
            .style(move |_theme, status| {
                control_button_style(
                    theme,
                    if active {
                        Emphasis::Secondary
                    } else {
                        Emphasis::Ghost
                    },
                    status,
                )
            })
    };
    let mut thinking_chips: Vec<Element<'_, Message>> = Vec::new();
    if !thought_levels.is_empty() {
        thinking_chips.push(colored_line(
            state.texts.resolve("gui.chat.thinking"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
        thinking_chips.push(
            thinking_chip(
                None,
                state.texts.resolve("gui.chat.thinking.auto").to_string(),
            )
            .into(),
        );
        for level in &thought_levels {
            thinking_chips.push(
                thinking_chip(Some(level.value.clone()), thought_level_label(state, level)).into(),
            );
        }
    }
    // z.K.052／FR-823：思考深度徽标——当前生效档位（显式选择或“自动”）以文字呈现，
    // 左侧为竖向阶梯条（z.K.123）；模型未声明档位时不渲染（不伪造档位）。
    let thinking_badge: Option<Element<'_, Message>> = if thought_levels.is_empty() {
        None
    } else {
        let level_text = match state.chat_thinking.as_deref() {
            Some(value) => thought_levels
                .iter()
                .find(|level| level.value == value)
                .map(|level| thought_level_label(state, level))
                .unwrap_or_else(|| value.to_string()),
            None => state.texts.resolve("gui.chat.thinking.auto").to_string(),
        };
        let badge_text = state
            .texts
            .resolve_fmt("gui.chat.thinking.badge", &[("level", &level_text)]);
        let indicator = row(vec![
            thinking_ladder(theme, state.chat_thinking.as_deref(), &thought_levels),
            colored_line(&badge_text, false, FONT_XS, control_colors(theme).subtle),
        ])
        .spacing(SPF_1)
        .align_y(iced::Alignment::Center);
        // 工具提示（z.K.123）：当前档位文案可见时显示功能名（思考档位）。
        let tip = container(colored_line(
            state.texts.resolve("gui.chat.thinking"),
            false,
            FONT_XS,
            control_colors(theme).text,
        ))
        .padding([SP_0_5, SP_1])
        .style(move |_theme| tooltip_style(theme));
        Some(tooltip(indicator, tip, tooltip::Position::Top).into())
    };
    // z.K.052／FR-813：权限模式徽标——显示当前模式（ask／yolo）；读取失败显式呈现原因，
    // 未读取／未接线显示“未知”（不伪造默认模式）。点击切换：yolo→ask 直接收紧，
    // ask→yolo 先进入风险确认（既有确认条）。
    let permission_label = match state.permission_mode.as_ref() {
        Some(view) if view.yolo => state.texts.resolve("gui.permission.yolo").to_string(),
        Some(_) => state.texts.resolve("gui.permission.ask").to_string(),
        None => match state.permission_mode_status.as_deref() {
            Some(error) => state
                .texts
                .resolve_fmt("gui.permission.failed", &[("error", error)]),
            None => state.texts.resolve("gui.permission.unknown").to_string(),
        },
    };
    let permission_badge = button(rich_line(&permission_label, false, FONT_XS))
        .on_press_maybe(
            (!state.turn_running && state.selected_session().is_some())
                .then_some(Message::PermissionModeBadge),
        )
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    // 计划模式切换器（ADR-102：whcode 把权限模式放在 composer 内，一眼可见当前态）。
    // 状态取自 `snapshot.plan_active`（`plan::is_active` 的只读镜像），不本地缓存，
    // 避免与命令层真实状态漂移。
    let plan_active = state.snapshot.plan_active;
    let plan_label = state.texts.resolve(if plan_active {
        "gui.plan.on"
    } else {
        "gui.plan.off"
    });
    let plan_toggle = button(rich_line(plan_label, false, FONT_SM))
        .on_press_maybe(
            (!state.turn_running && state.executor.is_some()).then_some(Message::PlanToggle),
        )
        .padding([SP_1, SP_2])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if plan_active {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        });
    // 工具搜索切换（z.B.012／FR-810）：与计划模式同排；缺省关，显式开启后
    // 下一 turn 按需加载延迟工具 schema（默认不改变上下文预算）。
    let tool_search_on = state.tool_search;
    let tool_search_label = state.texts.resolve(if tool_search_on {
        "gui.tool_search.on"
    } else {
        "gui.tool_search.off"
    });
    let tool_search_toggle = button(rich_line(tool_search_label, false, FONT_SM))
        .on_press_maybe(
            (!state.turn_running && state.executor.is_some()).then_some(Message::ToolSearchToggle),
        )
        .padding([SP_1, SP_2])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if tool_search_on {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        });
    let provider_label = state.texts.resolve("gui.chat.provider");
    let input = text_input(
        state.texts.resolve(chat_placeholder_key(state)),
        state.chat_input.as_str(),
    )
    .on_input(Message::ChatInputChanged)
    .on_submit(Message::ChatSubmit)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    // turn 运行中：发送禁用（面板开新 turn 会与连接锁竞争）、取消保持可用
    // （取消经标记目录跨线程生效，不触库）；状态行呈现运行进度或最近结果。
    // 发送是主操作（ADR-102 `primary` 填充），取消与模型目录为次／弱操作。
    let send = button(rich_line(
        state.texts.resolve("gui.chat.send"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe((!state.turn_running && state.llm.is_some()).then_some(Message::ChatSubmit))
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
    let retry = button(rich_line("重试", false, FONT_BASE))
        .on_press_maybe((!state.turn_running && state.llm.is_some()).then_some(Message::ChatRetry))
        .padding([SP_1_5, SP_3])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let cancel = button(rich_line(
        state.texts.resolve("gui.chat.cancel"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(state.turn_running.then_some(Message::ChatCancel))
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    // 模型目录（T393／llm.models）：只读视图动作，经执行器摘要。
    let models = button(rich_line(
        state.texts.resolve("gui.chat.models"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::ShowModels)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    // Changes 浮层开关（T465／FR-835）：只展开既有文件变更与 diff 快照，不触发新查询。
    let changes_button = button(rich_line(
        state.texts.resolve("gui.changes.title"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::ChangesToggle)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let pick_file = button(rich_line(
        state.texts.resolve("gui.file.at"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(
        state
            .file_index
            .is_some()
            .then_some(Message::OpenFilePicker),
    )
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    // 附件入口（T463／FR-833）：与 `@ 文件` 同源；索引未接入时打开给出显式提示，
    // 故按钮始终可点（不以禁用掩盖未接入）。
    let attach = button(rich_line(
        state.texts.resolve("gui.attachment.add"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::OpenAttachmentPicker)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let add_model = button(rich_line(
        state.texts.resolve("gui.model.add"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::OpenModelForm)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    // 正文区（FR-741）：历史（缓存快照，仅最近 CHAT_HISTORY_RENDER 条）→
    // 运行中＝进度行＋流式增量（markdown 最小集投影，有界）；完成后＝最近结果投影；
    // 未选会话＝提示。条目格式“[role] 正文”（状态不依赖颜色，ui-design §3）。
    let skipped = state.chat_history.len().saturating_sub(CHAT_HISTORY_RENDER);
    let mut body: Vec<Element<'_, Message>> = Vec::new();
    if skipped > 0 {
        body.push(rich_line(
            &format!("…（更早 {skipped} 条已省略）"),
            false,
            FONT_SM,
        ));
    }
    let history_start = state.chat_history.len().saturating_sub(CHAT_HISTORY_RENDER);
    // canEdit 由 `whcode_app::edit` 单一裁决（T464／FR-834）：最后一条用户消息、无进行中回合。
    let user_count = state
        .chat_history
        .iter()
        .filter(|(role, _)| role == "user")
        .count();
    let mut user_ordinal = state.chat_history[..history_start]
        .iter()
        .filter(|(role, _)| role == "user")
        .count();
    for (role, content) in state.chat_history.iter().skip(history_start) {
        let line = format!("[{role}] {content}");
        match history_role_kind(role) {
            HistoryKind::Plain => {
                body.push(rich_line(&line, false, FONT_SM));
                let mut actions: Vec<Element<'_, Message>> = vec![
                    button(rich_line(
                        state.texts.resolve("gui.chat.copy"),
                        false,
                        FONT_XS,
                    ))
                    .on_press(Message::CopyText(content.clone()))
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                ];
                if whcode_app::edit::can_edit_user_message(
                    user_ordinal,
                    user_count,
                    state.turn_running,
                ) {
                    actions.push(
                        button(rich_line(
                            state.texts.resolve("gui.chat.edit"),
                            false,
                            FONT_XS,
                        ))
                        .on_press(Message::EditStart(user_ordinal))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                    );
                }
                body.push(row(actions).spacing(SPF_1_5).into());
                user_ordinal += 1;
            }
            HistoryKind::Markdown => body.extend(md_elements(&line)),
        }
    }
    if state.turn_running {
        // ADR-087 修订：轮头行（请求短码）——与 TUI 对话流同一词条，四端口径一致。
        if let Some(request_id) = state.active_request_id.as_deref() {
            body.push(rich_line(
                state
                    .texts
                    .resolve_fmt("tui.chat.turn.header", &[("request", request_id)])
                    .as_str(),
                false,
                FONT_CAPTION,
            ));
        }
        body.push(rich_line(
            state
                .texts
                .resolve_fmt(
                    "gui.chat.progress",
                    &[("chunks", &state.chat_progress.to_string())],
                )
                .as_str(),
            false,
            13.0,
        ));
        body.extend(md_elements(state.chat_streaming.as_str()));
    } else {
        // 空态由下方居中的欢迎块承担（ADR-102：不留一片空白，也不把提示塞进对话流）。
        if let Some(text) = state.chat_last.as_deref() {
            body.extend(md_elements(text));
        }
    }
    // 文件变更摘要（T442／G2-03）：前像表聚合、最近 8 条；来源可定位，不含正文。
    if let Some(changes) = state.file_changes.as_ref()
        && !changes.is_empty()
    {
        let paths: Vec<String> = changes
            .iter()
            .take(3)
            .map(|(path, _)| path.clone())
            .collect();
        let more = changes.len().saturating_sub(paths.len());
        let label = if more > 0 {
            state.texts.resolve_fmt(
                "gui.workspace.files_more",
                &[
                    ("n", &changes.len().to_string()),
                    ("more", &format!("+{more}")),
                ],
            )
        } else {
            state
                .texts
                .resolve_fmt("gui.workspace.files", &[("n", &changes.len().to_string())])
        };
        body.push(rich_line(&label, true, FONT_CAPTION));
        if !paths.is_empty() {
            body.push(colored_line(
                &paths.join("，"),
                false,
                FONT_CAPTION,
                control_colors(theme).subtle,
            ));
        }
    }
    // 工具卡（T256／FR-743）：本次对话的工具调用状态、输出与实测时长。卡片数有界
    // （`MAX_TOOL_CARDS`），状态文本不依赖颜色（ui-design §3）。
    if !state.tool_cards.is_empty() {
        let title = state.texts.resolve("gui.tool.title");
        body.push(rich_line(title, false, FONT_CAPTION));
        for card in &state.tool_cards {
            let status = card.state.as_deref().map_or_else(
                || state.texts.resolve("gui.tool.running").to_string(),
                str::to_string,
            );
            let mut line = format!("{} [{status}]", card.tool_name);
            if let Some(ms) = card.duration_ms {
                line.push_str(&format!(" · {ms} ms"));
            }
            if let Some(code) = card.error_code.as_deref() {
                line.push_str(&format!(" · {code}"));
            }
            body.push(rich_line(&line, true, FONT_SM));
            body.push(rich_line(&card.exec_id, true, FONT_XS));
            if let Some(output) = card.output.as_deref() {
                if let Some(diff) = tool_diff_lines(output) {
                    // 工具卡内联 diff（T446）：折叠长上下文、行文本二次脱敏，与 side pane 同口径。
                    let toggle_key = if card.diff_expanded {
                        "gui.diff.collapse"
                    } else {
                        "gui.diff.expand"
                    };
                    body.push(
                        button(rich_line(state.texts.resolve(toggle_key), false, FONT_XS))
                            .on_press(Message::ToolDiffToggle(card.tool_call_id.clone()))
                            .padding([SP_1, SP_2])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                    );
                    for render_row in fold_diff_lines(&diff, card.diff_expanded) {
                        match render_row {
                            DiffRenderRow::Line { marker, text } => {
                                body.push(colored_line(
                                    &format!("{marker}{text}"),
                                    true,
                                    FONT_XS,
                                    diff_line_color(theme, marker),
                                ));
                            }
                            DiffRenderRow::Folded(count) => body.push(colored_line(
                                &state
                                    .texts
                                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]),
                                false,
                                FONT_XS,
                                control_colors(theme).subtle,
                            )),
                        }
                    }
                } else {
                    // 输出有界：卡片只呈现前 200 字符（完整结果在事件表与 tool 消息里）。
                    let shown: String = output.chars().take(200).collect();
                    body.push(rich_line(&shown, false, FONT_XS));
                }
            } else if let Some(text) = card.output_text.as_deref() {
                // 文本工具（z.B.011／FR-727）：展示有界正文，同样只呈现前 200 字符。
                let shown: String = text.chars().take(200).collect();
                body.push(rich_line(&shown, false, FONT_XS));
            }
        }
    }
    // 四态审批（T256／FR-745）：turn 线程阻塞等待，决定经审批面回传。
    if let Some(request) = state.approval.as_ref() {
        let answer_button = |key: &'static str, answer| {
            button(rich_line(state.texts.resolve(key), false, FONT_CAPTION))
                .padding([SP_1, SP_2])
                .on_press(Message::ApprovalDecide(answer))
        };
        // z.G.030：计划审批边界卡——`plan_mode_exit` 伪工具的退出复核走专用卡
        // （批准退出／拒绝保持计划模式；不提供记住规则与批准回合）。
        if request.tool == whcode_app::plan::PLAN_MODE_EXIT_RULE {
            body.push(rich_line(
                state.texts.resolve("gui.plan.boundary.title"),
                false,
                FONT_BASE,
            ));
            body.push(rich_line(
                state.texts.resolve("gui.plan.exit_confirm"),
                false,
                FONT_SM,
            ));
            body.push(
                row(mirrored_order(
                    is_rtl_locale(&state.texts.locale),
                    vec![
                        answer_button(
                            "gui.plan.exit_yes",
                            whcode_domain::approval::ApprovalAnswer::Approve,
                        )
                        .into(),
                        answer_button(
                            "gui.plan.exit_no",
                            whcode_domain::approval::ApprovalAnswer::Reject,
                        )
                        .into(),
                    ],
                ))
                .spacing(SPF_2)
                .into(),
            );
        } else {
            let heading = state.texts.resolve("gui.approval.title");
            body.push(rich_line(heading, false, FONT_BASE));
            body.push(rich_line(
                &format!(
                    "{}: {}",
                    state.texts.resolve("gui.approval.tool"),
                    request.tool
                ),
                false,
                13.0,
            ));
            body.push(rich_line(
                &format!(
                    "{}: {}",
                    state.texts.resolve("gui.approval.exec"),
                    request.exec_id
                ),
                true,
                12.0,
            ));
            if let Some(reason) = request.display_reason.as_deref() {
                body.push(rich_line(
                    &format!("{}: {reason}", state.texts.resolve("gui.approval.reason")),
                    false,
                    FONT_SM,
                ));
            }
            body.push(
                row(mirrored_order(
                    is_rtl_locale(&state.texts.locale),
                    vec![
                        answer_button(
                            "gui.approval.approve_turn",
                            whcode_domain::approval::ApprovalAnswer::ApproveTurn,
                        )
                        .into(),
                        answer_button(
                            "gui.approval.approve_once",
                            whcode_domain::approval::ApprovalAnswer::Approve,
                        )
                        .into(),
                        answer_button(
                            "gui.approval.remember",
                            whcode_domain::approval::ApprovalAnswer::ApproveRemember,
                        )
                        .into(),
                        answer_button(
                            "gui.approval.reject",
                            whcode_domain::approval::ApprovalAnswer::RejectRemember,
                        )
                        .into(),
                    ],
                ))
                .spacing(SPF_2)
                .into(),
            );
        }
    }
    if let Some(status) = state.approval_status.as_deref() {
        body.push(rich_line(status, false, FONT_SM));
    }
    body.push(rich_line(
        state.texts.resolve("gui.chat.history.hint"),
        false,
        FONT_CAPTION,
    ));
    if let Some(models) = state.model_status.as_deref() {
        body.push(rich_line(models, true, FONT_SM));
    }
    // ADR-102 主界面对齐（whcode composer 形制）：对话流占满上方，输入区固定在底部；
    // 输入框满宽，发送／取消／模型在下一行——不再把输入框挤在按钮中间。
    let subtle = control_colors(state.theme).subtle;
    // 空态判定看“有没有对话内容”，不看 body 是否为空——提示行也会进 body，
    // 用 body.is_empty() 会让欢迎块永远不出现（实测：左上角一行提示 + 大片空白）。
    let empty = state.chat_history.is_empty()
        && state.chat_last.is_none()
        && state.chat_streaming.is_empty()
        && !state.turn_running;
    // 通知路由（G2-03）：最新一条完成通知；队列有界，焦点会话不重复提示。
    if let Some((_, label)) = state.notices.back() {
        body.push(colored_line(
            label,
            false,
            FONT_CAPTION,
            control_colors(theme).tag,
        ));
    }
    let conversation: Element<'_, Message> = if empty {
        if chat_empty_result_state(state) {
            // 任务空结果态（上游 `task-empty-result-state`）：已绑定会话但没有可展示消息时
            // 只说明本轮没有生成可展示内容，不把欢迎空态或 mode 胶囊解释成本轮内容。
            container(colored_line(
                state.texts.resolve("gui.chat.empty_result"),
                false,
                FONT_CAPTION,
                subtle,
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        } else {
            // whcode 空态：按本地时段问候 + 三条建议提示（点击只预填、不发送）+ 选会话入口。
            let greeting = state
                .texts
                .resolve(whcode_app::greeting::local_slot().key());
            let mut suggestions: Vec<Element<'_, Message>> = Vec::new();
            for key in whcode_app::greeting::suggestion_keys() {
                let prompt = state.texts.resolve(key);
                suggestions.push(
                    button(rich_line(prompt, false, FONT_CAPTION))
                        .on_press(Message::ChatInputChanged(prompt.to_string()))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                );
            }
            let chooser = button(rich_line(
                state.texts.resolve("gui.chat.pick_session"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::SelectView(ViewId::Sessions))
            .padding([SP_1_5, SP_3])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
            container(
                column![
                    rich_line(greeting, false, FONT_XL),
                    colored_line(
                        state.texts.resolve("gui.chat.hint"),
                        false,
                        FONT_CAPTION,
                        subtle
                    ),
                    row(suggestions)
                        .spacing(SPF_1)
                        .align_y(iced::Alignment::Center),
                    chooser,
                ]
                .spacing(SPF_2_5)
                .align_x(iced::Alignment::Center),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
    } else {
        // FR-812：composer 以 dock 形态覆盖在会话区底部；正文末尾预留 dock 高度，
        // 滚动到底时最后一条消息不被输入卡遮住（原生端无 CSS sticky 的等价实现）。
        let transcript = scrollable(
            container(column(body))
                .width(Length::Fill)
                .padding(Padding::default().bottom(CHAT_DOCK_RESERVE)),
        )
        .id(iced::widget::Id::new(CHAT_SCROLL_ID))
        .height(Length::Fill);
        // 轮次导航 rail（T464／FR-834）：≥2 个 query 且宽度达阈值才出现；
        // 低于阈值完全隐藏，不预留 48px 占位。
        let queries = query_indexes(&state.chat_history);
        if rail_visible(state.size.width, queries.len()) {
            let mut bars: Vec<Element<'_, Message>> = Vec::new();
            for position in 0..queries.len() {
                let width = rail_bar_width(position, state.rail_hover);
                let active = state.rail_hover == Some(position);
                bars.push(
                    mouse_area(
                        container(column![])
                            .width(Length::Fixed(width))
                            .height(Length::FillPortion(1))
                            .style(move |_theme| rail_segment_style(theme, active)),
                    )
                    .on_enter(Message::RailHover(Some(position)))
                    .on_exit(Message::RailHover(None))
                    .on_press(Message::RailJump(position))
                    .into(),
                );
            }
            row![
                container(column(bars).spacing(SPF_1).align_x(iced::Alignment::Center))
                    .width(Length::Fixed(RAIL_HOT_ZONE))
                    .height(Length::Fill)
                    .padding(
                        Padding::default()
                            .top(f32::from(SP_2))
                            .bottom(CHAT_DOCK_RESERVE),
                    ),
                transcript,
            ]
            .into()
        } else {
            transcript.into()
        }
    };
    // 错误横幅（z.M.079／FR-812）：置于会话区顶部；关闭只记录指纹，不清除 chat_last。
    let conversation: Element<'_, Message> = if let Some(banner) = state.error_banner.as_ref() {
        column![error_banner_row(state, banner), conversation]
            .spacing(SPF_1)
            .height(Length::Fill)
            .into()
    } else {
        conversation
    };
    // whcode composer：输入框与操作同在一个圆角卡片里——上为输入、下为模型与按钮，
    // 发送在最右（主操作），不再是三行分离控件。
    let composer_theme = state.theme;
    let rtl = is_rtl_locale(&state.texts.locale);
    let mut composer_column = column![].spacing(SPF_2);
    // 摘要胶囊（T462／FR-832）：Goal → Todo → Changes → Activity，空类别不占位。
    let capsules = summary_capsule_labels(state);
    if !capsules.is_empty() {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        for (kind, label) in capsules {
            items.push(match kind {
                "todo" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::TodoToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                "changes" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::ChangesToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                "activity" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::ActivityToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                _ => container(rich_line(&label, false, FONT_XS))
                    .padding([SP_1, SP_2])
                    .into(),
            });
        }
        composer_column = composer_column.push(row(items).spacing(SPF_1_5));
    }
    if state.activity_open {
        composer_column = composer_column.push(activity_details(state));
    }
    if state.activity_catalog_open {
        composer_column = composer_column.push(activity_catalog(state));
    }
    if state.todo_open {
        composer_column = composer_column.push(todo_details(state));
    }
    // 编辑状态条（T464／FR-834）：说明正在编辑哪条消息，可取消；发送时先回退再重发。
    // 勾选“同时重置文件”才把被回退轮次改过的文件写回（T463／FR-833；默认只回退对话）。
    if state.editing_user.is_some() {
        composer_column = composer_column.push(
            row(vec![
                colored_line(
                    state.texts.resolve("gui.chat.editing"),
                    false,
                    FONT_XS,
                    subtle,
                ),
                button(rich_line(
                    if state.edit_reset_files {
                        state.texts.resolve("gui.chat.edit_reset_on")
                    } else {
                        state.texts.resolve("gui.chat.edit_reset_off")
                    },
                    false,
                    FONT_XS,
                ))
                .on_press(Message::EditResetToggle)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
                .into(),
                button(rich_line(
                    state.texts.resolve("gui.chat.edit_cancel"),
                    false,
                    FONT_XS,
                ))
                .on_press(Message::EditCancel)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
                .into(),
            ])
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // 附件条目（T463／FR-833）：已添加项按“文件名 · 类别”展示，可逐个移除；
    // 数量受 `MAX_ATTACHMENTS` 约束，超限拒绝的反馈行在 dock 之外单独呈现。
    if !state.attachments.is_empty() {
        let mut chips: Vec<Element<'_, Message>> = Vec::new();
        for (index, item) in state.attachments.iter().enumerate() {
            chips.push(
                row(vec![
                    // 标签即预览入口（T463）：按落点路由；不可预览时 update 侧显式反馈。
                    button(colored_line(
                        &format!(
                            "{} · {}",
                            item.name,
                            attachment_kind_label(&state.texts, item.kind)
                        ),
                        false,
                        FONT_XS,
                        subtle,
                    ))
                    .on_press(Message::AttachmentPreview(index))
                    .padding([SP_0_5, SP_0_5])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                    button(rich_line(
                        state.texts.resolve("gui.attachment.remove"),
                        false,
                        FONT_XS,
                    ))
                    .on_press(Message::AttachmentRemove(index))
                    .padding([SP_0_5, SP_1])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                ])
                .spacing(SPF_0_5)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        composer_column = composer_column.push(row(chips).spacing(SPF_1_5));
    }
    composer_column = composer_column.push(
        // 第一行：输入框 + 发送（发送在输入框右端，whcode 形态）。
        row(mirrored_order(
            rtl,
            vec![
                container(input).width(Length::Fill).into(),
                send.into(),
                retry.into(),
            ],
        ))
        .spacing(SPF_2)
        .align_y(iced::Alignment::Center),
    );
    composer_column = composer_column.push(
        // 第二行：模型选择（左）与次要动作（右）。
        row(mirrored_order(rtl, {
            let mut items: Vec<Element<'_, Message>> = vec![
                colored_line(provider_label, false, FONT_XS, subtle),
                model_picker.into(),
            ];
            // T469／FR-839：模型覆盖与思考档位紧随剖面选择；未声明不渲染。
            if let Some(picker) = chat_model_picker {
                items.push(picker.into());
            }
            items.append(&mut thinking_chips);
            if let Some(badge) = thinking_badge {
                items.push(badge);
            }
            // z.F.028／FR-826：子代理并发徽标（在途／上限）；未接线不占位。
            if let Some(label) = subagent_concurrency_label(state) {
                items.push(colored_line(
                    &label,
                    false,
                    FONT_XS,
                    control_colors(theme).subtle,
                ));
            }
            items.push(permission_badge.into());
            items.extend([
                // 计划模式紧随模型选择（whcode 权限模式同位置）。
                plan_toggle.into(),
                // 工具搜索与计划模式同排（z.B.012／FR-810）。
                tool_search_toggle.into(),
                container(column![]).width(Length::Fill).into(),
                changes_button.into(),
                pick_file.into(),
                attach.into(),
                models.into(),
                add_model.into(),
                cancel.into(),
            ]);
            items
        }))
        .spacing(SPF_1_5)
        .align_y(iced::Alignment::Center),
    );
    // T447：退出计划模式需人工确认（进入无需确认）。
    if state.plan_exit_pending {
        let yes = button(rich_line(
            state.texts.resolve("gui.plan.exit_yes"),
            false,
            FONT_SM,
        ))
        .on_press(Message::PlanExitConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
        let no = button(rich_line(
            state.texts.resolve("gui.plan.exit_no"),
            false,
            FONT_SM,
        ))
        .on_press(Message::PlanExitCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        composer_column = composer_column.push(
            row(mirrored_order(
                rtl,
                vec![
                    colored_line(
                        state.texts.resolve("gui.plan.exit_confirm"),
                        false,
                        FONT_XS,
                        subtle,
                    ),
                    yes.into(),
                    no.into(),
                ],
            ))
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // T442／FR-813：切到 yolo 前先做风险确认（确认前不执行，可取消）。
    if state.yolo_pending {
        let yes = button(rich_line(
            state.texts.resolve("gui.yolo.enable"),
            false,
            FONT_SM,
        ))
        .on_press(Message::YoloEnableConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
        let no = button(rich_line(
            state.texts.resolve("gui.yolo.cancel"),
            false,
            FONT_SM,
        ))
        .on_press(Message::YoloEnableCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        composer_column = composer_column.push(
            row(mirrored_order(
                rtl,
                vec![
                    colored_line(
                        state.texts.resolve("gui.yolo.confirm"),
                        false,
                        FONT_XS,
                        subtle,
                    ),
                    yes.into(),
                    no.into(),
                ],
            ))
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // T449／FR-820：`$` 技能 mention 选择器——只把技能名插入输入框，不扫描正文、
    // 不执行 Hook、不发送模型；候选来自既有技能目录快照，按前缀过滤且最多 8 项。
    if let Some(query) = skill_mention_query(&state.chat_input).map(str::to_string) {
        let candidates = skill_mention_candidates(state, &query);
        if !candidates.is_empty() {
            let mut chips: Vec<Element<'_, Message>> = Vec::new();
            for name in candidates {
                chips.push(
                    button(rich_line(&format!("${name}"), false, FONT_SM))
                        .on_press(Message::SkillMentionPick(name))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                );
            }
            composer_column = composer_column.push(row(chips).spacing(SPF_1_5));
        }
    }
    // z.M.082／FR-811：`#` 会话 mention 选择器——只把会话标题插入输入框，
    // 不切换会话、不发模型；候选来自已加载会话清单（`all_sessions`），
    // 按标题/ID 过滤且最多 8 项（空标题以 ID 兜底）。
    if let Some(query) = session_mention_query(&state.chat_input).map(str::to_string) {
        let candidates = session_mention_candidates(state, &query);
        if !candidates.is_empty() {
            let mut chips: Vec<Element<'_, Message>> = Vec::new();
            for (title, id) in candidates {
                let name = if title.trim().is_empty() { id } else { title };
                let label = format!("#{name}");
                chips.push(
                    button(rich_line(&label, false, FONT_SM))
                        .on_press(Message::SessionMentionPick(name))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                );
            }
            composer_column = composer_column.push(row(chips).spacing(SPF_1_5));
        }
    }
    // z.M.083／FR-815：`/` 候选目录——命令（本地集，带本地化描述）／技能（与 `$` 面板同源，
    // 带描述）／子代理（内置代理名只读展示，不发明 mention 协议）；空 query 按三组顺序展示，
    // 有 query 按前缀过滤；命令全量有界、技能与子代理各 ≤8 项。
    if let Some(query) = slash_query(&state.chat_input).map(str::to_string) {
        let commands = slash_command_matches(&query);
        let skills = slash_skill_matches(state, &query);
        let subagents = slash_subagent_matches(state, &query);
        if !(commands.is_empty() && skills.is_empty() && subagents.is_empty()) {
            let mut panel: Vec<Element<'_, Message>> = Vec::new();
            if !commands.is_empty() {
                panel.push(colored_line(
                    &state.texts.resolve_fmt(
                        "gui.slash.group.commands",
                        &[("count", &commands.len().to_string())],
                    ),
                    false,
                    FONT_XS,
                    subtle,
                ));
                for (name, desc_key) in commands {
                    let label = format!("/{name} — {}", state.texts.resolve(desc_key));
                    panel.push(
                        button(rich_line(&label, false, FONT_SM))
                            .on_press(Message::SlashPick(name.to_string()))
                            .padding([SP_1, SP_2])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                    );
                }
            }
            if !skills.is_empty() {
                panel.push(colored_line(
                    &state.texts.resolve_fmt(
                        "gui.slash.group.skills",
                        &[("count", &skills.len().to_string())],
                    ),
                    false,
                    FONT_XS,
                    subtle,
                ));
                for (name, description) in skills {
                    let label = if description.trim().is_empty() {
                        format!("${name}")
                    } else {
                        format!("${name} — {}", description.trim())
                    };
                    panel.push(
                        button(rich_line(&label, false, FONT_SM))
                            .on_press(Message::SlashSkillPick(name))
                            .padding([SP_1, SP_2])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                    );
                }
            }
            if !subagents.is_empty() {
                panel.push(colored_line(
                    &state.texts.resolve_fmt(
                        "gui.slash.group.subagents",
                        &[("count", &subagents.len().to_string())],
                    ),
                    false,
                    FONT_XS,
                    subtle,
                ));
                for name in subagents {
                    panel.push(colored_line(&name, false, FONT_SM, subtle));
                }
            }
            composer_column = composer_column.push(column(panel).spacing(SPF_0_5));
        }
    }
    // Changes 浮层（T465／FR-835）：Agent 文件区与独立 Git 区，各自由有界快照渲染，
    // 不新增查询、不混合计数。
    if state.changes_open {
        let mut lines: Vec<Element<'_, Message>> = Vec::new();
        let header: Vec<Element<'_, Message>> = vec![
            rich_line(state.texts.resolve("gui.changes.title"), false, FONT_SM),
            container(column![]).width(Length::Fill).into(),
            button(rich_line(
                state.texts.resolve("gui.changes.close"),
                false,
                FONT_XS,
            ))
            .on_press(Message::ChangesClose)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        ];
        lines.push(row(header).align_y(iced::Alignment::Center).into());
        match state.file_changes.as_deref() {
            Some(changes) if !changes.is_empty() => {
                for (path, count) in changes.iter().take(CHANGES_PANEL_ROWS) {
                    lines.push(
                        row(vec![
                            container(colored_line(
                                &format!("{path} · {count}"),
                                false,
                                FONT_XS,
                                subtle,
                            ))
                            .width(Length::Fill)
                            .into(),
                            button(rich_line(
                                state.texts.resolve("gui.changes.open"),
                                false,
                                FONT_XS,
                            ))
                            .on_press(Message::ChangesOpenFile(path.clone()))
                            .padding([SP_0_5, SP_1])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                            button(rich_line(
                                state.texts.resolve("gui.changes.copy"),
                                false,
                                FONT_XS,
                            ))
                            .on_press(Message::ChangesCopyPath(path.clone()))
                            .padding([SP_0_5, SP_1])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                        ])
                        .spacing(SPF_1_5)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                let more = changes.len().saturating_sub(CHANGES_PANEL_ROWS);
                if more > 0 {
                    lines.push(colored_line(
                        &state
                            .texts
                            .resolve_fmt("gui.changes.more", &[("n", &more.to_string())]),
                        false,
                        FONT_XS,
                        subtle,
                    ));
                }
            }
            _ => lines.push(colored_line(
                state.texts.resolve("gui.changes.empty"),
                false,
                FONT_XS,
                subtle,
            )),
        }
        lines.push(rich_line(
            state.texts.resolve("gui.changes.git"),
            false,
            FONT_XS,
        ));
        if state.side_diff.is_empty() {
            lines.push(colored_line(
                state.texts.resolve("gui.changes.git_empty"),
                false,
                FONT_XS,
                subtle,
            ));
        } else {
            for line in state.side_diff.iter().take(CHANGES_GIT_ROWS) {
                lines.push(colored_line(
                    &format!("{}{}", line.marker, line.text),
                    true,
                    FONT_XS,
                    diff_line_color(theme, line.marker),
                ));
            }
            let more = state.side_diff.len().saturating_sub(CHANGES_GIT_ROWS);
            if more > 0 {
                lines.push(colored_line(
                    &state
                        .texts
                        .resolve_fmt("gui.changes.git_more", &[("n", &more.to_string())]),
                    false,
                    FONT_XS,
                    subtle,
                ));
            }
        }
        composer_column = composer_column.push(
            container(column(lines).spacing(SPF_0_5))
                .padding(SP_2)
                .width(Length::Fill)
                .style(move |_theme| composer_style(composer_theme)),
        );
    }
    let composer = container(composer_column)
        .padding(SP_3)
        .width(Length::Fill)
        .style(move |_theme| composer_style(composer_theme));
    // FR-812：composer 以 dock 形态覆盖在会话可视区底部（原生端对 sticky 的等价实现）；
    // 表单等面板在 dock 之外，出现时压缩会话区高度，不遮挡正文。
    let docked: Element<'_, Message> = stack(vec![
        conversation,
        container(composer)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(iced::Alignment::End)
            .into(),
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
    let mut tail: Vec<Element<'_, Message>> = Vec::new();
    if state.model_form.is_some() {
        tail.push(model_form_panel(state));
    }
    if state.file_picker.is_some() {
        tail.push(file_picker_panel(state));
    }
    if state.attachment_picker.is_some() {
        tail.push(attachment_picker_panel(state));
    }
    // 文件只读预览（T446）：错误行存在也渲染面板（显式失败，不留空）。
    if state.preview.is_some() || state.preview_status.is_some() {
        tail.push(preview_panel(state));
    }
    // 保存成功后的提示（表单已关闭时也要能看到结果与路径）。
    if state.model_form.is_none()
        && let Some(status) = state.model_form_status.as_deref()
    {
        tail.push(colored_line(status, false, FONT_SM, subtle));
    }
    // 附件反馈（超限拒绝／未接入）：与面板并存也显式可见，不静默丢弃。
    if let Some(feedback) = state.attachment_feedback.as_deref() {
        tail.push(colored_line(feedback, false, FONT_SM, subtle));
    }
    if tail.is_empty() {
        docked
    } else {
        column![docked, column(tail).spacing(SPF_2_5)]
            .spacing(SPF_2_5)
            .into()
    }
}

/// 会话操作按钮行（Sessions 视图；执行器未接入时按钮显式禁用提示走反馈行）。
pub(crate) fn op_buttons(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some();
    let item = |label: &str, message: Message| -> Element<'_, Message> {
        let theme = state.theme;
        let item = button(rich_line(label, false, FONT_CAPTION))
            .padding([SP_1, SP_2])
            .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
        if enabled {
            item.on_press(message).into()
        } else {
            // 执行器未接入：按钮保持可见但落到 Disabled 态（不静默无响应）。
            item.into()
        }
    };
    // 两行排布（ADR-102）：十个动作在一行会超出窗口右边界（实测 Plan mode 被裁掉）。
    let rtl = is_rtl_locale(&state.texts.locale);
    let primary_row = row(mirrored_order(
        rtl,
        vec![
            item(
                state.texts.resolve("gui.op.new"),
                Message::OpStart(OpMode::SessionNew),
            ),
            item(
                state.texts.resolve("gui.op.rename"),
                Message::OpStart(OpMode::SessionRename),
            ),
            item(
                state.texts.resolve("gui.op.archive"),
                Message::OpStart(OpMode::SessionArchive { archived: true }),
            ),
            item(
                state.texts.resolve("gui.op.restore"),
                Message::OpStart(OpMode::SessionArchive { archived: false }),
            ),
            item(
                state.texts.resolve("gui.op.delete"),
                Message::OpStart(OpMode::SessionDelete),
            ),
        ],
    ))
    .spacing(SPF_1_5);
    let secondary_row = row(mirrored_order(
        rtl,
        vec![
            item(
                state.texts.resolve("gui.op.purge"),
                Message::OpStart(OpMode::Purge {
                    before_ms: purge_cutoff_ms(),
                }),
            ),
            // T393（ADR-089 批 4）：fork／rewind／restore／plan 写面对等入口。
            item(
                state.texts.resolve("gui.op.fork"),
                Message::OpStart(OpMode::SessionFork),
            ),
            item(
                state.texts.resolve("gui.op.rewind"),
                Message::OpStart(OpMode::SessionRewind),
            ),
            item(
                state.texts.resolve("gui.op.preimage"),
                Message::OpStart(OpMode::SessionRestore {
                    exec_id: String::new(),
                }),
            ),
            item(
                state.texts.resolve("gui.op.plan"),
                Message::OpStart(OpMode::SessionPlanSet),
            ),
            item(
                state.texts.resolve("gui.op.permission"),
                Message::OpStart(OpMode::SessionPermissionModeSet),
            ),
        ],
    ))
    .spacing(SPF_1_5);
    let buttons = column![primary_row, secondary_row].spacing(SPF_1_5);
    if enabled {
        return buttons.into();
    }
    // 按钮全灰时显式说明原因（ADR-102：可点与不可点都要有可见理由，不静默无响应）。
    column![
        buttons,
        colored_line(
            state.texts.resolve("gui.op.not_supported"),
            false,
            FONT_SM,
            control_colors(state.theme).subtle,
        )
    ]
    .spacing(SPF_1)
    .into()
}

/// 事件视图导出按钮（ADR-092／FR-800 批 3）：有界文本呈现＋手动保存；无原生
/// 保存对话框依赖（不新增 crate，ADR-026／027 不变），在 ADR-092 如实登记偏离。
pub(crate) fn events_controls(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some();
    let theme = state.theme;
    let button = button(rich_line(
        state.texts.resolve("gui.op.export"),
        false,
        FONT_CAPTION,
    ))
    .padding([SP_1, SP_2])
    .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
    let button = if enabled {
        button.on_press(Message::OpStart(OpMode::EventsExport))
    } else {
        button
    };
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![button.into()],
    ))
    .into()
}

/// 清理截止：默认早于 30 天（预览面板可改天数——op_input 即天数文本）。
pub(crate) fn purge_cutoff_ms() -> i64 {
    now_ms() as i64 - 30 * 24 * 60 * 60 * 1000
}

/// 操作面板（op_mode 激活时渲染在正文上方）：输入 + 预览/确认/取消 + 反馈行。
pub(crate) fn op_panel(state: &State) -> Element<'_, Message> {
    let mode = state.op_mode.clone().unwrap_or(OpMode::SessionNew);
    let needs_input = matches!(
        mode,
        OpMode::SessionNew
            | OpMode::SessionRename
            | OpMode::Purge { .. }
            | OpMode::SessionFork
            | OpMode::SessionRewind
            | OpMode::SessionRestore { .. }
            | OpMode::SessionPlanSet
            | OpMode::SessionPermissionModeSet
            | OpMode::ApprovalRuleWrite
            | OpMode::EventsExport
            | OpMode::CertWrite { .. }
    );
    let destructive = matches!(
        mode,
        OpMode::SessionArchive { .. }
            | OpMode::SessionDelete
            | OpMode::Purge { .. }
            | OpMode::SessionRestore { .. }
    );
    let placeholder = match mode {
        OpMode::SessionNew | OpMode::SessionRename => state.texts.resolve("gui.op.input.title"),
        OpMode::Purge { .. } => state.texts.resolve("gui.op.input.days"),
        _ => "",
    };
    let mut panel = column![];
    let theme = state.theme;
    if needs_input {
        panel = panel.push(
            text_input(placeholder, state.op_input.as_str())
                .on_input(Message::OpInputChanged)
                .on_submit(Message::OpConfirm)
                .padding([SP_1_5, SP_2])
                .width(Length::Fill)
                .style(move |_theme, status| field_style(theme, status)),
        );
    }
    let mut actions: Vec<Element<'_, Message>> = Vec::new();
    if destructive {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.preview"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpPreview)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status))
            .into(),
        );
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.confirm"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpConfirm)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status))
            .into(),
        );
    } else {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.confirm"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpConfirm)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status))
            .into(),
        );
    }
    actions.push(
        button(rich_line(
            state.texts.resolve("gui.op.cancel"),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::OpCancel)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    );
    panel = panel
        .push(row(mirrored_order(is_rtl_locale(&state.texts.locale), actions)).spacing(SPF_1_5));
    if let Some(feedback) = state.op_feedback.as_deref() {
        panel = panel.push(rich_line(feedback, false, FONT_CAPTION));
    }
    panel.spacing(SPF_1_5).into()
}

/// 检查点面板（FR-748）：列表＋差分摘要；回滚未实现时显式标注“仅浏览”。
pub(crate) fn checkpoint_panel(state: &State) -> Element<'_, Message> {
    let mut body = column![].spacing(SPF_0_5);
    body = body.push(rich_line(
        state.texts.resolve("gui.checkpoints.title"),
        false,
        FONT_BASE,
    ));
    if state.checkpoint_task.is_none() {
        body = body.push(rich_line(
            state.texts.resolve("gui.checkpoints.hint"),
            false,
            FONT_SM,
        ));
        return body.into();
    }
    body = body.push(rich_line(
        state.texts.resolve("gui.checkpoints.degraded"),
        false,
        FONT_SM,
    ));
    if state.checkpoints.is_empty() {
        body = body.push(rich_line(
            state.texts.resolve("gui.checkpoints.empty"),
            false,
            FONT_SM,
        ));
    }
    for point in state.checkpoints.iter().take(50) {
        body = body.push(rich_line(
            &format!("#{} {} {}", point.step, point.id, point.summary),
            true,
            FONT_SM,
        ));
    }
    scrollable(body).height(Length::Fixed(160.0)).into()
}

/// 侧栏控件（FR-746）：搜索、排序三键、归档分段开关。全部本地作用于已准备的
/// 快照（不触库）；无控件时（窄窗口以外的场景）仍可用既有键盘导航。
pub(crate) fn session_controls(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let search = text_input(
        state.texts.resolve("gui.session.search"),
        state.session_filter.as_str(),
    )
    .on_input(Message::SessionFilterChanged)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    let sort_button = |sort: SessionSort, key: &'static str| {
        let label = if state.session_sort == sort {
            "• "
        } else {
            ""
        };
        let emphasis = if state.session_sort == sort {
            Emphasis::Secondary
        } else {
            Emphasis::Ghost
        };
        button(rich_line(
            &format!("{label}{}", state.texts.resolve(key)),
            false,
            FONT_SM,
        ))
        .on_press(Message::SessionSortChanged(sort))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, emphasis, status))
    };
    let archived = button(rich_line(
        &format!(
            "{}: {}",
            state.texts.resolve("gui.session.archived"),
            if state.session_show_archived {
                state.texts.resolve("gui.session.on")
            } else {
                state.texts.resolve("gui.session.off")
            }
        ),
        false,
        12.0,
    ))
    .on_press(Message::SessionArchivedToggled(
        !state.session_show_archived,
    ))
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            search.into(),
            sort_button(SessionSort::LastActive, "gui.session.sort.recent").into(),
            sort_button(SessionSort::Created, "gui.session.sort.created").into(),
            sort_button(SessionSort::Title, "gui.session.sort.title").into(),
            archived.into(),
        ],
    ))
    .spacing(SPF_1)
    .into()
}
