//! 右侧 side pane（文件树、任务、bash、diff、终端）。

use crate::*;

use iced::widget::{button, column, container, row, scrollable, text_input};
use iced::{Background, Element, Length};
use whcode_app::diff_fold::{DiffRenderRow, fold_diff_lines};
use whcode_domain::i18n::is_rtl_locale;

/// 右侧 side pane（T443）：文件树与当前任务两个标签；宽度固定、内容有界。
pub(crate) fn side_pane(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let tabs = row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            side_tab_button(state, SidePaneTab::Files, "gui.side.files"),
            side_tab_button(state, SidePaneTab::Tasks, "gui.side.tasks"),
            side_tab_button(state, SidePaneTab::Diff, "gui.side.diff"),
            side_tab_button(state, SidePaneTab::Terminal, "gui.side.terminal"),
            side_tab_button(state, SidePaneTab::Bash, "gui.side.bash"),
        ],
    ))
    .spacing(SPF_1);
    let refresh = button(colored_line("↻", false, FONT_SM, subtle))
        .on_press(Message::SideReload)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let header = row![
        tabs,
        refresh,
        container(
            button(colored_line("×", false, FONT_SM, subtle))
                .on_press(Message::SideClose)
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        )
        .width(Length::Fill)
        .align_x(iced::alignment::Horizontal::Right),
    ]
    .align_y(iced::Alignment::Center)
    .spacing(SPF_1);
    let body: Element<'_, Message> = match state.side_tab {
        SidePaneTab::Files => side_files(state),
        SidePaneTab::Tasks => side_tasks(state),
        SidePaneTab::Diff => side_diff(state),
        SidePaneTab::Terminal => side_terminal(state),
        SidePaneTab::Bash => side_bash(state),
    };
    container(column![header, hairline(theme), body].spacing(SPF_1))
        .padding(SP_2)
        .width(Length::Fixed(state.effective_side_pane_width()))
        .height(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

pub(crate) fn side_tab_button<'a>(
    state: &'a State,
    tab: SidePaneTab,
    key: &'static str,
) -> Element<'a, Message> {
    let theme = state.theme;
    let active = state.side_tab == tab;
    button(rich_line(state.texts.resolve(key), active, FONT_SM))
        .on_press(Message::SideTab(tab))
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
        .into()
}

/// 文件树标签：懒加载目录 + 只读预览；错误与截断显式。
pub(crate) fn side_files(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut column_body = column![].spacing(SPF_0_5);
    if let Some(status) = state.tree_status.as_deref() {
        column_body = column_body.push(colored_line(status, false, FONT_CAPTION, subtle));
    }
    if state.workspace_tree.is_none() {
        return column_body.into();
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    tree_rows(state, "", 0, &mut rows);
    let tree = scrollable(column(rows).spacing(SPF_0_5)).height(Length::Fixed(260.0));
    column_body = column_body.push(tree);
    if let Some(preview) = state.side_preview.as_ref() {
        column_body = column_body.push(hairline(state.theme));
        column_body = column_body.push(rich_line(&preview.path, true, FONT_CAPTION));
        let mut lines: Vec<Element<'_, Message>> = Vec::new();
        for (count, line) in preview.content.lines().enumerate() {
            if count >= SIDE_PREVIEW_LINES {
                break;
            }
            lines.push(colored_line(line, false, FONT_CAPTION, subtle));
        }
        column_body =
            column_body.push(scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fill));
    }
    column_body.height(Length::Fill).into()
}

pub(crate) fn tree_rows<'a>(
    state: &'a State,
    dir: &str,
    depth: usize,
    out: &mut Vec<Element<'a, Message>>,
) {
    if depth > SIDE_TREE_DEPTH || out.len() >= SIDE_TREE_ROWS {
        return;
    }
    let Some(listing) = state.tree_entries.get(dir) else {
        return;
    };
    let subtle = control_colors(state.theme).subtle;
    let indent = "  ".repeat(depth);
    for entry in &listing.entries {
        if out.len() >= SIDE_TREE_ROWS {
            return;
        }
        if entry.is_dir {
            let marker = if state.tree_expanded.contains(&entry.path) {
                "▾"
            } else {
                "▸"
            };
            let label = format!("{indent}{marker} {}", entry.name);
            out.push(
                button(colored_line(&label, false, FONT_SM, subtle))
                    .on_press(Message::SideToggleDir(entry.path.clone()))
                    .padding([SP_0_5, SP_1])
                    .width(Length::Fill)
                    .style(move |_theme, status| {
                        control_button_style(state.theme, Emphasis::Ghost, status)
                    })
                    .into(),
            );
            if state.tree_expanded.contains(&entry.path) {
                tree_rows(state, &entry.path, depth + 1, out);
            }
        } else {
            let label = format!("{indent}· {}", entry.name);
            out.push(
                button(colored_line(&label, false, FONT_SM, subtle))
                    .on_press(Message::SideFileOpen(entry.path.clone()))
                    .padding([SP_0_5, SP_1])
                    .width(Length::Fill)
                    .style(move |_theme, status| {
                        control_button_style(state.theme, Emphasis::Ghost, status)
                    })
                    .into(),
            );
        }
    }
    if listing.truncated {
        out.push(colored_line(
            state.texts.resolve("gui.side.truncated"),
            false,
            FONT_CAPTION,
            subtle,
        ));
    }
}

/// 任务标签：当前会话任务（只读、有界）。
pub(crate) fn side_tasks(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if state.side_tasks.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        ));
    }
    for task in state.side_tasks.iter().take(SIDE_TASK_ROWS) {
        rows.push(rich_line(
            &format!("[{}] {}", task.status, task.title),
            false,
            FONT_SM,
        ));
    }
    scrollable(column(rows).spacing(SPF_0_5))
        .height(Length::Fill)
        .into()
}

/// side pane 后台 Bash 标签（FR-814／T443）：任务状态与有界尾部，只读。
pub(crate) fn side_bash(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if let Some(error) = &state.background_error {
        rows.push(colored_line(error, false, FONT_SM, subtle));
    }
    if state.background_tasks.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        ));
    }
    for task in state.background_tasks.iter().take(SIDE_BACKGROUND_ROWS) {
        let exit = task
            .exit_code
            .map(|code| format!(" · {code}"))
            .unwrap_or_default();
        let expanded = state.background_expanded.as_deref() == Some(task.task_id.as_str());
        // 标题即展开开关（同一任务再按收起）；行数始终有界。
        rows.push(
            button(rich_line(
                &format!(
                    "{}{} [{}]{}",
                    if expanded { "▾ " } else { "▸ " },
                    task.task_id,
                    task.status,
                    exit
                ),
                false,
                FONT_SM,
            ))
            .on_press(Message::BackgroundExpand(task.task_id.clone()))
            .padding([SP_0_5, SP_1])
            .style(move |_theme, status| control_button_style(state.theme, Emphasis::Ghost, status))
            .into(),
        );
        let limit = if expanded {
            SIDE_BACKGROUND_DETAIL_LINES
        } else {
            SIDE_BACKGROUND_LINES
        };
        for line in tail_lines(&task.output_tail, limit) {
            rows.push(colored_line(&line, false, FONT_XS, subtle));
        }
    }
    scrollable(column(rows).spacing(SPF_0_5))
        .height(Length::Fill)
        .into()
}

/// 取文本尾部最多 `max` 行（有界；不复制全文）。
pub(crate) fn tail_lines(text: &str, max: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(max)..]
        .iter()
        .map(|line| (*line).to_string())
        .collect()
}

/// side pane diff 标签（T443）：复用当前会话 diff 快照，只读、有界（≤SIDE_DIFF_ROWS）。
/// 折叠与脱敏沿用 Diff 视图同一口径（`fold_diff_lines`／`redact_diff_text`）。
pub(crate) fn side_diff(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    if state.side_diff.is_empty() {
        return colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        );
    }
    let capped: Vec<whcode_app::view_source::DiffLine> = state
        .side_diff
        .iter()
        .take(SIDE_DIFF_ROWS)
        .cloned()
        .collect();
    let toggle_key = if state.diff_expanded {
        "gui.diff.collapse"
    } else {
        "gui.diff.expand"
    };
    let toggle = button(colored_line(
        state.texts.resolve(toggle_key),
        false,
        FONT_SM,
        subtle,
    ))
    .on_press(Message::ToggleDiffFold)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let lines: Vec<Element<'_, Message>> = fold_diff_lines(&capped, state.diff_expanded)
        .into_iter()
        .map(|render_row| match render_row {
            DiffRenderRow::Line { marker, text } => {
                let color = diff_line_color(theme, marker);
                let bar: Element<'_, Message> = container("")
                    .width(Length::Fixed(3.0))
                    .height(Length::Fixed(18.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color)),
                        ..container::Style::default()
                    })
                    .into();
                let body = colored_line(&format!("{marker}{text}"), true, FONT_SM, color);
                row(mirrored_order(
                    is_rtl_locale(&state.texts.locale),
                    vec![bar, body],
                ))
                .spacing(SPF_2)
                .into()
            }
            DiffRenderRow::Folded(count) => colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]),
                false,
                FONT_CAPTION,
                subtle,
            ),
        })
        .collect();
    column![
        toggle,
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| theme.scrollbar())
            .height(Length::Fill)
    ]
    .into()
}

/// 终端标签（ADR-114）：只读输出（最近 200 行）＋行输入；无 PTY、无 ANSI。
pub(crate) fn side_terminal(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let mut body = column![].spacing(SPF_1);
    if let Some(status) = state.terminal_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_CAPTION, subtle));
    }
    if state.terminal_truncated {
        body = body.push(colored_line(
            state.texts.resolve("gui.side.terminal_truncated"),
            false,
            FONT_CAPTION,
            subtle,
        ));
    }
    let skip = state
        .terminal_lines
        .len()
        .saturating_sub(TERMINAL_RENDER_LINES);
    let lines: Vec<Element<'_, Message>> = state
        .terminal_lines
        .iter()
        .skip(skip)
        .map(|line| colored_line(line, true, FONT_CAPTION, subtle))
        .collect();
    let output = scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fill);
    let input = text_input(
        state.texts.resolve("gui.side.terminal_input"),
        &state.terminal_input,
    )
    .on_input(Message::TerminalInputChanged)
    .on_submit(Message::TerminalSubmit)
    .padding(SP_1)
    .size(scaled_size(FONT_SM));
    let run = button(rich_line(
        state.texts.resolve("gui.side.terminal_run"),
        false,
        FONT_SM,
    ))
    .on_press(Message::TerminalSubmit)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    body.push(output)
        .push(row![input, run].spacing(SPF_1))
        .into()
}
