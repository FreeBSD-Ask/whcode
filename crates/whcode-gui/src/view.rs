//! 启动入口（run 系列）与根视图（view 与面板键名）。

use crate::*;

use std::rc::Rc;

use iced::widget::{button, column, container, mouse_area, row, stack};
use iced::{Element, Font, Length, Padding, window};
use whcode_app::commands::CommandExecutor;
use whcode_app::panels::{McpStatus, SubagentState};
use whcode_app::view_source::{ViewId, ViewSource};
use whcode_domain::i18n::is_rtl_locale;

/// 启动 GUI 闭环。
///
/// `source` 由装配根构造（只读快照生成方），生命周期须覆盖整个应用；
/// 调用方负责在无交互环境时不要进入本函数。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run(source: Box<dyn ViewSource>, options: RunOptions) -> iced::Result {
    run_with_automation(source, options, None, None)
}

/// 启动 GUI 闭环并注入工作区 Hook 状态来源（T445／FR-816）。
///
/// `hooks` 为 `None` 时设置面板的 Hook 节显式显示“未接入”，不伪造空列表。装配根
/// 接入前仍可调用 [`run`]（本参数的缺省形态），因此既有调用点无需因为本节改动而调整。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run_with_hooks(
    source: Box<dyn ViewSource>,
    options: RunOptions,
    hooks: Option<Rc<dyn HooksSource>>,
) -> iced::Result {
    run_with_automation(source, options, hooks, None)
}

/// 启动 GUI 闭环并注入工作区 Hook 与定时任务来源（T450／FR-821）。
///
/// `hooks` 与 `automation` 为 `None` 时，设置面板对应节显式显示“未接入”，不伪造
/// 空列表。两者都是只读快照：GUI 不调度、不 tick、不写库。既有调用点仍可走 [`run`]
/// 或 [`run_with_hooks`]（后者的 `automation` 缺省为 `None`）。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run_with_automation(
    source: Box<dyn ViewSource>,
    options: RunOptions,
    hooks: Option<Rc<dyn HooksSource>>,
    automation: Option<Rc<dyn AutomationSource>>,
) -> iced::Result {
    let source: Rc<dyn ViewSource> = Rc::from(source);
    let RunOptions {
        theme,
        texts,
        workspace,
        workspace_root,
        command_executor,
        llm_executor,
        model_editor,
        file_index,
        file_previewer,
        workspace_tree,
        terminal_host,
        background_tasks,
        settings,
        fonts,
        subagent_models,
        shortcuts,
        share_source,
        mcp_trust,
    } = options;
    // 执行器以 Rc 共享进状态闭包（iced 的状态构造器要求可重复调用；Rc 克隆即可）。
    let executor_shared: Option<Rc<dyn CommandExecutor>> = command_executor.map(Rc::from);
    let llm_shared: Option<std::sync::Arc<dyn GuiLlmExecutor>> = llm_executor;
    let model_editor_shared: Option<Rc<dyn ModelEditor>> = model_editor;
    let file_index_shared: Option<Rc<dyn FileIndex>> = file_index;
    let file_previewer_shared: Option<Rc<dyn FilePreviewer>> = file_previewer;
    let workspace_tree_shared: Option<Rc<dyn WorkspaceTree>> = workspace_tree;
    let terminal_host_shared: Option<Rc<dyn TerminalHost>> = terminal_host;
    let background_tasks_shared: Option<Rc<dyn BackgroundTaskSource>> = background_tasks;
    // 拖拽附件的工作区根（T463）：随 RunOptions 注入，不在 GUI 内探测目录。
    let workspace_root_shared: Option<std::path::PathBuf> = workspace_root;
    let settings_shared: Option<Rc<dyn SettingsStore>> = settings;
    let fonts_shared: Option<Rc<dyn FontsSource>> = fonts;
    let hooks_shared: Option<Rc<dyn HooksSource>> = hooks;
    let automation_shared: Option<Rc<dyn AutomationSource>> = automation;
    let subagent_shared: Option<Rc<dyn SubagentModelSource>> = subagent_models;
    let share_shared: Option<Rc<dyn ShareSource>> = share_source;
    let mcp_trust_shared: Option<Rc<dyn McpTrustSource>> = mcp_trust;

    let mut app = iced::application(
        move || {
            let mut state = State::new(
                Rc::clone(&source),
                texts.clone(),
                theme,
                executor_shared.clone(),
                llm_shared.clone(),
            );
            // 侧栏项目名与模型写面在构造后注入（State::new 签名不变，测试不动）。
            state.workspace_name = workspace.clone();
            state.workspace_root = workspace_root_shared.clone();
            state.model_editor = model_editor_shared.clone();
            state.file_index = file_index_shared.clone();
            state.file_previewer = file_previewer_shared.clone();
            state.workspace_tree = workspace_tree_shared.clone();
            state.terminal_host = terminal_host_shared.clone();
            state.background_source = background_tasks_shared.clone();
            state.settings = settings_shared.clone();
            // 字号随 ui.json 恢复（主题已由装配根按偏好设置；字号由本层读回）。
            // 读取失败沿用默认 100——装配根已就同一文件显式告警，这里不重复报错。
            if let Some(store) = settings_shared.as_ref()
                && let Ok(preferences) = store.load()
            {
                state.font_scale = preferences.font_scale;
                set_font_scale_percent(preferences.font_scale);
                // z.M.072：面板宽度（缺失＝按默认；越界已在装配根解析时显式拒绝）。
                if let Some(width) = preferences.sidebar_width {
                    state.sidebar_width = f32::from(width);
                }
                if let Some(width) = preferences.side_pane_width {
                    state.side_pane_width = Some(f32::from(width));
                }
            }
            // z.M.084／FR-811：prompt 历史随工作区持久化，启动读一次；损坏显式提示、不阻断启动。
            state.load_prompt_history();
            state.fonts_source = fonts_shared.clone();
            state.hooks_source = hooks_shared.clone();
            state.automation_source = automation_shared.clone();
            state.subagent_source = subagent_shared.clone();
            state.share_source = share_shared.clone();
            state.mcp_trust_source = mcp_trust_shared.clone();
            // z.C.017／CWE-829：启动读一次 MCP 信任状态；读取失败不阻断启动，设置区显式提示。
            if mcp_trust_shared.is_some() {
                state.refresh_mcp_trust();
            }
            // 子代理模型覆盖（T470）：启动读一次；用户级配置损坏不阻断启动，设置区显式提示。
            if subagent_shared.is_some() {
                state.refresh_subagent_models();
            }
            // 工作区顶栏状态（T465／FR-835）：启动读一次；git 不可用不阻断启动，
            // 顶栏显示显式失败原因（零变更与“未取得”不混淆）。
            match executor_shared.as_ref() {
                Some(executor) => match executor.workspace_status() {
                    Ok(view) => state.workspace_status = Some(view),
                    Err(error) => state.workspace_status_error = Some(error.to_string()),
                },
                None => {
                    state.workspace_status_error =
                        Some(state.texts.resolve("gui.workspace.unavailable").to_string())
                }
            }
            // 快捷键覆盖（T444）：非法项已在配置加载期拒绝；这里仍走一次显式解算。
            state.set_shortcuts(&shortcuts);
            state
        },
        update,
        view,
    )
    .title(|state: &State| state.title())
    .theme(|state: &State| state.theme.iced())
    .subscription(subscription)
    .window(window::Settings {
        size: WINDOW_SIZE,
        position: window::Position::Centered,
        // 图标缺失不阻止启动（取 `None` 即系统默认图标）：图标是标识，不是功能。
        icon: window::icon::from_rgba(
            WINDOW_ICON_RGBA.to_vec(),
            WINDOW_ICON_SIZE,
            WINDOW_ICON_SIZE,
        )
        .ok(),
        // z.M.074／ADR-146 D1：Windows／Linux 无边框窗口（自绘窗控），macOS 保留系统装饰。
        decorations: !main_window::Chrome::desktop_for_platform().shows_window_controls(),
        // 平台专属设置（无边框阴影与 DWM 圆角）由平台层给出（NFR-101，GUI 不判断平台）。
        platform_specific: whcode_platform::window_platform_specific(),
        ..window::Settings::default()
    })
    .default_font(Font::with_name("Inter"));
    for bytes in [FONT_INTER, FONT_NOTO, FONT_JETBRAINS, FONT_SARASA] {
        app = app.font(bytes.to_vec());
    }
    app.run()
}

pub(crate) fn view(state: &State) -> Element<'_, Message> {
    // ADR-102 功能对齐（whcode 侧栏组织）：顶部“新建会话”主操作 → “视图”分区 →
    // “设置”分区。文字是功能名，右侧数字是该功能的数据条数，不再是内部键位。
    let action_theme = state.theme;
    let new_session = button(rich_line(
        state.texts.resolve("gui.sidebar.new_session"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(
        state
            .executor
            .is_some()
            .then_some(Message::OpStart(OpMode::SessionNew)),
    )
    .width(Length::Fill)
    .padding([SP_2, SP_2_5])
    .style(move |_theme, status| control_button_style(action_theme, Emphasis::Primary, status));

    let mut items: Vec<Element<'_, Message>> = vec![new_session.into()];
    // 任务草稿（T442／G2-06）：未持久草稿 pane；首发才创建会话。
    let draft_button = button(rich_line(
        state.texts.resolve("gui.draft.open"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(state.executor.is_some().then_some(Message::OpenDraft))
    .padding([SP_2, SP_2_5])
    .width(Length::Fill)
    .style(move |_theme, status| control_button_style(action_theme, Emphasis::Secondary, status));
    items.push(draft_button.into());
    if state.draft_active {
        let draft_theme = state.theme;
        let draft_close = button(colored_line(
            "×",
            false,
            FONT_SM,
            control_colors(draft_theme).subtle,
        ))
        .on_press(Message::CloseDraft)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(draft_theme, Emphasis::Ghost, status));
        items.push(
            container(
                row![
                    colored_line(
                        state.texts.resolve("gui.draft.active"),
                        true,
                        FONT_SM,
                        control_colors(state.theme).text,
                    ),
                    container(draft_close)
                        .width(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Right),
                ]
                .align_y(iced::Alignment::Center),
            )
            .padding([SP_1, SP_2])
            .width(Length::Fill)
            .into(),
        );
    }
    // “会话”分区：真实会话列表（whcode 侧栏任务列表的等价物）。
    items.push(sidebar_section(state, "gui.sidebar.group.sessions"));
    if state.sidebar_sessions.is_empty() {
        let subtle = control_colors(state.theme).subtle;
        items.push(
            container(colored_line(
                state.texts.resolve("gui.sidebar.empty"),
                false,
                FONT_SM,
                subtle,
            ))
            .padding([SP_1, SP_2])
            .width(Length::Fill)
            .into(),
        );
    } else {
        // 分页（T442／G2-06）：每页固定 14 行，页数与数据源上限共同保证渲染有界。
        let pages = state.session_pages();
        let page = state.session_page.min(pages - 1);
        let (start, end) = state.session_page_rows();
        for index in start..end {
            items.push(sidebar_session(state, index));
        }
        if pages > 1 {
            let subtle = control_colors(state.theme).subtle;
            let prev = button(colored_line("‹", false, FONT_SM, subtle))
                .on_press_maybe((page > 0).then_some(Message::SessionPage(-1)))
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| {
                    control_button_style(action_theme, Emphasis::Ghost, status)
                });
            let next = button(colored_line("›", false, FONT_SM, subtle))
                .on_press_maybe((page + 1 < pages).then_some(Message::SessionPage(1)))
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| {
                    control_button_style(action_theme, Emphasis::Ghost, status)
                });
            items.push(
                container(
                    row![
                        prev,
                        colored_line(&format!("{}/{}", page + 1, pages), false, FONT_XS, subtle),
                        next,
                    ]
                    .spacing(SPF_1)
                    .align_y(iced::Alignment::Center),
                )
                .padding([SP_0_5, SP_2])
                .width(Length::Fill)
                .into(),
            );
        }
    }
    // 归档开关（whcode 的“归档任务”等价物）。
    let archive_theme = state.theme;
    let archive_label = format!(
        "{}: {}",
        state.texts.resolve("gui.session.archived"),
        if state.session_show_archived {
            state.texts.resolve("gui.session.on")
        } else {
            state.texts.resolve("gui.session.off")
        }
    );
    items.push(
        button(rich_line(&archive_label, false, FONT_SM))
            .on_press(Message::SessionArchivedToggled(
                !state.session_show_archived,
            ))
            .width(Length::Fill)
            .padding([5, SP_2])
            .style(move |_theme, status| {
                control_button_style(archive_theme, Emphasis::Ghost, status)
            })
            .into(),
    );
    // “项目”分区：当前工作区（whcode 侧栏按项目组织任务；本仓库单工作区，故为一行）。
    items.push(sidebar_section(state, "gui.sidebar.group.project"));
    let project_theme = state.theme;
    let project_label = if state.workspace_name.is_empty() {
        "—".to_string()
    } else {
        sidebar_title(&state.workspace_name)
    };
    items.push(
        container(colored_line(
            &project_label,
            false,
            FONT_SM,
            control_colors(project_theme).subtle,
        ))
        .padding([SP_1, SP_2])
        .width(Length::Fill)
        .into(),
    );

    // 主视图入口（T479）：自动化与插件市场不渲染工作区顶栏，用 48px 主视图顶栏。
    items.push(sidebar_section(state, "gui.sidebar.group.views"));
    for aux in [
        main_window::AuxView::Automations,
        main_window::AuxView::Marketplace,
    ] {
        let selected = state.aux_view == Some(aux);
        let aux_theme = state.theme;
        items.push(
            button(rich_line(
                state.texts.resolve(aux.title_key()),
                false,
                FONT_BASE,
            ))
            .on_press(Message::OpenAux(aux))
            .width(Length::Fill)
            .padding([7, SP_2])
            .style(move |_theme, status| sidebar_style(aux_theme, selected, status))
            .into(),
        );
    }

    items.push(sidebar_section(state, "gui.sidebar.group.settings"));

    let panel_selected = state.panels_open;
    let panel_theme = state.theme;
    items.push(
        button(rich_line(
            state.texts.resolve("settings.panels.open"),
            false,
            FONT_BASE,
        ))
        .on_press(Message::TogglePanels)
        .width(Length::Fill)
        .padding([7, SP_2])
        .style(move |_theme, status| sidebar_style(panel_theme, panel_selected, status))
        .into(),
    );
    // 侧栏宽度可拖拽调整（z.M.072）：按容器宽度一半上限夹紧（默认 264）。
    let sidebar_theme = state.theme;
    let sidebar_width = state.effective_sidebar_width();
    let sidebar = container(column![
        container(rich_line("WHCode", false, FONT_BASE)).padding([SP_1, SP_1_5]),
        column(items).spacing(SPF_0_5),
    ])
    .padding(SP_2)
    .width(Length::Fixed(sidebar_width))
    .height(Length::Fill)
    .style(move |_theme| sidebar_panel_style(sidebar_theme));

    let body: Element<'_, Message> = if state.panels_open {
        panels_panel(state)
    } else if let Some(aux) = state.aux_view {
        // T479：辅助主视图（自动化／插件市场）不渲染工作区顶栏与诊断标签。
        aux_body(state, aux)
    } else {
        match state.view {
            ViewId::Chat => chat_workspace(state),
            ViewId::Sessions if state.op_mode.is_some() => {
                column![op_panel(state), read_body(state, false)]
                    .spacing(SPF_2)
                    .into()
            }
            ViewId::Sessions => column![
                op_buttons(state),
                session_controls(state),
                content_search_panel(state),
                session_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Tasks => column![
                task_buttons(state),
                task_body(state),
                checkpoint_panel(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Diff => diff_body(state),
            // ADR-091／FR-799：Events 支持选中详情；Spec 支持门禁摘要。
            ViewId::Events if state.op_mode.is_some() => column![
                op_panel(state),
                events_controls(state),
                read_detail_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Events => column![events_controls(state), read_detail_body(state)]
                .spacing(SPF_2)
                .into(),
            _ => read_body(state, false),
        }
    };

    // 顶栏（whcode 形制）：左侧当前会话标题（无会话则“开始新对话”），右侧少量动作；
    // 不再有视图标签行与 KPI 条——主区只讲当前对话这一件事。
    let main_theme = state.theme;
    let subtle = control_colors(main_theme).subtle;
    let title_text = state.current_session_title();
    let meta_text = state.current_session_meta();
    let mut title_col = column![rich_line(&title_text, false, FONT_XL)].spacing(SPF_0_5);
    if !meta_text.is_empty() {
        title_col = title_col.push(colored_line(&meta_text, false, FONT_CAPTION, subtle));
    }

    let mut actions: Vec<Element<'_, Message>> = Vec::new();
    // 选中会话后的行级动作（whcode 任务行的重命名／归档／删除菜单，这里放在顶栏，
    // 因为 iced 没有右键菜单；动作与 whcode 同名同义）。
    if state.selected.is_some() && !state.panels_open {
        let quick = |key: &'static str, message: Message| -> Element<'_, Message> {
            button(rich_line(state.texts.resolve(key), false, FONT_SM))
                .on_press(message)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(main_theme, Emphasis::Ghost, status)
                })
                .into()
        };
        actions.push(quick(
            "gui.op.rename",
            Message::OpStart(OpMode::SessionRename),
        ));
        // 置顶／取消置顶（T442）：组织态写入经命令门面与审计。
        actions.push(quick(
            if state.selected_pinned() {
                "gui.op.unpin"
            } else {
                "gui.op.pin"
            },
            Message::TogglePin,
        ));
        // 未读标记（T442）：未读 > 0 时按钮推进游标，已读时回到未读（可撤销）。
        actions.push(quick(
            if state.selected_unread() > 0 {
                "gui.op.mark_read"
            } else {
                "gui.op.mark_unread"
            },
            Message::ToggleRead,
        ));
        actions.push(quick("gui.side.toggle", Message::ToggleSidePane));
        actions.push(quick(
            "gui.op.archive",
            Message::OpStart(OpMode::SessionArchive { archived: true }),
        ));
        actions.push(quick(
            "gui.op.delete",
            Message::OpStart(OpMode::SessionDelete),
        ));
    }
    if state.view != ViewId::Chat {
        // 进入诊断视图后必须能一键回到对话（否则用户会卡在诊断页）。
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.chat.back"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::SelectView(ViewId::Chat))
            .padding([5, SP_2_5])
            .style(move |_theme, status| {
                control_button_style(main_theme, Emphasis::Secondary, status)
            })
            .into(),
        );
    }
    // T474／FR-844：分享入口只在选中会话时出现；预检→确认两段式。
    if state.selected.is_some() && !state.panels_open {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.share.title"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::SharePlanStart)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
            .into(),
        );
    }
    // T479：侧栏收起／展开（收起后主区占满，主视图顶栏左侧让出安全区）。
    actions.push(
        button(rich_line(
            state.texts.resolve(if state.sidebar_collapsed {
                "gui.sidebar.expand"
            } else {
                "gui.sidebar.collapse"
            }),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::SidebarToggle)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
        .into(),
    );
    // 顶栏右侧常驻“设置”入口（whcode 也在顶栏给设置）。
    actions.push(
        button(rich_line(
            state.texts.resolve("gui.sidebar.group.settings"),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::TogglePanels)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
        .into(),
    );
    // z.M.074／ADR-146 D1／D3：无边框窗口的主菜单与自绘窗控统一在窗口贴边窗控条渲染
    // （window_caption_bar，紧贴窗口上缘与右缘）；系统窗控风格（macOS 红绿灯）下仍在本行
    // 保留主菜单入口。
    if !state.main_chrome.shows_window_controls() {
        actions.push(caption_menu_button(state));
    }
    // z.M.074／ADR-146 D2：无边框窗口下标题行参与拖动（整行由外层 MouseArea 承接，
    // 按钮先于拖动区处理按下并捕获事件，不触发拖动）。
    let header = row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        std::iter::once(title_col.width(Length::Fill).into())
            .chain(actions)
            .collect(),
    ))
    .spacing(SPF_2)
    .align_y(iced::Alignment::Center);

    let body = match session_tabs(state) {
        // T465 二级顶栏：项目 › 当前视图，位于诊断标签之上。
        Some(tabs) => column![project_subheader(state), tabs, body]
            .spacing(SPF_2_5)
            .into(),
        None => body,
    };
    // T479：两个辅助主视图用 48px 主视图顶栏替代工作区顶栏与常规标题行；
    // z.M.074／ADR-146 D3：新任务草稿态不渲染完整顶栏，改用 48px 轻量拖拽顶栏。
    let top: Element<'_, Message> = match state.aux_view {
        Some(aux) => main_view_header(state, aux),
        None if state.draft_active => draft_drag_bar(state),
        None => {
            let bar: Element<'_, Message> =
                column![workspace_bar(state), header].spacing(SPF_3).into();
            // z.M.074／ADR-146 D2：无边框窗口的顶栏（工作区状态行＋标题行）整体参与拖动，
            // 按钮先于 MouseArea 处理按下并捕获事件，不触发拖动；右键呼出系统窗口菜单。
            if state.main_chrome.shows_window_controls() {
                mouse_area(bar)
                    .on_press(Message::WindowDrag)
                    .on_right_press(Message::WindowSystemMenu)
                    .into()
            } else {
                bar
            }
        }
    };
    let mut card_body = column![top];
    if state.git_open {
        card_body = card_body.push(git_panel(state));
    }
    if state.share_plan.is_some()
        || state.share_status.is_some()
        || state.share_revoke.is_some()
        || state.share_last_out.is_some()
    {
        card_body = card_body.push(share_panel(state));
    }
    card_body = card_body.push(hairline(main_theme)).push(body);
    // z.M.074／ADR-146 D5：内容面板外沿圆角按平台口径取值（Windows 11 最大化转直角）。
    let content_radius = main_window::content_corner_radius(state.main_chrome);
    // z.M.074／ADR-146：内容面板上内边距取 SP_5（24），与外层 SP_2（8）合计 32，
    // 正好让窗口贴边窗控条（高 32）落在留白带内，不压住顶栏与工作区内容。
    let card = container(card_body.spacing(SPF_3).height(Length::Fill))
        .padding(Padding {
            top: f32::from(SP_5),
            right: f32::from(SP_4),
            bottom: f32::from(SP_4),
            left: f32::from(SP_4),
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| card_style_radius(main_theme, content_radius));

    let main = column![
        card,
        hairline(main_theme),
        colored_line(state.footer().as_str(), false, FONT_SM, subtle),
    ]
    .spacing(SPF_1_5)
    .width(Length::Fill)
    .height(Length::Fill);

    // side pane（T443）：展开时贴在主面板一侧；RTL 时整体镜像到左侧。
    let rtl_shell = is_rtl_locale(&state.texts.locale);
    let main: Element<'_, Message> = if state.side_pane_open {
        if rtl_shell {
            row![
                side_pane(state),
                resize_handle(state, ResizeTarget::SidePane),
                main
            ]
            .spacing(SPF_1)
            .into()
        } else {
            row![
                main,
                resize_handle(state, ResizeTarget::SidePane),
                side_pane(state)
            ]
            .spacing(SPF_1)
            .into()
        }
    } else {
        main.into()
    };
    // 外壳行序镜像（FR-766／T279）：RTL 时导航栏在右、主面板在左。
    // T479：侧栏收起时只渲染主区（不预留 264px 占位）。
    let shell = if state.sidebar_collapsed {
        row![main]
    } else if rtl_shell {
        row![main, resize_handle(state, ResizeTarget::Sidebar), sidebar].spacing(SPF_1)
    } else {
        row![sidebar, resize_handle(state, ResizeTarget::Sidebar), main].spacing(SPF_1)
    };
    let base: Element<'_, Message> = container(shell)
        .padding(SP_2)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    // z.M.074／ADR-146 D1／D2：无边框窗口叠加顶缘拖动带、贴边窗控条与八向缩放带
    // （拖动带在留白内，窗控条紧贴窗口右上角，缩放带叠在最上层，窗口顶角仍优先缩放）。
    let base: Element<'_, Message> = if state.main_chrome.shows_window_controls() {
        stack(vec![
            base,
            window_drag_strip(),
            window_caption_bar(state),
            resize_bands(),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        base
    };
    // 命令面板（T444）与主菜单（z.M.074）覆盖在整壳之上；关闭时零开销（不构造覆盖层）。
    if state.palette.open {
        stack(vec![base, palette_overlay(state)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else if state.caption_menu_open {
        stack(vec![base, caption_menu_overlay(state)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else if state.link_menu.is_some() {
        // z.M.135：消息链接右键菜单（按行兜底）；关闭时零开销（不构造覆盖层）。
        stack(vec![base, link_menu_overlay(state)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        base
    }
}

/// 分隔条（z.M.072）：自研可聚焦控件（`ResizeHandle`）——点击聚焦并清除其他输入控件焦点，
/// 聚焦时 ←/→ 每次 16px、Home／End 到极值；悬停／聚焦／拖拽高亮，光标水平调整。
fn resize_handle<'a>(state: &'a State, target: ResizeTarget) -> Element<'a, Message> {
    let dragging = state.resize_drag.is_some_and(|drag| drag.target == target);
    let color = control_colors(state.theme).border_hover;
    ResizeHandle::new(target, dragging, color).into()
}

/// 子代理状态词条键（稳定码 → 文本层）。
pub(crate) fn subagent_state_key(state: SubagentState) -> &'static str {
    match state {
        SubagentState::Running => "settings.panels.state.running",
        SubagentState::Ok => "settings.panels.state.ok",
        SubagentState::Failed => "settings.panels.state.failed",
    }
}

/// MCP 状态词条键（配置态与观测态分开：Ok 表示最近一次调用成功）。
pub(crate) fn mcp_state_key(status: McpStatus) -> &'static str {
    match status {
        McpStatus::Configured => "settings.panels.mcp.configured",
        McpStatus::Ok => "settings.panels.mcp.observed_ok",
        McpStatus::Disabled => "settings.panels.mcp.disabled",
        McpStatus::Running => "settings.panels.state.running",
        McpStatus::Failed => "settings.panels.state.failed",
    }
}
