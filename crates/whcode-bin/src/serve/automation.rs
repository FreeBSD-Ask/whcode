//! 自动化与子代理回合调度（006 SA-002 从 `serve.rs` 按面拆出）。

use super::panels::*;
use super::routes::*;
use super::serve_security::*;
use super::*;

/// 派发一次自动化后台 turn（ADR-119）：复用 `turn-worker` 形态但**无 HTTP 回复客户端**，
/// 占用与 HTTP turn 同一 `active_turns` 上界，完成后经通道回送 `RunOutcome`（由循环在
/// 连接空闲时 `complete_due` 落库）。turn 只写事件，经既有 `poll_events` 异步广播。
///
/// 占用失败（槽位满）返回 `None`，不重试不伪造（调用方已按可用槽位认领，正常不触发）。
/// 自动化后台 turn 派发的共享依赖（打包避免参数过多，与 `PumpContext` 同口径，ADR-119）。
pub(crate) struct AutomationDispatch {
    pub(crate) conn: Arc<Mutex<Connection>>,
    pub(crate) llm: Arc<crate::llm_provider::ServeLlm>,
    pub(crate) approvals: Arc<ServeApprovals>,
    pub(crate) actor: Actor,
    pub(crate) active_turns: Arc<AtomicUsize>,
    pub(crate) done_tx: std::sync::mpsc::Sender<(String, whcode_app::automation::RunOutcome)>,
    /// 子代理后台 turn 的完成回送通道（与自动化 `done_tx` 分流：回送带 parent_session，
    /// 供循环把父会话 spawn 标记升级为终态，ADR-111 §2.3 join 点）。
    pub(crate) subagent_done_tx: std::sync::mpsc::Sender<SubagentCompletion>,
}

/// 派发一次自动化后台 turn（ADR-119）：复用 `turn-worker` 形态但**无 HTTP 回复客户端**，
/// 占用与 HTTP turn 同一 `active_turns` 上界，完成后经通道回送 `RunOutcome`（由循环在
/// 连接空闲时 `complete_due` 落库）。turn 只写事件，经既有 `poll_events` 异步广播。
///
/// 占用失败（槽位满）返回 `None`，不重试不伪造（调用方已按可用槽位认领，正常不触发）。
pub(crate) fn dispatch_automation_turn(
    dispatch: &AutomationDispatch,
    request: whcode_app::turn::TurnRequest,
    task_id: String,
) -> Option<std::thread::JoinHandle<()>> {
    // 判定与递增必须不可分割（与 HTTP turn 同口径，评审 M3）。
    let acquired = dispatch
        .active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < max_active_turns()).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return None;
    }
    // 依赖克隆给工作线程：spawn 失败时仍需用原 `active_turns` 回退释放（避免泄漏）。
    let slot_arc = Arc::clone(&dispatch.active_turns);
    let conn = Arc::clone(&dispatch.conn);
    let llm = Arc::clone(&dispatch.llm);
    let approvals = Arc::clone(&dispatch.approvals);
    let actor = dispatch.actor.clone();
    let done_tx = dispatch.done_tx.clone();
    let worker = std::thread::Builder::new()
        .name("automation-turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：Drop 保证计数不泄漏。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(Arc::clone(&slot_arc));
            // 先释放连接再回送结果：循环收到 outcome 时连接已空闲，可立即 `complete_due`。
            let outcome = (|| {
                let mut connection = match conn.lock() {
                    Ok(guard) => guard,
                    Err(_) => return whcode_app::automation::RunOutcome::Failed,
                };
                let context = llm.context();
                let mut gate = whcode_app::approval::ApprovalGate::for_store(
                    actor.id.clone(),
                    approvals.policy.clone(),
                    Some(&approvals.answers),
                    approvals.wait_ms,
                )
                // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
                .with_yolo(
                    whcode_app::permission_mode_is_yolo(&connection, &request.session_id)
                        .unwrap_or(false),
                );
                match whcode_app::turn::run_turn_with_approval(
                    &mut connection,
                    &DefaultPolicy,
                    &actor,
                    &context,
                    &request,
                    None,
                    None,
                    &mut gate,
                    serve_now_ms(),
                ) {
                    Ok(_) => whcode_app::automation::RunOutcome::Succeeded,
                    Err(_) => whcode_app::automation::RunOutcome::Failed,
                }
            })();
            {
                let _value = done_tx.send((task_id, outcome));
            }
        });
    match worker {
        Ok(handle) => Some(handle),
        Err(err) => {
            dispatch.active_turns.fetch_sub(1, Ordering::AcqRel);
            eprintln!("自动化 turn 工作线程启动失败：{err}");
            None
        }
    }
}

/// 幂等取得自动化任务的会话 id：由任务 id 派生 `automation:<task_id>`（命名空间前缀，避免
/// 与用户会话冲突），存在即复用、否则建一次——同一任务多次投递落在同一会话（ADR-119：
/// “重复投递不重复建会话”）。建会话走 store 原语（带审计由上层 turn 路径负责）。
///
/// # Errors
///
/// 查询或建会话失败时返回 [`WhError`]（调用方记日志并跳过该任务，不伪造成功）。
pub(crate) fn ensure_automation_session(
    conn: &Connection,
    task_id: &str,
) -> Result<String, WhError> {
    let session_id = format!("automation:{task_id}");
    let exists = matches!(
        whcode_store::directory::get_session(conn, &session_id),
        Ok(Some(_))
    );
    if !exists {
        whcode_store::directory::create_session_with_id(
            conn,
            &session_id,
            &format!("自动化任务 {task_id}"),
            "active",
            serve_now_ms(),
        )?;
    }
    Ok(session_id)
}

/// 子代理后台 turn 的独立子会话 id（ADR-111 §2.3 修订·子会话策略）：`subagent:<parent>:<id>`。
/// 由父会话＋子代理 id 确定派生——父 turn 在 join 点可据此找回子代理的产出（无需额外存列）。
///
/// 下列四个子代理派发原语（`subagent_session_id`／`ensure_subagent_session`／
/// `dispatch_subagent_turn`／`subagent_result_from_outcome`）经 `subagent_turn_dispatches_in_subsession_and_completes`
/// 端到端取证；serve-loop 编排驱动与父 turn 生成触发点是 T448 的剩余集成（登记不排期），
/// 故原语标记 `#[allow(dead_code)]`（与本仓 spec.rs／config.rs 惯例一致），不静默绕过安全告警。
#[allow(
    dead_code,
    reason = "子代理派发原语由端到端测试取证；serve-loop 编排驱动属 T448 剩余集成（登记不排期）"
)]
pub(crate) fn subagent_session_id(parent_session: &str, subagent_id: &str) -> String {
    format!("subagent:{parent_session}:{subagent_id}")
}

/// 幂等取得子代理子会话（ADR-111 §2.3 修订·子会话策略）：存在即复用、否则建一次。
///
/// 子 turn 落在此独立会话（单写者经连接锁保持）；父 turn 在 join 点据结果落 orchestrator 终态。
///
/// # Errors
///
/// 查询或建会话失败时返回 [`WhError`]（调用方记日志并跳过该子代理，不伪造成功）。
#[allow(
    dead_code,
    reason = "子代理派发原语由端到端测试取证；serve-loop 编排驱动属 T448 剩余集成（登记不排期）"
)]
pub(crate) fn ensure_subagent_session(
    conn: &Connection,
    parent_session: &str,
    subagent_id: &str,
) -> Result<String, WhError> {
    let session_id = subagent_session_id(parent_session, subagent_id);
    let exists = matches!(
        whcode_store::directory::get_session(conn, &session_id),
        Ok(Some(_))
    );
    if !exists {
        whcode_store::directory::create_session_with_id(
            conn,
            &session_id,
            &format!("子代理 {subagent_id}"),
            "active",
            serve_now_ms(),
        )?;
    }
    Ok(session_id)
}

/// 子代理后台 turn 派发（ADR-111 §2.3 修订·子会话策略）：在独立子会话 `subagent:<parent>:<id>`
/// 跑一次真实 turn（turn-worker 形态，单写者经连接锁保持），完成经 `subagent_done_tx` 回送
/// [`SubagentCompletion`]，由循环在连接空闲时 join 已结束 worker、据结果把父会话的 spawn
/// `queued` 标记升级为终态（join 点落表，ADR-111 §2.3）。
///
/// **连接锁安全（关键）**：建子会话与跑子 turn 都在**工作线程内**经连接锁完成——调用方（serve
/// 循环）此刻持有 `conn_guard`，若在本函数内 `conn.lock()` 会与其互锁而死锁。故本函数不触库，
/// 仅占 `active_turns` 槽位并 spawn 工作线程，立即返回。
///
/// 在途受 `active_turns` 上界约束（ADR-106，与 HTTP／自动化 turn 共享）。占槽失败返回 `None`
/// （调用方登记待派、下 tick 重试，不静默丢弃、不伪造）。
#[allow(
    clippy::too_many_arguments,
    reason = "参数是正交的派发上下文（派发记录、父会话、连接、turn 槽、审批面等）；收敛为结构体属独立重构"
)]
pub(crate) fn dispatch_subagent_turn(
    dispatch: &AutomationDispatch,
    parent_session: &str,
    tool_call_id: &str,
    subagent_id: &str,
    prompt: &str,
    provider: &str,
    workspace_root: Option<&Path>,
) -> Option<std::thread::JoinHandle<()>> {
    // 判定与递增必须不可分割（与 HTTP／自动化 turn 同口径，评审 M3）。
    let acquired = dispatch
        .active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < max_active_turns()).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return None;
    }
    // 依赖克隆给工作线程：spawn 失败时仍需用原 `active_turns` 回退释放（避免泄漏）。
    let slot_arc = Arc::clone(&dispatch.active_turns);
    let conn = Arc::clone(&dispatch.conn);
    let llm = Arc::clone(&dispatch.llm);
    let approvals = Arc::clone(&dispatch.approvals);
    let actor = dispatch.actor.clone();
    let done_tx = dispatch.subagent_done_tx.clone();
    let parent_session = parent_session.to_string();
    let tool_call_id = tool_call_id.to_string();
    let subagent_id = subagent_id.to_string();
    let provider = provider.to_string();
    let prompt = prompt.to_string();
    let workspace_root = workspace_root.map(Path::to_path_buf);
    let worker = std::thread::Builder::new()
        .name("subagent-turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：Drop 保证计数不泄漏。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(Arc::clone(&slot_arc));
            // 建子会话 + 跑子 turn 都在本帧持锁内完成（单写者）：先释放连接再回送结果，
            // 循环收到 completion 时连接已空闲，可立即把父会话 spawn 标记升级为终态。
            let completion = (|| {
                let mut connection = match conn.lock() {
                    Ok(guard) => guard,
                    Err(_) => {
                        return SubagentCompletion {
                            tool_call_id: tool_call_id.clone(),
                            subagent_id: subagent_id.clone(),
                            parent_session: parent_session.clone(),
                            outcome: whcode_app::automation::RunOutcome::Failed,
                        };
                    }
                };
                // 幂等建子会话（存在即复用）；失败按结构化失败回送，不伪造成功。
                let session_id =
                    match ensure_subagent_session(&connection, &parent_session, &subagent_id) {
                        Ok(id) => id,
                        Err(err) => {
                            eprintln!("子代理会话建立失败：{err}");
                            return SubagentCompletion {
                                tool_call_id: tool_call_id.clone(),
                                subagent_id: subagent_id.clone(),
                                parent_session: parent_session.clone(),
                                outcome: whcode_app::automation::RunOutcome::Failed,
                            };
                        }
                    };
                let request_id = Some(whcode_app::llm::generate_request_id(
                    &session_id,
                    &provider,
                    &prompt,
                    serve_now_ms(),
                ));
                let request = whcode_app::turn::TurnRequest {
                    session_id,
                    provider: provider.clone(),
                    prompt: prompt.clone(),
                    model: None,
                    max_tokens: None,
                    thinking_level: None,
                    request_id,
                    iterations_limit: None,
                    budget_tokens: None,
                    workspace_root: workspace_root.clone(),
                    depth: 1,
                    steer: None,
                    attachments: Vec::new(),
                    client_id: None,
                    tool_search: false,
                    replacement_kind: None,
                };
                let context = llm.context();
                let mut gate = whcode_app::approval::ApprovalGate::for_store(
                    actor.id.clone(),
                    approvals.policy.clone(),
                    Some(&approvals.answers),
                    approvals.wait_ms,
                )
                // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
                .with_yolo(
                    whcode_app::permission_mode_is_yolo(&connection, &request.session_id)
                        .unwrap_or(false),
                );
                let outcome = match whcode_app::turn::run_turn_with_approval(
                    &mut connection,
                    &DefaultPolicy,
                    &actor,
                    &context,
                    &request,
                    None,
                    None,
                    &mut gate,
                    serve_now_ms(),
                ) {
                    Ok(_) => whcode_app::automation::RunOutcome::Succeeded,
                    Err(_) => whcode_app::automation::RunOutcome::Failed,
                };
                SubagentCompletion {
                    tool_call_id: tool_call_id.clone(),
                    subagent_id: subagent_id.clone(),
                    parent_session: parent_session.clone(),
                    outcome,
                }
            })();
            {
                let _value = done_tx.send(completion);
            }
        });
    match worker {
        Ok(handle) => Some(handle),
        Err(err) => {
            dispatch.active_turns.fetch_sub(1, Ordering::AcqRel);
            eprintln!("子代理 turn 工作线程启动失败：{err}");
            None
        }
    }
}

/// 子代理后台 turn 的完成回送（join 点据它把父会话 spawn 标记升级为终态）。
pub(crate) struct SubagentCompletion {
    /// 父 turn 中 `spawn_subagent` 调用的工具调用 ID（终态事件据此与 `queued` 标记配对）。
    pub(crate) tool_call_id: String,
    /// 子代理稳定 id（父会话内单调）。
    pub(crate) subagent_id: String,
    /// 父会话 id（终态事件落此会话）。
    pub(crate) parent_session: String,
    /// 子 turn 结果（成功／失败，结构化不吞错）。
    pub(crate) outcome: whcode_app::automation::RunOutcome,
}

/// 子代理 join 点落父会话终态（ADR-111 §2.3：父 turn 在 join 点据完成结果落 orchestrator 终态，
/// 按提交序与 ADR-052 “父会话落表”一致）。把父 turn 已落的 `ToolCallStarted`（面板“运行中”）
/// 升级为 `ToolCallFinished`（state=completed/failed）——面板按 `tool_call_id` 配对（panels::subagent_runs）。
/// 产出正文在子会话 `subagent:<parent>:<id>`，父侧据 `subagent_id` 派生找回，不另存列、不重复回填。
///
/// # Errors
///
/// 写父会话事件失败时返回 [`WhError`]（调用方记日志、不静默；父会话 spawn 标记停留在“运行中”）。
pub(crate) fn finalize_subagent_completion(
    conn: &mut Connection,
    completion: &SubagentCompletion,
) -> Result<(), WhError> {
    use whcode_app::automation::RunOutcome;
    use whcode_store::turn::TurnEventDraft;
    let state = match completion.outcome {
        RunOutcome::Succeeded => "completed",
        RunOutcome::Failed => "failed",
    };
    let event = TurnEventDraft {
        kind: whcode_domain::EventKind::ToolCallFinished,
        request_id: Some(completion.subagent_id.clone()),
        tool_call_id: Some(completion.tool_call_id.clone()),
        client_id: None,
        payload: serde_json::json!({
            "kind": whcode_domain::EventKind::ToolCallFinished.as_str(),
            "request_id": completion.subagent_id,
            "tool_call_id": completion.tool_call_id,
            "tool_name": "spawn_subagent",
            "state": state,
            "subagent_id": completion.subagent_id,
        }),
    };
    whcode_store::turn::append_turn(conn, &completion.parent_session, &[event], &[])
        .map(|_| ())
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("子代理终态落父会话失败：{err}")))
}

/// 一次自动化到期 tick（ADR-119）：循环判定节流到达、连接空闲后调用——按可用 turn 槽位
/// 认领到期任务、幂等建会话、派发后台 turn。认领即派发（不重投漏投）；空提示／无剖面即
/// 跳过、不伪造。抽出以便对状态机与派发决策做确定性单测（不依赖 60s 节流与真实循环）。
pub(crate) fn run_automation_tick(
    dispatch: &AutomationDispatch,
    conn: &mut Connection,
    active_turns: &Arc<AtomicUsize>,
    workers: &mut Vec<std::thread::JoinHandle<()>>,
    progressed: &mut bool,
    workspace_root: Option<&Path>,
    now_ms: u64,
) {
    let active = active_turns.load(Ordering::Acquire);
    if active >= max_active_turns() {
        return;
    }
    let idle = active == 0;
    // 认领数＝可用 turn 槽位：认领即派发，避免认领多于派发而漏投（ADR-119）。
    let capacity = max_active_turns() - active;
    let claims = match whcode_app::automation::claim_due(conn, now_ms, idle, capacity) {
        Ok(claims) => claims,
        Err(err) => {
            eprintln!("自动化到期认领失败：{err}");
            return;
        }
    };
    let mut dispatched = 0usize;
    for (slot, spec) in claims {
        if spec.prompt.is_empty() {
            continue; // 空提示＝尚无动作，认领留痕、不派发、不伪造
        }
        // 无剖面即不派发（ADR-031：无剖面即无请求，默认离线）。
        let Some(provider) = dispatch.llm.registry.as_ref().and_then(|registry| {
            registry
                .profiles()
                .first()
                .map(|profile| profile.name.clone())
        }) else {
            continue;
        };
        // 会话幂等：由任务 id 派生 `automation:<task_id>`，找或建，不重复建。
        let session_id = match ensure_automation_session(conn, &slot.task_id) {
            Ok(id) => id,
            Err(err) => {
                eprintln!("自动化会话建立失败：{err}");
                continue;
            }
        };
        let request = whcode_app::turn::TurnRequest {
            session_id: session_id.clone(),
            provider: provider.clone(),
            prompt: spec.prompt.clone(),
            model: None,
            max_tokens: None,
            thinking_level: None,
            request_id: Some(whcode_app::llm::generate_request_id(
                &session_id,
                &provider,
                &spec.prompt,
                now_ms,
            )),
            iterations_limit: None,
            budget_tokens: None,
            workspace_root: workspace_root.map(std::path::Path::to_path_buf),
            depth: 0,
            steer: None,
            attachments: Vec::new(),
            client_id: None,
            tool_search: false,
            replacement_kind: None,
        };
        if let Some(handle) = dispatch_automation_turn(dispatch, request, slot.task_id.clone()) {
            workers.push(handle);
            dispatched += 1;
        }
    }
    if dispatched > 0 {
        *progressed = true;
    }
}
