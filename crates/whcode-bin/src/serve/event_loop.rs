//! 单线程多路复用服务循环、事件广播与投影重同步（006 SA-002 从 `serve.rs` 按面拆出）。

use super::automation::*;
use super::panels::*;
use super::pump::*;
use super::routes::*;
use super::serve_security::*;
use super::state::*;
use super::ws_frames::*;
use super::*;

/// 服务循环：单线程非阻塞多路复用（结构、正负与失效条件见模块文档并发设计档案）。
///
/// `tls` 为 `Some` 时新连接先完成 TLS 握手（在既有循环线程内推进，无新增线程）；
/// 为 `None` 时保持 `--tls off` 的明文语义（ADR-040 决策 3）。
pub(crate) fn serve_loop(
    listener: TcpListener,
    conn: Arc<Mutex<Connection>>,
    actor: Actor,
    security: ServeSecurity,
    tls: Option<Arc<ServerConfig>>,
    workspace_root: Option<&Path>,
    shutdown: Option<&AtomicBool>,
) -> Result<(), WhError> {
    listener.set_nonblocking(true).map_err(|err| {
        WhError::new(ErrorCode::IoError, format!("监听套接字非阻塞化失败：{err}"))
    })?;
    let policy = DefaultPolicy;
    let mut state = BroadcastState::new();
    let mut clients: Vec<Client> = Vec::new();
    // 每连接响应共享同一 CSP（按实际监听来源生成；F-07）。
    let csp = security_policy(&security.origins);
    // 游标起点 = 启动时工作区最大 seq（与 build_snapshot().event_cursor 同一底层
    // `query::latest_seq`；直接取它是因为快照还要求已存在会话，空库会 NotFound）。
    // v1 只广播启动后的新事件；历史经 /api/events 补拉（FR-202/605）。
    let mut cursor = {
        let guard = conn.lock_or_recover();
        whcode_store::query::latest_seq(&guard)?
    };
    // 投影增量缓存（T439）：单线程所有权、会话数有界；只存投影行，不存凭据。
    let mut projection_cache = whcode_app::projection::ProjectionCache::new();
    let mut last_poll = Instant::now();
    // 活跃 turn 槽位（ADR-058 §2.4）：请求线程原子占用、worker 退出时释放——
    // 同 tick 多请求共用陈旧计数会超发（评审 M3），所以判定与递增必须不可分割。
    let active_turns = Arc::new(AtomicUsize::new(0));
    // 附件暂存（T463／ADR-128）：Web 请求体上限 1 MiB 与附件单件上限 5 MiB 之间的桥。
    // 有界、进程内、不落盘；请求线程写入，turn worker 在结束后消费（`Arc<Mutex<…>>`）。
    let attachment_stash = Arc::new(std::sync::Mutex::new(
        whcode_web::attachments::AttachmentStash::new(),
    ));
    // 自动化到期派发状态（ADR-119）：节流时钟、完成回送通道、在途 worker 跟踪。
    // worker 有界——每个对应一个占用的 turn 槽（≤`MAX_ACTIVE_TURNS`），收口时 join，无常驻线程。
    let mut last_automation = Instant::now();
    let (automation_done_tx, automation_done_rx) =
        std::sync::mpsc::channel::<(String, whcode_app::automation::RunOutcome)>();
    let mut automation_workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    // 子代理后台 turn 编排（ADR-111 §2.3 修订·子会话策略）：父 turn 经 `TurnOutcome::subagent_spawns`
    // 登记派发意图 → drain 经 `subagent_spawn_tx` 送循环 → 循环占槽位派发到子会话、join 已结束
    // worker、据完成结果把父会话 spawn 标记升级为终态。两条通道分流：完成回送带 parent_session
    // 与 tool_call_id（终态落父会话），与自动化 `done_tx` 区分。worker 与待派列表有界（见下）。
    let (subagent_spawn_tx, subagent_spawn_rx) =
        std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
    let (subagent_done_tx, subagent_done_rx) = std::sync::mpsc::channel::<SubagentCompletion>();
    let mut subagent_workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut subagent_pending: Vec<whcode_app::turn::SubagentSpawn> = Vec::new();
    let automation_dispatch = AutomationDispatch {
        conn: Arc::clone(&conn),
        llm: Arc::clone(&security.llm),
        approvals: Arc::clone(&security.approvals),
        actor: actor.clone(),
        active_turns: Arc::clone(&active_turns),
        done_tx: automation_done_tx.clone(),
        subagent_done_tx: subagent_done_tx.clone(),
    };
    loop {
        // ADR-096：可选停止信号（仅测试基建注入；生产传 `None`，语义不变）。
        // 测试线程必须在进程退出前有序退出——否则仍在 DuckDB 静态注册表上查询，
        // 与静态析构竞争（A2 SIGSEGV 根因）。
        if shutdown.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Ok(());
        }
        let mut progressed = false;
        accept_ready(&listener, &mut clients, &mut progressed, tls.as_ref(), &csp);
        // 连接槽（ADR-058）：turn 工作线程持锁时为 `None`——静态资产照常服务，
        // 触库请求显式 503 busy（不静默阻塞唯一循环线程）；事件轮询跳过，
        // turn 结束后批次自然补齐（实时流量由 delta 帧承载）。
        let mut conn_guard = match conn.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::WouldBlock) => None,
            Err(std::sync::TryLockError::Poisoned(_)) => {
                // 单连接＝唯一写路径（Check 98）：一致性被破坏即 fail-fast。
                return Err(WhError::new(
                    ErrorCode::IoError,
                    "store 连接锁中毒（turn 工作线程 panic）".to_string(),
                ));
            }
        };
        // 参数组（不是新状态）：把装配根注入的共享只读句柄与 turn 槽位打包，
        // 避免泵函数参数个数继续膨胀（clippy too_many_arguments）。
        let pumps = PumpContext {
            turn_conn: &conn,
            actor: &actor,
            security: &security,
            workspace_root,
            active_turns: &active_turns,
            attachments: &attachment_stash,
        };
        for client in clients.iter_mut() {
            pump_client(
                client,
                &mut state,
                conn_guard.as_deref_mut(),
                &pumps,
                &mut progressed,
            );
        }
        drain_turn_pending(
            &mut clients,
            &mut state,
            &mut progressed,
            &subagent_spawn_tx,
        );
        // 命令面板之外的投影面（T439）：resync 请求在同 tick 内应答（有界：每
        // 订阅者一条，tick 内一次）；连接锁被 turn 占用时显式回 busy，不阻塞循环。
        drain_projection_resync(
            &mut clients,
            &mut state,
            conn_guard.as_deref(),
            &policy,
            &actor,
            &mut projection_cache,
            &mut progressed,
        );
        if conn_guard.is_some() && last_poll.elapsed() >= EVENT_POLL_INTERVAL {
            last_poll = Instant::now();
            match broadcast::poll_events(
                conn_guard.as_deref().expect("上方刚判定可用"),
                &policy,
                &actor,
                cursor,
            ) {
                Ok(batch) => {
                    cursor = batch.cursor;
                    let affected = batch.sessions.clone();
                    broadcast_and_flush(batch.frames, &mut clients, &mut state, &mut progressed);
                    // 事件广播之后按受影响会话重算投影并只发增量（V4 投影，T439）：
                    // 只对已建立 base 的订阅者扇出，gap 留给客户端 resync。
                    broadcast_projection_deltas(
                        ProjectionContext {
                            conn: conn_guard.as_deref().expect("上方刚判定可用"),
                            policy: &policy,
                            actor: &actor,
                        },
                        &affected,
                        &mut projection_cache,
                        &mut clients,
                        &mut state,
                        &mut progressed,
                    );
                }
                Err(err) => {
                    eprintln!("事件轮询失败：{err}");
                }
            }
            // 投影重算与事件广播共用 200 ms 节流；单 tick 成本已由受影响会话数上界
            // 约束（`MAX_PROJECTION_SESSIONS`＋`POLL_BATCH_FRAMES`）。
        }
        // 自动化到期派发（ADR-119）：连接空闲且 turn 槽位有余量时，按节流认领到期任务并
        // 派发后台 turn（Reactor timer 事件 + Active Object；不阻塞循环、不新增常驻线程）。
        // 连接被 turn 占用时整块跳过——不触库、不认领（空闲不轮询，NFR-211）。
        if conn_guard.is_some() {
            // 先回收已结束的在途 worker（join 后移除，保持 Vec 有界）。
            let mut index = 0;
            while index < automation_workers.len() {
                if automation_workers[index].is_finished() {
                    {
                        let _value = automation_workers.swap_remove(index).join();
                    }
                } else {
                    index += 1;
                }
            }
            // 完成通道回送的 RunOutcome 落库（连接此刻空闲可写）；失败显式记日志、不静默。
            while let Ok((task_id, outcome)) = automation_done_rx.try_recv() {
                if let Err(err) = whcode_app::automation::complete_due(
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &task_id,
                    outcome,
                ) {
                    eprintln!("自动化完成落库失败：{err}");
                }
            }
            if active_turns.load(Ordering::Acquire) < max_active_turns()
                && last_automation.elapsed() >= AUTOMATION_TICK_INTERVAL
            {
                last_automation = Instant::now();
                run_automation_tick(
                    &automation_dispatch,
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &active_turns,
                    &mut automation_workers,
                    &mut progressed,
                    workspace_root,
                    serve_now_ms(),
                );
            }
            // 子代理后台 turn 编排（ADR-111 §2.3 修订·子会话策略）：派发 drain 收集的派发意图、
            // join 已结束 worker、据完成结果把父会话 spawn 标记升级为终态。连接空闲时整块进行
            // （终态写父会话需单写者持锁）。worker 与待派列表有界（在途受 active_turns 上界约束）。
            // 1) 派发意图：占槽满则留待下 tick（不丢弃、不静默扩容、不伪造）。
            while let Ok(spawn) = subagent_spawn_rx.try_recv() {
                subagent_pending.push(spawn);
            }
            let mut retry = Vec::new();
            for spawn in std::mem::take(&mut subagent_pending) {
                match dispatch_subagent_turn(
                    &automation_dispatch,
                    &spawn.parent_session,
                    &spawn.tool_call_id,
                    &spawn.subagent_id,
                    &spawn.prompt,
                    &spawn.provider,
                    spawn.workspace_root.as_deref().map(std::path::Path::new),
                ) {
                    Some(handle) => subagent_workers.push(handle),
                    None => retry.push(spawn),
                }
            }
            subagent_pending = retry;
            // 2) join 已结束 worker（有界：收口即移除，不无界累积）。
            let mut sub_index = 0;
            while sub_index < subagent_workers.len() {
                if subagent_workers[sub_index].is_finished() {
                    {
                        let _value = subagent_workers.swap_remove(sub_index).join();
                    }
                } else {
                    sub_index += 1;
                }
            }
            // 3) 收完成回送、落父会话终态（连接此刻空闲可写；失败记日志、不静默）。
            while let Ok(completion) = subagent_done_rx.try_recv() {
                if let Err(err) = finalize_subagent_completion(
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &completion,
                ) {
                    eprintln!("子代理终态落父会话失败：{err}");
                }
            }
        }
        reap(&mut clients, &mut state);
        if !progressed {
            std::thread::sleep(IDLE_PARK);
        }
    }
}

/// turn 增量排水与完成收敛（ADR-058 §2.2）：每 tick 至多 [`TURN_DELTA_DRAIN_PER_TICK`]
/// 帧增量（＝出站队列容量，整批入队不溢出）经 [`broadcast_and_flush`] 广播给订阅者；
/// 完成即组装与同步路径**相同**的 JSON 信封并把发起连接转入响应写出；工作线程在
/// 此 join（`JoinHandle` RAII，无常驻线程）。完成通道断开（工作线程 panic 或发送端
/// 先行销毁）按结构化失败收敛——不把“无响应”伪装成成功，也不让连接悬挂。
///
/// 组装单 tick 的 turn 流帧（纯函数）：`llm.chunk` 逐条 ＋ `llm.loss` 汇总。
///
/// 帧内必须带 `session`/`request_id`（评审 M9）：两个活跃 turn 的增量在同一条订阅
/// 流上混排，缺这两个字段消费端无法归属；`llm.loss` 公布丢帧数，避免有损通道把
/// “少了几块”伪装成“模型只输出了这些”。
pub(crate) fn turn_stream_frames(
    session: &str,
    request_id: Option<&str>,
    deltas: &[(u64, String)],
    lost: u64,
) -> Vec<Vec<u8>> {
    let mut frames = Vec::with_capacity(deltas.len() + 1);
    for (index, delta) in deltas {
        frames.push(
            serde_json::to_vec(&serde_json::json!({
                "type": "llm.chunk",
                "session": session,
                "request_id": request_id,
                "index": index,
                "delta": delta,
            }))
            .unwrap_or_default(),
        );
    }
    if lost > 0 {
        frames.push(
            serde_json::to_vec(&serde_json::json!({
                "type": "llm.loss",
                "session": session,
                "request_id": request_id,
                "dropped": lost,
            }))
            .unwrap_or_default(),
        );
    }
    frames
}

/// 独立成函数以便对状态机做确定性单测（不依赖真实 provider）。
pub(crate) fn drain_turn_pending(
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
    subagent_spawn_tx: &std::sync::mpsc::Sender<whcode_app::turn::SubagentSpawn>,
) {
    // turn 增量排水与完成收敛（ADR-058）：每 tick 至多 TURN_DELTA_DRAIN_PER_TICK
    // 帧（＝出站队列容量，整批入队不溢出）；完成即组装与同步路径相同的信封并
    // join 工作线程（客户端提前断开 → 通道断开按结构化失败收敛，无泄漏）。
    let mut delta_frames: Vec<Vec<u8>> = Vec::new();
    let mut finished: Vec<(usize, Result<whcode_app::turn::TurnOutcome, WhError>)> = Vec::new();
    let mut aborted: Vec<usize> = Vec::new();
    for (index, client) in clients.iter_mut().enumerate() {
        let Phase::TurnPending {
            session,
            request_id,
            progress,
            done,
            dropped,
            ..
        } = &mut client.phase
        else {
            continue;
        };
        let mut batch: Vec<(u64, String)> = Vec::new();
        for _ in 0..TURN_DELTA_DRAIN_PER_TICK {
            match progress.try_recv() {
                Ok(chunk) => batch.push(chunk),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        // 丢帧公开（评审 M5）：有损通道满即丢，但丢了多少必须可观测——以
        // `llm.loss` 帧随同一订阅流下发，不静默。
        let lost = dropped.swap(0, Ordering::AcqRel);
        if !batch.is_empty() || lost > 0 {
            *progressed = true;
            // `turn_stream_frames` 产出 JSON 载荷；广播队列收的是**已编码**的 WS 帧
            // （与 `poll_events` 同口径）。不在这里编码，delta 会以裸 JSON 写进 WS 流，
            // 客户端按 RFC 6455 解析必然帧错位（用例 9 的 socket 级回归捕获）。
            delta_frames.extend(
                turn_stream_frames(session.as_str(), request_id.as_deref(), &batch, lost)
                    .into_iter()
                    .map(|payload| ws::encode_text_frame(&payload)),
            );
        }
        match done.try_recv() {
            Ok(outcome) => finished.push((index, outcome)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => aborted.push(index),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    if !delta_frames.is_empty() {
        broadcast_and_flush(delta_frames, clients, state, progressed);
    }
    for index in aborted {
        // 工作线程提前终止（panic 或发送端先行销毁）：按结构化失败收敛，
        // 不把“无响应”伪装成成功，也不让客户端悬挂在 TurnPending。
        finished.push((
            index,
            Err(WhError::internal("turn 工作线程提前终止（完成通道关闭）")),
        ));
    }
    for (index, outcome) in finished {
        let Some(client) = clients.get_mut(index) else {
            continue;
        };
        let response = match outcome {
            Ok(mut outcome) => {
                // 子代理派发意图送循环编排（ADR-111 §2.3）：父 turn 已结束、连接空闲，循环据
                // active_turns 占槽派发到子会话。发送失败＝循环已退出（进程收尾），不重试。
                for spawn in std::mem::take(&mut outcome.subagent_spawns) {
                    {
                        let _value = subagent_spawn_tx.send(spawn);
                    }
                }
                let value = serde_json::to_value(&outcome).unwrap_or_else(|err| {
                    serde_json::json!({
                        "error": {
                            "code": "internal",
                            "message": format!("LLM 结果序列化失败：{err}"),
                        }
                    })
                });
                HttpResponse::json(200, &value)
            }
            Err(err) => api::error_response(&err),
        };
        if let Phase::TurnPending { worker, .. } = &mut client.phase {
            // join 失败＝工作线程 panic：响应已按失败信封收敛，join 结果不传播
            // （毒锁由下个 tick 的 try_lock fail-fast 承担）。
            if let Some(worker) = worker.take() {
                {
                    let _value = worker.join();
                }
            }
        }
        enter_writing(client, &Reply::plain(response), None);
        *progressed = true;
    }
}

/// 帧广播＋慢客户端断开＋逐帧刷新（事件轮询与 turn delta 共用的落点，Check 199）。
pub(crate) fn broadcast_and_flush(
    frames: Vec<Vec<u8>>,
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    for frame in frames {
        *progressed = true;
        for slow in state.broadcast_frame(frame) {
            // 慢客户端策略：断开慢者，不停别人。队列已满的连接不再写
            // 关闭帧（只会继续积压），直接断开（Check 199）。
            if let Some(client) = clients.iter_mut().find(
                |candidate| matches!(&candidate.phase, Phase::Subscriber { id, .. } if *id == slow),
            ) {
                client.dead = true;
            }
        }
        // 逐帧即时刷新：正常客户端当帧送达（队列不积压），慢客户端
        // 队列抬升、涨满即被断——广播延迟无劣化的落点（Check 199）。
        flush_queues(clients, state, progressed);
    }
}

/// 解析客户端文本帧中的投影 resync 请求（T439／FR-810）。
///
/// 三态：`Ok(None)` = 非 resync（既有 v1 客户端文本，忽略且不改变状态）；
/// `Ok(Some(_))` = 合法请求；`Err(reason)` = 意图是 resync 但字段非法（回显式错误帧）。
pub(crate) fn parse_projection_resync(
    text: &str,
) -> Result<Option<ProjectionResyncRequest>, &'static str> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    if value.get("type").and_then(serde_json::Value::as_str) != Some("projection.resync") {
        return Ok(None);
    }
    let session = value
        .get("session")
        .and_then(serde_json::Value::as_str)
        .filter(|session| !session.trim().is_empty() && session.len() <= 128)
        .ok_or("invalid_session")?;
    let epoch = match value.get("epoch") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(epoch)) if !epoch.is_empty() && epoch.len() <= 128 => {
            Some(epoch.clone())
        }
        Some(_) => return Err("invalid_epoch"),
    };
    let seq = match value.get("seq") {
        None | Some(serde_json::Value::Null) => None,
        Some(seq) => Some(seq.as_u64().ok_or("invalid_seq")?),
    };
    Ok(Some(ProjectionResyncRequest {
        session: session.to_string(),
        epoch,
        seq,
    }))
}

/// 订阅者按 id 标记断开（慢客户端／错误帧溢出；只断该连接）。
pub(crate) fn kill_subscriber(clients: &mut [Client], id: ClientId) {
    if let Some(client) = clients
        .iter_mut()
        .find(|candidate| matches!(&candidate.phase, Phase::Subscriber { id: existing, .. } if *existing == id))
    {
        client.dead = true;
    }
}

/// 投影 resync 应答载荷（纯函数，路由与测试共用同一形状）。
pub(crate) fn projection_resync_payload(
    request: &ProjectionResyncRequest,
    snapshot: &whcode_app::projection::ProjectionSnapshot,
    plan: &whcode_app::projection::ResyncPlan,
) -> serde_json::Value {
    match plan {
        whcode_app::projection::ResyncPlan::ResumeEmpty => serde_json::json!({
            "type": "projection.resume",
            "session": request.session,
            "epoch": snapshot.epoch,
            "seq": snapshot.seq,
            "deltas": [],
        }),
        whcode_app::projection::ResyncPlan::Resume(deltas) => serde_json::json!({
            "type": "projection.resume",
            "session": request.session,
            "epoch": snapshot.epoch,
            "seq": snapshot.seq,
            "deltas": deltas,
        }),
        whcode_app::projection::ResyncPlan::Snapshot { reason } => serde_json::json!({
            "type": "projection.snapshot",
            "session": request.session,
            "reason": reason,
            "snapshot": snapshot,
        }),
    }
}

/// 处理本 tick 内的投影 resync 请求（T439）：每订阅者至多一条，取出即消费。
///
/// 连接锁被 turn 工作线程占用时回 `busy`（显式、可重试），不阻塞唯一循环线程。
/// 快照与 resume 都会把订阅者水位推进到 `snapshot.seq`；后续增量按该水位扇出。
pub(crate) fn drain_projection_resync(
    clients: &mut [Client],
    state: &mut BroadcastState,
    conn: Option<&Connection>,
    policy: &dyn Policy,
    actor: &Actor,
    cache: &mut whcode_app::projection::ProjectionCache,
    progressed: &mut bool,
) {
    for id in state.subscriber_ids() {
        let Some(request) = state.take_resync(id) else {
            continue;
        };
        *progressed = true;
        let Some(conn) = conn else {
            let payload = serde_json::json!({
                "type": "projection.error",
                "session": request.session,
                "reason": "busy",
                "message": "数据库连接被 turn 占用；稍后重试 resync",
            })
            .to_string();
            match state.push_text(id, &payload) {
                Ok(true) => kill_subscriber(clients, id),
                Ok(false) => {}
                Err(err) => eprintln!("投影忙回复超限：{err}"),
            }
            continue;
        };
        let snapshot = match whcode_app::projection::projection_snapshot_with_epoch(
            conn,
            policy,
            actor,
            &request.session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
            whcode_app::projection::process_epoch(),
        ) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                let payload = serde_json::json!({
                    "type": "projection.error",
                    "session": request.session,
                    "reason": "query_failed",
                    "message": err.message,
                })
                .to_string();
                match state.push_text(id, &payload) {
                    Ok(true) => kill_subscriber(clients, id),
                    Ok(false) => {}
                    Err(err) => eprintln!("投影错误帧超限：{err}"),
                }
                continue;
            }
        };
        // 缓存覆盖到的会话可从保留窗续传；否则由本次快照裁决（no_base／epoch 等）。
        let plan = match cache.get(&request.session) {
            Some(log) if log.epoch() == snapshot.epoch && log.seq() == snapshot.seq => {
                log.resync(request.base())
            }
            _ => whcode_app::projection::ProjectionLog::from_snapshot(snapshot.clone())
                .resync(request.base()),
        };
        // 无论回复形式，缓存与订阅者水位都推进到本次快照。
        {
            let _value = cache.update(snapshot.clone());
        }
        let payload = projection_resync_payload(&request, &snapshot, &plan).to_string();
        match state.push_text(id, &payload) {
            Ok(true) => {
                kill_subscriber(clients, id);
                continue;
            }
            Ok(false) => {}
            Err(err) => {
                eprintln!("投影回复帧超限（{id:?}）：{err}");
                continue;
            }
        }
        state.record_projection(id, &request.session, &snapshot.epoch, snapshot.seq);
    }
}

/// 事件轮询后按受影响会话重算投影，并向已对齐的订阅者广播增量（T439）。
///
/// 只处理本批事件涉及的会话（≤ [`broadcast::POLL_BATCH_FRAMES`]），缓存条目有界；
/// 无实际变化不发帧；投影计算失败只留 stderr，不影响事件广播本身。
pub(crate) struct ProjectionContext<'a> {
    pub(crate) conn: &'a Connection,
    pub(crate) policy: &'a dyn Policy,
    pub(crate) actor: &'a Actor,
}

pub(crate) fn broadcast_projection_deltas(
    ctx: ProjectionContext<'_>,
    sessions: &[String],
    cache: &mut whcode_app::projection::ProjectionCache,
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    for session in sessions
        .iter()
        .take(whcode_app::projection::MAX_PROJECTION_SESSIONS)
    {
        let snapshot = match whcode_app::projection::projection_snapshot_with_epoch(
            ctx.conn,
            ctx.policy,
            ctx.actor,
            session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
            whcode_app::projection::process_epoch(),
        ) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                eprintln!("投影重算失败（{session}）：{err}");
                continue;
            }
        };
        let Some(delta) = cache.update(snapshot) else {
            continue;
        };
        *progressed = true;
        match state.broadcast_projection_delta(session, &delta) {
            Ok(overflowed) => {
                for slow in overflowed {
                    kill_subscriber(clients, slow);
                }
            }
            Err(err) => eprintln!("投影增量广播失败（{session}）：{err}"),
        }
    }
}

/// 接受就绪连接（非阻塞：一次 accept 尽可能多；超并发上限时显式丢弃——不静默排队
/// 无限连接）。
///
/// 超限的**明文**连接尽力回 503（既有语义）；**TLS** 连接无法在握手前回任何 HTTP
/// 响应，直接关闭（ADR-040 决策 3）。
pub(crate) fn accept_ready(
    listener: &TcpListener,
    clients: &mut Vec<Client>,
    progressed: &mut bool,
    tls: Option<&Arc<ServerConfig>>,
    csp: &str,
) {
    loop {
        match listener.accept() {
            Ok((stream, addr)) => {
                *progressed = true;
                // 单源并发上限：慢连接攻击不得由一个来源占满全部槽位（NFR-215）。
                let peer_full = clients
                    .iter()
                    .filter(|client| client.peer.ip() == addr.ip())
                    .count()
                    >= MAX_CLIENTS_PER_PEER;
                // 非阻塞化失败的连接会卡死唯一循环线程，与超限连接同样丢弃。
                if stream.set_nonblocking(true).is_err()
                    || clients.len() >= MAX_CLIENTS
                    || peer_full
                {
                    if tls.is_none() {
                        let mut rejected = stream;
                        let _value = rejected.write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                        );
                    }
                    continue;
                }
                let io = match tls {
                    Some(config) => match ServerConnection::new(config.clone()) {
                        Ok(session) => ConnIo::tls(stream, session),
                        Err(err) => {
                            eprintln!("入站 TLS 会话创建失败，连接已关闭：{err}");
                            continue;
                        }
                    },
                    None => ConnIo::plain(stream),
                };
                clients.push(Client {
                    io,
                    phase: Phase::Reading {
                        buf: Vec::with_capacity(4096),
                        header_end: None,
                        content_length: 0,
                    },
                    last_active: Instant::now(),
                    accepted_at: Instant::now(),
                    peer: addr,
                    dead: false,
                    csp: csp.to_string(),
                });
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                eprintln!("接受连接失败：{err}");
                return;
            }
        }
    }
}
