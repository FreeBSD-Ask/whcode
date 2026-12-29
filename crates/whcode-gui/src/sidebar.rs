//! 侧栏（会话列表、任务列表、分组、页签）。

use crate::*;

use iced::widget::{button, column, container, row, scrollable, tooltip};
use iced::{Background, Border, Color, Element, Length};
use whcode_app::view_source::{SessionRow as ViewSessionRow, TaskRow as ViewTaskRow, ViewId};
use whcode_domain::i18n::is_rtl_locale;

/// 会话行悬浮卡片延迟毫秒（z.M.134：上游 300ms hover intent）。
pub(crate) const SESSION_HOVER_DELAY_MS: u64 = 300;

/// 侧栏分组标题（ADR-102 功能对齐）：whcode 的分区语义（任务／项目／视图），
/// 用小号次级前景色，只做分组不做交互。
pub(crate) fn sidebar_section<'a>(state: &'a State, key: &'static str) -> Element<'a, Message> {
    let subtle = control_colors(state.theme).subtle;
    container(colored_line(
        state.texts.resolve(key),
        false,
        FONT_SM,
        subtle,
    ))
    .padding([SP_1, SP_2_5])
    .width(Length::Fill)
    .into()
}

/// 会话详情标签（ADR-102）：只在**选中具体会话**后出现。
///
/// 事件／diff／Spec／任务这些是“这个会话”的诊断面，不是全局导航——用户明确要求不要
/// 塞进侧栏。未选会话（空态）时整行不出现，界面只剩对话与输入。
pub(crate) fn session_tabs(state: &State) -> Option<Element<'_, Message>> {
    if state.selected.is_none() || state.panels_open {
        return None;
    }
    let theme = state.theme;
    let tab = |item: ViewId| -> Element<'_, Message> {
        let selected = state.view == item;
        let emphasis = if selected {
            Emphasis::Secondary
        } else {
            Emphasis::Ghost
        };
        button(rich_line(
            state.texts.resolve(item.title_key()),
            false,
            FONT_SM,
        ))
        .on_press(Message::SelectView(item))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, emphasis, status))
        .into()
    };
    let split = ViewId::ALL.len().div_ceil(2);
    let first: Vec<Element<'_, Message>> = ViewId::ALL[..split].iter().map(|i| tab(*i)).collect();
    let second: Vec<Element<'_, Message>> = ViewId::ALL[split..].iter().map(|i| tab(*i)).collect();
    Some(
        column![row(first).spacing(SPF_1), row(second).spacing(SPF_1)]
            .spacing(SPF_1)
            .into(),
    )
}

/// 相对更新时间（侧栏任务行右侧）：与 whcode 任务行一致显示“多久前更新”。
///
/// 只在重绘时读一次系统时间——不建定时器（FR-714）。
pub(crate) fn relative_time_label(state: &State, then_ms: i64) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(then_ms);
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    if minutes < 1 {
        return state.texts.resolve("gui.time.now").to_string();
    }
    if minutes < 60 {
        return state
            .texts
            .resolve_fmt("gui.time.minutes", &[("n", &minutes.to_string())]);
    }
    let hours = minutes / 60;
    if hours < 24 {
        return state
            .texts
            .resolve_fmt("gui.time.hours", &[("n", &hours.to_string())]);
    }
    state
        .texts
        .resolve_fmt("gui.time.days", &[("n", &(hours / 24).to_string())])
}

/// 侧栏标题截断（字符边界，避免 UTF-8 截断 panic）；侧栏宽度有限，长标题必有省略号。
pub(crate) fn sidebar_title(text: &str) -> String {
    const MAX: usize = 18;
    let mut out: String = text.chars().take(MAX).collect();
    if text.chars().count() > MAX {
        out.push('…');
    }
    out
}

/// 会话行悬浮卡片文本行（z.M.134；上游 `task-row-hover-details`）：只展示任务上下文，
/// 不复制项目身份。路径取会话 cwd，否则工作区根（本地主目录缩写为 `~`）；分支与变更
/// 统计取工作区状态（非 Git 或未取得时隐藏）；最近活动、任务进度与未读数来自目录行。
pub(crate) fn session_hover_lines(state: &State, index: usize) -> Vec<String> {
    let Some(row) = state.sidebar_sessions.get(index) else {
        return Vec::new();
    };
    let mut lines = vec![if row.title.trim().is_empty() {
        row.id.clone()
    } else {
        row.title.clone()
    }];
    let raw_path = row
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty())
        .map(str::to_string)
        .or_else(|| {
            state
                .workspace_root
                .as_ref()
                .map(|root| root.display().to_string())
        });
    if let Some(path) = raw_path {
        lines.push(format!(
            "{} {}",
            state.texts.resolve("gui.session.hover.path"),
            whcode_platform::paths::abbreviate_home(&path)
        ));
    }
    lines.push(format!(
        "{} {}",
        state.texts.resolve("gui.session.hover.recent"),
        relative_time_label(state, row.last_active_at_ms)
    ));
    // 分支与变更统计取工作区状态：仅当会话 cwd 缺省或等于工作区根时适用；
    // worktree 会话（cwd 不同）不显示工作区分支／变更（未按 cwd 另查 Git，不伪造）。
    let uses_workspace_root = match row
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty())
    {
        None => true,
        Some(cwd) => state.workspace_root.as_ref().is_some_and(|root| {
            cwd.trim_end_matches(['/', '\\'])
                == root.display().to_string().trim_end_matches(['/', '\\'])
        }),
    };
    if uses_workspace_root
        && let Some(status) = state.workspace_status.as_ref()
        && status.is_repository
    {
        let branch = match status.branch.as_deref() {
            Some(branch) => format!(
                "{} {branch}",
                state.texts.resolve("gui.session.hover.branch")
            ),
            None => state
                .texts
                .resolve("gui.session.hover.detached")
                .to_string(),
        };
        lines.push(branch);
        let staged = status.staged;
        let unstaged = status.unstaged;
        let untracked = status.untracked;
        if staged + unstaged + untracked > 0 {
            lines.push(state.texts.resolve_fmt(
                "gui.session.hover.changes",
                &[
                    ("staged", &staged.to_string()),
                    ("unstaged", &unstaged.to_string()),
                    ("untracked", &untracked.to_string()),
                ],
            ));
        }
    }
    if row.tasks_total > 0 {
        lines.push(state.texts.resolve_fmt(
            "gui.session.hover.tasks",
            &[
                ("active", &row.tasks_active.to_string()),
                ("total", &row.tasks_total.to_string()),
            ],
        ));
    }
    if row.unread > 0 {
        lines.push(state.texts.resolve_fmt(
            "gui.session.hover.unread",
            &[("count", &row.unread.to_string())],
        ));
    }
    lines
}

/// 会话行悬浮卡片（z.M.134）：标题加粗，其余行次级色；宽度有界（320px）。
pub(crate) fn session_hover_card(state: &State, index: usize) -> Element<'static, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut items: Vec<Element<'static, Message>> = Vec::new();
    for (position, line) in session_hover_lines(state, index).iter().enumerate() {
        if position == 0 {
            items.push(rich_line(line, true, FONT_SM));
        } else {
            items.push(colored_line(line, false, FONT_XS, subtle));
        }
    }
    column(items).spacing(SPF_0_5).max_width(320.0).into()
}

/// 侧栏任务行（ADR-102 功能对齐）：会话标题 + 选中竖条，点击直接进入对话。
///
/// 这是 whcode 侧栏“任务列表”的等价物——侧栏承载**真实数据**（有哪些会话），
/// 不再是内部视图的目录。
pub(crate) fn sidebar_session(state: &State, index: usize) -> Element<'_, Message> {
    let theme = state.theme;
    let selected = state.selected == Some(index);
    let raw = state
        .sidebar_sessions
        .get(index)
        .map(|row| row.title.as_str())
        .unwrap_or_default();
    let title = if raw.trim().is_empty() {
        state
            .sidebar_sessions
            .get(index)
            .map(|row| row.id.clone())
            .unwrap_or_else(|| format!("{index}"))
    } else {
        sidebar_title(raw)
    };
    let bar_color = if selected {
        control_colors(theme).text
    } else {
        Color::TRANSPARENT
    };
    let bar = container(column![])
        .width(Length::Fixed(2.0))
        // 固定行高：`Fill` 会向父容器要剩余高度，把每个会话行撑成一大块空白。
        .height(Length::Fixed(16.0))
        .style(move |_theme| container::Style {
            background: Some(Background::Color(bar_color)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: iced::border::radius(1.0_f32),
            },
            ..container::Style::default()
        });
    let stamp = state
        .sidebar_sessions
        .get(index)
        .map(|row| relative_time_label(state, row.last_active_at_ms))
        .unwrap_or_default();
    // 活泼性（FR-813）：侧栏与主视图一致，运行中会话前缀原生 ● 。
    let active = state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| state.snapshot.active_sessions.contains(&row.id));
    // 置顶（T442）：原生文本标记，置顶行在排序中优先；不与活跃圆点混用颜色。
    let pinned = state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| row.pinned);
    let mut title_text = if active {
        format!("● {title}")
    } else {
        title.clone()
    };
    if pinned {
        title_text = format!("★ {title_text}");
    }
    let body = row![
        bar,
        container(rich_line(&title_text, false, FONT_BASE)).width(Length::Fill),
        colored_line(&stamp, false, FONT_XS, control_colors(theme).subtle),
    ]
    .spacing(SPF_1_5)
    .align_y(iced::Alignment::Center);
    let body = if state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| row.archived)
    {
        body.push(
            container(rich_line(
                state.texts.resolve("gui.session.archived"),
                false,
                FONT_XS,
            ))
            .padding([1, SP_1])
            .style(move |_theme| badge_style(theme)),
        )
    } else {
        body
    };
    let row_button = button(body)
        .on_press(Message::SelectSession(index))
        .width(Length::Fill)
        .padding([SP_1, SP_2_5])
        .style(move |_theme, status| sidebar_style(theme, selected, status));
    // z.M.134：会话行悬浮卡片——300ms 意图后右侧弹出，指针离开行即关闭。
    tooltip(
        row_button,
        session_hover_card(state, index),
        tooltip::Position::Right,
    )
    .delay(std::time::Duration::from_millis(SESSION_HOVER_DELAY_MS))
    .gap(SPF_1)
    .padding(f32::from(SP_2))
    .style(move |_theme| tooltip_style(theme))
    .into()
}

/// 会话行文本（FR-746）：选中标记 + 活性标记 + `id 标题 [阶段]`。
///
/// 活性标记（FR-813）：存在未结束 turn 的会话前缀 `● `（原生文本，非 Web/HTML）。
pub(crate) fn session_line(session: &ViewSessionRow, selected: bool, active: bool) -> String {
    let marker = if selected { "> " } else { "  " };
    let dot = if active { "● " } else { "" };
    let pin = if session.pinned { "★ " } else { "" };
    let unread = if session.unread > 0 {
        format!("•{} ", session.unread)
    } else {
        String::new()
    };
    // 任务进度（T442／G2-06）：读取层 join 的派生计数，不复制任务状态。
    let tasks = if session.tasks_total > 0 {
        format!(" ·{}/{}", session.tasks_active, session.tasks_total)
    } else {
        String::new()
    };
    format!(
        "{marker}{dot}{pin}{unread}{} {} [{}]{tasks}",
        session.id, session.title, session.stage
    )
}

/// 侧栏分组（T442／G2-06）：置顶独立分区，活跃次之，归档末位（与 Web `SessionGroup` 同源）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarGroup {
    Pinned,
    Active,
    Archived,
}

/// 会话行所属分区：归档优先判定，其次置顶，其余为活跃。
pub(crate) fn sidebar_group(session: &ViewSessionRow) -> SidebarGroup {
    if session.archived {
        SidebarGroup::Archived
    } else if session.pinned {
        SidebarGroup::Pinned
    } else {
        SidebarGroup::Active
    }
}

/// 会话目录体（FR-746）：置顶／活跃／归档分组标题 + 行（T442／G2-06，与 Web 同源）。
pub(crate) fn session_body(state: &State) -> Element<'_, Message> {
    let mut lines: Vec<String> = Vec::new();
    let mut last: Option<SidebarGroup> = None;
    for (index, session) in state.snapshot.sessions.iter().enumerate() {
        let group = sidebar_group(session);
        if last != Some(group) {
            last = Some(group);
            lines.push(match group {
                SidebarGroup::Pinned => state.texts.resolve("gui.session.group.pinned").to_string(),
                SidebarGroup::Active => state.texts.resolve("gui.session.group.active").to_string(),
                SidebarGroup::Archived => state
                    .texts
                    .resolve("gui.session.group.archived")
                    .to_string(),
            });
        }
        let selected = state.selected == Some(index);
        let active = state.snapshot.active_sessions.contains(&session.id);
        lines.push(session_line(session, selected, active));
    }
    if lines.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), false, FONT_LG);
    }
    scrollable(
        column(
            lines
                .into_iter()
                .map(|line| rich_line(&line, false, FONT_BASE))
                .collect::<Vec<_>>(),
        )
        .spacing(SPF_0_5),
    )
    .style(move |_, _| state.theme.scrollbar())
    .height(Length::Fill)
    .into()
}

/// 任务分组：状态稳定名的展示序（运行中→阻塞→失败→可调度→待办→完成→中止→
/// 中断→未知；未知状态按字典序并入末组，不丢弃任何任务）。
pub(crate) fn task_group_rank(status: &str) -> u8 {
    match status {
        "running" => 0,
        "blocked" => 1,
        "failed" => 2,
        "ready" => 3,
        "pending" => 4,
        "completed" => 5,
        "aborted" => 6,
        "interrupted" => 7,
        _ => 8,
    }
}

/// 按状态分组任务下标（保留原始下标，供行内动作继续按原索引执行）。
pub(crate) fn grouped_task_indexes(tasks: &[ViewTaskRow]) -> Vec<(String, Vec<usize>)> {
    let mut statuses: Vec<String> = tasks.iter().map(|task| task.status.clone()).collect();
    statuses.sort_by(|left, right| {
        task_group_rank(left)
            .cmp(&task_group_rank(right))
            .then_with(|| left.cmp(right))
    });
    statuses.dedup();
    statuses
        .into_iter()
        .map(|status| {
            let indexes = tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| task.status == status)
                .map(|(index, _)| index)
                .collect();
            (status, indexes)
        })
        .collect()
}

/// 一周从周日开始的界面语言（z.M.086／FR-813；上游 CLDR firstDay：
/// en／ja／ko／pt-BR／id-ID／hi 从周日起，其余从周一起）。
pub(crate) fn week_starts_on_sunday(locale: &str) -> bool {
    matches!(locale, "en" | "ja" | "ko" | "pt-BR" | "id-ID" | "hi")
}

/// 按本地日历分桶（z.M.086／FR-813：九级阶梯 今天／昨天／2 天前／3 天前／本周／上周／
/// 本月／上月／更早；组顺序按阶梯稳定，组内保持原索引顺序）。
///
/// 时间取任务行的 `updated_at_ms`；`now_ms` 由调用方给出（测试可固定）；
/// 自然周起点由 UI 语言 `locale` 决定。
pub(crate) fn timeline_task_indexes(
    tasks: &[ViewTaskRow],
    now_ms: i64,
    locale: &str,
) -> Vec<(String, Vec<usize>)> {
    let sunday_first = week_starts_on_sunday(locale);
    let mut buckets: Vec<(whcode_app::calendar::TimelineBucket, Vec<usize>)> = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let bucket =
            whcode_app::calendar::timeline_bucket(task.updated_at_ms, now_ms, sunday_first);
        if let Some(entry) = buckets.iter_mut().find(|(key, _)| *key == bucket) {
            entry.1.push(index);
        } else {
            buckets.push((bucket, vec![index]));
        }
    }
    buckets.sort_by_key(|(bucket, _)| bucket.rank());
    buckets
        .into_iter()
        .map(|(bucket, indexes)| (bucket.key(), indexes))
        .collect()
}

/// 任务面板体（FR-747／T442）：按状态分组（whcode 任务侧栏的分组视图），组内保留
/// 依赖缩进与重试计数；行数有界（≤50）。
pub(crate) fn task_body(state: &State) -> Element<'_, Message> {
    if state.snapshot.tasks.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), false, FONT_LG);
    }
    let mut elements: Vec<Element<'_, Message>> = Vec::new();
    if !state.snapshot.summary.is_empty() {
        elements.push(rich_line(&state.snapshot.summary, false, FONT_SM));
    }
    let shown = state.snapshot.tasks.len().min(50);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let groups = if state.task_timeline {
        timeline_task_indexes(&state.snapshot.tasks[..shown], now_ms, &state.texts.locale)
    } else {
        grouped_task_indexes(&state.snapshot.tasks[..shown])
    };
    let subtle = control_colors(state.theme).subtle;
    // 分组口径切换（状态 ↔ 时间线）：一个可逆的视图选项，不改数据。
    elements.push(
        button(colored_line(
            state.texts.resolve(if state.task_timeline {
                "gui.task.group_timeline"
            } else {
                "gui.task.group_status"
            }),
            false,
            FONT_XS,
            subtle,
        ))
        .on_press(Message::TaskGroupToggle)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(state.theme, Emphasis::Ghost, status))
        .into(),
    );
    for (status, indexes) in groups {
        // 组标题：分组名＋计数（数据标签，不做颜色-only 表达）。
        let label = if state.task_timeline {
            match status.strip_prefix("daysAgo:") {
                Some(days) => state
                    .texts
                    .resolve_fmt("gui.task.bucket.days_ago", &[("days", days)]),
                None => state
                    .texts
                    .resolve(&format!("gui.task.bucket.{status}"))
                    .to_string(),
            }
        } else {
            status.clone()
        };
        elements.push(colored_line(
            &format!("— {label} ({}) —", indexes.len()),
            false,
            FONT_XS,
            subtle,
        ));
        for index in indexes {
            let task = &state.snapshot.tasks[index];
            let indent = if task.parent_id.is_some() {
                "  ↳ "
            } else {
                ""
            };
            let retries = if task.retry_count > 0 {
                format!(
                    " · {}",
                    state.texts.resolve_fmt(
                        "gui.task.retries",
                        &[("count", &task.retry_count.to_string())]
                    )
                )
            } else {
                String::new()
            };
            elements.push(rich_line(
                &format!(
                    "{indent}{} {} [{}]{}",
                    task.id, task.title, task.status, retries
                ),
                true,
                FONT_BASE,
            ));
        }
    }
    scrollable(column(elements).spacing(SPF_0_5))
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}

/// 任务行按钮（Tasks 视图）：每行 retry/abort（与 TUI 的 R/X 同语义，ADR-056）。
pub(crate) fn task_buttons(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let theme = state.theme;
    let mut rows = column![].spacing(SPF_0_5);
    for (index, task) in state.snapshot.tasks.iter().take(50).enumerate() {
        let label = format!("{} {} {}", task.id, task.status.as_str(), task.title);
        let retry = button(rich_line(
            state.texts.resolve("gui.task.retry"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskRetry(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let abort = button(rich_line(
            state.texts.resolve("gui.task.abort"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskAbort(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        let points = button(rich_line(
            state.texts.resolve("gui.checkpoints.open"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskCheckpoints(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        rows = rows.push(
            row(mirrored_order(
                rtl,
                vec![
                    rich_line(label.as_str(), false, FONT_CAPTION),
                    retry.into(),
                    abort.into(),
                    points.into(),
                ],
            ))
            .spacing(SPF_1_5),
        );
    }
    if state.snapshot.tasks.is_empty() {
        rows = rows.push(rich_line(
            state.texts.resolve("tui.empty"),
            false,
            FONT_CAPTION,
        ));
    }
    scrollable(rows.height(Length::Fill)).into()
}
