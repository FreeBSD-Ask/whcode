//! 标题栏与窗口外壳测试（z.M.074：无边框自绘标题栏、缩放带、草稿顶栏与内容圆角；
//! z.M.135 消息链接右键菜单）。

use super::*;

/// z.M.135／FR-812：markdown 最小集识别 http(s) 链接（与 Web `markdown.js` 同规则）：
/// 行内码与围栏不识别，尾随句读与不配对右括号剥离，链接段保留原始完整 URL。
#[test]
fn md_project_links_http_outside_code() {
    let lines =
        md_project("见 https://example.com/a?x=1#f。 以及 `https://code.example` 与 ftp://x/y");
    assert_eq!(lines.len(), 1);
    let segs = &lines[0].segs;
    let link = segs
        .iter()
        .find(|seg| seg.link.is_some())
        .expect("应识别到一个 http(s) 链接");
    assert_eq!(link.text, "https://example.com/a?x=1#f");
    assert_eq!(link.link.as_deref(), Some("https://example.com/a?x=1#f"));
    assert!(!link.mono);
    let code = segs.iter().find(|seg| seg.mono).expect("行内码段");
    assert_eq!(code.text, "https://code.example");
    assert!(code.link.is_none(), "行内码内不识别链接");
    assert!(
        segs.iter()
            .all(|seg| seg.link.as_deref() != Some("ftp://x/y")),
        "非 http/https 不识别为链接"
    );
    assert!(
        segs.iter().any(|seg| seg.text == "。 以及 "),
        "被剥离的句读留在普通文本"
    );
    let fenced = md_project("```\nhttps://in.fence/x\n```");
    assert_eq!(fenced.len(), 1);
    assert!(
        fenced[0].segs.iter().all(|seg| seg.link.is_none()),
        "代码围栏不识别链接"
    );
    let parens = md_project("(https://example.com/a_(b))");
    let link = parens[0]
        .segs
        .iter()
        .find(|seg| seg.link.is_some())
        .expect("括号内链接");
    assert_eq!(
        link.text, "https://example.com/a_(b)",
        "配对括号保留、多余右括号剥离"
    );
    assert!(
        parens[0].segs.iter().any(|seg| seg.text == ")"),
        "被剥离的右括号留在普通文本"
    );
}

/// z.M.074／FR-814：标题栏主菜单开关、Esc 关闭与条目执行（与命令面板同一 Effect 路径）。
#[test]
fn caption_menu_toggles_renders_and_runs_palette_effects() {
    let mut state = empty_state();
    assert!(!state.caption_menu_open, "默认关闭");
    state.caption_menu_open = true;
    discard(caption_menu_button(&state));
    discard(caption_menu_overlay(&state));
    // Esc 先关主菜单，不退出应用。
    let _task = update(&mut state, Message::EscapeKey);
    assert!(!state.caption_menu_open, "Esc 关闭主菜单");
    // 条目执行：settings.open → 设置面板打开；菜单自动关闭。
    state.caption_menu_open = true;
    let _task = update(&mut state, Message::CaptionMenuRun("settings.open"));
    assert!(!state.caption_menu_open, "执行条目后菜单关闭");
    assert!(state.panels_open, "与命令面板同一 Effect：打开设置");
    // 未知条目不产生状态变化，也不重开菜单。
    let _task = update(&mut state, Message::CaptionMenuRun("no.such"));
    assert!(!state.caption_menu_open);
    // 每个条目的文案键都能解析（不显示键名）。
    for group in CAPTION_MENU_GROUPS {
        for (id, key) in group {
            assert!(!state.texts.resolve(key).is_empty(), "{id} 文案为空");
        }
    }
}

/// z.M.135：消息链接右键菜单开关可逆（按行兜底）；空链接不打开；Esc 优先关闭菜单。
#[test]
fn link_menu_opens_and_closes_with_links() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(state.link_menu.is_none(), "默认关闭");
    let _task = update(
        &mut state,
        Message::LinkMenuOpen(vec!["https://example.com".to_string()]),
    );
    assert_eq!(state.link_menu.as_ref().map(Vec::len), Some(1));
    discard(link_menu_overlay(&state));
    discard(view(&state));
    let _task = update(&mut state, Message::LinkMenuClose);
    assert!(state.link_menu.is_none(), "关闭可逆");
    // Esc 优先关闭菜单（不退应用）。
    let _task = update(
        &mut state,
        Message::LinkMenuOpen(vec!["https://example.com".to_string()]),
    );
    let _task = update(&mut state, Message::EscapeKey);
    assert!(state.link_menu.is_none(), "Esc 关闭菜单");
    // 空链接列表不打开菜单。
    let _task = update(&mut state, Message::LinkMenuOpen(Vec::new()));
    assert!(state.link_menu.is_none(), "空链接不打开");
}

/// z.M.074／ADR-146 D5：最大化状态回写并驱动内容圆角口径（Windows 11 最大化转直角）。
#[test]
fn window_maximized_updates_chrome_and_content_corner_radius() {
    let mut state = empty_state();
    state.main_chrome.corner_profile = whcode_platform::DesktopCornerProfile::Windows11;
    let rounded = main_window::content_corner_radius(state.main_chrome);
    assert!(rounded > 0.0, "Windows 11 普通窗口保持既有外圆角");

    let _task = update(&mut state, Message::WindowMaximized(true));
    assert!(state.window_maximized);
    assert!(state.main_chrome.window_maximized);
    assert_eq!(main_window::content_corner_radius(state.main_chrome), 0.0);

    let _task = update(&mut state, Message::WindowMaximized(false));
    assert!(!state.window_maximized);
    assert_eq!(
        main_window::content_corner_radius(state.main_chrome),
        rounded
    );
}

/// z.M.074／ADR-146 D2／D3／D4：无边框窗口渲染八向缩放带与草稿轻量顶栏；
/// 缩放带按下／释放与系统菜单消息可派发。
#[test]
fn undecorated_window_renders_resize_bands_and_draft_bar() {
    let mut state = empty_state();
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::Inline);
    assert!(state.main_chrome.shows_window_controls());
    discard(resize_bands());
    discard(draft_drag_bar(&state));
    discard(view(&state));

    let _task = update(
        &mut state,
        Message::WindowResizeStart(iced::window::Direction::NorthWest),
    );
    let _task = update(&mut state, Message::WindowResizeEnd);
    let _task = update(&mut state, Message::WindowSystemMenu);
    // 系统窗控风格不画自绘窗控与缩放带（顶栏仍渲染主菜单入口）。
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::System);
    assert!(!state.main_chrome.shows_window_controls());
    discard(draft_drag_bar(&state));
    discard(view(&state));
}

/// z.M.122：自动化与插件市场主视图共用 48px 顶栏；无边框窗口下含帮助与内联窗控，
/// 侧栏收起时左侧安全区随状态生效。
#[test]
fn aux_main_view_header_has_help_controls_and_safe_leading_area() {
    let mut state = empty_state();
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::Inline);
    assert!(main_window::leading_inset(false) < main_window::leading_inset(true));
    for collapsed in [false, true] {
        state.sidebar_collapsed = collapsed;
        for aux in [
            main_window::AuxView::Automations,
            main_window::AuxView::Marketplace,
        ] {
            discard(crate::panels::main_view_header(&state, aux));
        }
    }
}

/// z.M.074／ADR-146 D3：草稿态渲染 48px 轻量拖拽顶栏（无工作区路径与分支内容）。
#[test]
fn draft_state_uses_lightweight_top_bar() {
    let mut state = empty_state();
    state.draft_active = true;
    discard(view(&state));
}

/// z.M.074／ADR-146 D1—D3：主视图（对话页默认态）在无边框窗口下渲染自绘窗控三按钮与
/// 顶缘拖动带；系统窗控风格（macOS）不渲染自绘窗控。
#[test]
fn main_view_renders_window_controls_and_drag_strip() {
    let mut state = empty_state();
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::Inline);
    assert!(
        state.aux_view.is_none() && !state.draft_active && !state.panels_open,
        "夹具为对话页默认态（走工作区顶栏分支）"
    );
    assert_eq!(
        window_control_buttons(&state).len(),
        3,
        "最小化／最大化／关闭三按钮"
    );
    assert_eq!(
        TOP_DRAG_STRIP_HEIGHT,
        f32::from(SP_2 + SP_5),
        "顶缘拖动带覆盖外层容器内边距与内容面板上内边距"
    );
    assert_eq!(
        TOP_DRAG_STRIP_HEIGHT, CAPTION_BUTTON_HEIGHT,
        "贴边窗控条高度等于顶缘留白高度，不压住工作区内容"
    );
    assert_eq!(
        CAPTION_CLUSTER_WIDTH,
        CAPTION_BUTTON_WIDTH * 4.0 + SPF_0_5 * 3.0,
        "主菜单与三枚窗控同列宽"
    );
    discard(window_drag_strip());
    discard(window_caption_bar(&state));
    discard(view(&state));
    // 系统窗控风格：同一视图仍可构建（不画自绘窗控与拖动带）。
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::System);
    discard(view(&state));
}

/// z.M.074／ADR-146：turn 运行期窗口操作不被冻结门吞掉（拖动／缩放／窗控／系统菜单与
/// 关闭照常派发，最大化状态仍回写，运行态不因此解除）。
#[test]
fn turn_running_keeps_window_actions_reachable() {
    let mut state = empty_state();
    state.main_chrome = main_window::Chrome::desktop(main_window::WindowControls::Inline);
    state.turn_running = true;
    let _task = update(&mut state, Message::WindowDrag);
    let _task = update(
        &mut state,
        Message::WindowResizeStart(iced::window::Direction::NorthWest),
    );
    let _task = update(&mut state, Message::WindowResizeEnd);
    let _task = update(&mut state, Message::WindowSystemMenu);
    let _task = update(&mut state, Message::WindowMinimize);
    let _task = update(&mut state, Message::WindowToggleMaximize);
    let _task = update(&mut state, Message::WindowControlsClose);
    let _task = update(&mut state, Message::WindowClose(iced::window::Id::unique()));
    let _task = update(&mut state, Message::WindowMaximized(true));
    assert!(state.turn_running, "窗口操作不得解除运行态");
    assert!(state.window_maximized, "最大化状态照常回写");
}
