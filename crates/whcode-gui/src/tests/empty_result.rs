//! 任务空结果态测试（上游 `task-empty-result-state`）。

use super::*;

/// 已绑定会话、没有可展示消息、没有可见错误、且不在运行／流式阶段时进入空结果态；
/// 新建草稿（无选中会话）仍展示欢迎空态。
#[test]
fn chat_empty_result_state_follows_session_and_messages() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert!(
        !chat_empty_result_state(&state),
        "新建草稿（无选中会话）必须仍展示欢迎空态"
    );
    state.selected = Some(0);
    state.session_ids = vec!["S-1".to_string()];
    assert!(
        chat_empty_result_state(&state),
        "已绑定会话且无消息时应进入空结果态"
    );
    state.error_banner = Some(whcode_app::error_banner::BannerError::new(
        "S-1", "error", 0, "失败",
    ));
    assert!(
        !chat_empty_result_state(&state),
        "有可见错误时不显示空结果提示"
    );
    state.error_banner = None;
    state.turn_running = true;
    assert!(!chat_empty_result_state(&state), "运行中不显示空结果提示");
    state.turn_running = false;
    state.chat_streaming = "片段".to_string();
    assert!(
        !chat_empty_result_state(&state),
        "流式输出中不显示空结果提示"
    );
    state.chat_streaming.clear();
    state.chat_last = Some("上次结果".to_string());
    assert!(
        !chat_empty_result_state(&state),
        "已有上次结果时不显示空结果提示"
    );
    state.chat_last = None;
    state
        .chat_history
        .push(("user".to_string(), "你好".to_string()));
    assert!(
        !chat_empty_result_state(&state),
        "已有对话消息时不显示空结果提示"
    );
}
