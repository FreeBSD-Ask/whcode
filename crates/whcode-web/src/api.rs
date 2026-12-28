//! # HTTP API 与 WebSocket（T090、FR-603、ADR-004）
//!
//! 复用应用服务命令/快照/事件（分层不变：Web 是前端适配器，**只**经 `whcode-app`
//! 访问状态，禁止触库——ADR-003/005、C-03；本模块的 `&Connection` 由装配根透传）。
//!
//! 路由（M6 口径 + 写命令）：
//! - `GET /api/chat/projection?session=S` → 会话投影（含 `schema_version` 与 `session_id`）；
//!   原 `GET /api/status`（状态快照）与 `GET /api/runtimes`（运行时能力声明）已随 ADR-131
//!   退役 `spec.status`／`view.runtime` 管理面删除，两路由现返 404（文档与门禁同步改口径，
//!   2026-12-26）；
//! - `GET /api/sessions` → 会话列表（FR-101）；
//! - `GET /api/events?session=S&after=N` → 事件增量（FR-202/605）；
//! - `GET /api/tasks?session=S` → 任务总览（FR-103）；
//! - `GET /api/i18n?locale=zh-CN` → 文本层（FR-615）；
//! - `GET /ws` → WebSocket 升级（服务端推送事件文本帧，RFC 6455）；
//! - `POST /api/sessions/new|rename|archive|delete` → 会话写命令（FR-609）；
//! - `POST /api/sessions/share/plan|export` → 会话分享预检与令牌导出（T474／FR-844）；
//! - `POST /api/sessions/read|draft|draft/load` → 组织态写面（T442／FR-813；未读游标与草稿）；
//! - `POST /api/tasks/retry|abort` → 任务写命令（FR-609）；
//! - `POST /api/purge` → 清理预览/执行（FR-204/508/509）。
//!
//! 写命令与 CUI 共用同一应用服务函数与同一 JSON 形状（`whcode_app::views`），
//! 破坏性命令一律**默认预览**（`confirm=false`），显式 `confirm=true` 才执行——
//! 与 CUI 的 `--dry-run`/`--yes` 同语义（FR-604）。
//!
//! 每个请求经 [`crate::security`] 认证 + Origin 检查（§10.2）；请求体有界
//! （`MAX_MESSAGE_BYTES`）。`whcode` 是**原生 Web UI**，不是 TUI 的 PTY 镜像
//! （ADR-004）。
//!
//! 模块拆分（006 SA-002）：本文件保留公开 API 入口、安全门禁与路由面分派；请求体与响应辅助见
//! `body`，证书面见 `cert`，会话分享见 `share`，幂等台账见 `ledger`；各路由面处理函数见
//! `sessions`／`views`／`actions`／`chat`／`llm_face`，单元测试见 `tests`。公开路径
//! `whcode_web::api::*` 与路由行为不变。

use std::path::{Component, Path, PathBuf};

use duckdb::Connection;
use whcode_app::surface::{FrontendId, Support};
use whcode_app::{Actor, Capability, DefaultPolicy, Policy, require};
use whcode_domain::{InputClientId, WhError};

use crate::security;
use crate::ws;

pub use crate::http::{HttpRequest, HttpResponse, Method, error_response, parse_request};

mod actions;
mod body;
mod cert;
mod chat;
mod ledger;
mod llm_face;
mod sessions;
mod share;
#[cfg(test)]
mod tests;
mod views;

pub use body::{
    attachment_ids_from_body, body_str, goal_payload, json_body, optional_body_str,
    turn_request_from_body,
};
pub use cert::CertApiContext;
pub use ledger::{
    CommandLedger, MAX_COMMAND_RESPONSE_BYTES, MAX_COMMAND_RESPONSE_TOTAL_BYTES,
    MAX_COMMAND_RESPONSES, request_command_id,
};

pub(crate) use body::*;
#[cfg(test)]
pub(crate) use share::*;

/// 处理单个 HTTP 请求（T090）：认证 + Origin 检查 → 路由 → 应用服务。
///
/// # Errors
///
/// 本函数把错误编码为 HTTP 响应（错误信封与 CUI 同源，FR-602），不返回 `Err`；
/// 签名保留 `Result` 以便装配根统一处理。
pub fn handle_request(
    conn: &mut Connection,
    auth_enabled: bool,
    token: Option<&str>,
    allowed_origins: &[&str],
    request: &HttpRequest,
    actor: &Actor,
) -> HttpResponse {
    handle_request_with_runtimes(
        conn,
        auth_enabled,
        token,
        allowed_origins,
        request,
        actor,
        None,
        "zh-CN",
    )
}

/// 同 [`handle_request`]，并注入运行时清单（FR-702、Check 101）。
///
/// `runtimes` 为装配根预先序列化的声明数组（`whcode-bin::runtimes::inventory`）；
/// `None` 表示未注入——响应仍为 200，但 `wired=false`，便于把“没接线”与“没有运行时”区分开。
/// `default_locale` 为装配根解析的语言默认值（FR-625 链：`ui.locale` → `WHCODE_UI_LOCALE`
/// → LANG/LC_ALL → zh-CN）；`?locale=` 与 Accept-Language 在其上显式覆盖。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文；拆分公共结构会波及所有前端调用点"
)]
pub fn handle_request_with_runtimes(
    conn: &mut Connection,
    auth_enabled: bool,
    token: Option<&str>,
    allowed_origins: &[&str],
    request: &HttpRequest,
    actor: &Actor,
    runtimes: Option<&serde_json::Value>,
    default_locale: &str,
) -> HttpResponse {
    handle_request_with_certs(
        conn,
        auth_enabled,
        token,
        allowed_origins,
        request,
        actor,
        runtimes,
        default_locale,
        None,
    )
}

/// 同 [`handle_request_with_runtimes`]，并注入证书库上下文（`/api/certs/*`，T190）。
///
/// `cert` 为 `None` 表示装配根**未接线**证书设置面：`/api/certs/*` 一律返回
/// `invalid_state`（说明未接线），绝不伪装成功，也不以 404 掩盖已登记能力。
#[allow(
    clippy::too_many_arguments,
    reason = "9 个参数同上一函数 + 证书上下文；拆分结构会波及全部调用点"
)]
pub fn handle_request_with_certs(
    conn: &mut Connection,
    auth_enabled: bool,
    token: Option<&str>,
    allowed_origins: &[&str],
    request: &HttpRequest,
    actor: &Actor,
    runtimes: Option<&serde_json::Value>,
    default_locale: &str,
    cert: Option<&CertApiContext<'_>>,
) -> HttpResponse {
    handle_request_with_llm(
        conn,
        auth_enabled,
        token,
        allowed_origins,
        request,
        actor,
        runtimes,
        default_locale,
        cert,
        None,
        None,
        None,
    )
}

/// 同 [`handle_request_with_certs`]，并注入 LLM 调用上下文（`/api/llm/*`，T167）。
///
/// `llm` 为 `None` 表示装配根**未接线** LLM 面：`/api/llm/*` 一律返回 `invalid_state`
/// （说明未接线与配置入口），绝不伪装成功；剖面注册表为空时由应用层给出可操作错误。
///
/// `attachments` 为附件暂存（T463／ADR-128）：`None` 表示上传通道未接线，
/// `POST /api/attachments` 返回 `invalid_state`，带 `attachment_ids` 的 run 请求同样显式拒绝。
#[allow(
    clippy::too_many_arguments,
    reason = "11 个参数同上一函数 + 附件暂存；拆分结构会波及全部调用点"
)]
pub fn handle_request_with_llm(
    conn: &mut Connection,
    auth_enabled: bool,
    token: Option<&str>,
    allowed_origins: &[&str],
    request: &HttpRequest,
    actor: &Actor,
    // 运行时清单路由已随 ADR-131 退役；参数保留以维持装配链签名，待后续清理。
    _runtimes: Option<&serde_json::Value>,
    default_locale: &str,
    cert: Option<&CertApiContext<'_>>,
    llm: Option<&whcode_app::llm::LlmContext<'_>>,
    workspace_root: Option<&std::path::Path>,
    attachments: Option<&mut crate::attachments::AttachmentStash>,
) -> HttpResponse {
    // Web 的同步 turn 路径不消费 `TurnOutcome::subagent_spawns`（只有 serve 循环在 turn
    // 边界派发）；屏蔽 spawn_subagent，避免模型看到却无人派发。verify_goal 所需的 shell
    // 治理保留（只改 subagents 位）。
    let llm_context = llm.map(|ctx| whcode_app::llm::LlmContext {
        registry: ctx.registry,
        registry_error: ctx.registry_error,
        factory: ctx.factory,
        cancel_dir: ctx.cancel_dir,
        shell: ctx.shell.clone(),
        lsp: ctx.lsp.clone(),
        subagents: false,
        mcp_cache: ctx.mcp_cache.clone(),
    });
    let llm = llm_context.as_ref();
    // 认证 + Origin（§10.2、V-110）。
    if let Err(error) = security::check_auth(auth_enabled, token, request.header("authorization")) {
        return error_response(&error);
    }
    // Origin 允许集默认回环来源；对外部署须显式扩展（V-110 门禁在 bind 层）。
    if let Err(error) = security::check_origin(allowed_origins, request.header("origin")) {
        return error_response(&error);
    }

    // ── 统一不可用语义守卫（FR-620、ADR-032） ─────────────────────────────
    // 已登记但 Web 端预留/排除的路径 → 501 `not_supported` 信封，不伪装成 404；
    // 未登记路径不入守卫（保持末尾 404 兜底，`not_found` 留给真正不存在的路由）；
    // 已实现路径继续走正常路由。守卫在认证/Origin **之后**：不放宽安全默认值
    // （docs/guides/web-deployment-security.md §4.1 口径）。
    let method_str = match request.method {
        Method::Get => "GET",
        Method::Post => "POST",
    };
    if let Some(surface_id) = crate::surface_map::surface_of(method_str, &request.path)
        && let Some(entry) = whcode_app::surface::find(surface_id)
    {
        let support = entry.support(FrontendId::Web);
        if matches!(support, Support::Reserved { .. } | Support::Excluded { .. }) {
            return not_supported_response(surface_id, support);
        }
    }

    let (route, query) = match request.path.split_once('?') {
        Some((route, query)) => (route.to_string(), query.to_string()),
        None => (request.path.clone(), String::new()),
    };
    let route = route.as_str();
    let query = query.as_str();
    match face_of(route) {
        Face::Sessions => {
            sessions::handle_sessions(conn, actor, request, route, query, workspace_root)
        }
        Face::Views => views::handle_views(
            conn,
            actor,
            request,
            route,
            query,
            default_locale,
            llm,
            workspace_root,
        ),
        Face::Actions => {
            actions::handle_actions(conn, actor, request, route, query, workspace_root)
        }
        Face::Chat => chat::handle_chat(conn, actor, request, route, query),
        Face::Llm => llm_face::handle_llm(
            conn,
            actor,
            request,
            route,
            llm,
            workspace_root,
            attachments,
        ),
        Face::Certs => cert::handle_certs(conn, actor, request, route, cert),
        Face::Share => share::handle_share(conn, actor, request, route, workspace_root),
    }
}

/// 路由面分类（`handle_request_with_llm` 按路径前缀把原 match 臂分派到 7 个面）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Sessions,
    Views,
    Actions,
    Chat,
    Llm,
    Certs,
    Share,
}

fn face_of(route: &str) -> Face {
    if route.starts_with("/api/certs") {
        Face::Certs
    } else if route.starts_with("/api/sessions/share") {
        Face::Share
    } else if route.starts_with("/api/sessions") {
        Face::Sessions
    } else if route.starts_with("/api/chat") {
        Face::Chat
    } else if route.starts_with("/api/llm") || route == "/api/attachments" {
        Face::Llm
    } else if matches!(
        route,
        "/api/preimages/restore"
            | "/api/workspace/git/stage"
            | "/api/workspace/git/commit"
            | "/api/rewind"
            | "/api/tasks/retry"
            | "/api/tasks/abort"
            | "/api/purge"
    ) {
        Face::Actions
    } else {
        Face::Views
    }
}

/// 查询参数取值（原 `handle_request_with_llm` 内联闭包，按面拆分后共享）。
fn query_of<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair
            .split_once('=')
            .map_or((pair, ""), |(key, value)| (key, value));
        (key == name).then_some(value)
    })
}
