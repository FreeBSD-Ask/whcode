//! 错误横幅测试（z.M.079／FR-812：可关闭、指纹记录与错误状态保留）。

use super::*;

/// z.M.079／FR-812：失败生成可关闭错误横幅；关闭记录指纹、保留 chat_last 错误状态。
#[test]
fn chat_done_error_shows_dismissible_banner() {
    let mut state = interactive_state(true);
    state.turn_running = true;
    state.active_turn_session = Some("S-1".to_string());
    let _task = update(
        &mut state,
        Message::ChatDone(Err(WhError::invalid_state("失败"))),
    );
    let banner = state.error_banner.clone().expect("失败应显示错误横幅");
    assert_eq!(banner.session_id, "S-1");
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("失败")),
        "错误状态必须保留"
    );
    let _task = update(&mut state, Message::ErrorBannerDismiss);
    assert!(state.error_banner.is_none(), "关闭后横幅消失");
    assert!(
        state.dismissed_errors.is_dismissed(&banner),
        "关闭必须记录指纹"
    );
    assert!(
        state
            .chat_last
            .as_deref()
            .is_some_and(|text| text.contains("失败")),
        "关闭横幅不得清除错误状态"
    );
}
