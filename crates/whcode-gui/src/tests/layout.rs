//! 工作区布局与面板宽度测试（z.M.072：分隔条拖拽与变窄自动收起）。

use super::*;

/// FR-814／T443：窗口变窄时自动收起 side pane；放大不自动恢复，手动打开后保持。
#[test]
fn narrowing_window_auto_collapses_side_pane_without_restoring() {
    let mut state = interactive_state(false);
    state.size = iced::Size::new(1400.0, 900.0);
    state.side_pane_open = true;
    // 1400：容器 1384 - (264+12) - (340+12) = 756 ≥ 480：不变。
    let _task = update(&mut state, Message::Resized(iced::Size::new(1200.0, 900.0)));
    assert!(state.side_pane_open, "对话区仍宽，不收起");
    // 1200：556 ≥ 480；再窄到 1000 → 356 < 480：收起。
    let _task = update(&mut state, Message::Resized(iced::Size::new(1000.0, 900.0)));
    assert!(!state.side_pane_open, "变窄且对话区 <480 必须收起");
    // 放大不自动恢复。
    let _task = update(&mut state, Message::Resized(iced::Size::new(1400.0, 900.0)));
    assert!(!state.side_pane_open, "放大不自动恢复（用户手动打开）");
    // 手动打开后在足够宽的窗口保持。
    state.side_pane_open = true;
    let _task = update(&mut state, Message::Resized(iced::Size::new(1300.0, 900.0)));
    assert!(state.side_pane_open, "足够宽时手动打开的面保持");
}

/// z.M.072：侧栏宽度夹紧（最小 264、最大容器宽度一半）与 side pane 宽度夹紧
/// （最小 240、为对话列保留 360 px）。
#[test]
fn panel_width_clamps_follow_upstream_ratios() {
    // 容器宽度 = 窗口宽 - 2×8；1200 → 1184，一半 592。
    assert_eq!(shell_container_width(1200.0), 1184.0);
    assert_eq!(clamp_sidebar_width(100.0, 1184.0), SIDEBAR_MIN_WIDTH);
    assert_eq!(clamp_sidebar_width(400.0, 1184.0), 400.0);
    assert_eq!(clamp_sidebar_width(900.0, 1184.0), 592.0, "上限为容器一半");
    // 窄窗口：容器一半小于 264 时仍保持最小 264（不压缩导航）。
    assert_eq!(clamp_sidebar_width(400.0, 400.0), SIDEBAR_MIN_WIDTH);
    // side pane：1184 - (264+12) - 12 - 360 = 536 上限。
    assert_eq!(side_pane_max_width(1200.0, true, 264.0), 536.0);
    assert_eq!(
        clamp_side_pane_width(100.0, 1200.0, true, 264.0),
        SIDE_PANE_MIN_WIDTH
    );
    assert_eq!(clamp_side_pane_width(900.0, 1200.0, true, 264.0), 536.0);
    // 侧栏收起时可用余量更大：1184 - 12 - 360 = 812。
    assert_eq!(side_pane_max_width(1200.0, false, 264.0), 812.0);
}

/// z.M.072：窗口变窄且对话列 < 360 时自动收起侧栏；放大不自动恢复。
#[test]
fn narrowing_window_auto_collapses_sidebar_below_360() {
    let mut state = interactive_state(false);
    state.size = iced::Size::new(1000.0, 900.0);
    let _task = update(&mut state, Message::Resized(iced::Size::new(900.0, 900.0)));
    assert!(!state.sidebar_collapsed, "对话列 608 ≥ 360 不收起");
    let _task = update(&mut state, Message::Resized(iced::Size::new(700.0, 900.0)));
    assert!(!state.sidebar_collapsed, "对话列 408 ≥ 360 不收起");
    let _task = update(&mut state, Message::Resized(iced::Size::new(640.0, 900.0)));
    assert!(state.sidebar_collapsed, "对话列 348 < 360 必须收起侧栏");
    let _task = update(&mut state, Message::Resized(iced::Size::new(1400.0, 900.0)));
    assert!(state.sidebar_collapsed, "放大不自动恢复（由用户手动展开）");
}

/// z.M.072：拖拽侧栏／side pane 分隔条更新宽度（夹紧）、释放后经 SettingsStore
/// 持久化；RTL 时方向相反。
#[test]
fn pointer_drag_resizes_panels_clamps_and_persists() {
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
    let store = Rc::new(RecordingStore {
        saved: std::cell::RefCell::new(None),
    });
    let mut state = interactive_state(false);
    state.size = iced::Size::new(1200.0, 900.0);
    state.settings = Some(store.clone());
    state.side_pane_open = true;

    // 侧栏：首个移动点只记起点，其后按差值调整；越过容器一半 592 即夹紧。
    let _task = update(&mut state, Message::ResizeStart(ResizeTarget::Sidebar));
    let _task = update(&mut state, Message::ResizeMove(300.0));
    assert_eq!(
        state.sidebar_width, SIDEBAR_MIN_WIDTH,
        "首个移动点只记起点，不改宽度"
    );
    let _task = update(&mut state, Message::ResizeMove(400.0));
    assert_eq!(state.sidebar_width, 364.0, "向右 100 → 364");
    let _task = update(&mut state, Message::ResizeMove(900.0));
    assert_eq!(state.sidebar_width, 592.0, "上限为容器一半 592");
    let _task = update(&mut state, Message::ResizeEnd);
    assert!(state.resize_drag.is_none());
    let saved = (*store.saved.borrow()).expect("释放后已持久化");
    assert_eq!(saved.sidebar_width, Some(592));
    assert_eq!(
        saved.side_pane_width, None,
        "未调整过的 side pane 宽度保存为 None（按默认 45%）"
    );

    // side pane：未调整时按 45% 默认展开（1200 → 面板组 908 × 0.45 = 408.6）；
    // 向左拖变宽，夹紧到为对话列保留 360 px。
    state.sidebar_width = SIDEBAR_MIN_WIDTH;
    let _task = update(&mut state, Message::ResizeStart(ResizeTarget::SidePane));
    let _task = update(&mut state, Message::ResizeMove(500.0));
    let _task = update(&mut state, Message::ResizeMove(400.0));
    let dragged = state.side_pane_width.expect("拖拽后为已调整宽度");
    assert!((dragged - 508.6).abs() < 0.01, "{dragged}");
    let _task = update(&mut state, Message::ResizeMove(0.0));
    assert_eq!(
        state.side_pane_width,
        Some(536.0),
        "为对话列保留 360 px 的上限"
    );
    let _task = update(&mut state, Message::ResizeEnd);
    let saved = (*store.saved.borrow()).expect("释放后已持久化");
    assert_eq!(saved.side_pane_width, Some(536));

    // RTL：侧栏在右侧，向右拖变窄（方向相反）。
    state.texts.locale = "ar".to_string();
    state.sidebar_width = SIDEBAR_MIN_WIDTH;
    let _task = update(&mut state, Message::ResizeStart(ResizeTarget::Sidebar));
    let _task = update(&mut state, Message::ResizeMove(600.0));
    let _task = update(&mut state, Message::ResizeMove(560.0));
    assert_eq!(state.sidebar_width, 304.0, "RTL 向右 40 → 304");
    let _task = update(&mut state, Message::ResizeEnd);
}

/// z.M.072：未保存宽度时 side pane 默认按面板组 45% 展开，并受最小 240／对话列 360 夹紧。
#[test]
fn side_pane_default_width_follows_upstream_ratio() {
    // 1200：面板组 1184 - (264+12) = 908；908 × 0.45 = 408.6。
    let default = default_side_pane_width(1200.0, true, 264.0);
    assert!((default - 408.6).abs() < 0.01, "{default}");
    let mut state = interactive_state(false);
    state.size = iced::Size::new(1200.0, 900.0);
    assert_eq!(state.side_pane_width, None, "未调整前为默认比例");
    assert!((state.effective_side_pane_width() - 408.6).abs() < 0.01);
    // 侧栏收起时面板组更宽，默认比例随之增大：1184 × 0.45 = 532.8（≤ 812 上限）。
    state.sidebar_collapsed = true;
    assert!((state.effective_side_pane_width() - 532.8).abs() < 0.01);
}

/// z.M.072：键盘调节分隔条——←/→ 每次 16px、Home 最小、End 最大，夹紧后持久化。
#[test]
fn keyboard_resize_steps_and_extremes() {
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
    let store = Rc::new(RecordingStore {
        saved: std::cell::RefCell::new(None),
    });
    let mut state = interactive_state(false);
    state.size = iced::Size::new(1200.0, 900.0);
    state.settings = Some(store.clone());
    state.side_pane_open = true;

    // 侧栏：264 +16 → 280；返回 264；再减夹紧在 264；End=容器一半 592；Home=264。
    let _task = update(&mut state, Message::ResizeStep(ResizeTarget::Sidebar, 1));
    assert_eq!(state.sidebar_width, 280.0, "→ 一次 +16");
    let _task = update(&mut state, Message::ResizeStep(ResizeTarget::Sidebar, -1));
    assert_eq!(state.sidebar_width, 264.0, "← 回到 264");
    let _task = update(&mut state, Message::ResizeStep(ResizeTarget::Sidebar, -1));
    assert_eq!(state.sidebar_width, 264.0, "低于最小夹紧在 264");
    let _task = update(
        &mut state,
        Message::ResizeExtreme(ResizeTarget::Sidebar, true),
    );
    assert_eq!(state.sidebar_width, 592.0, "End → 容器一半 592");
    let _task = update(
        &mut state,
        Message::ResizeExtreme(ResizeTarget::Sidebar, false),
    );
    assert_eq!(state.sidebar_width, 264.0, "Home → 最小 264");

    // side pane：默认 408.6 +16；End 到 536 上限；Home 到 240。
    let start = state.effective_side_pane_width();
    let _task = update(&mut state, Message::ResizeStep(ResizeTarget::SidePane, 1));
    assert!((state.effective_side_pane_width() - (start + 16.0)).abs() < 0.01);
    let _task = update(
        &mut state,
        Message::ResizeExtreme(ResizeTarget::SidePane, true),
    );
    assert_eq!(state.side_pane_width, Some(536.0));
    let _task = update(
        &mut state,
        Message::ResizeExtreme(ResizeTarget::SidePane, false),
    );
    assert_eq!(state.side_pane_width, Some(240.0));
    let _task = update(&mut state, Message::ResizeStep(ResizeTarget::SidePane, -1));
    assert_eq!(state.side_pane_width, Some(240.0), "低于最小夹紧");
    let saved = (*store.saved.borrow()).expect("键盘调节后已持久化");
    assert_eq!(saved.side_pane_width, Some(240));
}

/// z.M.068：会话区布局——空态欢迎块与 composer 同视图构建；输入注入后仍可渲染。
#[test]
fn chat_layout_builds_empty_and_with_input() {
    let mut state = interactive_state(false);
    discard(chat_panel(&state));
    let _task = update(&mut state, Message::ChatInputChanged("hi".to_string()));
    discard(chat_panel(&state));
    assert_eq!(state.chat_input, "hi");
    discard(view(&state));
}
