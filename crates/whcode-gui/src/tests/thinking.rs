//! 思考档位控件测试（上游 `chat-thought-level-control`）。

use super::*;

/// z.K.123：`Ctrl+T` 事件映射为思考档位循环（不打开命令面板）。
#[test]
fn ctrl_t_maps_to_cycle_thought_level() {
    let event = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        key: iced::keyboard::Key::Character("t".into()),
        modified_key: iced::keyboard::Key::Character("t".into()),
        physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyT),
        location: iced::keyboard::Location::Standard,
        modifiers: iced::keyboard::Modifiers::COMMAND,
        text: Some("t".into()),
        repeat: false,
    });
    let message = handle_event(
        event,
        iced::event::Status::Ignored,
        iced::window::Id::unique(),
    );
    assert!(matches!(message, Some(Message::CycleThoughtLevel)));
}
