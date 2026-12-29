//! whcode-gui 单元测试（原 lib.rs 测试模块迁出）。

use super::*;

use std::rc::Rc;

use iced::futures::channel::mpsc;
use iced::widget::{button, text_input};
use iced::{Background, Border, Color, Font, Shadow};
use whcode_app::SessionSort;
use whcode_app::commands::{CommandExecutor, FrontendCommand};
use whcode_app::panels::{McpStatus, SubagentState};
use whcode_app::view_source::{
    PanelsSnapshot, SessionRow as ViewSessionRow, TaskRow as ViewTaskRow, VIEW_COUNT, ViewId,
    ViewSnapshot, ViewSource,
};
use whcode_domain::WhError;
use whcode_domain::i18n::{I18n, is_rtl_locale};

use whcode_domain::sync::MutexExt as _;

/// 错误横幅测试（z.M.079／FR-812）。
mod error_banner;

/// 工作区布局与面板宽度测试（z.M.072 分隔条拖拽与自动收起）。
mod layout;

/// 标题栏与窗口外壳测试（z.M.074 无边框自绘标题栏／缩放带／内容圆角；z.M.135 链接右键菜单）。
mod titlebar;

/// 守卫静态扫描的 GUI 源文件（005 REC-013 拆分后覆盖全部生产模块，不含本测试文件）。
const GUI_SOURCE_FILES: &[(&str, &str)] = &[
    ("lib.rs", include_str!("lib.rs")),
    ("theme.rs", include_str!("theme.rs")),
    ("types.rs", include_str!("types.rs")),
    ("state.rs", include_str!("state.rs")),
    ("view.rs", include_str!("view.rs")),
    ("render.rs", include_str!("render.rs")),
    ("update.rs", include_str!("update.rs")),
    ("events.rs", include_str!("events.rs")),
    ("composer.rs", include_str!("composer.rs")),
    ("sidebar.rs", include_str!("sidebar.rs")),
    ("panels.rs", include_str!("panels.rs")),
    ("side_pane.rs", include_str!("side_pane.rs")),
    ("chat.rs", include_str!("chat.rs")),
    ("main_window.rs", include_str!("main_window.rs")),
    ("surface_map.rs", include_str!("surface_map.rs")),
    ("palette.rs", include_str!("palette.rs")),
];

/// ADR-102 校准守卫：GUI 间距必须落在 `spec::SPACE_SCALE`，或为登记在案的亚网格微调。
///
/// 1／3／5／7 是图标基线对齐与 1px 描边补偿的亚像素微调（spec 注释已登记），
/// 其余取值一律须走 `SP_*` 常量——否则改 spec 不会生效，重演字号那类漂移。
#[test]
fn spacing_uses_spec_scale_or_registered_micro_adjustments() {
    use whcode_domain::theme_tokens::spec;
    assert_eq!(
        spec::SPACE_SCALE,
        &[2, 4, 6, 8, 10, 12, 16, 24],
        "间距档位变更须同步本守卫与 CSS 的 --space-* 变量"
    );
    const MICRO: [u16; 4] = [1, 3, 5, 7];
    for (name, source) in GUI_SOURCE_FILES {
        for (index, line) in source.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") || trimmed.starts_with("///") {
                continue;
            }
            for call in [".padding(", ".spacing("] {
                let Some(start) = line.find(call) else {
                    continue;
                };
                let rest = &line[start + call.len()..];
                let Some(end) = rest.find(')') else { continue };
                for arg in rest[..end].split(',') {
                    let arg = arg.trim().trim_start_matches('[').trim_end_matches(']');
                    // 常量引用（SP_x／SPF_x）里的数字不是字面量，跳过。
                    if arg.starts_with("SP_") || arg.starts_with("SPF_") {
                        continue;
                    }
                    let Ok(value) = arg.parse::<u16>() else {
                        continue;
                    };
                    assert!(
                        spec::SPACE_SCALE.contains(&value) || MICRO.contains(&value),
                        "{name} 第 {} 行间距 {value} 不在 SPACE_SCALE 或微调白名单：{line}",
                        index + 1
                    );
                }
            }
        }
    }
}

/// ADR-102 校准守卫：GUI 字号必须全部来自 spec 七级别名常量，不得回潮为字面量。
///
/// 校准前散落 11／15／20 三个不在七级内的值，且 62 处为硬编码——改 spec 不生效。
/// 本测试在编译期常量上做**值域断言**，并静态扫描源码禁止字号字面量（含游离值）。
#[test]
fn font_sizes_come_only_from_spec_scale() {
    use whcode_domain::theme_tokens::spec;
    let scale = [
        f32::from(spec::UI_FONT_2XS),
        f32::from(spec::UI_FONT_XS),
        f32::from(spec::UI_FONT_SM),
        f32::from(spec::UI_FONT_CAPTION),
        f32::from(spec::UI_FONT_BASE),
        f32::from(spec::UI_FONT_LG),
        f32::from(spec::UI_FONT_XL),
    ];
    for value in [FONT_XS, FONT_SM, FONT_CAPTION, FONT_BASE, FONT_LG, FONT_XL] {
        assert!(
            scale.contains(&value),
            "GUI 字号 {value} 不在 spec 七级内：{scale:?}"
        );
    }
    // 静态扫描：rich_line／colored_line 的字号位与 text_size 不得出现小数字面量。
    for (name, source) in GUI_SOURCE_FILES {
        for (index, line) in source.lines().enumerate() {
            if line.trim_start().starts_with("//") || line.contains("assert") {
                continue;
            }
            let suspicious = (line.contains("rich_line(") || line.contains("colored_line("))
                && line
                    .split(',')
                    .any(|part| part.trim().trim_end_matches(')').parse::<f32>().is_ok());
            assert!(
                !suspicious,
                "{name} 第 {} 行出现字号字面量，须改用 FONT_* 常量：{line}",
                index + 1
            );
        }
        // 跨行形态：字号单独成行（rich_line 后换行、再写 false、再写字号、再闭合），
        // 按行扫描会漏——向上回看 6 行是否处于 rich_line／colored_line 调用中。
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let token = line.trim().trim_end_matches(',');
            if token.parse::<f32>().is_err() {
                continue;
            }
            let context = lines[index.saturating_sub(6)..index].join(" ");
            assert!(
                !(context.contains("rich_line(") || context.contains("colored_line(")),
                "{name} 第 {} 行出现跨行字号字面量 {token}，须改用 FONT_* 常量",
                index + 1
            );
        }
    }
}

/// RTL 行序镜像（FR-766／T279）：LTR 保持登记序；RTL 反转；空行序恒空。
#[test]
fn mirrored_order_reverses_children_only_in_rtl() {
    assert_eq!(mirrored_order(false, vec![1, 2, 3]), vec![1, 2, 3]);
    assert_eq!(mirrored_order(true, vec![1, 2, 3]), vec![3, 2, 1]);
    assert_eq!(mirrored_order(false, Vec::<u8>::new()), Vec::<u8>::new());
    assert_eq!(mirrored_order(true, Vec::<u8>::new()), Vec::<u8>::new());
    assert_eq!(mirrored_order(true, vec!["唯一"]), vec!["唯一"]);
}

/// 方向判定随会话语言（FR-766／ADR-062）：阿拉伯语／乌尔都语开镜像，其余保持。
#[test]
fn gui_direction_follows_locale() {
    assert!(is_rtl_locale("ar"));
    assert!(is_rtl_locale("ur-PK"));
    assert!(!is_rtl_locale("zh-CN"));
    assert!(!is_rtl_locale("en"));
}

#[test]
fn theme_names_round_trip_and_unknown_is_rejected() {
    for theme in [
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
        GuiTheme::AmoledNight,
        GuiTheme::TerminalGreen,
        GuiTheme::WhcodeDay,
        GuiTheme::WhcodeNight,
    ] {
        assert_eq!(GuiTheme::parse(theme.name()), Some(theme));
    }
    assert_eq!(GuiTheme::parse("solarized"), None);
}

#[test]
fn theme_colors_are_exact() {
    assert_eq!(GuiTheme::EinkDay.colors(), (Color::WHITE, Color::BLACK));
    assert_eq!(GuiTheme::EinkNight.colors(), (Color::BLACK, Color::WHITE));
    let (background, foreground) = GuiTheme::AmoledNight.colors();
    assert_eq!(background, Color::BLACK);
    assert!((foreground.r - 0.902).abs() < f32::EPSILON);
    assert_eq!(foreground.r, foreground.g);
    assert_eq!(foreground.g, foreground.b);
    // terminal-green：OLED 兼容纯黑底 + 荧光绿字（#00FF00，绿通道满幅）。
    let (background, foreground) = GuiTheme::TerminalGreen.colors();
    assert_eq!(background, Color::BLACK);
    assert_eq!(foreground.r, 0.0);
    assert!((foreground.g - 1.0).abs() < f32::EPSILON);
    assert_eq!(foreground.b, 0.0);
    // whcode 系：从 theme_tokens 冻结值解析（FR-739/740，2026-11-06 用户批准）。
    let (background, foreground) = GuiTheme::WhcodeDay.colors();
    assert_eq!(background, Color::from_rgb8(0xf8, 0xf8, 0xf8));
    assert_eq!(foreground, Color::from_rgb8(0x26, 0x26, 0x26));
    let (background, foreground) = GuiTheme::WhcodeNight.colors();
    assert_eq!(background, Color::from_rgb8(0x16, 0x16, 0x16));
    assert_eq!(foreground, Color::from_rgb8(0xd4, 0xd4, 0xd4));
}

#[test]
fn theme_cycle_returns_to_start_after_six_steps() {
    let mut theme = GuiTheme::EinkDay;
    let mut seen = Vec::new();
    for _ in 0..6 {
        theme = theme.next();
        seen.push(theme.name());
    }
    assert_eq!(
        seen,
        [
            "eink-night",
            "amoled-night",
            "terminal-green",
            "whcode-day",
            "whcode-night",
            "eink-day"
        ]
    );
    assert_eq!(theme, GuiTheme::EinkDay);
}

/// 默认主题为 whcode-night（2026-11-06 用户批准切换，ADR-057/FR-739）。
#[test]
fn default_theme_is_whcode_night() {
    assert_eq!(GuiTheme::default(), GuiTheme::WhcodeNight);
    let (background, _foreground) = GuiTheme::default().colors();
    assert_eq!(background, Color::from_rgb8(0x16, 0x16, 0x16));
}

#[test]
fn scrollbar_uses_only_theme_colors() {
    for theme in [
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
        GuiTheme::AmoledNight,
    ] {
        let (background, foreground) = theme.colors();
        let style = theme.scrollbar();
        let rail = style.vertical_rail;
        assert_eq!(rail.background, Some(Background::Color(background)));
        assert_eq!(rail.scroller.background, Background::Color(foreground));
    }
}

#[test]
fn runs_split_latin_and_cjk() {
    assert_eq!(
        split_runs("会话 Sessions 1/6 核对"),
        vec![(true, "会话"), (false, " Sessions 1/6 "), (true, "核对")]
    );
    assert!(split_runs("").is_empty());
    assert_eq!(split_runs("sessions"), vec![(false, "sessions")]);
    assert_eq!(split_runs("会话"), vec![(true, "会话")]);
}

#[test]
fn font_selection_covers_four_categories() {
    assert_eq!(font_for(false, false), Font::with_name("Inter"));
    assert_eq!(font_for(true, false), Font::with_name("Noto Sans CJK SC"));
    assert_eq!(font_for(false, true), Font::with_name("JetBrains Mono"));
    assert_eq!(font_for(true, true), Font::with_name("Sarasa Mono SC"));
}

#[test]
fn cjk_ranges_cover_punctuation_and_fullwidth() {
    assert!(is_cjk('会'));
    assert!(is_cjk('，'));
    assert!(is_cjk('（'));
    assert!(!is_cjk('S'));
    // 通用标点（U+2014）由 Inter/Noto 的拉丁子集覆盖，不按 CJK 切段。
    assert!(!is_cjk('—'));
}

/// 单会话测试源（ADR-102 后默认进入对话）：选中会话必须来自真实快照路径，
/// 手工塞 `session_ids` 会被 `prepare()` 按数据源覆盖——测试也走同一路径。
struct SingleSessionSource;

impl ViewSource for SingleSessionSource {
    fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
        let mut snapshot = ViewSnapshot::empty(view);
        if view == ViewId::Sessions {
            snapshot.sessions = vec![ViewSessionRow {
                id: "S-1".to_string(),
                title: "测试会话".to_string(),
                stage: "specify".to_string(),
                status: "active".to_string(),
                archived: false,
                created_at_ms: 1,
                last_active_at_ms: 1,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
            }];
        }
        snapshot
    }
}

/// ADR-102：添加模型表单链路——打开、填字段、保存关闭并给出保存位置。
#[test]
fn model_form_opens_fills_and_saves() {
    struct StubEditor;
    impl ModelEditor for StubEditor {
        fn add(&self, draft: &ModelDraft) -> Result<String, WhError> {
            Ok(format!("/tmp/{}", draft.name))
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.model_editor = Some(Rc::new(StubEditor));
    assert!(state.model_editor.is_some());
    let _ = update(&mut state, Message::OpenModelForm);
    assert!(state.model_form.is_some(), "点击后表单必须打开");
    let _ = update(
        &mut state,
        Message::ModelFieldChanged(ModelField::Name, "m1".into()),
    );
    let _ = update(
        &mut state,
        Message::ModelFieldChanged(ModelField::BaseUrl, "https://x".into()),
    );
    let _ = update(
        &mut state,
        Message::ModelFieldChanged(ModelField::Model, "gpt".into()),
    );
    let _ = update(
        &mut state,
        Message::ModelFieldChanged(ModelField::Credential, "KEY".into()),
    );
    let _ = update(&mut state, Message::SaveModel);
    assert!(state.model_form.is_none(), "保存成功后表单关闭");
    assert!(
        state
            .model_form_status
            .as_deref()
            .unwrap_or_default()
            .contains("m1"),
        "必须显示保存位置：{:?}",
        state.model_form_status
    );
}

/// ADR-102 主界面对齐：打开即对话（whcode 行为），侧栏目录与主区视图解耦。
#[test]
fn defaults_to_chat_with_sidebar_sessions() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert_eq!(state.view, ViewId::Chat, "默认视图必须是对话");
    assert_eq!(state.sidebar_sessions.len(), 1, "侧栏目录必须常驻");
    assert_eq!(state.session_ids, vec!["S-1".to_string()]);
}

/// 空数据源状态（T199 顶栏/KPI/状态栏取证；不触库）。
fn empty_state() -> State {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    State::new(source, I18n::default(), GuiTheme::EinkDay, None, None)
}

/// B2（FR-746）：目录视图过滤/排序/归档分组——与 Web `session_directory`
/// 同规则（含归档时活跃在前、归档在后；标题序大小写不敏感）。
#[test]
fn session_directory_filters_sorts_and_groups_archived() {
    let mut state = empty_state();
    let row = |id: &str, title: &str, archived: bool, stamp: i64| ViewSessionRow {
        id: id.to_string(),
        title: title.to_string(),
        stage: "plan".to_string(),
        status: "active".to_string(),
        archived,
        created_at_ms: stamp,
        last_active_at_ms: stamp,
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
    };
    state.all_sessions = vec![
        row("S-1", "Alpha", false, 10),
        row("S-2", "beta", true, 30),
        row("S-3", "Gamma", false, 20),
    ];
    state.session_sort = SessionSort::Title;
    state.apply_session_view();
    assert_eq!(
        state.session_ids,
        vec!["S-1", "S-3"],
        "默认不含归档，标题序"
    );

    state.session_show_archived = true;
    state.apply_session_view();
    assert_eq!(
        state.session_ids,
        vec!["S-1", "S-3", "S-2"],
        "归档排在活跃之后"
    );

    state.session_filter = "gam".to_string();
    state.apply_session_view();
    assert_eq!(state.session_ids, vec!["S-3"], "标题子串过滤");

    state.session_filter = String::new();
    state.session_sort = SessionSort::LastActive;
    state.apply_session_view();
    assert_eq!(
        state.session_ids,
        vec!["S-3", "S-1", "S-2"],
        "最近活跃降序，归档仍排后"
    );
}

/// FR-813：会话行活性标记只在给定时出现，且与选中标记共存（原生文本，非 HTML）。
#[test]
fn session_line_marks_active_session() {
    let row = ViewSessionRow {
        id: "S-7".to_string(),
        title: "运行中".to_string(),
        stage: "plan".to_string(),
        status: "active".to_string(),
        archived: false,
        created_at_ms: 1,
        last_active_at_ms: 1,
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
    };
    let idle = session_line(&row, false, false);
    assert_eq!(idle, "  S-7 运行中 [plan]", "非活跃无圆点");
    let active = session_line(&row, false, true);
    assert!(active.contains("● S-7"), "活跃须带圆点：{active}");
    let selected_active = session_line(&row, true, true);
    assert!(
        selected_active.starts_with("> ● "),
        "选中与活性标记共存：{selected_active}"
    );
    // 置顶标记（T442）：原生文本前缀，与活跃圆点共存。
    let pinned_row = ViewSessionRow {
        pinned: true,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
        ..row.clone()
    };
    let pinned = session_line(&pinned_row, false, false);
    assert!(pinned.contains("★ S-7"), "置顶须带星标：{pinned}");
    // 未读标记（T442）：原生文本计数，与置顶、活跃标记共存。
    let unread_row = ViewSessionRow {
        unread: 3,
        tasks_total: 0,
        tasks_active: 0,
        ..row.clone()
    };
    let unread = session_line(&unread_row, false, false);
    assert!(unread.contains("•3 S-7"), "未读须带计数标记：{unread}");
    let both = ViewSessionRow {
        pinned: true,
        unread: 2,
        tasks_total: 0,
        tasks_active: 0,
        ..row.clone()
    };
    let both = session_line(&both, true, true);
    assert!(
        both.starts_with("> ● ★ •2 S-7"),
        "选中、活跃、置顶与未读标记须共存：{both}"
    );
    // 任务进度（G2-06）：读取层 join 的进行中／总数。
    let tasked = ViewSessionRow {
        tasks_total: 4,
        tasks_active: 2,
        ..row.clone()
    };
    let tasked = session_line(&tasked, false, false);
    assert!(
        tasked.ends_with("·2/4"),
        "任务进度须按 进行中/总数 展示：{tasked}"
    );
}

/// T442／FR-813：草稿按会话保存，重启后恢复；内容未变不重复写。
#[test]
fn draft_saves_and_restores_for_selected_session() {
    use std::cell::RefCell;
    struct DraftExecutor {
        body: RefCell<Option<String>>,
        writes: RefCell<usize>,
    }
    impl CommandExecutor for DraftExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            match command {
                FrontendCommand::DraftSave { session_id, body } => {
                    *self.body.borrow_mut() = Some(body);
                    *self.writes.borrow_mut() += 1;
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                FrontendCommand::DraftLoad { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: self.body.borrow().clone(),
                    })
                }
                FrontendCommand::DraftClear { session_id } => {
                    *self.body.borrow_mut() = None;
                    *self.writes.borrow_mut() += 1;
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                _ => Err(WhError::invalid_state("测试只接受草稿命令")),
            }
        }
    }
    let executor = Rc::new(DraftExecutor {
        body: RefCell::new(None),
        writes: RefCell::new(0),
    });
    let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor_dyn),
        None,
    );
    state.selected = Some(0);
    state.restore_draft();
    assert!(state.chat_input.is_empty(), "无草稿时输入为空");
    state.chat_input = "半句提示词".to_string();
    state.save_draft();
    assert_eq!(executor.writes.borrow().clone(), 1, "内容变化须写一次");
    assert_eq!(
        executor.body.borrow().as_deref(),
        Some("半句提示词"),
        "草稿正文须持久化"
    );
    state.save_draft();
    assert_eq!(executor.writes.borrow().clone(), 1, "内容未变不重复写");

    // 重启：新状态从执行器读回同一草稿。
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
    let mut restarted = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor_dyn),
        None,
    );
    restarted.selected = Some(0);
    restarted.restore_draft();
    assert_eq!(restarted.chat_input, "半句提示词", "重启后草稿必须恢复");
}

/// T442／G2-06：侧栏分页有界——每页固定行数、末页夹紧、筛选回第一页。
#[test]
fn sidebar_pages_are_bounded_and_clamped() {
    struct BulkSource;
    impl ViewSource for BulkSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            let mut snapshot = ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                snapshot.sessions = (0..30)
                    .map(|index| ViewSessionRow {
                        id: format!("S-{index:02}"),
                        title: format!("会话 {index}"),
                        stage: "plan".to_string(),
                        status: "active".to_string(),
                        archived: false,
                        created_at_ms: 1_000 - index,
                        last_active_at_ms: 1_000 - index,
                        pinned: false,
                        unread: 0,
                        tasks_total: 0,
                        tasks_active: 0,
                    })
                    .collect();
            }
            snapshot
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(BulkSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert_eq!(state.session_pages(), 3, "30 条按 14 行分 3 页");
    assert_eq!(state.session_page_rows(), (0, 14));
    let _ = update(&mut state, Message::SessionPage(1));
    assert_eq!(state.session_page, 1);
    assert_eq!(state.session_page_rows(), (14, 28));
    let _ = update(&mut state, Message::SessionPage(5));
    assert_eq!(state.session_page, 2, "越界翻页夹到末页");
    assert_eq!(state.session_page_rows(), (28, 30), "末页只渲染余下 2 条");
    let _ = update(&mut state, Message::SessionFilterChanged("会话 2".into()));
    assert_eq!(state.session_page, 0, "筛选后回到第一页");
}

/// T443：side pane 懒加载文件树与只读预览；目录按需读取、越界由数据源拒绝。
#[test]
fn side_pane_loads_tree_lazily_and_previews_files() {
    struct Tree;
    impl WorkspaceTree for Tree {
        fn entries(&self, dir: &str) -> Result<FileTreeListing, WhError> {
            match dir {
                "" => Ok(FileTreeListing {
                    entries: vec![
                        FileTreeEntry {
                            name: "src".to_string(),
                            path: "src".to_string(),
                            is_dir: true,
                        },
                        FileTreeEntry {
                            name: "README.md".to_string(),
                            path: "README.md".to_string(),
                            is_dir: false,
                        },
                    ],
                    truncated: false,
                }),
                "src" => Ok(FileTreeListing {
                    entries: vec![FileTreeEntry {
                        name: "main.rs".to_string(),
                        path: "src/main.rs".to_string(),
                        is_dir: false,
                    }],
                    truncated: false,
                }),
                _ => Err(WhError::invalid_state("越界")),
            }
        }
    }
    struct Previewer;
    impl FilePreviewer for Previewer {
        fn preview(&self, relative_path: &str, _max: usize) -> Result<FilePreview, WhError> {
            Ok(FilePreview {
                path: relative_path.to_string(),
                kind: PreviewKind::Text,
                content: "fn main() {}".to_string(),
                truncated: false,
            })
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.workspace_tree = Some(Rc::new(Tree));
    state.file_previewer = Some(Rc::new(Previewer));
    let _ = update(&mut state, Message::ToggleSidePane);
    assert!(state.side_pane_open);
    assert_eq!(state.tree_entries.get("").map(|l| l.entries.len()), Some(2));
    let _ = update(&mut state, Message::SideToggleDir("src".to_string()));
    assert!(state.tree_expanded.contains("src"));
    assert_eq!(
        state.tree_entries.get("src").map(|l| l.entries.len()),
        Some(1)
    );
    let _ = update(&mut state, Message::SideFileOpen("src/main.rs".to_string()));
    assert_eq!(
        state
            .side_preview
            .as_ref()
            .map(|preview| preview.path.as_str()),
        Some("src/main.rs")
    );
    let _ = update(&mut state, Message::SideTab(SidePaneTab::Tasks));
    assert_eq!(state.side_tab, SidePaneTab::Tasks);
    let _ = update(&mut state, Message::SideClose);
    assert!(!state.side_pane_open);
}

/// T443：side pane diff 标签载入当前会话 diff 快照；空快照显式空态，渲染有界。
#[test]
fn side_pane_diff_tab_loads_bounded_snapshot() {
    struct DiffSource;
    impl ViewSource for DiffSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            let mut snapshot = ViewSnapshot::empty(view);
            if view == ViewId::Diff {
                snapshot.diff = (0..SIDE_DIFF_ROWS + 5)
                    .map(|index| whcode_app::view_source::DiffLine {
                        marker: ' ',
                        text: format!("line {index}"),
                    })
                    .collect();
            }
            snapshot
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(DiffSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(&mut state, Message::ToggleSidePane);
    let _ = update(&mut state, Message::SideTab(SidePaneTab::Diff));
    assert_eq!(state.side_tab, SidePaneTab::Diff);
    assert_eq!(
        state.side_diff.len(),
        SIDE_DIFF_ROWS + 5,
        "快照全量载入，渲染时再截断"
    );
    let _ = side_pane(&state);

    // 空快照显式空态，不 panic、不伪造。
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut empty = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(&mut empty, Message::ToggleSidePane);
    let _ = update(&mut empty, Message::SideTab(SidePaneTab::Diff));
    assert!(empty.side_diff.is_empty(), "无 diff 快照时为空");
    let _ = side_pane(&empty);
}

/// ADR-114：订阅流按读线程唤醒交付，关闭且排空后结束。
#[test]
fn terminal_stream_delivers_and_ends_after_close() {
    use iced::futures::Stream;
    use iced::futures::task::noop_waker;
    use std::task::Context;

    let (channel, sender) = TerminalChannel::pair();
    let mut stream = TerminalStream {
        channel: channel.clone(),
    };
    let waker = noop_waker();
    let mut context = Context::from_waker(&waker);
    assert!(matches!(
        std::pin::Pin::new(&mut stream).poll_next(&mut context),
        std::task::Poll::Pending
    ));

    assert!(sender.send(TerminalEvent {
        lines: vec!["hello".to_string()],
        truncated: false,
        exited: false,
    }));
    match std::pin::Pin::new(&mut stream).poll_next(&mut context) {
        std::task::Poll::Ready(Some(event)) => assert_eq!(event.lines, ["hello"]),
        other => panic!("应交付已发送事件：{other:?}"),
    }
    sender.close();
    assert!(matches!(
        std::pin::Pin::new(&mut stream).poll_next(&mut context),
        std::task::Poll::Ready(None)
    ));
}

/// ADR-114：终端标签打开会话、提交行、有界输出与关闭回收。
#[test]
fn side_pane_terminal_opens_submits_and_closes() {
    use std::cell::{Cell, RefCell};
    struct FakeSession {
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
        output: TerminalSender,
    }
    impl TerminalSession for FakeSession {
        fn write_line(&mut self, line: &str) -> Result<(), WhError> {
            self.written.borrow_mut().push(line.to_string());
            Ok(())
        }
        fn is_running(&mut self) -> bool {
            !self.closed.get()
        }
        fn close(&mut self) {
            self.closed.set(true);
            self.output.close();
        }
    }
    struct FakeHost {
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
    }
    impl TerminalHost for FakeHost {
        fn open(&self, output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError> {
            Ok(Box::new(FakeSession {
                written: self.written.clone(),
                closed: self.closed.clone(),
                output,
            }))
        }
    }
    let written = Rc::new(RefCell::new(Vec::new()));
    let closed = Rc::new(Cell::new(false));
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.terminal_host = Some(Rc::new(FakeHost {
        written: written.clone(),
        closed: closed.clone(),
    }));
    let _ = update(&mut state, Message::ToggleSidePane);
    let _ = update(&mut state, Message::SideTab(SidePaneTab::Terminal));
    assert!(state.terminal_session.is_some(), "切到终端标签即打开会话");
    assert!(state.terminal_channel.is_some());

    let _ = update(
        &mut state,
        Message::TerminalInputChanged("echo whcode".to_string()),
    );
    let _ = update(&mut state, Message::TerminalSubmit);
    assert_eq!(written.borrow().as_slice(), ["echo whcode"]);
    assert!(state.terminal_input.is_empty(), "提交后清空输入");

    // 有界：超过缓冲上限时丢最旧并标记截断。
    let mut event = TerminalEvent {
        lines: (0..TERMINAL_BUFFER_LINES + 25)
            .map(|index| format!("line {index}"))
            .collect(),
        truncated: false,
        exited: false,
    };
    let _ = update(&mut state, Message::TerminalOutput(event.clone()));
    assert_eq!(state.terminal_lines.len(), TERMINAL_BUFFER_LINES);
    assert!(state.terminal_truncated, "超限必须标记截断");
    event.lines.clear();
    event.exited = true;
    let _ = update(&mut state, Message::TerminalOutput(event));
    assert!(state.terminal_status.is_some(), "退出必须显式提示");
    let _ = side_pane(&state);

    let _ = update(&mut state, Message::SideClose);
    assert!(closed.get(), "关闭面板必须回收会话");
    assert!(state.terminal_channel.is_none());
}

/// ADR-115：终端缓冲行数与字节双上限——超限丢最旧并置 truncated；单行超字节预算按字符边界截断。
#[test]
fn terminal_buffer_enforces_line_and_byte_bounds() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    // 20 行 × 4 KiB = 80 KiB > 64 KiB：丢最旧至字节 ≤ 64 KiB、行数 ≤ 500。
    let event = TerminalEvent {
        lines: (0..20)
            .map(|index| format!("{index:04}{}", "x".repeat(4096 - 4)))
            .collect(),
        truncated: false,
        exited: false,
    };
    let _ = update(&mut state, Message::TerminalOutput(event));
    assert!(state.terminal_truncated, "超字节上限必须标记截断");
    let bytes: usize = state.terminal_lines.iter().map(String::len).sum();
    assert!(bytes <= TERMINAL_BUFFER_BYTES, "字节上限：{bytes}");
    assert!(state.terminal_lines.len() <= TERMINAL_BUFFER_LINES);
    assert_eq!(state.terminal_lines.len(), 16, "64 KiB / 4 KiB = 16 行");
    assert_eq!(state.terminal_bytes, bytes, "字节计数与缓冲一致");

    // 单行超过字节预算：按字符边界截断（多字节字符不劈开），且不超上限。
    let long = format!("{}é", "a".repeat(TERMINAL_BUFFER_BYTES - 1));
    let _ = update(
        &mut state,
        Message::TerminalOutput(TerminalEvent {
            lines: vec![long],
            truncated: false,
            exited: false,
        }),
    );
    let total: usize = state.terminal_lines.iter().map(String::len).sum();
    assert!(
        total <= TERMINAL_BUFFER_BYTES,
        "单行截断后仍不超上限：{total}"
    );
    assert_eq!(state.terminal_bytes, total, "字节计数与缓冲一致");
    let tail = state.terminal_lines.back().expect("缓冲非空");
    assert!(tail.is_ascii(), "多字节尾字符被整字符丢弃");
    assert_eq!(tail.len(), TERMINAL_BUFFER_BYTES - 1);
}

/// ADR-115：终端输入行 ≤ 4 KiB（字节，按字符边界截断；多字节尾字符不劈开）。
#[test]
fn terminal_input_is_capped_at_4kib_bytes_on_char_boundary() {
    let mut state = interactive_state(false);
    let long = format!("{}é", "a".repeat(TERMINAL_MAX_INPUT - 1));
    let _ = update(&mut state, Message::TerminalInputChanged(long));
    assert_eq!(
        state.terminal_input.len(),
        TERMINAL_MAX_INPUT - 1,
        "超 4 KiB 按字符边界截断"
    );
    assert!(state.terminal_input.is_ascii(), "多字节尾字符整字符丢弃");
    let _ = update(
        &mut state,
        Message::TerminalInputChanged("echo ok".to_string()),
    );
    assert_eq!(state.terminal_input, "echo ok");
}

/// T442／G2-06：任务草稿 pane 不落库，首发晋升为正式会话；关闭不删会话。
#[test]
fn draft_pane_promotes_on_first_send_and_closes() {
    use std::cell::RefCell;
    struct PromoteExecutor {
        calls: RefCell<Vec<FrontendCommand>>,
    }
    impl CommandExecutor for PromoteExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            self.calls.borrow_mut().push(command.clone());
            match command {
                FrontendCommand::SessionNew { title, .. } => Ok(
                    whcode_app::commands::CommandOutcome::Session(whcode_app::SessionRow {
                        id: "S-1".to_string(),
                        title,
                        created_at_ms: 1,
                        last_active_at_ms: 1,
                        model: None,
                        archived: false,
                        status: "active".to_string(),
                        stage: "specify".to_string(),
                        pinned: false,
                        unread: 0,
                        tasks_total: 0,
                        tasks_active: 0,
                        cwd: None,
                    }),
                ),
                _ => Err(WhError::invalid_state("测试只接受 SessionNew")),
            }
        }
    }
    let executor = Rc::new(PromoteExecutor {
        calls: RefCell::new(Vec::new()),
    });
    let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor_dyn),
        None,
    );
    let _ = update(&mut state, Message::OpenDraft);
    assert!(state.draft_active, "打开草稿 pane");
    assert!(state.selected.is_none(), "草稿不绑定既有会话");
    assert!(
        executor
            .calls
            .borrow()
            .iter()
            .all(|command| !matches!(command, FrontendCommand::SessionNew { .. })),
        "打开草稿不得创建会话"
    );
    state.chat_input = "首行标题\n正文".to_string();
    assert!(promote_draft(&mut state), "首发必须晋升成功");
    assert!(!state.draft_active);
    assert_eq!(state.selected, Some(0), "晋升后选中新会话");
    match executor
        .calls
        .borrow()
        .iter()
        .find(|command| matches!(command, FrontendCommand::SessionNew { .. }))
    {
        Some(FrontendCommand::SessionNew { title, .. }) => {
            assert_eq!(title, "首行标题", "标题取输入首行");
        }
        other => panic!("晋升命令应为 SessionNew：{other:?}"),
    }
    let _ = update(&mut state, Message::OpenDraft);
    let _ = update(&mut state, Message::CloseDraft);
    assert!(!state.draft_active, "关闭草稿不删除会话");
}

/// T442／G2-03：通知路由抑制焦点会话、队列有界（丢最旧）。
#[test]
fn notices_are_bounded_and_suppress_focused_session() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    state.view = ViewId::Chat;
    state.route_notice("S-1", "turn_finished");
    assert!(state.notices.is_empty(), "焦点会话不重复提示");
    state.route_notice("S-2", "turn_finished");
    assert_eq!(state.notices.len(), 1, "非焦点会话进队列");
    state.view = ViewId::Sessions;
    state.route_notice("S-1", "turn_finished");
    assert_eq!(state.notices.len(), 2, "离开对话视图后即路由");
    for index in 0..20 {
        state.route_notice(&format!("S-x{index}"), "turn_finished");
    }
    assert_eq!(state.notices.len(), NOTICE_QUEUE_CAP, "队列有界");
    assert_eq!(
        state.notices.back().map(|item| item.0.as_str()),
        Some("S-x19"),
        "丢最旧、保留最新"
    );
}

/// T443／FR-814：窗格增删、焦点轮转与布局持久化；关闭窗格不发会话停止命令。
#[test]
fn panes_split_focus_and_close_without_stopping_sessions() {
    use std::cell::RefCell;
    struct LayoutExecutor {
        calls: Rc<RefCell<Vec<FrontendCommand>>>,
    }
    impl CommandExecutor for LayoutExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            self.calls.borrow_mut().push(command.clone());
            match command {
                FrontendCommand::LayoutLoad => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                FrontendCommand::LayoutSave { .. } => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                FrontendCommand::DraftLoad { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                FrontendCommand::DraftSave { session_id, .. }
                | FrontendCommand::DraftClear { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
            }
        }
    }
    let calls = Rc::new(RefCell::new(Vec::new()));
    let executor: Rc<dyn CommandExecutor> = Rc::new(LayoutExecutor {
        calls: Rc::clone(&calls),
    });
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );
    let _ = update(&mut state, Message::SelectSession(0));
    let _ = update(&mut state, Message::PaneCount(3));
    assert_eq!(state.pane_count, 3, "窗格数须按请求设置");
    assert_eq!(
        state.pane_sessions[0].as_deref(),
        Some("S-1"),
        "首窗格保留会话"
    );
    let total: f32 = state.pane_widths.iter().take(3).sum();
    assert!((total - 1.0).abs() < 0.01, "宽度须归一化：{total}");

    // 焦点轮转到空窗格：不借用其他窗格的会话。
    let _ = update(&mut state, Message::FocusNextPane);
    assert_eq!(state.pane_focus, 1);
    assert!(state.selected.is_none(), "空窗格无会话");
    let _ = update(&mut state, Message::PaneFocus(0));
    assert_eq!(state.selected, Some(0), "回到首窗格即恢复会话");

    // 关闭窗格只移除视图槽位；至少保留一个。
    let _ = update(&mut state, Message::PaneClose(2));
    assert_eq!(state.pane_count, 2);
    let _ = update(&mut state, Message::PaneClose(1));
    assert_eq!(state.pane_count, 1);
    let _ = update(&mut state, Message::PaneClose(0));
    assert_eq!(state.pane_count, 1, "最后一个窗格不可关闭");
    assert!(
        calls
            .borrow()
            .iter()
            .all(|command| !matches!(command, FrontendCommand::TaskAbort { .. })),
        "关闭窗格不得发会话停止命令"
    );
    assert!(
        calls
            .borrow()
            .iter()
            .any(|command| matches!(command, FrontendCommand::LayoutSave { .. })),
        "窗格变化须持久化布局"
    );
}

/// T443／FR-814：窗格内切换会话——只改目标窗格绑定，不移动焦点；越界与未知会话显式忽略。
#[test]
fn pane_session_selector_switches_without_moving_focus() {
    use std::cell::RefCell;
    struct TwoSessionSource;
    impl ViewSource for TwoSessionSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            let mut snapshot = ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                let row = |id: &str, title: &str| ViewSessionRow {
                    id: id.to_string(),
                    title: title.to_string(),
                    stage: "specify".to_string(),
                    status: "active".to_string(),
                    archived: false,
                    created_at_ms: 1,
                    last_active_at_ms: 1,
                    pinned: false,
                    unread: 0,
                    tasks_total: 0,
                    tasks_active: 0,
                };
                snapshot.sessions = vec![row("S-1", "一号会话"), row("S-2", "二号会话")];
            }
            snapshot
        }
    }
    struct RecordingExecutor {
        calls: Rc<RefCell<Vec<FrontendCommand>>>,
    }
    impl CommandExecutor for RecordingExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            self.calls.borrow_mut().push(command.clone());
            match command {
                FrontendCommand::LayoutLoad | FrontendCommand::LayoutSave { .. } => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                FrontendCommand::DraftLoad { session_id }
                | FrontendCommand::DraftSave { session_id, .. }
                | FrontendCommand::DraftClear { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
            }
        }
    }
    let calls = Rc::new(RefCell::new(Vec::new()));
    let executor: Rc<dyn CommandExecutor> = Rc::new(RecordingExecutor {
        calls: Rc::clone(&calls),
    });
    let source: Rc<dyn ViewSource> = Rc::new(TwoSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );
    let _ = update(&mut state, Message::SelectSession(0));
    let _ = update(&mut state, Message::PaneCount(2));
    assert_eq!(state.pane_count, 2);
    assert_eq!(state.pane_sessions[1].as_deref(), Some("S-2"));

    // 非焦点窗格切到 S-1：焦点与主选区都不动，绑定与持久化更新。
    let saves_before = calls
        .borrow()
        .iter()
        .filter(|command| matches!(command, FrontendCommand::LayoutSave { .. }))
        .count();
    let _ = update(&mut state, Message::PaneSelect(1, Some("S-1".into())));
    assert_eq!(state.pane_focus, 0, "窗格内切换不得移动焦点");
    assert_eq!(state.selected, Some(0), "主选区保持焦点窗格会话");
    assert_eq!(state.pane_sessions[1].as_deref(), Some("S-1"));
    let saves_after = calls
        .borrow()
        .iter()
        .filter(|command| matches!(command, FrontendCommand::LayoutSave { .. }))
        .count();
    assert!(saves_after > saves_before, "切换后须持久化布局");

    // 越界窗格号与未知会话标识显式忽略。
    let before = state.pane_sessions.clone();
    let _ = update(&mut state, Message::PaneSelect(9, Some("S-1".into())));
    let _ = update(&mut state, Message::PaneSelect(1, Some("S-404".into())));
    assert_eq!(state.pane_sessions, before, "非法选择不得改绑定");
    assert_eq!(state.pane_focus, 0);
}

/// T443／FR-814：持久化布局在启动时恢复（已知会话才恢复，焦点唯一）。
#[test]
fn persisted_layout_restores_on_startup() {
    struct StoredLayoutExecutor;
    impl CommandExecutor for StoredLayoutExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            match command {
                FrontendCommand::LayoutLoad => Ok(whcode_app::commands::CommandOutcome::Layout(
                    Some(whcode_app::GuiLayout {
                        pane_count: 2,
                        focus: 1,
                        sessions: vec![Some("S-1".to_string()), None],
                        widths: vec![0.5, 0.5],
                    }),
                )),
                FrontendCommand::LayoutSave { .. } => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                FrontendCommand::DraftLoad { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                FrontendCommand::DraftSave { session_id, .. }
                | FrontendCommand::DraftClear { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
            }
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(Rc::new(StoredLayoutExecutor)),
        None,
    );
    assert_eq!(state.pane_count, 2, "启动恢复窗格数");
    assert_eq!(state.pane_focus, 1, "启动恢复焦点");
    assert_eq!(state.pane_sessions[0].as_deref(), Some("S-1"));
    assert_eq!(state.pane_widths[0], 0.5);
}

/// T442／FR-813：置顶会话在侧栏排序中优先（归档仍排最后）。
#[test]
fn pinned_sessions_sort_first_in_sidebar() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let row = |id: &str, pinned: bool, archived: bool, stamp: i64| ViewSessionRow {
        id: id.to_string(),
        title: id.to_string(),
        stage: "plan".to_string(),
        status: "active".to_string(),
        archived,
        created_at_ms: stamp,
        last_active_at_ms: stamp,
        pinned,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
    };
    state.all_sessions = vec![
        row("S-new", false, false, 30),
        row("S-old", false, false, 10),
        row("S-pin", true, false, 5),
        row("S-arc", true, true, 40),
    ];
    state.session_show_archived = true;
    state.session_sort = SessionSort::LastActive;
    state.apply_session_view();
    assert_eq!(
        state.session_ids,
        vec!["S-pin", "S-new", "S-old", "S-arc"],
        "置顶优先、归档最后"
    );
    assert!(state.sidebar_sessions[0].pinned);
    // 分区口径（T442／G2-06）：置顶／活跃／归档三段，与 Web `SessionGroup` 同源。
    assert_eq!(
        sidebar_group(&state.sidebar_sessions[0]),
        SidebarGroup::Pinned
    );
    assert_eq!(
        sidebar_group(&state.sidebar_sessions[1]),
        SidebarGroup::Active
    );
    assert_eq!(
        sidebar_group(&state.sidebar_sessions[3]),
        SidebarGroup::Archived
    );
}

/// T199：窗口标题与网络层同源词条（应用名 + 视图序号），状态栏含主题名。
#[test]
fn title_and_status_bar_use_shared_text_layer() {
    let state = empty_state();
    assert!(
        state.title().contains("旺皇大模型执行框架"),
        "标题须含应用名：{}",
        state.title()
    );
    assert!(
        state.title().contains(&format!("对话 (6/{VIEW_COUNT})")),
        "标题须含视图序号：{}",
        state.title()
    );
    assert_eq!(
        state.session_label(),
        "未选择会话",
        "未选择时必须有显式占位"
    );
    assert!(
        state.footer().contains("eink-day"),
        "状态栏须显示主题名：{}",
        state.footer()
    );
    assert!(
        state.footer().contains("Tab"),
        "状态栏须给出视图切换的可操作提示：{}",
        state.footer()
    );
}

/// z.E.023／FR-816：对话底栏追加上下文窗口徽标；其他视图不追加。
#[test]
fn footer_appends_context_badge_in_chat_view() {
    let mut state = empty_state();
    state.context_badge = "上下文 300/4096 token".to_string();
    assert!(
        state.footer().contains("上下文 300/4096 token"),
        "对话底栏须含上下文徽标：{}",
        state.footer()
    );
    state.view = ViewId::Sessions;
    assert!(
        !state.footer().contains("上下文 300/4096 token"),
        "非对话视图底栏不得含上下文徽标"
    );
}

/// T199：侧栏选中态只用主题两色（反显），不引入灰色、边框或阴影。
#[test]
fn sidebar_selection_inverts_theme_colors_only() {
    for theme in [
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
        GuiTheme::AmoledNight,
        GuiTheme::TerminalGreen,
    ] {
        let (background, foreground) = theme.colors();
        let selected = sidebar_style(theme, true, button::Status::Active);
        assert_eq!(selected.background, Some(Background::Color(foreground)));
        assert_eq!(selected.text_color, background);
        let normal = sidebar_style(theme, false, button::Status::Active);
        assert_eq!(normal.background, Some(Background::Color(background)));
        assert_eq!(normal.text_color, foreground);
        assert_eq!(normal.border, Border::default(), "侧栏不得加边框");
        assert_eq!(normal.shadow, Shadow::default(), "侧栏不得加阴影");
    }
}

/// ADR-102：whcode 系控件三档强调必须有可见差异（主操作填充、次操作描边、
/// 弱操作透明），否则“哪里可点”又退回靠记忆键位。
#[test]
fn control_emphasis_levels_are_visually_distinct() {
    let theme = GuiTheme::WhcodeNight;
    let tokens = whcode_domain::theme_tokens::WHCODE_NIGHT;
    let ui = tokens.ui;
    let primary = control_button_style(theme, Emphasis::Primary, button::Status::Active);
    let secondary = control_button_style(theme, Emphasis::Secondary, button::Status::Active);
    let ghost = control_button_style(theme, Emphasis::Ghost, button::Status::Active);
    assert_eq!(
        primary.background,
        Some(Background::Color(token_color_any(ui.primary))),
        "主操作必须有填充"
    );
    assert_eq!(primary.text_color, token_color_any(ui.primary_foreground));
    assert_eq!(
        secondary.background,
        Some(Background::Color(token_color_any(tokens.ui.secondary)))
    );
    assert!(secondary.border.width > 0.0, "次操作必须有描边");
    assert_eq!(
        ghost.background,
        Some(Background::Color(Color::TRANSPARENT))
    );
    assert_eq!(ghost.border.width, 0.0, "弱操作默认无边框");
}

/// ADR-102：聚焦态边框换 `primary`，聚焦位置可辨。
///
/// 实测口径：whcode `zai-dark` 的 `--color-input` 与 `--color-input-focused` 同值
/// （#2b2b2b），聚焦差异只由边框承担——断言按真实 token 写，不假设底色必然变化。
#[test]
fn field_style_marks_focus() {
    let theme = GuiTheme::WhcodeNight;
    let tokens = whcode_domain::theme_tokens::WHCODE_NIGHT;
    let active = field_style(theme, text_input::Status::Active);
    let focused = field_style(theme, text_input::Status::Focused { is_hovered: false });
    assert_eq!(active.border.color, token_color_any(tokens.border));
    assert_eq!(focused.border.color, token_color_any(tokens.ui.primary));
    assert_ne!(
        active.border.color, focused.border.color,
        "聚焦边框必须与默认边框不同，否则焦点不可见"
    );
    assert!(
        focused.border.width > 0.0,
        "聚焦边框必须有宽度，否则颜色差异不可见"
    );
}

/// ADR-041 守住：四套铁律主题仍只用主题两色，不引入第三色值。
#[test]
fn iron_themes_keep_two_color_discipline() {
    for theme in [
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
        GuiTheme::AmoledNight,
        GuiTheme::TerminalGreen,
    ] {
        let (_, foreground) = theme.colors();
        let style = control_button_style(theme, Emphasis::Secondary, button::Status::Active);
        assert_eq!(
            style.border.color, foreground,
            "边框必须是前景色，不得引入第三色值"
        );
        let card = card_style(theme);
        assert_eq!(card.border.color, foreground);
        assert_eq!(card.shadow, Shadow::default(), "铁律主题不得加阴影");
    }
}

/// Phase 2 测试桩：记录调用的 LLM 执行器（不触库）。
struct StubLlm {
    fail: bool,
    /// 收到的 run_with_progress 请求 ID（取消确定性断言用，ADR-087 修订）。
    sent_requests: std::sync::Mutex<Vec<String>>,
    /// cancel 收到的请求 ID。
    cancels: std::sync::Mutex<Vec<String>>,
    /// 每次 run_with_progress 的 tool_search 开关快照（z.B.012 断言用）。
    tool_searches: std::sync::Mutex<Vec<bool>>,
}
impl GuiLlmExecutor for StubLlm {
    fn run_with_progress(
        &self,
        _session_id: &str,
        _provider: &str,
        _model: Option<&str>,
        _thinking_level: Option<&str>,
        _prompt: &str,
        request_id: &str,
        _attachments: &[whcode_app::attachments::AttachmentSpec],
        controls: &whcode_app::turn::TurnControls,
        progress: whcode_app::turn::TurnProgress<'_>,
        observer: Option<whcode_app::turn::TurnObserver<'_>>,
        _approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
    ) -> Result<String, WhError> {
        self.sent_requests
            .lock_or_recover()
            .push(request_id.to_string());
        self.tool_searches
            .lock_or_recover()
            .push(controls.tool_search);
        if let Some(observer) = observer {
            observer(whcode_app::turn::TurnSignal::ToolStarted {
                tool_call_id: "call-1".to_string(),
                tool_name: "read_file".to_string(),
                exec_id: "TX-1-0-0".to_string(),
                iteration: 0,
            });
            observer(whcode_app::turn::TurnSignal::ToolFinished {
                tool_call_id: "call-1".to_string(),
                exec_id: "TX-1-0-0".to_string(),
                state: "completed".to_string(),
                side_effect: Some("read_only".to_string()),
                output_value: Some("读到 3 行".to_string()),
                output_text: None,
                error_code: None,
                duration_ms: 7,
            });
        }
        progress(1, "你");
        progress(2, "好");
        if self.fail {
            return Err(WhError::invalid_state("stub 失败"));
        }
        Ok("provider=stub chunks=2 completed=true request_id=R-1".to_string())
    }

    fn cancel(&self, request_id: &str) -> Result<String, WhError> {
        self.cancels.lock_or_recover().push(request_id.to_string());
        Ok("cancelled".to_string())
    }

    fn compact(&self, _session_id: &str, _provider: &str) -> Result<String, WhError> {
        Ok("已压缩：structural_fold（折叠 1 条）".to_string())
    }

    fn side_session(&self, _parent_session_id: &str, _objective: &str) -> Result<String, WhError> {
        Ok("S-SIDE-1".to_string())
    }

    fn profiles(&self) -> Vec<String> {
        vec!["stub".to_string()]
    }
}

fn interactive_state_with(llm: std::sync::Arc<StubLlm>) -> State {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, Some(llm));
    // 预置选中会话（对话提交的前置；目录来自数据源快照）。
    state.selected = Some(0);
    state.chat_input = "提示词".to_string();
    state
}

fn interactive_state(fail: bool) -> State {
    interactive_state_with(std::sync::Arc::new(StubLlm {
        fail,
        sent_requests: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        tool_searches: std::sync::Mutex::new(Vec::new()),
    }))
}

/// ADR-087 修订（Check 477）：取消使用提交前预生成的 request_id（不再反解析
/// 完成摘要），提交即存 active_request_id，完成后复位。
#[test]
fn chat_cancel_uses_pregenerated_request_id() {
    let stub = std::sync::Arc::new(StubLlm {
        fail: false,
        sent_requests: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        tool_searches: std::sync::Mutex::new(Vec::new()),
    });
    let mut state = interactive_state_with(std::sync::Arc::clone(&stub));
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(state.turn_running, "提交后必须进入运行态");
    let request_id = state
        .active_request_id
        .clone()
        .expect("提交必须预生成 request_id");
    assert!(
        request_id.starts_with("llm-"),
        "预生成 ID 格式：{request_id}"
    );
    // 执行器登记发生在后台线程——有界轮询等待登记完成再断言（主线程先断言
    // 会与线程启动竞态，并经毒丸放大为工作线程 panic）。
    let mut delivered = false;
    for _ in 0..100 {
        let sent = stub.sent_requests.lock_or_recover();
        if !sent.is_empty() {
            delivered = true;
            break;
        }
        drop(sent);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(delivered, "执行器未在时限内收到请求");
    let sent = stub.sent_requests.lock_or_recover();
    assert_eq!(
        sent.as_slice(),
        [request_id.as_str()],
        "执行器必须收到同一预生成 ID"
    );
    drop(sent);
    let _ = update(&mut state, Message::ChatCancel);
    let cancels = stub.cancels.lock_or_recover();
    assert_eq!(cancels.len(), 1, "取消恰好一次到达执行器");
    assert_eq!(cancels[0], request_id, "取消必须携带预生成 ID");
    drop(cancels);
    // 完成后复位（Task 不在单测中执行，手动派发 ChatDone）。
    let _ = update(
        &mut state,
        Message::ChatDone(Ok("provider=stub completed=true request_id=R-1".to_string())),
    );
    assert!(!state.turn_running, "完成后解除运行态");
    assert!(state.active_request_id.is_none(), "完成后必须复位请求 ID");
}

/// z.B.012／FR-810：工具搜索缺省关；composer 切换后提交把快照透传给执行器。
#[test]
fn chat_tool_search_toggle_is_snapshotted_into_turn() {
    let stub = std::sync::Arc::new(StubLlm {
        fail: false,
        sent_requests: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        tool_searches: std::sync::Mutex::new(Vec::new()),
    });
    let mut state = interactive_state_with(std::sync::Arc::clone(&stub));
    assert!(!state.tool_search, "缺省必须关");
    let _ = update(&mut state, Message::ToolSearchToggle);
    assert!(state.tool_search, "切换必须开启");
    let _ = update(&mut state, Message::ChatSubmit);
    // 执行器登记发生在后台线程——有界轮询等待快照到达。
    let mut seen = Vec::new();
    for _ in 0..100 {
        seen = stub.tool_searches.lock_or_recover().clone();
        if !seen.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(seen, vec![true], "执行器必须收到开启快照");
}

/// z.A.001／FR-810：`/compact` 与 `/side` 由 composer 分派到后台线程；完成消息
/// 更新状态行，副会话 ID 不在目录时显式提示（不伪造切换成功）。
#[test]
fn chat_slash_compact_and_side_are_dispatched() {
    let stub = std::sync::Arc::new(StubLlm {
        fail: false,
        sent_requests: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        tool_searches: std::sync::Mutex::new(Vec::new()),
    });
    let mut state = interactive_state_with(stub);
    state.chat_input = "/compact".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(
        state.chat_last.as_deref(),
        Some("压缩中…"),
        "提交后应立即提示压缩中"
    );
    let _ = update(
        &mut state,
        Message::CompactDone(Ok("已压缩：structural_fold（折叠 1 条）".to_string())),
    );
    assert!(
        state.chat_last.as_deref().unwrap_or("").contains("已压缩"),
        "压缩结果必须可见：{:?}",
        state.chat_last
    );

    state.chat_input = "/side 看看这段代码".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(
        state.chat_last.as_deref(),
        Some("创建副会话中…"),
        "提交后应立即提示创建副会话"
    );
    let _ = update(
        &mut state,
        Message::SideSessionDone(Ok("S-SIDE-1".to_string())),
    );
    assert!(
        state
            .chat_last
            .as_deref()
            .unwrap_or("")
            .contains("S-SIDE-1"),
        "副会话结果必须可见（目录无此会话时显式提示）：{:?}",
        state.chat_last
    );
}

/// T469／FR-839：模型级选择与思考档位——目录来自执行器；换模型时未声明档位
/// 失效留空；提交把模型与档位透传给执行器；换剖面清空旧选择。
#[test]
fn chat_model_and_thinking_selection_flow() {
    use std::sync::Mutex;

    struct CatalogueLlm {
        catalogue: Vec<whcode_app::llm::ProfileCatalogue>,
        captured: Mutex<Vec<(Option<String>, Option<String>)>>,
    }
    impl GuiLlmExecutor for CatalogueLlm {
        fn run_with_progress(
            &self,
            _session_id: &str,
            _provider: &str,
            model: Option<&str>,
            thinking_level: Option<&str>,
            _prompt: &str,
            _request_id: &str,
            _attachments: &[whcode_app::attachments::AttachmentSpec],
            _controls: &whcode_app::turn::TurnControls,
            _progress: whcode_app::turn::TurnProgress<'_>,
            _observer: Option<whcode_app::turn::TurnObserver<'_>>,
            _approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
        ) -> Result<String, WhError> {
            self.captured.lock_or_recover().push((
                model.map(str::to_string),
                thinking_level.map(str::to_string),
            ));
            Ok("provider=stub completed=true".to_string())
        }
        fn cancel(&self, _request_id: &str) -> Result<String, WhError> {
            Ok(String::new())
        }

        fn compact(&self, _session_id: &str, _provider: &str) -> Result<String, WhError> {
            Ok("已压缩：structural_fold（折叠 1 条）".to_string())
        }

        fn side_session(
            &self,
            _parent_session_id: &str,
            _objective: &str,
        ) -> Result<String, WhError> {
            Ok("S-SIDE-2".to_string())
        }

        fn profiles(&self) -> Vec<String> {
            self.catalogue
                .iter()
                .map(|profile| profile.name.clone())
                .collect()
        }
        fn model_catalogue(&self) -> Result<Vec<whcode_app::llm::ProfileCatalogue>, WhError> {
            Ok(self.catalogue.clone())
        }
    }

    let level = |value: &str| whcode_app::llm::ThoughtLevel {
        value: value.to_string(),
        label: String::new(),
    };
    let model =
        |id: &str, levels: Vec<whcode_app::llm::ThoughtLevel>| whcode_app::llm::ModelOption {
            id: id.to_string(),
            label: id.to_string(),
            capabilities: Vec::new(),
            thought_level_default: levels.first().map(|level| level.value.clone()),
            thought_levels: levels,
        };
    let llm = std::sync::Arc::new(CatalogueLlm {
        catalogue: vec![
            whcode_app::llm::ProfileCatalogue {
                name: "zai".to_string(),
                protocol: "openai".to_string(),
                default_model: "GLM-5.4".to_string(),
                models: vec![
                    model("GLM-5.4", vec![level("low"), level("high")]),
                    model("GLM-5.3", vec![level("low")]),
                ],
            },
            whcode_app::llm::ProfileCatalogue {
                name: "other".to_string(),
                protocol: "openai".to_string(),
                default_model: "plain".to_string(),
                models: vec![model("plain", Vec::new())],
            },
        ],
        captured: Mutex::new(Vec::new()),
    });
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        Some(llm.clone()),
    );
    state.selected = Some(0);
    state.chat_input = "提示词".to_string();
    // 目录在装配时读入；默认模型声明 low／high 两档。
    assert_eq!(state.chat_provider, "zai");
    assert_eq!(state.effective_chat_model().as_deref(), Some("GLM-5.4"));
    assert_eq!(
        state
            .current_thought_levels()
            .iter()
            .map(|level| level.value.as_str())
            .collect::<Vec<_>>(),
        ["low", "high"]
    );

    // 选档后切到只声明 low 的模型：high 失效留空（不补默认）。
    let _ = update(
        &mut state,
        Message::ChatThinkingChanged(Some("high".to_string())),
    );
    let _ = update(&mut state, Message::ChatModelChanged("GLM-5.3".to_string()));
    assert_eq!(state.chat_thinking, None, "新模型未声明 high，失效留空");
    // 选新模型声明内的档位后提交：模型与档位透传执行器。
    let _ = update(
        &mut state,
        Message::ChatThinkingChanged(Some("low".to_string())),
    );
    let _ = update(&mut state, Message::ChatSubmit);
    let mut captured = None;
    for _ in 0..100 {
        let guard = llm.captured.lock_or_recover();
        if let Some(item) = guard.first() {
            captured = Some(item.clone());
            break;
        }
        drop(guard);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        captured,
        Some((Some("GLM-5.3".to_string()), Some("low".to_string()))),
        "提交必须携带会话级模型与档位"
    );
    // 单测不执行 Task：手动派发 ChatDone 解除运行态（运行期其余消息被冻结门挡住）。
    let _ = update(
        &mut state,
        Message::ChatDone(Ok("provider=stub completed=true".to_string())),
    );

    // 换剖面：模型与档位选择作废，目录重读（新剖面无档位声明）。
    let _ = update(
        &mut state,
        Message::ChatProviderChanged("other".to_string()),
    );
    assert_eq!(state.chat_model, None, "换剖面清空模型选择");
    assert_eq!(state.chat_thinking, None, "换剖面清空档位选择");
    assert_eq!(state.effective_chat_model().as_deref(), Some("plain"));
    assert!(state.current_thought_levels().is_empty());
}

/// Phase 2：ChatDone 正确解除 turn_running 并落结果（成功路径）。
#[test]
fn chat_done_clears_running_and_records_summary() {
    let mut state = interactive_state(false);
    state.turn_running = true;
    let _ = update(
        &mut state,
        Message::ChatDone(Ok("provider=stub chunks=2 completed=true".to_string())),
    );
    assert!(!state.turn_running, "完成后必须解除运行态");
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("provider=stub")),
        "完成后必须呈现摘要：{:?}",
        state.chat_last
    );
}

/// Phase 2：ChatDone 错误路径同样解除运行态（不把失败伪装成成功）。
#[test]
fn chat_done_error_clears_running_and_records_error() {
    let mut state = interactive_state(true);
    state.turn_running = true;
    let _ = update(
        &mut state,
        Message::ChatDone(Err(WhError::invalid_state("失败"))),
    );
    assert!(!state.turn_running, "失败后必须解除运行态");
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("失败")),
        "失败必须可见：{:?}",
        state.chat_last
    );
}

/// T393（llm.models）：ShowModels 经执行器拉取摘要；未接线执行器显式 not_supported。
#[test]
fn show_models_records_summary_or_explicit_unsupported() {
    // interactive_state 注入 StubLlm（未实现 model_summary → 默认 not_supported）。
    let mut state = interactive_state(false);
    let _ = update(&mut state, Message::ShowModels);
    assert!(
        state
            .model_status
            .as_deref()
            .is_some_and(|text| text.contains("not_supported")),
        "未接线的执行器必须显式 not_supported：{:?}",
        state.model_status
    );
    // 无执行器：同样显式不可用（不伪造目录）。
    let mut state = interactive_state(false);
    state.llm = None;
    let _ = update(&mut state, Message::ShowModels);
    assert!(
        state
            .model_status
            .as_deref()
            .is_some_and(|text| text.contains("not_supported")),
        "无执行器必须显式 not_supported：{:?}",
        state.model_status
    );
}

/// FR-741：进度增量逐块累积到流式缓冲；完成后清空（正文落 chat_last）。
#[test]
fn chat_progress_appends_streaming_and_done_clears_it() {
    let mut state = interactive_state(false);
    state.turn_running = true;
    let _ = update(&mut state, Message::ChatProgress(1, "你".to_string()));
    let _ = update(&mut state, Message::ChatProgress(2, "好".to_string()));
    assert_eq!(state.chat_progress, 2);
    assert_eq!(state.chat_streaming, "你好");
    let _ = update(
        &mut state,
        Message::ChatDone(Ok("provider=stub chunks=2".to_string())),
    );
    assert!(state.chat_streaming.is_empty(), "完成后缓冲必须清空");
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("provider=stub")),
    );
}

/// FR-741 有界性：流式缓冲超限截断且截断点落在字符边界（不得 panic）。
#[test]
fn streaming_buffer_is_bounded_on_char_boundary() {
    let mut buffer = String::new();
    let cjk_chunk = "你好世界".repeat(64);
    for _ in 0..((CHAT_STREAMING_CAP_BYTES / cjk_chunk.len()) + 8) {
        append_streaming(&mut buffer, &cjk_chunk);
    }
    assert!(
        buffer.len() <= CHAT_STREAMING_CAP_BYTES,
        "缓冲必须有界：{}",
        buffer.len()
    );
    assert!(buffer.is_char_boundary(buffer.len()));
}

/// FR-741 markdown 最小集投影：标题／无序列表／代码围栏／行内码；其余按普通文本。
#[test]
fn md_project_covers_minimal_markdown() {
    let plain = |mono: bool, text: &str| MdSeg {
        mono,
        text: text.to_string(),
        link: None,
    };
    let text = "# 标题\n\n- 项目 `code` 一\n* 项目二\n```rust\nlet a = 1;\n```\n普通 `行内` 文本";
    let lines = md_project(text);
    assert_eq!(lines.len(), 6, "空行产出空 Text 行：{lines:?}");
    assert_eq!(lines[0].kind, MdLineKind::Heading);
    assert_eq!(lines[0].segs, vec![plain(false, "标题")]);
    assert_eq!(lines[1].kind, MdLineKind::Text);
    assert_eq!(lines[2].kind, MdLineKind::Bullet);
    assert_eq!(
        lines[2].segs,
        vec![
            plain(false, "项目 "),
            plain(true, "code"),
            plain(false, " 一")
        ]
    );
    assert_eq!(lines[3].kind, MdLineKind::Bullet);
    assert_eq!(lines[4].kind, MdLineKind::Code);
    assert_eq!(lines[4].segs, vec![plain(true, "let a = 1;")]);
    assert_eq!(lines[5].kind, MdLineKind::Text);
}

/// FR-741 有界渲染：超过 CHAT_RENDER_MAX_LINES 行时以“…”行标注。
#[test]
fn md_elements_caps_rendered_lines() {
    let text = "- 项\n".repeat(CHAT_RENDER_MAX_LINES + 25);
    let elements = md_elements(text.as_str());
    assert_eq!(
        elements.len(),
        CHAT_RENDER_MAX_LINES + 1,
        "渲染行必须封顶并以省略行标注"
    );
}

/// z.M.074／FR-814：工作区根未注入时“在文件资源管理器中打开工作区”显式反馈。
#[test]
fn open_workspace_folder_without_root_reports_unavailable() {
    let mut state = empty_state();
    assert!(state.workspace_root.is_none());
    let _ = update(&mut state, Message::OpenWorkspaceFolder);
    assert!(
        state.op_feedback.is_some(),
        "未注入工作区根必须显式反馈，不静默"
    );
}

/// z.J.045：设置页扩展能力只读快照——有技能时列出技能名；未注入工作区根显式留状态。
#[test]
fn capability_snapshot_refreshes_in_settings() {
    let mut state = empty_state();
    assert!(state.capabilities.is_none(), "初始未查询");
    // 未注入工作区根：显式状态，不伪造空清单。
    let _ = update(&mut state, Message::CapabilitiesRefresh);
    assert!(state.capabilities.is_none());
    assert!(state.capabilities_status.is_some(), "缺工作区根须显式说明");
    // 注入含技能的工作区：快照含该技能（只读扫描，不加载不执行）。
    let root = std::env::temp_dir().join(format!("whcode-gui-caps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let skill_dir = root.join(".whcode/skills/read-guide");
    std::fs::create_dir_all(&skill_dir).expect("建技能目录");
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: read-guide\ndescription: 读取文件的指南\n---\n正文\n",
    )
    .expect("写 SKILL.md");
    state.workspace_root = Some(root.clone());
    let _ = update(&mut state, Message::CapabilitiesRefresh);
    let snapshot = state.capabilities.as_ref().expect("快照必须存在");
    assert_eq!(snapshot.skills.len(), 1, "应扫描到 1 个技能");
    assert_eq!(snapshot.skills[0].name, "read-guide");
    assert!(state.capabilities_status.is_none(), "成功时不留错误状态");
    // 设置面板渲染不 panic（含能力节）。
    state.panels_open = true;
    let _ = panels_panel(&state);
    let _ = std::fs::remove_dir_all(&root);
}

/// FR-741：对话历史经数据源读入缓存（进入对话视图即刷新；数据形状为
/// `(role, content)` 时间正序）。
#[test]
fn chat_history_loads_from_source_on_view_enter() {
    struct HistorySource;
    impl whcode_app::view_source::ViewSource for HistorySource {
        fn snapshot(
            &self,
            view: ViewId,
            _session: Option<&str>,
        ) -> whcode_app::view_source::ViewSnapshot {
            let mut snapshot = whcode_app::view_source::ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                snapshot.sessions = vec![ViewSessionRow {
                    id: "S-1".to_string(),
                    title: "历史测试".to_string(),
                    stage: "specify".to_string(),
                    status: "active".to_string(),
                    archived: false,
                    created_at_ms: 1,
                    last_active_at_ms: 1,
                    pinned: false,
                    unread: 0,
                    tasks_total: 0,
                    tasks_active: 0,
                }];
            }
            snapshot
        }
        fn conversation_tail(&self, session_id: &str, max: usize) -> Vec<(String, String)> {
            assert_eq!(session_id, "S-1");
            assert!(max <= 100, "拉取数不得超过 app 层上限");
            vec![
                ("user".to_string(), "你好".to_string()),
                ("assistant".to_string(), "# 回答\n- 要点".to_string()),
            ]
        }
    }
    let source: std::rc::Rc<dyn whcode_app::view_source::ViewSource> =
        std::rc::Rc::new(HistorySource);
    let mut state = State::new(source, I18n::default(), GuiTheme::default(), None, None);
    state.selected = Some(0);
    let _ = update(&mut state, Message::SelectView(ViewId::Chat));
    assert_eq!(state.chat_history.len(), 2, "进入对话视图必须刷新历史缓存");
    assert_eq!(
        state.chat_history[0],
        ("user".to_string(), "你好".to_string())
    );
}

/// Phase 2：turn 运行中冻结交互（视图切换/刷新被忽略），进度可见。
#[test]
fn turn_running_freezes_interactions_and_shows_progress() {
    let mut state = interactive_state(false);
    state.turn_running = true;
    state.chat_progress = 7;
    let _ = update(&mut state, Message::SelectView(ViewId::Tasks));
    let _ = update(&mut state, Message::Refresh);
    let _ = update(&mut state, Message::ChatProgress(9, String::new()));
    assert_eq!(state.view, ViewId::Chat, "运行中不得切换视图");
    assert_eq!(state.chat_progress, 9, "进度必须更新");
    assert!(state.turn_running, "进度不得解除运行态");
}

/// z.A.002／FR-808（ADR-100）：运行中提交普通提示投喂进有界队列，不新起 turn；
/// 满队列背压拒绝且不丢已有、不清空输入。
#[test]
fn chat_submit_during_turn_steers_into_bounded_queue() {
    let mut state = interactive_state(false);
    state.turn_running = true;
    let handle = whcode_app::turn::SteerHandle::new();
    state.steer = Some(handle.clone());

    state.chat_input = "纠偏一".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(state.chat_input.is_empty(), "投喂成功才清空输入");
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("已投喂")),
        "运行中提交必须入队：{:?}",
        state.chat_last
    );
    assert_eq!(handle.len(), 1, "队列必须收到一条");

    while handle.len() < whcode_app::turn::STEER_QUEUE_CAPACITY {
        state.chat_input = "填充".to_string();
        let _ = update(&mut state, Message::ChatSubmit);
    }
    state.chat_input = "溢出".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("投喂被拒绝")),
        "满队列必须背压：{:?}",
        state.chat_last
    );
    assert_eq!(
        handle.len(),
        whcode_app::turn::STEER_QUEUE_CAPACITY,
        "背压不得丢已有条目"
    );
    assert_eq!(state.chat_input, "溢出", "背压不得清空输入");
}

/// Phase 2：ChatSubmit 设运行态；无执行器/无会话/空提示词显式提示且不进入运行态。
#[test]
fn chat_submit_guards_are_explicit() {
    let mut state = interactive_state(false);
    state.llm = None;
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("not_supported")),
        "无执行器必须显式提示：{:?}",
        state.chat_last
    );

    let mut state = interactive_state(false);
    state.chat_input = "  ".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("为空")),
        "空提示词必须显式提示：{:?}",
        state.chat_last
    );

    let mut state = interactive_state(false);
    state.selected = None;
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("未选择会话")),
        "无会话必须显式提示：{:?}",
        state.chat_last
    );
}

/// T462／FR-832：批次收起边界——提交即清空工具卡，历史活动不混入当前批次计数。
#[test]
fn turn_submit_clears_tool_cards_batch_boundary() {
    let mut state = interactive_state(false);
    state.tool_cards = vec![
        tool_card("shell", None, None),
        tool_card("read_file", Some("completed"), None),
    ];
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(state.turn_running, "提交后进入运行态");
    assert!(
        state.tool_cards.is_empty(),
        "提交即开启新批次：旧卡必须清空，活动胶囊只计新批"
    );
}

/// T256／FR-743：工具信号建卡与落终态；卡片数有界（旧卡先移除）。
#[test]
fn tool_signals_build_and_settle_bounded_cards() {
    let mut state = interactive_state(false);
    state.turn_running = true;
    let _ = update(
        &mut state,
        Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
            tool_call_id: "call-1".to_string(),
            tool_name: "read_file".to_string(),
            exec_id: "TX-1-0-0".to_string(),
            iteration: 0,
        }),
    );
    assert_eq!(state.tool_cards.len(), 1);
    assert_eq!(state.tool_cards[0].state, None, "Started 后为运行中");
    let _ = update(
        &mut state,
        Message::ToolSignal(whcode_app::turn::TurnSignal::ToolFinished {
            tool_call_id: "call-1".to_string(),
            exec_id: "TX-1-0-0".to_string(),
            state: "completed".to_string(),
            side_effect: Some("read_only".to_string()),
            output_value: Some("正文".to_string()),
            output_text: None,
            error_code: None,
            duration_ms: 42,
        }),
    );
    assert_eq!(state.tool_cards[0].state.as_deref(), Some("completed"));
    assert_eq!(state.tool_cards[0].duration_ms, Some(42));
    assert_eq!(state.tool_cards[0].output.as_deref(), Some("正文"));

    for index in 0..(MAX_TOOL_CARDS + 5) {
        let _ = update(
            &mut state,
            Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
                tool_call_id: format!("call-{index}"),
                tool_name: "shell".to_string(),
                exec_id: format!("TX-{index}"),
                iteration: 0,
            }),
        );
    }
    assert_eq!(
        state.tool_cards.len(),
        MAX_TOOL_CARDS,
        "卡片必须有界（旧卡先移除）"
    );
    assert_eq!(
        state
            .tool_cards
            .last()
            .map(|card| card.tool_call_id.as_str()),
        Some("call-24"),
        "最新卡在末尾"
    );
}

/// T446：工具卡输出是 unified diff 时按 diff 渲染（折叠、脱敏、可展开）；
/// 非 diff 输出保持纯文本；未知 id 不改状态。
#[test]
fn tool_card_renders_unified_diff_and_toggles_fold() {
    let diff_text =
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,3 @@\n 上下文\n-旧行\n+新行\n+新行2\n";
    let lines = tool_diff_lines(diff_text).expect("含文件头与块头应识别为 diff");
    assert!(lines.iter().any(|line| line.marker == '+'), "保留新增行");
    assert!(lines.iter().any(|line| line.marker == '-'), "保留删除行");
    assert!(
        tool_diff_lines("普通输出\n没有块头").is_none(),
        "非 diff 输出不得误判"
    );

    let mut state = interactive_state(false);
    // 工具信号只在 turn 运行期进入（既有用例同口径；非运行期消息被冻结）。
    state.turn_running = true;
    let _ = update(
        &mut state,
        Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
            tool_call_id: "call-1".to_string(),
            tool_name: "apply_patch".to_string(),
            exec_id: "TX-1".to_string(),
            iteration: 0,
        }),
    );
    let _ = update(
        &mut state,
        Message::ToolSignal(whcode_app::turn::TurnSignal::ToolFinished {
            tool_call_id: "call-1".to_string(),
            exec_id: "TX-1".to_string(),
            state: "completed".to_string(),
            side_effect: None,
            output_value: Some(diff_text.to_string()),
            output_text: None,
            error_code: None,
            duration_ms: 12,
        }),
    );
    assert!(!state.tool_cards[0].diff_expanded, "默认折叠");
    let _ = update(&mut state, Message::ToolDiffToggle("call-1".to_string()));
    assert!(state.tool_cards[0].diff_expanded);
    let _ = update(&mut state, Message::ToolDiffToggle("call-1".to_string()));
    assert!(!state.tool_cards[0].diff_expanded);
    let unknown = state.tool_cards[0].diff_expanded;
    let _ = update(&mut state, Message::ToolDiffToggle("nope".to_string()));
    assert_eq!(
        state.tool_cards[0].diff_expanded, unknown,
        "未知 id 不改状态"
    );
    // 渲染不 panic（折叠与展开两态）。
    let element = chat_panel(&state);
    drop(element);
    state.tool_cards[0].diff_expanded = true;
    let element = chat_panel(&state);
    drop(element);
}

/// T256／FR-745：四态决定经审批面回传等待中的 turn 线程；已结算后不残留对话框。
#[test]
fn approval_decision_reaches_waiting_turn_thread() {
    use whcode_app::approval::ApprovalAnswerer;

    let mut state = interactive_state(false);
    state.turn_running = true;
    let (tx, _rx) = mpsc::channel::<Message>(8);
    let approvals = std::sync::Arc::new(GuiApprovals {
        inner: whcode_app::approval::InteractiveApprovals::new(),
        tx,
    });
    state.approvals = Some(std::sync::Arc::clone(&approvals));
    let request = whcode_domain::approval::ApprovalRequest::new(
        "AR-GUI",
        "TX-1",
        "shell",
        "S-1",
        whcode_domain::approval::ApprovalRule::Ask,
        Some("测试请求".to_string()),
        1,
    )
    .expect("请求");
    let _ = update(&mut state, Message::ApprovalPending(request.clone()));
    assert!(state.approval.is_some(), "待审批必须可见");

    let waiter = {
        let approvals = std::sync::Arc::clone(&approvals);
        let request = request.clone();
        std::thread::spawn(move || approvals.inner.answer(&request, 5_000))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while approvals.pending().is_empty() {
        assert!(std::time::Instant::now() < deadline, "请求未登记");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = update(
        &mut state,
        Message::ApprovalDecide(whcode_domain::approval::ApprovalAnswer::ApproveTurn),
    );
    assert!(state.approval.is_none(), "决定后对话框必须关闭");
    assert_eq!(
        waiter.join().expect("等待线程").expect("应答"),
        Some(whcode_domain::approval::ApprovalAnswer::ApproveTurn)
    );

    // 已结算后的重复决定：显式失败可见，不伪装成功。
    let _ = update(
        &mut state,
        Message::ApprovalDecide(whcode_domain::approval::ApprovalAnswer::RejectRemember),
    );
    assert!(state.approval.is_none(), "无待审批时不得重新打开对话框");
}

/// T260／FR-622：diff 行色取自冻结终端调色板；既有四套无调色板时回落前景色，
/// 不引入主题外颜色。`+`／`-`／上下文三态映射独立于颜色（标记字符保留）。
#[test]
fn diff_colors_follow_theme_tokens_and_legacy_fallback() {
    let day = GuiTheme::WhcodeDay.diff_colors();
    assert_eq!(day.0, token_color("#1e8a3e"));
    assert_eq!(day.1, token_color("#e03131"));
    let night = GuiTheme::WhcodeNight.diff_colors();
    assert_eq!(night.0, token_color("#46bf72"));
    assert_eq!(night.1, token_color("#ff5c5c"));
    for theme in [
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
        GuiTheme::AmoledNight,
        GuiTheme::TerminalGreen,
    ] {
        let (_, foreground) = theme.colors();
        assert_eq!(
            theme.diff_colors(),
            (foreground, foreground),
            "{theme:?} 不得引入主题外颜色"
        );
    }
    assert_eq!(diff_line_color(GuiTheme::WhcodeNight, '+'), night.0);
    assert_eq!(diff_line_color(GuiTheme::WhcodeNight, '-'), night.1);
    assert_eq!(
        diff_line_color(GuiTheme::WhcodeNight, ' '),
        GuiTheme::WhcodeNight.colors().1
    );
}

/// T446 G3-04：diff 视图折叠开关走消息更新，视图可构建；空 diff 仍是正确空态。
#[test]
fn diff_fold_toggle_updates_state_and_builds_view() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.view = ViewId::Diff;
    let _ = update(&mut state, Message::ToggleDiffFold);
    assert!(state.diff_expanded);
    let _ = update(&mut state, Message::ToggleDiffFold);
    assert!(!state.diff_expanded);
    let _element = view(&state);
}

/// T445／FR-816：UiPreferences 默认字号 100；合法区间 80..=160；越界校验显式失败。
#[test]
fn ui_preferences_font_scale_defaults_and_validates() {
    assert_eq!(UiPreferences::default().font_scale, 100, "默认字号 100");
    assert!(UiPreferences::font_scale_in_range(FONT_SCALE_MIN));
    assert!(UiPreferences::font_scale_in_range(FONT_SCALE_MAX));
    assert!(!UiPreferences::font_scale_in_range(FONT_SCALE_MIN - 1));
    assert!(!UiPreferences::font_scale_in_range(FONT_SCALE_MAX + 1));
    assert!(
        UiPreferences {
            theme: None,
            font_scale: 100,
            ..UiPreferences::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        UiPreferences {
            theme: None,
            font_scale: 79,
            ..UiPreferences::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        UiPreferences {
            theme: None,
            font_scale: 161,
            ..UiPreferences::default()
        }
        .validate()
        .is_err()
    );
    // 夹紧用于按钮步进（加载路径不夹紧，越界必须报错）。
    assert_eq!(UiPreferences::clamp_font_scale(70), 80);
    assert_eq!(UiPreferences::clamp_font_scale(170), 160);
    assert_eq!(UiPreferences::clamp_font_scale(120), 120);
}

/// T445／FR-816：字号减／增／恢复默认走消息更新，夹在 80..=160，经
/// SettingsStore 落盘；外观节可构建（字号控件与预览行）。
#[test]
fn font_scale_controls_adjust_clamp_persist_and_build_panel() {
    struct RecordingStore {
        saved: std::cell::RefCell<Option<UiPreferences>>,
    }
    impl SettingsStore for RecordingStore {
        fn load(&self) -> Result<UiPreferences, WhError> {
            Ok(UiPreferences::default())
        }
        fn save(&self, preferences: &UiPreferences) -> Result<(), WhError> {
            *self.saved.borrow_mut() = Some(*preferences);
            Ok(())
        }
    }

    // 全局渲染缩放与控件同测：同一进程级比例，串行断言避免多用例并行改写。
    assert_eq!(current_font_scale_percent(), 100, "默认不缩放");
    assert_eq!(scaled_size(14.0), 14.0);

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;
    assert_eq!(state.font_scale, 100, "默认字号 100");
    let store = Rc::new(RecordingStore {
        saved: std::cell::RefCell::new(None),
    });
    let stored: Rc<dyn SettingsStore> = store.clone();
    state.settings = Some(stored);

    let _ = update(&mut state, Message::FontScaleIncrease);
    assert_eq!(state.font_scale, 110);
    assert_eq!(current_font_scale_percent(), 110, "消息同步全局比例");
    assert!((scaled_size(10.0) - 11.0).abs() < f32::EPSILON);
    assert_eq!(
        store.saved.borrow().as_ref().map(|prefs| prefs.font_scale),
        Some(110),
        "增大后立即落盘"
    );

    let _ = update(&mut state, Message::FontScaleDecrease);
    assert_eq!(state.font_scale, 100, "再减小回到 100");

    // 上限夹紧：160 再增仍是 160。
    state.font_scale = FONT_SCALE_MAX;
    let _ = update(&mut state, Message::FontScaleIncrease);
    assert_eq!(state.font_scale, FONT_SCALE_MAX);
    // 下限夹紧：80 再减仍是 80。
    state.font_scale = FONT_SCALE_MIN;
    let _ = update(&mut state, Message::FontScaleDecrease);
    assert_eq!(state.font_scale, FONT_SCALE_MIN);

    // 恢复默认=100，可撤销。
    state.font_scale = 140;
    let _ = update(&mut state, Message::FontScaleReset);
    assert_eq!(state.font_scale, 100);
    assert_eq!(
        store.saved.borrow().as_ref().map(|prefs| prefs.font_scale),
        Some(100),
        "恢复默认后落盘为 100"
    );

    // 外观节（字号控件所在）可构建，不 panic。
    let _element = panels_panel(&state);

    // 比例换算边界：150% 放大、80% 缩小；末尾复位，避免跨用例残留。
    set_font_scale_percent(150);
    assert!((scaled_size(14.0) - 21.0).abs() < f32::EPSILON, "150% 放大");
    set_font_scale_percent(FONT_SCALE_MIN);
    assert!((scaled_size(20.0) - 16.0).abs() < 0.001, "80% 缩小");
    set_font_scale_percent(FONT_SCALE_DEFAULT);
    assert_eq!(current_font_scale_percent(), 100);
}

/// T445／FR-816：Hook 节只读列出工作区 Hook 与信任态；空目录给出放置位置；
/// 只展示、不执行、不注入正文（展示行不含命令）。
#[test]
fn hooks_section_lists_trust_state_and_placement_hint() {
    use whcode_app::hooks::{HookDefinition, HookEvent, HookRegistry};

    assert_eq!(
        MAX_HOOK_ROWS,
        whcode_app::hooks::MAX_HOOKS,
        "展示上限与注册上限同一口径（16）"
    );

    let mut registry = HookRegistry::new();
    registry
        .register(HookDefinition {
            id: "fmt".to_string(),
            event: HookEvent::PreTool,
            matcher: Some("write_file".to_string()),
            command: "cargo fmt --all".to_string(),
            script_sha256: None,
            script_problem: None,
        })
        .expect("注册 fmt");
    registry
        .register(HookDefinition {
            id: "audit".to_string(),
            event: HookEvent::SessionEnd,
            matcher: None,
            command: "echo audit".to_string(),
            script_sha256: None,
            script_problem: None,
        })
        .expect("注册 audit");
    registry.trust("fmt").expect("显式信任");

    // 信任态取自既有 ready 判定：已信任进 ready，未信任留在 untrusted。
    let rows = hook_status_rows(&registry);
    assert_eq!(rows.len(), 2, "注册序全量列出");
    assert_eq!(rows[0].id, "fmt");
    assert_eq!(rows[0].event, "pre_tool");
    assert!(rows[0].trusted, "显式信任后为已信任");
    assert_eq!(rows[1].id, "audit");
    assert_eq!(rows[1].event, "session_end");
    assert!(!rows[1].trusted, "未信任=待审批");
    assert!(
        rows.iter().all(|row| row.script_unbound),
        "命令式写法两条都视为未绑定入口脚本"
    );
    let mut bound = registry.clone();
    bound
        .register(HookDefinition {
            id: "bound".to_string(),
            event: HookEvent::PreTool,
            matcher: None,
            command: "./scripts/fmt.ps1".to_string(),
            script_sha256: None,
            script_problem: None,
        })
        .expect("注册 bound");
    let bound_row = hook_status_rows(&bound)
        .into_iter()
        .find(|row| row.id == "bound")
        .expect("含 bound 行");
    assert!(!bound_row.script_unbound, "相对脚本路径视为已绑定入口脚本");
    assert!(
        rows.iter()
            .all(|row| !row.id.contains("cargo") && !row.event.contains("cargo")),
        "展示行只含 ID／事件／信任态，不含命令正文"
    );

    struct StubHooks(Vec<HookStatusRow>);
    impl HooksSource for StubHooks {
        fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError> {
            Ok(self.0.clone())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;

    // 未注入：显式“未接入”，不伪造空列表。
    let _ = update(&mut state, Message::HooksRefresh);
    assert!(state.hooks.is_none());
    assert!(state.hooks_status.is_some(), "未接入必须显式说明");

    // 注入只读行：仅更新展示状态，不执行任何 Hook（本用例没有执行器或线程）。
    state.hooks_source = Some(Rc::new(StubHooks(rows)));
    let _ = update(&mut state, Message::HooksRefresh);
    assert_eq!(state.hooks.as_ref().map(Vec::len), Some(2));
    assert!(state.hooks_status.is_none());
    let _ = panels_panel(&state);

    // 空目录：正确的空 + 放置位置提示（.whcode/hooks.json）。
    state.hooks_source = Some(Rc::new(StubHooks(Vec::new())));
    let _ = update(&mut state, Message::HooksRefresh);
    assert_eq!(state.hooks.as_ref().map(Vec::len), Some(0));
    let empty_hint = state.texts.resolve("gui.settings.hooks.empty");
    assert!(empty_hint.contains(".whcode/hooks.json"), "{empty_hint}");
    let _ = panels_panel(&state);
}

/// T449／FR-820：GUI 信任审批面板——待审批行给“信任”、已信任行给“撤销”，
/// 变更经 `HooksSource` 写路径（此处为记录桩）并刷新；成功后展示随来源更新。
/// 本用例不执行任何 Hook、不触库、不开线程。
#[test]
fn hook_trust_and_revoke_call_source_and_refresh() {
    use std::cell::RefCell;

    struct TrustStub {
        rows: RefCell<Vec<HookStatusRow>>,
    }
    impl HooksSource for TrustStub {
        fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError> {
            Ok(self.rows.borrow().clone())
        }
        fn trust_hook(&self, id: &str) -> Result<(), WhError> {
            for row in self.rows.borrow_mut().iter_mut() {
                if row.id == id {
                    row.trusted = true;
                }
            }
            Ok(())
        }
        fn revoke_hook(&self, id: &str) -> Result<(), WhError> {
            for row in self.rows.borrow_mut().iter_mut() {
                if row.id == id {
                    row.trusted = false;
                }
            }
            Ok(())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;
    state.hooks_source = Some(Rc::new(TrustStub {
        rows: RefCell::new(vec![HookStatusRow {
            id: "fmt".to_string(),
            event: "pre_tool".to_string(),
            trusted: false,
            script_unbound: true,
        }]),
    }));

    let _ = update(&mut state, Message::HooksRefresh);
    assert_eq!(
        state.hooks.as_ref().map(|rows| rows[0].trusted),
        Some(false),
        "初始为待审批"
    );

    // 信任：经来源写路径 → 刷新为已信任，面板可构建。
    let _ = update(&mut state, Message::HookTrust("fmt".to_string()));
    assert_eq!(
        state.hooks.as_ref().map(|rows| rows[0].trusted),
        Some(true),
        "信任后刷新为已信任"
    );
    let _ = panels_panel(&state);

    // 撤销：回到待审批。
    let _ = update(&mut state, Message::HookRevoke("fmt".to_string()));
    assert_eq!(
        state.hooks.as_ref().map(|rows| rows[0].trusted),
        Some(false),
        "撤销后回到待审批"
    );
    let _ = panels_panel(&state);
}

/// z.C.017／CWE-829：GUI 设置面 MCP 服务器信任——未信任给“信任”、已信任给“撤销”，
/// 变更经 `McpTrustSource` 写路径（此处为记录桩）并刷新；成功后展示随来源更新。
/// 本用例不加载 `.whcode/mcp.json`、不启动服务器、不触库。
#[test]
fn mcp_trust_and_revoke_call_source_and_refresh() {
    use std::cell::RefCell;

    struct TrustStub {
        trusted: RefCell<bool>,
    }
    impl McpTrustSource for TrustStub {
        fn mcp_trust_state(&self) -> Result<McpTrustState, WhError> {
            Ok(McpTrustState {
                trusted: *self.trusted.borrow(),
            })
        }
        fn trust_workspace_mcp(&self) -> Result<(), WhError> {
            *self.trusted.borrow_mut() = true;
            Ok(())
        }
        fn untrust_workspace_mcp(&self) -> Result<bool, WhError> {
            let was = *self.trusted.borrow();
            *self.trusted.borrow_mut() = false;
            Ok(was)
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;

    // 未注入：显式“未接入”，不伪造已信任或未信任。
    let _ = update(&mut state, Message::McpTrustRefresh);
    assert!(state.mcp_trust.is_none());
    assert!(state.mcp_trust_status.is_some(), "未接入必须显式说明");
    let _ = panels_panel(&state);

    state.mcp_trust_source = Some(Rc::new(TrustStub {
        trusted: RefCell::new(false),
    }));
    let _ = update(&mut state, Message::McpTrustRefresh);
    assert_eq!(state.mcp_trust, Some(false), "初始未信任（fail closed）");
    assert!(state.mcp_trust_status.is_none());
    let _ = panels_panel(&state);

    // 信任：经来源写路径 → 刷新为已信任，并给出结果提示。
    let _ = update(&mut state, Message::McpTrust);
    assert_eq!(state.mcp_trust, Some(true), "登记后刷新为已信任");
    assert_eq!(
        state.mcp_trust_note.as_deref(),
        Some(state.texts.resolve("gui.settings.mcp.trusted_done")),
        "登记成功给出结果提示"
    );
    let _ = panels_panel(&state);

    // 撤销：回到未信任，并给出撤销结果提示。
    let _ = update(&mut state, Message::McpUntrust);
    assert_eq!(state.mcp_trust, Some(false), "撤销后回到未信任");
    assert_eq!(
        state.mcp_trust_note.as_deref(),
        Some(state.texts.resolve("gui.settings.mcp.revoked_done")),
        "撤销成功给出结果提示"
    );
    let _ = panels_panel(&state);

    // 重复撤销（本来就不在清单）：提示“不在清单中”，状态保持未信任。
    let _ = update(&mut state, Message::McpUntrust);
    assert_eq!(state.mcp_trust, Some(false));
    assert_eq!(
        state.mcp_trust_note.as_deref(),
        Some(state.texts.resolve("gui.settings.mcp.absent_done"))
    );
}

/// z.C.017／CWE-829：MCP 信任读写失败必须显式可见，不把“假信任”留在界面。
#[test]
fn mcp_trust_failures_are_visible_and_do_not_fake_state() {
    struct FailingStub {
        read_fails: bool,
    }
    impl McpTrustSource for FailingStub {
        fn mcp_trust_state(&self) -> Result<McpTrustState, WhError> {
            if self.read_fails {
                Err(WhError::invalid_state("清单损坏"))
            } else {
                Ok(McpTrustState { trusted: true })
            }
        }
        fn trust_workspace_mcp(&self) -> Result<(), WhError> {
            Err(WhError::invalid_state("工作区没有 .whcode/mcp.json"))
        }
        fn untrust_workspace_mcp(&self) -> Result<bool, WhError> {
            Err(WhError::invalid_state("清单不可写"))
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;

    // 读失败：状态为空（不得显示已信任），原因显式可见。
    state.mcp_trust_source = Some(Rc::new(FailingStub { read_fails: true }));
    let _ = update(&mut state, Message::McpTrustRefresh);
    assert!(state.mcp_trust.is_none(), "读失败不得显示已信任");
    let status = state.mcp_trust_status.clone().expect("读失败必须显式");
    assert!(status.contains("清单损坏"), "{status}");
    let _ = panels_panel(&state);

    // 写失败：撤销失败后清空展示并给出原因，不残留已信任。
    state.mcp_trust_source = Some(Rc::new(FailingStub { read_fails: false }));
    let _ = update(&mut state, Message::McpTrustRefresh);
    assert_eq!(state.mcp_trust, Some(true));
    let _ = update(&mut state, Message::McpUntrust);
    assert!(state.mcp_trust.is_none(), "撤销失败后不得残留已信任");
    let note = state.mcp_trust_note.clone().expect("写失败必须显式");
    assert!(note.contains("清单不可写"), "{note}");
    let _ = panels_panel(&state);
}

/// T450／FR-821：自动化任务节只读列出启用位与间隔等字段；空目录给出提示；
/// 未注入显式“未接入”，不伪造空列表。本用例不触发任何调度或执行路径。
#[test]
fn automation_section_lists_task_state_without_prompt_body() {
    assert_eq!(
        MAX_AUTOMATION_ROWS,
        whcode_app::automation::MAX_TASKS,
        "展示上限与任务上限同一口径（16）"
    );

    let rows = vec![
        AutomationTaskRow {
            id: "nightly".to_string(),
            enabled: true,
            interval_ms: 3_000,
            idle_only: false,
            max_retries: 2,
            has_prompt: true,
        },
        AutomationTaskRow {
            id: "quiet".to_string(),
            enabled: false,
            interval_ms: 60_000,
            idle_only: true,
            max_retries: 3,
            has_prompt: false,
        },
    ];

    struct StubAutomation(Vec<AutomationTaskRow>);
    impl AutomationSource for StubAutomation {
        fn tasks(&self) -> Result<Vec<AutomationTaskRow>, WhError> {
            Ok(self.0.clone())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;

    // 未注入：显式“未接入”，不伪造空列表。
    let _ = update(&mut state, Message::AutomationRefresh);
    assert!(state.automation_tasks.is_none());
    assert!(state.automation_status.is_some(), "未接入必须显式说明");

    // 注入只读行：仅更新展示状态（无执行器、无线程，不触发任何调度）。
    state.automation_source = Some(Rc::new(StubAutomation(rows)));
    let _ = update(&mut state, Message::AutomationRefresh);
    assert_eq!(state.automation_tasks.as_ref().map(Vec::len), Some(2));
    assert!(state.automation_status.is_none());
    assert!(state.automation_tasks.as_ref().unwrap()[0].enabled);
    assert_eq!(
        state.automation_tasks.as_ref().unwrap()[0].interval_ms,
        3_000
    );
    assert!(!state.automation_tasks.as_ref().unwrap()[1].enabled);
    assert!(state.automation_tasks.as_ref().unwrap()[1].idle_only);
    let _ = panels_panel(&state);

    // 空目录：正确的空 + 提示。
    state.automation_source = Some(Rc::new(StubAutomation(Vec::new())));
    let _ = update(&mut state, Message::AutomationRefresh);
    assert_eq!(state.automation_tasks.as_ref().map(Vec::len), Some(0));
    let empty_hint = state.texts.resolve("gui.settings.automation.empty");
    assert!(!empty_hint.is_empty(), "空目录须给出提示：{empty_hint}");
    let _ = panels_panel(&state);
}

/// 命中清空；turn 运行期间显式拒绝——不伪造“无命中”。
/// 内容检索（T319／FR-780）：命中来自数据源且状态行给出计数；非法词/空词显式报错、
/// 命中清空；turn 运行期间显式拒绝——不伪造“无命中”。
#[test]
fn content_search_uses_data_source_and_reports_errors() {
    struct SearchSource;
    impl ViewSource for SearchSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn content_search(
            &self,
            needle: &str,
            limit: usize,
        ) -> Result<Vec<whcode_app::ContentHit>, WhError> {
            let _ = limit;
            if needle == "坏词" {
                return Err(WhError::invalid_state("搜索词超过 128 字符"));
            }
            Ok(vec![whcode_app::ContentHit {
                session_id: "S-1".to_string(),
                session_title: "检索会话".to_string(),
                message_id: "M-1".to_string(),
                role: "assistant".to_string(),
                snippet: format!("…{needle}…"),
            }])
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(SearchSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);

    let _ = update(&mut state, Message::ContentSearchChanged("台账".into()));
    let _ = update(&mut state, Message::ContentSearchSubmit);
    assert_eq!(state.content_hits.len(), 1);
    assert_eq!(state.content_hits[0].session_id, "S-1");
    assert!(
        state
            .content_status
            .as_deref()
            .unwrap_or_default()
            .contains('1'),
        "状态行给出命中计数：{:?}",
        state.content_status
    );

    // 非法词：错误可见且命中清空（不是把错误画成“无命中”）。
    let _ = update(&mut state, Message::ContentSearchChanged("坏词".into()));
    let _ = update(&mut state, Message::ContentSearchSubmit);
    assert!(state.content_hits.is_empty());
    assert!(
        state
            .content_status
            .as_deref()
            .unwrap_or_default()
            .contains("128"),
        "{:?}",
        state.content_status
    );

    // 空词：显式提示，不触发数据源。
    let _ = update(&mut state, Message::ContentSearchChanged(String::new()));
    let _ = update(&mut state, Message::ContentSearchSubmit);
    assert!(
        state
            .content_status
            .as_deref()
            .unwrap_or_default()
            .contains("空"),
        "{:?}",
        state.content_status
    );

    // turn 运行期间：update 顶部冻结门拦截一切输入——状态与命中保持不变。
    let status_before = state.content_status.clone();
    let hits_before = state.content_hits.len();
    state.turn_running = true;
    let _ = update(&mut state, Message::ContentSearchChanged("台账".into()));
    let _ = update(&mut state, Message::ContentSearchSubmit);
    assert_eq!(state.content_status, status_before, "冻结期间状态不变");
    assert_eq!(state.content_hits.len(), hits_before);
    assert_eq!(
        state.content_query, "",
        "冻结门连输入更新一并拦截（既有口径）"
    );
}

/// B4 面板数据流（T258／FR-749／750／751）：打开时准备阶段取数；turn 运行中
/// 拒绝打开（不阻塞界面）；撤销规则经命令门面执行，结果行可见。
#[test]
fn panels_open_fetch_and_revoke_rule() {
    struct StubSource;
    impl ViewSource for StubSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn panels(&self, _session: Option<&str>) -> PanelsSnapshot {
            let mut snapshot = PanelsSnapshot::default();
            snapshot.subagents.push(whcode_app::panels::SubagentRunRow {
                exec_id: "TX-1".to_string(),
                state: SubagentState::Ok,
                output_summary: Some("子任务完成".to_string()),
                termination: Some("model_finished".to_string()),
                iterations: Some(2),
                duration_ms: Some(42),
                error_code: None,
            });
            snapshot.skills.push(whcode_app::panels::SkillRow {
                name: "review".to_string(),
                description: "评审".to_string(),
                path: "/work/.whcode/skills/review/SKILL.md".to_string(),
                issues: Vec::new(),
            });
            snapshot.mcp_configured = true;
            snapshot.mcp.push(whcode_app::panels::McpServerRow {
                name: "local".to_string(),
                transport: "stdio".to_string(),
                enabled: true,
                timeout_ms: 5_000,
                max_output_bytes: 65_536,
                status: McpStatus::Ok,
                tools: vec!["search".to_string()],
            });
            snapshot
                .rules
                .push(whcode_app::approval_rules::ApprovalRuleView {
                    tool: "shell".to_string(),
                    rule: whcode_domain::approval::ApprovalRule::Deny,
                });
            snapshot
        }
    }
    struct RecordingExecutor {
        calls: Rc<std::cell::RefCell<usize>>,
    }
    impl CommandExecutor for RecordingExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            *self.calls.borrow_mut() += 1;
            match command {
                FrontendCommand::ApprovalRuleRevoke { tool, .. } => {
                    Ok(whcode_app::commands::CommandOutcome::ApprovalRuleRevoked {
                        tool,
                        removed: true,
                    })
                }
                FrontendCommand::DraftLoad { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                FrontendCommand::DraftSave { session_id, .. }
                | FrontendCommand::DraftClear { session_id } => {
                    Ok(whcode_app::commands::CommandOutcome::Draft {
                        session_id,
                        body: None,
                    })
                }
                FrontendCommand::LayoutLoad => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                FrontendCommand::LayoutSave { .. } => {
                    Ok(whcode_app::commands::CommandOutcome::Layout(None))
                }
                _ => Err(WhError::invalid_state("测试不接受其他命令")),
            }
        }
    }
    let calls = Rc::new(std::cell::RefCell::new(0_usize));
    let source: Rc<dyn ViewSource> = Rc::new(StubSource);
    let executor: Rc<dyn CommandExecutor> = Rc::new(RecordingExecutor {
        calls: Rc::clone(&calls),
    });
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );

    // turn 运行中：取数冻结（连接锁由 turn 线程持有），面板保持关闭、不读数据。
    state.turn_running = true;
    let _ = update(&mut state, Message::TogglePanels);
    assert!(!state.panels_open);
    assert!(
        state.panels.subagents.is_empty(),
        "turn 运行中不得取面板数据"
    );
    state.turn_running = false;

    let _ = update(&mut state, Message::TogglePanels);
    assert!(state.panels_open);
    assert_eq!(state.panels.subagents.len(), 1);
    assert_eq!(state.panels.skills.len(), 1);
    assert_eq!(state.panels.mcp.len(), 1);
    assert_eq!(state.panels.rules.len(), 1);

    let _ = update(&mut state, Message::RevokeRule("shell".to_string()));
    assert_eq!(*calls.borrow(), 1, "撤销必须经命令门面");
    assert!(
        state
            .panel_status
            .as_deref()
            .is_some_and(|text| text.contains("shell"))
    );

    // turn 开始后可关闭（不触库），但不得重新打开取数。
    state.turn_running = true;
    let _ = update(&mut state, Message::TogglePanels);
    assert!(!state.panels_open);
    let _ = update(&mut state, Message::TogglePanels);
    assert!(!state.panels_open, "turn 运行中不得打开面板");
    state.turn_running = false;

    let _ = update(&mut state, Message::TogglePanels);
    assert!(state.panels_open);
    let _ = update(&mut state, Message::EscapeKey);
    assert!(!state.panels_open, "Esc 关闭面板");
}

/// B4 面板文案（T258／FR-749／750／751）：GUI 引用的每个键在十三套目录中
/// 都必须是译文；回退成键名即失败。
#[test]
fn panel_texts_resolve_in_every_catalog() {
    const KEYS: &[&str] = &[
        "settings.panels.title",
        "settings.panels.open",
        "settings.panels.refresh",
        "settings.panels.empty",
        "settings.panels.subagents.title",
        "settings.panels.subagents.iterations",
        "settings.panels.skills.title",
        "settings.panels.skills.issues",
        "settings.panels.mcp.title",
        "settings.panels.mcp.unconfigured",
        "settings.panels.mcp.configured",
        "settings.panels.mcp.disabled",
        "settings.panels.mcp.observed_ok",
        "settings.panels.mcp.timeout",
        "settings.panels.mcp.tools",
        "settings.panels.rules.title",
        "settings.panels.rules.revoked",
        "settings.panels.rules.missing",
        "settings.panels.rules.failed",
        "settings.panels.state.running",
        "settings.panels.state.ok",
        "settings.panels.state.failed",
        "settings.approvals.empty",
        "settings.approvals.revoke",
        // ADR-092／FR-800 批 3：事件导出按钮与证书面板。
        "gui.op.export",
        "settings.panels.cert.title",
        "settings.panels.cert.modes",
        "settings.panels.cert.ca.write",
        "settings.panels.cert.ca.reset",
        "settings.panels.cert.regenerate",
        // T445／FR-816：设置面板快捷键清单标题。
        "settings.panels.shortcuts.title",
        // T445／FR-816：设置面板 Hook 节（标题／刷新／信任态／空态／未接入／失败／
        // 只读提示）——十三套目录均须有译文，不得回退键名。
        "gui.settings.hooks.title",
        "gui.settings.hooks.refresh",
        "gui.settings.hooks.failed",
        "gui.settings.hooks.no_source",
        "gui.settings.hooks.empty",
        "gui.settings.hooks.trusted",
        "gui.settings.hooks.pending",
        "gui.settings.hooks.hint",
        // FR-842／TB-19：未绑定入口脚本提示（十三套目录均须有译文）。
        "gui.settings.hooks.script_unbound",
        // 未绑定提示的绑定建议（CUI hook list 复用，十三套目录均须有译文）。
        "hook.script_unbound.advice",
    ];
    for (locale, _) in whcode_domain::i18n::BUILTIN_LOCALES {
        let texts = I18n::load(locale, whcode_domain::i18n::LocaleSource::Explicit);
        for key in KEYS {
            assert_ne!(texts.resolve(key), *key, "{locale} 缺 {key}");
        }
    }
}

/// ADR-092／FR-800 批 3：证书面——读状态不含私钥、写经门面（降档确认），
/// 私钥上传不在 GUI（OpMode 无 WriteServer 变体）。
#[test]
fn cert_panel_reads_public_state_and_write_requires_confirm() {
    use std::cell::RefCell;

    struct CertSource;
    impl ViewSource for CertSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn tls_status(&self) -> Result<whcode_domain::TlsStatus, WhError> {
            Ok(whcode_domain::TlsStatus {
                schema_version: whcode_domain::SETTINGS_SCHEMA_VERSION,
                outbound: whcode_domain::OutboundStatus {
                    mode: whcode_domain::TrustMode::Builtin,
                    source: "builtin".to_string(),
                    builtin: None,
                    extra: None,
                    system_root_count: None,
                    effective_root_count: Some(0),
                },
                inbound: whcode_domain::ServerCertStatus {
                    mode: whcode_domain::InboundMode::Builtin,
                    cert_present: true,
                    key_present: true, // 只报存在性，不含内容
                    subject: None,
                    sans: vec![],
                    not_before: None,
                    not_after: None,
                    sha256: None,
                    days_remaining: None,
                },
                restart_required: false,
                notes: vec![],
            })
        }
    }
    struct CaptureExecutor {
        calls: Rc<RefCell<Vec<FrontendCommand>>>,
    }
    impl CommandExecutor for CaptureExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            self.calls.borrow_mut().push(command);
            Err(WhError::invalid_state("测试执行器不落证书文件"))
        }
    }

    let calls = Rc::new(RefCell::new(Vec::new()));
    let executor: Rc<dyn CommandExecutor> = Rc::new(CaptureExecutor {
        calls: Rc::clone(&calls),
    });
    let source: Rc<dyn ViewSource> = Rc::new(CertSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );

    // 正向：刷新面板时读证书状态（不含私钥内容）。
    let _ = update(&mut state, Message::RefreshPanels);
    assert!(state.tls_status.is_some(), "证书状态应已读取");
    assert!(
        state
            .tls_status
            .as_ref()
            .is_some_and(|v| v.inbound.key_present)
    );

    // 失败路径：降档到 off 未确认不得发命令。
    let _ = update(
        &mut state,
        Message::OpStart(OpMode::CertWrite(CertWriteUiAction::SetModes)),
    );
    let _ = update(
        &mut state,
        Message::OpInputChanged("builtin|off|false".into()),
    );
    let _ = update(&mut state, Message::OpConfirm);
    assert!(calls.borrow().is_empty(), "未确认的降档不得发命令");
    assert!(
        state
            .op_feedback
            .as_deref()
            .unwrap_or_default()
            .contains("确认"),
        "{:?}",
        state.op_feedback
    );

    // 正向：显式确认后发 SetModes 命令。
    let _ = update(
        &mut state,
        Message::OpInputChanged("builtin|off|true".into()),
    );
    let _ = update(&mut state, Message::OpConfirm);
    match calls.borrow().last().expect("确认后应发命令") {
        FrontendCommand::CertWrite(whcode_app::commands::CertWriteAction::SetModes {
            inbound,
            confirm,
            ..
        }) => {
            assert_eq!(*inbound, whcode_domain::InboundMode::Off);
            assert!(*confirm);
        }
        other => panic!("证书写形状不符：{other:?}"),
    }

    // 空数据源：证书状态不伪造（保持 None）。
    let empty: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut empty_state = State::new(empty, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(&mut empty_state, Message::RefreshPanels);
    assert!(
        empty_state.tls_status.is_none(),
        "不支持的数据源不得伪造证书状态"
    );
}

/// ADR-091／FR-799：GUI 读面详情（events.show / spec.*）——正向、失败、有界、
/// 键位门控。数据源默认不支持时显式说明，不伪造空结果。
#[test]
fn read_detail_surfaces_positive_failure_bounded_and_key_gated() {
    struct DetailSource {
        long: bool,
        fail: bool,
    }
    impl ViewSource for DetailSource {
        fn snapshot(&self, view: ViewId, session: Option<&str>) -> ViewSnapshot {
            let mut snapshot = ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                snapshot.sessions = vec![ViewSessionRow {
                    id: "S-1".to_string(),
                    title: "详情测试".to_string(),
                    stage: "specify".to_string(),
                    status: "active".to_string(),
                    archived: false,
                    created_at_ms: 1,
                    last_active_at_ms: 1,
                    pinned: false,
                    unread: 0,
                    tasks_total: 0,
                    tasks_active: 0,
                }];
            }
            if view == ViewId::Events {
                snapshot.events.push(whcode_app::view_source::EventRow {
                    seq: 7,
                    kind: "session.new".to_string(),
                    summary: "会话创建".to_string(),
                });
            }
            let _ = session;
            snapshot
        }
        fn event_detail(&self, event_id: &str) -> Result<String, WhError> {
            if self.fail {
                return Err(WhError::new(
                    whcode_domain::ErrorCode::NotFound,
                    "事件不存在",
                ));
            }
            Ok(if self.long {
                "长".repeat(READ_DETAIL_TEXT_MAX + 50)
            } else {
                format!("事件详情 {event_id}")
            })
        }
    }

    // 正向：事件详情与三类门禁摘要可读。
    let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
        long: false,
        fail: false,
    });
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    let _ = update(&mut state, Message::SelectView(ViewId::Events));
    let _ = update(&mut state, Message::EventDetail(0));
    assert_eq!(state.event_selected, Some(0));
    assert!(state.event_detail.as_deref().unwrap().contains("E-7"));

    // 失败路径：错误显式说明，不伪造空。
    let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
        long: false,
        fail: true,
    });
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    let _ = update(&mut state, Message::SelectView(ViewId::Events));
    let _ = update(&mut state, Message::EventDetail(0));
    assert!(state.event_detail.as_deref().unwrap().contains("失败"));

    // 有界：超 200 字符按字符边界截断并注明。
    let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
        long: true,
        fail: false,
    });
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(&mut state, Message::SelectView(ViewId::Events));
    let _ = update(&mut state, Message::EventDetail(0));
    let detail = state.event_detail.as_deref().unwrap();
    assert!(detail.contains("已截断"), "超限必须注明截断");
    assert!(detail.chars().count() <= READ_DETAIL_TEXT_MAX + 10);

    // 无数据源：event_detail 默认返回 not_supported，显式说明。
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(&mut state, Message::EventDetail(0));
    assert!(state.event_detail.is_some(), "失败也要写状态，不留空");
}

/// ADR-091／FR-799：键位门控——e 仅在 Events 视图生效；
/// 其他视图的同类字符键不改变详情状态。
#[test]
fn read_detail_keys_are_view_gated() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    // 会话视图下按 e 不改变详情字段。
    let _ = update(&mut state, Message::Key('e'));
    assert!(state.event_detail.is_none());
    // 切到 Events 视图后 e 生效（默认选中 0）。
    let _ = update(&mut state, Message::SelectView(ViewId::Events));
    let _ = update(&mut state, Message::Key('e'));
    assert!(state.event_detail.is_some(), "Events 视图 e 必须触发详情");
}

/// T444／FR-815：Cmd／Ctrl+K 打开面板，过滤与范围筛选作用于注册表，Enter 执行走
/// 与菜单同一消息（视图切换），Esc 只关面板不退出。
#[test]
fn palette_opens_filters_and_executes_via_menu_messages() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let open = palette::Shortcut::parse("primary+k").expect("默认面板快捷键");
    let _ = update(&mut state, Message::Shortcut(open));
    assert!(state.palette.open, "Ctrl/Cmd+K 必须打开面板");
    assert!(state.palette.query.is_empty(), "打开时查询清空");

    // 别名过滤（中文别名在中文文本层下同样命中）。
    let _ = update(&mut state, Message::PaletteQueryChanged("刷新".to_string()));
    let visible = state.palette_visible();
    assert_eq!(visible.len(), 1);
    match &visible[0] {
        PaletteEntry::Action(action) => assert_eq!(action.id, "panel.refresh"),
        other => panic!("应为命令条目：{other:?}"),
    }

    // 范围过滤：切到导航后只剩导航类命令。
    let _ = update(
        &mut state,
        Message::PaletteScope(palette::Scope::Source(palette::Source::Navigation)),
    );
    let _ = update(&mut state, Message::PaletteQueryChanged(String::new()));
    assert!(state.palette_visible().iter().all(|entry| matches!(
        entry,
        PaletteEntry::Action(action) if action.source == palette::Source::Navigation
    )));

    // Enter 执行选中项：导航首项是会话视图——与菜单同一 Message 路径。
    state.palette.selected = 0;
    let _ = update(&mut state, Message::PaletteConfirm);
    assert!(!state.palette.open, "执行后面板关闭");
    assert_eq!(state.view, ViewId::Sessions);

    // Esc：只关面板（不触发退出分支）。
    let _ = update(&mut state, Message::Shortcut(open));
    assert!(state.palette.open);
    let _ = update(&mut state, Message::EscapeKey);
    assert!(!state.palette.open);

    // 关闭态 Enter 是 no-op（不误执行任何命令）。
    let _ = update(&mut state, Message::PaletteConfirm);
    assert_eq!(state.view, ViewId::Sessions);
}

/// T444／FR-815：同一快捷键绑定到多个动作时，冲突显式提示且按该键不执行任何动作。
#[test]
fn palette_conflict_is_surfaced_and_not_executed() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.set_shortcuts(&[
        ("theme.cycle".to_string(), "primary+k".to_string()),
        ("palette.open".to_string(), "primary+k".to_string()),
    ]);
    assert_eq!(state.bindings.conflicts.len(), 1, "冲突必须被检测");
    assert!(state.palette_conflicts_text().is_some(), "冲突提示必须可见");
    let shortcut = palette::Shortcut::parse("primary+k").expect("解析");
    let _ = update(&mut state, Message::Shortcut(shortcut));
    assert!(!state.palette.open, "冲突快捷键不得执行任一动作");
    assert!(state.palette_notice.is_some(), "冲突必须显式提示");

    // 合法覆盖生效（不再是冲突）：面板可打开。
    state.set_shortcuts(&[("palette.open".to_string(), "primary+shift+p".to_string())]);
    assert!(state.bindings.conflicts.is_empty());
    let rebound = palette::Shortcut::parse("primary+shift+p").expect("解析");
    let _ = update(&mut state, Message::Shortcut(rebound));
    assert!(state.palette.open, "覆盖后的快捷键必须生效");
}

/// T444／FR-815：面板打开时构造视图不 panic（覆盖层与结果窗口化），空结果走
/// 正确的空文案而不是错误。
#[test]
fn palette_view_builds_with_empty_results() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let open = palette::Shortcut::parse("primary+k").expect("解析");
    let _ = update(&mut state, Message::Shortcut(open));
    let _ = update(
        &mut state,
        Message::PaletteQueryChanged("不存在的命令词".to_string()),
    );
    assert!(state.palette_visible().is_empty());
    let _element = view(&state);
}

/// T444 续／FR-815：`#` 检索任务、`@` 检索文件；有界，来源缺失时是正确的空。
#[test]
fn palette_searches_tasks_and_files_by_prefix() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.snapshot.tasks = vec![
        ViewTaskRow {
            id: "T-1".to_string(),
            title: "构建".to_string(),
            status: "pending".to_string(),
            retry_count: 0,
            parent_id: None,
            updated_at_ms: 0,
        },
        ViewTaskRow {
            id: "T-2".to_string(),
            title: "测试".to_string(),
            status: "ready".to_string(),
            retry_count: 0,
            parent_id: None,
            updated_at_ms: 0,
        },
    ];
    state.palette.open();
    state.palette.set_query("#测试".to_string());
    let visible = state.palette_visible();
    assert_eq!(visible.len(), 1);
    match &visible[0] {
        PaletteEntry::Task { label } => assert!(label.contains("T-2"), "{label}"),
        other => panic!("应为任务条目：{other:?}"),
    }
    // 选中任务后确认：跳到任务视图。
    state.palette.selected = 0;
    let _ = update(&mut state, Message::PaletteConfirm);
    assert_eq!(state.view, ViewId::Tasks);

    // 无文件来源：正确的空，不是错误。
    state.palette.open();
    state.palette.set_query("@main".to_string());
    assert!(state.palette_visible().is_empty(), "无文件索引时返回空");
    // 有来源时按子串检索，选中后插入 @ 路径并回到对话视图。
    struct FakeIndex;
    impl FileIndex for FakeIndex {
        fn files(&self, needle: &str, limit: usize) -> Vec<String> {
            vec!["src/main.rs".to_string()]
                .into_iter()
                .filter(|path| path.contains(needle))
                .take(limit)
                .collect()
        }
    }
    state.file_index = Some(Rc::new(FakeIndex));
    let visible = state.palette_visible();
    assert_eq!(visible.len(), 1);
    assert!(matches!(&visible[0], PaletteEntry::File { path } if path == "src/main.rs"));
    state.palette.selected = 0;
    let _ = update(&mut state, Message::PaletteConfirm);
    let mentions_file = state.chat_input.contains("@src/main.rs");
    assert!(mentions_file, "确认文件候选必须写入 @ 引用");
    assert_eq!(state.view, ViewId::Chat);
}

/// T442：任务分组按状态稳定序排列；未知状态并入末组；下标保留原始次序
/// （行内 retry／abort 仍按原索引执行）。
#[test]
fn task_grouping_is_stable_and_keeps_original_indexes() {
    let task = |id: &str, status: &str| ViewTaskRow {
        id: id.to_string(),
        title: format!("任务 {id}"),
        status: status.to_string(),
        retry_count: 0,
        parent_id: None,
        updated_at_ms: 0,
    };
    let tasks = vec![
        task("T-3", "completed"),
        task("T-1", "running"),
        task("T-5", "weird"),
        task("T-2", "blocked"),
        task("T-4", "running"),
    ];
    let groups = grouped_task_indexes(&tasks);
    let order: Vec<&str> = groups.iter().map(|(status, _)| status.as_str()).collect();
    assert_eq!(order, vec!["running", "blocked", "completed", "weird"]);
    assert_eq!(groups[0].1, vec![1, 4], "组内保留原始下标与顺序");
    assert_eq!(groups[1].1, vec![3]);
    assert_eq!(groups[2].1, vec![0]);
    assert_eq!(groups[3].1, vec![2], "未知状态不丢弃");
    // 空列表：空分组（正确的空，不伪造分组标题）。
    assert!(grouped_task_indexes(&[]).is_empty());

    // 视图构建冒烟：Tasks 视图按分组渲染，不 panic。
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.view = ViewId::Tasks;
    state.snapshot.tasks = tasks;
    let _element = view(&state);
}

/// T446／FR-817：预览入口走同一文件候选源；成功显示有界正文，失败显式报错；
/// 未注入预览器时显式提示而不是打开必然失败的面板。
#[test]
fn file_preview_flow_is_explicit_and_native() {
    struct StubIndex;
    impl FileIndex for StubIndex {
        fn files(&self, _needle: &str, _limit: usize) -> Vec<String> {
            vec!["src/main.rs".to_string()]
        }
    }
    struct StubPreviewer {
        fail: bool,
    }
    impl FilePreviewer for StubPreviewer {
        fn preview(&self, relative_path: &str, _max_bytes: usize) -> Result<FilePreview, WhError> {
            if self.fail {
                return Err(WhError::invalid_state("预览路径越出工作区根"));
            }
            Ok(FilePreview {
                path: relative_path.to_string(),
                kind: PreviewKind::Text,
                content: "fn main() {}".to_string(),
                truncated: false,
            })
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    // 未接入：显式提示，不打开面板。
    let _ = update(&mut state, Message::OpenPreviewPicker);
    assert!(state.file_picker.is_none());
    assert!(state.op_feedback.is_some(), "未接入必须显式提示");

    let mut state = State::new(
        Rc::new(whcode_app::view_source::EmptyViewSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );
    state.file_index = Some(Rc::new(StubIndex));
    state.file_previewer = Some(Rc::new(StubPreviewer { fail: false }));
    let _ = update(&mut state, Message::OpenPreviewPicker);
    assert!(state.file_picker.is_some(), "预览入口复用候选面板");
    assert_eq!(state.file_picker_mode, FilePickerMode::Preview);
    let _ = update(&mut state, Message::InsertFile("src/main.rs".to_string()));
    assert!(state.file_picker.is_none(), "选中后关闭候选面板");
    let preview_path = state.preview.as_ref().map(|preview| preview.path.clone());
    let preview_has_body = state
        .preview
        .as_ref()
        .is_some_and(|preview| preview.content.contains("fn main"));
    assert_eq!(preview_path.as_deref(), Some("src/main.rs"));
    assert!(preview_has_body);
    assert!(state.chat_input.is_empty(), "预览不得写入提示词");
    {
        // 视图借用 state；先释放再继续改状态（后续还要测失败路径）。
        let _element = view(&state);
    }
    let _ = update(&mut state, Message::ClosePreview);
    assert!(state.preview.is_none());

    // 失败路径：显式错误行，preview 保持空（不显示空内容冒充成功）。
    state.file_previewer = Some(Rc::new(StubPreviewer { fail: true }));
    let _ = update(&mut state, Message::OpenPreviewPicker);
    let _ = update(&mut state, Message::InsertFile("src/main.rs".to_string()));
    assert!(state.preview.is_none());
    assert!(state.preview_status.is_some(), "失败必须显式可见");
    let _element = view(&state);
}

/// T463／FR-833：附件数量受 `MAX_ATTACHMENTS` 约束；添加第 11 个被拒且计数不变，
/// 并给出可读反馈。
#[test]
fn attachment_limit_rejects_eleventh_and_keeps_count() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    for i in 0..whcode_app::media::MAX_ATTACHMENTS {
        let _ = update(
            &mut state,
            Message::AttachmentAdd(format!("src/file{i}.txt")),
        );
    }
    assert_eq!(
        state.attachments.len(),
        whcode_app::media::MAX_ATTACHMENTS,
        "上限内逐个加入"
    );
    let _ = update(
        &mut state,
        Message::AttachmentAdd("src/overflow.txt".to_string()),
    );
    assert_eq!(
        state.attachments.len(),
        whcode_app::media::MAX_ATTACHMENTS,
        "超限后计数不变"
    );
    assert!(state.attachment_feedback.is_some(), "超限必须给可读反馈");
}

/// T463／FR-833：移除附件后计数下降，且视图仍可构建（不 panic）。
#[test]
fn attachment_remove_lowers_count_and_view_builds() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(
        &mut state,
        Message::AttachmentAdd("src/main.rs".to_string()),
    );
    let _ = update(
        &mut state,
        Message::AttachmentAdd("docs/spec.pdf".to_string()),
    );
    assert_eq!(state.attachments.len(), 2, "两个不同路径均加入");
    let _ = update(&mut state, Message::AttachmentRemove(0));
    assert_eq!(state.attachments.len(), 1, "移除后计数下降");
    let _ = view(&state);
}

/// T463／FR-833：拖拽文件按工作区根归一为相对路径；越界与未注入根时显式拒绝。
#[test]
fn dropped_attachment_relativizes_and_rejects_outside() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let root = std::env::temp_dir().join(format!("whcode-gui-drop-{}", std::process::id()));
    state.workspace_root = Some(root.clone());
    let _ = update(
        &mut state,
        Message::AttachmentDropped(root.join("src").join("main.rs")),
    );
    assert_eq!(state.attachments.len(), 1);
    assert_eq!(state.attachments[0].name, "src/main.rs", "归一为相对路径");
    // 重复拖拽同一文件不改变计数。
    let _ = update(
        &mut state,
        Message::AttachmentDropped(root.join("src").join("main.rs")),
    );
    assert_eq!(state.attachments.len(), 1);
    // 工作区外的绝对路径显式拒绝且不加入。
    let outside = std::env::temp_dir().join(format!(
        "whcode-gui-drop-outside-{}.txt",
        std::process::id()
    ));
    let _ = update(&mut state, Message::AttachmentDropped(outside));
    assert_eq!(state.attachments.len(), 1);
    assert!(state.attachment_feedback.is_some(), "越界必须可读反馈");
    // 未注入工作区根：同样显式拒绝，不猜目录。
    state.workspace_root = None;
    let _ = update(
        &mut state,
        Message::AttachmentDropped(root.join("docs").join("spec.md")),
    );
    assert_eq!(state.attachments.len(), 1);
    assert!(state.attachment_feedback.is_some(), "未注入根必须可读反馈");
}

/// T463／FR-833：附件标签按落点路由到只读预览；不可预览类型与未接入预览器显式反馈。
#[test]
fn attachment_preview_routes_and_feedback_on_unsupported() {
    struct AnyPreviewer;
    impl FilePreviewer for AnyPreviewer {
        fn preview(&self, relative_path: &str, _max_bytes: usize) -> Result<FilePreview, WhError> {
            Ok(FilePreview {
                path: relative_path.to_string(),
                kind: PreviewKind::Text,
                content: "body".to_string(),
                truncated: false,
            })
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.file_previewer = Some(Rc::new(AnyPreviewer));
    let _ = update(
        &mut state,
        Message::AttachmentAdd("src/main.rs".to_string()),
    );
    let _ = update(
        &mut state,
        Message::AttachmentAdd("archive.zip".to_string()),
    );
    assert_eq!(state.attachments.len(), 2);
    // 文本进只读预览。
    let _ = update(&mut state, Message::AttachmentPreview(0));
    assert_eq!(
        state.preview.as_ref().map(|preview| preview.path.as_str()),
        Some("src/main.rs")
    );
    assert!(state.attachment_feedback.is_none());
    // 不可预览类型：不开面板、给出显式反馈。
    let _ = update(&mut state, Message::AttachmentPreview(1));
    assert!(state.attachment_feedback.is_some(), "不可预览必须显式反馈");
    // 未接入预览器：同样显式反馈，不静默。
    state.file_previewer = None;
    let _ = update(&mut state, Message::AttachmentPreview(0));
    assert!(state.attachment_feedback.is_some(), "未接入必须显式反馈");
    let _ = view(&state);
}

/// T446 G3-03：二进制预览不内嵌渲染、显式提示与“系统打开”入口；打开失败显式可见；
/// 默认 `open` 拒绝在未接入时可见。
#[test]
fn binary_preview_shows_hint_and_open_path() {
    struct BinaryPreviewer;
    impl FilePreviewer for BinaryPreviewer {
        fn preview(&self, relative_path: &str, _max_bytes: usize) -> Result<FilePreview, WhError> {
            Ok(FilePreview {
                path: relative_path.to_string(),
                kind: PreviewKind::Document,
                content: String::new(),
                truncated: false,
            })
        }
    }
    struct NoopOpener;
    impl FilePreviewer for NoopOpener {
        fn preview(&self, _relative_path: &str, _max_bytes: usize) -> Result<FilePreview, WhError> {
            Ok(FilePreview {
                path: "x.png".to_string(),
                kind: PreviewKind::Image,
                content: String::new(),
                truncated: false,
            })
        }
    }
    struct StubIndex;
    impl FileIndex for StubIndex {
        fn files(&self, _needle: &str, _limit: usize) -> Vec<String> {
            vec!["deck.pptx".to_string()]
        }
    }
    // 二进制：显示类型提示与打开按钮。
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.file_index = Some(Rc::new(StubIndex));
    state.file_previewer = Some(Rc::new(BinaryPreviewer));
    let _ = update(&mut state, Message::OpenPreviewPicker);
    let _ = update(&mut state, Message::InsertFile("deck.pptx".to_string()));
    assert_eq!(
        state.preview.as_ref().map(|p| p.kind),
        Some(PreviewKind::Document)
    );
    {
        let _element = view(&state);
    }

    // 打开失败显式可见。
    let _ = update(&mut state, Message::PreviewOpen);
    assert!(state.preview_status.is_some(), "打开失败必须显式可见");

    // 未接入预览器时打开显式提示。
    let mut state = State::new(
        Rc::new(whcode_app::view_source::EmptyViewSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );
    let _ = update(&mut state, Message::PreviewOpen);
    assert!(state.preview_status.is_some());
    // 默认实现拒绝：显式错误（NoopOpener 未覆盖 open）。
    state.file_previewer = Some(Rc::new(NoopOpener));
    state.preview = Some(FilePreview {
        path: "x.png".to_string(),
        kind: PreviewKind::Image,
        content: String::new(),
        truncated: false,
    });
    state.preview_status = None;
    let _ = update(&mut state, Message::PreviewOpen);
    assert!(state.preview_status.is_some(), "未覆盖 open 必须显式拒绝");
}

/// T442／FR-813：切到 yolo 必须风险确认（确认前不执行、可取消）；切回 ask 直接执行。
#[test]
fn yolo_enable_requires_risk_confirmation() {
    use std::sync::Mutex;
    struct Recorder(Mutex<Vec<String>>);
    impl CommandExecutor for Recorder {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            let label = match command {
                FrontendCommand::SessionPermissionModeSet { mode, .. } => {
                    format!("mode:{mode}")
                }
                _ => "other".to_string(),
            };
            self.0.lock_or_recover().push(label);
            Ok(whcode_app::commands::CommandOutcome::PermissionModeSet(
                whcode_app::PermissionModeView {
                    mode: "yolo".to_string(),
                    seq: Some(1),
                    yolo: true,
                },
            ))
        }
    }
    let recorder = Rc::new(Recorder(Mutex::new(Vec::new())));
    let mut state = interactive_state(false);
    state.executor = Some(recorder.clone());

    // 输入 yolo：先进入风险确认，不执行。
    state.op_mode = Some(OpMode::SessionPermissionModeSet);
    state.op_input = "yolo".to_string();
    let _ = update(&mut state, Message::OpConfirm);
    assert!(state.yolo_pending, "启用 yolo 须进入风险确认");
    assert!(recorder.0.lock_or_recover().is_empty(), "确认前不得执行");

    // 取消：保持原状。
    let _ = update(&mut state, Message::YoloEnableCancel);
    assert!(!state.yolo_pending);
    assert!(recorder.0.lock_or_recover().is_empty());

    // 再次输入并确认：执行 yolo。
    state.op_mode = Some(OpMode::SessionPermissionModeSet);
    state.op_input = "yolo".to_string();
    let _ = update(&mut state, Message::OpConfirm);
    let _ = update(&mut state, Message::YoloEnableConfirm);
    assert!(!state.yolo_pending);
    assert_eq!(
        recorder.0.lock_or_recover().last().map(String::as_str),
        Some("mode:yolo")
    );

    // 切回 ask：收紧权限，无需确认。
    state.op_mode = Some(OpMode::SessionPermissionModeSet);
    state.op_input = "ask".to_string();
    let _ = update(&mut state, Message::OpConfirm);
    assert!(!state.yolo_pending, "收紧权限不需确认");
    assert_eq!(
        recorder.0.lock_or_recover().last().map(String::as_str),
        Some("mode:ask")
    );
}

/// T447／FR-818：`/goal` 不落模型；运行中入队并按提交顺序执行；队列满显式背压；
/// 计划模式退出需人工确认（进入无需确认）。
#[test]
fn goal_commands_enqueue_in_order_and_plan_exit_requires_confirmation() {
    use std::sync::Mutex;
    struct Recorder(Mutex<Vec<String>>);
    impl CommandExecutor for Recorder {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            let label = match command {
                FrontendCommand::GoalSet { text, .. } => format!("set:{text}"),
                FrontendCommand::GoalResume { .. } => "resume".to_string(),
                FrontendCommand::SessionPlanSet { active, .. } => format!("plan:{active}"),
                _ => "other".to_string(),
            };
            self.0.lock_or_recover().push(label);
            Ok(whcode_app::commands::CommandOutcome::Goal(
                whcode_app::GoalView {
                    text: "goal".to_string(),
                    status: "active".to_string(),
                    seq: 1,
                    verify: None,
                },
            ))
        }
    }
    let recorder = Rc::new(Recorder(Mutex::new(Vec::new())));
    let mut state = interactive_state(false);
    state.executor = Some(recorder.clone());
    state.turn_running = true;

    for input in ["/goal 完成 G4", "/target 替换目标", "/goal resume"] {
        state.chat_input = input.to_string();
        let _ = update(&mut state, Message::ChatSubmit);
    }
    assert_eq!(state.pending_goal.len(), 3, "运行中目标命令入队");
    assert!(
        recorder.0.lock_or_recover().is_empty(),
        "运行中不得立即执行"
    );

    // 队列有界：第 9 条显式背压。
    for index in 0..6 {
        state.chat_input = format!("/goal 排队 {index}");
        let _ = update(&mut state, Message::ChatSubmit);
    }
    assert_eq!(state.pending_goal.len(), GOAL_QUEUE_CAPACITY);
    state.chat_input = "/goal 第九条".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(
        state.pending_goal.len(),
        GOAL_QUEUE_CAPACITY,
        "满载不得丢弃已有条目"
    );
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("队列已满") || text.contains("queue")),
        "满载必须显式提示：{:?}",
        state.chat_last
    );

    // 回合结束按 FIFO 执行（首 3 条 + 5 条）。
    let _ = update(&mut state, Message::ChatDone(Ok("done".to_string())));
    assert!(state.pending_goal.is_empty());
    let executed = recorder.0.lock_or_recover().clone();
    assert_eq!(executed.len(), GOAL_QUEUE_CAPACITY);
    assert_eq!(executed[0], "set:完成 G4");
    assert_eq!(executed[1], "set:替换目标");
    assert_eq!(executed[2], "resume");
    assert_eq!(executed[3], "set:排队 0");

    // 计划模式：进入直接执行；退出先确认，确认后执行 off。
    state.snapshot.plan_active = false;
    let _ = update(&mut state, Message::PlanToggle);
    assert_eq!(
        recorder.0.lock_or_recover().last().map(String::as_str),
        Some("plan:true")
    );
    state.snapshot.plan_active = true;
    let before = recorder.0.lock_or_recover().len();
    let _ = update(&mut state, Message::PlanToggle);
    assert!(state.plan_exit_pending, "退出计划模式须进入确认");
    assert_eq!(recorder.0.lock_or_recover().len(), before, "确认前不得执行");
    let _ = update(&mut state, Message::PlanExitCancel);
    assert!(!state.plan_exit_pending);
    assert_eq!(recorder.0.lock_or_recover().len(), before);
    let _ = update(&mut state, Message::PlanToggle);
    let _ = update(&mut state, Message::PlanExitConfirm);
    assert!(!state.plan_exit_pending);
    assert_eq!(
        recorder.0.lock_or_recover().last().map(String::as_str),
        Some("plan:false")
    );
}

/// T449／FR-820：`/skills` 只读列出技能目录，不发送模型；空目录显式说明。
#[test]
fn skills_slash_lists_catalog_without_model_call() {
    struct SkillSource;
    impl ViewSource for SkillSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
            let mut panels = whcode_app::view_source::PanelsSnapshot::default();
            panels.skills.push(whcode_app::panels::SkillRow {
                name: "alpha".to_string(),
                description: "整理代码".to_string(),
                path: ".whcode/skills/alpha/SKILL.md".to_string(),
                issues: Vec::new(),
            });
            panels
        }
    }
    let mut state = State::new(
        Rc::new(SkillSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );
    state.chat_input = "/skills".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    let line = state.chat_last.clone().unwrap_or_default();
    assert!(line.contains("$alpha"), "技能名必须可见：{line}");
    assert!(line.contains('1'), "计数必须可见：{line}");
    assert!(state.chat_input.is_empty(), "命令文本不得留在输入框");
    assert!(state.llm.is_none(), "不得依赖模型执行器");

    // 空目录：正确的空说明（不是错误，也不伪造技能）。
    struct EmptySkills;
    impl ViewSource for EmptySkills {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
    }
    let mut state = State::new(
        Rc::new(EmptySkills),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );
    state.chat_input = "/skill".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|line| line.contains("SKILL.md")),
        "空目录必须给出放置位置：{:?}",
        state.chat_last
    );
}

/// T449／FR-820：`$` 技能 mention 选择器按前缀过滤，只插入文本，不发模型。
#[test]
fn skill_mention_picker_filters_and_inserts_without_model_call() {
    struct MentionSource;
    impl ViewSource for MentionSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
            let mut panels = whcode_app::view_source::PanelsSnapshot::default();
            for (name, description) in [("alpha", "整理代码"), ("review", "评审变更")] {
                panels.skills.push(whcode_app::panels::SkillRow {
                    name: name.to_string(),
                    description: description.to_string(),
                    path: format!(".whcode/skills/{name}/SKILL.md"),
                    issues: Vec::new(),
                });
            }
            panels
        }
    }
    let mut state = State::new(
        Rc::new(MentionSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );
    state.chat_input = "帮我 $re".to_string();
    assert_eq!(skill_mention_query(&state.chat_input), Some("re"));
    assert_eq!(skill_mention_candidates(&state, "re"), ["review"]);
    let _ = update(&mut state, Message::SkillMentionPick("review".to_string()));
    assert_eq!(state.chat_input, "帮我 $review ");
    assert!(state.llm.is_none(), "mention 不得依赖模型执行器");
    assert!(state.chat_last.is_none(), "mention 不产生对话输出");

    // 空前缀列出全部（有界）；非 mention 输入不触发。
    assert_eq!(skill_mention_query("帮我 $"), Some(""));
    assert_eq!(skill_mention_candidates(&state, "").len(), 2);
    assert_eq!(skill_mention_query("普通提示"), None);

    // 上游 chat-input-yen-skill-alias：`¥`／`￥` 作为 `$` 触发别名，手输字符不被改写，
    // 选择候选后统一落成 `$skill` mention。
    assert_eq!(skill_mention_query("帮我 ¥re"), Some("re"));
    assert_eq!(skill_mention_query("￥"), Some(""));
    state.chat_input = "帮我 ￥re".to_string();
    let _ = update(&mut state, Message::SkillMentionPick("review".to_string()));
    assert_eq!(state.chat_input, "帮我 $review ");

    // 历史 `$` 不在末尾时只追加，不误替换。
    let mut input = "$alpha 再写".to_string();
    apply_skill_mention(&mut input, "review");
    assert_eq!(input, "$alpha 再写 $review ");
}

/// z.M.082／FR-811：`#` 会话 mention 选择器按标题/ID 过滤，只插入标题，不发模型。
#[test]
fn session_mention_picker_filters_and_inserts_without_model_call() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let row = |id: &str, title: &str| whcode_app::view_source::SessionRow {
        id: id.to_string(),
        title: title.to_string(),
        stage: String::new(),
        status: String::new(),
        archived: false,
        created_at_ms: 0,
        last_active_at_ms: 0,
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
    };
    state.all_sessions = vec![row("S-1", "重构登录"), row("S-2", "部署脚本")];
    state.chat_input = "参考 #登".to_string();
    assert_eq!(session_mention_query(&state.chat_input), Some("登"));
    assert_eq!(
        session_mention_candidates(&state, "登"),
        [("重构登录".to_string(), "S-1".to_string())]
    );
    let _ = update(
        &mut state,
        Message::SessionMentionPick("重构登录".to_string()),
    );
    assert_eq!(state.chat_input, "参考 #重构登录 ");
    assert!(state.llm.is_none(), "mention 不得依赖模型执行器");
    assert!(state.chat_last.is_none(), "mention 不产生对话输出");

    // 空前缀列出全部（有界）；非 mention 输入不触发；按 ID 也可命中。
    assert_eq!(session_mention_query("参考 #"), Some(""));
    assert_eq!(session_mention_candidates(&state, "").len(), 2);
    assert_eq!(session_mention_query("普通提示"), None);
    assert_eq!(
        session_mention_candidates(&state, "s-2"),
        [("部署脚本".to_string(), "S-2".to_string())]
    );

    // 历史 `#` 不在末尾时只追加，不误替换。
    let mut input = "#重构登录 再写".to_string();
    apply_session_mention(&mut input, "部署脚本");
    assert_eq!(input, "#重构登录 再写 #部署脚本 ");
}

/// T465／FR-835：Changes 浮层只消费既有快照，开关可逆，超限行按常量截断。
#[test]
fn changes_panel_toggles_and_renders_bounded_snapshot() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.file_changes = Some(
        (0..CHANGES_PANEL_ROWS + 2)
            .map(|index| (format!("f{index}.md"), 1))
            .collect(),
    );
    state.side_diff = (0..CHANGES_GIT_ROWS + 1)
        .map(|index| whcode_app::view_source::DiffLine {
            marker: '+',
            text: format!("line {index}"),
        })
        .collect();
    assert!(!state.changes_open, "默认收起");
    let _ = update(&mut state, Message::ChangesToggle);
    assert!(state.changes_open);
    // 渲染只读快照：不触库、不 panic；文件与 Git 行都按上限截断。
    let _ = chat_panel(&state);
    let _ = update(&mut state, Message::ChangesClose);
    assert!(!state.changes_open, "关闭可逆");
}

/// T465／FR-835：变更行可系统打开与复制引用；未接入预览器时显式提示，
/// 不静默成功。
#[test]
fn changes_rows_open_in_system_and_copy_reference() {
    use std::cell::Cell;
    struct CountingOpener(Rc<Cell<usize>>);
    impl FilePreviewer for CountingOpener {
        fn preview(&self, _path: &str, _max: usize) -> Result<FilePreview, WhError> {
            Err(WhError::invalid_state("测试不提供预览"))
        }
        fn open(&self, _path: &str) -> Result<(), WhError> {
            self.0.set(self.0.get() + 1);
            Ok(())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let opened = Rc::new(Cell::new(0));
    state.file_previewer = Some(Rc::new(CountingOpener(Rc::clone(&opened))));

    let _ = update(&mut state, Message::ChangesOpenFile("a.md".to_string()));
    assert_eq!(opened.get(), 1, "打开交给装配根，不由 GUI 读文件");
    assert!(
        state
            .op_feedback
            .as_deref()
            .is_some_and(|text| text.contains("已打开")),
        "打开成功有可读反馈"
    );

    let _ = update(&mut state, Message::ChangesCopyPath("a.md".to_string()));
    assert!(
        state
            .op_feedback
            .as_deref()
            .is_some_and(|text| text.contains("已复制路径")),
        "复制引用有可读反馈"
    );

    state.file_previewer = None;
    let _ = update(&mut state, Message::ChangesOpenFile("a.md".to_string()));
    assert!(
        state
            .op_feedback
            .as_deref()
            .is_some_and(|text| text.contains("未接入")),
        "未接入预览器必须显式提示"
    );
}

/// T465／FR-835：顶栏状态来自执行器快照；未接线与非 Git 都显式，不冒充零变更。
#[test]
fn workspace_status_refresh_reads_executor_and_marks_non_repo() {
    struct StatusExecutor(whcode_app::workspace::WorkspaceStatus);
    impl CommandExecutor for StatusExecutor {
        fn execute(
            &self,
            _command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            Err(WhError::invalid_state("测试不执行写命令"))
        }
        fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
            Ok(self.0.clone())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let status = whcode_app::workspace::WorkspaceStatus {
        root: "D:/ws".to_string(),
        is_repository: true,
        branch: Some("main".to_string()),
        staged: 1,
        unstaged: 2,
        untracked: 3,
        entries: Vec::new(),
    };
    state.executor = Some(Rc::new(StatusExecutor(status)));
    let _ = update(&mut state, Message::WorkspaceStatusRefresh);
    let view = state.workspace_status.as_ref().expect("状态已取得");
    assert_eq!(view.branch.as_deref(), Some("main"));
    assert_eq!(view.changed(), 6, "计数口径：已暂存＋未暂存＋未跟踪");
    assert!(state.workspace_status_error.is_none());

    let non_repo = whcode_app::workspace::WorkspaceStatus::not_a_repository("D:/plain");
    state.executor = Some(Rc::new(StatusExecutor(non_repo)));
    let _ = update(&mut state, Message::WorkspaceStatusRefresh);
    assert!(
        state
            .workspace_status
            .as_ref()
            .is_some_and(|view| !view.is_repository),
        "非 Git 工作区是显式空态"
    );

    state.executor = None;
    let _ = update(&mut state, Message::WorkspaceStatusRefresh);
    assert!(state.workspace_status.is_none());
    assert!(
        state
            .workspace_status_error
            .as_deref()
            .is_some_and(|error| error.contains("不可用")),
        "未接线必须显式失败"
    );
}

/// T465 续：Git 浮层可开可关；首次打开时若无快照会显式读取一次。
#[test]
fn git_panel_toggles_and_reads_status_when_missing() {
    struct StatusExecutor(whcode_app::workspace::WorkspaceStatus);
    impl CommandExecutor for StatusExecutor {
        fn execute(
            &self,
            _command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            Err(WhError::invalid_state("测试不执行写命令"))
        }
        fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
            Ok(self.0.clone())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let status = whcode_app::workspace::WorkspaceStatus {
        root: "D:/ws".to_string(),
        is_repository: true,
        branch: Some("main".to_string()),
        staged: 1,
        unstaged: 0,
        untracked: 1,
        entries: vec![
            whcode_app::workspace::GitEntry {
                path: "src/app.rs".to_string(),
                index: '.',
                worktree: 'M',
                conflicted: false,
                orig_path: None,
            },
            whcode_app::workspace::GitEntry {
                path: "new.rs".to_string(),
                index: '?',
                worktree: '?',
                conflicted: false,
                orig_path: None,
            },
        ],
    };
    state.executor = Some(Rc::new(StatusExecutor(status)));
    assert!(!state.git_open, "默认收起");

    let _ = update(&mut state, Message::GitToggle);
    assert!(state.git_open, "打开");
    assert!(state.workspace_status.is_some(), "首次打开读取状态");
    let _ = view(&state);

    let _ = update(&mut state, Message::GitClose);
    assert!(!state.git_open, "关闭可逆");
    let _ = update(&mut state, Message::GitToggle);
    assert!(state.git_open, "再次打开");
}

/// T465／FR-835：暂存与提交都经执行器；提交需先校验确认，改输入撤销确认。
#[test]
fn git_stage_and_commit_go_through_executor_with_confirmation() {
    use std::cell::RefCell;

    struct GitExecutor {
        staged: RefCell<Vec<(String, bool)>>,
        committed: RefCell<Vec<String>>,
        status_reads: RefCell<usize>,
    }
    impl CommandExecutor for GitExecutor {
        fn execute(
            &self,
            _command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            Err(WhError::invalid_state("测试不执行写命令"))
        }
        fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
            *self.status_reads.borrow_mut() += 1;
            Ok(whcode_app::workspace::WorkspaceStatus {
                root: "D:/ws".to_string(),
                is_repository: true,
                branch: Some("main".to_string()),
                staged: 1,
                unstaged: 0,
                untracked: 0,
                entries: vec![whcode_app::workspace::GitEntry {
                    path: "src/app.rs".to_string(),
                    index: 'M',
                    worktree: '.',
                    conflicted: false,
                    orig_path: None,
                }],
            })
        }
        fn git_stage(
            &self,
            paths: &[String],
            stage: bool,
        ) -> Result<whcode_app::workspace::StageOutcome, WhError> {
            for path in paths {
                self.staged.borrow_mut().push((path.clone(), stage));
            }
            Ok(whcode_app::workspace::StageOutcome {
                staged: stage,
                paths: paths.to_vec(),
            })
        }
        fn git_commit(
            &self,
            message: &str,
        ) -> Result<whcode_app::workspace::CommitOutcome, WhError> {
            self.committed.borrow_mut().push(message.to_string());
            Ok(whcode_app::workspace::CommitOutcome {
                message: message.to_string(),
                committed: true,
            })
        }
    }
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let executor = Rc::new(GitExecutor {
        staged: RefCell::new(Vec::new()),
        committed: RefCell::new(Vec::new()),
        status_reads: RefCell::new(0),
    });
    state.executor = Some(executor.clone());
    state.workspace_status = Some(whcode_app::workspace::WorkspaceStatus {
        root: "D:/ws".to_string(),
        is_repository: true,
        branch: Some("main".to_string()),
        staged: 0,
        unstaged: 1,
        untracked: 0,
        entries: vec![whcode_app::workspace::GitEntry {
            path: "src/app.rs".to_string(),
            index: '.',
            worktree: 'M',
            conflicted: false,
            orig_path: None,
        }],
    });
    state.git_open = true;
    let _ = view(&state);

    let _ = update(
        &mut state,
        Message::GitStageToggle {
            path: "src/app.rs".to_string(),
            stage: true,
        },
    );
    assert_eq!(
        executor.staged.borrow().as_slice(),
        [("src/app.rs".to_string(), true)]
    );
    assert!(state.git_write_status.is_some(), "暂存结果可读");
    // 刷新有界：一次写动作触发恰好一次状态读取（无定时器、无重复刷新），
    // 顶栏计数与条目来自同一快照（changed = staged + unstaged + untracked）。
    assert_eq!(*executor.status_reads.borrow(), 1, "暂存后只刷新一次");
    let refreshed = state.workspace_status.as_ref().expect("刷新后状态在");
    assert_eq!(
        refreshed.changed(),
        refreshed.staged + refreshed.unstaged + refreshed.untracked,
        "计数口径一致"
    );
    assert_eq!(
        refreshed.changed(),
        refreshed.entries.len(),
        "计数与条目一致"
    );

    // 空说明不进入确认态。
    let _ = update(
        &mut state,
        Message::GitCommitInputChanged("   ".to_string()),
    );
    let _ = update(&mut state, Message::GitCommitPrepare);
    assert!(state.git_commit_confirm.is_none());
    assert!(state.git_write_status.is_some(), "空说明必须显式拒绝");

    let _ = update(
        &mut state,
        Message::GitCommitInputChanged("修复暂存写面".to_string()),
    );
    let _ = update(&mut state, Message::GitCommitPrepare);
    assert_eq!(
        state.git_commit_confirm.as_deref(),
        Some("修复暂存写面"),
        "校验后进入确认态"
    );
    // 改输入即撤销确认。
    let _ = update(&mut state, Message::GitCommitInputChanged("改".to_string()));
    assert!(state.git_commit_confirm.is_none());

    let _ = update(
        &mut state,
        Message::GitCommitInputChanged("修复暂存写面".to_string()),
    );
    let _ = update(&mut state, Message::GitCommitPrepare);
    let _ = update(&mut state, Message::GitCommitConfirm);
    assert_eq!(
        executor.committed.borrow().as_slice(),
        ["修复暂存写面".to_string()]
    );
    assert!(state.git_commit_message.is_empty(), "提交后清空输入");
    assert!(state.git_commit_confirm.is_none());
    assert_eq!(*executor.status_reads.borrow(), 2, "提交后只刷新一次");
    assert!(
        state
            .git_write_status
            .as_deref()
            .is_some_and(|text| !text.is_empty()),
        "提交结果可读"
    );
}

/// T465／FR-835：长路径显示保留尾部且不改变判定。
#[test]
fn short_path_keeps_tail_and_bounds_display() {
    assert_eq!(short_path("D:/ws"), "D:/ws");
    let long = format!("D:/{}/tail", "x".repeat(200));
    let shown = short_path(&long);
    assert!(shown.chars().count() <= 81, "显示有界");
    assert!(shown.starts_with('…') && shown.ends_with("tail"));
}

/// T470／FR-840：子代理三态刷新与恢复默认都显式；未接入不得冒充全默认。
#[test]
fn subagent_settings_refresh_and_reset_are_explicit() {
    use std::cell::{Cell, RefCell};
    struct StubSource {
        rows: RefCell<Vec<SubagentModelRow>>,
        resets: Cell<usize>,
    }
    impl SubagentModelSource for StubSource {
        fn rows(&self) -> Result<Vec<SubagentModelRow>, WhError> {
            Ok(self.rows.borrow().clone())
        }
        fn reset(&self) -> Result<(), WhError> {
            self.resets.set(self.resets.get() + 1);
            self.rows.borrow_mut().clear();
            Ok(())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let stub = Rc::new(StubSource {
        rows: RefCell::new(vec![
            SubagentModelRow {
                agent: "general-purpose".to_string(),
                state: SubagentModelState::InheritParent,
            },
            SubagentModelRow {
                agent: "Explore".to_string(),
                state: SubagentModelState::Explicit {
                    provider: "zai".to_string(),
                    model: "GLM-5.4".to_string(),
                    thought: Some("high".to_string()),
                },
            },
        ]),
        resets: Cell::new(0),
    });
    state.subagent_source = Some(stub.clone());
    let _ = update(&mut state, Message::SubagentRefresh);
    assert_eq!(
        state.subagent_rows.as_ref().map(Vec::len),
        Some(2),
        "三态行来自来源"
    );
    assert_eq!(
        state.subagent_rows.as_ref().and_then(|rows| rows.first()),
        Some(&SubagentModelRow {
            agent: "general-purpose".to_string(),
            state: SubagentModelState::InheritParent,
        })
    );

    let _ = update(&mut state, Message::SubagentReset);
    assert_eq!(stub.resets.get(), 1, "恢复默认由来源执行");
    assert!(
        state
            .subagent_status
            .as_deref()
            .is_some_and(|text| text.contains("已恢复全部默认")),
        "重置有可读反馈"
    );
    assert_eq!(
        state.subagent_rows.as_ref().map(Vec::len),
        Some(0),
        "重置后回读为空（来源语义）"
    );

    state.subagent_source = None;
    let _ = update(&mut state, Message::SubagentRefresh);
    assert!(state.subagent_rows.is_none());
    assert!(
        state
            .subagent_status
            .as_deref()
            .is_some_and(|text| text.contains("未接入")),
        "未接线必须显式"
    );
}

/// T470／FR-840：三态编辑——即时切换（默认／跟随）与指定模型表单都由来源写入，
/// 成功后回读，空标识显式报错，取消可逆。
#[test]
fn subagent_three_state_edit_writes_through_source() {
    use std::cell::{Cell, RefCell};
    struct EditSource {
        rows: RefCell<Vec<SubagentModelRow>>,
        log: RefCell<Vec<String>>,
        fail_explicit: Cell<bool>,
    }
    impl SubagentModelSource for EditSource {
        fn rows(&self) -> Result<Vec<SubagentModelRow>, WhError> {
            Ok(self.rows.borrow().clone())
        }
        fn reset(&self) -> Result<(), WhError> {
            self.rows.borrow_mut().clear();
            Ok(())
        }
        fn set_default(&self, agent: &str) -> Result<(), WhError> {
            self.log.borrow_mut().push(format!("default:{agent}"));
            self.rows.borrow_mut().retain(|row| row.agent != agent);
            self.rows.borrow_mut().push(SubagentModelRow {
                agent: agent.to_string(),
                state: SubagentModelState::Default,
            });
            Ok(())
        }
        fn set_inherit_parent(&self, agent: &str) -> Result<(), WhError> {
            self.log.borrow_mut().push(format!("inherit:{agent}"));
            self.rows.borrow_mut().retain(|row| row.agent != agent);
            self.rows.borrow_mut().push(SubagentModelRow {
                agent: agent.to_string(),
                state: SubagentModelState::InheritParent,
            });
            Ok(())
        }
        fn set_explicit(
            &self,
            agent: &str,
            provider: &str,
            model: &str,
            thought: Option<&str>,
        ) -> Result<(), WhError> {
            if self.fail_explicit.get() {
                return Err(WhError::invalid_state("测试拒绝写入"));
            }
            self.log.borrow_mut().push(format!(
                "explicit:{agent}:{provider}:{model}:{}",
                thought.unwrap_or_default()
            ));
            self.rows.borrow_mut().retain(|row| row.agent != agent);
            self.rows.borrow_mut().push(SubagentModelRow {
                agent: agent.to_string(),
                state: SubagentModelState::Explicit {
                    provider: provider.to_string(),
                    model: model.to_string(),
                    thought: thought.map(str::to_string),
                },
            });
            Ok(())
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let edit = Rc::new(EditSource {
        rows: RefCell::new(vec![SubagentModelRow {
            agent: "general-purpose".to_string(),
            state: SubagentModelState::InheritParent,
        }]),
        log: RefCell::new(Vec::new()),
        fail_explicit: Cell::new(false),
    });
    state.subagent_source = Some(edit.clone());
    let _ = update(&mut state, Message::SubagentRefresh);

    // 即时切到默认：来源写入并回读为默认态。
    let _ = update(
        &mut state,
        Message::SubagentSetDefault("general-purpose".to_string()),
    );
    assert_eq!(
        edit.log.borrow().last().map(String::as_str),
        Some("default:general-purpose")
    );
    assert_eq!(
        state.subagent_rows.as_ref().and_then(|rows| rows.first()),
        Some(&SubagentModelRow {
            agent: "general-purpose".to_string(),
            state: SubagentModelState::Default,
        }),
        "写入后回读默认态"
    );

    // 即时切到跟随主模型。
    let _ = update(
        &mut state,
        Message::SubagentSetInherit("general-purpose".to_string()),
    );
    assert_eq!(
        edit.log.borrow().last().map(String::as_str),
        Some("inherit:general-purpose")
    );

    // 打开指定模型表单：非指定态不带预填值。
    let _ = update(
        &mut state,
        Message::SubagentFormOpen("general-purpose".to_string()),
    );
    let form = state.subagent_form.as_ref().expect("表单已打开");
    assert_eq!(form.agent, "general-purpose");
    assert!(form.provider.is_empty() && form.model.is_empty() && form.thought.is_empty());

    // 填写后保存：来源收到去空思考档位。
    let _ = update(
        &mut state,
        Message::SubagentFormField(SubagentFormField::Provider, "zai".to_string()),
    );
    let _ = update(
        &mut state,
        Message::SubagentFormField(SubagentFormField::Model, "GLM-5.4".to_string()),
    );
    let _ = update(
        &mut state,
        Message::SubagentFormField(SubagentFormField::Thought, "  ".to_string()),
    );
    let _ = update(&mut state, Message::SubagentFormSave);
    assert_eq!(
        edit.log.borrow().last().map(String::as_str),
        Some("explicit:general-purpose:zai:GLM-5.4:"),
        "空白思考档位按 None 传给来源"
    );
    assert!(state.subagent_form.is_none(), "保存成功后关闭表单");

    // 重开指定模型表单：预填既有值。
    let _ = update(
        &mut state,
        Message::SubagentFormOpen("general-purpose".to_string()),
    );
    let form = state.subagent_form.as_ref().expect("表单已打开");
    assert_eq!(form.provider, "zai");
    assert_eq!(form.model, "GLM-5.4");
    assert!(form.thought.is_empty(), "无思考档位则预填空");

    // 空标识显式报错，不落来源、不关闭表单。
    let calls_before = edit.log.borrow().len();
    state.subagent_form = Some(SubagentForm {
        agent: "general-purpose".to_string(),
        provider: "  ".to_string(),
        model: "GLM-5.4".to_string(),
        thought: String::new(),
    });
    let _ = update(&mut state, Message::SubagentFormSave);
    assert_eq!(edit.log.borrow().len(), calls_before, "空标识不写来源");
    assert!(state.subagent_form.is_some(), "失败不关闭表单");
    assert!(
        state
            .subagent_status
            .as_deref()
            .is_some_and(|text| text.contains("指定模型需要")),
        "空标识必须显式报错"
    );

    // 来源失败：状态显式、表单保留。
    edit.fail_explicit.set(true);
    state.subagent_form = Some(SubagentForm {
        agent: "general-purpose".to_string(),
        provider: "zai".to_string(),
        model: "GLM-5.4".to_string(),
        thought: String::new(),
    });
    let _ = update(&mut state, Message::SubagentFormSave);
    assert!(
        state
            .subagent_status
            .as_deref()
            .is_some_and(|text| text.contains("测试拒绝写入")),
        "来源失败必须显式"
    );
    assert!(state.subagent_form.is_some(), "失败不关闭表单");

    // 取消可逆。
    let _ = update(&mut state, Message::SubagentFormCancel);
    assert!(state.subagent_form.is_none(), "取消关闭表单");
}

fn tool_card(name: &str, state: Option<&str>, error: Option<&str>) -> ToolCard {
    ToolCard {
        tool_call_id: format!("call-{name}"),
        tool_name: name.to_string(),
        exec_id: format!("exec-{name}"),
        state: state.map(str::to_string),
        output: None,
        output_text: None,
        error_code: error.map(str::to_string),
        duration_ms: None,
        diff_expanded: false,
    }
}

/// T462／FR-832：活动计数按状态分列；停止只在详情，不进入胶囊数字。
#[test]
fn activity_summary_counts_states_and_hides_stopped() {
    let cards = vec![
        tool_card("a", None, None),
        tool_card("b", Some("completed"), None),
        tool_card("c", Some("failed"), None),
        tool_card("d", Some("completed"), Some("io_error")),
        tool_card("e", Some("cancelled"), None),
        tool_card("f", Some("timed_out"), None),
    ];
    let summary = activity_summary(&cards);
    assert_eq!(summary.running, 1);
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 3, "failed＋错误码＋timed_out");
    assert_eq!(summary.stopped, 1);
    assert_eq!(summary.primary(), Some(1), "有运行项显示运行数");
    assert!(summary.is_visible());

    let ended = activity_summary(&[
        tool_card("b", Some("completed"), None),
        tool_card("c", Some("failed"), None),
    ]);
    assert_eq!(ended.primary(), Some(2), "无运行项显示已结束数");

    let stopped_only = activity_summary(&[tool_card("e", Some("cancelled"), None)]);
    assert_eq!(stopped_only.primary(), None);
    assert!(!stopped_only.is_visible(), "只有停止项时胶囊隐藏");
}

/// T462／FR-832：胶囊开关可逆，详情渲染只读工具卡快照。
#[test]
fn activity_capsule_toggles_details() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.tool_cards = vec![tool_card("shell", None, None)];
    assert!(!state.activity_open, "默认收起");
    let _ = update(&mut state, Message::ActivityToggle);
    assert!(state.activity_open);
    let _ = chat_panel(&state);
    let _ = update(&mut state, Message::ActivityClose);
    assert!(!state.activity_open, "关闭可逆");
}

/// z.M.107：活动历史目录开关可逆；目录渲染只读子代理运行快照（有界、空态显式）。
#[test]
fn activity_catalog_toggles_and_lists_subagent_runs() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(!state.activity_catalog_open, "默认收起");
    let _ = update(&mut state, Message::ActivityCatalogOpen);
    assert!(state.activity_catalog_open, "入口可展开目录");
    let _ = activity_catalog(&state);
    let _ = update(&mut state, Message::ActivityCatalogClose);
    assert!(!state.activity_catalog_open, "关闭可逆");

    state.panels.subagents = vec![whcode_app::panels::SubagentRunRow {
        exec_id: "exec-1".to_string(),
        state: SubagentState::Ok,
        output_summary: Some("完成".to_string()),
        termination: Some("model_finished".to_string()),
        iterations: Some(2),
        duration_ms: Some(42),
        error_code: None,
    }];
    let _ = activity_catalog(&state);
    // 有界：目录行数不超过 ACTIVITY_CATALOG_ROWS。
    state.panels.subagents = (0..ACTIVITY_CATALOG_ROWS + 5)
        .map(|index| whcode_app::panels::SubagentRunRow {
            exec_id: format!("exec-{index}"),
            state: SubagentState::Running,
            output_summary: None,
            termination: None,
            iterations: None,
            duration_ms: None,
            error_code: None,
        })
        .collect();
    let _ = activity_catalog(&state);
}

/// z.M.089：设置页两栏视图选中剖面只切换右侧目录（不改 composer 剖面）。
#[test]
fn settings_provider_pick_switches_model_catalogue_only() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(state.settings_provider.is_none(), "默认未选");
    let chat_provider_before = state.chat_provider.clone();
    let _ = update(
        &mut state,
        Message::SettingsProviderPick("second".to_string()),
    );
    assert_eq!(state.settings_provider.as_deref(), Some("second"));
    assert_eq!(
        state.chat_provider, chat_provider_before,
        "设置页选剖面不得改 composer 剖面"
    );
}

/// z.G.030：`plan_mode_exit` 审批渲染为计划审批边界卡（通用审批卡对照）。
#[test]
fn plan_exit_approval_renders_boundary_card() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.approval = Some(
        whcode_domain::approval::ApprovalRequest::new(
            "AR-PLAN",
            "TX-1",
            whcode_app::plan::PLAN_MODE_EXIT_RULE,
            "S-1",
            whcode_domain::approval::ApprovalRule::Ask,
            Some("退出计划模式".to_string()),
            1,
        )
        .expect("请求"),
    );
    let _ = chat_panel(&state);
    // 通用审批卡对照：非 plan_mode_exit 工具仍走四态卡。
    state.approval = Some(
        whcode_domain::approval::ApprovalRequest::new(
            "AR-SHELL",
            "TX-2",
            "shell",
            "S-1",
            whcode_domain::approval::ApprovalRule::Ask,
            None,
            2,
        )
        .expect("请求"),
    );
    let _ = chat_panel(&state);
}

/// T462／FR-832：摘要胶囊固定 Goal → Changes → Activity，空类别不占位。
#[test]
fn summary_capsule_labels_keep_order_and_skip_empty() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(summary_capsule_labels(&state).is_empty(), "全空不占位");

    state.snapshot.goal_summary = "目标：对齐".to_string();
    state.todos = Some(whcode_app::todo::TodoView {
        seq: Some(1),
        items: vec![
            whcode_app::todo::TodoEntry {
                content: "写 ADR".to_string(),
                status: "completed".to_string(),
            },
            whcode_app::todo::TodoEntry {
                content: "补测试".to_string(),
                status: "in_progress".to_string(),
            },
        ],
        truncated: false,
    });
    state.file_changes = Some(vec![("a.md".to_string(), 2)]);
    state.tool_cards = vec![tool_card("shell", None, None)];
    let labels = summary_capsule_labels(&state);
    let kinds: Vec<&str> = labels.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        vec!["goal", "todo", "changes", "activity"],
        "顺序固定：Goal → Todo → Changes → Activity"
    );
    assert_eq!(labels[0].1, "目标：对齐");
    assert!(
        labels[1].1.contains("1/2"),
        "Todo 完成计数：{}",
        labels[1].1
    );
    assert!(labels[2].1.contains('1'), "Changes 计数：{}", labels[2].1);

    // 只有停止项时 Activity 不出现，其它类别仍在。
    state.tool_cards = vec![tool_card("shell", Some("cancelled"), None)];
    let kinds: Vec<&str> = summary_capsule_labels(&state)
        .iter()
        .map(|(kind, _)| *kind)
        .collect();
    assert_eq!(kinds, vec!["goal", "todo", "changes"]);
}

/// T462／FR-832：Todo 胶囊可展开／关闭；三态文案走目录，未知状态原样显示。
#[test]
fn todo_capsule_toggles_details_and_labels_statuses() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(!state.todo_open, "默认收起");

    let _ = update(&mut state, Message::TodoToggle);
    assert!(state.todo_open);
    let _ = update(&mut state, Message::TodoClose);
    assert!(!state.todo_open);

    let in_progress = state.texts.resolve("gui.todo.in_progress").to_string();
    assert_eq!(todo_status_label(&state, "in_progress"), in_progress);
    assert_eq!(todo_status_label(&state, "unknown"), "unknown");

    state.todos = Some(whcode_app::todo::TodoView {
        seq: Some(7),
        items: Vec::new(),
        truncated: false,
    });
    assert!(
        summary_capsule_labels(&state)
            .iter()
            .all(|(kind, _)| *kind != "todo"),
        "空清单不占位"
    );
}

/// T464／FR-834：用户消息纯文本渲染，assistant／tool 仍走 markdown。
#[test]
fn history_roles_render_plain_for_user_only() {
    assert_eq!(history_role_kind("user"), HistoryKind::Plain);
    assert_eq!(history_role_kind("assistant"), HistoryKind::Markdown);
    assert_eq!(history_role_kind("tool"), HistoryKind::Markdown);
}

/// FR-814／T443：后台任务详情展开是单任务、可逆的。
#[test]
fn background_detail_expansion_is_single_and_reversible() {
    let mut state = interactive_state(false);
    let _ = update(&mut state, Message::BackgroundExpand("BG-1".to_string()));
    assert_eq!(state.background_expanded.as_deref(), Some("BG-1"));
    let _ = update(&mut state, Message::BackgroundExpand("BG-2".to_string()));
    assert_eq!(
        state.background_expanded.as_deref(),
        Some("BG-2"),
        "同一时刻只展开一个"
    );
    let _ = update(&mut state, Message::BackgroundExpand("BG-2".to_string()));
    assert_eq!(state.background_expanded, None, "再按即收起");
}

/// T442／FR-813：时间线分组九级阶梯，组顺序按阶梯稳定（输入顺序无关），组内保留原索引。
#[test]
fn timeline_task_indexes_groups_by_ladder_order_with_fixed_now() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(0))
        .unwrap_or(0);
    let task = |id: &str, updated: i64| ViewTaskRow {
        id: id.to_string(),
        title: id.to_string(),
        status: "pending".to_string(),
        retry_count: 0,
        parent_id: None,
        updated_at_ms: updated,
    };
    let tasks = vec![
        task("old", now.saturating_sub(400 * 86_400_000)),
        task("future", now + 3_600_000),
        task("today", now),
    ];
    let groups = timeline_task_indexes(&tasks, now, "zh-CN");
    let names: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["today", "older"], "按阶梯序，未来归今天");
    assert_eq!(groups[0].1, vec![1, 2], "today 组按原索引顺序");
    assert_eq!(groups[1].1, vec![0]);
    assert!(
        timeline_task_indexes(&[], now, "zh-CN").is_empty(),
        "空输入无组"
    );
    // 逆序输入：组顺序仍按阶梯稳定。
    let mut reversed = tasks.clone();
    reversed.reverse();
    let reversed_groups = timeline_task_indexes(&reversed, now, "zh-CN");
    let reversed_names: Vec<&str> = reversed_groups
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        reversed_names,
        vec!["today", "older"],
        "输入顺序不影响组顺序"
    );
}

/// z.M.086：自然周起点按 UI 语言（上游 CLDR firstDay 闭集）。
#[test]
fn week_starts_on_sunday_matches_upstream_locale_set() {
    for locale in ["en", "ja", "ko", "pt-BR", "id-ID", "hi"] {
        assert!(week_starts_on_sunday(locale), "{locale} 自然周应从周日开始");
    }
    for locale in [
        "zh-CN", "zh-TW", "ru", "fr", "es", "de", "ar", "ur", "bn", "tr-TR",
    ] {
        assert!(
            !week_starts_on_sunday(locale),
            "{locale} 自然周应从周一开始"
        );
    }
}

/// z.M.086：daysAgo 标签经占位符替换（与 i18n 目录同格式）。
#[test]
fn timeline_days_ago_label_uses_placeholder() {
    let texts = I18n::default();
    assert_eq!(
        texts.resolve_fmt("gui.task.bucket.days_ago", &[("days", "2")]),
        "2 天前"
    );
}

/// FR-814／T443：后台 Bash 标签从注入来源读取，渲染取有界尾部；失败显式。
#[test]
fn background_bash_tab_loads_bounded_rows() {
    struct FakeSource;
    impl BackgroundTaskSource for FakeSource {
        fn tasks(&self) -> Result<Vec<BackgroundTaskRow>, WhError> {
            Ok(vec![BackgroundTaskRow {
                task_id: "BG-1".to_string(),
                status: "running".to_string(),
                exit_code: None,
                output_tail: "一\n二\n三\n四\n五".to_string(),
                truncated: true,
            }])
        }
    }
    struct FailingSource;
    impl BackgroundTaskSource for FailingSource {
        fn tasks(&self) -> Result<Vec<BackgroundTaskRow>, WhError> {
            Err(WhError::internal("不可读".to_string()))
        }
    }
    let mut state = interactive_state(false);
    state.background_source = Some(Rc::new(FakeSource));
    state.load_background_tasks();
    assert_eq!(state.background_tasks.len(), 1);
    assert!(state.background_error.is_none());
    assert_eq!(
        tail_lines(
            &state.background_tasks[0].output_tail,
            SIDE_BACKGROUND_LINES
        ),
        vec!["三", "四", "五"],
        "只保留尾部且有界"
    );

    state.background_source = Some(Rc::new(FailingSource));
    state.load_background_tasks();
    assert!(state.background_tasks.is_empty());
    assert!(state.background_error.is_some(), "失败显式，不伪造空列表");
}

/// T464／FR-834：rail 阈值与条宽山峰。
#[test]
fn rail_visibility_and_peak_widths() {
    assert!(!rail_visible(799.0, 3), "低于 800px 隐藏");
    assert!(rail_visible(800.0, 2), "达阈值且两个 query");
    assert!(!rail_visible(1200.0, 1), "单个 query 不需要导航");
    assert_eq!(rail_bar_width(0, None), 8.0, "无悬停为基准宽");
    assert_eq!(rail_bar_width(3, Some(3)), RAIL_HOT_ZONE);
    assert_eq!(rail_bar_width(2, Some(3)), 20.4);
    assert_eq!(rail_bar_width(4, Some(3)), 20.4);
    assert_eq!(rail_bar_width(1, Some(3)), 15.0);
    assert_eq!(rail_bar_width(0, Some(3)), 8.0, "两级之外回到基准");
}

/// T464／FR-834：query 下标与跳转偏移有界。
#[test]
fn rail_query_indexes_and_offsets() {
    let history = vec![
        ("user".to_string(), "a".to_string()),
        ("assistant".to_string(), "b".to_string()),
        ("user".to_string(), "c".to_string()),
    ];
    assert_eq!(query_indexes(&history), vec![0, 2]);
    assert_eq!(rail_offset(0, 3), 0.0);
    assert!((rail_offset(1, 3) - 1.0 / 3.0).abs() < f32::EPSILON);
    assert!((rail_offset(2, 3) - 2.0 / 3.0).abs() < f32::EPSILON);
    assert_eq!(rail_offset(9, 0), 0.0, "无 query 不除零");
}

/// T464／FR-834：编辑入口预填最后一条用户消息，取消不改历史。
#[test]
fn edit_start_prefills_and_cancel_clears() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.chat_history = vec![
        ("user".to_string(), "旧文本".to_string()),
        ("assistant".to_string(), "回答".to_string()),
    ];
    assert_eq!(user_message(&state.chat_history, 0), Some("旧文本"));
    assert_eq!(user_message(&state.chat_history, 1), None);

    let _ = update(&mut state, Message::EditStart(0));
    assert_eq!(state.editing_user, Some(0));
    assert_eq!(state.chat_input, "旧文本");

    let _ = update(&mut state, Message::EditCancel);
    assert_eq!(state.editing_user, None);
    assert_eq!(state.chat_history.len(), 2, "取消不改历史");
}

/// T464／FR-834：编辑提交先回退到计划边界，再走普通发送。
#[test]
fn edit_submit_rewinds_before_resending() {
    use std::cell::RefCell;

    struct EditSource;
    impl ViewSource for EditSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn edit_plan(
            &self,
            _session_id: &str,
            user_index: usize,
        ) -> Option<whcode_app::edit::EditPlan> {
            (user_index == 0).then(|| whcode_app::edit::EditPlan {
                message_seq: 5,
                rewind_to_seq: 3,
                draft: "旧文本".to_string(),
                original_kind: whcode_app::edit::OriginalInputKind::SendText,
            })
        }
    }
    struct RewindExecutor {
        calls: Rc<RefCell<Vec<FrontendCommand>>>,
    }
    impl CommandExecutor for RewindExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            self.calls.borrow_mut().push(command.clone());
            match command {
                FrontendCommand::SessionRewind { .. } => {
                    Ok(whcode_app::commands::CommandOutcome::SessionRewound(
                        whcode_app::rewind::RewindView {
                            target_seq: Some(3),
                            rewind_seq: Some(4),
                        },
                    ))
                }
                _ => Err(WhError::invalid_state("测试只接受回退命令")),
            }
        }
    }

    let llm = std::sync::Arc::new(StubLlm {
        fail: false,
        sent_requests: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        tool_searches: std::sync::Mutex::new(Vec::new()),
    });
    let calls = Rc::new(RefCell::new(Vec::new()));
    let executor: Rc<dyn CommandExecutor> = Rc::new(RewindExecutor {
        calls: Rc::clone(&calls),
    });
    let mut state = State::new(
        Rc::new(whcode_app::view_source::EmptyViewSource),
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        Some(llm),
    );
    state.session_ids = vec!["S-1".to_string()];
    state.selected = Some(0);
    state.source = Rc::new(EditSource);
    state.chat_history = vec![
        ("user".to_string(), "旧文本".to_string()),
        ("assistant".to_string(), "回答".to_string()),
    ];
    let _ = update(&mut state, Message::EditStart(0));
    let _ = update(&mut state, Message::ChatSubmit);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1, "只发一条回退命令");
    assert!(matches!(
        calls[0],
        FrontendCommand::SessionRewind { to_seq: 3, .. }
    ));
    assert_eq!(state.editing_user, None, "回退成功后退出编辑态");
}

/// T463／FR-833：勾选“同时重置文件”时编辑提交走装配根的 `edit_replace`，
/// 未勾选时保持回退命令；切换可逆、发送前自动复位。
#[test]
fn edit_submit_resets_files_only_when_toggled() {
    use std::cell::RefCell;

    struct ResetExecutor {
        calls: Rc<RefCell<Vec<String>>>,
    }
    impl CommandExecutor for ResetExecutor {
        fn execute(
            &self,
            command: FrontendCommand,
        ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
            match command {
                FrontendCommand::SessionRewind { .. } => {
                    self.calls.borrow_mut().push("rewind".to_string());
                    Ok(whcode_app::commands::CommandOutcome::SessionRewound(
                        whcode_app::rewind::RewindView {
                            target_seq: Some(3),
                            rewind_seq: Some(4),
                        },
                    ))
                }
                other => {
                    self.calls.borrow_mut().push(format!("command:{other:?}"));
                    Err(WhError::invalid_state("测试只接受回退命令"))
                }
            }
        }
        fn edit_replace(
            &self,
            session_id: &str,
            _message_seq: i64,
            _reset_files: bool,
        ) -> Result<whcode_app::edit::EditApplied, WhError> {
            self.calls
                .borrow_mut()
                .push(format!("edit-replace:{session_id}"));
            Ok(whcode_app::edit::EditApplied {
                rewind: whcode_app::rewind::RewindView {
                    target_seq: Some(3),
                    rewind_seq: Some(5),
                },
                restored_files: 2,
            })
        }
    }

    struct EditSource;
    impl ViewSource for EditSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn edit_plan(
            &self,
            _session_id: &str,
            user_index: usize,
        ) -> Option<whcode_app::edit::EditPlan> {
            (user_index == 0).then(|| whcode_app::edit::EditPlan {
                message_seq: 5,
                rewind_to_seq: 3,
                draft: "旧文本".to_string(),
                original_kind: whcode_app::edit::OriginalInputKind::SendText,
            })
        }
    }

    let calls = Rc::new(RefCell::new(Vec::new()));
    let executor: Rc<dyn CommandExecutor> = Rc::new(ResetExecutor {
        calls: Rc::clone(&calls),
    });
    let mut state = State::new(
        Rc::new(whcode_app::view_source::EmptyViewSource),
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );
    state.session_ids = vec!["S-1".to_string()];
    state.selected = Some(0);
    state.source = Rc::new(EditSource);
    state.chat_history = vec![
        ("user".to_string(), "旧文本".to_string()),
        ("assistant".to_string(), "回答".to_string()),
    ];

    let _ = update(&mut state, Message::EditStart(0));
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(
        calls.borrow().as_slice(),
        &["rewind".to_string()],
        "默认不勾选：只回退对话"
    );
    assert!(!state.edit_reset_files, "发送后复位");
    assert_eq!(state.editing_user, None);

    // 第一次提交后的 `prepare()` 用空视图源刷新目录与历史；第二轮重新填充。
    state.session_ids = vec!["S-1".to_string()];
    state.selected = Some(0);
    state.chat_history = vec![
        ("user".to_string(), "旧文本".to_string()),
        ("assistant".to_string(), "回答".to_string()),
    ];
    let _ = update(&mut state, Message::EditStart(0));
    assert_eq!(state.editing_user, Some(0), "第二次进入编辑态");
    let _ = update(&mut state, Message::EditResetToggle);
    assert!(state.edit_reset_files, "切换可开");
    assert!(!state.turn_running, "编辑期间 turn 未运行");
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(
        state.editing_user, None,
        "编辑提交已执行（未执行则仍停留在编辑态）"
    );
    assert_eq!(
        calls.borrow().as_slice(),
        &["rewind".to_string(), "edit-replace:S-1".to_string()],
        "勾选时走装配根的编辑重置"
    );
    assert!(!state.edit_reset_files, "发送后复位");
}

/// T479：辅助主视图可打开、展开帮助并返回；两视图都走主视图顶栏且可构建。
#[test]
fn aux_view_opens_with_main_header_and_closes() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(state.aux_view.is_none(), "默认是工作区视图");

    let _ = update(
        &mut state,
        Message::OpenAux(main_window::AuxView::Automations),
    );
    assert_eq!(state.aux_view, Some(main_window::AuxView::Automations));
    let _ = view(&state);

    let _ = update(&mut state, Message::AuxHelpToggle);
    assert!(state.aux_help, "帮助提示可展开");
    let _ = view(&state);

    let _ = update(&mut state, Message::CloseAux);
    assert!(state.aux_view.is_none(), "返回工作区视图");
    assert!(!state.aux_help, "返回时帮助提示复位");
    let _ = view(&state);
}

/// T479：选择工作区视图或会话都会离开辅助主视图，避免顶栏与正文错位。
#[test]
fn selecting_workspace_view_leaves_aux_view() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let _ = update(
        &mut state,
        Message::OpenAux(main_window::AuxView::Marketplace),
    );
    assert_eq!(state.aux_view, Some(main_window::AuxView::Marketplace));
    let _ = update(&mut state, Message::SelectView(ViewId::Chat));
    assert!(state.aux_view.is_none());
}

/// T474／FR-844：分享预检→确认两段式；取消清空且不导出。
#[test]
fn share_plan_then_confirm_exports_and_cancel_clears() {
    use std::cell::RefCell;
    struct StubShare {
        exports: RefCell<Vec<String>>,
    }
    impl ShareSource for StubShare {
        fn plan(&self, session_id: &str) -> Result<whcode_app::share::SharePlan, WhError> {
            Ok(whcode_app::share::SharePlan {
                session_id: session_id.to_string(),
                events: 2,
                tasks: 1,
                truncated: false,
                degraded: whcode_app::share::ShareIssueSummary::default(),
                confirmation: "token-1".to_string(),
            })
        }
        fn export(
            &self,
            _session_id: &str,
            out: &str,
            confirmation: &str,
        ) -> Result<whcode_app::share::ShareExport, WhError> {
            assert_eq!(confirmation, "token-1", "确认令牌原样回传");
            self.exports.borrow_mut().push(out.to_string());
            Ok(whcode_app::share::ShareExport {
                path: out.to_string(),
                sha256: "abc".to_string(),
                bytes: 1,
                events: 2,
                tasks: 1,
                truncated: false,
                redacted: true,
                trace_level: "redacted".to_string(),
                degraded: 0,
            })
        }
        fn plan_revoke(&self, out: &str) -> Result<whcode_app::share::ShareRevokePlan, WhError> {
            Ok(whcode_app::share::ShareRevokePlan {
                path: out.to_string(),
                bytes: 1,
                confirmation: "revoke-1".to_string(),
            })
        }
        fn revoke(
            &self,
            out: &str,
            confirmation: &str,
        ) -> Result<whcode_app::share::ShareRevoke, WhError> {
            assert_eq!(confirmation, "revoke-1", "撤销令牌原样回传");
            Ok(whcode_app::share::ShareRevoke {
                path: out.to_string(),
                bytes: 1,
            })
        }
    }

    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let share = Rc::new(StubShare {
        exports: RefCell::new(Vec::new()),
    });
    state.share_source = Some(share.clone());
    state.selected = Some(0);

    let _ = update(&mut state, Message::SharePlanStart);
    let plan = state.share_plan.as_ref().expect("预检结果");
    assert_eq!(plan.events, 2);
    assert!(state.share_status.is_none());
    let _ = view(&state);

    let _ = update(&mut state, Message::ShareCancel);
    assert!(state.share_plan.is_none(), "取消清空");
    assert!(share.exports.borrow().is_empty(), "取消不导出");

    let _ = update(&mut state, Message::SharePlanStart);
    let _ = update(&mut state, Message::ShareConfirm);
    assert!(state.share_plan.is_none(), "确认后清空");
    assert_eq!(share.exports.borrow().len(), 1, "确认后导出一次");
    assert!(
        state
            .share_status
            .as_deref()
            .is_some_and(|text| text.contains("abc")),
        "导出结果可读"
    );

    // 撤销两段式（T474）：预检不删除；确认后清空状态并给出结果。
    let _ = update(&mut state, Message::ShareRevokeStart);
    let revoke = state.share_revoke.as_ref().expect("撤销预检");
    assert_eq!(revoke.bytes, 1);
    let _ = view(&state);
    let _ = update(&mut state, Message::ShareRevokeConfirm);
    assert!(state.share_revoke.is_none(), "确认后清空撤销状态");
    assert!(state.share_last_out.is_none(), "撤销后不再提供入口");
    assert!(
        state
            .share_status
            .as_deref()
            .is_some_and(|text| !text.is_empty()),
        "撤销结果可读"
    );
}

/// T479：侧栏收起后主视图顶栏安全区生效，切换可逆且视图可构建。
#[test]
fn sidebar_toggle_syncs_safe_area_and_is_reversible() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(!state.sidebar_collapsed, "默认展开");
    assert_eq!(
        main_window::leading_inset(state.main_chrome.sidebar_collapsed),
        0.0
    );

    let _ = update(&mut state, Message::SidebarToggle);
    assert!(state.sidebar_collapsed, "收起");
    assert_eq!(
        main_window::leading_inset(state.main_chrome.sidebar_collapsed),
        main_window::TOP_OVERLAY_WIDTH,
        "收起时顶栏让出安全区"
    );
    let _ = view(&state);

    let _ = update(&mut state, Message::SidebarToggle);
    assert!(!state.sidebar_collapsed, "展开可逆");
    assert_eq!(
        main_window::leading_inset(state.main_chrome.sidebar_collapsed),
        0.0
    );
}

/// T465：二级顶栏返回项目视图——清除选中并回到会话列表，视图可重建。
#[test]
fn project_subheader_returns_to_sessions() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    state.view = ViewId::Chat;
    let _ = view(&state);

    let _ = update(&mut state, Message::BackToProject);
    assert!(state.selected.is_none(), "返回项目后不保留选中");
    assert_eq!(state.view, ViewId::Sessions);
    let _ = view(&state);
}

/// z.M.110：二级顶栏含任务名（选中会话标题）作主标题、项目名作次级；无选中会话时
/// 任务名回落新会话占位，不伪造任务名。
#[test]
fn project_subheader_shows_task_name_as_primary() {
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    state.view = ViewId::Chat;
    state.prepare();
    let (task, _project, view_name) = project_subheader_text(&state);
    assert_eq!(task, "测试会话", "任务名取选中会话标题");
    assert!(!view_name.is_empty(), "视图名非空");
    // 无选中会话：任务名回落新会话占位，不伪造任务名。
    state.selected = None;
    let (task_none, _, _) = project_subheader_text(&state);
    assert_eq!(task_none, state.texts.resolve("gui.chat.new"));
    // 二级顶栏在选中会话时确实渲染（含任务名）。
    let _ = view(&state);
}

/// z.M.084 测试用：记录 prompt 历史读写的内存存储（可注入读取／写入失败）。
struct HistoryRecordingStore {
    loaded: Vec<String>,
    fail_load: bool,
    fail_save: bool,
    saved: std::cell::RefCell<Vec<Vec<String>>>,
}

impl SettingsStore for HistoryRecordingStore {
    fn load(&self) -> Result<UiPreferences, WhError> {
        Ok(UiPreferences::default())
    }
    fn save(&self, _preferences: &UiPreferences) -> Result<(), WhError> {
        Ok(())
    }
    fn load_prompt_history(&self) -> Result<Vec<String>, WhError> {
        if self.fail_load {
            return Err(WhError::invalid_state("历史读取失败"));
        }
        Ok(self.loaded.clone())
    }
    fn save_prompt_history(&self, entries: &[String]) -> Result<(), WhError> {
        if self.fail_save {
            return Err(WhError::invalid_state("历史写入失败"));
        }
        self.saved.borrow_mut().push(entries.to_vec());
        Ok(())
    }
}

fn history_store(loaded: Vec<String>) -> Rc<HistoryRecordingStore> {
    Rc::new(HistoryRecordingStore {
        loaded,
        fail_load: false,
        fail_save: false,
        saved: std::cell::RefCell::new(Vec::new()),
    })
}

/// z.M.084／FR-811：连续重复（trim 后相同）不追加、非连续重复保留、空串忽略、
/// 上限 30 条丢最旧；每次实际追加即落盘。
#[test]
fn prompt_history_push_dedupes_consecutive_bounds_and_persists() {
    let mut state = interactive_state(false);
    let store = history_store(Vec::new());
    state.settings = Some(store.clone());

    prompt_history_push(&mut state, "  A  ");
    prompt_history_push(&mut state, "A");
    prompt_history_push(&mut state, "   ");
    prompt_history_push(&mut state, "B");
    prompt_history_push(&mut state, "A");
    assert_eq!(
        state.prompt_history,
        vec!["A".to_string(), "B".to_string(), "A".to_string()],
        "连续重复跳过、空串忽略、非连续重复保留"
    );
    assert_eq!(
        store.saved.borrow().last().map(Vec::as_slice),
        Some(["A".to_string(), "B".to_string(), "A".to_string()].as_slice()),
        "追加后落盘内容与内存一致"
    );

    let before = store.saved.borrow().len();
    prompt_history_push(&mut state, "A");
    assert_eq!(store.saved.borrow().len(), before, "连续重复不追加也不写盘");

    for index in 0..40 {
        prompt_history_push(&mut state, &format!("P{index}"));
    }
    assert_eq!(
        state.prompt_history.len(),
        PROMPT_HISTORY_LIMIT,
        "有界 30 条"
    );
    assert_eq!(state.prompt_history[0], "P10", "超过上限丢最旧");
    assert_eq!(state.prompt_history[29], "P39");
    assert_eq!(
        store.saved.borrow().last().map(Vec::len),
        Some(PROMPT_HISTORY_LIMIT),
        "落盘同受 30 条上限约束"
    );
}

/// z.M.084／FR-811：↑ 上翻、↓ 下翻、顶部不越界、越过末条恢复进入浏览前的原草稿；
/// 非空草稿不接管 ↑/↓（不破坏光标导航）；面板打开或非对话视图不接管。
#[test]
fn prompt_history_navigation_browses_and_restores_draft() {
    let mut state = interactive_state(false);
    state.prompt_history = vec!["first".to_string(), "second".to_string()];

    // 非空草稿：不接管。
    assert_eq!(state.chat_input, "提示词");
    assert!(!prompt_history_move(&mut state, -1), "非空草稿不接管 ↑");
    assert!(!prompt_history_move(&mut state, 1), "非空草稿不接管 ↓");
    assert_eq!(state.chat_input, "提示词");
    assert!(state.prompt_history_index.is_none());

    // 空输入：↑ 进入最近一条。
    state.chat_input = "   ".to_string();
    assert!(prompt_history_move(&mut state, -1));
    assert_eq!(state.chat_input, "second");
    assert_eq!(state.prompt_history_index, Some(1));
    assert!(prompt_history_move(&mut state, -1));
    assert_eq!(state.chat_input, "first");
    assert!(prompt_history_move(&mut state, -1), "顶部仍消费按键");
    assert_eq!(state.chat_input, "first", "顶部不越界");
    assert_eq!(state.prompt_history_index, Some(0));
    // 下翻回到较新条目，再越过末条恢复原草稿。
    assert!(prompt_history_move(&mut state, 1));
    assert_eq!(state.chat_input, "second");
    assert!(prompt_history_move(&mut state, 1));
    assert_eq!(state.chat_input, "   ", "越过末条恢复原草稿");
    assert!(state.prompt_history_index.is_none(), "恢复后退回非浏览态");

    // 空历史：不接管。
    state.prompt_history.clear();
    state.chat_input.clear();
    assert!(!prompt_history_move(&mut state, -1));

    // 非对话视图或面板打开：不接管。
    state.prompt_history = vec!["only".to_string()];
    state.view = ViewId::Sessions;
    assert!(!prompt_history_move(&mut state, -1));
    state.view = ViewId::Chat;
    state.panels_open = true;
    assert!(!prompt_history_move(&mut state, -1));
    state.panels_open = false;
    assert!(prompt_history_move(&mut state, -1), "回到对话视图后接管");
    assert_eq!(state.chat_input, "only");
}

/// z.M.084／FR-811：PaletteMove 在面板未开时路由到历史导航；面板打开时仍归面板导航。
#[test]
fn prompt_history_arrow_routes_via_palette_move_when_closed() {
    let mut state = interactive_state(false);
    state.prompt_history = vec!["old".to_string()];
    state.chat_input.clear();
    let _ = update(&mut state, Message::PaletteMove(-1));
    assert_eq!(state.chat_input, "old", "面板未开时 ↑ 进历史");
    let _ = update(&mut state, Message::PaletteMove(1));
    assert_eq!(state.chat_input, "", "↓ 越过末条恢复空草稿");

    state.palette.open = true;
    let _ = update(&mut state, Message::PaletteMove(-1));
    assert_eq!(state.chat_input, "", "面板打开时 ↑ 不改输入");
}

/// z.M.084／FR-811：turn 成功完成才写入历史（失败丢弃快照），浏览态在提交时复位；
/// steer 成功同样入历史。
#[test]
fn prompt_history_commits_only_on_successful_turn() {
    let mut state = interactive_state(false);
    let store = history_store(Vec::new());
    state.settings = Some(store.clone());
    state.chat_input = "  hello  ".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(state.turn_running, "提交进入运行态");
    assert_eq!(
        state.pending_prompt_history.as_deref(),
        Some("  hello  "),
        "提交时记录快照"
    );
    assert!(state.prompt_history.is_empty(), "完成前不写入历史");
    let _ = update(&mut state, Message::ChatDone(Ok("done".to_string())));
    assert_eq!(
        state.prompt_history,
        vec!["hello".to_string()],
        "成功完成写入 trim 后正文"
    );
    assert!(state.pending_prompt_history.is_none());
    assert_eq!(store.saved.borrow().len(), 1, "写入后落盘");

    let mut state = interactive_state(true);
    let store = history_store(Vec::new());
    state.settings = Some(store.clone());
    state.chat_input = "will-fail".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert!(state.pending_prompt_history.is_some());
    let _ = update(
        &mut state,
        Message::ChatDone(Err(WhError::invalid_state("失败"))),
    );
    assert!(state.prompt_history.is_empty(), "失败不写入历史");
    assert!(state.pending_prompt_history.is_none(), "失败丢弃快照");
    assert!(store.saved.borrow().is_empty(), "失败不写盘");

    // steer 成功入历史（与 Web 同口径）。
    let mut state = interactive_state(false);
    state.turn_running = true;
    let steer = whcode_app::turn::SteerHandle::new();
    state.steer = Some(steer);
    state.chat_input = "  steer me ".to_string();
    let _ = update(&mut state, Message::ChatSubmit);
    assert_eq!(state.prompt_history, vec!["steer me".to_string()]);
    assert!(state.chat_input.is_empty(), "投喂成功清空输入");
}

/// z.M.084／FR-811：启动加载保留最近 30 条；读取失败显式记 `op_feedback` 且历史为空；
/// 写入失败显式落 `chat_last`（不静默）。
#[test]
fn prompt_history_load_bounds_and_failures_are_visible() {
    let mut state = interactive_state(false);
    let loaded: Vec<String> = (0..35).map(|index| format!("H{index}")).collect();
    let store = history_store(loaded);
    state.settings = Some(store.clone());
    state.load_prompt_history();
    assert_eq!(state.prompt_history.len(), PROMPT_HISTORY_LIMIT);
    assert_eq!(state.prompt_history[0], "H5", "保留最近 30 条");
    assert_eq!(state.prompt_history[29], "H34");

    let failing = Rc::new(HistoryRecordingStore {
        loaded: Vec::new(),
        fail_load: true,
        fail_save: true,
        saved: std::cell::RefCell::new(Vec::new()),
    });
    let mut fresh = interactive_state(false);
    fresh.settings = Some(failing);
    fresh.load_prompt_history();
    assert!(fresh.op_feedback.is_some(), "读取失败显式提示");
    assert!(fresh.prompt_history.is_empty(), "读取失败按空处理");
    prompt_history_push(&mut fresh, "x");
    assert!(
        fresh
            .chat_last
            .as_deref()
            .is_some_and(|line| line.contains("历史写入失败")),
        "写入失败显式落 chat_last"
    );
}

/// z.K.052 测试用：权限模式可注入的执行器（记录写入命令，可注入读取失败）。
struct PermissionModeExecutor {
    mode: std::cell::RefCell<String>,
    fail_read: bool,
    commands: std::cell::RefCell<Vec<String>>,
}

impl CommandExecutor for PermissionModeExecutor {
    fn execute(&self, command: FrontendCommand) -> Result<whcode_app::CommandOutcome, WhError> {
        if let FrontendCommand::SessionPermissionModeSet { mode, .. } = &command {
            self.commands.borrow_mut().push(mode.clone());
            *self.mode.borrow_mut() = mode.clone();
        }
        let mode = self.mode.borrow().clone();
        Ok(whcode_app::CommandOutcome::PermissionModeSet(
            whcode_app::permission_mode::PermissionModeView {
                yolo: mode == "yolo",
                mode,
                seq: None,
            },
        ))
    }

    fn permission_mode(
        &self,
        _session_id: &str,
    ) -> Result<whcode_app::permission_mode::PermissionModeView, WhError> {
        if self.fail_read {
            return Err(WhError::invalid_state("权限模式读取失败"));
        }
        let mode = self.mode.borrow().clone();
        Ok(whcode_app::permission_mode::PermissionModeView {
            yolo: mode == "yolo",
            mode,
            seq: None,
        })
    }
}

/// z.K.052／FR-813：权限模式徽标读当前模式；ask→yolo 先风险确认（确认前不执行），
/// 确认后切换并随读取刷新；yolo→ask 直接收紧、无需确认；运行中点击被拒绝。
#[test]
fn permission_badge_reads_mode_and_toggles_with_confirmation() {
    let executor = Rc::new(PermissionModeExecutor {
        mode: std::cell::RefCell::new("ask".to_string()),
        fail_read: false,
        commands: std::cell::RefCell::new(Vec::new()),
    });
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor.clone()),
        None,
    );
    state.selected = Some(0);
    state.prepare();
    assert_eq!(
        state
            .permission_mode
            .as_ref()
            .map(|view| view.mode.as_str()),
        Some("ask"),
        "徽标读当前模式"
    );
    assert!(state.permission_mode_status.is_none());

    // ask→yolo：提权先进入确认，确认前不执行。
    let _ = update(&mut state, Message::PermissionModeBadge);
    assert!(state.yolo_pending, "提权先进入风险确认");
    assert!(executor.commands.borrow().is_empty(), "确认前不执行");
    let _ = update(&mut state, Message::YoloEnableConfirm);
    assert_eq!(executor.commands.borrow().as_slice(), ["yolo"]);
    assert_eq!(
        state.permission_mode.as_ref().map(|view| view.yolo),
        Some(true),
        "切换后徽标随读取刷新为 yolo"
    );

    // yolo→ask：收紧无需确认，直接执行。
    let _ = update(&mut state, Message::PermissionModeBadge);
    assert!(!state.yolo_pending, "收紧不进入确认");
    assert_eq!(executor.commands.borrow().as_slice(), ["yolo", "ask"]);
    assert_eq!(
        state.permission_mode.as_ref().map(|view| view.yolo),
        Some(false)
    );

    // 运行中点击：拒绝并显式提示，不执行、不进入确认。
    state.turn_running = true;
    let _ = update(&mut state, Message::PermissionModeBadge);
    assert!(!state.yolo_pending);
    assert_eq!(executor.commands.borrow().len(), 2, "运行中不执行");
    assert!(state.op_feedback.is_some(), "运行中点击显式提示");
    state.turn_running = false;

    // 面板可构建（徽标不 panic）。
    let _ = view(&state);
}

/// z.K.052／FR-813：权限模式读取失败显式记录原因（徽标显示失败），不伪造默认模式；
/// 执行器未注入时同样显式提示。
#[test]
fn permission_badge_failure_is_visible() {
    let executor = Rc::new(PermissionModeExecutor {
        mode: std::cell::RefCell::new("ask".to_string()),
        fail_read: true,
        commands: std::cell::RefCell::new(Vec::new()),
    });
    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(
        source,
        I18n::default(),
        GuiTheme::EinkDay,
        Some(executor),
        None,
    );
    state.selected = Some(0);
    state.prepare();
    assert!(state.permission_mode.is_none(), "读取失败不伪造模式");
    assert!(
        state
            .permission_mode_status
            .as_deref()
            .is_some_and(|reason| reason.contains("权限模式读取失败")),
        "读取失败原因显式"
    );
    let _ = view(&state);

    let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.selected = Some(0);
    state.prepare();
    assert!(state.permission_mode.is_none());
    assert!(
        state.permission_mode_status.is_some(),
        "未注入执行器显式提示"
    );
    let _ = view(&state);
}

/// z.M.083／FR-815：`/` 查询只在输入以 `/` 开头且未进参数时成立。
#[test]
fn slash_query_requires_command_prefix() {
    assert_eq!(slash_query("/"), Some(""));
    assert_eq!(slash_query("/go"), Some("go"));
    assert_eq!(slash_query("  /new"), Some("new"));
    assert_eq!(slash_query("/goal status"), None, "进入参数后不接管");
    assert_eq!(slash_query("hello /go"), None);
    assert_eq!(slash_query("$sk"), None);
    assert_eq!(slash_query(""), None);
}

/// z.M.083／FR-815：命令按前缀过滤、目录全量有界；技能与 `$` 面板同源并带描述；
/// 选择命令补 `/name `、选择技能补 `$name `（等价 mention，不发模型）。
#[test]
fn slash_catalog_filters_commands_and_skills() {
    struct SlashSource;
    impl ViewSource for SlashSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
            let mut panels = whcode_app::view_source::PanelsSnapshot::default();
            for (name, description) in [("code-review", "评审变更"), ("alpha", "整理代码")]
            {
                panels.skills.push(whcode_app::panels::SkillRow {
                    name: name.to_string(),
                    description: description.to_string(),
                    path: format!(".whcode/skills/{name}/SKILL.md"),
                    issues: Vec::new(),
                });
            }
            panels
        }
    }
    let mut state = State::new(
        Rc::new(SlashSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );

    assert_eq!(
        slash_command_matches("").len(),
        whcode_app::slash::SLASH_COMMANDS.len(),
        "空查询展示全量有界目录（共享目录 whcode_app::slash 单一事实源）"
    );
    assert_eq!(
        slash_command_matches("go")
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        ["goal"]
    );
    assert!(slash_command_matches("zzz").is_empty());

    let skills = slash_skill_matches(&state, "code");
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].0, "code-review");
    assert_eq!(skills[0].1, "评审变更", "复用技能面板描述");
    assert_eq!(slash_skill_matches(&state, "").len(), 2);

    state.subagent_rows = Some(vec![
        SubagentModelRow {
            agent: "general-purpose".to_string(),
            state: SubagentModelState::Default,
        },
        SubagentModelRow {
            agent: "Explore".to_string(),
            state: SubagentModelState::InheritParent,
        },
    ]);
    assert_eq!(slash_subagent_matches(&state, "ex"), ["Explore"]);
    assert_eq!(slash_subagent_matches(&state, "").len(), 2);

    state.chat_input = "/go".to_string();
    let _ = update(&mut state, Message::SlashPick("goal".to_string()));
    assert_eq!(state.chat_input, "/goal ", "选择命令补全待执行");
    state.chat_input = "/code".to_string();
    let _ = update(
        &mut state,
        Message::SlashSkillPick("code-review".to_string()),
    );
    assert_eq!(state.chat_input, "$code-review ", "技能走 mention 语义");
    assert!(state.llm.is_none(), "候选选择不依赖模型");
    assert!(state.chat_last.is_none());
    let _ = view(&state);
}
