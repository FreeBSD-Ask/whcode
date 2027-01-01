//! 会话 mention 选择器测试（z.M.082／FR-811）。

use super::*;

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
        cwd: None,
    };
    state.all_sessions = vec![row("S-1", "重构登录"), row("S-2", "部署脚本")];
    state.chat_input = "参考 #登".to_string();
    assert_eq!(session_mention_query(&state.chat_input), Some("登"));
    assert_eq!(
        session_mention_candidates(&state, "登"),
        [("重构登录".to_string(), "S-1".to_string())]
    );
    let _task = update(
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
