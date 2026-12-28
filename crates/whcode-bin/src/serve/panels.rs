//! 审批、面板、静态与设置路由以及响应渲染（006 SA-002 从 `serve.rs` 按面拆出）。

use super::inbound_tls::*;
use super::routes::*;
use super::serve_security::*;
use super::state::*;
use super::ws_frames::*;
use super::*;

/// 审批面路由（T257／FR-745）：不触库，turn 期间仍可达（与 `/api/llm/cancel` 同口径）。
///
/// 调用方必须先做认证与 Origin 校验（本函数只处理已授权的请求）。
pub(crate) fn approval_route(
    request: &api::HttpRequest,
    security: &ServeSecurity,
) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if request.method == Method::Get && path == "/api/approvals/pending" {
        let requests: Vec<serde_json::Value> = security
            .approvals
            .answers
            .pending()
            .into_iter()
            .map(|request| {
                serde_json::json!({
                    "id": request.id,
                    "exec_id": request.exec_id,
                    "tool": request.tool,
                    "rule": request.rule.as_str(),
                    "display_reason": request.display_reason,
                    "created_at_ms": request.created_at_ms,
                })
            })
            .collect();
        return Some(Reply::plain(HttpResponse::json(
            200,
            &serde_json::json!({ "requests": requests }),
        )));
    }
    if request.method == Method::Post && path == "/api/approvals/decide" {
        let result = (|| -> Result<serde_json::Value, WhError> {
            let body = api::json_body(request)?;
            let request_id = api::body_str(&body, "request_id")?;
            let raw = api::body_str(&body, "answer")?;
            let answer = whcode_domain::approval::ApprovalAnswer::parse(raw)
                .ok_or_else(|| WhError::parse_error("未知的审批答案（四态之外的值一律拒绝）"))?;
            security.approvals.answers.decide(request_id, answer)?;
            Ok(serde_json::json!({ "status": "ok" }))
        })();
        return Some(match result {
            Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
            Err(error) => Reply::plain(api::error_response(&error)),
        });
    }
    None
}

/// 审批规则的设置面（T259／FR-751）：列出、写入、撤销本地规则。
///
/// 与审批面不同，这里**触库**：turn 运行期间由 `busy_or_static` 统一 503（设置页
/// 不在 turn 内使用，用户看到忙即可重试）。写入与撤销都走应用门面，因而带能力检查
/// 与 `permission_change` 审计（审计失败阻断变更）。
pub(crate) fn approval_rules_route(
    conn: &mut Connection,
    actor: &whcode_app::Actor,
    request: &api::HttpRequest,
) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    match (request.method, path) {
        (Method::Get, "/api/approvals/rules") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let rows = whcode_app::approval_rules::list_rules(conn, &DefaultPolicy, actor)?;
                let rules: Vec<serde_json::Value> = rows
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "tool": row.tool,
                            "rule": row.rule.as_str(),
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "rules": rules }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Post, "/api/approvals/rules") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = api::json_body(request)?;
                let tool = api::body_str(&body, "tool")?;
                let raw = api::body_str(&body, "rule")?;
                let rule = whcode_domain::approval::ApprovalRule::parse(raw)
                    .ok_or_else(|| WhError::parse_error("未知的审批规则（只接受 allow／deny）"))?;
                if rule == whcode_domain::approval::ApprovalRule::Ask {
                    // `ask` 不是可持久化的规则：它是“配置默认值”的一种，写进本地规则表
                    // 会让撤销语义含混（撤销后回到什么值？）。
                    return Err(WhError::parse_error(
                        "本地规则只存 allow／deny；ask 由配置段的默认值表达",
                    ));
                }
                whcode_app::approval_rules::remember_rule(
                    conn,
                    &DefaultPolicy,
                    actor,
                    tool,
                    rule,
                    now_unix_ms(),
                )?;
                Ok(serde_json::json!({
                    "status": "ok",
                    "tool": tool.trim(),
                    "rule": rule.as_str(),
                }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Post, "/api/approvals/rules/revoke") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = api::json_body(request)?;
                let tool = api::body_str(&body, "tool")?;
                let removed = whcode_app::approval_rules::revoke_rule(
                    conn,
                    &DefaultPolicy,
                    actor,
                    tool,
                    now_unix_ms(),
                )?;
                Ok(serde_json::json!({ "status": "ok", "removed": removed }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        _ => None,
    }
}

/// B4 高级面板只读路由（T258／T259、FR-749／FR-750）：
/// `/api/skills`、`/api/mcp`、`/api/subagents`。
///
/// 三者都在准备阶段读文件或读事件，**不 spawn 进程、不联网**；turn 期间由
/// `busy_or_static` 统一 503（与设置页其他触库路由同口径）。会话缺省取“最近创建”
/// 的会话，响应里回显实际使用的 `session`，避免调用方猜测。
pub(crate) fn panels_route(
    conn: &mut Connection,
    actor: &whcode_app::Actor,
    workspace_root: Option<&Path>,
    request: &api::HttpRequest,
) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    let session = || -> Result<Option<String>, WhError> {
        if let Some(explicit) = query_value(&request.path, "session") {
            let trimmed = explicit.trim();
            if trimmed.is_empty() {
                return Err(WhError::invalid_state("session 参数不得为空"));
            }
            return Ok(Some(trimmed.to_string()));
        }
        let rows = whcode_app::list_sessions(conn, &DefaultPolicy, actor, true, 1)?;
        Ok(rows.into_iter().next().map(|row| row.id))
    };
    match (request.method, path) {
        (Method::Get, "/api/skills") => {
            let panel = whcode_app::panels::skills_panel(workspace_root);
            let skills: Vec<serde_json::Value> = panel
                .skills
                .into_iter()
                .map(|row| {
                    serde_json::json!({
                        "name": row.name,
                        "description": row.description,
                        "path": row.path,
                        "issues": row.issues,
                    })
                })
                .collect();
            let value = serde_json::json!({
                "skills": skills,
                "warnings": panel.warnings,
            });
            Some(Reply::plain(HttpResponse::json(200, &value)))
        }
        (Method::Get, "/api/mcp") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let session = session()?;
                let panel =
                    whcode_app::panels::mcp_panel(workspace_root, conn, session.as_deref())?;
                let servers: Vec<serde_json::Value> = panel
                    .servers
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "name": row.name,
                            "transport": row.transport,
                            "enabled": row.enabled,
                            "timeout_ms": row.timeout_ms,
                            "max_output_bytes": row.max_output_bytes,
                            "status": row.status.as_str(),
                            "tools": row.tools,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({
                    "configured": panel.configured,
                    "session": session,
                    "servers": servers,
                    "error": panel.error,
                }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Get, "/api/subagents") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let session = session()?;
                let runs = whcode_app::panels::subagent_runs(conn, session.as_deref())?;
                let runs: Vec<serde_json::Value> = runs
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "exec_id": row.exec_id,
                            "state": row.state.as_str(),
                            "output_summary": row.output_summary,
                            "termination": row.termination,
                            "iterations": row.iterations,
                            "duration_ms": row.duration_ms,
                            "error_code": row.error_code,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "session": session, "runs": runs }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        _ => None,
    }
}

/// 查询串单值（`?session=...`；同名取首个，与 Web 层既有口径一致）。
pub(crate) fn query_value(path: &str, name: &str) -> Option<String> {
    let (_, query) = path.split_once('?')?;
    query.split('&').find_map(|pair| {
        let (key, value) = pair
            .split_once('=')
            .map_or((pair, ""), |(key, value)| (key, value));
        (key == name).then(|| value.to_string())
    })
}

/// turn 工作线程持锁时的降级响应（ADR-058 §2.3 确定性清单）：静态资产照常
/// （不触库）；`/ws` 握手与 `/api/llm/cancel` 仍可达——两者不触库，且取消必须在
/// turn 期间可用（FR-723）；其余请求 503 `backpressure`＋`Retry-After`，
/// 不静默阻塞唯一循环线程，也不伪造成功。
pub(crate) fn busy_or_static(
    raw: &[u8],
    security: &ServeSecurity,
    actor: &whcode_app::Actor,
) -> Reply {
    let Ok(request) = api::parse_request(raw) else {
        return Reply::plain(HttpResponse::text(400, "bad request"));
    };
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    // 审批面不触库：turn 期间必须可达，否则“需要人确认”会与“忙时不可达”互相死锁。
    if path == "/api/approvals/pending" || path == "/api/approvals/decide" {
        if let Err(error) = check_request_guards(security, &request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_route(&request, security) {
            return reply;
        }
    }
    if request.method == Method::Get {
        if let Some((content_type, body)) = assets::static_asset(path) {
            return Reply::plain(HttpResponse {
                status: 200,
                headers: vec![("content-type".to_string(), content_type.to_string())],
                body: body.to_vec(),
            });
        }
        if path == "/ws" {
            if let Err(error) = check_request_guards(security, &request) {
                return Reply::plain(api::error_response(&error));
            }
            let Some(key) = request.header("sec-websocket-key") else {
                return Reply::plain(api::error_response(&WhError::invalid_state(
                    "WebSocket 升级缺 Sec-WebSocket-Key（RFC 6455）",
                )));
            };
            return Reply {
                response: HttpResponse::websocket_upgrade(&whcode_web::ws::accept_key(key)),
                ws_upgrade: true,
                turn_pending: None,
            };
        }
    }
    if request.method == Method::Post && path == "/api/llm/cancel" {
        if let Err(error) = check_request_guards(security, &request) {
            return Reply::plain(api::error_response(&error));
        }
        let context = security.llm.context();
        let result = (|| -> Result<serde_json::Value, WhError> {
            let body = api::json_body(&request)?;
            let request_id = api::body_str(&body, "request_id")?;
            let outcome = whcode_app::llm::cancel(&DefaultPolicy, actor, &context, request_id)?;
            serde_json::to_value(&outcome)
                .map_err(|err| WhError::internal(format!("取消结果序列化失败：{err}")))
        })();
        return match result {
            Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
            Err(error) => Reply::plain(api::error_response(&error)),
        };
    }
    Reply::plain(busy_response())
}

/// 循环线程用的毫秒时间源（与 `api::now_ms` 同口径；工作线程内使用，非墙钟持久化）。
pub(crate) fn serve_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 服务端直出首页（FR-618）：把会话快照渲染进 `<noscript>`。
///
/// 查询失败必须渲染成可见错误——不得用“空列表”冒充“没有会话”（信号链完备原则）。
/// 启用认证时**不注入任何业务数据**（ADR-022）：首页是浏览器导航，无法携带 Bearer 头，
/// 直出快照会绕过认证边界。
pub(crate) fn index_response(
    conn: &Connection,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
) -> HttpResponse {
    let body = if security.auth_enabled {
        assets::with_direction(
            assets::render_index_auth_required(&security.default_theme),
            &security.default_locale,
        )
    } else {
        let listing = whcode_app::session::list_sessions(
            conn,
            &DefaultPolicy,
            actor,
            false,
            // 多取一条：用来区分“恰好 50 条”与“被截断”，不得让读者误判总量。
            INITIAL_SESSION_LIMIT + 1,
        );
        let (sessions, truncated, error) = match listing {
            Ok(mut rows) => {
                let truncated = rows.len() > INITIAL_SESSION_LIMIT;
                if truncated {
                    rows.truncate(INITIAL_SESSION_LIMIT);
                }
                (
                    rows.into_iter()
                        .map(|row| assets::InitialSession {
                            id: row.id,
                            title: row.title,
                            status: row.status,
                        })
                        .collect::<Vec<_>>(),
                    truncated,
                    None,
                )
            }
            Err(err) => (Vec::new(), false, Some(err.message)),
        };
        assets::render_index(
            &sessions,
            truncated,
            error.as_deref(),
            &security.default_theme,
        )
    };
    HttpResponse {
        status: 200,
        headers: vec![
            (
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            ),
            ("cache-control".to_string(), "no-store".to_string()),
        ],
        body: assets::with_direction(body, &security.default_locale).into_bytes(),
    }
}

/// 服务端直出证书设置页（T190/FR-627）：把只读状态摘要注入 `<noscript>`。
///
/// - 未接线（`security.certs = None`）与状态读取失败分别渲染**不同**的可见错误，
///   都不返回 404/500 空页，也不把两者渲染成“没有证书”（信号链完备原则）；
/// - 摘要只含公开信息与文件路径；私钥只进不出，任何响应都不含私钥内容
///   （ADR-040 决策 4）；
/// - 默认主题与首页同机制（`with_default_theme`），语言取装配根解析的 `default_locale`；
/// - 页面与 `/api/*` 一样不缓存（状态随时可能因写操作变化）。
pub(crate) fn settings_response(security: &ServeSecurity) -> HttpResponse {
    // 启用认证时不直出证书库状态（路径／SAN／指纹／剩余天数）：与首页、对话页同口径
    // （ADR-022）；认证后的状态经 /api/certs 提供。
    let html = if security.auth_enabled {
        assets::render_settings_auth_required(&security.default_locale)
    } else {
        match security.certs.as_ref() {
            Some(certs) => match cert::status(&certs.paths, now_unix_ms()) {
                Ok(mut status) => {
                    status.restart_required = certs.restart_required.load(Ordering::Relaxed);
                    assets::render_settings_page(Some(&status), &security.default_locale)
                }
                Err(err) => {
                    assets::render_settings_page_error(&err.message, &security.default_locale)
                }
            },
            None => assets::render_settings_page(None, &security.default_locale),
        }
    };
    HttpResponse {
        status: 200,
        headers: vec![
            (
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            ),
            ("cache-control".to_string(), "no-store".to_string()),
        ],
        body: assets::with_direction(
            assets::with_default_theme(html, &security.default_theme),
            &security.default_locale,
        )
        .into_bytes(),
    }
}

/// 统一安全响应头（纵深防御；L-3）。CSP 按实际监听来源单独生成（见
/// [`security_policy`]），不放在本表里。
///
/// 默认回环监听、Bearer 头认证、无 cookie 已限制了攻击面，但 HTML／JSON 响应仍应防
/// MIME 嗅探、点击劫持与 Referer 泄漏。前端资源全部为同源外部文件（无内联脚本／样式）。
pub(crate) const SECURITY_HEADERS: [(&str, &str); 3] = [
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
];

/// 生成 CSP：`connect-src` 只允许同源与**本进程实际监听来源**的 WebSocket（F-07）。
///
/// 不用 scheme 源 `ws:`／`wss:`——按 CSP3 它会放行任意主机的 WebSocket，与“只允许同源
/// 连接”的声明不符。也不能只写 `'self'`：各浏览器对 `'self'` 是否覆盖 ws 方案并不一致
/// （MDN connect-src 注记、w3c/webappsec-csp#7）。因此按启动时的 Origin 允许集逐个展开
/// `ws://host:port`（TLS 档位为 `wss://host:port`），实际监听地址之外一律不放行。
#[must_use]
pub(crate) fn security_policy(origins: &[String]) -> String {
    let mut connect = vec!["'self'".to_string()];
    for origin in origins {
        if let Some(authority) = origin.strip_prefix("https://") {
            connect.push(format!("wss://{authority}"));
        } else if let Some(authority) = origin.strip_prefix("http://") {
            connect.push(format!("ws://{authority}"));
        }
    }
    connect.sort();
    connect.dedup();
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
         connect-src {}; object-src 'none'; base-uri 'none'; form-action 'self'; \
         frame-ancestors 'none'",
        connect.join(" ")
    )
}

/// 渲染响应字节：状态行 + 头 + 体。101 不带 Content-Length 与 `connection: close`
/// （RFC 7230：升级后连接保持——订阅复用，不再立即关闭）。
pub(crate) fn render_response(response: &HttpResponse, csp: &str) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason(response.status)
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if response.status != 101 {
        // 安全头统一追加；响应已显式设置同名头时不重复（后者优先）。
        for (name, value) in SECURITY_HEADERS {
            if !response
                .headers
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
            {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        if !response
            .headers
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case("content-security-policy"))
        {
            head.push_str(&format!("content-security-policy: {csp}\r\n"));
        }
        head.push_str(&format!("content-length: {}\r\n", response.body.len()));
        head.push_str("connection: close\r\n");
    }
    head.push_str("\r\n");
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(&response.body);
    bytes
}

/// 状态码短语（响应可读性；未知码返回空）。
pub(crate) fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "",
    }
}
