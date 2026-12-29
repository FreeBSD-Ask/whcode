//! 输入框占位文案测试（上游 `chat-composer-placeholder`）。

use super::*;

/// 运行中提示可继续输入排队；新任务（无选中会话且无历史）显示完整能力提示；
/// 已有会话（含快照等待期，无历史）显示追问提示。
#[test]
fn chat_placeholder_follows_running_and_history() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    assert_eq!(chat_placeholder_key(&state), "gui.chat.placeholder.new");
    state.turn_running = true;
    assert_eq!(chat_placeholder_key(&state), "gui.chat.placeholder.busy");
    state.turn_running = false;
    state.chat_streaming = "片段".to_string();
    assert_eq!(chat_placeholder_key(&state), "gui.chat.placeholder.busy");
    state.chat_streaming.clear();
    state
        .chat_history
        .push(("user".to_string(), "你好".to_string()));
    assert_eq!(
        chat_placeholder_key(&state),
        "gui.chat.placeholder.followup"
    );
    state.chat_history.clear();
    state.selected = Some(0);
    state.session_ids = vec!["S-1".to_string()];
    assert_eq!(
        chat_placeholder_key(&state),
        "gui.chat.placeholder.followup",
        "已有会话但快照未到（无历史）不显示新任务占位"
    );
}
