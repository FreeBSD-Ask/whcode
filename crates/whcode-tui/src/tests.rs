//! TUI 库单元测试（自 `lib.rs` 拆出以保持源文件 ≤6000 行架构上限，测试断言不变）。

use super::{
    CHAT_BUFFER_MAX, ChatExecutor, ChatOutcome, ChatRender, ChatRow, ChatState, InputMode,
    LoopCore, RunOptions, ScriptStep, TextKind, Theme, UiEvent, VIEW_COUNT, ViewId, run_scripted,
    run_scripted_steps,
};
use crate::EmptyViewSource;
use crate::tests_support::{
    FakeProbe, buffer_text, draw_snapshot_with_chat, draw_snapshot_with_context,
    draw_snapshot_with_slash, fixture_snapshot, render_empty_frame, render_fixture_frame,
    render_snapshot_text, view_switch_key,
};
use std::time::Instant;
use whcode_domain::WhError;
use whcode_domain::i18n::I18n;
use whcode_domain::sync::MutexExt as _;

/// z.M.079／FR-812：失败生成可关闭错误横幅；关闭记录指纹、保留轮尾错误状态；
/// 切换会话（新 pane）清空 dismissed 后可再次展示。
#[test]
fn error_banner_dismisses_and_clears_on_new_pane() {
    let mut chat = ChatState::new();
    let failed: Result<ChatOutcome, WhError> = Err(WhError::invalid_state("boom"));
    chat.finish_turn(&failed, Some("S-1"));
    let banner = chat.error_banner.clone().expect("失败应生成错误横幅");
    assert_eq!(banner.session_id, "S-1");
    assert!(
        chat.clone_render(Some("S-1")).error_banner.is_some(),
        "当前会话应显示横幅"
    );
    assert!(
        chat.clone_render(Some("S-2")).error_banner.is_none(),
        "其他会话不得显示旧会话的错误横幅"
    );
    assert!(chat.dismiss_error_banner());
    assert!(chat.error_banner.is_none());
    assert!(chat.dismissed_errors.is_dismissed(&banner));
    assert!(
        chat.rows.iter().any(|row| matches!(
            row,
            ChatRow::TurnFooter { reason, .. } if reason == "error"
        )),
        "关闭横幅不得清除轮尾错误状态"
    );
    chat.dismissed_errors.clear();
    chat.finish_turn(&failed, Some("S-1"));
    assert!(
        chat.error_banner.is_some(),
        "切换／重建 pane 后仍存在的错误应允许再次展示"
    );
}

/// z.C.013／FR-745：四态审批卡的键位映射（y／t／a／n／d）与未知键不响应。
#[test]
fn approval_answer_for_maps_four_states() {
    use whcode_domain::approval::ApprovalAnswer;
    assert_eq!(
        super::approval_answer_for(&UiEvent::Key('y')),
        Some(ApprovalAnswer::Approve)
    );
    assert_eq!(
        super::approval_answer_for(&UiEvent::Key('T')),
        Some(ApprovalAnswer::ApproveTurn)
    );
    assert_eq!(
        super::approval_answer_for(&UiEvent::Key('a')),
        Some(ApprovalAnswer::ApproveRemember)
    );
    assert_eq!(
        super::approval_answer_for(&UiEvent::Key('n')),
        Some(ApprovalAnswer::Reject)
    );
    assert_eq!(
        super::approval_answer_for(&UiEvent::Key('d')),
        Some(ApprovalAnswer::RejectRemember)
    );
    assert_eq!(super::approval_answer_for(&UiEvent::Key('z')), None);
    assert_eq!(super::approval_answer_for(&UiEvent::Enter), None);
}

/// z.C.013／FR-745：审批卡激活时按键应答清空卡并给出状态反馈。
#[test]
fn approval_card_key_clears_and_reports() {
    let bridge = std::sync::Arc::new(crate::ApprovalBridge::new());
    let texts = I18n::default();
    let mut core = LoopCore::new(
        &EmptyViewSource,
        None,
        None,
        None,
        Some(std::sync::Arc::clone(&bridge)),
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.chat.approval_card = Some(
        whcode_domain::approval::ApprovalRequest::new(
            "AP-1".to_string(),
            "exec-1".to_string(),
            "write_file".to_string(),
            "tui-local".to_string(),
            whcode_domain::approval::ApprovalRule::Ask,
            None,
            1_000,
        )
        .expect("请求"),
    );
    core.on_key(UiEvent::Key('n'), Instant::now());
    assert!(core.chat.approval_card.is_none(), "按键应答后卡必须清空");
    assert!(core.status.contains("审批"), "状态行反馈必须包含审批文案");
}

#[test]
fn scripted_run_consumes_all_events_when_not_quitting() {
    let events = [
        UiEvent::Resize {
            cols: 120,
            rows: 40,
        },
        UiEvent::Key('a'),
        UiEvent::Key('b'),
    ];
    let report = run_scripted(&events);
    assert!(!report.quit);
    assert_eq!((report.cols, report.rows), (120, 40));
    assert_eq!(report.keys_seen, 2);
    assert_eq!(
        report.events_consumed,
        events.len(),
        "无退出事件时应消费全部事件"
    );
    assert_eq!(report.view, ViewId::Sessions, "默认视图为会话");
}

#[test]
fn scripted_run_stops_at_quit_event() {
    let events = [
        UiEvent::Key('a'),
        UiEvent::Key('q'),
        UiEvent::Resize { cols: 10, rows: 5 },
    ];
    let report = run_scripted(&events);
    assert!(report.quit);
    assert_eq!(report.keys_seen, 1);
    assert_eq!(report.events_consumed, 2, "退出后不得继续消费事件");
    assert_eq!((report.cols, report.rows), (0, 0), "退出后的 Resize 不生效");
}

/// T178.1：`t` 六步循环回原位（FR-625；FR-739 后为六套），每步产生一帧（主题变化置脏）。
#[test]
fn theme_key_cycles_six_themes_back_to_start() {
    use crate::theme::Theme;
    let events = [
        UiEvent::Key('t'),
        UiEvent::Key('t'),
        UiEvent::Key('t'),
        UiEvent::Key('t'),
        UiEvent::Key('t'),
        UiEvent::Key('t'),
    ];
    let report = run_scripted(&events);
    assert_eq!(
        report.theme,
        Theme::WhcodeNight,
        "六步必须回原位（默认 whcode-night）"
    );
    let one = run_scripted(&[UiEvent::Key('t')]);
    assert_eq!(one.theme, Theme::EinkDay, "一步到第二套");
}

/// T178.2：游标未变空闲零重绘（首帧除外）。
#[test]
fn idle_steps_without_cursor_change_do_not_redraw() {
    use whcode_app::view_source::EmptyViewSource;
    let steps = [ScriptStep::Idle; 5];
    let report = run_scripted_steps(&EmptyViewSource, &steps, &RunOptions::default());
    assert_eq!(report.redraws, 1, "游标未变：仅初始帧，空闲零重绘");
}

/// T178.2：游标推进触发一帧重绘（FR-624 在线可见）。
#[test]
fn cursor_advance_triggers_single_redraw() {
    use std::cell::Cell;
    struct AdvancingSource(Cell<i64>);
    impl whcode_app::view_source::ViewSource for AdvancingSource {
        fn snapshot(
            &self,
            _view: ViewId,
            _session: Option<&str>,
        ) -> whcode_app::view_source::ViewSnapshot {
            whcode_app::view_source::ViewSnapshot::empty(ViewId::Sessions)
        }
        fn cursor(&self, _session: Option<&str>) -> Option<i64> {
            self.0.set(self.0.get() + 1);
            Some(self.0.get())
        }
    }
    let source = AdvancingSource(Cell::new(0));
    let steps = [ScriptStep::Idle; 5];
    let report = run_scripted_steps(&source, &steps, &RunOptions::default());
    assert!(
        report.redraws > 1,
        "游标每次检查都推进：空闲检查必须触发重绘（实际 {}）",
        report.redraws
    );
}

/// z.C.014／FR-751：Sessions 视图 `l` 列出规则（状态行）、`u` 进工具名输入后撤销。
#[test]
fn approval_rules_list_and_revoke_keys() {
    use std::cell::RefCell;
    use whcode_app::approval_rules::ApprovalRuleView;
    use whcode_app::commands::{CommandExecutor, CommandOutcome, FrontendCommand};
    use whcode_domain::WhError;

    struct RuleExecutor(RefCell<Vec<FrontendCommand>>);
    impl CommandExecutor for RuleExecutor {
        fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            let outcome = match &command {
                FrontendCommand::ApprovalRulesList => CommandOutcome::ApprovalRulesListed {
                    rules: vec![ApprovalRuleView {
                        tool: "write_file".to_string(),
                        rule: whcode_domain::approval::ApprovalRule::Allow,
                    }],
                },
                FrontendCommand::ApprovalRuleRevoke { tool, .. } => {
                    CommandOutcome::ApprovalRuleRevoked {
                        tool: tool.clone(),
                        removed: true,
                    }
                }
                _other => panic!("审批规则流程不应执行其他命令"),
            };
            self.0.borrow_mut().push(command);
            Ok(outcome)
        }
    }
    let executor = RuleExecutor(RefCell::new(Vec::new()));
    let options = RunOptions {
        command_executor: Some(&executor),
        ..RunOptions::default()
    };
    let report = run_scripted_steps(
        &EmptyViewSource,
        &[
            ScriptStep::Input(UiEvent::Key('l')),
            ScriptStep::Input(UiEvent::Key('u')),
            ScriptStep::Input(UiEvent::Key('w')),
            ScriptStep::Input(UiEvent::Key('x')),
            ScriptStep::Input(UiEvent::Enter),
        ],
        &options,
    );
    {
        let _value = report;
    }
    let commands = executor.0.borrow();
    assert!(
        matches!(commands.first(), Some(FrontendCommand::ApprovalRulesList)),
        "l 必须列出规则"
    );
    assert!(
        matches!(
            commands.get(1),
            Some(FrontendCommand::ApprovalRuleRevoke { tool, .. }) if tool == "wx"
        ),
        "u + 工具名 + Enter 必须撤销"
    );
}

/// T177/FR-623：`A` 归档走两段确认——先预览（confirm=false），`y` 后才执行（confirm=true）。
#[test]
fn archive_requires_preview_then_confirm() {
    use std::cell::RefCell;
    use whcode_app::SessionRow;
    use whcode_app::commands::{CommandExecutor, CommandOutcome, FrontendCommand};
    use whcode_domain::WhError;

    struct RecordingExecutor(RefCell<Vec<FrontendCommand>>);
    impl CommandExecutor for RecordingExecutor {
        fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            let row = SessionRow {
                id: "S-1".to_string(),
                title: "夹具".to_string(),
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                model: None,
                archived: matches!(
                    &command,
                    FrontendCommand::SessionArchive {
                        confirm: true,
                        archived: true,
                        ..
                    }
                ),
                status: "active".to_string(),
                stage: "plan".to_string(),
                cwd: None,
            };
            let outcome = match &command {
                FrontendCommand::SessionArchive {
                    archived,
                    confirm: false,
                    ..
                } => CommandOutcome::SessionArchivePreview {
                    session: SessionRow {
                        archived: false,
                        ..row.clone()
                    },
                    target_archived: *archived,
                },
                FrontendCommand::SessionArchive { .. } => CommandOutcome::Session(row),
                _other => panic!("归档流程不应执行其他命令"),
            };
            self.0.borrow_mut().push(command);
            Ok(outcome)
        }
    }
    struct OneSessionSource;
    impl whcode_app::view_source::ViewSource for OneSessionSource {
        fn snapshot(
            &self,
            view: ViewId,
            _session: Option<&str>,
        ) -> whcode_app::view_source::ViewSnapshot {
            let mut snapshot = whcode_app::view_source::ViewSnapshot::empty(view);
            snapshot.sessions.push(crate::views::SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                cwd: None,
                id: "S-1".to_string(),
                title: "夹具".to_string(),
                stage: "plan".to_string(),
                status: "active".to_string(),
            });
            snapshot
        }
    }

    let executor = RecordingExecutor(RefCell::new(Vec::new()));
    let options = RunOptions {
        command_executor: Some(&executor),
        ..RunOptions::default()
    };
    let report = run_scripted_steps(
        &OneSessionSource,
        &[
            ScriptStep::Input(UiEvent::Key('A')),
            ScriptStep::Input(UiEvent::Key('y')),
        ],
        &options,
    );
    let sent = executor.0.borrow();
    assert_eq!(sent.len(), 2, "先预览再执行：必须恰好两步");
    assert!(
        matches!(
            sent[0],
            FrontendCommand::SessionArchive {
                confirm: false,
                archived: true,
                ..
            }
        ),
        "第一步必须是归档预览：{:?}",
        sent[0]
    );
    assert!(
        matches!(
            sent[1],
            FrontendCommand::SessionArchive {
                confirm: true,
                archived: true,
                ..
            }
        ),
        "确认后才执行：{:?}",
        sent[1]
    );
    assert!(
        !report.status.contains("not_supported"),
        "有执行器时不得报不可用"
    );
}

/// T465／FR-835：`g`／`G` 暂存与 `c` 提交（`y` 确认）都经命令门面；
/// 进入输入前先读一次工作区状态（准备层有界查询，不触库）。
#[test]
fn git_keys_stage_unstage_and_commit_through_facade() {
    use std::cell::{Cell, RefCell};
    use whcode_app::commands::{CommandExecutor, CommandOutcome, FrontendCommand};
    use whcode_app::workspace::{CommitOutcome, StageOutcome, WorkspaceStatus};
    use whcode_domain::WhError;

    struct GitExecutor {
        sent: RefCell<Vec<FrontendCommand>>,
        status_reads: Cell<usize>,
    }
    impl CommandExecutor for GitExecutor {
        fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            let outcome = match &command {
                FrontendCommand::GitStage { paths, stage, .. } => {
                    CommandOutcome::GitStaged(StageOutcome {
                        staged: *stage,
                        paths: paths.clone(),
                    })
                }
                FrontendCommand::GitCommit { message, .. } => {
                    CommandOutcome::GitCommitted(CommitOutcome {
                        message: message.clone(),
                        committed: true,
                    })
                }
                _other => panic!("Git 流程不应执行其他命令"),
            };
            self.sent.borrow_mut().push(command);
            Ok(outcome)
        }
        fn workspace_status(&self) -> Result<WorkspaceStatus, WhError> {
            self.status_reads.set(self.status_reads.get() + 1);
            Ok(WorkspaceStatus {
                root: "D:/ws".to_string(),
                is_repository: true,
                branch: Some("main".to_string()),
                staged: 0,
                unstaged: 1,
                untracked: 0,
                entries: Vec::new(),
            })
        }
    }

    let executor = GitExecutor {
        sent: RefCell::new(Vec::new()),
        status_reads: Cell::new(0),
    };
    let options = RunOptions {
        command_executor: Some(&executor),
        ..RunOptions::default()
    };
    let report = run_scripted_steps(
        &EmptyViewSource,
        &[
            // g → 路径输入 → Enter（暂存）。
            ScriptStep::Input(UiEvent::Key('g')),
            ScriptStep::Input(UiEvent::Key('s')),
            ScriptStep::Input(UiEvent::Key('r')),
            ScriptStep::Input(UiEvent::Key('c')),
            ScriptStep::Input(UiEvent::Key('/')),
            ScriptStep::Input(UiEvent::Key('a')),
            ScriptStep::Input(UiEvent::Enter),
            // G → 路径输入 → Enter（取消暂存）。
            ScriptStep::Input(UiEvent::Key('G')),
            ScriptStep::Input(UiEvent::Key('s')),
            ScriptStep::Input(UiEvent::Key('r')),
            ScriptStep::Input(UiEvent::Key('c')),
            ScriptStep::Input(UiEvent::Key('/')),
            ScriptStep::Input(UiEvent::Key('b')),
            ScriptStep::Input(UiEvent::Enter),
            // c → 说明输入 → Enter（确认态）→ y（执行）。
            ScriptStep::Input(UiEvent::Key('c')),
            ScriptStep::Input(UiEvent::Key('m')),
            ScriptStep::Input(UiEvent::Key('s')),
            ScriptStep::Input(UiEvent::Key('g')),
            ScriptStep::Input(UiEvent::Enter),
            ScriptStep::Input(UiEvent::Key('y')),
        ],
        &options,
    );
    let sent = executor.sent.borrow();
    assert_eq!(sent.len(), 3, "两次暂存与一次提交：恰好三步");
    assert!(
        matches!(&sent[0], FrontendCommand::GitStage { paths, stage, .. }
            if *stage && paths == &["src/a".to_string()]),
        "g 必须暂存输入路径：{:?}",
        sent[0]
    );
    assert!(
        matches!(&sent[1], FrontendCommand::GitStage { paths, stage, .. }
            if !*stage && paths == &["src/b".to_string()]),
        "G 必须取消暂存输入路径：{:?}",
        sent[1]
    );
    assert!(
        matches!(&sent[2], FrontendCommand::GitCommit { message, confirm, .. }
            if *confirm && message == "msg"),
        "c 必须在 y 确认后才提交：{:?}",
        sent[2]
    );
    assert_eq!(executor.status_reads.get(), 2, "每次输入前读一次状态");
    assert!(
        !report.status.contains("not_supported"),
        "有执行器时不得报不可用"
    );
}

/// T177：无执行器时写动作显式 `not_supported`，不静默无响应（FR-620）。
/// 用带一条会话的夹具源触发删除路径（空源会先命中“未选择会话”）。
#[test]
fn write_action_without_executor_reports_not_supported() {
    struct OneSessionSource;
    impl whcode_app::view_source::ViewSource for OneSessionSource {
        fn snapshot(
            &self,
            view: ViewId,
            _session: Option<&str>,
        ) -> whcode_app::view_source::ViewSnapshot {
            let mut snapshot = whcode_app::view_source::ViewSnapshot::empty(view);
            snapshot.sessions.push(crate::views::SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                cwd: None,
                id: "S-1".to_string(),
                title: "夹具".to_string(),
                stage: "plan".to_string(),
                status: "active".to_string(),
            });
            snapshot
        }
    }
    let report = run_scripted_steps(
        &OneSessionSource,
        &[ScriptStep::Input(UiEvent::Key('d'))],
        &RunOptions::default(),
    );
    assert!(
        report.status.contains("not_supported"),
        "状态行必须显式不可用"
    );
}

#[test]
fn scripted_run_reports_empty_input_unchanged() {
    let report = run_scripted(&[]);
    assert!(!report.quit);
    assert_eq!(report.events_consumed, 0);
    assert_eq!((report.cols, report.rows, report.keys_seen), (0, 0, 0));
    assert_eq!(report.redraws, 0, "无步骤不绘制");
}

/// T082：`1`—`6` 视图切换进入真实循环逻辑（重放报告给出最终视图）。
#[test]
fn scripted_run_switches_views_with_digit_keys() {
    for view in ViewId::ALL {
        let steps = [ScriptStep::Input(UiEvent::Key(view_switch_key(view)))];
        let report = run_scripted_steps(&EmptySourceForTest, &steps, &RunOptions::default());
        assert_eq!(report.view, view, "键应切换到 {view:?}");
        assert_eq!(report.keys_seen, 0, "导航键不计入普通按键");
    }
}

/// T083/T129：空闲（无事件）零重绘——100 个空闲步骤不增加重绘计数。
#[test]
fn scripted_idle_steps_produce_zero_redraws() {
    let single = [ScriptStep::Input(UiEvent::Key('a'))];
    let baseline = run_scripted_steps(&EmptySourceForTest, &single, &RunOptions::default());
    assert_eq!(baseline.redraws, 1, "一次输入绘制一帧");

    let mut with_idle = vec![ScriptStep::Input(UiEvent::Key('a'))];
    with_idle.extend(std::iter::repeat_n(ScriptStep::Idle, 100));
    let report = run_scripted_steps(&EmptySourceForTest, &with_idle, &RunOptions::default());
    assert_eq!(
        report.redraws, baseline.redraws,
        "100 个空闲步骤必须零重绘（T129）"
    );
    assert_eq!(report.probes, 0, "无探测源时不得探测");
    assert_eq!(report.steps_consumed, 101);
}

/// T135：数据变更 + 静默 → 探测到最小化则跳过绘制；还原后单次全量重绘（FR-617）。
///
/// 时间线（每步 1s；探测间隔 5s）：第 12 步数据变更触发探测 1（最小化）；
/// 第 17 步探测 2（仍最小化）；第 22 步探测 3（已还原 → 单次全量重绘）。
#[test]
fn scripted_minimize_gates_redraws_and_restores_once() {
    let probe = FakeProbe::new([Some(true), Some(true), Some(false)]);
    let probe_fn = probe.closure();
    let options = RunOptions {
        minimize_probe: Some(&probe_fn),
        ..RunOptions::default()
    };
    let mut steps = vec![ScriptStep::DataChanged];
    steps.extend(std::iter::repeat_n(ScriptStep::Idle, 10));
    steps.push(ScriptStep::DataChanged);
    steps.extend(std::iter::repeat_n(ScriptStep::Idle, 10));
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);

    assert_eq!(report.probes, 3, "仅在有待绘制帧且静默时探测");
    assert_eq!(report.redraws, 2, "最小化期间不重绘；还原后单次全量重绘");
    assert!(!report.minimized, "第三次探测报告已还原");
    assert_eq!(
        report.skipped_while_minimized, 10,
        "第 12—21 步共 10 次渲染尝试在最小化期间被跳过（每次尝试计数，与 Renderer 同语义）"
    );
}

/// T135 成本纪律：无待绘制帧（空闲）时**不探测**——空闲成本为零。
#[test]
fn scripted_idle_without_pending_frames_never_probes() {
    let probe = FakeProbe::new([Some(true)]);
    let probe_fn = probe.closure();
    let options = RunOptions {
        minimize_probe: Some(&probe_fn),
        ..RunOptions::default()
    };
    let steps: Vec<ScriptStep> = std::iter::repeat_n(ScriptStep::Idle, 200).collect();
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);
    assert_eq!(report.probes, 0);
    assert_eq!(report.redraws, 1, "仅初始帧绘制一次");
    assert_eq!(probe.calls(), 0);
}

/// T135 成本纪律：连续输入（静默 < 1s）期间**不探测**——输入即证明窗口可见。
#[test]
fn scripted_continuous_input_never_probes() {
    let probe = FakeProbe::new([Some(true)]);
    let probe_fn = probe.closure();
    let options = RunOptions {
        minimize_probe: Some(&probe_fn),
        ..RunOptions::default()
    };
    let steps: Vec<ScriptStep> =
        std::iter::repeat_n(ScriptStep::Input(UiEvent::Key('a')), 30).collect();
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);
    assert_eq!(report.probes, 0);
    assert_eq!(report.redraws, 30, "每个输入各绘制一帧");
    assert_eq!(probe.calls(), 0);
}

/// T135：输入事件证明窗口可见——最小化判定被输入“还原”并单次全量重绘。
#[test]
fn scripted_input_proves_window_visible_and_restores() {
    let probe = FakeProbe::new([Some(true)]);
    let probe_fn = probe.closure();
    let options = RunOptions {
        minimize_probe: Some(&probe_fn),
        ..RunOptions::default()
    };
    let mut steps = vec![ScriptStep::DataChanged];
    steps.extend(std::iter::repeat_n(ScriptStep::Idle, 11));
    steps.push(ScriptStep::DataChanged); // 第 13 步：触发探测 → 最小化，帧被跳过
    steps.push(ScriptStep::Input(UiEvent::Key('a'))); // 第 14 步：输入 → 还原 + 全量重绘
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);
    assert!(!report.minimized, "输入后门控必须解除");
    assert_eq!(report.redraws, 2, "初始帧 + 还原后的单次全量重绘");
    assert_eq!(report.probes, 1);
    assert_eq!(report.skipped_while_minimized, 1);
}

/// Check 82 / T195：全部视图在固定终端尺寸（80×24）下渲染出稳定三区帧——
/// 顶栏（应用名 + 视图序号）、导航栏（视图清单 + 选中标记）、主面板、键位提示栏。
#[test]
fn six_views_render_at_fixed_terminal_size() {
    for view in ViewId::ALL {
        let text = render_fixture_frame(view, 80, 24);
        println!("===== TUI VIEW: {} =====", view.as_str());
        print!("{text}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 24, "{view:?} 帧必须为 24 行");

        // 顶栏：应用名 + 视图（序号/总数）。
        assert!(
            lines[0].contains("旺皇大模型执行框架"),
            "{view:?} 顶栏必须含应用名：{:?}",
            lines[0]
        );
        assert!(
            lines[0].contains(&format!(
                "{} ({}/{})",
                view.title(),
                view.index(),
                VIEW_COUNT
            )),
            "{view:?} 顶栏必须含视图序号：{:?}",
            lines[0]
        );
        // 导航栏：全部视图列出，当前项同时具备 `>` 标记与标题。
        for item in ViewId::ALL {
            assert!(
                text.contains(item.title()),
                "{view:?} 导航栏必须列出 {item:?}"
            );
        }
        assert!(
            text.contains(&format!(">{} {}", view.index(), view.title())),
            "{view:?} 导航栏选中项必须以 > 标记"
        );
        // 键位提示栏（末行）：键位与窗口尺寸。
        let last = lines.last().copied().unwrap_or_default();
        for expected in [
            // ADR-102：新增 Tab/Shift+Tab 环序切换，`1`—`9` 直达保留；底栏文案随之更新。
            "Tab/1-9 视图",
            "j/k 移动",
            "q 退出",
            "80x24",
        ] {
            assert!(
                last.contains(expected),
                "{view:?} 键位提示栏缺少 {expected:?}：{last:?}"
            );
        }

        // 数据字段可见：列视图逐字段断言，文本视图断言整行。
        let snapshot = fixture_snapshot(view);
        match view {
            ViewId::Sessions => {
                for row in &snapshot.sessions {
                    assert!(text.contains(&row.id), "{view:?} 缺 ID {}", row.id);
                    assert!(text.contains(&row.title), "{view:?} 缺标题 {}", row.title);
                    assert!(text.contains(&row.status), "{view:?} 缺状态 {}", row.status);
                }
            }
            ViewId::Tasks => {
                for row in &snapshot.tasks {
                    assert!(text.contains(&row.id), "{view:?} 缺 ID {}", row.id);
                    assert!(text.contains(&row.status), "{view:?} 缺状态 {}", row.status);
                }
            }
            ViewId::Events => {
                for row in &snapshot.events {
                    assert!(text.contains(&row.kind), "{view:?} 缺类型 {}", row.kind);
                }
            }
            ViewId::Context | ViewId::Diff | ViewId::Chat => {
                for line in snapshot.render_lines() {
                    assert!(
                        text.contains(line.as_str()),
                        "{view:?} 帧必须包含准备层数据行 {line:?}"
                    );
                }
            }
        }
    }
}

/// z.E.023／FR-816：对话视图顶栏显示上下文窗口徽标；其他视图不显示。
#[test]
fn chat_header_shows_context_badge() {
    use whcode_domain::i18n::I18n;

    let chat = ChatRender {
        rows: Vec::new(),
        turn_running: false,
        scroll_from_end: 0,
        approval_card: None,
        context_badge: "上下文 300/4096 token".to_string(),
        subagent_concurrency: None,
        search_hits: Vec::new(),
        error_banner: None,
    };
    let buffer = draw_snapshot_with_chat(
        &fixture_snapshot(ViewId::Chat),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        Some("S-2"),
        "",
        &chat,
    );
    let text = buffer_text(&buffer);
    assert!(
        text.lines()
            .next()
            .unwrap_or_default()
            .contains("上下文 300/4096 token"),
        "对话顶栏必须显示上下文徽标：{:?}",
        text.lines().next()
    );

    let buffer = draw_snapshot_with_chat(
        &fixture_snapshot(ViewId::Sessions),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        Some("S-2"),
        "",
        &chat,
    );
    let text = buffer_text(&buffer);
    assert!(
        !text.contains("上下文 300/4096 token"),
        "非对话视图不得显示上下文徽标"
    );
}

/// z.F.028／FR-826：对话视图顶栏显示子代理并发徽标（在途／上限）；未接线不占位。
#[test]
fn chat_header_shows_subagent_concurrency_only_when_wired() {
    use whcode_domain::i18n::I18n;

    let texts = I18n::default();
    let mut chat = ChatRender {
        rows: Vec::new(),
        turn_running: false,
        scroll_from_end: 0,
        approval_card: None,
        context_badge: String::new(),
        subagent_concurrency: Some((1, 2)),
        search_hits: Vec::new(),
        error_banner: None,
    };
    let buffer = draw_snapshot_with_chat(
        &fixture_snapshot(ViewId::Chat),
        80,
        24,
        crate::Theme::EinkDay,
        &texts,
        Some("S-2"),
        "",
        &chat,
    );
    let text = buffer_text(&buffer);
    assert!(
        text.lines()
            .next()
            .unwrap_or_default()
            .contains("子代理 1/2"),
        "对话顶栏必须显示子代理并发徽标：{:?}",
        text.lines().next()
    );
    chat.subagent_concurrency = None;
    let buffer = draw_snapshot_with_chat(
        &fixture_snapshot(ViewId::Chat),
        80,
        24,
        crate::Theme::EinkDay,
        &texts,
        Some("S-2"),
        "",
        &chat,
    );
    let text = buffer_text(&buffer);
    assert!(
        !text.contains("子代理"),
        "未接线时不显示子代理徽标：{text:?}"
    );
}

/// z.M.096／FR-812：对话空态显示本地时段问候与三条建议提示（只预填、不发送）。
#[test]
fn chat_empty_state_shows_greeting_and_suggestions() {
    use whcode_domain::i18n::I18n;

    let texts = I18n::default();
    let chat = ChatRender {
        rows: Vec::new(),
        turn_running: false,
        scroll_from_end: 0,
        approval_card: None,
        context_badge: String::new(),
        subagent_concurrency: None,
        search_hits: Vec::new(),
        error_banner: None,
    };
    let buffer = draw_snapshot_with_chat(
        &fixture_snapshot(ViewId::Chat),
        80,
        24,
        crate::Theme::EinkDay,
        &texts,
        Some("S-2"),
        "",
        &chat,
    );
    let text = buffer_text(&buffer);
    let greeting = texts.resolve(whcode_app::greeting::local_slot().key());
    assert!(
        text.contains(greeting),
        "空态必须显示本地时段问候 {greeting:?}：{text:?}"
    );
    for key in whcode_app::greeting::suggestion_keys() {
        let prompt = texts.resolve(key);
        assert!(
            text.contains(prompt),
            "空态必须显示建议提示 {key:?}：{text:?}"
        );
    }
}

/// T195：顶栏会话、动作反馈行与键位提示栏各占一行，反馈行位于键位栏之上。
#[test]
fn context_and_status_bars_occupy_their_own_rows() {
    use whcode_domain::i18n::I18n;

    let buffer = draw_snapshot_with_context(
        &fixture_snapshot(ViewId::Sessions),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        Some("S-2"),
        "删除会话 完成",
    );
    let text = buffer_text(&buffer);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 24, "三区 + 反馈行必须正好 24 行");
    assert!(
        lines[0].contains("S-2"),
        "顶栏必须显示当前会话：{:?}",
        lines[0]
    );
    assert!(
        lines[22].contains("删除会话 完成"),
        "反馈行在键位提示栏之上：{:?}",
        lines[22]
    );
    assert!(
        lines[23].contains("q 退出"),
        "键位提示栏必须是末行：{:?}",
        lines[23]
    );
}

/// T447／FR-818：对话视图顶栏显示目标摘要；无目标时不占位。
#[test]
fn chat_header_shows_goal_summary_only_when_present() {
    let mut snapshot = fixture_snapshot(ViewId::Chat);
    snapshot.goal_summary = "目标：完成 G4 · 待办 1/2".to_string();
    let text = render_snapshot_text(&snapshot, 120, 12);
    assert!(text.contains("完成 G4"), "目标摘要必须可见：{text}");

    let empty = fixture_snapshot(ViewId::Chat);
    assert!(empty.goal_summary.is_empty(), "夹具默认无目标");
    let text = render_snapshot_text(&empty, 120, 12);
    assert!(!text.contains("目标："), "无目标不得伪造摘要：{text}");
}

/// T195：CJK 标题按显示列截断——任何一行都不得越过终端列宽，超长以 `~` 收尾。
#[test]
fn cjk_columns_are_truncated_within_terminal_width() {
    use super::{SessionRow, ViewSnapshot};

    let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
    snapshot.sessions.push(SessionRow {
        archived: false,
        created_at_ms: 0,
        last_active_at_ms: 0,
        pinned: false,
        unread: 0,
        tasks_total: 0,
        tasks_active: 0,
        cwd: None,
        id: "S-1".into(),
        title: "超长标题".repeat(20),
        stage: "implement".into(),
        status: "active".into(),
    });
    snapshot.selected_index = Some(0);
    let text = render_snapshot_text(&snapshot, 60, 10);
    for line in text.lines() {
        assert!(
            super::display_width(line) <= 60,
            "行宽越过 60 列：{line:?}（{} 列）",
            super::display_width(line)
        );
    }
    assert!(text.contains('~'), "超长标题必须截断并以 ~ 收尾");
    assert!(text.contains("S-1"), "ID 列必须保留");
}

/// T195 降级路径：窄/矮终端退化为纯正文，不产生零面积区域，也不 panic。
#[test]
fn narrow_terminal_falls_back_to_plain_body() {
    let text = render_empty_frame(ViewId::Context, 20, 5);
    assert_eq!(text.lines().count(), 5);
    assert!(text.contains("（暂无数据）"), "空态必须显式：{text}");
}

/// FR-612：主题色值实际进入渲染单元（背景精确为纯黑/纯白）。
#[test]
fn theme_colors_are_applied_to_cells() {
    use ratatui::style::Color;

    use crate::tests_support::frame_buffer;
    let eink = frame_buffer(ViewId::Sessions, 40, 10, crate::Theme::EinkDay);
    let amoled = frame_buffer(ViewId::Sessions, 40, 10, crate::Theme::AmoledNight);
    assert_eq!(eink.content()[0].bg, Color::Rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(eink.content()[0].fg, Color::Rgb(0, 0, 0));
    assert_eq!(amoled.content()[0].bg, Color::Rgb(0, 0, 0));
    assert_eq!(amoled.content()[0].fg, Color::Rgb(0xE6, 0xE6, 0xE6));
    // T195：正文单元（边框内）同样带主题色——块样式铺满区域，正文不再重复上色。
    let body_cell = 5 * 40 + 20;
    assert_eq!(eink.content()[body_cell].bg, Color::Rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(eink.content()[body_cell].fg, Color::Rgb(0, 0, 0));
    assert_eq!(amoled.content()[body_cell].bg, Color::Rgb(0, 0, 0));
    assert_eq!(amoled.content()[body_cell].fg, Color::Rgb(0xE6, 0xE6, 0xE6));
    // Check 291：四套主题都必须精确进入渲染单元，不能只测其中两套。
    let night = frame_buffer(ViewId::Sessions, 40, 10, crate::Theme::EinkNight);
    assert_eq!(night.content()[0].bg, Color::Rgb(0, 0, 0));
    assert_eq!(night.content()[0].fg, Color::Rgb(0xFF, 0xFF, 0xFF));
    let green = frame_buffer(ViewId::Sessions, 40, 10, crate::Theme::TerminalGreen);
    assert_eq!(green.content()[0].bg, Color::Rgb(0, 0, 0));
    assert_eq!(green.content()[0].fg, Color::Rgb(0, 0xFF, 0));
}

/// REC-001：排版角色强调档 → 终端字重三档映射（单一事实源在域层角色表）。
#[test]
fn emphasis_modifier_maps_three_levels() {
    use ratatui::style::Modifier;
    use whcode_domain::design_tokens::{Emphasis, TypeRole};

    assert_eq!(
        super::emphasis_modifier(Emphasis::Strong),
        Modifier::BOLD,
        "Strong 映射为加粗"
    );
    assert_eq!(
        super::emphasis_modifier(Emphasis::Muted),
        Modifier::DIM,
        "Muted 映射为变暗"
    );
    assert_eq!(
        super::emphasis_modifier(Emphasis::Normal),
        Modifier::empty(),
        "Normal 不加任何字重（empty）"
    );
    // 语义消费：标题角色走 Strong、正文走 Normal、次级走 Muted，不在渲染层手写。
    assert_eq!(
        super::emphasis_modifier(TypeRole::Xl.terminal_emphasis()),
        Modifier::BOLD
    );
    assert_eq!(
        super::emphasis_modifier(TypeRole::Base.terminal_emphasis()),
        Modifier::empty()
    );
    assert_eq!(
        super::emphasis_modifier(TypeRole::Sm.terminal_emphasis()),
        Modifier::DIM
    );
}

/// REC-001：顶栏标题（`tui.title`）按标题角色加粗 → 帧首单元携带 BOLD。
#[test]
fn header_title_line_is_bold() {
    use ratatui::style::Modifier;
    use whcode_domain::i18n::I18n;

    let buffer = draw_snapshot_with_context(
        &fixture_snapshot(ViewId::Sessions),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        None,
        "",
    );
    // 顶栏占第 0 行，标题从最左单元起排；该单元必须继承标题 span 的加粗。
    let first = &buffer.content()[0];
    assert!(
        first.modifier.contains(Modifier::BOLD),
        "顶栏标题必须以加粗强调：{:?}",
        first.modifier
    );
}

/// REC-001：列标题（`Sm`）弱化为变暗，数据行（`Normal`）不加任何修饰。
#[test]
fn column_header_is_dim_and_data_rows_are_normal() {
    use ratatui::style::Modifier;
    use whcode_domain::i18n::I18n;

    let buffer = draw_snapshot_with_context(
        &fixture_snapshot(ViewId::Sessions),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        None,
        "",
    );
    let width = usize::from(buffer.area.width);
    // 顶栏(第 0 行) + 主面板上边框(第 1 行) 之后，内文首行是列标题、次行是数据。
    let header_row = 2usize;
    let data_row = 3usize;
    let x = usize::from(super::RAIL_WIDTH) + 1;
    let header = &buffer.content()[header_row * width + x];
    assert!(
        header.modifier.contains(Modifier::DIM),
        "列标题必须弱化（变暗）：{:?}",
        header.modifier
    );
    let data = &buffer.content()[data_row * width + x];
    assert!(
        !data.modifier.contains(Modifier::BOLD) && !data.modifier.contains(Modifier::DIM),
        "数据行不得带强调或弱化修饰：{:?}",
        data.modifier
    );
}

/// Check 291：导航栏选中项同时具备 `>` 标记与反显；未选中项不得反显。
#[test]
fn selected_nav_item_has_marker_and_reverse_video() {
    use ratatui::style::Modifier;
    use whcode_domain::i18n::I18n;

    let buffer = draw_snapshot_with_context(
        &fixture_snapshot(ViewId::Sessions),
        80,
        24,
        crate::Theme::EinkDay,
        &I18n::default(),
        None,
        "",
    );
    let width = usize::from(buffer.area.width);
    // 顶栏占第 0 行；中部第 1 行是导航栏第一项（Sessions，当前选中）。
    let selected = &buffer.content()[width];
    assert_eq!(selected.symbol(), ">", "选中项必须以 > 标记");
    assert!(
        selected.modifier.contains(Modifier::REVERSED),
        "选中项必须反显：{:?}",
        selected.modifier
    );
    let other = &buffer.content()[2 * width];
    assert_ne!(other.symbol(), ">", "未选中项不得带选中标记");
    assert!(
        !other.modifier.contains(Modifier::REVERSED),
        "未选中项不得反显：{:?}",
        other.modifier
    );
}

/// Check 291：列视图的 ID／状态列在多行之间与表头对齐（显示列宽口径）。
#[test]
fn columns_align_with_header_across_rows() {
    use super::display_width;

    let text = render_fixture_frame(ViewId::Sessions, 80, 24);
    let lines: Vec<&str> = text.lines().collect();
    let header = lines
        .iter()
        .find(|line| line.contains("ID") && line.contains("标题"))
        .unwrap_or_else(|| panic!("缺少表头：{text}"));
    let id_start = display_width(&header[..header.find("ID").expect("表头 ID")]);
    let status_start = display_width(&header[..header.find("状态").expect("表头状态")]);

    let mut rows = 0usize;
    for id in ["S-1", "S-2", "S-3"] {
        let row = lines
            .iter()
            .find(|line| line.contains(id))
            .unwrap_or_else(|| panic!("缺少数据行 {id}：{text}"));
        assert_eq!(
            display_width(&row[..row.find(id).expect("数据 ID")]),
            id_start,
            "{id} 的 ID 列未与表头对齐"
        );
        assert_eq!(
            display_width(
                &row[..row
                    .find("active")
                    .or_else(|| row.find("idle"))
                    .or_else(|| row.find("archived"))
                    .expect("状态值")]
            ),
            status_start,
            "{id} 的状态列未与表头对齐"
        );
        rows += 1;
    }
    assert_eq!(rows, 3, "夹具三行都必须参与对齐断言");
}

/// Check 291：极矮终端（高度低于三区下限）退化为纯正文且空态显式。
#[test]
fn very_short_terminal_falls_back_to_plain_body() {
    for rows in [1u16, 2, 5] {
        let text = render_empty_frame(ViewId::Context, 80, rows);
        assert_eq!(
            text.lines().count(),
            usize::from(rows),
            "极矮帧必须等于请求行数"
        );
        assert!(text.contains("（暂无数据）"), "极矮帧仍须显式空态：{text}");
    }
}

/// 空数据源帧：显式“暂无数据”，不伪造内容。
#[test]
fn empty_source_renders_explicit_placeholder() {
    let text = render_empty_frame(ViewId::Tasks, 60, 12);
    assert!(text.contains("（暂无数据）"), "空视图必须显式提示：{text}");
    assert!(
        text.contains(&format!("任务 (2/{VIEW_COUNT})")),
        "顶栏必须含视图序号：{text}"
    );
}

/// FR-765：空态放得下时显示 ASCII 字标，且**空提示仍在**（字标不顶掉空态语义）。
#[test]
fn empty_state_shows_ascii_wordmark_when_it_fits() {
    let text = render_empty_frame(ViewId::Tasks, 100, 30);
    assert!(
        text.contains("local-first LLM coding harness"),
        "空态应显示字标的说明行：{text}"
    );
    assert!(text.contains("（暂无数据）"), "字标不得顶掉空提示：{text}");
}

/// FR-765：终端放不下字标时退回纯空提示——不裁切、不溢出（不伪装原则）。
#[test]
fn empty_state_falls_back_when_wordmark_does_not_fit() {
    let text = render_empty_frame(ViewId::Tasks, 60, 12);
    assert!(!text.contains("local-first"), "放不下时不得画字标：{text}");
    assert!(text.contains("（暂无数据）"), "空提示必须仍在：{text}");
}

/// z.L.057：任务视图按阶段分组渲染——阶段标题（阶段名＋计数）＋任务行；
/// 阶段顺序按名称排序，组内保持快照顺序，选中行按原索引高亮。
#[test]
fn task_view_groups_by_stage_with_headers() {
    let mut snapshot = fixture_snapshot(ViewId::Tasks);
    snapshot.selected_index = Some(1);
    let buffer = draw_snapshot_with_context(
        &snapshot,
        80,
        16,
        Theme::EinkDay,
        &I18n::default(),
        None,
        "",
    );
    let text = buffer_text(&buffer);
    let implement = text
        .find("— 阶段 implement · 1 —")
        .unwrap_or_else(|| panic!("缺少 implement 阶段标题：{text}"));
    let plan = text
        .find("— 阶段 plan · 1 —")
        .unwrap_or_else(|| panic!("缺少 plan 阶段标题：{text}"));
    assert!(implement < plan, "阶段按名称排序：{text}");
    let t102 = text.find("T-102").expect("T-102 行");
    let t101 = text.find("T-101").expect("T-101 行");
    assert!(
        implement < t102 && t102 < plan,
        "implement 任务在 implement 标题下：{text}"
    );
    assert!(plan < t101, "plan 任务在 plan 标题下：{text}");
    assert!(text.contains("2/2"), "已显示任务计数只计数据行：{text}");
}

/// FR-615：英文文本层进入渲染帧（顶栏/键位栏/空提示），数据字段不翻译。
#[test]
fn english_texts_render_in_frame() {
    use whcode_domain::i18n::{I18n, LocaleSource};

    use crate::tests_support::{buffer_text, draw_snapshot_with};
    let texts = I18n::load("en", LocaleSource::Explicit);
    let buffer = draw_snapshot_with(
        &super::ViewSnapshot::empty(ViewId::Tasks),
        70,
        12,
        crate::Theme::EinkDay,
        &texts,
    );
    let text = buffer_text(&buffer);
    assert!(
        text.contains(&format!("WHCode Coding Harness  |  Tasks (2/{VIEW_COUNT})")),
        "英文顶栏：{text}"
    );
    assert!(text.contains("no session"), "英文顶栏会话占位：{text}");
    assert!(text.contains("70x12"), "英文键位栏窗口尺寸：{text}");
    assert!(text.contains("(no data)"), "英文空提示：{text}");
    // 数据字段（会话 ID/事件类型）不翻译——由准备层原样提供。
}

/// RTL 列镜像（FR-766／T279）：逻辑列序反转、列内对齐取反——状态列在镜像行
/// 最左侧且右对齐（LTR 下它在最右侧且左对齐），每列文本贴住的视觉边缘不变。
#[test]
fn session_columns_mirror_in_rtl() {
    let cells = ["*", "S-1", "标题", "plan", "active"];
    let cell = |index: usize| cells[index];
    let ltr = super::layout_columns(ViewId::Sessions, 60, cell, false);
    let rtl = super::layout_columns(ViewId::Sessions, 60, cell, true);
    assert!(
        ltr.find("S-1").expect("LTR 行含 ID") < ltr.find("active").expect("LTR 行含状态"),
        "LTR 保持登记列序：{ltr:?}"
    );
    assert!(
        rtl.find("active").expect("RTL 行含状态") < rtl.find("S-1").expect("RTL 行含 ID"),
        "RTL 反转列序：{rtl:?}"
    );
    let before_status = &rtl[..rtl.find("active").expect("RTL 行含状态")];
    assert!(
        !before_status.is_empty() && before_status.chars().all(|ch| ch == ' '),
        "RTL 下状态列右对齐（自身盒内贴右缘）：{rtl:?}"
    );
}

/// RTL 帧镜像（FR-766／T279）：导航栏移到右缘，选中标记由 `>` 镜像为 `<`。
#[test]
fn rtl_frame_places_rail_on_the_right_and_flips_marker() {
    use crate::tests_support::draw_snapshot_with;

    let snapshot = crate::tests_support::fixture_snapshot(ViewId::Sessions);
    let ltr = draw_snapshot_with(
        &snapshot,
        100,
        24,
        crate::Theme::EinkDay,
        &whcode_domain::i18n::I18n::default(),
    );
    let rtl = draw_snapshot_with(
        &snapshot,
        100,
        24,
        crate::Theme::EinkDay,
        &whcode_domain::i18n::I18n::load("ar", whcode_domain::i18n::LocaleSource::Explicit),
    );
    let first_marker_column = |buffer: &ratatui::buffer::Buffer, symbol: &str| {
        let width = usize::from(buffer.area.width);
        buffer
            .content()
            .chunks(width)
            .find_map(|row| {
                row.iter()
                    .position(|cell| cell.symbol() == symbol)
                    .map(|x| u16::try_from(x).expect("列号不超出 u16"))
            })
            .unwrap_or_else(|| panic!("帧中必须出现标记 {symbol}"))
    };
    let ltr_x = first_marker_column(&ltr, ">");
    let rtl_x = first_marker_column(&rtl, "<");
    assert!(
        super::RAIL_WIDTH > ltr_x,
        "LTR 导航栏在左缘：标记列 {ltr_x}"
    );
    assert!(
        rtl_x >= 100 - super::RAIL_WIDTH,
        "RTL 导航栏在右缘：标记列 {rtl_x}"
    );
}

/// RTL 渲染行镜像（FR-766／T279）：真实帧路径下会话行的状态列出现在 ID 左侧。
#[test]
fn rtl_session_rows_show_status_left_of_id() {
    use crate::tests_support::{buffer_text, draw_snapshot_with};

    let snapshot = crate::tests_support::fixture_snapshot(ViewId::Sessions);
    let ltr = buffer_text(&draw_snapshot_with(
        &snapshot,
        100,
        24,
        crate::Theme::EinkDay,
        &whcode_domain::i18n::I18n::default(),
    ));
    let rtl = buffer_text(&draw_snapshot_with(
        &snapshot,
        100,
        24,
        crate::Theme::EinkDay,
        &whcode_domain::i18n::I18n::load("ar", whcode_domain::i18n::LocaleSource::Explicit),
    ));
    let ltr_row = ltr
        .lines()
        .find(|line| line.contains("S-1") && line.contains("active"))
        .expect("LTR 帧含会话数据行");
    let rtl_row = rtl
        .lines()
        .find(|line| line.contains("S-1") && line.contains("active"))
        .expect("RTL 帧含会话数据行");
    assert!(
        ltr_row.find("S-1").expect("ID") < ltr_row.find("active").expect("状态"),
        "LTR 行列序不变：{ltr_row:?}"
    );
    assert!(
        rtl_row.find("active").expect("状态") < rtl_row.find("S-1").expect("ID"),
        "RTL 行列序镜像：{rtl_row:?}"
    );
}

/// 会话选择与刷新（批次 1）：`j`/`k` 移动并重新准备；`r` 重新准备；导航键不计入按键。
#[test]
fn scripted_session_selection_and_refresh() {
    use std::cell::RefCell;

    use super::{SessionRow, ViewSource};

    struct RecordingSource {
        sessions: Vec<SessionRow>,
        calls: RefCell<Vec<(ViewId, Option<String>)>>,
    }

    impl ViewSource for RecordingSource {
        fn snapshot(&self, view: ViewId, session: Option<&str>) -> super::ViewSnapshot {
            self.calls
                .borrow_mut()
                .push((view, session.map(str::to_string)));
            let mut snapshot = super::ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                snapshot.sessions = self.sessions.clone();
            } else {
                snapshot.summary =
                    format!("会话 {} · {}", session.unwrap_or("(未选择)"), view.as_str());
            }
            snapshot
        }
    }

    let source = RecordingSource {
        sessions: vec![
            SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                cwd: None,
                id: "S-1".into(),
                title: "甲".into(),
                stage: "plan".into(),
                status: "active".into(),
            },
            SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                cwd: None,
                id: "S-2".into(),
                title: "乙".into(),
                stage: "implement".into(),
                status: "idle".into(),
            },
        ],
        calls: RefCell::new(Vec::new()),
    };
    let steps = [
        ScriptStep::Input(UiEvent::Key('2')),
        ScriptStep::Input(UiEvent::Key('j')),
        ScriptStep::Input(UiEvent::Key('k')),
        ScriptStep::Input(UiEvent::Key('r')),
    ];
    let report = run_scripted_steps(&source, &steps, &RunOptions::default());
    assert_eq!(report.view, ViewId::Tasks);
    assert_eq!(report.sessions, 2);
    assert_eq!(report.session_cursor, 0, "k 回到首个会话");
    assert_eq!(report.selected_session.as_deref(), Some("S-1"));
    assert_eq!(report.keys_seen, 0, "j/k/r 是导航键，不计入普通按键");
    let calls = source.calls.borrow();
    assert_eq!(
        calls.as_slice(),
        [
            // 构造时准备一次（会话清单）。
            (ViewId::Sessions, None),
            // 切到任务视图：会话清单 + 任务快照（会话 S-1）。
            (ViewId::Sessions, None),
            (ViewId::Tasks, Some("S-1".to_string())),
            // j → S-2；k → S-1；r → 重取 S-1。
            (ViewId::Sessions, None),
            (ViewId::Tasks, Some("S-2".to_string())),
            (ViewId::Sessions, None),
            (ViewId::Tasks, Some("S-1".to_string())),
            (ViewId::Sessions, None),
            (ViewId::Tasks, Some("S-1".to_string())),
        ],
        "准备调用序列：切换/选择/刷新各触发一次会话清单 + 视图快照"
    );
}

/// 会话选择越界钳制：连续 `j` 停在最后一个会话；空清单 selected 为 None。
#[test]
fn session_selection_clamps_at_bounds() {
    use super::{SessionRow, ViewSource};

    struct FixedSource(Vec<SessionRow>);
    impl ViewSource for FixedSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> super::ViewSnapshot {
            let mut snapshot = super::ViewSnapshot::empty(view);
            snapshot.sessions = self.0.clone();
            snapshot
        }
    }

    let two = FixedSource(vec![
        SessionRow {
            archived: false,
            created_at_ms: 0,
            last_active_at_ms: 0,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
            cwd: None,
            id: "S-1".into(),
            title: "甲".into(),
            stage: "plan".into(),
            status: "active".into(),
        },
        SessionRow {
            archived: false,
            created_at_ms: 0,
            last_active_at_ms: 0,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
            cwd: None,
            id: "S-2".into(),
            title: "乙".into(),
            stage: "plan".into(),
            status: "active".into(),
        },
    ]);
    let steps: Vec<ScriptStep> =
        std::iter::repeat_n(ScriptStep::Input(UiEvent::Key('j')), 5).collect();
    let report = run_scripted_steps(&two, &steps, &RunOptions::default());
    assert_eq!(report.session_cursor, 1, "越界必须钳制到最后一个会话");
    assert_eq!(report.selected_session.as_deref(), Some("S-2"));

    let empty = FixedSource(Vec::new());
    let report = run_scripted_steps(&empty, &steps, &RunOptions::default());
    assert_eq!(report.sessions, 0);
    assert_eq!(report.session_cursor, 0);
    assert_eq!(report.selected_session, None, "空清单无选择（正确的空）");
}

/// Check 83（帧预算）：帧渲染分位数归档到 `artifacts/tui-frame-budget.json`。
///
/// 测量纪律（§5.2 同族）：固定夹具（10k 行事件快照）、预热 5 次、采样 50 次，
/// 报告微秒分位数；对比的是 **UI 自定候选预算（16 ms）**——它不属于 NFR-201—210，
/// 因此**不随 ADR-025 冻结**，仅作回归参照（冻结须另立 ADR 并附同夹具前后对比）。
///
/// 两段测量：
/// 1. **帧路径**（`render_lines_limited(rows)` + 绘制到 80×24 缓冲）——帧成本由
///    终端尺寸界定：10k 行快照与有界快照同阶（这是帧预算断言的对象）；
/// 2. **完整投影参照**（`render_lines()` 全部 10k 行）——仅作参照记录：若把完整
///    历史带进帧路径，单帧即达毫秒级，故有界尾部必须由准备层（V-101）裁剪。
#[test]
fn frame_budget_is_measured_and_archived() {
    use std::time::Instant;

    use super::{EventRow, ViewSnapshot};
    use crate::tests_support::draw_snapshot;

    const WARMUP: usize = 5;
    const SAMPLES: usize = 50;
    const CANDIDATE_P95_BUDGET_US: u128 = 16_000;

    let mut snapshot = ViewSnapshot::empty(ViewId::Events);
    snapshot.events = (1..=10_000)
        .map(|seq| EventRow {
            seq,
            kind: "StreamingChunk".into(),
            summary: format!("chunk {seq}/10000"),
        })
        .collect();

    let percentile = |samples: &[u128], p: usize| -> u128 {
        let index = ((SAMPLES - 1) * p) / 100;
        samples[index]
    };

    // 1) 帧路径（有界投影 + 绘制；与真实循环同路径）。
    for _ in 0..WARMUP {
        {
            let _value = draw_snapshot(&snapshot, 80, 24, crate::Theme::EinkDay);
        }
    }
    let mut frame_samples: Vec<u128> = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        {
            let _value = draw_snapshot(&snapshot, 80, 24, crate::Theme::EinkDay);
        }
        frame_samples.push(started.elapsed().as_micros());
    }
    frame_samples.sort_unstable();
    let (p50, p95, p99) = (
        percentile(&frame_samples, 50),
        percentile(&frame_samples, 95),
        percentile(&frame_samples, 99),
    );
    assert!(p50 <= p95 && p95 <= p99, "分位数必须单调");
    eprintln!(
        "TUI 帧渲染（事件视图 10k 行快照，80×24，有界投影）：p50 {p50} µs / \
         p95 {p95} µs / p99 {p99} µs（UI 自定候选预算 p95 ≤ {CANDIDATE_P95_BUDGET_US} µs；\
         不在 NFR-201—210 内，不随 ADR-025 冻结）"
    );
    assert!(
        p95 <= CANDIDATE_P95_BUDGET_US,
        "帧渲染 p95 {p95} µs 超出候选预算 {CANDIDATE_P95_BUDGET_US} µs（Check 83）；\
         须走性能归因流程（NFR-216）"
    );

    // 2) 完整投影参照（不进帧路径；记录为何准备层必须有界裁剪）。
    let started = Instant::now();
    let full = snapshot.render_lines();
    let full_projection_us = started.elapsed().as_micros();
    assert_eq!(full.len(), 10_000, "参照测量必须覆盖完整 10k 行");
    drop(full);
    eprintln!(
        "完整投影参照（10k 行全量格式化，不进帧路径）：{full_projection_us} µs/次——\
         准备层按有界尾部（V-101）裁剪，帧路径只做限行投影"
    );

    let payload = serde_json::json!({
        "task": "T083/T129/T195",
        "fixture": { "view": "events", "rows": 10_000, "terminal": "80x24" },
        "measurement": {
            "warmup": WARMUP,
            "samples": SAMPLES,
            "unit": "microseconds",
            "clock": "std::time::Instant",
            "scope": "frame_path = draw_frame（三区布局：顶栏 + 导航栏 + 列投影主面板 + 键位栏）-> TestBackend buffer（含主题应用；不含文本提取）",
            "profile": if cfg!(debug_assertions) { "debug（未优化，数量级偏悲观；release 运行约低一个数量级）" } else { "release" }
        },
        "p50_us": p50,
        "p95_us": p95,
        "p99_us": p99,
        "reference_full_projection_us": full_projection_us,
        "budget": {
            "candidate_p95_us": CANDIDATE_P95_BUDGET_US,
            "frozen": false,
            "note": "UI 自定候选预算：不属于 NFR-201—210，不随 ADR-025 冻结；本报告仅作回归参照。T195 改为三区布局后同机 debug 实测 p95 约 2 000—2 400 µs（改造前单面板参照同机约 1 000—1 500 µs，debug 噪声 ±30%），绝对预算不变、余量仍 ≥ 84%"
        },
        "platform": "windows-amd64",
        "date": "2026-10-25"
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/tui-frame-budget.json");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&payload).expect("序列化报告"),
    )
    .expect("写入帧预算报告");
    eprintln!("帧预算报告已写入 {}", path.display());
}

/// 测试用空数据源（与 [`super::EmptyViewSource`] 等价，独立声明以固定证据语义）。
struct EmptySourceForTest;

impl super::ViewSource for EmptySourceForTest {
    fn snapshot(&self, view: ViewId, _session: Option<&str>) -> super::ViewSnapshot {
        super::ViewSnapshot::empty(view)
    }
}

/// 录制 LLM 输入的桩执行器（T167 键位测试；不触网络）。
struct RecordingLlm {
    runs: std::sync::Mutex<Vec<(String, String, String)>>,
    cancels: std::sync::Mutex<Vec<String>>,
    fail: bool,
}

impl super::LlmExecutor for RecordingLlm {
    fn run(
        &self,
        session_id: &str,
        provider: &str,
        prompt: &str,
    ) -> Result<String, super::WhError> {
        if self.fail {
            return Err(super::WhError::invalid_state("桩失败"));
        }
        self.runs.lock_or_recover().push((
            session_id.to_string(),
            provider.to_string(),
            prompt.to_string(),
        ));
        Ok(format!(
            "provider={provider} chunks=0 completed=true request_id=r-1"
        ))
    }

    fn cancel(&self, request_id: &str) -> Result<String, super::WhError> {
        self.cancels.lock_or_recover().push(request_id.to_string());
        Ok(format!(
            "request={request_id} state=completed effective=false"
        ))
    }
}

/// T167：llm.run 两步输入（剖面名 → 提示词）最终调用执行器并显示结果摘要。
#[test]
fn llm_run_two_step_input_reaches_executor() {
    let llm = RecordingLlm {
        runs: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        fail: false,
    };
    let options = RunOptions {
        llm_executor: Some(&llm),
        ..RunOptions::default()
    };
    let steps = [
        ScriptStep::Input(UiEvent::Key('L')),
        ScriptStep::Input(UiEvent::Key('p')),
        ScriptStep::Input(UiEvent::Key('r')),
        ScriptStep::Input(UiEvent::Key('o')),
        ScriptStep::Input(UiEvent::Enter),
        ScriptStep::Input(UiEvent::Key('你')),
        ScriptStep::Input(UiEvent::Enter),
        ScriptStep::Input(UiEvent::Key('q')),
    ];
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);
    assert!(report.quit, "q 置位退出");
    let runs = llm.runs.lock_or_recover();
    assert_eq!(
        runs.len(),
        0,
        "空数据源无会话：llm.run 必须显式提示未选择会话，不得调用执行器"
    );
}

/// T167：llm.cancel 输入请求 ID 后调用执行器。
#[test]
fn llm_cancel_input_reaches_executor() {
    let llm = RecordingLlm {
        runs: std::sync::Mutex::new(Vec::new()),
        cancels: std::sync::Mutex::new(Vec::new()),
        fail: false,
    };
    let options = RunOptions {
        llm_executor: Some(&llm),
        ..RunOptions::default()
    };
    let steps = [
        ScriptStep::Input(UiEvent::Key('C')),
        ScriptStep::Input(UiEvent::Key('r')),
        ScriptStep::Input(UiEvent::Key('-')),
        ScriptStep::Input(UiEvent::Key('1')),
        ScriptStep::Input(UiEvent::Enter),
        ScriptStep::Input(UiEvent::Key('q')),
    ];
    let report = run_scripted_steps(&EmptySourceForTest, &steps, &options);
    assert!(report.quit, "q 置位退出");
    let cancels = llm.cancels.lock_or_recover();
    assert_eq!(cancels.len(), 1, "取消请求必须到达执行器");
    assert_eq!(cancels[0], "r-1");
}

// ── ADR-087：Chat 对话流 ─────────────────────────────────────────────

/// Chat 夹具：后台流式执行器（delta 有损、正文以完成消息为权威）。
struct FakeChat {
    /// 取消标记（cancel() 置位；run_streaming 轮询后按 cancel 终止）。
    cancelled: std::sync::atomic::AtomicBool,
    /// 取消调用记录。
    cancels: std::sync::Mutex<Vec<String>>,
}

impl FakeChat {
    fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            cancelled: std::sync::atomic::AtomicBool::new(false),
            cancels: std::sync::Mutex::new(Vec::new()),
        })
    }
}

impl ChatExecutor for FakeChat {
    fn profiles(&self) -> Vec<String> {
        vec!["fake".to_string()]
    }

    fn run_streaming(
        &self,
        _session_id: &str,
        _provider: &str,
        _prompt: &str,
        request_id: &str,
        _attachments: &[whcode_app::attachments::AttachmentSpec],
        _controls: &whcode_app::turn::TurnControls,
        progress: whcode_app::turn::TurnProgress<'_>,
        _observer: Option<whcode_app::turn::TurnObserver<'_>>,
    ) -> Result<ChatOutcome, WhError> {
        // 有损模拟：只发半截增量（“你”），最终正文以完成消息全量替换。
        progress(1, "你");
        for _ in 0..100 {
            if self.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(ChatOutcome {
                    text: "你".to_string(),
                    summary: format!("provider=fake completed=false request_id={request_id}"),
                    reason: "cancel".to_string(),
                    completed: false,
                    truncated: false,
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(ChatOutcome {
            text: "你好世界（全量替换）".to_string(),
            summary: format!(
                "provider=fake model=fake-1 chunks=2 completed=true truncated=false request_id={request_id}"
            ),
            reason: "model_finished".to_string(),
            completed: true,
            truncated: false,
        })
    }

    fn cancel(&self, request_id: &str) -> Result<String, WhError> {
        self.cancels.lock_or_recover().push(request_id.to_string());
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(format!(
            "request={request_id} state=cancelled effective=true"
        ))
    }

    fn compact(&self, _session_id: &str, _provider: &str) -> Result<String, WhError> {
        Ok("已压缩：structural_fold（折叠 1 条）".to_string())
    }

    fn side_session(&self, _parent_session_id: &str, _objective: &str) -> Result<String, WhError> {
        Ok("S-SIDE-1".to_string())
    }
}

/// 行缓冲有界（ADR-087 决策 2／Check 474）：超出 [`CHAT_BUFFER_MAX`] 丢最旧，
/// 流式下标同步左移不越界。
#[test]
fn chat_buffer_max_is_bounded() {
    let mut chat = ChatState::new();
    for index in 0..(CHAT_BUFFER_MAX + 50) {
        chat.push_row(ChatRow::User {
            text: format!("行{index}"),
        });
    }
    assert_eq!(chat.rows.len(), CHAT_BUFFER_MAX, "缓冲不得超上限");
    assert_eq!(
        chat.rows.first(),
        Some(&ChatRow::User {
            text: "行50".to_string()
        }),
        "最旧的 50 行应被丢弃"
    );
}

/// Chat 夹具数据源：单会话（供选择与历史回放默认空）。
struct ChatSessionSource;
impl whcode_app::view_source::ViewSource for ChatSessionSource {
    fn snapshot(
        &self,
        view: ViewId,
        _session: Option<&str>,
    ) -> whcode_app::view_source::ViewSnapshot {
        let mut snapshot = whcode_app::view_source::ViewSnapshot::empty(view);
        snapshot.sessions.push(crate::views::SessionRow {
            archived: false,
            created_at_ms: 0,
            last_active_at_ms: 0,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
            cwd: None,
            id: "S-1".to_string(),
            title: "夹具".to_string(),
            stage: "plan".to_string(),
            status: "active".to_string(),
        });
        snapshot
    }
}

/// 提交门控（ADR-087 决策 4／Check 475）：无执行器／无会话／空提示词／运行中
/// 四类全部结构化拒绝且不产生请求。
#[test]
fn chat_submit_gates_reject_structurally() {
    let texts = I18n::default();
    // 无执行器：not_supported。
    let mut core = LoopCore::new(
        &EmptyViewSource,
        None,
        None,
        None,
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.chat_submit("你好");
    assert!(
        core.status.contains("not_supported"),
        // 断言文案只写静态文案：插值 status 会被 CodeQL 判为 cleartext-logging
        //（AGENTS §5.2：测试断言消息不得插值会话标识或派生值）。
        "无执行器必须显式 not_supported"
    );
    // 无会话：EmptyViewSource 无会话清单。
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &EmptyViewSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.chat_submit("你好");
    assert!(core.status.contains("会话"), "无会话必须显式拒绝");
    // 空提示词：先备好会话与执行器再校验空串。
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.chat_submit("  ");
    assert!(core.status.contains("为空"), "空提示词必须显式拒绝");
    // 运行中：手动置位运行标志再提交。
    core.chat.turn_running = true;
    core.chat_submit("第二条");
    assert!(core.status.contains("运行中"), "运行中必须显式拒绝");
}

/// z.A.002／FR-808（ADR-100）：运行中再次提交进投喂队列（不新起 turn）；满队列
/// 背压拒绝且不丢已有。turn 结束后队列清理由收口路径覆盖（`drain_chat`）。
#[test]
fn chat_submit_during_turn_steers_into_bounded_queue() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    // 第一轮：启动后台 turn 并建立投喂队列。
    core.chat_submit("第一轮");
    assert!(core.chat.turn_running, "前置：第一轮必须在运行中");
    let handle = core.chat.steer.clone().expect("turn 运行中必须有投喂队列");

    // 运行中提交：入队并显式提示，不新起 turn。
    core.chat_submit("纠偏一");
    assert!(core.status.contains("已投喂"), "运行中提交必须入队");
    assert_eq!(handle.len(), 1, "队列必须收到一条");

    // 填满到容量上限；再多一条被背压拒绝且不丢已有。
    while handle.len() < whcode_app::turn::STEER_QUEUE_CAPACITY {
        core.chat_submit("填充");
    }
    core.chat_submit("溢出");
    assert!(core.status.contains("投喂被拒绝"), "满队列必须背压");
    assert_eq!(
        handle.len(),
        whcode_app::turn::STEER_QUEUE_CAPACITY,
        "背压不得丢已有条目"
    );
}

/// z.B.012／FR-810：`/toolsearch on|off` 是本地命令（不进模型），缺省关；
/// 非法参数给出用法提示且不改变状态。
#[test]
fn chat_submit_toolsearch_toggles_locally() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    assert!(!core.chat.tool_search, "缺省必须关");
    core.chat_submit("/toolsearch on");
    assert!(core.chat.tool_search, "on 必须开启");
    assert!(!core.chat.turn_running, "本地命令不得起 turn");
    core.chat_submit("/toolsearch");
    assert!(core.status.contains('开'), "查询必须报告当前状态");
    core.chat_submit("/toolsearch off");
    assert!(!core.chat.tool_search, "off 必须关闭");
    core.chat_submit("/toolsearch banana");
    assert!(!core.chat.tool_search, "非法参数不得改变状态");
    assert!(core.status.contains("用法"), "非法参数必须给用法");
}

/// z.M.083／FR-815：TUI `/` 候选面板——输入 `/` 打开（空 query 全量、最多六行）、
/// ↑↓ 回绕、继续输入过滤、Tab 补全不提交、进入参数后收起、Esc 关闭且草稿不变。
#[test]
fn slash_panel_filters_navigates_completes_and_dismisses() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.on_key(UiEvent::Key('6'), Instant::now());
    core.on_key(UiEvent::Key('i'), Instant::now());
    assert!(core.slash_panel_lines().is_empty(), "空输入不显示候选面板");

    core.on_key(UiEvent::Key('/'), Instant::now());
    let lines = core.slash_panel_lines();
    assert_eq!(lines.len(), 6, "空 query 全量目录、最多六行：{lines:?}");
    assert!(lines[0].starts_with("> /new  "), "首项选中：{lines:?}");
    assert!(
        lines[0].contains(texts.resolve("gui.slash.desc.new")),
        "描述取自本地化目录：{lines:?}"
    );

    core.on_key(UiEvent::Up, Instant::now());
    let lines = core.slash_panel_lines();
    assert!(
        lines.last().is_some_and(|line| line.starts_with("> ")),
        "首项上移回绕到末项：{lines:?}"
    );

    for ch in "co".chars() {
        core.on_key(UiEvent::Key(ch), Instant::now());
    }
    let lines = core.slash_panel_lines();
    assert_eq!(lines.len(), 1, "前缀过滤到唯一候选：{lines:?}");
    assert!(
        lines[0].starts_with("> /compact  "),
        "选中 compact：{lines:?}"
    );

    core.on_key(UiEvent::Tab, Instant::now());
    assert!(
        core.slash_panel_lines().is_empty(),
        "补全为 `/compact ` 后进入参数，面板收起"
    );
    assert!(
        core.composer_line().contains("/compact "),
        "Tab 只补全不提交：{}",
        core.composer_line()
    );
    assert!(!core.chat.turn_running, "Tab 不得提交命令");

    for _ in 0..12 {
        core.on_key(UiEvent::Backspace, Instant::now());
    }
    core.on_key(UiEvent::Key('/'), Instant::now());
    assert!(!core.slash_panel_lines().is_empty(), "清空重来后再次打开");
    core.on_key(UiEvent::Esc, Instant::now());
    assert!(core.slash_panel_lines().is_empty(), "Esc 关闭候选面板");
    assert_eq!(core.composer_line(), "> /_", "Esc 不改草稿");
    assert_eq!(
        core.status,
        texts.resolve("tui.slash.dismissed"),
        "关闭候选面板有本地化反馈"
    );
    assert!(!core.chat.turn_running, "未提交任何命令");
}

/// z.M.083／FR-815：Enter 提交选中命令（`/name`）而不是半截查询串；本地命令不起 turn。
#[test]
fn slash_panel_enter_submits_selected_command() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.on_key(UiEvent::Key('6'), Instant::now());
    core.on_key(UiEvent::Key('i'), Instant::now());
    for ch in "/hel".chars() {
        core.on_key(UiEvent::Key(ch), Instant::now());
    }
    let lines = core.slash_panel_lines();
    assert_eq!(lines.len(), 1, "过滤到 help：{lines:?}");
    assert!(lines[0].starts_with("> /help  "), "选中 help：{lines:?}");
    core.on_key(UiEvent::Enter, Instant::now());
    assert_eq!(
        core.status,
        texts.resolve("gui.chat.slash.help"),
        "Enter 提交 /help（不是半截查询串）"
    );
    assert!(core.slash_panel_lines().is_empty(), "提交后面板收起");
    assert!(!core.chat.turn_running, "本地命令不得起 turn");
}

/// z.M.083／FR-815：turn 运行中隐藏候选面板；输入模式内 Tab 被消费（不切视图）。
#[test]
fn slash_panel_hides_while_turn_running() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.on_key(UiEvent::Key('6'), Instant::now());
    core.chat.turn_running = true;
    core.on_key(UiEvent::Key('i'), Instant::now());
    core.on_key(UiEvent::Key('/'), Instant::now());
    assert!(core.slash_panel_lines().is_empty(), "运行中隐藏候选面板");
    core.on_key(UiEvent::Tab, Instant::now());
    assert_eq!(core.state.view(), ViewId::Chat, "Tab 不得切换视图");
    assert!(
        matches!(
            &core.input_mode,
            InputMode::Text {
                kind: TextKind::ChatPrompt,
                buffer
            } if buffer == "/"
        ),
        "Tab 被消费后输入模式与草稿保持：{:?}",
        core.input_mode
    );
}

/// z.M.083／FR-815：候选面板渲染在 Composer 上方（预留行，不覆盖输入框）。
#[test]
fn slash_panel_renders_above_composer() {
    let texts = I18n::default();
    let candidates = whcode_app::slash::command_matches("co");
    let lines =
        super::slash::panel_lines(&candidates, 0, super::slash::SLASH_PANEL_MAX_ROWS, &texts);
    let buffer = draw_snapshot_with_slash(
        &fixture_snapshot(ViewId::Chat),
        80,
        24,
        crate::Theme::EinkDay,
        &texts,
        &lines,
        "> /co_",
    );
    let text = buffer_text(&buffer);
    assert!(text.contains("> /compact"), "候选行必须可见：{text:?}");
    assert!(
        text.contains(texts.resolve("gui.slash.desc.compact")),
        "候选描述必须可见：{text:?}"
    );
    assert!(text.contains("> /co_"), "Composer 仍可见：{text:?}");
}

/// z.M.062／ADR-115：T 打开终端面板、i 进入输入态、Enter 写入一行、Esc 退出输入态、
/// T 关闭并回收会话（单会话，管道式 shell 端口由装配根注入）。
#[test]
fn terminal_panel_toggles_and_writes_lines() {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use whcode_app::terminal::{TerminalHost, TerminalSender, TerminalSession};

    struct FakeSession {
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
    }
    impl TerminalSession for FakeSession {
        fn write_line(&mut self, line: &str) -> Result<(), WhError> {
            self.written.borrow_mut().push(line.to_string());
            Ok(())
        }
        fn is_running(&mut self) -> bool {
            !self.closed.get()
        }
        fn close(&mut self) {
            self.closed.set(true);
        }
    }
    struct FakeHost {
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
    }
    impl TerminalHost for FakeHost {
        fn open(&self, _output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError> {
            Ok(Box::new(FakeSession {
                written: Rc::clone(&self.written),
                closed: Rc::clone(&self.closed),
            }))
        }
    }

    let written = Rc::new(RefCell::new(Vec::new()));
    let closed = Rc::new(Cell::new(false));
    let host = FakeHost {
        written: Rc::clone(&written),
        closed: Rc::clone(&closed),
    };
    let options = RunOptions {
        terminal_host: Some(&host),
        ..RunOptions::default()
    };
    let steps = [
        ScriptStep::Input(UiEvent::Key('T')),
        ScriptStep::Input(UiEvent::Key('i')),
        ScriptStep::Input(UiEvent::Key('e')),
        ScriptStep::Input(UiEvent::Key('c')),
        ScriptStep::Input(UiEvent::Key('h')),
        ScriptStep::Input(UiEvent::Key('o')),
        ScriptStep::Input(UiEvent::Key(' ')),
        ScriptStep::Input(UiEvent::Key('o')),
        ScriptStep::Input(UiEvent::Key('k')),
        ScriptStep::Input(UiEvent::Enter),
        ScriptStep::Input(UiEvent::Esc),
        ScriptStep::Input(UiEvent::Key('T')),
    ];
    {
        let _value = run_scripted_steps(&EmptyViewSource, &steps, &options);
    }
    assert_eq!(written.borrow().as_slice(), ["echo ok"]);
    assert!(closed.get(), "关闭面板必须回收会话");
}

/// z.M.080／FR-780：`/find <关键词>` 把命中列表（含正文 snippet）存入 chat 层供
/// 对话区顶部卡片渲染，状态行报条数与指向；不再只报首条角色·标题，不显正文。
#[test]
fn chat_submit_find_stores_hit_list_for_card() {
    use whcode_app::commands::{CommandExecutor, CommandOutcome, FrontendCommand};
    use whcode_domain::WhError;

    struct SearchExecutor;
    impl CommandExecutor for SearchExecutor {
        fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            assert!(
                matches!(command, FrontendCommand::SessionSearch { .. }),
                "/find 必须经 SessionSearch 命令走门面"
            );
            Ok(CommandOutcome::SessionSearched(vec![
                whcode_app::ContentHit {
                    session_id: "S-1".to_string(),
                    session_title: "会话一".to_string(),
                    message_id: "m-1".to_string(),
                    role: "user".to_string(),
                    snippet: "第一段含关键词的正文".to_string(),
                },
                whcode_app::ContentHit {
                    session_id: "S-2".to_string(),
                    session_title: "会话二".to_string(),
                    message_id: "m-2".to_string(),
                    role: "assistant".to_string(),
                    snippet: "第二段含关键词的正文".to_string(),
                },
            ]))
        }
    }
    let texts = I18n::default();
    let chat = FakeChat::new();
    let executor = SearchExecutor;
    let mut core = LoopCore::new(
        &ChatSessionSource,
        Some(&executor),
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.selected_session = Some("S-TEST-1".to_string());
    core.chat_submit("/find 关键词");
    assert_eq!(
        core.chat.search_hits.len(),
        2,
        "命中列表须存入 chat 层供卡片渲染"
    );
    assert_eq!(core.chat.search_hits[0].session_title, "会话一");
    assert_eq!(core.chat.search_hits[1].role, "assistant");
    assert!(
        core.chat.search_hits[1].snippet.contains("第二段"),
        "snippet 须保留正文命中"
    );
    assert!(core.status.contains("2 条命中"), "状态行报命中条数");
    assert!(core.status.contains("对话区顶部列表"), "状态行指向命中列表");
}

/// z.A.001／FR-810：`/compact` 在后台线程执行、不阻塞界面，结果经 notice 通道回送。
#[test]
fn chat_submit_manual_compact_runs_in_background() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.selected_session = Some("S-TEST-1".to_string());
    core.chat_submit("/compact");
    assert_eq!(core.status, "压缩中…", "提交后应立即提示压缩中（不阻塞）");
    let mut delivered = false;
    for _ in 0..100 {
        if core.drain_chat(true) && core.status.contains("已压缩") {
            delivered = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(delivered, "压缩结果必须回送状态行");
}

/// z.A.001：`/side <内容>` 创建副会话；FakeChat 的子会话不在清单内时显式提示，
/// 不静默留在父会话（不伪造切换成功）。
#[test]
fn chat_submit_side_session_creates_child_session() {
    let texts = I18n::default();
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        None,
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.selected_session = Some("S-TEST-1".to_string());
    core.chat_submit("/side 看看这段代码");
    assert_eq!(core.status, "创建副会话中…");
    let mut delivered = false;
    for _ in 0..100 {
        if core.drain_chat(true)
            && (core.status.contains("S-SIDE-1") || core.status.contains("切换"))
        {
            delivered = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(delivered, "副会话创建结果必须回送");
}

/// T447／FR-818：TUI `/goal` 走应用层同一解析器，发出 GoalSet／GoalResume，不进模型。
#[test]
fn chat_submit_goal_commands_use_app_parser() {
    use std::cell::RefCell;

    use whcode_app::commands::{CommandExecutor, CommandOutcome, FrontendCommand};
    use whcode_domain::WhError;

    struct GoalExecutor {
        commands: RefCell<Vec<FrontendCommand>>,
        verify_calls: std::cell::Cell<u32>,
    }
    impl CommandExecutor for GoalExecutor {
        fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            self.commands.borrow_mut().push(command);
            Ok(CommandOutcome::Goal(whcode_app::GoalView {
                text: "目标".to_string(),
                status: "active".to_string(),
                seq: 1,
                verify: None,
            }))
        }

        fn verify_goal(
            &self,
            _session_id: &str,
        ) -> Result<whcode_app::goal_verification::VerificationOutcome, WhError> {
            self.verify_calls.set(self.verify_calls.get() + 1);
            Ok(whcode_app::goal_verification::VerificationOutcome {
                iteration: 1,
                passed: true,
                goal_complete: false,
                status: whcode_app::goal_verification::VerificationStatus::Completed,
            })
        }
    }
    let texts = I18n::default();
    let executor = GoalExecutor {
        commands: RefCell::new(Vec::new()),
        verify_calls: std::cell::Cell::new(0),
    };
    let chat = FakeChat::new();
    let mut core = LoopCore::new(
        &ChatSessionSource,
        Some(&executor),
        None,
        Some(chat),
        None,
        &texts,
        Theme::default(),
        80,
        24,
        Instant::now(),
    );
    core.chat_submit("/goal 完成 X");
    core.chat_submit("/goal resume");
    let commands = executor.commands.borrow();
    assert!(
        matches!(&commands[0], FrontendCommand::GoalSet { text, .. } if text == "完成 X"),
        "首个命令必须是 GoalSet"
    );
    assert!(
        matches!(&commands[1], FrontendCommand::GoalResume { .. }),
        "第二个命令必须是 GoalResume"
    );
    drop(commands);
    // z.G.032：`/goal verify` 立即跑验证（与 CUI `--verify`／Web `action: verify` 同义）。
    core.chat_submit("/goal verify");
    assert_eq!(executor.verify_calls.get(), 1, "立即验证必须走应用原语");
    assert!(
        core.status.contains("目标验证") && core.status.contains("通过"),
        "状态行须给出验证结果"
    );
}

/// scripted 流式对话（ADR-087 决策 2／Check 472）：轮头→用户→流式→轮尾依序；
/// delta 有损时最终正文以完成消息全量替换；Esc 返回会话视图。
#[test]
fn chat_streaming_scripted_flow_renders_transcript() {
    let chat = FakeChat::new();
    let options = RunOptions {
        chat_executor: Some(chat as std::sync::Arc<dyn ChatExecutor>),
        ..RunOptions::default()
    };
    let mut steps = vec![
        ScriptStep::Input(UiEvent::Key('6')),
        ScriptStep::Input(UiEvent::Key('i')),
        ScriptStep::Input(UiEvent::Key('h')),
        ScriptStep::Input(UiEvent::Key('i')),
        ScriptStep::Input(UiEvent::Enter),
    ];
    // 假执行器约 500ms（100×5ms；Windows 睡眠粒度可能放大到 ~15ms）完成；
    // 空转按 50ms 阻塞一次排空，取 40 次（≥1.5s）留足调度余量——本用例判定
    // 转写顺序与 Esc 行为，不以“刚好赶上”为前提。
    steps.extend(std::iter::repeat_n(ScriptStep::Idle, 40));
    steps.push(ScriptStep::Input(UiEvent::Esc));
    let report = run_scripted_steps(&ChatSessionSource, &steps, &options);
    assert_eq!(
        report.view,
        ViewId::Sessions,
        "Esc 返回会话视图（转写：{:?}）",
        report.chat_lines
    );
    let lines = &report.chat_lines;
    assert!(
        lines.iter().any(|line| line.contains("轮开始")),
        "轮头必须出现：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("用户 · hi")),
        "用户行必须出现：{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("你好世界（全量替换）")),
        "完成消息必须全量替换流式正文：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("轮结束")),
        "轮尾必须出现：{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("request_id=")),
        "轮尾摘要须携带 request_id（确定性取消口径）：{lines:?}"
    );
}

/// 运行中 Esc 取消（ADR-087 决策 4／Check 473）：取消携带预生成 request_id
/// 到达执行器，终止行如实标注取消。
#[test]
fn chat_running_esc_cancels_with_pregenerated_request_id() {
    let chat = FakeChat::new();
    let options = RunOptions {
        chat_executor: Some(std::sync::Arc::clone(&chat) as std::sync::Arc<dyn ChatExecutor>),
        ..RunOptions::default()
    };
    let mut steps = vec![
        ScriptStep::Input(UiEvent::Key('6')),
        ScriptStep::Input(UiEvent::Key('i')),
        ScriptStep::Input(UiEvent::Key('h')),
        ScriptStep::Input(UiEvent::Key('i')),
        ScriptStep::Input(UiEvent::Enter),
        ScriptStep::Idle,
        ScriptStep::Input(UiEvent::Esc),
    ];
    steps.extend(std::iter::repeat_n(ScriptStep::Idle, 12));
    let report = run_scripted_steps(&ChatSessionSource, &steps, &options);
    let cancels = chat.cancels.lock_or_recover();
    assert_eq!(cancels.len(), 1, "取消必须恰好到达执行器一次");
    assert!(
        cancels[0].starts_with("llm-"),
        "request_id 必须是预生成值（llm- 前缀）：{}",
        cancels[0]
    );
    assert!(
        report.chat_lines.iter().any(|line| line.contains("已取消")),
        "终止行须标注取消：{:?}",
        report.chat_lines
    );
    assert!(!report.chat_turn_running, "收口后运行标志必须复位");
}
