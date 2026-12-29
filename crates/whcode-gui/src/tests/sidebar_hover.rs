//! 会话行悬浮详情测试（上游 `task-row-hover-details`）。

use super::*;

/// z.M.134：悬浮卡片只展示任务上下文——会话 cwd（否则工作区根）、最近活动、
/// 分支与变更统计（仅会话 cwd 缺省或等于工作区根时适用）、任务进度与未读；
/// 非 Git、无路径来源与 worktree cwd 不同时不伪造。
#[test]
fn session_hover_lines_cover_task_context() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    let mut row = ViewSessionRow {
        id: "S-1".to_string(),
        title: "悬浮测试".to_string(),
        stage: "plan".to_string(),
        status: "active".to_string(),
        archived: false,
        created_at_ms: 1,
        last_active_at_ms: 1,
        pinned: false,
        unread: 3,
        tasks_total: 4,
        tasks_active: 2,
        cwd: Some("/tmp/wt-1".to_string()),
    };
    state.sidebar_sessions = vec![row.clone()];
    state.workspace_root = Some(std::path::PathBuf::from("/tmp/ws"));
    state.workspace_status = Some(whcode_app::workspace::WorkspaceStatus {
        root: "/tmp/ws".to_string(),
        is_repository: true,
        branch: Some("main".to_string()),
        staged: 1,
        unstaged: 2,
        untracked: 0,
        entries: Vec::new(),
    });
    let lines = session_hover_lines(&state, 0);
    assert_eq!(lines[0], "悬浮测试");
    assert!(
        lines.iter().any(|line| line == "路径 /tmp/wt-1"),
        "路径必须取会话 cwd：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.starts_with("最近活动")),
        "必须显示最近活动：{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("分支") || line.starts_with("暂存")),
        "worktree cwd 不同于工作区根时不显示工作区分支／变更：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line == "任务 2/4"),
        "必须显示任务进度：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line == "未读 3"),
        "必须显示未读数：{lines:?}"
    );

    // 会话 cwd 缺省：路径回落工作区根，分支与变更统计取工作区状态。
    row.cwd = None;
    state.sidebar_sessions = vec![row.clone()];
    let lines = session_hover_lines(&state, 0);
    assert!(
        lines.iter().any(|line| line == "路径 /tmp/ws"),
        "无会话 cwd 时回落工作区根：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line == "分支 main"),
        "必须显示当前分支：{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "暂存 1 · 未暂存 2 · 未跟踪 0"),
        "有变更时必须显示变更统计：{lines:?}"
    );

    // 会话 cwd 等于工作区根（忽略末尾分隔符）：同样适用工作区状态；游离 HEAD 且无变更。
    row.cwd = Some("/tmp/ws/".to_string());
    state.sidebar_sessions = vec![row.clone()];
    state.workspace_status = Some(whcode_app::workspace::WorkspaceStatus {
        root: "/tmp/ws".to_string(),
        is_repository: true,
        branch: None,
        staged: 0,
        unstaged: 0,
        untracked: 0,
        entries: Vec::new(),
    });
    let lines = session_hover_lines(&state, 0);
    assert!(
        lines.iter().any(|line| line == "游离 HEAD"),
        "分离头指针必须显式标注：{lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("暂存")),
        "无变更不显示变更行：{lines:?}"
    );

    // 无路径来源与非 Git：路径行与分支行隐藏（不伪造）。
    row.cwd = None;
    state.sidebar_sessions = vec![row.clone()];
    state.workspace_root = None;
    state.workspace_status = Some(whcode_app::workspace::WorkspaceStatus {
        root: String::new(),
        is_repository: false,
        branch: Some("ignored".to_string()),
        staged: 0,
        unstaged: 0,
        untracked: 0,
        entries: Vec::new(),
    });
    let lines = session_hover_lines(&state, 0);
    assert!(
        !lines.iter().any(|line| line.starts_with("路径")),
        "无路径来源时不显示路径行：{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("分支") || line == "游离 HEAD"),
        "非 Git 不显示分支行：{lines:?}"
    );
    assert!(session_hover_lines(&state, 9).is_empty(), "越界行返回空");
}
