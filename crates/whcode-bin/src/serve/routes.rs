//! 请求路由分发、LLM 运行拦截与转向（006 SA-002 从 `serve.rs` 按面拆出）。

use super::panels::*;
use super::serve_security::*;
use super::state::*;
use super::ws_frames::*;
use super::*;

/// 路由一个请求：静态资产（GET，路由前剥离查询串）→ `/api/*`（handle_request，
/// ADR-022 Origin 语义）。
///
/// 写请求的 `commandId` 幂等（T439／FR-810）在此收口：命中台账直接回放原响应，
/// 未命中则路由，成功后记账；失败不记账（允许同 ID 重试）。非 JSON 体与无
/// `commandId` 的请求保持原语义。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文（连接、turn 连接、原始请求、主体、安全、工作区、在途计数、附件）；收敛为结构体属独立重构，且与 respond_dispatch 同形"
)]
pub(crate) fn respond(
    conn: &mut Connection,
    turn_conn: &Arc<Mutex<Connection>>,
    raw: &[u8],
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
) -> Reply {
    let request = match api::parse_request(raw) {
        Ok(request) => request,
        Err(_) => return Reply::plain(HttpResponse::text(400, "bad request")),
    };
    // Host 头先行（DNS rebinding 防线，2026-12-20 安全审计）：rebinding 后的请求
    // 对浏览器是同源、不带 Origin，只有攻击者域名的 Host 能识别；静态资源同样校验。
    if let Err(error) = security::check_host(&security.hosts, request.header("host")) {
        return Reply::plain(api::error_response(&error));
    }
    let command_id = if request.method == Method::Post {
        match api::request_command_id(&request.body) {
            Ok(value) => value,
            Err(error) => return Reply::plain(api::error_response(&error)),
        }
    } else {
        None
    };
    // 台账是跨客户端共享的：命中回放前必须先过认证与 Origin，否则未认证方可凭
    // 已知 `commandId` 读到他人响应（2026-12-20 安全审计）。
    if command_id.is_some()
        && let Err(error) = check_request_guards(security, &request)
    {
        return Reply::plain(api::error_response(&error));
    }
    if let Some(command_id) = command_id.as_deref() {
        let ledger = security
            .dedup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = ledger.get(command_id) {
            return Reply::plain(cached.clone());
        }
    }
    let reply = respond_dispatch(
        conn,
        turn_conn,
        &request,
        actor,
        security,
        workspace_root,
        active_turns,
        attachments,
    );
    // turn 工作线程路径的 `response` 字段未使用（完成信封由 worker 产出），
    // 不得把它记进台账——否则同 ID 重放会拿到空 200 而不是原始结果。
    if let Some(command_id) = command_id.as_deref()
        && reply.turn_pending.is_none()
        && (200..300).contains(&reply.response.status)
    {
        security
            .dedup
            .lock_or_recover()
            .record(command_id, reply.response.clone());
    }
    reply
}

/// 路由实现（不含幂等台账；`respond` 已解析请求）。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文；收敛为结构体属独立重构，且与 respond 同形"
)]
pub(crate) fn respond_dispatch(
    conn: &mut Connection,
    turn_conn: &Arc<Mutex<Connection>>,
    request: &api::HttpRequest,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
) -> Reply {
    // 审批面（T257／FR-745）：认证与 Origin 先行，随后直接应答（不触库）。
    let route_path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if route_path == "/api/approvals/pending" || route_path == "/api/approvals/decide" {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_route(request, security) {
            return reply;
        }
    }
    // 审批规则设置面（T259／FR-751）：触库路由，turn 期间由 busy 兜底 503。
    if route_path.starts_with("/api/approvals/rules") {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_rules_route(conn, actor, request) {
            return reply;
        }
    }
    // B4 高级面板（T258／T259、FR-749／FR-750）：只读、触库路由，turn 期间 503。
    if matches!(route_path, "/api/skills" | "/api/mcp" | "/api/subagents") {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = panels_route(conn, actor, workspace_root, request) {
            return reply;
        }
    }
    // 中途投喂（z.A.002／FR-808，ADR-100）：turn 运行期间前端把新输入投喂进该会话队列。
    // 认证与 Origin 先行（与 turn 同口径）；不触库，取会话活跃 turn 的队列并 send。
    // 队列满／空文本→背压拒绝；该会话无活跃 turn→拒绝（不把它当新 turn 的起点）。
    if request.method == Method::Post && route_path == "/api/chat/steer" {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        return steer_route(security, request);
    }
    // 认证与 Origin 必须先于 turn 拦截（P0 安全修复，ADR-023）：拦截分支会写库并消耗
    // LLM 凭据，而 `api::handle_request_with_llm` 的守卫在其路由内部——不前置就存在
    // “启用认证仍能触发 turn”的绕过。判据与 api 路由同源、错误信封同一（不自造文案），
    // 不放宽任何默认值（docs/guides/web-deployment-security.md §4.1 口径）。
    let is_llm_run =
        request.method == Method::Post && request.path.split('?').next() == Some("/api/llm/run");
    if is_llm_run && let Err(error) = check_request_guards(security, request) {
        return Reply::plain(api::error_response(&error));
    }
    // turn 工作线程拦截（ADR-058）：LLM 已接线时把 turn 移出循环线程执行——
    // 解析/校验失败与未接线照旧走 api 路由（同一错误信封，不重复实现）；
    // 并发上限满 → 显式 503（不排队、不 burst）。
    if is_llm_run && security.llm.registry.is_some() {
        match turn_intercept(
            turn_conn,
            actor,
            security,
            workspace_root,
            request,
            active_turns,
            attachments,
            &security.steer,
        ) {
            TurnIntercept::Pending(reply) => return reply,
            TurnIntercept::Busy(response) => return Reply::plain(response),
            TurnIntercept::Command(reply) => return reply,
            TurnIntercept::Passthrough => {}
        }
    }
    if request.method == Method::Get {
        // 首页可带查询串（`/?session=S-DEMO-1`）：静态路由只看路径部分。
        let path = request
            .path
            .split('?')
            .next()
            .unwrap_or(request.path.as_str());
        // 首页服务端直出：注入只读会话快照（无 JS 时 `<noscript>` 可见，FR-618）。
        // 启用认证时不注入数据：业务数据只经认证后的 `/api/*`（ADR-022）。
        if path == "/" || path == "/index.html" {
            return Reply::plain(index_response(conn, actor, security));
        }
        // 设置页服务端直出（T190）：先于 `static_asset` 处理，把只读状态摘要注入
        // `<noscript>`（无 JS 时可见，FR-618／Check 286）。
        if path == "/settings/certs" {
            return Reply::plain(settings_response(security));
        }
        // 对话页服务端直出（T251/FR-742）：历史尾部注入（认证启用时不注入数据）。
        if path == "/chat" {
            return Reply::plain(chat_response(conn, actor, security, request.path.as_str()));
        }
        if let Some((content_type, body)) = assets::static_asset(path) {
            return Reply::plain(HttpResponse {
                status: 200,
                headers: vec![("content-type".to_string(), content_type.to_string())],
                body: body.to_vec(),
            });
        }
    }
    let is_ws = request.path == "/ws";
    let origins: Vec<&str> = security.origins.iter().map(String::as_str).collect();
    // 三档能力等级（FR-702、Check 101）：只注入声明，不在请求路径启动子进程。
    let runtime_inventory = serde_json::to_value(crate::runtimes::inventory(false))
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()));
    // 证书设置面（T190）：装配根持有路径与探针，Web 层只经 trait 使用（ADR-031 边界）。
    let cert_context = security.certs.as_ref().map(|certs| api::CertApiContext {
        paths: &certs.paths,
        probe: &certs.probe,
        restart_required: &certs.restart_required,
        listen: certs
            .listen
            .map(|addr| (addr.ip().to_string(), addr.port())),
    });
    // FR-625 语言链由装配根在启动时解析（`ServeSecurity::default_locale`）；
    // Web 的 `?locale=` 与 Accept-Language 在该默认值之上显式覆盖。
    // LLM 调用上下文（T167）：剖面注册表在启动时解析；请求路径不读取环境变量。
    let llm_context = security.llm.context();
    // 附件暂存（T463）：`None` = 通道未接线（测试与无附件场景），上传与带附件的 run 显式拒绝。
    let mut stash =
        attachments.map(|stash| stash.lock().unwrap_or_else(|poison| poison.into_inner()));
    let response = api::handle_request_with_llm(
        conn,
        security.auth_enabled,
        security.token.as_deref(),
        &origins,
        request,
        actor,
        Some(&runtime_inventory),
        &security.default_locale,
        cert_context.as_ref(),
        Some(&llm_context),
        workspace_root,
        stash.as_deref_mut(),
    );
    Reply {
        ws_upgrade: is_ws && response.status == 101,
        response,
        turn_pending: None,
    }
}

/// 对话页服务端直出（T251/FR-742）：历史尾部注入 `<main>` 标记位置（HTML 转义、
/// 无 JS 可读）；认证启用时不注入数据（与首页同口径，ADR-022）。会话缺省取
/// 首个会话（与会话视图选中语义一致）；无会话则空态。发送经 chat.js 渐进增强。
pub(crate) fn chat_response(
    conn: &Connection,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    path_with_query: &str,
) -> HttpResponse {
    if security.auth_enabled {
        return HttpResponse {
            status: 200,
            headers: vec![(
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            )],
            body: assets::render_chat_auth_required(&security.default_theme).into_bytes(),
        };
    }
    let query = path_with_query.split('?').nth(1).unwrap_or("");
    let requested = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("session="))
        .unwrap_or("");
    let session = if requested.is_empty() {
        whcode_app::session::list_sessions(conn, &DefaultPolicy, actor, false, 1)
            .ok()
            .and_then(|rows| rows.into_iter().next())
            .map(|row| row.id)
            .unwrap_or_default()
    } else {
        requested.to_string()
    };
    let history_html = if session.is_empty() {
        "<p>暂无会话：请先在会话页创建（<a href=\"/\">返回</a>）。</p>".to_string()
    } else {
        match whcode_app::llm::conversation_tail(
            conn,
            &DefaultPolicy,
            actor,
            &session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
        ) {
            Ok(entries) => {
                let mut html = format!(
                    "<p><strong>会话 {}</strong>（最近 {} 条，历史读取有界）</p>",
                    assets::escape_html(&session),
                    entries.len()
                );
                for entry in &entries {
                    html.push_str(&format!(
                        "<p data-role=\"entry\"><strong>[{}]</strong> {}</p>",
                        assets::escape_html(&entry.role),
                        assets::escape_html(&entry.content),
                    ));
                }
                html
            }
            Err(err) => format!(
                "<p>历史读取失败：{}（错误可见，不静默为空）</p>",
                assets::escape_html(&err.to_string())
            ),
        }
    };
    HttpResponse {
        status: 200,
        headers: vec![(
            "content-type".to_string(),
            "text/html; charset=utf-8".to_string(),
        )],
        body: assets::with_direction(
            assets::render_chat(&history_html, &security.default_theme),
            &security.default_locale,
        )
        .into_bytes(),
    }
}

/// 首页首屏只读快照的会话上限（HTML 直出需守住 DOM 预算，比 TUI/GUI 的 200 更小）。
pub(crate) const INITIAL_SESSION_LIMIT: usize = 50;

/// turn 工作线程拦截结果（ADR-058）：`Pending`＝已 spawn（连接转 TurnPending）；
/// `Busy`＝并发上限满（显式 503，不排队不 burst）；`Passthrough`＝解析失败或
/// spawn 失败，交回 api 路由（同步 burst 语义，行为正确仅无直播）。
pub(crate) enum TurnIntercept {
    Pending(Reply),
    Busy(HttpResponse),
    /// 非文本提交意图（z.A.001／FR-810）：Goal 命令面、压缩、副会话——不启动 turn。
    Command(Reply),
    Passthrough,
}

/// 并发上限：同时活跃 turn 工作线程（ADR-058 §2.2；超限显式拒绝不排队）。
pub(crate) const MAX_ACTIVE_TURNS: usize = 2;
/// serve 并发 turn 槽上限环境变量（z.F.028／FR-826）：启动时解析一次，钳制 1..=8。
pub(crate) const MAX_ACTIVE_TURNS_ENV: &str = "WHCODE_SERVE_MAX_ACTIVE_TURNS";

/// 解析 serve 并发上限：缺省／空／非法回落默认 [`MAX_ACTIVE_TURNS`]；钳制 `1..=8`。
#[must_use]
pub(crate) fn max_active_turns_from(raw: Option<&str>) -> usize {
    match raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::parse::<usize>)
    {
        Some(Ok(value)) => value.clamp(1, 8),
        _ => MAX_ACTIVE_TURNS,
    }
}

/// 运行期并发上限（进程内首读环境一次；Web serve 槽位判定与测试共用）。
#[must_use]
pub(crate) fn max_active_turns() -> usize {
    static VALUE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *VALUE
        .get_or_init(|| max_active_turns_from(std::env::var(MAX_ACTIVE_TURNS_ENV).ok().as_deref()))
}
/// 每 tick 排水的增量帧上限（＝出站队列容量：整批入队不溢出，Check 199 口径）。
pub(crate) const TURN_DELTA_DRAIN_PER_TICK: usize = 64;
/// 增量回传通道容量（有损：满即丢并计数，见 `TurnPendingReply::dropped`）。
pub(crate) const TURN_PROGRESS_CAPACITY: usize = 64;

/// turn 工作线程拦截（ADR-058 §2.2）：解析并构造 turn 请求 → 原子占用槽位 →
/// spawn 工作线程（增量经有损通道回传、完成经 mpsc 保证送达）；解析失败 →
/// Passthrough（api 路由给出同一错误信封）；槽位已满 → 503 `backpressure`（不排队）；
/// 中途投喂端点（z.A.002／FR-808，ADR-100）：把前端在 turn 运行中提交的文本投喂进该
/// 会话的活跃 turn 队列。语义：空文本／队列已满→背压拒绝（不阻塞、不丢已有）；
/// 该会话无活跃 turn→拒绝（不是把投喂当新 turn 的起点）。错误信封与 api 路由同源。
pub(crate) fn steer_route(security: &ServeSecurity, request: &api::HttpRequest) -> Reply {
    let empty_error = WhError::invalid_state("投喂请求体非法");
    let Ok(body) = api::json_body(request) else {
        return Reply::plain(api::error_response(&empty_error));
    };
    let Some(session) = body
        .get("session")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return Reply::plain(api::error_response(&WhError::invalid_state(
            "投喂请求缺少会话标识",
        )));
    };
    let text = body
        .get("text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let Some(handle) = security.steer.handle(session) else {
        return Reply::plain(api::error_response(&WhError::invalid_state(
            "该会话没有进行中的 turn",
        )));
    };
    match handle.send(text) {
        Ok(()) => Reply::plain(HttpResponse {
            status: 200,
            headers: vec![("content-type".to_string(), "application/json".to_string())],
            body: br#"{"ok":true}"#.to_vec(),
        }),
        Err(error) => Reply::plain(api::error_response(&error)),
    }
}

/// 意图分派（z.A.001／FR-810）：非文本提交意图不启动 turn，按 4.2.0 同源
/// 原语执行——Goal 命令面（设目标／恢复目标）、手动压缩、选区副会话，逐意图返回
/// 结构化 JSON，不占用 turn 槽位、不把命令文本当提示词运行。
pub(crate) fn serve_intent_dispatch(
    turn_conn: &Arc<Mutex<Connection>>,
    actor: &whcode_app::Actor,
    llm: &whcode_app::llm::LlmContext<'_>,
    session: String,
    prompt: String,
    provider: String,
    intent: whcode_app::intent::ReplacementInputKind,
) -> Reply {
    use whcode_app::intent::ReplacementInputKind;
    let outcome: Result<serde_json::Value, WhError> = (|| {
        let mut guard = turn_conn
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let policy = whcode_app::DefaultPolicy;
        let goal_json = |view: &whcode_app::GoalView| {
            serde_json::json!({
                "intent": intent.as_str(),
                "goal": api::goal_payload(view),
            })
        };
        match intent {
            ReplacementInputKind::SendGoalCommand => {
                match whcode_app::parse_goal_command(&prompt) {
                    whcode_app::ParsedGoal::Set { text, verify, .. } => {
                        let view = whcode_app::set_goal_with_verify(
                            &guard,
                            &policy,
                            actor,
                            &session,
                            &text,
                            verify.as_deref(),
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::NotGoal => {
                        // bare objective：编辑 Goal 消息时以纯文本替换目标（4.2.0 兼容口径；
                        // 普通发送的纯文本不会进入意图分派）。
                        let text = prompt.trim();
                        if text.is_empty() {
                            return Err(WhError::invalid_state("目标不能为空"));
                        }
                        let view = whcode_app::set_goal_with_verify(
                            &guard, &policy, actor, &session, text, None,
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::SetVerify { command } => {
                        let view = whcode_app::set_verify_command(
                            &guard, &policy, actor, &session, &command,
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::Resume => {
                        let view = whcode_app::resume_goal(&guard, &policy, actor, &session)?;
                        Ok(goal_json(&view))
                    }
                    other => Err(WhError::invalid_state(format!(
                        "替换意图为 Goal 命令，但内容不是合法 Goal 操作（{other:?}）"
                    ))),
                }
            }
            ReplacementInputKind::ResumeGoal => {
                let view = whcode_app::resume_goal(&guard, &policy, actor, &session)?;
                Ok(goal_json(&view))
            }
            ReplacementInputKind::Compact => {
                let outcome = whcode_app::compaction::compact_now(
                    &mut guard,
                    &whcode_app::DefaultPolicy,
                    actor,
                    llm,
                    &session,
                    &provider,
                    None,
                    whcode_domain::time::now_ms(),
                )?;
                Ok(serde_json::json!({
                    "intent": intent.as_str(),
                    "request_id": outcome.request_id,
                    "applied": outcome.applied,
                    "summary": outcome.summary,
                    "folded": outcome.folded,
                    "provider": outcome.provider,
                    "model": outcome.model,
                }))
            }
            ReplacementInputKind::CreateSelectionSideSession => {
                let objective = match whcode_app::intent::parse_visible_slash_command(&prompt) {
                    Some(whcode_app::intent::VisibleSlashCommand::SideSession { objective }) => {
                        objective
                    }
                    _ => prompt.trim().to_string(),
                };
                let child = whcode_app::session::new_side_session(
                    &mut guard,
                    &whcode_app::DefaultPolicy,
                    actor,
                    &session,
                    &objective,
                    whcode_domain::time::now_ms(),
                )?;
                Ok(serde_json::json!({
                    "intent": intent.as_str(),
                    "session_id": child.id,
                    "parent_session_id": session,
                }))
            }
            ReplacementInputKind::SendText => {
                Err(WhError::invalid_state("内部错误：文本意图不应进入意图分派"))
            }
        }
    })();
    match outcome {
        Ok(payload) => Reply::plain(HttpResponse::json(200, &payload)),
        Err(error) => Reply::plain(api::error_response(&error)),
    }
}

/// spawn 失败 → 释放槽位并 Passthrough（极端场景回退同步，语义不丢）。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文（连接、身份、安全、工作区、请求、槽位、附件、投喂队列）；收敛为结构体属独立重构，与 respond 同形"
)]
pub(crate) fn turn_intercept(
    turn_conn: &Arc<Mutex<Connection>>,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    request: &api::HttpRequest,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
    steer: &whcode_app::steer::SharedSteerRegistry,
) -> TurnIntercept {
    let Ok(body) = api::json_body(request) else {
        return TurnIntercept::Passthrough;
    };
    let Ok(attachment_ids) = api::attachment_ids_from_body(&body) else {
        return TurnIntercept::Passthrough;
    };
    // 单一构造器（ADR-058 §2.7）：与 `api` 同步路由共用同一份字段映射，避免两份漂移。
    // 附件 ID 在锁内解析为内联字节（T463／ADR-128），turn 构造完成后释放锁。
    let mut turn_request = {
        let guard =
            attachments.map(|stash| stash.lock().unwrap_or_else(|poison| poison.into_inner()));
        match api::turn_request_from_body(&body, workspace_root, guard.as_deref()) {
            Ok(turn_request) => turn_request,
            Err(_) => return TurnIntercept::Passthrough,
        }
    };
    // z.A.001／FR-810：提交意图分派。编辑重发已解析出替换类型；普通发送按同一
    // 解析器判定（`/goal`、`/compact`、`/side`、`/btw`）。非文本意图不启动 turn。
    let intent = match turn_request.replacement_kind {
        Some(kind) => kind,
        None => match whcode_app::intent::resolve_submission_kind(&turn_request.prompt) {
            Ok(kind) => kind,
            Err(error) => {
                return TurnIntercept::Command(Reply::plain(api::error_response(&error)));
            }
        },
    };
    if intent != whcode_app::intent::ReplacementInputKind::SendText {
        return TurnIntercept::Command(serve_intent_dispatch(
            turn_conn,
            actor,
            &security.llm.context(),
            turn_request.session_id.clone(),
            turn_request.prompt.clone(),
            turn_request.provider.clone(),
            intent,
        ));
    }
    // 判定与递增必须不可分割（评审 M3）：先读计数再 spawn 会让同 tick 的多个请求
    // 共用陈旧值，真实上界退化为 MAX_CLIENTS。
    let acquired = active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < max_active_turns()).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return TurnIntercept::Busy(busy_response());
    }
    let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel(TURN_PROGRESS_CAPACITY);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let dropped = Arc::new(AtomicU64::new(0));
    let worker_dropped = Arc::clone(&dropped);
    let slot = Arc::clone(active_turns);
    let conn = Arc::clone(turn_conn);
    let llm = Arc::clone(&security.llm);
    let approvals = Arc::clone(&security.approvals);
    let actor = actor.clone();
    let session = turn_request.session_id.clone();
    let request_id = turn_request.request_id.clone();
    let stash = attachments.cloned();
    let stash_session = session.clone();
    // z.A.002／FR-808（ADR-100）：turn 派发时登记投喂队列并注入 turn；前端在生成中
    // 再次提交时经 `POST /api/chat/steer` 取同一队列投喂。队列随 worker 退出清理
    // （`SteerGuard`，含 panic），不跨 turn 保留。注册在占槽之后、spawn 之前。
    let steer_for_worker = Arc::clone(steer);
    turn_request.steer = Some(steer.register(session.clone()));
    let steer_session = session.clone();
    let worker = std::thread::Builder::new()
        .name("turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：`Drop` 保证计数不泄漏（评审 M3）。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(slot);
            // 投喂队列随 worker 退出清理（含 panic）：turn 结束后队列作废，
            // 前端再投喂会拿到“无活跃 turn”而不是塞进已结束 turn。
            struct SteerGuard {
                steer: whcode_app::steer::SharedSteerRegistry,
                session: String,
            }
            impl Drop for SteerGuard {
                fn drop(&mut self) {
                    self.steer.clear(&self.session);
                }
            }
            let _steer_guard = SteerGuard {
                steer: steer_for_worker,
                session: steer_session,
            };
            let llm = llm.context();
            let mut connection = conn.lock_or_recover();
            // 审批闸门（T257／FR-745）：审计与“记住规则”直接写 turn 自身的连接
            // （DuckDB 连接不可跨线程共享）；应答表由循环线程投递。
            let mut gate = whcode_app::approval::ApprovalGate::for_store(
                actor.id.clone(),
                approvals.policy.clone(),
                Some(&approvals.answers),
                approvals.wait_ms,
            )
            // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
            .with_yolo(
                whcode_app::permission_mode_is_yolo(&connection, &turn_request.session_id)
                    .unwrap_or(false),
            );
            let outcome = whcode_app::turn::run_turn_with_approval(
                &mut connection,
                &DefaultPolicy,
                &actor,
                &llm,
                &turn_request,
                Some(&|count: u64, delta: &str| {
                    // 有损通道（ADR-058 §2.5）：满即丢，绝不在工作线程里阻塞——
                    // 阻塞会拉长持锁窗口、拖住其他客户端（评审 M5）。丢帧数由服务
                    // 循环以 `llm.loss` 帧公开，不静默。
                    if progress_tx.try_send((count, delta.to_string())).is_err() {
                        worker_dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }),
                // Web 的工具卡由 `/ws` 事件帧驱动（事件表是同一事实源），
                // 不经观察回调（T257 口径）。
                None,
                &mut gate,
                serve_now_ms(),
            );
            // 附件一次性消费（T463／ADR-128）：turn 结束后从暂存移除（成功或失败都
            // 移除——重试需重新上传，避免暂存长期驻留；文档登记该语义）。
            if let Some(stash) = &stash
                && let Ok(mut stash) = stash.lock()
            {
                stash.remove(&stash_session, &attachment_ids);
            }
            {
                let _value = done_tx.send(outcome);
            }
        });
    let Ok(worker) = worker else {
        active_turns.fetch_sub(1, Ordering::AcqRel);
        return TurnIntercept::Passthrough;
    };
    TurnIntercept::Pending(Reply {
        response: HttpResponse::text(200, ""),
        ws_upgrade: false,
        turn_pending: Some(TurnPendingReply {
            session,
            request_id,
            progress: progress_rx,
            done: done_rx,
            worker: Some(worker),
            dropped,
        }),
    })
}
