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

/// 思考档位展示文案（z.K.123／FR-839；对齐上游 `thoughtLevelLabels` 词表）：
/// 已知值取本地化词条（覆盖剖面自定义档位名），未知值回退剖面档位名，档位名为空回退原始值。
#[test]
fn thought_level_label_localizes_known_values_and_falls_back() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let level = |value: &str, label: &str| whcode_app::llm::ThoughtLevel {
        value: value.to_string(),
        label: label.to_string(),
    };
    assert_eq!(thought_level_label(&state, &level("low", "")), "低");
    assert_eq!(
        thought_level_label(&state, &level(" HIGH ", "自定义名")),
        "高",
        "已知值按词条本地化，剖面档位名不覆盖"
    );
    assert_eq!(
        thought_level_label(&state, &level("xhigh", "")),
        "极高",
        "extra-high／extra_high／xhigh 归一"
    );
    assert_eq!(
        thought_level_label(&state, &level("off", "")),
        "关闭",
        "关闭类别名归一"
    );
    assert_eq!(
        thought_level_label(&state, &level("custom", "自定义档位")),
        "自定义档位",
        "未知值回退剖面档位名"
    );
    assert_eq!(
        thought_level_label(&state, &level("custom", "")),
        "custom",
        "未知值且无档位名时回退原始值"
    );
}
