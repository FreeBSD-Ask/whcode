//! 消息分派（update）与写命令执行（execute、op 预览／确认、任务动作）。

use crate::*;

use iced::Task;
use whcode_app::commands::FrontendCommand;
use whcode_app::view_source::ViewId;
use whcode_domain::time::now_ms;

/// 窗口拖动（z.M.074／ADR-146 D2）：冻结门内外共用的唯一入口。
fn window_drag_task() -> Task<Message> {
    iced::window::oldest().and_then(iced::window::drag)
}

/// 无边框窗口缩放（z.M.074／ADR-146 D2）：按下开始拖动缩放。
fn window_resize_task(direction: iced::window::Direction) -> Task<Message> {
    iced::window::oldest().and_then(move |id| iced::window::drag_resize(id, direction))
}

/// 标题栏右键系统窗口菜单（z.M.074／ADR-146 D4）。
fn window_system_menu_task() -> Task<Message> {
    iced::window::oldest().and_then(iced::window::show_system_menu)
}

/// 自绘窗控：最小化主窗口。
fn window_minimize_task() -> Task<Message> {
    iced::window::oldest().and_then(|id| iced::window::minimize(id, true))
}

/// 自绘窗控：最大化／还原主窗口。
fn window_maximize_task() -> Task<Message> {
    iced::window::oldest().and_then(iced::window::toggle_maximize)
}

/// 自绘窗控：关闭主窗口。
fn window_close_task() -> Task<Message> {
    iced::window::oldest().and_then(iced::window::close)
}

pub(crate) fn update(state: &mut State, message: Message) -> Task<Message> {
    // turn 运行中：后台线程持有连接锁——除进度/完成/窗口事件外的一切消息冻结在
    // 当前画面（任何触库操作都会阻塞等待锁，冻结优于卡死；完成后自动刷新）。
    if state.turn_running {
        match message {
            Message::ChatProgress(count, delta) => {
                state.chat_progress = count;
                append_streaming(&mut state.chat_streaming, &delta);
            }
            // 工具信号与审批必须照常处理：turn 线程可能正阻塞等待决定。
            Message::ToolSignal(signal) => apply_tool_signal(state, signal),
            // 工具卡内联 diff 展开／折叠只改视图状态、不触库，运行期也须可达（T446）。
            Message::ToolDiffToggle(id) => toggle_tool_diff(state, &id),
            // 取消必须穿透冻结门：取消经标记目录跨线程生效（不触库、不取连接锁）；
            // ADR-087 修订前该消息被冻结吞掉，运行中取消按钮实际不可达。
            Message::ChatCancel => chat_cancel(state),
            Message::ApprovalPending(request) => {
                state.approval = Some(request);
                state.approval_status = None;
            }
            Message::ApprovalDecide(answer) => decide_approval(state, answer),
            // 面板关闭不触库；打开要取数，turn 期间保持冻结（不阻塞界面）。
            Message::TogglePanels => {
                state.panels_open = false;
                state.panel_status = None;
            }
            // T447：目标命令穿透冻结门——只入队（不触库），回合结束后按序执行；
            // z.A.002／FR-808：普通提示改为投喂进当前 turn 的有界队列（只触内存），
            // 满队列背压显式提示；无队列（异常装配）才回落到忙碌提示。
            Message::ChatSubmit => {
                let parsed = whcode_app::parse_goal_command(state.chat_input.trim());
                if matches!(parsed, whcode_app::ParsedGoal::NotGoal) {
                    steer_from_input(state);
                } else {
                    handle_goal_input(state, parsed);
                }
            }
            Message::ErrorBannerDismiss => {
                if let Some(banner) = state.error_banner.take() {
                    state.dismissed_errors.dismiss(&banner);
                }
                return Task::none();
            }
            Message::ChatDone(result) => {
                state.turn_running = false;
                // z.A.002／FR-808：投喂队列随 turn 完成释放，不跨 turn 保留。
                state.steer = None;
                state.active_request_id = None;
                state.chat_progress = 0;
                state.chat_streaming.clear();
                state.approval = None;
                state.approvals = None;
                match result {
                    Ok(summary) => {
                        state.chat_last = Some(summary);
                        // z.M.084／FR-811：成功完成才把提交时提示词写入历史。
                        commit_prompt_history(state);
                        // 附件一次性消费（T463）：成功后清空 Composer 附件列表。
                        state.attachments.clear();
                        state.attachment_feedback = None;
                        state.prepare();
                        if let Some(session) = state.active_turn_session.clone() {
                            state.load_file_changes();
                            state.load_todos();
                            state.route_notice(&session, "turn_finished");
                        }
                    }
                    Err(err) => {
                        // z.M.084：失败不写入历史，丢弃提交时快照。
                        state.pending_prompt_history = None;
                        // z.M.079／FR-812：失败生成可关闭错误横幅（指纹含 session、error code、
                        // 时间与 message）；已关闭的同指纹不再展示，错误状态仍保留在 chat_last。
                        let ts_us = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|duration| i64::try_from(duration.as_micros()).unwrap_or(i64::MAX))
                            .unwrap_or(0);
                        let banner = whcode_app::error_banner::BannerError::new(
                            state.active_turn_session.clone().unwrap_or_default(),
                            err.code.as_str(),
                            ts_us,
                            err.to_string(),
                        );
                        if !state.dismissed_errors.is_dismissed(&banner) {
                            state.error_banner = Some(banner);
                        }
                        state.chat_last =
                            Some(format!("{}: {err}", state.texts.resolve("gui.chat.error")));
                    }
                }
                // T447：回合结束后按入队顺序执行等待的目标命令（保序，不丢弃）。
                state.drain_pending_goals();
                // 子代理完成唤醒（z.F.025／FR-819）：空闲且无待执行目标命令时，
                // 取走 `<task-notification>` 并自动继续一轮（上游语义）。
                if state.pending_goal.is_empty()
                    && !state.turn_running
                    && let Some(llm) = state.llm.clone()
                {
                    let notes = llm.subagent_notifications();
                    if !notes.is_empty() {
                        state.chat_input = notes.join("\n");
                        return chat_submit(state);
                    }
                }
            }
            Message::Resized(size) => state.apply_window_size(size),
            Message::WindowMaximized(maximized) => state.set_window_maximized(maximized),
            // z.M.074／ADR-146：窗口拖动、缩放、窗控与系统菜单不触库，运行期必须照常可达
            // （否则 turn 运行中窗口拖不动、最小化／最大化／关闭无响应）。
            Message::WindowDrag => return window_drag_task(),
            Message::WindowResizeStart(direction) => return window_resize_task(direction),
            Message::WindowResizeEnd => return Task::none(),
            Message::WindowSystemMenu => return window_system_menu_task(),
            Message::WindowMinimize => return window_minimize_task(),
            Message::WindowToggleMaximize => return window_maximize_task(),
            // 运行期不写草稿（保存草稿要等 turn 线程持有的连接锁），直接关闭窗口。
            Message::WindowControlsClose => return window_close_task(),
            Message::WindowClose(id) => return iced::window::close(id),
            // z.M.072：分隔条拖拽与窗口事件同属纯视图操作（只改内存），冻结期也可达。
            Message::ResizeStart(target) => state.begin_resize(target),
            Message::ResizeMove(x) => state.move_resize(x),
            Message::ResizeEnd => state.end_resize(),
            // 冻结期不切焦点（键盘调节需聚焦）；步进与极值只改视图宽度，照常生效。
            Message::ResizeFocus(_) => {}
            Message::ResizeStep(target, direction) => state.resize_step(target, direction),
            Message::ResizeExtreme(target, max) => state.resize_extreme(target, max),
            // 命令面板开关与浏览不触库（T444）；执行类消息在冻结门内显式提示忙碌。
            Message::Shortcut(shortcut) => {
                let opens = state
                    .bindings
                    .action_for(shortcut)
                    .is_some_and(|action| action.effect == palette::Effect::OpenPalette);
                if opens {
                    state.palette.toggle();
                    if state.palette.open {
                        return iced::widget::operation::focus(PALETTE_INPUT_ID);
                    }
                    return Task::none();
                }
                state.palette_notice = Some(state.texts.resolve("gui.palette.busy").to_string());
            }
            Message::PaletteQueryChanged(query) => {
                if state.palette.open {
                    state.palette.set_query(query);
                }
            }
            Message::PaletteScope(scope) => {
                if state.palette.open {
                    state.palette.set_scope(scope);
                }
            }
            Message::PaletteMove(delta) => {
                if state.palette.open {
                    let len = state.palette_visible().len();
                    state.palette.selected =
                        palette::moved_selection(state.palette.selected, delta, len);
                }
            }
            Message::PaletteClose => state.palette.close(),
            Message::PaletteConfirm | Message::PaletteRun(_) => {
                state.palette_notice = Some(state.texts.resolve("gui.palette.busy").to_string());
            }
            _ => {}
        }
        return Task::none();
    }
    match message {
        // 错误横幅关闭（z.M.079／FR-812）：空闲态同样可达；只记录指纹，不清除错误状态。
        Message::ErrorBannerDismiss => {
            if let Some(banner) = state.error_banner.take() {
                state.dismissed_errors.dismiss(&banner);
            }
            return Task::none();
        }
        // —— 命令面板与快捷键（T444／FR-815）——
        Message::Shortcut(shortcut) => return palette_shortcut(state, shortcut),
        Message::PaletteQueryChanged(query) => {
            if state.palette.open {
                state.palette.set_query(query);
            }
            return Task::none();
        }
        Message::PaletteScope(scope) => {
            if state.palette.open {
                state.palette.set_scope(scope);
            }
            return Task::none();
        }
        Message::PaletteMove(delta) => {
            if state.palette.open {
                let len = state.palette_visible().len();
                state.palette.selected =
                    palette::moved_selection(state.palette.selected, delta, len);
            } else {
                // z.M.084／FR-811：面板未开时 ↑/↓ 归 composer prompt 历史（门控在
                // `prompt_history_move`：仅对话视图、空闲、空输入或浏览态才接管）。
                let _ = prompt_history_move(state, delta);
            }
            return Task::none();
        }
        Message::PaletteConfirm => {
            if state.palette.open {
                return palette_confirm(state, None);
            }
            return Task::none();
        }
        Message::PaletteRun(index) => {
            if state.palette.open {
                return palette_confirm(state, Some(index));
            }
            return Task::none();
        }
        Message::PaletteClose => {
            state.palette.close();
            return Task::none();
        }
        Message::ContentSearchChanged(text) => {
            state.content_query = text;
            return Task::none();
        }
        Message::ContentSearchSubmit => {
            // turn 运行期间消息被 update 顶部的冻结门拦截，不会到达这里；
            // 连接锁被后台线程持有，任何触库动作都必须等待——冻结优于卡死。
            let needle = state.content_query.trim().to_string();
            if needle.is_empty() {
                state.content_status =
                    Some(state.texts.resolve("gui.content.empty_query").to_string());
                return Task::none();
            }
            match state
                .source
                .content_search(&needle, whcode_app::CONTENT_SEARCH_DEFAULT_LIMIT)
            {
                Ok(hits) => {
                    state.content_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.content.hits", &[("count", &hits.len().to_string())]),
                    );
                    state.content_hits = hits;
                }
                Err(err) => {
                    // 显式失败：数据源不支持、检索词非法或存储错误都可见。
                    state.content_hits.clear();
                    state.content_status = Some(err.message);
                }
            }
            return Task::none();
        }
        Message::SessionFilterChanged(text) => {
            state.session_filter = text;
            state.session_page = 0;
            state.apply_session_view();
            return Task::none();
        }
        Message::SessionPage(delta) => {
            state.session_page = state
                .session_page
                .saturating_add_signed(delta as isize)
                .min(state.session_pages().saturating_sub(1));
            return Task::none();
        }
        Message::OpenDraft => {
            // 切换走当前会话前先存草稿（有归属才写）。
            state.save_draft();
            state.draft_active = true;
            state.selected = None;
            state.view = ViewId::Chat;
            state.prepare();
            return Task::none();
        }
        Message::CloseDraft => {
            state.draft_active = false;
            state.prepare();
            return Task::none();
        }
        Message::ToggleSidePane => {
            state.side_pane_open = !state.side_pane_open;
            if state.side_pane_open {
                match state.side_tab {
                    SidePaneTab::Files => state.ensure_tree_root(),
                    SidePaneTab::Tasks => state.load_side_tasks(),
                    SidePaneTab::Diff => state.load_side_diff(),
                    SidePaneTab::Terminal => state.ensure_terminal_open(),
                    SidePaneTab::Bash => state.load_background_tasks(),
                }
            }
            return Task::none();
        }
        Message::SideTab(tab) => {
            state.side_tab = tab;
            match tab {
                SidePaneTab::Files => state.ensure_tree_root(),
                SidePaneTab::Tasks => state.load_side_tasks(),
                SidePaneTab::Diff => state.load_side_diff(),
                SidePaneTab::Terminal => state.ensure_terminal_open(),
                SidePaneTab::Bash => state.load_background_tasks(),
            }
            return Task::none();
        }
        Message::SideToggleDir(path) => {
            state.toggle_tree_dir(&path);
            return Task::none();
        }
        Message::SideReload => {
            state.tree_entries.clear();
            state.tree_expanded.clear();
            state.side_preview = None;
            match state.side_tab {
                SidePaneTab::Files => state.ensure_tree_root(),
                SidePaneTab::Tasks => state.load_side_tasks(),
                SidePaneTab::Diff => state.load_side_diff(),
                SidePaneTab::Terminal => state.restart_terminal(),
                SidePaneTab::Bash => state.load_background_tasks(),
            }
            return Task::none();
        }
        Message::SideFileOpen(path) => {
            state.open_side_file(&path);
            return Task::none();
        }
        Message::SideClose => {
            // 关闭面板即回收终端（ADR-114：显式释放，不残留子进程）。
            state.close_terminal();
            state.side_pane_open = false;
            return Task::none();
        }
        Message::ChangesToggle => {
            state.changes_open = !state.changes_open;
            return Task::none();
        }
        Message::ChangesClose => {
            state.changes_open = false;
            return Task::none();
        }
        Message::GitToggle => {
            state.git_open = !state.git_open;
            if state.git_open && state.workspace_status.is_none() {
                // 首次打开若无快照，显式读一次（与顶栏刷新同源）。
                let _task = update(state, Message::WorkspaceStatusRefresh);
            }
            return Task::none();
        }
        Message::GitClose => {
            state.git_open = false;
            return Task::none();
        }
        // T474／FR-844：分享预检 → 确认导出两段式；取消不生成包。
        Message::SharePlanStart => {
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(session_id) = state.selected_session() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_session").to_string());
                return Task::none();
            };
            match source.plan(&session_id) {
                Ok(plan) => {
                    state.share_plan = Some(plan);
                    state.share_status = None;
                }
                Err(error) => {
                    state.share_plan = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareConfirm => {
            let Some(plan) = state.share_plan.clone() else {
                return Task::none();
            };
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            // 固定工作区内相对路径；装配根负责目录创建、越界拒绝与不覆盖。
            let out = format!(".whcode/share/{}.json", plan.session_id);
            match source.export(&plan.session_id, &out, &plan.confirmation) {
                Ok(export) => {
                    state.share_plan = None;
                    state.share_last_out = Some(out);
                    state.share_revoke = None;
                    state.share_status = Some(state.texts.resolve_fmt(
                        "gui.share.done",
                        &[("path", &export.path), ("hash", &export.sha256)],
                    ));
                }
                Err(error) => {
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareCancel => {
            state.share_plan = None;
            state.share_status = None;
            state.share_revoke = None;
            return Task::none();
        }
        Message::ShareRevokeStart => {
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(out) = state.share_last_out.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            match source.plan_revoke(&out) {
                Ok(plan) => {
                    state.share_revoke = Some(plan);
                    state.share_status = None;
                }
                Err(error) => {
                    state.share_revoke = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareRevokeConfirm => {
            let Some(plan) = state.share_revoke.clone() else {
                return Task::none();
            };
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(out) = state.share_last_out.clone() else {
                return Task::none();
            };
            match source.revoke(&out, &plan.confirmation) {
                Ok(revoked) => {
                    state.share_revoke = None;
                    state.share_last_out = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.revoked", &[("path", &revoked.path)]),
                    );
                }
                Err(error) => {
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareRevokeCancel => {
            state.share_revoke = None;
            return Task::none();
        }
        Message::SidebarToggle => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            // 顶栏安全区与布局同源：收起时左侧让出浮层区域。
            state.main_chrome.sidebar_collapsed = state.sidebar_collapsed;
            return Task::none();
        }
        Message::ChangesOpenFile(path) => {
            let Some(previewer) = state.file_previewer.clone() else {
                state.op_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            state.op_feedback = match previewer.open(&path) {
                Ok(()) => Some(state.texts.resolve("gui.changes.opened").to_string()),
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        Message::ChangesCopyPath(path) => {
            state.op_feedback = Some(state.texts.resolve("gui.changes.copied").to_string());
            return iced::clipboard::write(path);
        }
        Message::WorkspaceStatusRefresh => {
            let status = match state.executor.as_ref() {
                Some(executor) => executor.workspace_status(),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match status {
                Ok(view) => {
                    state.workspace_status = Some(view);
                    state.workspace_status_error = None;
                }
                Err(error) => {
                    state.workspace_status = None;
                    state.workspace_status_error = Some(error.to_string());
                }
            }
            return Task::none();
        }
        Message::GitStageToggle { path, stage } => {
            let result = match state.executor.as_ref() {
                Some(executor) => executor.git_stage(std::slice::from_ref(&path), stage),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match result {
                Ok(_) => {
                    state.git_write_status =
                        Some(state.texts.resolve("gui.git.stage_done").to_string());
                    // 暂存与取消暂存都会改变索引侧计数，统一刷新一次。
                    let _task = update(state, Message::WorkspaceStatusRefresh);
                }
                Err(error) => {
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.stage_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitInputChanged(value) => {
            state.git_commit_message = value;
            state.git_commit_confirm = None;
            return Task::none();
        }
        Message::GitCommitPrepare => {
            match whcode_app::workspace::validate_commit_message(&state.git_commit_message) {
                Ok(message) => {
                    state.git_commit_confirm = Some(message);
                    state.git_write_status = None;
                }
                Err(error) => {
                    state.git_commit_confirm = None;
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitConfirm => {
            let Some(message) = state.git_commit_confirm.clone() else {
                return Task::none();
            };
            let result = match state.executor.as_ref() {
                Some(executor) => executor.git_commit(&message),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match result {
                Ok(outcome) => {
                    state.git_commit_confirm = None;
                    state.git_commit_message.clear();
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_done", &[("message", &outcome.message)]),
                    );
                    let _task = update(state, Message::WorkspaceStatusRefresh);
                }
                Err(error) => {
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitCancel => {
            state.git_commit_confirm = None;
            return Task::none();
        }
        Message::ActivityToggle => {
            state.activity_open = !state.activity_open;
            return Task::none();
        }
        Message::ActivityClose => {
            state.activity_open = false;
            return Task::none();
        }
        Message::ActivityCatalogOpen => {
            state.activity_catalog_open = true;
            return Task::none();
        }
        Message::ActivityCatalogClose => {
            state.activity_catalog_open = false;
            return Task::none();
        }
        Message::TodoToggle => {
            state.todo_open = !state.todo_open;
            return Task::none();
        }
        Message::TodoClose => {
            state.todo_open = false;
            return Task::none();
        }
        Message::RailHover(position) => {
            state.rail_hover = position;
            return Task::none();
        }
        Message::RailJump(position) => {
            let queries = query_indexes(&state.chat_history).len();
            let fraction = rail_offset(position, queries);
            return iced::widget::operation::snap_to(
                iced::widget::Id::new(CHAT_SCROLL_ID),
                iced::widget::operation::RelativeOffset::<Option<f32>> {
                    x: None,
                    y: Some(fraction),
                },
            );
        }
        Message::EditStart(ordinal) => {
            if let Some(text) = user_message(&state.chat_history, ordinal) {
                state.editing_user = Some(ordinal);
                state.chat_input = text.to_string();
            }
            return Task::none();
        }
        Message::EditCancel => {
            state.editing_user = None;
            return Task::none();
        }
        Message::EditResetToggle => {
            state.edit_reset_files = !state.edit_reset_files;
            return Task::none();
        }
        Message::TerminalInputChanged(text) => {
            let mut end = TERMINAL_MAX_INPUT.min(text.len());
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            state.terminal_input = text[..end].to_string();
            return Task::none();
        }
        Message::TerminalSubmit => {
            let line = std::mem::take(&mut state.terminal_input);
            match state.terminal_session.as_mut() {
                Some(session) => {
                    if let Err(err) = session.write_line(&line) {
                        state.terminal_status =
                            Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
                    }
                }
                None => {
                    state.terminal_status =
                        Some(state.texts.resolve("gui.chat.not_supported").to_string())
                }
            }
            return Task::none();
        }
        Message::TerminalOutput(event) => {
            state.append_terminal_output(&event);
            return Task::none();
        }
        Message::SessionSortChanged(sort) => {
            state.session_page = 0;
            state.session_sort = sort;
            state.apply_session_view();
            return Task::none();
        }
        Message::SessionArchivedToggled(on) => {
            state.session_show_archived = on;
            state.apply_session_view();
            return Task::none();
        }
        Message::ChatProgress(_, _) | Message::ChatDone(_) => {
            // turn 未在运行（完成后送达的尾消息），无状态可更新。
        }
        Message::CompactDone(result) => {
            // z.A.001／FR-810：手动压缩结果只更新状态行；成功后刷新历史。
            state.chat_last = Some(match result {
                Ok(summary) => {
                    state.refresh_chat_history();
                    summary
                }
                Err(err) => format!("{}: {err}", state.texts.resolve("gui.chat.error")),
            });
        }
        Message::SideSessionDone(result) => match result {
            Ok(child) => {
                // 副会话切换：刷新目录后按 ID 定位；找不到时显式提示（不静默）。
                state.prepare();
                match state.session_ids.iter().position(|id| id == &child) {
                    Some(index) => {
                        state.selected = Some(index);
                        state.prepare();
                        state.chat_last = Some(format!("副会话已创建并切换：{child}"));
                    }
                    None => {
                        state.chat_last = Some(format!("子会话 {child} 不在清单中，无法切换"));
                    }
                }
            }
            Err(err) => {
                state.chat_last = Some(format!("{}: {err}", state.texts.resolve("gui.chat.error")));
            }
        },
        // 迟到的工具/审批消息：turn 已结束，不留下悬挂对话框。
        Message::ToolSignal(_) | Message::ApprovalPending(_) | Message::ApprovalDecide(_) => {}
        Message::SelectView(view) => {
            state.aux_view = None;
            state.view = view;
            state.prepare();
            return Task::none();
        }
        Message::BackToProject => {
            state.save_draft();
            state.selected = None;
            state.view = ViewId::Sessions;
            state.prepare();
            return Task::none();
        }
        // ADR-102：Tab 环序切换（-1 后退、+1 前进），到端点回绕。
        // 输入态（操作面板／对话输入）与 turn 运行期间不切换——键盘归输入控件。
        Message::CycleView(step) => {
            if state.op_mode.is_some() || state.view == ViewId::Chat || state.turn_running {
                return Task::none();
            }
            let count = ViewId::ALL.len() as i32;
            let current = ViewId::ALL
                .iter()
                .position(|item| *item == state.view)
                .unwrap_or(0) as i32;
            let next = (current + step).rem_euclid(count);
            if let Some(view) = ViewId::ALL.get(next as usize).copied() {
                state.view = view;
                state.prepare();
            }
            return Task::none();
        }
        Message::SelectSession(index) => {
            if index < state.session_ids.len() {
                state.save_draft();
                state.draft_active = false;
                state.aux_view = None;
                state.selected = Some(index);
                state.assign_focused_pane(state.session_ids.get(index).cloned());
                state.view = ViewId::Chat;
                state.dismissed_errors.clear();
                state.prepare();
                state.load_todos();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::NextSession => {
            if !state.session_ids.is_empty() {
                state.save_draft();
                state.draft_active = false;
                state.selected = Some(
                    state
                        .selected
                        .map_or(0, |index| (index + 1).min(state.session_ids.len() - 1)),
                );
                state.view = ViewId::Sessions;
                state.assign_focused_pane(state.selected_session());
                state.prepare();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::PrevSession => {
            if !state.session_ids.is_empty() {
                state.save_draft();
                state.draft_active = false;
                state.selected = Some(state.selected.map_or(0, |index| index.saturating_sub(1)));
                state.view = ViewId::Sessions;
                state.assign_focused_pane(state.selected_session());
                state.prepare();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::WindowClose(id) => {
            state.save_draft();
            return iced::window::close(id);
        }
        // T479：辅助主视图（自动化／插件市场）与主视图顶栏。
        Message::OpenAux(aux) => {
            state.aux_view = Some(aux);
            if aux == main_window::AuxView::Automations {
                state.refresh_automation();
            }
            return Task::none();
        }
        Message::CloseAux => {
            state.aux_view = None;
            state.aux_help = false;
            return Task::none();
        }
        Message::AuxHelpToggle => {
            state.aux_help = !state.aux_help;
            return Task::none();
        }
        Message::WindowDrag => return window_drag_task(),
        // z.M.074／ADR-146 D2：无边框窗口缩放带——按下开始拖动缩放，释放结束。
        Message::WindowResizeStart(direction) => return window_resize_task(direction),
        Message::WindowResizeEnd => {
            return Task::none();
        }
        // z.M.074／ADR-146 D4：标题栏右键呼出系统窗口菜单（还原／移动／大小／最小化／最大化／关闭）。
        Message::WindowSystemMenu => return window_system_menu_task(),
        // z.M.074／ADR-146 D5：窗口最大化状态回写（内容圆角口径输入）。
        Message::WindowMaximized(maximized) => {
            state.set_window_maximized(maximized);
            return Task::none();
        }
        Message::WindowMinimize => return window_minimize_task(),
        Message::WindowToggleMaximize => return window_maximize_task(),
        Message::WindowControlsClose => {
            state.save_draft();
            return window_close_task();
        }
        Message::CaptionMenuToggle => {
            state.caption_menu_open = !state.caption_menu_open;
            return Task::none();
        }
        Message::CaptionMenuClose => {
            state.caption_menu_open = false;
            return Task::none();
        }
        Message::CaptionMenuRun(id) => return caption_menu_run(state, id),
        Message::OpenWorkspaceFolder => {
            // z.M.074／FR-814：在系统默认文件管理器中打开工作区根（显式反馈，不静默）。
            let Some(root) = state.workspace_root.clone() else {
                state.op_feedback =
                    Some(state.texts.resolve("gui.workspace.unavailable").to_string());
                return Task::none();
            };
            state.op_feedback = match whcode_app::preview::open_workspace_root(&root) {
                Ok(()) => Some(state.texts.resolve("gui.changes.opened").to_string()),
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        Message::Quit => {
            state.save_draft();
            return iced::exit();
        }
        Message::PaneCount(count) => {
            state.set_pane_count(count);
            return Task::none();
        }
        Message::PaneFocus(index) => {
            state.focus_pane(index);
            return Task::none();
        }
        Message::PaneSelect(index, session) => {
            state.assign_pane(index, session);
            return Task::none();
        }
        Message::PaneClose(index) => {
            state.close_pane(index);
            return Task::none();
        }
        Message::ToolDiffToggle(id) => {
            toggle_tool_diff(state, &id);
            return Task::none();
        }
        Message::FocusNextPane => {
            if state.pane_count > 1 {
                state.focus_pane((state.pane_focus + 1) % state.pane_count);
            }
            return Task::none();
        }
        Message::Refresh => {
            state.prepare();
            return Task::none();
        }
        Message::CycleTheme => {
            state.theme = state.theme.next();
            return Task::none();
        }
        Message::ThemeSet(theme) => {
            state.theme = theme;
            state.save_preferences();
            return Task::none();
        }
        Message::SettingsReset => {
            state.theme = GuiTheme::default();
            state.save_preferences();
            return Task::none();
        }
        Message::FontsRefresh => {
            state.refresh_fonts();
            return Task::none();
        }
        Message::HooksRefresh => {
            state.refresh_hooks();
            return Task::none();
        }
        Message::CapabilitiesRefresh => {
            if !state.turn_running {
                state.refresh_capabilities();
            }
            return Task::none();
        }
        Message::HookTrust(id) => {
            state.trust_hook(&id);
            return Task::none();
        }
        Message::HookRevoke(id) => {
            state.revoke_hook(&id);
            return Task::none();
        }
        Message::McpTrustRefresh => {
            state.refresh_mcp_trust();
            return Task::none();
        }
        Message::McpTrust => {
            state.trust_workspace_mcp();
            return Task::none();
        }
        Message::McpUntrust => {
            state.untrust_workspace_mcp();
            return Task::none();
        }
        Message::AutomationRefresh => {
            state.refresh_automation();
            return Task::none();
        }
        Message::SubagentRefresh => {
            state.refresh_subagent_models();
            return Task::none();
        }
        Message::SubagentReset => {
            state.reset_subagent_models();
            return Task::none();
        }
        Message::SubagentSetDefault(agent) => {
            state.set_subagent_state(&agent, SubagentEdit::Default);
            return Task::none();
        }
        Message::SubagentSetInherit(agent) => {
            state.set_subagent_state(&agent, SubagentEdit::InheritParent);
            return Task::none();
        }
        Message::SubagentFormOpen(agent) => {
            state.open_subagent_form(&agent);
            return Task::none();
        }
        Message::SubagentFormField(field, value) => {
            if let Some(form) = state.subagent_form.as_mut() {
                match field {
                    SubagentFormField::Provider => form.provider = value,
                    SubagentFormField::Model => form.model = value,
                    SubagentFormField::Thought => form.thought = value,
                }
            }
            return Task::none();
        }
        Message::SubagentFormSave => {
            state.save_subagent_form();
            return Task::none();
        }
        Message::SubagentFormCancel => {
            state.subagent_form = None;
            return Task::none();
        }
        Message::FontScaleDecrease => {
            let next = state.font_scale.saturating_sub(FONT_SCALE_STEP);
            state.set_font_scale(next);
            return Task::none();
        }
        Message::FontScaleIncrease => {
            let next = state.font_scale.saturating_add(FONT_SCALE_STEP);
            state.set_font_scale(next);
            return Task::none();
        }
        Message::FontScaleReset => {
            state.set_font_scale(FONT_SCALE_DEFAULT);
            return Task::none();
        }
        Message::PreviewOpen => {
            let Some(previewer) = state.file_previewer.clone() else {
                state.preview_status =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            let Some(preview) = state.preview.clone() else {
                return Task::none();
            };
            state.preview_status = match previewer.open(&preview.path) {
                Ok(()) => None,
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        Message::Resized(size) => {
            state.apply_window_size(size);
            // z.M.074／ADR-146 D5：尺寸变化后查询最大化状态并回写（内容圆角口径）。
            return iced::window::oldest()
                .and_then(iced::window::is_maximized)
                .map(Message::WindowMaximized);
        }
        Message::ResizeStart(target) => {
            state.begin_resize(target);
            return Task::none();
        }
        Message::ResizeMove(x) => {
            state.move_resize(x);
            return Task::none();
        }
        Message::ResizeEnd => {
            state.end_resize();
            return Task::none();
        }
        Message::ResizeFocus(target) => {
            // 清除其他输入控件焦点并聚焦分隔条（iced `focus` 会 unfocus 其余 focusable）。
            return iced::widget::operation::focus(handle_id(target));
        }
        Message::ResizeStep(target, direction) => {
            state.resize_step(target, direction);
            return Task::none();
        }
        Message::ResizeExtreme(target, max) => {
            state.resize_extreme(target, max);
            return Task::none();
        }
        Message::Key(key) => {
            // 命令面板打开时键盘由搜索框接管（T444）：裸字符不触发全局快捷键。
            if state.palette.open {
                return Task::none();
            }
            // 面板打开时只接受 `s`（关闭）与 Esc（关闭）；其余键不穿透到视图切换。
            if state.panels_open {
                if key == 's' {
                    let _task = update(state, Message::TogglePanels);
                }
                return Task::none();
            }
            // 全局快捷键仅在“无文本输入场景”生效：对话视图与操作面板打开时，
            // 键盘由文本输入控件接管（数字与 j/k/r/t/q 是内容而非命令）。
            if state.op_mode.is_some() || state.view == ViewId::Chat {
                return Task::none();
            }
            match key {
                '0'..='9' => {
                    let index = if key == '0' {
                        9
                    } else {
                        (key.to_digit(10).unwrap_or(1) as usize).saturating_sub(1)
                    };
                    if let Some(view) = ViewId::ALL.get(index).copied() {
                        let _task = update(state, Message::SelectView(view));
                    }
                    return Task::none();
                }
                'j' => {
                    let _task = update(state, Message::NextSession);
                    return Task::none();
                }
                'k' => {
                    let _task = update(state, Message::PrevSession);
                    return Task::none();
                }
                'r' => {
                    let _task = update(state, Message::Refresh);
                    return Task::none();
                }
                't' => {
                    let _task = update(state, Message::CycleTheme);
                    return Task::none();
                }
                's' => {
                    let _task = update(state, Message::TogglePanels);
                    return Task::none();
                }
                // ADR-091／FR-799 读面详情键位（按视图门控，避开全局键位）。
                'e' if state.view == ViewId::Events => {
                    let index = state.event_selected.unwrap_or(0);
                    let _task = update(state, Message::EventDetail(index));
                    return Task::none();
                }
                'q' => return iced::exit(),
                _ => return Task::none(),
            }
        }
        Message::EscapeKey => {
            if state.link_menu.take().is_some() {
                // z.M.135：Esc 先关消息链接右键菜单（最上层瞬时浮层）。
            } else if state.palette.open {
                state.palette.close();
            } else if state.caption_menu_open {
                state.caption_menu_open = false;
            } else if state.panels_open {
                state.panels_open = false;
                state.panel_status = None;
            } else if state.op_mode.take().is_some() {
                state.op_input.clear();
                state.op_feedback = None;
            } else {
                return iced::exit();
            }
        }
        Message::ChatProviderChanged(value) => state.set_chat_provider(value),
        // z.M.089：设置页两栏视图选中剖面（只切换右侧模型目录，不改 composer 剖面）。
        Message::SettingsProviderPick(name) => {
            state.settings_provider = Some(name);
            return Task::none();
        }
        Message::ChatModelChanged(value) => state.set_chat_model(value),
        Message::ChatThinkingChanged(value) => state.chat_thinking = value,
        Message::CycleThoughtLevel => {
            // z.K.123：`Ctrl+T` 按声明顺序循环；自动或失效值从首个声明档位开始。
            if let Some(next) = whcode_app::llm::thought_level_next(
                state.chat_thinking.as_deref(),
                &state.current_thought_levels(),
            ) {
                state.chat_thinking = Some(next);
            }
        }
        Message::ChatInputChanged(value) => state.chat_input = value,
        Message::CopyText(text) => {
            state.link_menu = None;
            return iced::clipboard::write(text);
        }
        Message::OpenLink(url) => {
            state.link_menu = None;
            // z.M.135／FR-812：桌面不内嵌浏览器（ADR-026），链接交系统默认浏览器；
            // 非法 scheme 由应用层拒绝并显式反馈，不静默吞错。
            state.op_feedback = match whcode_app::preview::open_external_link(&url) {
                Ok(()) => Some(state.texts.resolve("gui.changes.opened").to_string()),
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        // z.M.135：消息链接右键菜单（按行兜底）——打开 / 关闭。
        Message::LinkMenuOpen(links) => {
            state.link_menu = if links.is_empty() { None } else { Some(links) };
            return Task::none();
        }
        Message::LinkMenuClose => {
            state.link_menu = None;
            return Task::none();
        }
        Message::SkillMentionPick(name) => apply_skill_mention(&mut state.chat_input, &name),
        // z.M.082／FR-811：`#` 会话 mention 选择——把末尾 `#query` 替换为 `#标题 `。
        Message::SessionMentionPick(title) => apply_session_mention(&mut state.chat_input, &title),
        // z.M.083／FR-815：`/` 候选选择——命令补成 `/name ` 待用户回车执行；
        // 技能走现有 `$name ` mention 语义（与 `$` 面板等价，不新增 `/skill` 协议）。
        Message::SlashPick(name) => state.chat_input = format!("/{name} "),
        Message::SlashSkillPick(name) => state.chat_input = format!("${name} "),
        Message::ChatSubmit => {
            return match state.editing_user {
                Some(ordinal) => edit_submit(state, ordinal),
                None => chat_submit(state),
            };
        }
        Message::ChatRetry => {
            if state.turn_running {
                return Task::none();
            }
            let last = state
                .chat_history
                .iter()
                .rev()
                .find(|(role, _)| role == "user")
                .map(|(_, text)| text.clone());
            match last {
                Some(text) if !text.trim().is_empty() => {
                    state.chat_input = text;
                    return match state.editing_user {
                        Some(ordinal) => edit_submit(state, ordinal),
                        None => chat_submit(state),
                    };
                }
                _ => {
                    state.op_feedback = Some("没有可重试的用户消息".to_string());
                    return Task::none();
                }
            }
        }
        Message::ChatCancel => chat_cancel(state),
        Message::ShowModels => {
            state.model_status = match state.llm.as_ref() {
                Some(llm) => Some(match llm.model_summary() {
                    Ok(summary) => summary,
                    Err(err) => format!("llm.models 失败：{err}"),
                }),
                None => Some("llm.models: not_supported（未注入 LLM 执行器）".to_string()),
            };
            return Task::none();
        }
        Message::ShowSkills => {
            state.chat_last = Some(skill_catalog_line(state));
            return Task::none();
        }
        // —— 添加模型（ADR-102）——
        Message::OpenModelForm => {
            state.model_form = Some(ModelDraft::default());
            state.model_form_status = None;
            return Task::none();
        }
        Message::CloseModelForm => {
            state.model_form = None;
            state.model_form_status = None;
            return Task::none();
        }
        Message::ModelFieldChanged(field, value) => {
            if let Some(draft) = state.model_form.as_mut() {
                match field {
                    ModelField::Name => draft.name = value,
                    ModelField::BaseUrl => draft.base_url = value,
                    ModelField::Model => draft.model = value,
                    ModelField::Credential => draft.credential_env = value,
                }
            }
            return Task::none();
        }
        Message::ModelProtocolChanged(value) => {
            if let Some(draft) = state.model_form.as_mut() {
                draft.protocol = value;
            }
            return Task::none();
        }
        Message::SaveModel => {
            let Some(draft) = state.model_form.clone() else {
                return Task::none();
            };
            let Some(editor) = state.model_editor.clone() else {
                state.model_form_status =
                    Some(state.texts.resolve("gui.model.no_editor").to_string());
                return Task::none();
            };
            state.model_form_status = Some(match editor.add(&draft) {
                Ok(path) => {
                    state.model_form = None;
                    state
                        .texts
                        .resolve_fmt("gui.model.saved", &[("path", &path)])
                }
                Err(err) => state
                    .texts
                    .resolve_fmt("gui.model.save_failed", &[("error", &err.to_string())]),
            });
            return Task::none();
        }
        Message::PlanToggle => {
            if state.snapshot.plan_active {
                // T447：退出计划模式恢复写操作，需人工确认；运行中拒绝。
                if state.turn_running {
                    state.op_feedback = Some(state.texts.resolve("gui.plan.busy").to_string());
                    return Task::none();
                }
                state.plan_exit_pending = true;
                return Task::none();
            }
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionPlanSet {
                    session_id: session,
                    active: true,
                },
            );
            return Task::none();
        }
        Message::PermissionModeBadge => {
            // z.K.052／FR-813：yolo→ask 是收紧，直接切；ask→yolo 是提权，先风险确认
            // （确认前不执行，可取消；与 Web 两段式同口径）。
            if state.turn_running {
                state.op_feedback = Some(state.texts.resolve("gui.plan.busy").to_string());
                return Task::none();
            }
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            if state.permission_mode.as_ref().is_some_and(|view| view.yolo) {
                execute(
                    state,
                    FrontendCommand::SessionPermissionModeSet {
                        session_id: session,
                        mode: "ask".to_string(),
                    },
                );
            } else {
                state.yolo_pending = true;
            }
            return Task::none();
        }
        Message::ToolSearchToggle => {
            // z.B.012／FR-810：本端显式开关，缺省关；下一 turn 生效（快照进执行器）。
            if state.turn_running {
                state.op_feedback = Some(state.texts.resolve("gui.plan.busy").to_string());
                return Task::none();
            }
            state.tool_search = !state.tool_search;
            return Task::none();
        }
        Message::PlanExitConfirm => {
            state.plan_exit_pending = false;
            if let Some(session) = state.selected_session() {
                execute(
                    state,
                    FrontendCommand::SessionPlanSet {
                        session_id: session,
                        active: false,
                    },
                );
            }
            return Task::none();
        }
        Message::PlanExitCancel => {
            state.plan_exit_pending = false;
            return Task::none();
        }
        Message::YoloEnableConfirm => {
            state.yolo_pending = false;
            if let Some(session) = state.selected_session() {
                execute(
                    state,
                    FrontendCommand::SessionPermissionModeSet {
                        session_id: session,
                        mode: "yolo".to_string(),
                    },
                );
            }
            return Task::none();
        }
        Message::YoloEnableCancel => {
            state.yolo_pending = false;
            return Task::none();
        }
        Message::TaskGroupToggle => {
            state.task_timeline = !state.task_timeline;
            return Task::none();
        }
        Message::BackgroundExpand(task_id) => {
            state.background_expanded = if state.background_expanded.as_deref() == Some(&task_id) {
                None
            } else {
                Some(task_id)
            };
            return Task::none();
        }
        Message::OpenFilePicker => {
            if let Some(index) = state.file_index.clone() {
                state.file_picker_mode = FilePickerMode::Insert;
                state.file_picker = Some((String::new(), index.files("", 20)));
            }
            return Task::none();
        }
        Message::OpenPreviewPicker => {
            // 预览入口（T446）：未接入预览器时显式提示，不打开一个必然失败的面板。
            if state.file_previewer.is_none() {
                state.op_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            }
            if let Some(index) = state.file_index.clone() {
                state.file_picker_mode = FilePickerMode::Preview;
                state.file_picker = Some((String::new(), index.files("", 20)));
            }
            return Task::none();
        }
        Message::FileQueryChanged(query) => {
            if let Some(index) = state.file_index.clone() {
                let hits = index.files(&query, 20);
                state.file_picker = Some((query, hits));
            }
            return Task::none();
        }
        Message::InsertFile(path) => {
            state.file_picker = None;
            if state.file_picker_mode == FilePickerMode::Preview {
                // 只读预览：路径与大小校验在装配根；错误显式展示，不显示空内容。
                state.preview_status = None;
                match state.file_previewer.clone() {
                    Some(previewer) => match previewer.preview(&path, PREVIEW_MAX_BYTES) {
                        Ok(preview) => state.preview = Some(preview),
                        Err(err) => {
                            state.preview = None;
                            state.preview_status = Some(format!(
                                "{}: {err}",
                                state.texts.resolve("gui.preview.error")
                            ));
                        }
                    },
                    None => {
                        state.preview_status =
                            Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                    }
                }
                return Task::none();
            }
            if !state.chat_input.is_empty() && !state.chat_input.ends_with(' ') {
                state.chat_input.push(' ');
            }
            state.chat_input.push_str(&path);
            return Task::none();
        }
        Message::CloseFilePicker => {
            state.file_picker = None;
            return Task::none();
        }
        Message::OpenAttachmentPicker => {
            // 候选与 `@ 文件` 同源；未接入索引时显式提示，不伪造候选。
            match state.file_index.clone() {
                Some(index) => {
                    state.attachment_feedback = None;
                    state.attachment_picker =
                        Some((String::new(), index.files("", ATTACHMENT_PICKER_LIMIT)));
                }
                None => {
                    state.attachment_picker = None;
                    state.attachment_feedback =
                        Some(state.texts.resolve("gui.attachment.no_index").to_string());
                }
            }
            return Task::none();
        }
        Message::AttachmentQueryChanged(query) => {
            if let Some(index) = state.file_index.clone() {
                let hits = index.files(&query, ATTACHMENT_PICKER_LIMIT);
                state.attachment_picker = Some((query, hits));
            }
            return Task::none();
        }
        Message::AttachmentAdd(path) => {
            state.attachment_picker = None;
            push_composer_attachment(state, path);
            return Task::none();
        }
        Message::AttachmentDropped(path) => {
            // 拖拽路径是系统给的绝对路径；必须落在注入的工作区根内，再归一为相对路径。
            let Some(root) = state.workspace_root.as_deref() else {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            };
            let Ok(relative) = path.strip_prefix(root) else {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            };
            let name = relative.to_string_lossy().replace('\\', "/");
            if name.is_empty() {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            }
            push_composer_attachment(state, name);
            return Task::none();
        }
        Message::AttachmentPreview(index) => {
            use whcode_app::media::{PreviewTarget, preview_target};
            let Some(item) = state.attachments.get(index).cloned() else {
                return Task::none();
            };
            // 图片对话框在 GUI 未实现；不可预览类型与图片都显式告知，不打开必然失败的面板。
            if matches!(
                preview_target(item.kind, true),
                PreviewTarget::None | PreviewTarget::ImageDialog
            ) {
                state.attachment_feedback =
                    Some(state.texts.resolve("gui.attachment.no_preview").to_string());
                return Task::none();
            }
            let Some(previewer) = state.file_previewer.clone() else {
                state.attachment_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            state.preview_status = None;
            match previewer.preview(&item.name, PREVIEW_MAX_BYTES) {
                Ok(preview) => state.preview = Some(preview),
                Err(err) => {
                    state.preview = None;
                    state.preview_status =
                        Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
                }
            }
            state.attachment_feedback = None;
            return Task::none();
        }
        Message::AttachmentRemove(index) => {
            if index < state.attachments.len() {
                state.attachments.remove(index);
            }
            return Task::none();
        }
        Message::CloseAttachmentPicker => {
            state.attachment_picker = None;
            return Task::none();
        }
        Message::ClosePreview => {
            state.preview = None;
            state.preview_status = None;
            return Task::none();
        }
        Message::ToggleDiffFold => {
            state.diff_expanded = !state.diff_expanded;
            return Task::none();
        }
        Message::OpInputChanged(value) => state.op_input = value,
        Message::TogglePin => {
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionPin {
                    session_id: session,
                    pinned: !state.selected_pinned(),
                },
            );
            return Task::none();
        }
        Message::ToggleRead => {
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionReadMark {
                    session_id: session,
                    read: state.selected_unread() > 0,
                },
            );
            return Task::none();
        }
        Message::OpStart(mode) => {
            state.op_mode = Some(mode);
            state.op_input.clear();
            state.op_feedback = None;
        }
        Message::OpPreview => op_preview(state),
        Message::OpConfirm => op_confirm(state),
        Message::OpCancel => {
            state.op_mode = None;
            state.op_input.clear();
            state.op_feedback = None;
        }
        Message::TaskRetry(index) => task_action(state, index, false),
        Message::TaskAbort(index) => task_action(state, index, true),
        Message::TaskCheckpoints(index) => {
            let task = state.snapshot.tasks.get(index).map(|row| row.id.clone());
            state.checkpoints = task
                .as_deref()
                .map(|task| state.source.checkpoints(task))
                .unwrap_or_default();
            state.checkpoint_task = task;
            return Task::none();
        }
        // —— ADR-091／FR-799 读面详情（有界、按需查询、无定时器）——
        Message::EventDetail(index) => {
            state.event_selected = Some(index);
            state.event_detail = Some(match state.snapshot.events.get(index) {
                None => state
                    .texts
                    .resolve("gui.detail.index_out_of_range")
                    .to_string(),
                Some(row) => {
                    let event_id = format!("E-{}", row.seq);
                    match state.source.event_detail(&event_id) {
                        Ok(summary) => truncate_detail(&summary),
                        Err(err) => {
                            format!("{}：{}", state.texts.resolve("gui.detail.failed"), err)
                        }
                    }
                }
            });
            return Task::none();
        }
        Message::TogglePanels => {
            if state.panels_open {
                state.panels_open = false;
                state.panel_status = None;
                return Task::none();
            }
            state.panels_open = true;
            state.panel_status = None;
            refresh_panels(state);
            state.refresh_fonts();
            state.refresh_hooks();
            state.refresh_mcp_trust();
            state.refresh_capabilities();
            state.refresh_automation();
            return Task::none();
        }
        Message::RefreshPanels => {
            if !state.turn_running {
                refresh_panels(state);
                state.refresh_fonts();
                state.refresh_hooks();
                state.refresh_mcp_trust();
                state.refresh_capabilities();
                state.refresh_automation();
            }
            return Task::none();
        }
        // 设置页二级导航与搜索（z.M.088）：只改本地界面状态，不触库、不重绘数据。
        Message::SettingsSectionPick(section) => {
            state.settings_section = section;
            return Task::none();
        }
        Message::SettingsFilterChanged(text) => {
            state.settings_filter = text;
            return Task::none();
        }
        Message::RevokeRule(tool) => {
            let Some(executor) = state.executor.clone() else {
                state.panel_status = Some(state.texts.resolve("gui.op.not_supported").to_string());
                return Task::none();
            };
            match executor.execute(FrontendCommand::ApprovalRuleRevoke {
                tool: tool.clone(),
                now_ms: now_ms(),
            }) {
                Ok(whcode_app::CommandOutcome::ApprovalRuleRevoked { removed, .. }) => {
                    let key = if removed {
                        "settings.panels.rules.revoked"
                    } else {
                        "settings.panels.rules.missing"
                    };
                    state.panel_status = Some(state.texts.resolve_fmt(key, &[("tool", &tool)]));
                }
                Ok(_) => {
                    state.panel_status = Some(
                        state
                            .texts
                            .resolve("settings.panels.rules.failed")
                            .to_string(),
                    );
                }
                Err(err) => {
                    state.panel_status = Some(format!(
                        "{}: {err}",
                        state.texts.resolve("settings.panels.rules.failed")
                    ));
                }
            }
            refresh_panels(state);
            return Task::none();
        }
    }
    Task::none()
}

/// 会话/任务/清理写命令统一入口：Capability 与确认语义由 `execute_command` 承担。
pub(crate) fn execute(state: &mut State, command: FrontendCommand) {
    let Some(executor) = state.executor.as_ref() else {
        state.op_feedback = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return;
    };
    match executor.execute(command) {
        Ok(outcome) => {
            state.op_feedback = Some(op_outcome_text(&outcome));
            state.op_mode = None;
            state.op_input.clear();
            // 写后刷新（FR-624 手动刷新语义的对齐：本端写入后本地立即可见）。
            state.prepare();
        }
        Err(err) => {
            state.op_feedback = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")))
        }
    }
}

/// 操作面板预览（破坏性命令 confirm=false；不写库、不写审计）。
pub(crate) fn op_preview(state: &mut State) {
    let Some(mode) = state.op_mode.clone() else {
        return;
    };
    let Some(executor) = state.executor.as_ref() else {
        state.op_feedback = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return;
    };
    let Some(session) = state.selected_session() else {
        state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
        return;
    };
    let now = now_ms();
    let outcome = match mode {
        OpMode::SessionArchive { archived } => executor.execute(FrontendCommand::SessionArchive {
            session_id: session,
            archived,
            confirm: false,
            now_ms: now,
        }),
        OpMode::SessionDelete => executor.execute(FrontendCommand::SessionDelete {
            session_id: session,
            confirm: false,
            now_ms: now,
        }),
        OpMode::Purge { before_ms } => executor.execute(FrontendCommand::PurgePreview {
            before_ms,
            now_ms: now,
        }),
        // T393：fork／rewind／plan 无预览语义（Confirmation::None），输入即确认；
        // restore 走破坏族两段式（预览不写工作区）。
        OpMode::SessionNew
        | OpMode::SessionRename
        | OpMode::SessionFork
        | OpMode::SessionRewind
        | OpMode::SessionPlanSet
        | OpMode::SessionPermissionModeSet
        | OpMode::ApprovalRuleWrite
        | OpMode::EventsExport
        | OpMode::CertWrite { .. } => return,
        OpMode::SessionRestore { exec_id } => {
            if exec_id.is_empty() {
                // 首次预览：取输入并冻结执行 ID（确认阶段不再重读）。
                let taken = std::mem::take(&mut state.op_input);
                state.op_mode = Some(OpMode::SessionRestore {
                    exec_id: taken.clone(),
                });
                executor.execute(FrontendCommand::SessionRestore {
                    session_id: session,
                    exec_id: taken,
                    workspace: std::path::PathBuf::new(),
                    confirm: false,
                })
            } else {
                return;
            }
        }
    };
    match outcome {
        Ok(result) => {
            // 预览不关面板：下一步 OpConfirm 才执行（FR-623 两段式）。
            state.op_feedback = Some(op_outcome_text(&result));
        }
        Err(err) => {
            state.op_feedback = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")))
        }
    }
}

/// 操作面板确认执行（confirm=true）。
pub(crate) fn op_confirm(state: &mut State) {
    let Some(mode) = state.op_mode.clone() else {
        return;
    };
    let now = now_ms();
    let command = match mode {
        OpMode::SessionNew => {
            let title = std::mem::take(&mut state.op_input);
            FrontendCommand::SessionNew {
                title,
                model: None,
                now_ms: now,
            }
        }
        OpMode::SessionRename => {
            let title = std::mem::take(&mut state.op_input);
            FrontendCommand::SessionRename {
                session_id: state.selected_session().unwrap_or_default(),
                title,
                now_ms: now,
            }
        }
        OpMode::SessionArchive { archived } => FrontendCommand::SessionArchive {
            session_id: state.selected_session().unwrap_or_default(),
            archived,
            confirm: true,
            now_ms: now,
        },
        OpMode::SessionDelete => FrontendCommand::SessionDelete {
            session_id: state.selected_session().unwrap_or_default(),
            confirm: true,
            now_ms: now,
        },
        OpMode::Purge { before_ms } => FrontendCommand::PurgeExecute {
            before_ms,
            confirm: true,
            now_ms: now,
        },
        OpMode::SessionFork => {
            let at_seq = std::mem::take(&mut state.op_input);
            let Ok(at_seq) = at_seq.trim().parse::<i64>() else {
                state.op_mode = None;
                state.op_feedback = Some("分叉序号必须是非负整数（0＝空分叉）".to_string());
                return;
            };
            FrontendCommand::SessionFork {
                source_session: state.selected_session().unwrap_or_default(),
                at_seq,
                title: None,
                now_ms: now,
            }
        }
        OpMode::SessionRewind => {
            let to_seq = std::mem::take(&mut state.op_input);
            let Ok(to_seq) = to_seq.trim().parse::<i64>() else {
                state.op_mode = None;
                state.op_feedback = Some("回退序号必须是非负整数（0＝会话起点）".to_string());
                return;
            };
            FrontendCommand::SessionRewind {
                session_id: state.selected_session().unwrap_or_default(),
                to_seq,
            }
        }
        OpMode::SessionRestore { exec_id } => FrontendCommand::SessionRestore {
            session_id: state.selected_session().unwrap_or_default(),
            // 执行 ID 由预览阶段冻结（FR-776：确认执行与预览同一目标）。
            exec_id,
            workspace: std::path::PathBuf::new(),
            confirm: true,
        },
        OpMode::SessionPlanSet => {
            let active_input = std::mem::take(&mut state.op_input);
            let active = match active_input.trim().to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => {
                    state.op_mode = None;
                    state.op_feedback = Some("计划模式：请输入 on 或 off".to_string());
                    return;
                }
            };
            FrontendCommand::SessionPlanSet {
                session_id: state.selected_session().unwrap_or_default(),
                active,
            }
        }
        OpMode::SessionPermissionModeSet => {
            let mode_input = std::mem::take(&mut state.op_input);
            match mode_input.trim().to_ascii_lowercase().as_str() {
                // 进入 yolo 是提权：先进入风险确认，确认前不执行（与上游确认框同语义）。
                "yolo" => {
                    state.op_mode = None;
                    state.yolo_pending = true;
                    return;
                }
                // 降回 ask 是收紧，无需确认。
                "ask" => FrontendCommand::SessionPermissionModeSet {
                    session_id: state.selected_session().unwrap_or_default(),
                    mode: "ask".to_string(),
                },
                _ => {
                    state.op_mode = None;
                    state.op_feedback = Some("权限模式：请输入 ask 或 yolo".to_string());
                    return;
                }
            }
        }
        // ADR-092／FR-800 批 3：审批规则写入——`工具名|allow|deny`（Ask 由门面拒绝）。
        OpMode::ApprovalRuleWrite => {
            let input = std::mem::take(&mut state.op_input);
            let parts: Vec<&str> = input.split('|').map(str::trim).collect();
            if parts.len() != 2 || parts[0].is_empty() {
                state.op_feedback = Some("规则：请按“工具名|allow|deny”填写".to_string());
                return;
            }
            let Some(rule) = whcode_domain::approval::ApprovalRule::parse(parts[1]) else {
                state.op_feedback = Some("规则：仅 allow／deny（ask 不支持记住）".to_string());
                return;
            };
            if rule == whcode_domain::approval::ApprovalRule::Ask {
                state.op_feedback = Some("规则：ask 不支持记住，请选 allow／deny".to_string());
                return;
            }
            FrontendCommand::ApprovalRuleWrite {
                tool: parts[0].to_string(),
                rule,
                now_ms: now_ms(),
            }
        }
        // ADR-092／FR-800 批 3：事件导出——`after_seq|limit`（默认 0|1000，有界）。
        OpMode::EventsExport => {
            let input = std::mem::take(&mut state.op_input);
            let parts: Vec<&str> = input.split('|').map(str::trim).collect();
            let (after, limit) = if input.trim().is_empty() {
                (0_i64, 1000_usize)
            } else if parts.len() != 2 {
                state.op_feedback = Some("导出：请按“起始序号|条数”填写（留空取默认）".to_string());
                return;
            } else {
                let Ok(after) = parts[0].parse::<i64>() else {
                    state.op_feedback = Some("导出：起始序号须为整数".to_string());
                    return;
                };
                let Ok(limit) = parts[1].parse::<usize>() else {
                    state.op_feedback = Some("导出：条数须为正整数".to_string());
                    return;
                };
                (after, limit)
            };
            FrontendCommand::EventsExport {
                session_id: state.selected_session().unwrap_or_default(),
                after_seq: after,
                limit,
                level: whcode_domain::trace::TraceLevel::Redacted,
            }
        }
        // ADR-092／FR-800 批 3：证书写（不含私钥上传——避免凭据进入输入控件）。
        OpMode::CertWrite(action) => {
            let input = std::mem::take(&mut state.op_input);
            let now = now_ms();
            use whcode_app::commands::CertWriteAction;
            let cert_action = match action {
                CertWriteUiAction::SetModes => {
                    let parts: Vec<&str> = input.split('|').map(str::trim).collect();
                    if parts.len() != 3 {
                        state.op_feedback = Some(
                            "档位：请按“出站|入站|确认”填写（如 builtin|builtin|false）"
                                .to_string(),
                        );
                        return;
                    }
                    let Ok(outbound) = whcode_domain::TrustMode::parse(parts[0]) else {
                        state.op_feedback = Some("档位：出站须为 builtin／system".to_string());
                        return;
                    };
                    let inbound = match parts[1] {
                        "builtin" => whcode_domain::InboundMode::Builtin,
                        "external" => whcode_domain::InboundMode::External,
                        "off" => whcode_domain::InboundMode::Off,
                        _ => {
                            state.op_feedback =
                                Some("档位：入站须为 builtin／external／off".to_string());
                            return;
                        }
                    };
                    let confirm = matches!(parts[2], "true" | "yes" | "1");
                    if inbound == whcode_domain::InboundMode::Off && !confirm {
                        state.op_feedback =
                            Some("降档到明文 HTTP 须显式确认（第三段 true）".to_string());
                        return;
                    }
                    CertWriteAction::SetModes {
                        outbound,
                        inbound,
                        confirm,
                        now_ms: now,
                    }
                }
                CertWriteUiAction::WriteExtraCa => {
                    if input.trim().is_empty() {
                        state.op_feedback = Some("CA：PEM 内容不能为空".to_string());
                        return;
                    }
                    CertWriteAction::WriteCa {
                        kind: whcode_app::cert::CaKind::Extra,
                        pem: input,
                        confirm: false,
                        now_ms: now,
                    }
                }
                CertWriteUiAction::ResetBuiltinCa => CertWriteAction::ResetCa {
                    kind: whcode_app::cert::CaKind::Builtin,
                    now_ms: now,
                },
                CertWriteUiAction::RegenerateServer => CertWriteAction::RegenerateServer {
                    required_sans: Vec::new(),
                    now_ms: now,
                },
            };
            FrontendCommand::CertWrite(cert_action)
        }
    };
    execute(state, command);
}

/// 任务操作（retry/abort；按下标索引快照任务行）。
pub(crate) fn task_action(state: &mut State, index: usize, abort: bool) {
    let Some(task) = state.snapshot.tasks.get(index) else {
        return;
    };
    let task_id = task.id.clone();
    let now = now_ms();
    let command = if abort {
        FrontendCommand::TaskAbort {
            task_id,
            now_ms: now,
        }
    } else {
        FrontendCommand::TaskRetry {
            task_id,
            now_ms: now,
        }
    };
    execute(state, command);
}

/// `CommandOutcome` 的人可读摘要（不复制模型正文；事件已入库）。
#[allow(
    clippy::match_same_arms,
    reason = "各 CommandOutcome 变体的摘要字面量与字段不同，仅结构相似；逐臂展开保留变体语义，合并会掩盖差异"
)]
pub(crate) fn op_outcome_text(outcome: &whcode_app::commands::CommandOutcome) -> String {
    match outcome {
        whcode_app::commands::CommandOutcome::Session(row) => {
            format!("session={} title={}", row.id, row.title)
        }
        whcode_app::commands::CommandOutcome::SessionArchivePreview {
            session,
            target_archived,
        } => format!(
            "preview: session={} -> archived={}",
            session.id, target_archived
        ),
        whcode_app::commands::CommandOutcome::SessionDeletePreview(preview) => {
            format!("preview: sessions={}", preview.counts.sessions)
        }
        whcode_app::commands::CommandOutcome::SessionDeleted(result) => {
            format!("deleted_sessions={}", result.deleted_sessions.len())
        }
        whcode_app::commands::CommandOutcome::Task(row) => {
            format!("task={} status={}", row.id, row.status.as_str())
        }
        whcode_app::commands::CommandOutcome::PurgePreview(preview) => {
            format!("preview: cutoff_ms={}", preview.cutoff_ms)
        }
        whcode_app::commands::CommandOutcome::PurgeExecuted(result) => {
            format!(
                "purged: sessions={} tasks={}",
                result.deleted.sessions, result.deleted.tasks
            )
        }
        whcode_app::commands::CommandOutcome::ApprovalRulesListed { rules } => {
            let body = rules
                .iter()
                .map(|row| format!("{}={}", row.tool, row.rule.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
            format!("approval_rules: {body}")
        }
        whcode_app::commands::CommandOutcome::ApprovalRuleRevoked { tool, removed } => {
            format!("approval_rule={tool} removed={removed}")
        }
        // T391（ADR-089 批 2）：fork／rewind／restore／plan 门面结果的人可读摘要。
        whcode_app::commands::CommandOutcome::SessionForked(fork) => format!(
            "forked: {} <- {} at={} events={}",
            fork.session.id, fork.source_session, fork.forked_at_seq, fork.inherited_events
        ),
        whcode_app::commands::CommandOutcome::SessionRewound(view) => format!(
            "rewound: target={}",
            view.target_seq
                .map(|seq| seq.to_string())
                .unwrap_or("none".into())
        ),
        whcode_app::commands::CommandOutcome::SessionSearched(hits) => {
            format!("search: hits={}", hits.len())
        }
        whcode_app::commands::CommandOutcome::PreimageRestorePreview(rows) => {
            format!("restore preview: files={}", rows.len())
        }
        whcode_app::commands::CommandOutcome::PreimageRestored { results } => {
            format!("restored: files={}", results.len())
        }
        // T465／FR-835：工作区 Git 写面结果（路径数与是否真正提交，不回显说明正文）。
        whcode_app::commands::CommandOutcome::GitStaged(outcome) => {
            format!(
                "git staged={} paths={}",
                outcome.staged,
                outcome.paths.len()
            )
        }
        whcode_app::commands::CommandOutcome::GitCommitted(outcome) => {
            format!("git committed={}", outcome.committed)
        }
        whcode_app::commands::CommandOutcome::PlanSet(plan) => {
            format!("plan_mode={}", plan.active)
        }
        whcode_app::commands::CommandOutcome::PermissionModeSet(mode) => {
            format!("permission_mode={}", mode.mode)
        }
        whcode_app::commands::CommandOutcome::Goal(goal) => {
            format!("goal status={} seq={}", goal.status, goal.seq)
        }
        whcode_app::commands::CommandOutcome::Draft { session_id, body } => {
            format!("draft session={session_id} present={}", body.is_some())
        }
        whcode_app::commands::CommandOutcome::Layout(layout) => match layout {
            Some(layout) => format!("layout panes={} focus={}", layout.pane_count, layout.focus),
            None => "layout=default".to_string(),
        },
        whcode_app::commands::CommandOutcome::FileChanges(summary) => {
            format!("file_changes files={}", summary.files.len())
        }
        whcode_app::commands::CommandOutcome::Todos(view) => {
            format!(
                "todos items={} seq={}",
                view.items.len(),
                view.seq.is_some()
            )
        }
        // ADR-092／FR-800 批 2：运行时管理结果（不回显凭据，仅稳定名与状态）。
        whcode_app::commands::CommandOutcome::RuntimeStatus(view) => {
            format!(
                "runtime={} enabled={} version={}",
                view.name, view.enabled, view.version
            )
        }
        // ADR-092／FR-800 批 3：审批规则写入／事件导出（有界摘要，不回显正文）。
        whcode_app::commands::CommandOutcome::ApprovalRuleWritten { tool, rule } => {
            format!("approval_rule={tool} rule={}", rule.as_str())
        }
        whcode_app::commands::CommandOutcome::EventsExported(export) => {
            format!(
                "export: events={} states={} trace={} redacted={}",
                export.events.len(),
                export.states.len(),
                export.trace_level,
                export.redacted
            )
        }
        // ADR-092／FR-800 批 3：证书写结果只显示档位与重启提示，不回显 PEM／私钥。
        whcode_app::commands::CommandOutcome::CertWritten(status) => {
            format!(
                "cert: outbound={} inbound={} restart_required={}",
                status.outbound.mode.as_str(),
                status.inbound.mode.as_str(),
                status.restart_required
            )
        }
    }
}
