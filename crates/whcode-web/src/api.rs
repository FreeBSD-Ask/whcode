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

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use duckdb::Connection;
use whcode_app::cert::{self, CaKind, CertPaths, CertProbe};
use whcode_app::surface::{FrontendId, Support};
use whcode_app::{Actor, Capability, DefaultPolicy, Policy, require};
use whcode_domain::{
    CERT_JSON_MAX_BYTES, ErrorCode, InboundMode, InputClientId, TlsSettings, TlsStatus, TrustMode,
    WhError,
};

use crate::security;
use crate::ws;

/// HTTP 方法（M6 支持子集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// GET。
    Get,
    /// POST。
    Post,
}

/// 最小 HTTP 请求（M6 口径：请求行 + 头 + 体；分块传输不支持——声明即 400 拒绝）。
///
/// `Debug` 手写：头值（Authorization 等）与请求体可能含凭据，只输出方法、路径、
/// 头名列表与体长（安全审计 2026-12-20）。
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// 方法。
    pub method: Method,
    /// 路径（含 query）。
    pub path: String,
    /// 头（小写键 → 值）。
    pub headers: Vec<(String, String)>,
    /// 体（有界）。
    pub body: Vec<u8>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        formatter
            .debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("header_names", &names)
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl HttpRequest {
    /// 读取指定头（大小写不敏感）。
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// 解析 query 参数。
    #[must_use]
    pub fn query(&self, name: &str) -> Option<&str> {
        let (_, query) = self.path.split_once('?')?;
        query.split('&').find_map(|pair| {
            let (key, value) = pair
                .split_once('=')
                .map_or((pair, ""), |(key, value)| (key, value));
            (key == name).then_some(value)
        })
    }
}

/// HTTP 响应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// 状态码。
    pub status: u16,
    /// 头。
    pub headers: Vec<(String, String)>,
    /// 体。
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// 读取指定头（大小写不敏感）。
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// JSON 响应。
    #[must_use]
    pub fn json(status: u16, body: &serde_json::Value) -> Self {
        Self {
            status,
            headers: vec![("content-type".to_string(), "application/json".to_string())],
            body: serde_json::to_vec(body).unwrap_or_default(),
        }
    }

    /// 文本响应。
    #[must_use]
    pub fn text(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type".to_string(), "text/plain".to_string())],
            body: body.as_bytes().to_vec(),
        }
    }

    /// WebSocket 升级响应（RFC 6455 §1.3）。
    #[must_use]
    pub fn websocket_upgrade(accept_key: &str) -> Self {
        Self {
            status: 101,
            headers: vec![
                ("upgrade".to_string(), "websocket".to_string()),
                ("connection".to_string(), "Upgrade".to_string()),
                ("sec-websocket-accept".to_string(), accept_key.to_string()),
            ],
            body: Vec::new(),
        }
    }
}

/// 从字节流解析最小 HTTP 请求（M6 口径）。
///
/// # Errors
///
/// 请求行/头损坏、体超过 [`security::MAX_MESSAGE_BYTES`] 时返回 [`WhError`]。
pub fn parse_request(bytes: &[u8]) -> Result<HttpRequest, WhError> {
    let header_end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| WhError::parse_error("HTTP 请求缺头部终止符"))?;
    let head = std::str::from_utf8(&bytes[..header_end])
        .map_err(|err| WhError::parse_error(format!("请求头非 UTF-8：{err}")))?;
    let mut lines = head.lines();
    let request_line = lines
        .next()
        .ok_or_else(|| WhError::parse_error("HTTP 请求行缺失"))?;
    let mut parts = request_line.split_whitespace();
    let method = match parts.next().unwrap_or("") {
        "GET" => Method::Get,
        "POST" => Method::Post,
        other => {
            return Err(WhError::parse_error(format!("不支持的方法：{other}")));
        }
    };
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers = Vec::new();
    let mut content_lengths: Vec<String> = Vec::new();
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        // F-08：本服务不实现分块传输；声明 `Transfer-Encoding` 一律拒绝，避免
        // “代理按分块转发、本服务按无体处理”的语义差（CL.TE 走私的温床）。
        if key == "transfer-encoding" {
            return Err(WhError::parse_error(
                "不支持分块传输（Transfer-Encoding）：请用 Content-Length 发送请求体",
            ));
        }
        if key == "content-length" {
            content_lengths.push(value.clone());
        }
        headers.push((key, value));
    }
    // F-08：重复 Content-Length 一律拒绝（RFC 7230 §3.3.2：发送方不得发送多个）。
    if content_lengths.len() > 1 {
        return Err(WhError::parse_error(
            "重复的 Content-Length：请求边界有歧义，拒绝解析",
        ));
    }
    let declared_length = match content_lengths.first() {
        Some(raw) => Some(
            raw.parse::<usize>()
                .map_err(|_| WhError::parse_error(format!("Content-Length 非十进制整数：{raw}")))?,
        ),
        None => None,
    };
    // 只消费声明的字节数（多出的字节属于流水线请求，本服务不支持——直接丢弃）。
    let body_end = declared_length.map_or(bytes.len(), |len| {
        (header_end + 4).saturating_add(len).min(bytes.len())
    });
    let body = bytes[header_end + 4..body_end].to_vec();
    // T463／ADR-128 §2.5：只有附件上传路由允许超过默认体上限（单件 5 MiB 的 base64）。
    security::check_message_size_for_path(&path, body.len())?;
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

/// 从 `Accept-Language` 提取首选语言标签（取第一段，忽略 q 权重——完整协商属后续）。
fn preferred_locale(request: &HttpRequest) -> Option<String> {
    let accept = request.header("accept-language")?;
    let first = accept.split(',').next()?.split(';').next()?.trim();
    (!first.is_empty()).then(|| first.to_string())
}

pub fn error_response(error: &WhError) -> HttpResponse {
    let status = match error.code {
        ErrorCode::PermissionDenied => 403,
        ErrorCode::InvalidState => 400,
        // 可重试的资源繁忙（turn 占满并发槽、写者队列饱和）：503 + Retry-After 由
        // 调用方补充。不能落到 `_ => 500`——繁忙不是服务端故障，重试语义也不同
        // （ADR-058 §2.3）。
        ErrorCode::Backpressure => 503,
        // 已登记但该端不提供（FR-620）；当前统一守卫直接返回 501，此处兜底同码。
        ErrorCode::NotSupported => 501,
        ErrorCode::NotFound => 404,
        ErrorCode::ParseError => 400,
        _ => 500,
    };
    HttpResponse::json(
        status,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "code": error.code.as_str(),
            "message": error.message,
            "retryable": error.retryable,
            "details": error.details,
        }),
    )
}

/// 当前时间（毫秒）；时钟异常返回内部错误而不是静默用 0。
///
/// 时间来源统一为 [`whcode_domain::time::now_ms`]（全仓单一时间语义）。该函数在系统
/// 时钟早于 Unix 纪元时饱和为 `0` 并声明调用方不得把 `0` 当作真实时间；本处按既有
/// `Result` 契约把 `0` 判为时钟异常并报错，保持原行为。
fn now_ms() -> Result<u64, WhError> {
    let now = whcode_domain::time::now_ms();
    if now == 0 {
        return Err(WhError::internal("系统时钟异常：时间早于 Unix 纪元"));
    }
    Ok(now)
}

/// 证书 API 上下文（T190、ADR-040 决策 4）：由装配根注入，Web 层不自行打开证书库。
///
/// - `paths`：工作区证书库路径；
/// - `probe`：出站连通性校验（实现属装配根——`whcode-web` 保持零网络依赖，ADR-031）；
/// - `restart_required`：本次 `serve --web` 会话的“入站变更需重启”标记；写操作成功且
///   入站档位／服务端证书变化时置位，读操作只读取。
pub struct CertApiContext<'a> {
    /// 工作区证书库路径。
    pub paths: &'a CertPaths,
    /// 出站连通性校验实现。
    pub probe: &'a dyn CertProbe,
    /// 入站变更需重启标记（`Relaxed` 足够：单线程服务循环内读写，无跨线程顺序依赖）。
    pub restart_required: &'a AtomicBool,
    /// 本进程实际监听地址（host 字面量 + 端口）；用于拒绝“自探本进程”的必然超时。
    ///
    /// `serve --web` 为单线程服务：处理校验请求期间无法为另一条连接推进 TLS 握手，
    /// 指向自身的校验必然耗尽预算（2026-10-25 实跑实测）。拒绝并说明原因，比返回
    /// 误导性的 timeout 更可操作（NFR-222）。
    pub listen: Option<(String, u16)>,
}

/// 证书设置面未接线时的统一错误（不以 404 掩盖已登记能力，ADR-032）。
fn cert_not_wired() -> WhError {
    WhError::invalid_state(
        "证书设置面未接线：本次请求未注入证书库上下文（ADR-040 决策 4）；\
         请以 serve --web 启动并确认工作区可写",
    )
}

/// 取证书上下文；未接线返回 [`cert_not_wired`]。
fn require_cert<'ctx, 'a>(
    cert: Option<&'ctx CertApiContext<'a>>,
) -> Result<&'ctx CertApiContext<'a>, WhError> {
    cert.ok_or_else(cert_not_wired)
}

/// 用会话原子标记覆盖状态里的 `restart_required`（读操作不置位，只反映已置位的变更）。
fn apply_restart(mut status: TlsStatus, cert: &CertApiContext<'_>) -> TlsStatus {
    status.restart_required = cert.restart_required.load(Ordering::Relaxed);
    status
}

/// 入站变更（档位或服务端证书）成功后置位重启标记；根证书变更不置位。
fn mark_restart(status: &TlsStatus, cert: &CertApiContext<'_>) {
    if status.restart_required {
        cert.restart_required.store(true, Ordering::Relaxed);
    }
}

/// 状态响应的统一形状（`schema_version` + 完整 `TlsStatus` 字段）。
fn tls_status_response(status: &TlsStatus) -> HttpResponse {
    match serde_json::to_value(status) {
        Ok(value) => HttpResponse::json(200, &value),
        Err(err) => error_response(&WhError::internal(format!(
            "证书状态序列化失败：{err}；请检查状态字段是否可序列化"
        ))),
    }
}

/// 证书写操作的请求体：解析前按 [`CERT_JSON_MAX_BYTES`] 拒绝（ADR-040 决策 1／4）。
///
/// 空体（全为空白）按空对象处理：`POST /api/certs/server/self-signed` 等只有可选
/// `confirm` 的路由允许不带体，仍由各路由校验必需字段。
fn cert_json_body(request: &HttpRequest) -> Result<serde_json::Value, WhError> {
    if request.body.len() > CERT_JSON_MAX_BYTES {
        return Err(WhError::parse_error(format!(
            "证书 API 请求体 {} 字节超过上限 {CERT_JSON_MAX_BYTES} 字节（解析前拒绝）；\
             请裁剪后重试（ADR-040 决策 1 的拒绝阈值）",
            request.body.len()
        )));
    }
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(serde_json::json!({}));
    }
    json_body(request)
}

/// 可选 `confirm`：缺失视为 `false`；出现但不是布尔时显式拒绝（不把字符串当布尔）。
fn optional_confirm(body: &serde_json::Value) -> Result<bool, WhError> {
    match body.get("confirm") {
        None => Ok(false),
        Some(_) => body_bool(body, "confirm"),
    }
}

/// `kind` 稳定字符串 → [`CaKind`]；未知取值返回 `invalid_state`（不回落默认）。
fn parse_ca_kind(value: &str) -> Result<CaKind, WhError> {
    match value {
        "builtin" => Ok(CaKind::Builtin),
        "extra" => Ok(CaKind::Extra),
        other => Err(WhError::invalid_state(format!(
            "未知根证书种类“{other}”；合法取值为 builtin 或 extra"
        ))),
    }
}

/// 请求体字段 `kind`（缺参数可操作报错）。
fn body_ca_kind(body: &serde_json::Value) -> Result<CaKind, WhError> {
    let value = body
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| WhError::invalid_state("缺 kind 参数（builtin／extra）"))?;
    parse_ca_kind(value)
}

/// 探测目标主机校验：非空、无 scheme／userinfo／路径、长度 ≤ 253（端口另用 `port`）。
fn probe_host(raw: &str) -> Result<String, WhError> {
    let host = raw.trim();
    if host.is_empty() {
        return Err(WhError::invalid_state("缺 host 参数（主机名或 IP 字面量）"));
    }
    if host.len() > 253 {
        return Err(WhError::invalid_state(format!(
            "host 长度 {} 超过 DNS 名称上限 253；请改用合法主机名",
            host.len()
        )));
    }
    if host.contains("://") || host.contains('@') || host.contains('/') {
        return Err(WhError::invalid_state(format!(
            "host“{host}”不得包含 ://、@ 或 /；请只给主机名或 IP 字面量，端口用 port 参数"
        )));
    }
    Ok(host.to_string())
}

/// 可选 `port`：缺失默认 443；必须是 1..=65535 的整数。
fn probe_port(body: &serde_json::Value) -> Result<u16, WhError> {
    match body.get("port") {
        None => Ok(443),
        Some(_) => {
            let value = body_i64(body, "port")?;
            u16::try_from(value)
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| {
                    WhError::invalid_state(format!("port 必须在 1..=65535（当前 {value}）"))
                })
        }
    }
}

/// 目标是否就是本进程监听地址（端口相等且主机为上送监听 host 或回环别名）。
///
/// 回环别名只认 `127.0.0.1`、`localhost`、`::1`（含方括号形式）——它们是同一台机器的
/// 同一回环接口；其他主机名不做猜测（可能经 DNS 指向本机，但无法在 Web 层可靠判定）。
fn is_self_probe(host: &str, port: u16, listen: Option<&(String, u16)>) -> bool {
    let Some((listen_host, listen_port)) = listen else {
        return false;
    };
    if port != *listen_port {
        return false;
    }
    let normalize = |value: &str| {
        value
            .trim()
            .trim_matches(|ch| ch == '[' || ch == ']')
            .to_ascii_lowercase()
    };
    let host = normalize(host);
    let listen_host = normalize(listen_host);
    let loopback = |value: &str| matches!(value, "127.0.0.1" | "localhost" | "::1");
    if host == listen_host {
        return true;
    }
    loopback(&host) && loopback(&listen_host)
}

/// 501 `not_supported` 响应（FR-620、ADR-032）：已登记但 Web 端预留/排除的能力。
///
/// details 由登记表驱动（`surface_id` + Web 端状态码 + 里程碑/理由码）；message 只
/// 说明“能力未在该端提供”与里程碑/理由码，**不回显内部路径细节**（路径可经登记表
/// 公开查询，不作为错误正文）。
/// 测试辅助（FR-620 机制级验证用）：私有响应构造器的可见出口。
#[cfg(test)]
pub(crate) fn not_supported_response_for_test(surface_id: &str, support: &Support) -> HttpResponse {
    not_supported_response(surface_id, support)
}

fn not_supported_response(surface_id: &str, support: &Support) -> HttpResponse {
    let mut details = serde_json::json!({
        "surface_id": surface_id,
        "state": support.state_code(),
    });
    let message = match support {
        Support::Reserved { milestone } => {
            details["milestone"] = serde_json::json!(milestone);
            format!("该能力未在 Web 端提供（预留，里程碑 {milestone}）")
        }
        Support::Excluded { reason } => {
            details["reason_code"] = serde_json::json!(reason.as_str());
            format!(
                "该能力未在 Web 端提供（已登记排除，理由码 {}）",
                reason.as_str()
            )
        }
        _ => format!("该能力未在 Web 端提供（{}）", support.state_code()),
    };
    HttpResponse::json(
        501,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "code": "not_supported",
            "message": message,
            "retryable": false,
            "details": details,
        }),
    )
}

/// 写命令的请求体：必须是 JSON 对象（§8.1：写操作只走 POST + JSON）。
pub fn json_body(request: &HttpRequest) -> Result<serde_json::Value, WhError> {
    let value: serde_json::Value = serde_json::from_slice(&request.body)
        .map_err(|err| WhError::parse_error(format!("请求体不是合法 JSON：{err}")))?;
    if !value.is_object() {
        return Err(WhError::parse_error("请求体必须是 JSON 对象"));
    }
    Ok(value)
}

/// 取非空字符串字段；缺失/空白按“缺参数”处理（错误可操作）。
pub fn body_str<'a>(body: &'a serde_json::Value, field: &str) -> Result<&'a str, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| WhError::invalid_state(format!("缺 {field} 参数（非空字符串）")))
}

/// `GoalView` 的 JSON 形状（T447 写面统一返回）。
pub fn goal_payload(view: &whcode_app::GoalView) -> serde_json::Value {
    serde_json::json!({
        "text": view.text,
        "status": view.status,
        "seq": view.seq,
        "verify": view.verify,
    })
}

/// 取布尔字段（不把字符串 "true" 当布尔——显式拒绝比猜测更安全）。
fn body_bool(body: &serde_json::Value, field: &str) -> Result<bool, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| WhError::parse_error(format!("{field} 必须是布尔值 true/false")))
}

/// 取整数字段。
fn body_i64(body: &serde_json::Value, field: &str) -> Result<i64, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| WhError::parse_error(format!("{field} 必须是整数")))
}

/// 分享导出路径：工作区相对路径 → 工作区内绝对路径（T474／FR-844）。
///
/// 词法检查拒绝绝对路径、`..`、根与盘符前缀；随后从目标向上找最近的已存在祖先，
/// `canonicalize` 后校验仍以工作区根为前缀（符号链接逃逸同样被拒）。目标与中间目录
/// 通常尚不存在（父目录由原子写盘创建），因此不能用目标自身的规范路径校验。
fn resolve_share_out(workspace_root: &Path, raw: &str) -> Result<PathBuf, WhError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WhError::invalid_state("分享导出路径不得为空"));
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute()
        || candidate.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(WhError::invalid_state(
            "分享导出路径必须是工作区相对路径（拒绝绝对路径与 ..）",
        ));
    }
    let canonical_root = std::fs::canonicalize(workspace_root)
        .map_err(|err| WhError::invalid_state(format!("工作区根不可访问：{err}")))?;
    let joined = canonical_root.join(candidate);
    let mut probe = joined.as_path();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            return Err(WhError::invalid_state("分享导出路径没有可用的上级目录"));
        };
        suffix.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            return Err(WhError::invalid_state("分享导出路径没有可用的上级目录"));
        };
        probe = parent;
    }
    let canonical_existing = std::fs::canonicalize(probe)
        .map_err(|err| WhError::invalid_state(format!("路径不可访问：{err}")))?;
    if !canonical_existing.starts_with(&canonical_root) {
        return Err(WhError::invalid_state("分享导出路径越出工作区根（拒绝）"));
    }
    let mut resolved = canonical_existing;
    for name in suffix.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

/// 会话分享预检（T474／FR-844）：材料计数、降级摘要与确认令牌；不写盘。
fn share_plan_response(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let session = body_str(body, "session")?.to_string();
    let plan = whcode_app::share::plan_session(conn, policy, actor, &session)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "dry_run": true,
            "session_id": plan.session_id,
            "events": plan.events,
            "tasks": plan.tasks,
            "truncated": plan.truncated,
            "degraded": plan.degraded,
            "confirmation": plan.confirmation,
        }),
    ))
}

/// 会话分享导出（T474／FR-844）：`confirmation` 必须等于按当前材料重算的令牌；
/// 不符即拒绝且不写盘。`out` 为工作区相对路径，父目录可创建，目标已存在由 app 层拒绝。
fn share_export_response(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let session = body_str(body, "session")?.to_string();
    let out = body_str(body, "out")?.to_string();
    let confirmation = body_str(body, "confirmation")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享导出需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &out)?;
    let export = whcode_app::share::export_session_confirmed(
        conn,
        policy,
        actor,
        &session,
        &path,
        now_ms()?,
        &confirmation,
    )?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "path": export.path,
            "sha256": export.sha256,
            "bytes": export.bytes,
            "events": export.events,
            "tasks": export.tasks,
            "truncated": export.truncated,
            "redacted": export.redacted,
            "trace_level": export.trace_level,
            "degraded": export.degraded,
        }),
    ))
}

/// 分享撤销预检（T474／FR-844）：校验目标确为分享包并给出确认令牌；不删除文件。
fn share_revoke_plan_response(
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let raw = body_str(body, "path")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享撤销需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &raw)?;
    let plan = whcode_app::share::plan_revoke(policy, actor, &path)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "dry_run": true,
            "path": plan.path,
            "bytes": plan.bytes,
            "confirmation": plan.confirmation,
        }),
    ))
}

/// 分享撤销（T474／FR-844）：`confirmation` 必须等于当前文件重算的自校验和；
/// 不符即拒绝且不删除。`path` 为工作区相对路径（同导出越界口径）。
fn share_revoke_response(
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let raw = body_str(body, "path")?.to_string();
    let confirmation = body_str(body, "confirmation")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享撤销需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &raw)?;
    let revoked = whcode_app::share::revoke_export_confirmed(policy, actor, &path, &confirmation)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "path": revoked.path,
            "bytes": revoked.bytes,
        }),
    ))
}
///
/// 约定：写请求体顶层可选 `commandId`（camelCase，与 whcode 一致）；非 JSON 体或
/// 缺字段返回 `None`（由路由自身的参数校验决定是否合法）。非法 ID 显式报错，
/// 不静默忽略——忽略会使用户以为重放受保护，而实际上没有。
///
/// # Errors
///
/// `commandId` 非字符串、空白、超长或含不允许字符时返回 `parse_error`。
pub fn request_command_id(body: &[u8]) -> Result<Option<String>, WhError> {
    if body.is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    let Some(raw) = value.get("commandId") else {
        return Ok(None);
    };
    let Some(raw) = raw.as_str() else {
        return Err(WhError::parse_error("commandId 必须是字符串"));
    };
    let id = whcode_app::commands::CommandId::parse(raw)?;
    Ok(Some(id.as_str().to_string()))
}

/// 幂等台账容量（条；有界。只缓存 2xx 完整响应，供同 `commandId` 重放）。
pub const MAX_COMMAND_RESPONSES: usize = 64;
/// 单条缓存响应的字节上限：超过则不记账（重放退化为重新执行，不放大内存）。
pub const MAX_COMMAND_RESPONSE_BYTES: usize = 256 * 1024;
/// 台账缓存响应体的总字节上限（超限淘汰最旧，NFR-215 有界）。
pub const MAX_COMMAND_RESPONSE_TOTAL_BYTES: usize = 2 * 1024 * 1024;

/// Web 写请求的幂等响应台账（单线程服务循环持有；`Mutex` 仅提供内部可变性，
/// 无跨线程竞争——不新增线程、不等待）。
///
/// 语义边界：只记录 **2xx** 响应；失败请求不记账（允许同 ID 重试，失败原因不被
/// 幂等吞掉）。跨重启不恢复（`commandId` 属于连接代际，与 whcode 的 epoch 边界一致）。
#[derive(Debug, Default)]
pub struct CommandLedger {
    entries: std::collections::VecDeque<(String, HttpResponse)>,
}

impl CommandLedger {
    /// 空台账。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 查到已记录的响应（命中即原样回放，不再执行命令）。
    #[must_use]
    pub fn get(&self, command_id: &str) -> Option<&HttpResponse> {
        self.entries
            .iter()
            .find(|(id, _)| id == command_id)
            .map(|(_, response)| response)
    }

    /// 记录一次成功响应（同 ID 旧记录被替换；超容量或超字节预算淘汰最旧）。
    ///
    /// 超过 [`MAX_COMMAND_RESPONSE_BYTES`] 的响应不记账：幂等重放退化为重新执行，
    /// 而不是把大响应常驻内存（NFR-215）。
    pub fn record(&mut self, command_id: &str, response: HttpResponse) {
        if response.body.len() > MAX_COMMAND_RESPONSE_BYTES {
            return;
        }
        self.entries.retain(|(id, _)| id != command_id);
        self.entries.push_back((command_id.to_string(), response));
        while self.entries.len() > MAX_COMMAND_RESPONSES
            || self.cached_bytes() > MAX_COMMAND_RESPONSE_TOTAL_BYTES
        {
            self.entries.pop_front();
        }
    }

    /// 已缓存响应体的总字节数（字节预算维护与测试用）。
    fn cached_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|(_, response)| response.body.len())
            .sum()
    }

    /// 已记录条数（有界性测试）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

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
    mut attachments: Option<&mut crate::attachments::AttachmentStash>,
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

    let policy = DefaultPolicy;
    let (route, query) = match request.path.split_once('?') {
        Some((route, query)) => (route.to_string(), query.to_string()),
        None => (request.path.clone(), String::new()),
    };
    let query_value = |name: &str| -> Option<&str> {
        query.split('&').find_map(|pair| {
            let (key, value) = pair
                .split_once('=')
                .map_or((pair, ""), |(key, value)| (key, value));
            (key == name).then_some(value)
        })
    };

    match (request.method, route.as_str()) {
        (Method::Get, "/api/sessions") => {
            // 侧栏目录（FR-746）：搜索/排序/归档/置顶分组与分页同 GUI 同一应用服务
            // （session_directory）。参数非法值回落默认（不报错）：`sort` 未知→最近活跃，
            // `group` 未知→仅活跃，`page`/`page_size` 非法→回落。
            let page_size = query_value("page_size")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(whcode_app::LIST_SESSIONS_LIMIT)
                .clamp(1, 50);
            let page = query_value("page")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            let directory_query = whcode_app::SessionDirectoryQuery {
                search: query_value("q").unwrap_or("").to_string(),
                sort: match query_value("sort") {
                    Some("created") => whcode_app::SessionSort::Created,
                    Some("title") => whcode_app::SessionSort::Title,
                    _ => whcode_app::SessionSort::LastActive,
                },
                include_archived: matches!(query_value("group"), Some("all" | "archived")),
                unread_only: matches!(query_value("unread"), Some("1" | "true")),
                offset: page.saturating_sub(1).saturating_mul(page_size),
                limit: page_size,
            };
            match whcode_app::session_directory(conn, &policy, actor, &directory_query) {
                Ok(entries) => {
                    let sessions: Vec<serde_json::Value> = entries
                        .iter()
                        .map(|entry| {
                            let mut value =
                                serde_json::to_value(&entry.session).unwrap_or_default();
                            if let Some(object) = value.as_object_mut() {
                                object.insert(
                                    "group".to_string(),
                                    serde_json::json!(match entry.group {
                                        whcode_app::SessionGroup::Pinned => "pinned",
                                        whcode_app::SessionGroup::Active => "active",
                                        whcode_app::SessionGroup::Archived => "archived",
                                    }),
                                );
                            }
                            value
                        })
                        .collect();
                    // 总数取自同一有界窗口（LIST_SESSIONS_LIMIT 封顶）：分页只在窗口内。
                    let total = whcode_app::session_directory(
                        conn,
                        &policy,
                        actor,
                        &whcode_app::SessionDirectoryQuery {
                            offset: 0,
                            limit: whcode_app::LIST_SESSIONS_LIMIT,
                            ..directory_query.clone()
                        },
                    )
                    .map(|window| window.len())
                    .unwrap_or(sessions.len());
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "sessions": sessions,
                            "offset": directory_query.offset,
                            "limit": page_size,
                            "total": total,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/search") => {
            // 会话内容检索（P3.3／ADR-076）：关键词有界（1—128 字符），条数上限 100。
            // 缺 `q` 是参数错误（不静默返回全量）；空/超长由 app 层给出可操作错误。
            let Some(needle) = query_value("q") else {
                return error_response(&WhError::invalid_state("缺 q 参数"));
            };
            let limit = query_value("limit")
                .and_then(|raw| raw.parse::<usize>().ok())
                .unwrap_or(whcode_app::CONTENT_SEARCH_DEFAULT_LIMIT);
            // ADR-099／T422：用 ranked 入口，响应如实标注是否按相关度排序——
            // 扩展缺失或中文分词无命中时回退子串，ranked=false，不冒充排序结果。
            match whcode_app::search_session_content_ranked(
                conn,
                &policy,
                actor,
                &whcode_app::ContentSearchQuery {
                    needle: needle.to_string(),
                    limit,
                },
                // Web 检索是读命令：不得触发全表索引重建（2026-12-20 安全审计）。
                false,
            ) {
                Ok((hits, ranked)) => {
                    let items: Vec<serde_json::Value> = hits
                        .iter()
                        .map(|hit| {
                            serde_json::json!({
                                "session_id": hit.session_id,
                                "session_title": hit.session_title,
                                "message_id": hit.message_id,
                                "role": hit.role,
                                "snippet": hit.snippet,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "hits": items,
                            "count": hits.len(),
                            "ranked": ranked,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events") => {
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let after = query_value("after")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            match whcode_app::events_export(
                conn,
                &policy,
                actor,
                session,
                after,
                1000,
                TraceLevel::default(),
            ) {
                Ok(export) => {
                    HttpResponse::json(200, &serde_json::to_value(&export).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events/show") => {
            // 单事件查看（T391／FR-202）：按事件 ID 定位，脱敏与三态同列表口径。
            let Some(event) = query_value("id") else {
                return error_response(&WhError::invalid_state("缺 id 参数"));
            };
            match whcode_app::show_event(conn, &policy, actor, event, TraceLevel::default()) {
                Ok(detail) => {
                    HttpResponse::json(200, &serde_json::to_value(&detail).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/preview") => {
            // 工作区文件只读预览（T446／FR-817 G3-03）：与 GUI 同一 `whcode_app::preview`
            // 口径（白名单、路径边界、大小上限）。二进制（图片/Office/PDF）返回类型与
            // 元数据、内容为空；Web 前端按类型决定展示或委托系统打开。未注入工作区根
            // 显式 invalid_state（不伪造空内容）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let workspace_root = workspace_root.ok_or_else(|| {
                    WhError::invalid_state("文件预览需要工作区根（装配根未注入 workspace_root）")
                })?;
                let path = query_value("path").unwrap_or("").to_string();
                let max_bytes = query_value("max_bytes")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(64 * 1024);
                let outcome =
                    whcode_app::preview::preview_workspace_file(workspace_root, &path, max_bytes)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::to_value(&outcome).unwrap_or_default(),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/goal") => {
            // 会话目标读面（T447／FR-818）：从未设置＝`goal: null`（正确的空）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let Some(session) = query_value("session") else {
                    return Err(WhError::invalid_state("缺 session 参数"));
                };
                let goal = whcode_app::current_goal(conn, &policy, actor, session)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "goal": goal,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/goal") => {
            // 会话目标写面（T447／FR-818）：`text` 设置或替换（可随 `verify` 字段设验证命令）；
            // `action: "resume"` 恢复；`action: "verify-command"` 设/改验证命令；
            // `action: "verify"` 立即验证（用户驱动触发，ADR-122 §2.2）。互斥由后端显式拒绝。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let action = body.get("action").and_then(serde_json::Value::as_str);
                let payload = match action {
                    Some("verify") => {
                        let governance = llm
                            .and_then(|ctx| ctx.shell.clone())
                            .ok_or_else(|| {
                                WhError::invalid_state(
                                    "验证不可用：未启用 shell 治理（.whcode/shell.json opt-in，ADR-070）",
                                )
                            })?;
                        let workspace = workspace_root.ok_or_else(|| {
                            WhError::invalid_state(
                                "验证需要工作区根（装配根未注入 workspace_root）",
                            )
                        })?;
                        let outcome = whcode_app::goal_verification::run_verification(
                            conn,
                            &policy,
                            actor,
                            &session,
                            &governance,
                            workspace,
                            None,
                        )?;
                        let state = match outcome.status {
                            whcode_app::goal_verification::VerificationStatus::Completed => {
                                "completed"
                            }
                            whcode_app::goal_verification::VerificationStatus::FailedClosed => {
                                "failed_closed"
                            }
                            whcode_app::goal_verification::VerificationStatus::Cancelled => {
                                "cancelled"
                            }
                            whcode_app::goal_verification::VerificationStatus::Started => "started",
                        };
                        serde_json::json!({
                            "session": session,
                            "iteration": outcome.iteration,
                            "passed": outcome.passed,
                            "goal_complete": outcome.goal_complete,
                            "state": state,
                        })
                    }
                    Some("resume") => {
                        let view = whcode_app::resume_goal(conn, &policy, actor, &session)?;
                        goal_payload(&view)
                    }
                    Some("verify-command") => {
                        let command = body_str(&body, "command")?.to_string();
                        let view = whcode_app::set_verify_command(
                            conn, &policy, actor, &session, &command,
                        )?;
                        goal_payload(&view)
                    }
                    Some(other) => {
                        return Err(WhError::invalid_state(format!(
                            "未知 action：{other}；支持 resume／verify／verify-command 或省略 action 并提供 text"
                        )));
                    }
                    None => {
                        let text = body_str(&body, "text")?.to_string();
                        let verify = body
                            .get("verify")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string);
                        let view = whcode_app::set_goal_with_verify(
                            conn,
                            &policy,
                            actor,
                            &session,
                            &text,
                            verify.as_deref(),
                        )?;
                        goal_payload(&view)
                    }
                };
                Ok(payload)
            })();
            match result {
                Ok(payload) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "goal": payload,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        // ── SDD 门禁命令（T394／FR-307—312／ADR-089 批 5） ──────────────
        // 读面经 GET；写面经 POST。validate/analyze/next/force-advance 需要
        // 工作区根（specs/ 产物装载）；未注入时显式 invalid_state（不伪造）。
        (Method::Get, "/api/plan") => {
            // 计划模式状态（T287／FR-774／ADR-067）：最新一条 `PlanModeChanged` 即当前值；
            // 从未切换＝关闭且 `seq` 为 null（正确的空，不用 404 冒充不存在）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_plan(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "active": view.active,
                        "seq": view.seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/plan") => {
            // 用户侧切换（ADR-067 决策 4）：用户即决策者、不经审批，但仍落事件（source=user）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let active = body
                    .get("active")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or_else(|| WhError::invalid_state("计划模式请求体需要布尔字段 active"))?;
                let view = whcode_app::set_plan(conn, &policy, actor, &session, active)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "active": view.active,
                    "seq": view.seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/permission-mode") => {
            // 权限模式状态（T442／FR-813／ADR-064 修订）：最新一条 `PermissionModeChanged`
            // 即当前值；从未切换＝ask 且 `seq` 为 null（正确的空，不用 404 冒充不存在）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_permission_mode(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "mode": view.mode,
                        "yolo": view.yolo,
                        "seq": view.seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/permission-mode") => {
            // 用户侧切换：用户即决策者，落 `PermissionModeChanged`（source=user，可撤销）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let mode = body_str(&body, "mode")?.to_string();
                let view = whcode_app::set_permission_mode(conn, &policy, actor, &session, &mode)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "mode": view.mode,
                    "yolo": view.yolo,
                    "seq": view.seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/preimages/restore") => {
            // 前像恢复（T391／FR-776／ADR-068；破坏族）：默认预览（不写工作区、
            // 不审计），`confirm=true` 才执行；审计失败即不执行（app 层口径）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let exec_id = body_str(&body, "exec_id")?.to_string();
                let confirm = body
                    .get("confirm")
                    .map(|_| body_bool(&body, "confirm"))
                    .transpose()?
                    .unwrap_or(false);
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "前像恢复需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionRestore {
                        session_id: session.clone(),
                        exec_id: exec_id.clone(),
                        workspace: workspace_root.to_path_buf(),
                        confirm,
                    },
                )?;
                Ok(match outcome {
                    whcode_app::CommandOutcome::PreimageRestorePreview(rows) => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": true,
                            "session_id": session,
                            "exec_id": exec_id,
                            "count": rows.len(),
                            "preimages": rows.iter().map(|row| serde_json::json!({
                                "id": row.id,
                                "path": row.path,
                                "size_bytes": row.size_bytes,
                                "has_content": row.content.is_some(),
                                "skipped_reason": row.skipped_reason,
                            })).collect::<Vec<_>>(),
                        }),
                    ),
                    whcode_app::CommandOutcome::PreimageRestored { results } => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": false,
                            "session_id": session,
                            "exec_id": exec_id,
                            "restored": results.iter().map(|(path, action)| serde_json::json!({
                                "path": path,
                                "action": action,
                            })).collect::<Vec<_>>(),
                        }),
                    ),
                    _ => {
                        return Err(WhError::internal("门面返回形状不符：应为前像恢复结果"));
                    }
                })
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/workspace/status") => {
            // 工作区 Git 状态（T465／FR-835）：与 GUI 顶栏同一应用层查询（有界解析），
            // 非 Git 工作区返回 `is_repository=false` 的显式空态，不冒充零变更。
            let Some(workspace_root) = workspace_root else {
                return error_response(&WhError::invalid_state(
                    "工作区状态需要工作区根路径（装配根未注入 workspace_root）",
                ));
            };
            match whcode_app::workspace::query_status(workspace_root) {
                Ok(status) => {
                    HttpResponse::json(200, &serde_json::to_value(&status).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/workspace/git/stage") => {
            // 工作区暂存／取消暂存（T465／FR-835）：可逆写面——应用层校验路径（工作区
            // 相对、无控制字符、有界）、审计先于执行，固定脚本经 stdin 收路径。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let stage = match body.get("stage") {
                    Some(_) => body_bool(&body, "stage")?,
                    None => true,
                };
                let raw = body
                    .get("paths")
                    .and_then(|value| value.as_array())
                    .ok_or_else(|| {
                        WhError::invalid_state("缺 paths 数组（工作区相对路径，最多 256 条）")
                    })?;
                if raw.is_empty() {
                    return Err(WhError::invalid_state("paths 不得为空"));
                }
                let mut paths = Vec::with_capacity(raw.len());
                for value in raw {
                    let Some(path) = value.as_str() else {
                        return Err(WhError::invalid_state("paths 的每一项必须是字符串"));
                    };
                    paths.push(path.to_string());
                }
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "Git 暂存需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::workspace::stage_paths(
                    conn,
                    &policy,
                    actor,
                    workspace_root,
                    &paths,
                    stage,
                )?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "staged": outcome.staged,
                        "paths": outcome.paths,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/workspace/git/commit") => {
            // 工作区提交（T465／FR-835；确认写面）：缺 confirm 或 false 只校验并预览，
            // 不审计、不执行；confirm=true 审计（只记说明长度）后才执行 `git commit -F -`。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let message = body_str(&body, "message")?;
                let confirm = body
                    .get("confirm")
                    .map(|_| body_bool(&body, "confirm"))
                    .transpose()?
                    .unwrap_or(false);
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "Git 提交需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::workspace::commit(
                    conn,
                    &policy,
                    actor,
                    workspace_root,
                    message,
                    confirm,
                )?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": !outcome.committed,
                        "committed": outcome.committed,
                        "message": outcome.message,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/rewind") => {
            // 对话剪枝状态（T288／FR-775／ADR-068）：从未回退时两个字段均为 null。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_rewind(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "target_seq": view.target_seq,
                        "rewind_seq": view.rewind_seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/rewind") => {
            // 回退只落边界（不删事件）；目标必须是 TurnFinished 或 0，非法即拒绝。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let to_seq = body
                    .get("to_seq")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| WhError::invalid_state("对话剪枝请求体需要整数字段 to_seq"))?;
                let view = whcode_app::rewind_session(conn, &policy, actor, &session, to_seq)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "target_seq": view.target_seq,
                    "rewind_seq": view.rewind_seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/chat/edit") => {
            // 编辑入口（T464／FR-834）：消费投影 can_edit——只有最后一条用户消息且无
            // 进行中回合才给回退计划；本路由不写任何状态（回退走 POST /api/rewind）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let message = body_str(&body, "message")?.to_string();
                let plan =
                    whcode_app::edit::chat_edit_plan(conn, &policy, actor, &session, &message)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "message_id": message,
                    "message_seq": plan.message_seq,
                    "rewind_to_seq": plan.rewind_to_seq,
                    "draft": plan.draft,
                    // z.A.001／FR-810：原消息输入类型；编辑重发时随请求带回，服务端按
                    // 4.2.0 兼容规则解析替换意图（客户端不复制解析逻辑）。
                    "original_kind": plan.original_kind.as_str(),
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/tasks") => {
            // 任务面板（FR-747）：总览（阶段/完成/阻塞/活跃）＋有界任务卡片
            // （父链依赖、重试计数）；`session` 可选——缺省为工作区级。
            let session = query_value("session");
            match whcode_app::task_panel(conn, &policy, actor, session, 100) {
                Ok(panel) => {
                    let tasks: Vec<serde_json::Value> = panel
                        .tasks
                        .iter()
                        .map(|card| {
                            serde_json::json!({
                                "id": card.id,
                                "title": card.title,
                                "stage": card.stage,
                                "status": card.status.as_str(),
                                "retry_count": card.retry_count,
                                "parent_id": card.parent_id,
                                "depends_on": card.depends_on,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": panel.overview.session_id,
                            "total": panel.overview.total,
                            "done": panel.overview.done,
                            "blocked": panel.overview.blocked,
                            "by_stage": panel.overview.by_stage,
                            "active": panel.overview.active.iter().map(|row| serde_json::json!({
                                "id": row.id,
                                "title": row.title,
                                "status": row.status.as_str(),
                                "retry_count": row.retry_count,
                            })).collect::<Vec<_>>(),
                            "tasks": tasks,
                            "truncated": panel.truncated,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/checkpoints") => {
            // 检查点浏览（FR-748）：列表＋差分摘要；回滚能力显式降级，不伪造可回滚。
            let Some(task) = query_value("task") else {
                return error_response(&WhError::invalid_state("缺 task 参数"));
            };
            match whcode_app::checkpoint_view(conn, &policy, actor, task) {
                Ok(view) => {
                    let checkpoints: Vec<serde_json::Value> = view
                        .checkpoints
                        .iter()
                        .map(|entry| {
                            serde_json::json!({
                                "id": entry.id,
                                "step": entry.step,
                                "delta_summary": entry.delta_summary,
                                "message_cursor": entry.message_cursor,
                                "artifact_refs": entry.artifact_refs,
                                "ts_ms": entry.ts_ms,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "task_id": view.task_id,
                            "checkpoints": checkpoints,
                            "truncated": view.truncated,
                            "rollback": {
                                "supported": view.rollback_supported,
                                "reason": view.rollback_reason,
                            },
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/context") => {
            // 上下文读取面（FR-622／174.1）：与 TUI／GUI 同一 `load_context`，字段同源。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let budget = match query_value("budget") {
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) if parsed > 0 => parsed,
                    Ok(_) => {
                        return error_response(&WhError::invalid_state("budget 不得为 0"));
                    }
                    Err(_) => {
                        return error_response(&WhError::parse_error("budget 取值不是非负整数"));
                    }
                },
                None => whcode_app::DEFAULT_CONTEXT_BUDGET_TOKENS,
            };
            // 缓存命中（z.E.023／FR-816）：最近一次成功请求的实测锚点（单行）。读取失败与
            // “未报告”分开：前者给 cache_hit_error，后者 cache_hit 为 null 或字段为 null
            //（缺省显式，不伪造 0%）。
            let (cache_hit, cache_hit_error) = match whcode_app::panels::usage_anchor(conn) {
                Ok(view) => (
                    view.map(|anchor| {
                        serde_json::json!({
                            "provider": anchor.provider,
                            "model": anchor.model,
                            "prompt_tokens": anchor.prompt_tokens,
                            "cached_prompt_tokens": anchor.cached_prompt_tokens,
                            "hit_rate": anchor.cache_hit_rate,
                        })
                    }),
                    None,
                ),
                Err(error) => (None, Some(error.to_string())),
            };
            // 用量合计（REC-006／005）：只读投影；读取失败与“无用量”分开，不伪造零。
            let (usage, usage_error) =
                match whcode_app::usage::totals(conn, &policy, actor, session) {
                    Ok(view) => (
                        Some(serde_json::json!({
                            "turns": view.turns,
                            "model_requests": view.model_requests,
                            "tool_calls": view.tool_calls,
                            "input_tokens": view.input_tokens,
                            "output_tokens": view.output_tokens,
                            "cached_prompt_tokens": view.cached_prompt_tokens,
                        })),
                        None,
                    ),
                    Err(error) => (None, Some(error.to_string())),
                };
            match whcode_app::load_context(conn, &policy, actor, session, budget) {
                Ok(window) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "budget_tokens": budget,
                        "consumed_budget": window.consumed_budget,
                        "items": window.items.iter().map(|item| serde_json::json!({
                            "id": item.id,
                            "role": item.role,
                            "content_ref": item.content_ref,
                            "token_count": item.token_count,
                            "ts_us": item.ts_us,
                        })).collect::<Vec<_>>(),
                        "sources": window.sources,
                        "truncated_reason": window.truncated_reason,
                        "cache_hit": cache_hit,
                        "cache_hit_error": cache_hit_error,
                        "usage": usage,
                        "usage_error": usage_error,
                        "next_cursor": window.next_cursor.map(|cursor| serde_json::json!({
                            "ts_us": cursor.ts_us,
                            "id": cursor.id,
                        })),
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/usage") => {
            // 用量事实（REC-006／005 增量二）：只读视图聚合，四端同源
            // （`whcode_app::usage::usage_report`，SQL 只在 store）；limit 由 store 侧
            // 钳制到 `MAX_USAGE_ROWS`，会话不存在返回零报告而非错误。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let limit = match query_value("limit") {
                None => whcode_app::usage::DEFAULT_USAGE_TURNS,
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) => parsed,
                    Err(_) => {
                        return error_response(&WhError::parse_error("limit 取值不是非负整数"));
                    }
                },
            };
            match whcode_app::usage::usage_report(conn, &policy, actor, session, limit) {
                Ok(report) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": report.session_id,
                        "totals": {
                            "turns": report.totals.turns,
                            "model_requests": report.totals.model_requests,
                            "tool_calls": report.totals.tool_calls,
                            "input_tokens": report.totals.input_tokens,
                            "output_tokens": report.totals.output_tokens,
                            "cached_prompt_tokens": report.totals.cached_prompt_tokens,
                        },
                        "turns": report.turns.iter().map(|turn| serde_json::json!({
                            "turn_id": turn.turn_id,
                            "status": turn.status,
                            "termination_reason": turn.termination_reason,
                            "iterations": turn.iterations,
                            "model_requests": turn.model_requests,
                            "tool_calls": turn.tool_calls,
                            "input_tokens": turn.input_tokens,
                            "output_tokens": turn.output_tokens,
                            "cached_prompt_tokens": turn.cached_prompt_tokens,
                            "started_at_us": turn.started_at_us,
                            "completed_at_us": turn.completed_at_us,
                        })).collect::<Vec<_>>(),
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/diff") => {
            // diff 预览（FR-622／174.2）：与 TUI／GUI 同一 converge_differences 路径，
            // 有界 ≤200 行 + truncated 标记；未选会话与数据源失败按错误语义区分。
            // 折叠（T446／FR-817）：`expanded` 缺省折叠；`folded` 复用 app 同一口径
            // （`whcode_app::diff_fold`），与 GUI diff 视图同语义——变更行全留、
            // 上下文只留变更前后与首尾若干行，其余连续上下文折叠为计数行。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let expanded = matches!(query_value("expanded"), Some("1" | "true"));
            match whcode_app::overview::converge_differences(conn, &policy, actor, session) {
                Ok(view) => {
                    let folded =
                        whcode_app::diff_fold::fold_diff_lines(&view.differences, expanded)
                            .iter()
                            .map(|row| match row {
                                whcode_app::diff_fold::DiffRenderRow::Line { marker, text } => {
                                    serde_json::json!({ "marker": marker, "text": text })
                                }
                                whcode_app::diff_fold::DiffRenderRow::Folded(count) => {
                                    serde_json::json!({ "folded": count })
                                }
                            })
                            .collect::<Vec<_>>();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": view.session_id,
                            "task_count": view.task_count,
                            "pass_count": view.pass_count,
                            "fail_count": view.fail_count,
                            "not_tested_count": view.not_tested_count,
                            "truncated": view.truncated,
                            "expanded": expanded,
                            "differences": view.differences.iter().map(|line| serde_json::json!({
                                "marker": line.marker,
                                "text": line.text,
                            })).collect::<Vec<_>>(),
                            "folded": folded,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/automation") => {
            // 定时任务只读列表（T450／FR-821）：与 CUI `automation list` 同口径，纯读
            // `whcode_app::automation::load`（不写不调度）。空工作区返回 `{"tasks":[],"count":0}`
            // （FR-622“正确的空”，非错误）。surface `automation.list` 复用 `session.read` 能力；
            // 本读面经 `show_session` 做会话存在性＋能力鉴权（与相邻只读端点同口径），
            // 任务数据本身为工作区级、不随会话过滤。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            if let Err(error) = whcode_app::show_session(conn, &policy, actor, session) {
                return error_response(&error);
            }
            match whcode_app::automation::load(conn) {
                Ok(scheduler) => {
                    let tasks: Vec<serde_json::Value> = scheduler
                        .tasks()
                        .iter()
                        .map(|task| {
                            let spec = &task.spec;
                            serde_json::json!({
                                "id": spec.id,
                                "enabled": task.enabled,
                                "interval_ms": spec.interval_ms,
                                "first_run_ms": spec.first_run_ms,
                                "idle_only": spec.idle_only,
                                "max_retries": spec.max_retries,
                                "last_slot": task.last_slot,
                                "attempts": task.attempts,
                                "has_prompt": !spec.prompt.is_empty(),
                            })
                        })
                        .collect();
                    let count = tasks.len();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "tasks": tasks,
                            "count": count,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events/export") => {
            // 事件导出（FR-205／174.3）：复用 `events_export` 与 CUI 同一口径；
            // JSONL 首行注明追踪级别与脱敏策略（不引 CUI crate，本地渲染同形输出）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let after = query_value("after")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            let format = query_value("format").unwrap_or("json");
            if format != "json" && format != "jsonl" {
                return error_response(&WhError::parse_error("format 仅支持 json 与 jsonl"));
            }
            let limit = match query_value("limit") {
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) if (1..=1000).contains(&parsed) => parsed,
                    Ok(_) => {
                        return error_response(&WhError::invalid_state(
                            "limit 须在 1..=1000（有界导出）",
                        ));
                    }
                    Err(_) => {
                        return error_response(&WhError::parse_error("limit 取值不是非负整数"));
                    }
                },
                None => 1000,
            };
            match whcode_app::events_export(
                conn,
                &policy,
                actor,
                session,
                after,
                limit,
                TraceLevel::default(),
            ) {
                Ok(export) => {
                    if format == "jsonl" {
                        let header = serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": export.session_id,
                            "trace_level": export.trace_level,
                            "redacted": export.redacted,
                            "integrity": export.integrity.to_json(),
                            "count": export.events.len(),
                        });
                        let mut lines = vec![header.to_string()];
                        for event in &export.events {
                            match serde_json::to_string(event) {
                                Ok(line) => lines.push(line),
                                Err(err) => {
                                    return error_response(&WhError::parse_error(format!(
                                        "事件序列化失败：{err}"
                                    )));
                                }
                            }
                        }
                        HttpResponse {
                            status: 200,
                            headers: vec![(
                                "content-type".to_string(),
                                "application/x-ndjson".to_string(),
                            )],
                            body: lines.join("\n").into_bytes(),
                        }
                    } else {
                        HttpResponse::json(200, &serde_json::to_value(&export).unwrap_or_default())
                    }
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/i18n") => {
            // 文本层下发（FR-615，批次 3）：locale 参数优先，其次 Accept-Language。
            let locale = query_value("locale")
                .map(str::trim)
                .filter(|locale| !locale.is_empty())
                .map(str::to_string)
                .or_else(|| preferred_locale(request))
                .unwrap_or_else(|| default_locale.to_string());
            let texts = whcode_domain::i18n::I18n::load(
                &locale,
                whcode_domain::i18n::LocaleSource::Explicit,
            );
            HttpResponse::json(
                200,
                &serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "locale": texts.locale,
                    "rtl": whcode_domain::i18n::is_rtl_locale(&texts.locale),
                    "entries": texts.entries(),
                }),
            )
        }
        (Method::Get, "/ws") => {
            // WebSocket 升级：Origin 校验（安全层已做）+ Sec-WebSocket-Key。
            let Some(key) = request.header("sec-websocket-key") else {
                return error_response(&WhError::invalid_state(
                    "WebSocket 升级缺 Sec-WebSocket-Key（RFC 6455）",
                ));
            };
            HttpResponse::websocket_upgrade(&ws::accept_key(key))
        }
        (Method::Post, "/api/sessions/new") => {
            // 会话创建（FR-101/609）：与 CUI `session new` 同一应用服务。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let title = match body_str(&body, "title") {
                Ok(title) => title,
                Err(error) => return error_response(&error),
            };
            let model = body
                .get("model")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionNew {
                    title: title.to_string(),
                    model,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => {
                    // ADR-120 §7：会话创建成功后触发 `session_start` Hook（受限、失败隔离、
                    // 不阻塞创建结果）。无工作区根即跳过（不伪造执行，与 turn 级同口径）。
                    if let Some(workspace) = workspace_root {
                        whcode_app::hooks::dispatch_session_lifecycle(
                            workspace,
                            conn,
                            actor,
                            whcode_app::hooks::HookEvent::SessionStart,
                        );
                    }
                    HttpResponse::json(
                        201,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session": whcode_app::session_value(&row),
                        }),
                    )
                }
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/rename") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(title)) = (body_str(&body, "session"), body_str(&body, "title"))
            else {
                return error_response(&WhError::invalid_state("缺 session 或 title 参数"));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionRename {
                    session_id: session.to_string(),
                    title: title.to_string(),
                    now_ms: now_ms().unwrap_or(0),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/read") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(read)) = (body_str(&body, "session"), body_bool(&body, "read"))
            else {
                return error_response(&WhError::invalid_state(
                    "缺 session 参数或 read 不是布尔值",
                ));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionReadMark {
                    session_id: session.to_string(),
                    read,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/draft") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            // `body` 缺失按空草稿处理：空串即清空（显式动作，见 T442）。
            let draft = body
                .get("body")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::DraftSave {
                    session_id: session.to_string(),
                    body: draft.to_string(),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Draft { .. }) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": session,
                        "present": !draft.is_empty(),
                        "limit": whcode_app::MAX_DRAFT_BYTES,
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Draft")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/draft/load") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::DraftLoad {
                    session_id: session.to_string(),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Draft { body, .. }) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": session,
                        "body": body,
                        "present": body.is_some(),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Draft")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/archive") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(archived)) =
                (body_str(&body, "session"), body_bool(&body, "archived"))
            else {
                return error_response(&WhError::invalid_state(
                    "缺 session 参数或 archived 不是布尔值",
                ));
            };
            // 契约 §2-1 破坏族：默认只预览（confirm 缺失/false），显式 true 才执行（ADR-038）。
            let confirm = body
                .get("confirm")
                .map(|_| body_bool(&body, "confirm"))
                .transpose();
            let confirm = match confirm {
                Ok(confirm) => confirm.unwrap_or(false),
                Err(error) => return error_response(&error),
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            if !confirm {
                return match whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionArchive {
                        session_id: session.to_string(),
                        archived,
                        confirm: false,
                        now_ms: now,
                    },
                ) {
                    Ok(whcode_app::CommandOutcome::SessionArchivePreview {
                        session: row,
                        target_archived,
                    }) => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": true,
                            "session": session,
                            "current_archived": row.archived,
                            "archived": target_archived,
                            "changed": row.archived != target_archived,
                        }),
                    ),
                    Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为归档预览")),
                    Err(error) => error_response(&error),
                };
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionArchive {
                    session_id: session.to_string(),
                    archived,
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => {
                    // ADR-120 §7：归档（`archived=true`）成功后触发 `session_end` Hook
                    // （受限、失败隔离、不阻塞归档结果）；取消归档（`archived=false`）不是
                    // 会话结束，不触发。无工作区根即跳过（不伪造执行）。
                    if archived && let Some(workspace) = workspace_root {
                        whcode_app::hooks::dispatch_session_lifecycle(
                            workspace,
                            conn,
                            actor,
                            whcode_app::hooks::HookEvent::SessionEnd,
                        );
                    }
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session": whcode_app::session_value(&row),
                        }),
                    )
                }
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/delete") => {
            // 破坏性命令：默认只预览（confirm 缺失/false），显式 true 才执行（§8.1）。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let confirm = body
                .get("confirm")
                .map(|_| body_bool(&body, "confirm"))
                .transpose();
            let confirm = match confirm {
                Ok(confirm) => confirm.unwrap_or(false),
                Err(error) => return error_response(&error),
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            // 用户点名删除 + confirm：不套用 TTL 活跃窗口（口径在门面统一，FR-623）。
            if !confirm {
                return match whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionDelete {
                        session_id: session.to_string(),
                        confirm: false,
                        now_ms: now,
                    },
                ) {
                    Ok(whcode_app::CommandOutcome::SessionDeletePreview(preview)) => {
                        HttpResponse::json(
                            200,
                            &serde_json::json!({
                                "schema_version": whcode_domain::SCHEMA_VERSION,
                                "dry_run": true,
                                "session": session,
                                "selected_sessions": preview.selected_sessions,
                                "skipped_protected": preview.skipped_protected,
                                "counts": whcode_app::purge_counts_value(&preview.counts),
                            }),
                        )
                    }
                    Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为删除预览")),
                    Err(error) => error_response(&error),
                };
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionDelete {
                    session_id: session.to_string(),
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::SessionDeleted(result)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": false,
                        "deleted_sessions": result.deleted_sessions,
                        "skipped_protected": result.skipped_protected,
                        "deleted": whcode_app::purge_counts_value(&result.deleted),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为删除结果")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/fork") => {
            // 会话分叉（T391／FR-769／ADR-065）：经门面执行，与 CUI/TUI 同一入口。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let at_seq = body
                    .get("at_seq")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| WhError::invalid_state("分叉请求体需要整数字段 at_seq"))?;
                let title = body
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                let now = now_ms()?;
                let outcome = whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionFork {
                        source_session: session,
                        at_seq,
                        title,
                        now_ms: now,
                    },
                )?;
                let whcode_app::CommandOutcome::SessionForked(fork) = outcome else {
                    return Err(WhError::internal("门面返回形状不符：应为 SessionForked"));
                };
                Ok(HttpResponse::json(
                    201,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&fork.session),
                        "source_session": fork.source_session,
                        "forked_at_seq": fork.forked_at_seq,
                        "inherited_events": fork.inherited_events,
                        "inherited_messages": fork.inherited_messages,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/switch") => {
            // 会话切换（T391／FR-102）：有界加载——元数据＋概览＋活跃尾部计数＋游标。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let view = whcode_app::session::switch_session(conn, &policy, actor, &session)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&view.session),
                        "overview": view.overview.as_ref().map(|overview| serde_json::json!({
                            "total": overview.total,
                            "done": overview.done,
                            "blocked": overview.blocked,
                            "refreshed_at_us": overview.refreshed_at_us,
                        })),
                        "tail_count": view.tail.len(),
                        "tail_complete": view.tail_complete,
                        "event_cursor": view.event_cursor,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/plan") => {
            // 两段式分享（T474／FR-844）：缺省只预检，材料计数＋降级摘要＋确认令牌，不写盘。
            match json_body(request)
                .and_then(|body| share_plan_response(conn, &policy, actor, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/export") => {
            // 带确认令牌才写盘；`out` 必须是工作区相对路径（拒绝绝对路径与 .. 越界）。
            match json_body(request)
                .and_then(|body| share_export_response(conn, &policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/revoke/plan") => {
            // 撤销预检：只校验分享包并给令牌，不删除。
            match json_body(request)
                .and_then(|body| share_revoke_plan_response(&policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/revoke") => {
            // 带确认令牌才删除；只接受通过分享包格式与自校验和校验的文件。
            match json_body(request)
                .and_then(|body| share_revoke_response(&policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/tasks/retry") | (Method::Post, "/api/tasks/abort") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(task) = body_str(&body, "task") else {
                return error_response(&WhError::invalid_state("缺 task 参数"));
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            let command = if route == "/api/tasks/retry" {
                whcode_app::FrontendCommand::TaskRetry {
                    task_id: task.to_string(),
                    now_ms: now,
                }
            } else {
                whcode_app::FrontendCommand::TaskAbort {
                    task_id: task.to_string(),
                    now_ms: now,
                }
            };
            match whcode_app::execute_command(conn, &policy, actor, &command) {
                Ok(whcode_app::CommandOutcome::Task(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "task": whcode_app::task_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Task")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/purge") => {
            // 清理（FR-204/508/509）：默认预览，`confirm=true` 才执行；审计与保护在 store。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let before_ms = match body_i64(&body, "before_ms") {
                Ok(before_ms) => before_ms,
                Err(error) => return error_response(&error),
            };
            let confirm = body
                .get("confirm")
                .map(|_| body_bool(&body, "confirm"))
                .transpose();
            let confirm = match confirm {
                Ok(confirm) => confirm.unwrap_or(false),
                Err(error) => return error_response(&error),
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            let preview = match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::PurgePreview {
                    before_ms,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::PurgePreview(preview)) => preview,
                Ok(_) => {
                    return error_response(&WhError::internal("门面返回形状不符：应为清理预览"));
                }
                Err(error) => return error_response(&error),
            };
            if !confirm {
                return HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": true,
                        "cutoff_ms": preview.cutoff_ms,
                        "selected_sessions": preview.selected_sessions,
                        "skipped_protected": preview.skipped_protected,
                        "counts": whcode_app::purge_counts_value(&preview.counts),
                    }),
                );
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::PurgeExecute {
                    before_ms,
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::PurgeExecuted(result)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": false,
                        "deleted_sessions": result.deleted_sessions,
                        "skipped_protected": result.skipped_protected,
                        "deleted": whcode_app::purge_counts_value(&result.deleted),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为清理结果")),
                Err(error) => error_response(&error),
            }
        }
        // ── 证书库设置（FR-626／627、ADR-040 决策 4；T190） ────────────────
        // 读面判 `settings.cert.read`、写面判 `settings.cert.write`；私钥只进不出
        // （任何响应都不含私钥内容）。写操作的请求体在解析前按 `CERT_JSON_MAX_BYTES` 拒绝。
        (Method::Get, "/api/certs") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let now = now_ms()?;
                let status = cert::status(cert.paths, now)?;
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/modes") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                if body.get("outbound").is_none() && body.get("inbound").is_none() {
                    return Err(WhError::invalid_state(
                        "至少需要 outbound 或 inbound 之一（builtin／system；\
                         builtin／external／off）",
                    ));
                }
                let current = cert::load_settings(cert.paths)?;
                let outbound = match body.get("outbound") {
                    Some(value) => TrustMode::parse(value.as_str().ok_or_else(|| {
                        WhError::parse_error("outbound 必须是字符串 builtin 或 system")
                    })?)?,
                    None => current.outbound,
                };
                let inbound = match body.get("inbound") {
                    Some(value) => InboundMode::parse(value.as_str().ok_or_else(|| {
                        WhError::parse_error("inbound 必须是字符串 builtin、external 或 off")
                    })?)?,
                    None => current.inbound,
                };
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let next = cert::update_settings(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    TlsSettings {
                        outbound,
                        inbound,
                        ..current
                    },
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                Ok(apply_restart(next, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/certs/ca") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let Some(kind) = request.query("kind") else {
                    return Err(WhError::invalid_state("缺 kind 参数（builtin／extra）"));
                };
                let kind = parse_ca_kind(kind.trim())?;
                let report = cert::describe_ca(cert.paths, kind)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "kind": kind.as_str(),
                    "pem": report.pem,
                    "cert_count": report.cert_count,
                    "sha256": report.sha256,
                    "modified": report.modified,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/ca") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let kind = body_ca_kind(&body)?;
                let pem = body
                    .get("pem")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        WhError::invalid_state("缺 pem 参数（字符串；extra 可为空串）")
                    })?;
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let status = cert::write_ca(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    kind,
                    pem,
                    confirm,
                    now,
                )?;
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/ca/reset") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let kind = match body.get("kind") {
                    Some(_) => body_ca_kind(&body)?,
                    None => CaKind::Builtin,
                };
                // `confirm` 接受但不强制：恢复内置资产／清空追加证书不是降档动作
                // （ADR-040 决策 4 只要求入站 off、空内置根与外部私钥确认）。
                let _confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let status = cert::reset_ca(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    kind,
                    now,
                )?;
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/certs/server") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let now = now_ms()?;
                let status = cert::status(cert.paths, now)?;
                // 无证书材料不是错误：`cert_pem = null`，页面据此提示上传。
                let cert_pem = match cert::read_server_material(cert.paths) {
                    Ok(material) => Some(material.cert_pem),
                    Err(error) => {
                        let present =
                            cert.paths.server_cert().is_file() || cert.paths.server_key().is_file();
                        if present {
                            return Err(error);
                        }
                        None
                    }
                };
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "inbound": status.inbound,
                    "cert_pem": cert_pem,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/server") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let cert_pem = body
                    .get("cert_pem")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| WhError::invalid_state("缺 cert_pem 参数（PEM 证书链）"))?;
                let key_pem = body
                    .get("key_pem")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| WhError::invalid_state("缺 key_pem 参数（未加密 PEM 私钥）"))?;
                let confirm = optional_confirm(&body)?;
                // 先校验再做任何写入：不匹配的证书与私钥不留下半完成状态。
                cert::validate_server_pair(cert_pem, key_pem)?;
                let now = now_ms()?;
                let next = cert::write_server_cert(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    cert_pem,
                    key_pem,
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                let current = cert::load_settings(cert.paths)?;
                let status = if current.inbound == InboundMode::External {
                    next
                } else {
                    cert::update_settings(
                        conn,
                        cert.paths,
                        &policy,
                        actor,
                        &cert::StoreAudit,
                        TlsSettings {
                            inbound: InboundMode::External,
                            ..current
                        },
                        confirm,
                        now,
                    )
                    .map_err(|err| {
                        WhError::new(
                            err.code,
                            format!(
                                "{}；服务端证书材料已保存，但入站档位未切换到 external：\
                                 请重试把 inbound 设为 external（材料无需重新上传）",
                                err.message
                            ),
                        )
                    })?
                };
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/server/self-signed") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                // 保留现有 SAN 并合并默认 SAN（`localhost`／`127.0.0.1`／`::1`／本机名）。
                let mut required_sans = cert::status(cert.paths, now)?.inbound.sans;
                for san in cert::default_sans() {
                    if !required_sans.contains(&san) {
                        required_sans.push(san);
                    }
                }
                let next = cert::regenerate_server_cert(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    &required_sans,
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                let current = cert::load_settings(cert.paths)?;
                let status = if current.inbound == InboundMode::Builtin {
                    next
                } else {
                    cert::update_settings(
                        conn,
                        cert.paths,
                        &policy,
                        actor,
                        &cert::StoreAudit,
                        TlsSettings {
                            inbound: InboundMode::Builtin,
                            ..current
                        },
                        confirm,
                        now,
                    )
                    .map_err(|err| {
                        WhError::new(
                            err.code,
                            format!(
                                "{}；自签证书已重新生成，但入站档位未切换到 builtin：\
                                 请重试把 inbound 设为 builtin",
                                err.message
                            ),
                        )
                    })?
                };
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/verify") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let body = cert_json_body(request)?;
                let host = probe_host(body_str(&body, "host")?)?;
                let port = probe_port(&body)?;
                if is_self_probe(&host, port, cert.listen.as_ref()) {
                    return Err(WhError::invalid_state(format!(
                        "不能校验本进程自身的监听地址 {host}:{port}：serve --web 为单线程服务，\
                         校验请求处理期间无法为另一条连接推进 TLS 握手（必然超时）；\
                         请改用另一台主机或另一个服务实例作为校验目标"
                    )));
                }
                // 每次探测重新读取当前信任材料：出站 CA 变更立即生效（无需重启）。
                let material = cert::trust_material(cert.paths)?;
                let report = cert.probe.probe(&host, port, &material)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "ok": true,
                    "host": host,
                    "port": port,
                    "subject": report.subject,
                    "sans": report.sans,
                    "not_after": report.not_after,
                    "sha256": report.sha256,
                    "tls_version": report.tls_version,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/tail") => {
            // 对话尾部（T251/FR-742）：view.chat 读面（SessionRead 在 app 层判定）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::llm::conversation_tail(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(entries) => HttpResponse::json(
                    200,
                    &whcode_app::views::conversation_entries_value(&entries),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/projection") => {
            // V4 投影（T439／FR-810）：只读投影行；SessionRead 在 app 层判定。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::projection::projection_snapshot(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(snapshot) => match serde_json::to_value(&snapshot) {
                    Ok(value) => HttpResponse::json(200, &value),
                    Err(error) => {
                        error_response(&WhError::parse_error(format!("投影序列化失败：{error}")))
                    }
                },
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/projection/resync") => {
            // V4 重同步（T439／FR-810；投影 v6 的 resume／snapshot 二分，矩阵 z.L.078）：
            // 客户端带 `epoch`＋`seq` 作为 base；缺 base／epoch 不同／base 超前／超出保留窗
            // 一律回完整快照（快照永远正确）；同水位回空 resume。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let base_epoch = query_value("epoch");
            let base_seq = match query_value("seq") {
                Some(raw) => match raw.parse::<u64>() {
                    Ok(value) => Some(value),
                    Err(_) => {
                        return error_response(&WhError::parse_error("seq 必须为非负整数（u64）"));
                    }
                },
                None => None,
            };
            match whcode_app::projection::projection_snapshot(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(snapshot) => {
                    let log =
                        whcode_app::projection::ProjectionLog::from_snapshot(snapshot.clone());
                    let base = match (base_epoch, base_seq) {
                        (Some(epoch), Some(seq)) => Some((epoch, seq)),
                        _ => None,
                    };
                    let value = match log.resync(base) {
                        whcode_app::projection::ResyncPlan::ResumeEmpty => serde_json::json!({
                            "mode": "resume",
                            "epoch": snapshot.epoch,
                            "seq": snapshot.seq,
                            "deltas": [],
                        }),
                        whcode_app::projection::ResyncPlan::Resume(deltas) => serde_json::json!({
                            "mode": "resume",
                            "epoch": snapshot.epoch,
                            "seq": snapshot.seq,
                            "deltas": deltas,
                        }),
                        whcode_app::projection::ResyncPlan::Snapshot { reason } => {
                            serde_json::json!({
                                "mode": "snapshot",
                                "reason": reason,
                                "snapshot": snapshot,
                            })
                        }
                    };
                    HttpResponse::json(200, &value)
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/llm/models") => {
            // 模型目录（T286／FR-773）：只读、无网络、不含凭据与端点；选择器与 badge 的数据源。
            // 未接线／未配置剖面走结构化错误（不返回空清单冒充“没有可用模型”）。
            let Some(llm) = llm else {
                return error_response(&llm_not_wired());
            };
            match whcode_app::llm::model_catalogue(&policy, actor, llm) {
                Ok(profiles) => {
                    let profiles: Vec<serde_json::Value> = profiles
                        .iter()
                        .map(|profile| {
                            serde_json::json!({
                                "name": profile.name,
                                "protocol": profile.protocol,
                                "default_model": profile.default_model,
                                "models": profile.models.iter().map(|option| {
                                    serde_json::json!({
                                        "id": option.id,
                                        "label": option.label,
                                        "capabilities": option.capabilities,
                                        "thought_levels": option.thought_levels.iter().map(|level| {
                                            serde_json::json!({
                                                "value": level.value,
                                                "label": level.label,
                                            })
                                        }).collect::<Vec<_>>(),
                                        "thought_level_default": option.thought_level_default,
                                    })
                                }).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "profiles": profiles,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/llm/run") => {
            // 真实调用（T167）：权限、会话、剖面、凭据与流式收集都在应用层；
            // Web 只做请求体解析与信封输出。剖面注册表来自装配根（ADR-031 决策 1）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(llm) = llm else {
                    return Err(llm_not_wired());
                };
                let body = json_body(request)?;
                let attachment_ids = attachment_ids_from_body(&body)?;
                // T466／FR-836：workspace 根由 turn 按会话 cwd 解析；此处传全局根。
                let turn_request =
                    turn_request_from_body(&body, workspace_root, attachments.as_deref())?;
                let outcome = whcode_app::turn::run_turn(
                    conn,
                    &policy,
                    actor,
                    llm,
                    &turn_request,
                    now_ms()?,
                )?;
                // 附件一次性消费：turn 成功后从暂存移除（失败保留供重试）。
                if let Some(stash) = attachments.as_deref_mut() {
                    stash.remove(&turn_request.session_id, &attachment_ids);
                }
                serde_json::to_value(&outcome)
                    .map_err(|err| WhError::internal(format!("LLM 结果序列化失败：{err}")))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/attachments") => {
            // 附件上传通道（T463／ADR-128）：请求体上限 1 MiB 与附件单件上限 5 MiB 之间
            // 的桥。校验后存入进程内有界暂存，`/api/llm/run` 以 `attachment_ids` 引用。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(stash) = attachments.as_deref_mut() else {
                    return Err(WhError::invalid_state(
                        "附件上传未接线：装配根未注入附件暂存（仅 serve 进程内提供）",
                    ));
                };
                let body = json_body(request)?;
                let session = body_str(&body, "session")?;
                // 会话必须存在且在调用方权限内——不把附件存给不存在的会话。
                whcode_app::session::show_session(conn, &policy, actor, session)?;
                let name = body_str(&body, "name")?;
                let data = body_str(&body, "data_base64")?;
                let bytes = whcode_app::attachments::decode_upload_base64(data)?;
                let attachment_id = stash.insert(session, name, bytes)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "attachment_id": attachment_id,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/llm/cancel") => {
            // 取消（T167）：标记文件对同机跨进程生效；Web 单线程服务无法在同请求内互相取消。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(llm) = llm else {
                    return Err(llm_not_wired());
                };
                let body = json_body(request)?;
                let request_id = body_str(&body, "request_id")?;
                let outcome = whcode_app::llm::cancel(&policy, actor, llm, request_id)?;
                serde_json::to_value(&outcome)
                    .map_err(|err| WhError::internal(format!("取消失败结果序列化失败：{err}")))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}

/// 取可选的非空字符串字段（缺失／空白返回 `None`，不把空串当有效覆盖）。
pub fn optional_body_str<'a>(body: &'a serde_json::Value, field: &str) -> Option<&'a str> {
    body.get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 从请求体构造 turn 请求（`/api/llm/run` 与 serve 工作线程拦截共用，ADR-058 §2.7）。
///
/// 单一构造器的目的：两条入口（同步路由与工作线程拦截）字段完全同形，分开各写一份
/// 会在后续加字段时漂移。三必填（session/provider/prompt）缺失或空白即
/// `invalid_state`；可选项缺省保持 `None`；`iterations_limit`/`budget_tokens` 在请求
/// 面固定为 `None`（只可调低，默认值取引擎常量）。
///
/// `attachment_ids`（T463／ADR-128）为附件暂存中的 ID 列表：`stash` 为 `None` 时显式
/// 拒绝（上传通道未接线），不静默丢弃附件。
///
/// # Errors
///
/// 必填缺失、`attachment_ids` 形状非法或附件不存在／已过期时返回结构化错误。
pub fn turn_request_from_body(
    body: &serde_json::Value,
    workspace_root: Option<&std::path::Path>,
    stash: Option<&crate::attachments::AttachmentStash>,
) -> Result<whcode_app::turn::TurnRequest, WhError> {
    let session = body_str(body, "session")?;
    let attachments = match attachment_ids_from_body(body)? {
        ids if ids.is_empty() => Vec::new(),
        ids => {
            let stash = stash.ok_or_else(|| {
                WhError::invalid_state(
                    "请求带附件但附件暂存未接线：请经 serve 的 POST /api/attachments 上传",
                )
            })?;
            stash.resolve(session, &ids)?
        }
    };
    Ok(whcode_app::turn::TurnRequest {
        session_id: session.to_string(),
        provider: body_str(body, "provider")?.to_string(),
        prompt: body_str(body, "prompt")?.to_string(),
        model: optional_body_str(body, "model").map(str::to_string),
        max_tokens: body.get("max_tokens").and_then(serde_json::Value::as_u64),
        thinking_level: optional_body_str(body, "thinking_level").map(str::to_string),
        request_id: optional_body_str(body, "request_id").map(str::to_string),
        iterations_limit: None,
        budget_tokens: None,
        workspace_root: workspace_root.map(std::path::Path::to_path_buf),
        depth: 0,
        steer: None,
        attachments,
        // z.A.001：客户端身份只认请求体显式携带的 `clientId`，原样校验透传；
        // 连接级身份（ClientId(u64)）与地址／User-Agent 一律不代填。
        client_id: match body.get("clientId").and_then(serde_json::Value::as_str) {
            Some(raw) => Some(InputClientId::parse(raw)?),
            None => None,
        },
        // z.B.012：工具搜索由请求体显式开启（缺省关闭，与上游 CLI 缺省 off 一致）。
        tool_search: body
            .get("toolSearch")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        // z.A.001／FR-810：编辑重发的替换类型（普通发送缺席，不伪造编辑来源）。
        replacement_kind: replacement_kind_from_body(body)?,
    })
}

/// 解析编辑重发的替换类型（z.A.001／FR-810）。
///
/// 显式 `replacementKind` 优先；旧客户端只带 `editOriginalKind` 时按 4.2.0 兼容规则
/// 解析（bare Goal objective 保持 Goal）。非文本意图由 serve 的意图分派执行；本构造器
/// 在分派接线前对非文本值显式拒绝（不把命令文本当提示词运行，也不伪造已执行）。
fn replacement_kind_from_body(
    body: &serde_json::Value,
) -> Result<Option<whcode_app::intent::ReplacementInputKind>, WhError> {
    use whcode_app::intent::{OriginalInputKind, ReplacementInputKind, resolve_replacement_kind};
    let kind = if let Some(value) = body.get("replacementKind") {
        let raw = value
            .as_str()
            .ok_or_else(|| WhError::parse_error("replacementKind 必须是字符串"))?;
        ReplacementInputKind::parse(raw)
            .ok_or_else(|| WhError::parse_error(format!("未知 replacementKind：{raw}")))?
    } else if let Some(value) = body.get("editOriginalKind") {
        let raw = value
            .as_str()
            .ok_or_else(|| WhError::parse_error("editOriginalKind 必须是字符串"))?;
        let original = OriginalInputKind::parse(raw)
            .ok_or_else(|| WhError::parse_error(format!("未知 editOriginalKind：{raw}")))?;
        resolve_replacement_kind(body_str(body, "prompt")?, None, original)
    } else {
        return Ok(None);
    };
    // 非文本意图由 serve 的意图分派执行（Goal 走命令面、压缩走手动压缩、
    // 副会话选区派生）；本构造器只负责解析与透传，不在这里拒绝。
    Ok(Some(kind))
}

/// 取可选 `attachment_ids`（附件暂存 ID 数组；缺失即空，形状非法即显式拒绝）。
///
/// `pub` 供 serve 工作线程拦截路径复用（与 `turn_request_from_body` 同一构造口径）。
pub fn attachment_ids_from_body(body: &serde_json::Value) -> Result<Vec<String>, WhError> {
    let Some(value) = body.get("attachment_ids") else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| WhError::parse_error("attachment_ids 必须是字符串数组"))?;
    array
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .ok_or_else(|| WhError::parse_error("attachment_ids 项必须是非空字符串"))
        })
        .collect()
}

/// 装配根未注入 LLM 上下文时的结构化错误（不伪装成功，也不以 404 掩盖已登记能力）。
fn llm_not_wired() -> WhError {
    WhError::invalid_state(
        "LLM 面未接线：装配根未注入 LLM 上下文；请设置 WHCODE_LLM_PROFILES（仓库外剖面 JSON）\
         后重启 serve --web（ADR-031：无剖面即无请求，默认离线）",
    )
}

use whcode_domain::TraceLevel;

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::actor_with_all_capabilities;

    const TEST_MIGRATIONS: &str = concat!(
        include_str!("../../whcode-store/migrations/0001_initial.sql"),
        include_str!("../../whcode-store/migrations/0002_event_trace_indexes.sql"),
        include_str!("../../whcode-store/migrations/0003_query_indexes.sql"),
        include_str!("../../whcode-store/migrations/0004_session_id_sequence.sql"),
        include_str!("../../whcode-store/migrations/0005_session_stage.sql"),
        include_str!("../../whcode-store/migrations/0006_events_variant.sql"),
        // 0007：JSON 语义列转 VARIANT（ADR-036）。测试 schema 必须与生产同构，
        // 否则 checkpoints.delta_json 仍是文本列、CAST(... AS JSON)::VARIANT 退化为
        // 结构体文本（2026-11-07 实测）。
        include_str!("../../whcode-store/migrations/0007_json_variant.sql"),
        // v8—v11：usage 锚点、审批规则、会话分叉、文件前像（与生产 schema 同构，
        // 否则新路由在测试里读不到对应表）。
        include_str!("../../whcode-store/migrations/0008_usage_anchor.sql"),
        include_str!("../../whcode-store/migrations/0009_approval_rules.sql"),
        include_str!("../../whcode-store/migrations/0010_session_fork.sql"),
        include_str!("../../whcode-store/migrations/0011_file_preimages.sql"),
        // v12—v13：发现台账与 webhook 投递（台账路由要读 findings；schema 必须与生产同构）。
        include_str!("../../whcode-store/migrations/0012_findings.sql"),
        include_str!("../../whcode-store/migrations/0013_webhook_deliveries.sql"),
        // v14：学习捕获台账（FR-794／ADR-084：findings 加列＋interventions 建表；
        // 台账路由读 interventions，schema 必须与生产同构）。
        include_str!("../../whcode-store/migrations/0014_learning_capture.sql"),
        // v15：充分性计算报告（FR-795／ADR-085：`GET /api/coherence` 读 coherence_runs）。
        include_str!("../../whcode-store/migrations/0015_coherence_runs.sql"),
        // v16（T389）：messages 工具链路两列——MESSAGE_COLUMNS 引用，schema 必须同构。
        include_str!("../../whcode-store/migrations/0016_messages_tool_linkage.sql"),
        // v19（T442）：sessions.pinned；读取列包含该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0019_sessions_pinned.sql"),
        include_str!("../../whcode-store/migrations/0020_sessions_read_cursor.sql"),
        include_str!("../../whcode-store/migrations/0021_session_drafts.sql"),
        include_str!("../../whcode-store/migrations/0022_gui_layout.sql"),
        // v23（T450／FR-821）：automation_tasks；v24 增 prompt 列——自动化只读端点夹具。
        include_str!("../../whcode-store/migrations/0023_automation_tasks.sql"),
        include_str!("../../whcode-store/migrations/0024_automation_prompt.sql"),
        // v26（T466／FR-836）：sessions.cwd；读取列包含该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0026_session_cwd.sql"),
        include_str!("../../whcode-store/migrations/0027_events_client_id.sql"),
        // v50（z.A.005／FR-810）：Prompt Snapshot 表。`/api/purge` 的 counts 必报此表，
        // 夹具缺表会让清理端点测试直接失败。
        include_str!("../../whcode-store/migrations/0050_session_prompt_snapshot.sql"),
        // v51（z.A.001／FR-810）：sessions.parent_session_id；会话查询读该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0051_session_parent.sql"),
        // v52（z.E.023／FR-816）：usage_anchor.cached_prompt_tokens；/api/context 读该列。
        include_str!("../../whcode-store/migrations/0052_usage_anchor_cache.sql"),
        // v53（REC-006／005）：用量三事实视图；用量面板读它，夹具须与真实 schema 连续。
        include_str!("../../whcode-store/migrations/0053_usage_facts.sql"),
    );

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(TEST_MIGRATIONS).expect("迁移");
        conn
    }

    fn request(method: Method, path: &str, auth: bool) -> HttpRequest {
        let mut headers = vec![("origin".to_string(), "http://127.0.0.1".to_string())];
        if auth {
            headers.push(("authorization".to_string(), "Bearer tok".to_string()));
        }
        HttpRequest {
            method,
            path: path.to_string(),
            headers,
            body: Vec::new(),
        }
    }

    fn method_with_json(method: Method, path: &str, body: &serde_json::Value) -> HttpRequest {
        let mut request = request(method, path, false);
        request.body = serde_json::to_vec(body).expect("JSON 请求体");
        request
            .headers
            .push(("content-type".to_string(), "application/json".to_string()));
        request
    }

    /// 任务视图路由（批次 1）：会话范围与工作区级总览均可用（FR-103）。
    /// 文本层路由（FR-615）：locale 参数与 Accept-Language；未知 locale 回退 en；RTL 判定。
    #[test]
    fn i18n_route_serves_entries_and_rtl_flag() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let req = request(Method::Get, "/api/i18n?locale=en", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["locale"], "en");
        assert_eq!(body["rtl"], false);
        assert_eq!(body["entries"]["web.tab.tasks"], "Tasks");
        assert_eq!(body["entries"]["view.sessions"], "Sessions");

        // 阿拉伯语：rtl=true（文本回退 en——未提供阿语目录，不伪造翻译）。
        let req = request(Method::Get, "/api/i18n?locale=ar", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["rtl"], true);

        // Accept-Language 回退（无 locale 参数）。
        let mut req = request(Method::Get, "/api/i18n", false);
        req.headers
            .push(("accept-language".into(), "en-US,en;q=0.9".into()));
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["entries"]["web.conn.connected"], "Connected");
    }

    /// 模型目录路由（T286／FR-773）：装配根未接线时显式报错（不退化为空清单或 404），
    /// 让前端能区分“没有模型目录”与“默认离线”。
    #[test]
    fn llm_models_route_reports_unwired_explicitly() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let req = request(Method::Get, "/api/llm/models", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(
            response.status, 400,
            "未接线剖面＝invalid_state；不得 404，也不得返回空 profiles"
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["code"], "invalid_state");
        assert!(
            body["message"]
                .as_str()
                .is_some_and(|message| message.contains("LLM")),
            "错误须可操作：{body}"
        );
    }

    /// T394：spec.* 五命令路由——converge 只读计算；validate/next 需工作区根
    /// （未注入显式 400）；next 缺体 400；force-advance 正向落审计。
    /// T391：fork／switch／events.show／restore 四条新路由的正负路径。
    #[test]
    fn parity_routes_fork_switch_events_show_restore() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");

        // 建源会话（经既有门面路由）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/sessions/new",
                &serde_json::json!({ "title": "分叉源" }),
            ),
            &actor,
        );
        assert_eq!(response.status, 201);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        let source = body["session"]["id"]
            .as_str()
            .expect("源会话 ID")
            .to_string();

        // fork：201 + 继承零事件；缺 at_seq 拒绝（参数校验不静默）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/sessions/fork",
                &serde_json::json!({ "session": source, "at_seq": 0 }),
            ),
            &actor,
        );
        assert_eq!(response.status, 201);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["source_session"], source.as_str());
        assert_eq!(body["inherited_events"], 0);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/sessions/fork",
                &serde_json::json!({ "session": source }),
            ),
            &actor,
        );
        assert_eq!(response.status, 400, "缺 at_seq 必须拒绝");

        // switch：200 有界加载；不存在会话 404。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/sessions/switch",
                &serde_json::json!({ "session": source }),
            ),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["session"]["id"], source.as_str());
        assert_eq!(body["tail_count"], 0);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/sessions/switch",
                &serde_json::json!({ "session": "S-404" }),
            ),
            &actor,
        );
        assert_eq!(response.status, 404);

        // events/show：200 单事件（log_only）；缺 id 400；不存在 404。
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', ?, NULL, NULL, NULL, 'StreamingChunk',
                     CAST('{}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
            duckdb::params![source],
        )
        .expect("播种事件");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/events/show?id=E-1", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["event"]["id"], "E-1");
        assert_eq!(body["state"], "log_only");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/events/show", false),
            &actor,
        );
        assert_eq!(response.status, 400, "缺 id 必须拒绝");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/events/show?id=E-404", false),
            &actor,
        );
        assert_eq!(response.status, 404);

        // restore：预览缺工作区路径显式拒绝；有工作区时无前像 404。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/preimages/restore",
                &serde_json::json!({ "session": source, "exec_id": "TX-1" }),
            ),
            &actor,
        );
        assert_eq!(response.status, 400, "未注入 workspace_root 必须显式拒绝");
        let temp = std::env::temp_dir().join("whcode-web-restore-test");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let temp_checked = temp.display().to_string();
        if temp_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let temp = std::path::PathBuf::from(temp_checked);
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).expect("临时工作区");
        let response = handle_request_with_llm(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(
                Method::Post,
                "/api/preimages/restore",
                &serde_json::json!({ "session": source, "exec_id": "TX-404" }),
            ),
            &actor,
            None,
            "zh-CN",
            None,
            None,
            Some(&temp),
            None,
        );
        assert_eq!(response.status, 404, "无前像必须 not_found");
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// 计划模式路由（T287／FR-774／ADR-067）：从未切换＝关闭且 seq 为 null；
    /// 用户切换落事件并可读回；缺 session 参数 400、缺失会话 404、缺 active 400。
    #[test]
    fn plan_route_reports_state_and_user_toggle() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-P', '计划', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");

        let req = request(Method::Get, "/api/plan?session=S-P", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["active"], false, "从未切换＝关闭");
        assert_eq!(body["seq"], serde_json::Value::Null, "正确的空：无状态事件");

        let toggle = method_with_json(
            Method::Post,
            "/api/plan",
            &serde_json::json!({ "session": "S-P", "active": true }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &toggle,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["active"], true);
        assert_eq!(body["seq"], 1);

        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["active"], true, "状态可读回");

        let missing_param = request(Method::Get, "/api/plan", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_param,
            &actor,
        );
        assert_eq!(response.status, 400, "缺 session 参数");

        let missing_session = request(Method::Get, "/api/plan?session=S-404", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_session,
            &actor,
        );
        assert_eq!(response.status, 404, "不存在的会话");

        let missing_active = method_with_json(
            Method::Post,
            "/api/plan",
            &serde_json::json!({ "session": "S-P" }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_active,
            &actor,
        );
        assert_eq!(response.status, 400, "缺 active 字段");
    }

    /// 对话剪枝路由（T288／FR-775／ADR-068）：从未回退＝两字段 null；非法边界 400；
    /// 缺失会话 404；回退后状态可读回。
    #[test]
    fn permission_mode_route_reports_state_and_user_toggle() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-Y', '权限', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");

        let req = request(Method::Get, "/api/permission-mode?session=S-Y", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["mode"], "ask", "从未切换＝默认 ask");
        assert_eq!(body["seq"], serde_json::Value::Null, "正确的空：无状态事件");

        let toggle = method_with_json(
            Method::Post,
            "/api/permission-mode",
            &serde_json::json!({ "session": "S-Y", "mode": "yolo" }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &toggle,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["mode"], "yolo");
        assert_eq!(body["yolo"], true);
        assert!(body["seq"].is_number(), "切换后有序号");

        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["mode"], "yolo", "状态可读回");

        let missing_param = request(Method::Get, "/api/permission-mode", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_param,
            &actor,
        );
        assert_eq!(response.status, 400, "缺 session 参数");

        let missing_session = request(Method::Get, "/api/permission-mode?session=S-404", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_session,
            &actor,
        );
        assert_eq!(response.status, 404, "不存在的会话");

        let invalid_mode = method_with_json(
            Method::Post,
            "/api/permission-mode",
            &serde_json::json!({ "session": "S-Y", "mode": "auto" }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &invalid_mode,
            &actor,
        );
        assert_eq!(response.status, 400, "非法模式显式拒绝");
    }

    /// T465／FR-835：工作区 Git 写面——提交缺 confirm 只预览（不审计、不执行）；
    /// 未注入工作区根、缺 paths 或非法路径一律 400（不猜测 cwd，不伪造成功）。
    #[test]
    fn workspace_git_routes_preview_and_reject_bad_input() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, req: &HttpRequest, root: Option<&std::path::Path>| {
            handle_request_with_llm(
                conn,
                false,
                None,
                &security::ALLOWED_ORIGINS,
                req,
                &actor,
                None,
                "zh-CN",
                None,
                None,
                root,
                None,
            )
        };
        // 未注入工作区根：显式拒绝，不回退到本机同路径。
        let response = call(
            &mut conn,
            &post(
                "/api/workspace/git/commit",
                &serde_json::json!({ "message": "预览" }),
            ),
            None,
        );
        assert_eq!(response.status, 400, "未注入 workspace_root 必须显式拒绝");

        let temp = std::env::temp_dir().join("whcode-web-git-test");
        let temp_checked = temp.display().to_string();
        if temp_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let temp = std::path::PathBuf::from(temp_checked);
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).expect("临时工作区");

        // 预览：200、dry_run=true、committed=false，不写审计、不执行 git。
        let response = call(
            &mut conn,
            &post(
                "/api/workspace/git/commit",
                &serde_json::json!({ "message": "  修复预览  " }),
            ),
            Some(&temp),
        );
        assert_eq!(response.status, 200);
        let body = json_of(&response);
        assert_eq!(body["dry_run"], true);
        assert_eq!(body["committed"], false);
        assert_eq!(body["message"], "修复预览", "预览返回校验后的说明");
        let audited: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
            .expect("审计计数");
        assert_eq!(audited, 0, "预览不审计");

        // 空说明：400（与 GUI 同一应用层校验）。
        let response = call(
            &mut conn,
            &post(
                "/api/workspace/git/commit",
                &serde_json::json!({ "message": "   " }),
            ),
            Some(&temp),
        );
        assert_eq!(response.status, 400, "空说明显式拒绝");

        // 暂存缺 paths 与非法路径：400；不写审计。
        for body in [
            serde_json::json!({}),
            serde_json::json!({ "paths": [] }),
            serde_json::json!({ "paths": ["../escape.rs"] }),
            serde_json::json!({ "paths": ["/etc/passwd"] }),
        ] {
            let response = call(
                &mut conn,
                &post("/api/workspace/git/stage", &body),
                Some(&temp),
            );
            assert_eq!(response.status, 400, "非法暂存请求必须拒绝：{body}");
        }
        let audited: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
            .expect("审计计数");
        assert_eq!(audited, 0, "校验失败不得留下审计记录");
    }

    /// T463／ADR-128：附件上传通道——未接线显式 400；接线后解码 base64 存入暂存；
    /// 非法 base64 400；会话不存在 404（不存给不存在的会话）。
    #[test]
    fn attachment_upload_route_stores_decoded_bytes_or_rejects() {
        use crate::attachments::AttachmentStash;
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-ATT', '附件', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("会话夹具");
        let actor = actor_with_all_capabilities("tester");
        let body = serde_json::json!({
            "session": "S-ATT",
            "name": "a.png",
            "data_base64": "AQID",
        });
        // 未接线（None stash）：显式拒绝，不伪装成功。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &post("/api/attachments", &body),
            &actor,
        );
        assert_eq!(response.status, 400);
        // 接线：200 + attachment_id，暂存持有解码后的 3 字节。
        let mut stash = AttachmentStash::new();
        let response = handle_request_with_llm(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &post("/api/attachments", &body),
            &actor,
            None,
            "zh-CN",
            None,
            None,
            None,
            Some(&mut stash),
        );
        assert_eq!(response.status, 200);
        let value = json_of(&response);
        let attachment_id = value["attachment_id"]
            .as_str()
            .expect("附件 ID")
            .to_string();
        assert_eq!(stash.len(), 1);
        let specs = stash
            .resolve("S-ATT", std::slice::from_ref(&attachment_id))
            .expect("解析");
        assert_eq!(specs.len(), 1);
        // 非法 base64：400，暂存不变。
        let bad = serde_json::json!({
            "session": "S-ATT",
            "name": "b.png",
            "data_base64": "!!",
        });
        let response = handle_request_with_llm(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &post("/api/attachments", &bad),
            &actor,
            None,
            "zh-CN",
            None,
            None,
            None,
            Some(&mut stash),
        );
        assert_eq!(response.status, 400);
        assert_eq!(stash.len(), 1);
        // 会话不存在：400。
        let absent = serde_json::json!({
            "session": "S-NOPE",
            "name": "c.png",
            "data_base64": "AQID",
        });
        let response = handle_request_with_llm(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &post("/api/attachments", &absent),
            &actor,
            None,
            "zh-CN",
            None,
            None,
            None,
            Some(&mut stash),
        );
        assert_eq!(response.status, 404, "会话不存在必须是 not_found");
        assert_eq!(stash.len(), 1);
    }

    /// T463：`turn_request_from_body` 解析 `attachment_ids`；未接线 stash 显式拒绝。
    #[test]
    fn turn_request_from_body_resolves_attachment_ids() {
        use crate::attachments::AttachmentStash;
        let mut stash = AttachmentStash::new();
        let id = stash.insert("S-1", "a.png", vec![1, 2, 3]).expect("存入");
        let body = serde_json::json!({
            "session": "S-1",
            "provider": "p",
            "prompt": "hi",
            "attachment_ids": [id],
        });
        let request = turn_request_from_body(&body, None, Some(&stash)).expect("构造");
        assert_eq!(request.attachments.len(), 1);
        let err = turn_request_from_body(&body, None, None).expect_err("未接线必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        let malformed = serde_json::json!({
            "session": "S-1",
            "provider": "p",
            "prompt": "hi",
            "attachment_ids": "att-1",
        });
        let err =
            turn_request_from_body(&malformed, None, Some(&stash)).expect_err("形状非法必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
    }

    #[test]
    fn chat_edit_route_validates_fields_and_message_id() {
        // 编辑入口（T464／FR-834）：缺字段与非法消息 ID 一律 400；正例由 app／CUI
        // 测试覆盖（同一 `chat_edit_plan` 裁决），路由只做形状与错误映射。
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, body: serde_json::Value| {
            handle_request(
                conn,
                false,
                None,
                &security::ALLOWED_ORIGINS,
                &method_with_json(Method::Post, "/api/chat/edit", &body),
                &actor,
            )
        };
        assert_eq!(call(&mut conn, serde_json::json!({})).status, 400);
        assert_eq!(
            call(&mut conn, serde_json::json!({ "session": "S-1" })).status,
            400
        );
        assert_eq!(
            call(
                &mut conn,
                serde_json::json!({ "session": "S-1", "message": "MSG-x" })
            )
            .status,
            400
        );
    }

    #[test]
    fn rewind_route_reports_boundary_and_rejects_invalid_targets() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-W', '剪枝', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");
        for (seq, kind) in [(1, "TurnStarted"), (2, "TurnFinished"), (3, "TurnStarted")] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, 'S-W', NULL, NULL, NULL, ?, CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                duckdb::params![seq, format!("EV-{seq}"), kind],
            )
            .expect("事件");
        }

        let req = request(Method::Get, "/api/rewind?session=S-W", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["target_seq"], serde_json::Value::Null, "从未回退");
        assert_eq!(body["rewind_seq"], serde_json::Value::Null);

        let rewind = method_with_json(
            Method::Post,
            "/api/rewind",
            &serde_json::json!({ "session": "S-W", "to_seq": 2 }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &rewind,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["target_seq"], 2);
        assert_eq!(body["rewind_seq"], 4, "回退事件自身占用全局序号 4");

        let invalid = method_with_json(
            Method::Post,
            "/api/rewind",
            &serde_json::json!({ "session": "S-W", "to_seq": 1 }),
        );
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &invalid,
            &actor,
        );
        assert_eq!(response.status, 400, "半截 turn 不是合法边界");

        let missing_param = request(Method::Get, "/api/rewind", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_param,
            &actor,
        );
        assert_eq!(response.status, 400, "缺 session 参数");

        let missing_session = request(Method::Get, "/api/rewind?session=S-404", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &missing_session,
            &actor,
        );
        assert_eq!(response.status, 404, "不存在的会话");
    }

    #[test]
    fn tasks_route_reports_overview() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-T', '任务视图', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");
        let actor = actor_with_all_capabilities("tester");
        let mut req = request(Method::Get, "/api/tasks?session=S-T", false);
        req.headers
            .push(("origin".into(), "http://127.0.0.1".into()));
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["session_id"], "S-T");
        assert_eq!(body["total"], 0, "正确的空：会话存在但无任务");
        assert_eq!(body["active"], serde_json::json!([]));

        // 工作区级（缺 session）：session_id 为 null。
        let req = request(Method::Get, "/api/tasks", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert!(body["session_id"].is_null());
    }

    #[test]
    fn sessions_route_applies_search_sort_and_archive_group() {
        let mut conn = migrated();
        for (id, title) in [("S-1", "Alpha"), ("S-2", "beta"), ("S-3", "Gamma")] {
            conn.execute(
                "INSERT INTO sessions (id, title, created_at, last_active_at, status)
                 VALUES (?, ?, current_timestamp, current_timestamp, 'active')",
                duckdb::params![id, title],
            )
            .expect("创建会话");
        }
        conn.execute("UPDATE sessions SET archived = true WHERE id = 'S-2'", [])
            .expect("归档 beta");
        let actor = actor_with_all_capabilities("tester");
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('M-SEARCH', 'S-1', 'user', '讨论 DuckDB 的 WAL', NULL, current_timestamp, NULL)",
            [],
        )
        .expect("插入检索用消息");

        let mut fetch = |route: &str| {
            let req = request(Method::Get, route, false);
            let response = handle_request(
                &mut conn,
                false,
                None,
                &security::ALLOWED_ORIGINS,
                &req,
                &actor,
            );
            assert_eq!(response.status, 200, "{route}");
            serde_json::from_slice::<serde_json::Value>(&response.body).expect("JSON")
        };

        // 默认：仅活跃，最近活跃排序（同秒 → ID 兜底），归档不出现。
        let body = fetch("/api/sessions");
        let sessions = body["sessions"].as_array().expect("数组");
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().all(|row| row["group"] == "active"));

        // 标题排序 + 含归档：活跃在前、归档在后。
        let body = fetch("/api/sessions?sort=title&group=all");
        let sessions = body["sessions"].as_array().expect("数组");
        assert_eq!(sessions.len(), 3);
        assert_eq!(sessions[0]["title"], "Alpha");
        assert_eq!(sessions[1]["title"], "Gamma");
        assert_eq!(sessions[2]["title"], "beta");
        assert_eq!(sessions[2]["group"], "archived", "归档排在活跃之后");

        // 搜索：标题子串匹配（大小写不敏感）。
        let body = fetch("/api/sessions?q=gam&group=all");
        let sessions = body["sessions"].as_array().expect("数组");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["id"], "S-3");

        // 非法 sort 回落默认、不报错（参数容错口径）。
        let body = fetch("/api/sessions?sort=unknown");
        assert_eq!(body["sessions"].as_array().expect("数组").len(), 2);

        // 分页（T442／G2-06）：total 与分页窗口同源；越界页夹到末页由前端处理。
        let body = fetch("/api/sessions?sort=title&group=all&page=2&page_size=2");
        assert_eq!(body["total"], 3);
        assert_eq!(body["offset"], 2);
        let sessions = body["sessions"].as_array().expect("数组");
        assert_eq!(sessions.len(), 1, "第二页只剩 1 条");
        assert_eq!(sessions[0]["title"], "beta");

        // 内容检索（P3.3／ADR-076）：命中消息正文并带定长片段。
        let body = fetch("/api/search?q=wal");
        assert_eq!(body["count"], 1, "{body}");
        assert_eq!(body["hits"][0]["session_id"], "S-1");
        assert!(
            body["hits"][0]["snippet"]
                .as_str()
                .unwrap_or_default()
                .contains("WAL")
        );
        // ADR-099／T422：ranked 必须存在且为布尔——检索排序方式对调用方可见，
        // 不得把子串回退结果冒充为相关度排序（ranked=true）。
        assert!(
            matches!(body["ranked"], serde_json::Value::Bool(_)),
            "响应须带 ranked 布尔标记：{body}"
        );

        // 缺 q 是参数错误（不静默返回全量）。
        let req = request(Method::Get, "/api/search", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 400);
    }

    #[test]
    fn tasks_route_reports_cards_with_dependencies_and_retries() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-T', '任务面板', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        conn.execute(
            "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-1', 'S-T', '父任务', 'plan', 'completed', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp),
                    ('T-2', 'S-T', '子任务', 'implement', 'running', 'T-1',
                     CAST('[]' AS JSON)::VARIANT, 2, current_timestamp)",
            [],
        )
        .expect("插入任务");
        let actor = actor_with_all_capabilities("tester");
        let req = request(Method::Get, "/api/tasks?session=S-T", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["total"], 2);
        assert_eq!(body["done"], 1);
        assert_eq!(body["truncated"], false);
        let cards = body["tasks"].as_array().expect("卡片数组");
        assert_eq!(cards.len(), 2);
        let child = cards
            .iter()
            .find(|card| card["id"] == "T-2")
            .expect("子任务卡片");
        assert_eq!(child["retry_count"], 2, "重试计数取原行值");
        assert_eq!(child["depends_on"], serde_json::json!(["T-1"]));
        assert_eq!(child["parent_id"], "T-1");
    }

    #[test]
    fn checkpoints_route_reports_summary_and_rollback_degradation() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-C', '检查点', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        conn.execute(
            "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-C', 'S-C', '检查点任务', 'implement', 'running', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp)",
            [],
        )
        .expect("插入任务");
        // ADR-036 写入口径：CAST(? AS JSON)::VARIANT（不经内联字符串转义）。
        conn.execute(
            "INSERT INTO checkpoints (id, task_id, step, delta_json, message_cursor,
                                      artifact_refs_json, ts)
             VALUES ('C-1', 'T-C', 1, CAST(? AS JSON)::VARIANT,
                     NULL, CAST('[]' AS JSON)::VARIANT, current_timestamp)",
            duckdb::params![r#"{"from":"pending","to":"running"}"#],
        )
        .expect("检查点");
        let actor = actor_with_all_capabilities("tester");

        let req = request(Method::Get, "/api/checkpoints?task=T-C", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(
            response.status,
            200,
            "body={}",
            String::from_utf8_lossy(&response.body)
        );
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["task_id"], "T-C");
        assert_eq!(body["truncated"], false);
        assert_eq!(body["rollback"]["supported"], false, "回滚能力显式降级");
        let entries = body["checkpoints"].as_array().expect("数组");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["step"], 1);
        assert!(
            entries[0]["delta_summary"]
                .as_str()
                .expect("摘要")
                .contains("to=running")
        );

        let req = request(Method::Get, "/api/checkpoints", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 400, "缺 task 参数");
        let req = request(Method::Get, "/api/checkpoints?task=T-none", false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 404, "任务不存在");
    }

    #[test]
    fn api_routes_reuse_app_services() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', 'API', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");
        let actor = actor_with_all_capabilities("tester");

        // /api/context（FR-622）：预算/来源/截断原因/游标四元组同源（T174）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/context?session=S-1&budget=1024", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["budget_tokens"], 1024);
        assert!(body["items"].is_array());
        assert!(body["sources"].is_array());
        // 缓存命中（z.E.023／FR-816）：无锚点时显式 null（不伪造 0%），读取成功不报错。
        assert!(body["cache_hit"].is_null(), "无锚点时 cache_hit 为 null");
        assert!(body["cache_hit_error"].is_null(), "读取成功不报错");
        conn.execute(
            "INSERT INTO usage_anchor
                 (scope, provider, model, prompt_tokens, completion_tokens, prompt_chars, ts,
                  cached_prompt_tokens)
             VALUES ('last', 'sensenova', '6.8-flash-lite', 200, 20, 800, epoch_ms(1000), 150)",
            [],
        )
        .expect("写入锚点");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/context?session=S-1&budget=1024", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["cache_hit"]["cached_prompt_tokens"], 150);
        assert_eq!(body["cache_hit"]["hit_rate"], 0.75);

        // budget=0 与非整数均拒绝（参数校验不静默）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/context?session=S-1&budget=0", false),
            &actor,
        );
        assert_eq!(response.status, 400);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/context?session=S-1&budget=abc", false),
            &actor,
        );
        assert_eq!(response.status, 400);

        // /api/diff（FR-622）：converge 差异同源；缺 session → invalid_state。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/diff?session=S-1", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["session_id"], "S-1");
        assert!(body["differences"].is_array());
        // T446：缺省折叠（expanded=false），`folded` 为 app 同一口径产出的渲染行。
        assert_eq!(body["expanded"], false);
        assert!(body["folded"].is_array());
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/diff?session=S-1&expanded=1", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let expanded_body: serde_json::Value =
            serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(expanded_body["expanded"], true);
        assert!(expanded_body["folded"].is_array());
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/diff", false),
            &actor,
        );
        assert_eq!(response.status, 400);

        // /api/automation（T450／FR-821）：定时任务只读列表，与 CUI automation list 同口径。
        // 空库返回 count==0（“正确的空”）；插 1 个任务后 count==1 且字段保真（has_prompt 反映 prompt）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/automation?session=S-1", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["count"], 0);
        assert!(body["tasks"].as_array().expect("数组").is_empty());

        // 插 1 个任务后 count==1 且字段保真（has_prompt 反映 prompt）。
        // 直接 INSERT（whcode-web 不依赖 whcode-store，避免为测试新增依赖）。
        conn.execute(
            "INSERT INTO automation_tasks
                (id, interval_ms, first_run_ms, idle_only, max_retries, prompt, enabled,
                 last_slot, attempts)
             VALUES ('nightly', 1000, 1700000000000, TRUE, 3, '巡检', TRUE, 7, 2)",
            [],
        )
        .expect("插入任务");

        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/automation?session=S-1", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["count"], 1);
        let tasks = body["tasks"].as_array().expect("数组");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0]["id"], "nightly");
        assert_eq!(tasks[0]["enabled"], true);
        assert_eq!(tasks[0]["interval_ms"], 1_000);
        assert_eq!(tasks[0]["first_run_ms"], 1_700_000_000_000_i64);
        assert_eq!(tasks[0]["idle_only"], true);
        assert_eq!(tasks[0]["max_retries"], 3);
        assert_eq!(tasks[0]["last_slot"], 7);
        assert_eq!(tasks[0]["attempts"], 2);
        assert_eq!(tasks[0]["has_prompt"], true);

        // 缺 session 参数 → invalid_state（与相邻只读端点同口径）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/automation", false),
            &actor,
        );
        assert_eq!(response.status, 400);

        // /api/events/export（FR-205）：JSON 对象与 JSONL 双格式；JSONL 首行为脱敏头。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(
                Method::Get,
                "/api/events/export?session=S-1&format=jsonl",
                false,
            ),
            &actor,
        );
        assert_eq!(response.status, 200);
        let jsonl = String::from_utf8(response.body.clone()).expect("文本");
        let header: serde_json::Value =
            serde_json::from_str(jsonl.lines().next().expect("首行")).expect("JSONL 头");
        assert_eq!(header["trace_level"], "redacted");
        assert_eq!(header["redacted"], true);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(
                Method::Get,
                "/api/events/export?session=S-1&format=jsonl&limit=0",
                false,
            ),
            &actor,
        );
        assert_eq!(response.status, 400, "limit 越界拒绝");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(
                Method::Get,
                "/api/events/export?session=S-1&format=csv",
                false,
            ),
            &actor,
        );
        assert_eq!(response.status, 400, "未知 format 拒绝");

        // /api/sessions：会话列表。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/sessions", false),
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["sessions"].as_array().expect("清单").len(), 1);

        // /api/events：事件增量。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/events?session=S-1&after=0", false),
            &actor,
        );
        assert_eq!(response.status, 200);
    }

    #[test]
    fn auth_and_origin_are_enforced_on_every_request() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', '安全', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");
        let actor = actor_with_all_capabilities("tester");

        // 认证启用：缺 Authorization → 403（§10.2）。
        let response = handle_request(
            &mut conn,
            true,
            Some("tok"),
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/sessions", false),
            &actor,
        );
        assert_eq!(response.status, 403);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(
            body["code"], "permission_denied",
            "错误信封与 CUI 同源（FR-602）"
        );

        // 带 token：放行。
        let response = handle_request(
            &mut conn,
            true,
            Some("tok"),
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/sessions", true),
            &actor,
        );
        assert_eq!(response.status, 200);

        // Origin 非法：403。
        let mut evil = request(Method::Get, "/api/sessions", true);
        evil.headers[0] = ("origin".to_string(), "http://evil.example".to_string());
        let response = handle_request(
            &mut conn,
            true,
            Some("tok"),
            &security::ALLOWED_ORIGINS,
            &evil,
            &actor,
        );
        assert_eq!(response.status, 403);
    }

    #[test]
    fn websocket_upgrade_and_unknown_routes() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");

        // /ws 升级：缺 key → 400；带 key → 101 + Sec-WebSocket-Accept（RFC 6455）。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/ws", false),
            &actor,
        );
        assert_eq!(response.status, 400);
        let mut upgrade = request(Method::Get, "/ws", false);
        upgrade.headers.push((
            "sec-websocket-key".to_string(),
            "dGhlIHNhbXBsZSBub25jZQ==".to_string(),
        ));
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &upgrade,
            &actor,
        );
        assert_eq!(response.status, 101);
        assert_eq!(
            response.header("sec-websocket-accept").expect("Accept"),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=",
            "RFC 6455 §1.3 规范示例值"
        );

        // 未知路由：404。
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/nope", false),
            &actor,
        );
        assert_eq!(response.status, 404);
    }

    #[test]
    fn oversized_body_is_rejected_and_requests_parse() {
        // 头部完整、Content-Length 与体长都恰为上限 + 1：只有这样才能证明
        // 拒绝来自大小校验，而不是“缺头部终止符”之类的解析错误。
        let length = security::MAX_MESSAGE_BYTES + 1;
        let mut oversized =
            format!("POST /api/sessions HTTP/1.1\r\ncontent-length: {length}\r\n\r\n").into_bytes();
        oversized.extend(std::iter::repeat_n(0_u8, length));
        let err = parse_request(&oversized).expect_err("体超限必须拒绝（§10.2）");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("上限"), "{err}");
        let parsed =
            parse_request(b"GET /api/sessions HTTP/1.1\r\norigin: http://127.0.0.1\r\n\r\n")
                .expect("解析");
        assert_eq!(parsed.method, Method::Get);
        assert_eq!(parsed.path, "/api/sessions");
        assert_eq!(parsed.header("Origin"), Some("http://127.0.0.1"));
    }

    /// F-08：分块传输与重复／非法 Content-Length 一律拒绝；体只取声明长度。
    #[test]
    fn request_boundaries_are_unambiguous() {
        let chunked = b"POST /api/llm/run HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
        let err = parse_request(chunked).expect_err("分块传输必须拒绝");
        assert!(err.message.contains("Transfer-Encoding"), "{}", err.message);

        let duplicated =
            b"POST /api/llm/run HTTP/1.1\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n{}";
        let err = parse_request(duplicated).expect_err("重复 Content-Length 必须拒绝");
        assert!(err.message.contains("重复"), "{}", err.message);

        let malformed = b"POST /api/llm/run HTTP/1.1\r\nContent-Length: abc\r\n\r\n{}";
        let err = parse_request(malformed).expect_err("非法 Content-Length 必须拒绝");
        assert!(err.message.contains("Content-Length"), "{}", err.message);

        // 只消费声明字节：多出的字节属于流水线请求，不得混入当前体。
        let pipelined =
            b"POST /api/llm/run HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}GET /next HTTP/1.1\r\n\r\n";
        let parsed = parse_request(pipelined).expect("解析");
        assert_eq!(parsed.body, b"{}");
    }

    /// POST 请求：写命令一律 JSON 体（§8.1）。
    fn post(path: &str, body: &serde_json::Value) -> HttpRequest {
        let mut req = request(Method::Post, path, false);
        req.body = serde_json::to_vec(body).expect("序列化");
        req
    }

    fn json_of(response: &HttpResponse) -> serde_json::Value {
        serde_json::from_slice(&response.body).expect("JSON")
    }

    /// T442／FR-813 组织态写面：未读游标与草稿；与 GUI 同语义（命令门面）。
    #[test]
    fn org_state_routes_read_and_draft() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, req: &HttpRequest| {
            handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
        };
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-org', '组织态', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("会话");

        // 未读：读取游标推进后未读清零（同一批迁移夹具已含 0020）。
        let read = call(
            &mut conn,
            &post(
                "/api/sessions/read",
                &serde_json::json!({"session": "S-org", "read": true}),
            ),
        );
        assert_eq!(read.status, 200, "{}", String::from_utf8_lossy(&read.body));
        let body = json_of(&read);
        assert_eq!(body["session"]["unread"], 0);
        assert_eq!(body["session"]["pinned"], false);

        // 草稿：保存、读取、清空；limit 来自常量，响应不回显正文以外的存储细节。
        let save = call(
            &mut conn,
            &post(
                "/api/sessions/draft",
                &serde_json::json!({"session": "S-org", "body": "网页草稿"}),
            ),
        );
        assert_eq!(save.status, 200, "{}", String::from_utf8_lossy(&save.body));
        let body = json_of(&save);
        assert_eq!(body["present"], true);
        assert_eq!(body["limit"], whcode_app::MAX_DRAFT_BYTES);
        let load = call(
            &mut conn,
            &post(
                "/api/sessions/draft/load",
                &serde_json::json!({"session": "S-org"}),
            ),
        );
        assert_eq!(load.status, 200);
        assert_eq!(json_of(&load)["body"], "网页草稿");
        let clear = call(
            &mut conn,
            &post(
                "/api/sessions/draft",
                &serde_json::json!({"session": "S-org", "body": ""}),
            ),
        );
        assert_eq!(clear.status, 200);
        assert_eq!(json_of(&clear)["present"], false);
        let load = call(
            &mut conn,
            &post(
                "/api/sessions/draft/load",
                &serde_json::json!({"session": "S-org"}),
            ),
        );
        assert_eq!(json_of(&load)["present"], false);
    }

    /// 会话写命令（FR-609）：创建 → 重命名 → 归档 → 删除预览 → 确认删除。
    ///
    /// 破坏性命令默认只预览（`confirm` 缺失），确认后才写库——与 CUI `--dry-run`/`--yes`
    /// 同语义（FR-604）；预览阶段数据不变。
    #[test]
    fn session_write_commands_default_to_preview() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, req: &HttpRequest| {
            handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
        };

        let created = call(
            &mut conn,
            &post(
                "/api/sessions/new",
                &serde_json::json!({"title": "Web 写命令"}),
            ),
        );
        assert_eq!(created.status, 201, "创建成功返回 201");
        let body = json_of(&created);
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["session"]["title"], "Web 写命令");
        let id = body["session"]["id"].as_str().expect("会话 ID").to_string();

        let renamed = call(
            &mut conn,
            &post(
                "/api/sessions/rename",
                &serde_json::json!({"session": id, "title": "改名"}),
            ),
        );
        assert_eq!(renamed.status, 200);
        assert_eq!(json_of(&renamed)["session"]["title"], "改名");

        // 归档预览：dry_run=true、目标状态可见、数据不动。
        let archive_preview = call(
            &mut conn,
            &post(
                "/api/sessions/archive",
                &serde_json::json!({"session": id, "archived": true}),
            ),
        );
        assert_eq!(archive_preview.status, 200);
        let body = json_of(&archive_preview);
        assert_eq!(body["dry_run"], true, "缺 confirm 必须只预览");
        assert_eq!(body["current_archived"], false);
        assert_eq!(body["archived"], true);
        assert_eq!(body["changed"], true);

        let archived = call(
            &mut conn,
            &post(
                "/api/sessions/archive",
                &serde_json::json!({"session": id, "archived": true, "confirm": true}),
            ),
        );
        assert_eq!(archived.status, 200);
        assert_eq!(json_of(&archived)["session"]["archived"], true);

        // 删除预览：dry_run=true 且数据不动。
        let preview = call(
            &mut conn,
            &post("/api/sessions/delete", &serde_json::json!({"session": id})),
        );
        assert_eq!(preview.status, 200);
        let body = json_of(&preview);
        assert_eq!(body["dry_run"], true);
        assert_eq!(body["counts"]["sessions"], 1);
        // 预览不写库：归档会话只在 group=all 的目录中出现，以此核对存在性。
        let listed_ids = |response: &HttpResponse| -> Vec<String> {
            json_of(response)["sessions"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item["id"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let still_there = call(
            &mut conn,
            &request(Method::Get, "/api/sessions?group=all", false),
        );
        assert_eq!(still_there.status, 200, "预览不得写库");
        assert!(listed_ids(&still_there).contains(&id), "预览不得写库");

        // 确认删除：dry_run=false，会话被删除。
        let deleted = call(
            &mut conn,
            &post(
                "/api/sessions/delete",
                &serde_json::json!({"session": id, "confirm": true}),
            ),
        );
        assert_eq!(deleted.status, 200);
        let body = json_of(&deleted);
        assert_eq!(body["dry_run"], false);
        assert_eq!(body["deleted_sessions"], serde_json::json!([id]));
        let gone = call(
            &mut conn,
            &request(Method::Get, "/api/sessions?group=all", false),
        );
        assert!(!listed_ids(&gone).contains(&id), "确认后会话必须已删除");
    }

    /// 分享路由测试用临时工作区（pid＋序号唯一；路径不含 `..`）。
    fn share_temp_workspace(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "whcode-web-share-{tag}-{}-{seq}",
            std::process::id()
        ));
        // Code Scanning 收口：路径字符串不含 `..` 才使用（防临时目录遍历注入）。
        let checked = path.display().to_string();
        if checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let path = std::path::PathBuf::from(checked);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建临时工作区");
        path
    }

    fn insert_share_event(conn: &Connection, seq: i64, session_id: &str, payload: &str) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT,
                     current_timestamp, 'redacted')",
            duckdb::params![seq, format!("E-{seq}"), session_id, payload],
        )
        .expect("插入分享事件");
    }

    /// T474／FR-844：预检只读材料，返回计数、降级摘要与确认令牌；材料变化即换令牌。
    #[test]
    fn share_plan_returns_materials_and_confirmation_without_writing() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '分享会话', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        insert_share_event(
            &conn,
            1,
            "S-SHARE",
            r#"{"artifact":"report.md","note":"普通正文"}"#,
        );
        let actor = actor_with_all_capabilities("tester");

        let first = share_plan_response(
            &conn,
            &DefaultPolicy,
            &actor,
            &serde_json::json!({ "session": "S-SHARE" }),
        )
        .expect("预检");
        assert_eq!(first.status, 200);
        let value = json_of(&first);
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["session_id"], "S-SHARE");
        assert_eq!(value["events"], 1);
        assert_eq!(value["tasks"], 0);
        assert_eq!(value["truncated"], false);
        assert_eq!(value["degraded"]["groups"][0]["kind"], "unuploaded_file");
        let token = value["confirmation"]
            .as_str()
            .expect("预检必须返回确认令牌")
            .to_string();
        assert_eq!(token.len(), 64, "令牌为 SHA-256 小写十六进制");

        insert_share_event(&conn, 2, "S-SHARE", r#"{"note":"预检后新增"}"#);
        let second = share_plan_response(
            &conn,
            &DefaultPolicy,
            &actor,
            &serde_json::json!({ "session": "S-SHARE" }),
        )
        .expect("再次预检");
        let value = json_of(&second);
        assert_eq!(value["events"], 2);
        assert_ne!(
            value["confirmation"].as_str(),
            Some(token.as_str()),
            "材料变化必须换令牌"
        );
    }

    /// T474／FR-844：令牌不符拒绝且不写盘；正确令牌写盘，父目录可创建，包内不写会话 ID。
    #[test]
    fn share_export_rejects_wrong_confirmation_without_writing() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '确认会话', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        insert_share_event(&conn, 1, "S-SHARE", r#"{"note":"第一段"}"#);
        let actor = actor_with_all_capabilities("tester");
        let dir = share_temp_workspace("confirm");
        let plan = share_plan_response(
            &conn,
            &DefaultPolicy,
            &actor,
            &serde_json::json!({ "session": "S-SHARE" }),
        )
        .expect("预检");
        let token = json_of(&plan)["confirmation"]
            .as_str()
            .expect("令牌")
            .to_string();

        let wrong = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({
                "session": "S-SHARE",
                "out": "share.json",
                "confirmation": "0000000000000000000000000000000000000000000000000000000000000000",
            }),
        )
        .expect_err("错误令牌必须拒绝");
        assert_eq!(wrong.code, ErrorCode::InvalidState);
        assert!(wrong.to_string().contains("重新预检"), "{wrong}");
        assert!(!dir.join("share.json").exists(), "拒绝不得留下半成品");

        let exported = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({
                "session": "S-SHARE",
                "out": "nested/share.json",
                "confirmation": token,
            }),
        )
        .expect("确认后导出");
        assert_eq!(exported.status, 200);
        let value = json_of(&exported);
        assert_eq!(value["redacted"], true);
        assert_eq!(value["trace_level"], "redacted");
        assert_eq!(value["events"], 1);
        assert_eq!(value["truncated"], false);
        let out = dir.join("nested").join("share.json");
        assert!(out.exists(), "父目录可创建且目标必须落盘");
        let text = std::fs::read_to_string(&out).expect("读分享包");
        assert!(!text.contains("S-SHARE"), "分享包不写会话标识");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T474／FR-844：`out` 缺失、绝对路径、`..` 越界一律拒绝且不写盘。
    #[test]
    fn share_export_rejects_paths_outside_workspace() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '越界会话', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        let actor = actor_with_all_capabilities("tester");
        let dir = share_temp_workspace("escape");
        let plan = share_plan_response(
            &conn,
            &DefaultPolicy,
            &actor,
            &serde_json::json!({ "session": "S-SHARE" }),
        )
        .expect("预检");
        let token = json_of(&plan)["confirmation"]
            .as_str()
            .expect("令牌")
            .to_string();
        let absolute = dir.join("abs.json").display().to_string();

        let missing_out = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({ "session": "S-SHARE", "confirmation": token }),
        )
        .expect_err("缺 out 必须拒绝");
        assert_eq!(missing_out.code, ErrorCode::InvalidState);

        for out in ["../escape.json", "sub/../escape.json", absolute.as_str()] {
            let err = share_export_response(
                &conn,
                &DefaultPolicy,
                &actor,
                Some(&dir),
                &serde_json::json!({
                    "session": "S-SHARE",
                    "out": out,
                    "confirmation": token,
                }),
            )
            .expect_err("越界路径必须拒绝");
            assert_eq!(err.code, ErrorCode::InvalidState, "{out}");
            assert!(err.to_string().contains("工作区相对路径"), "{out}: {err}");
        }
        assert!(!dir.join("escape.json").exists(), "越界目标不得落盘");
        assert!(!dir.join("abs.json").exists(), "绝对路径目标不得落盘");

        let no_workspace = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            None,
            &serde_json::json!({
                "session": "S-SHARE",
                "out": "share.json",
                "confirmation": token,
            }),
        )
        .expect_err("未注入工作区根必须拒绝");
        assert_eq!(no_workspace.code, ErrorCode::InvalidState);
        assert!(!dir.join("share.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T474／FR-844：撤销预检不删除；令牌不符拒绝；确认后删除；越界路径拒绝。
    #[test]
    fn share_revoke_previews_then_deletes_only_confirmed_bundle() {
        let conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '撤销会话', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        let actor = actor_with_all_capabilities("tester");
        let dir = share_temp_workspace("revoke");
        let plan = share_plan_response(
            &conn,
            &DefaultPolicy,
            &actor,
            &serde_json::json!({ "session": "S-SHARE" }),
        )
        .expect("预检");
        let export_token = json_of(&plan)["confirmation"]
            .as_str()
            .expect("令牌")
            .to_string();
        let _ = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({
                "session": "S-SHARE",
                "out": "share.json",
                "confirmation": export_token,
            }),
        )
        .expect("导出");
        let out = dir.join("share.json");
        assert!(out.exists());

        let preview = share_revoke_plan_response(
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({ "path": "share.json" }),
        )
        .expect("撤销预检");
        let revoke_token = json_of(&preview)["confirmation"]
            .as_str()
            .expect("撤销令牌")
            .to_string();
        assert!(out.exists(), "预检不得删除");

        let wrong = share_revoke_response(
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({ "path": "share.json", "confirmation": "0".repeat(64) }),
        )
        .expect_err("令牌不符必须拒绝");
        assert_eq!(wrong.code, ErrorCode::InvalidState);
        assert!(out.exists(), "令牌不符不得删除");

        let outside = share_revoke_plan_response(
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({ "path": "../escape.json" }),
        )
        .expect_err("越界路径必须拒绝");
        assert_eq!(outside.code, ErrorCode::InvalidState);

        let _ = share_revoke_response(
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({ "path": "share.json", "confirmation": revoke_token }),
        )
        .expect("确认撤销");
        assert!(!out.exists(), "确认后删除");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 任务写命令（FR-609）：失败任务可重试（retry+1 → ready），也可中止（→ aborted）。
    #[test]
    fn task_write_commands_retry_and_abort() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', '任务写命令', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建会话");
        conn.execute(
            "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-1', 'S-1', '失败任务', 'implement', 'failed', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp)",
            [],
        )
        .expect("创建任务");
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, req: &HttpRequest| {
            handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
        };

        let retried = call(
            &mut conn,
            &post("/api/tasks/retry", &serde_json::json!({"task": "T-1"})),
        );
        assert_eq!(retried.status, 200);
        let body = json_of(&retried);
        assert_eq!(body["task"]["status"], "ready");
        assert_eq!(body["task"]["retry_count"], 1);

        let aborted = call(
            &mut conn,
            &post("/api/tasks/abort", &serde_json::json!({"task": "T-1"})),
        );
        assert_eq!(aborted.status, 200);
        assert_eq!(json_of(&aborted)["task"]["status"], "aborted");

        // 未知任务：404（与 CUI 同一错误码语义）。
        let missing = call(
            &mut conn,
            &post("/api/tasks/abort", &serde_json::json!({"task": "T-404"})),
        );
        assert_eq!(missing.status, 404);
    }

    /// 清理（FR-204/508/509）：预览不写库；确认后按冻结清单删除；活跃会话受保护。
    #[test]
    fn purge_preview_then_confirm() {
        let mut conn = migrated();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-OLD', '旧会话', timestamp '2020-01-01 00:00:00',
                     timestamp '2020-01-01 00:00:00', 'active')",
            [],
        )
        .expect("创建");
        let actor = actor_with_all_capabilities("tester");
        let call = |conn: &mut Connection, req: &HttpRequest| {
            handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
        };
        let cutoff = 1_600_000_000_000_i64; // 2020-09：晚于会话活动时间

        let preview = call(
            &mut conn,
            &post("/api/purge", &serde_json::json!({"before_ms": cutoff})),
        );
        assert_eq!(preview.status, 200);
        let body = json_of(&preview);
        assert_eq!(body["dry_run"], true);
        assert_eq!(body["selected_sessions"], serde_json::json!(["S-OLD"]));
        assert_eq!(body["counts"]["sessions"], 1);
        assert_eq!(
            body["counts"].as_object().expect("对象").len(),
            12,
            "十二个表名全报，少报即隐瞒（FR-204）"
        );
        assert_eq!(
            body["counts"]["file_preimages"], 0,
            "前像正文同样在清理清单内"
        );
        assert_eq!(
            body["counts"]["session_prompt_snapshots"], 0,
            "Prompt Snapshot 是会话从属表，必须在清理清单内"
        );

        let executed = call(
            &mut conn,
            &post(
                "/api/purge",
                &serde_json::json!({"before_ms": cutoff, "confirm": true}),
            ),
        );
        assert_eq!(executed.status, 200);
        let body = json_of(&executed);
        assert_eq!(body["dry_run"], false);
        assert_eq!(body["deleted"]["sessions"], 1);
        let listed = call(
            &mut conn,
            &request(Method::Get, "/api/sessions?all=1", false),
        );
        assert_eq!(
            json_of(&listed)["sessions"].as_array().expect("清单").len(),
            0
        );
    }

    /// 写命令的拒绝语义：缺能力 403；体非 JSON/非对象/字段类型错 400。
    #[test]
    fn write_routes_reject_bad_bodies_and_missing_capability() {
        let mut conn = migrated();
        let weak = whcode_app::Actor::default();
        let call = |conn: &mut Connection, req: &HttpRequest, actor: &Actor| {
            handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, actor)
        };

        // 缺能力：permission_denied（不可重试），不写库。
        let denied = call(
            &mut conn,
            &post("/api/sessions/new", &serde_json::json!({"title": "越权"})),
            &weak,
        );
        assert_eq!(denied.status, 403);
        let body = json_of(&denied);
        assert_eq!(body["code"], "permission_denied");
        assert_eq!(body["retryable"], false);

        let actor = actor_with_all_capabilities("tester");
        // 体不是 JSON。
        let mut bad = request(Method::Post, "/api/sessions/new", false);
        bad.body = b"not-json".to_vec();
        assert_eq!(call(&mut conn, &bad, &actor).status, 400);
        // 体是数组而非对象。
        let mut array = request(Method::Post, "/api/sessions/new", false);
        array.body = b"[]".to_vec();
        assert_eq!(call(&mut conn, &array, &actor).status, 400);
        // 缺 title。
        assert_eq!(
            call(
                &mut conn,
                &post("/api/sessions/new", &serde_json::json!({})),
                &actor
            )
            .status,
            400
        );
        // archived 用字符串冒充布尔：显式拒绝，不做猜测。
        assert_eq!(
            call(
                &mut conn,
                &post(
                    "/api/sessions/archive",
                    &serde_json::json!({"session": "S-1", "archived": "true"}),
                ),
                &actor
            )
            .status,
            400
        );
        // purge 缺 before_ms。
        assert_eq!(
            call(
                &mut conn,
                &post("/api/purge", &serde_json::json!({})),
                &actor
            )
            .status,
            400
        );
    }

    // ── 证书 API（T190、ADR-040 决策 4） ──────────────────────────────────

    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// 证书库初始化时间（固定值：证书生成可复现；状态读取用真实时钟只影响剩余天数）。
    const CERT_NOW_MS: u64 = 1_793_000_000_000;

    /// 临时工作区（只用于证书库文件；Drop 时递归删除）。
    struct CertWorkspace {
        root: PathBuf,
    }

    impl CertWorkspace {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let root = std::env::temp_dir().join(format!(
                "whcode-web-cert-{}-{tag}-{stamp}-{seq}",
                std::process::id()
            ));
            // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
            let root_checked = root.display().to_string();
            if root_checked.contains("..") {
                panic!("临时目录路径不得包含 ..");
            }
            let root = std::path::PathBuf::from(root_checked);
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("创建测试工作区");
            Self { root }
        }

        fn paths(&self) -> whcode_app::cert::CertPaths {
            whcode_app::cert::CertPaths::for_workspace(&self.root)
        }
    }

    impl Drop for CertWorkspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// 假探针：不触网；`fail` 时返回注入的超时错误（覆盖失败信封）。
    struct FakeProbe {
        fail: bool,
    }

    impl whcode_app::cert::CertProbe for FakeProbe {
        fn probe(
            &self,
            host: &str,
            port: u16,
            material: &whcode_app::cert::TrustMaterial,
        ) -> Result<whcode_app::cert::ProbeReport, WhError> {
            assert!(
                !material.builtin_pem.is_empty(),
                "探针必须收到当前信任材料（builtin）"
            );
            if self.fail {
                return Err(WhError::new(ErrorCode::Timeout, "注入的握手超时（测试）"));
            }
            Ok(whcode_app::cert::ProbeReport {
                host: host.to_string(),
                port,
                subject: Some("CN=probe.local".to_string()),
                sans: vec!["probe.local".to_string()],
                not_after: Some("2035-01-01T00:00:00Z".to_string()),
                sha256: Some("a".repeat(64)),
                tls_version: Some("TLSv1_3".to_string()),
            })
        }
    }

    /// 已初始化的证书库 + 内存库 + 探针；`send` 统一走 `handle_request_with_certs`。
    struct CertFixture {
        workspace: CertWorkspace,
        conn: Connection,
        restart_required: AtomicBool,
        probe: FakeProbe,
    }

    impl CertFixture {
        fn new(tag: &str, fail_probe: bool) -> Self {
            let workspace = CertWorkspace::new(tag);
            let sans = vec![
                "localhost".to_string(),
                "127.0.0.1".to_string(),
                "::1".to_string(),
            ];
            whcode_app::cert::ensure_initialized(&workspace.paths(), &sans, CERT_NOW_MS)
                .expect("初始化证书库");
            Self {
                workspace,
                conn: migrated(),
                restart_required: AtomicBool::new(false),
                probe: FakeProbe { fail: fail_probe },
            }
        }

        fn paths(&self) -> whcode_app::cert::CertPaths {
            self.workspace.paths()
        }

        fn send(&mut self, request: &HttpRequest, actor: &Actor) -> HttpResponse {
            let paths = self.workspace.paths();
            let context = CertApiContext {
                paths: &paths,
                probe: &self.probe,
                restart_required: &self.restart_required,
                // 测试夹具不模拟监听地址：连通性校验照常走 FakeProbe。
                listen: None,
            };
            handle_request_with_certs(
                &mut self.conn,
                false,
                None,
                &security::ALLOWED_ORIGINS,
                request,
                actor,
                None,
                "zh-CN",
                Some(&context),
            )
        }

        /// 带自定义 Origin 与允许集的请求（Origin 语义用例）。
        fn send_with_origins(
            &mut self,
            method: Method,
            path: &str,
            body: Option<&serde_json::Value>,
            origin: &str,
            allowed: &[&str],
            actor: &Actor,
        ) -> HttpResponse {
            let request = HttpRequest {
                method,
                path: path.to_string(),
                headers: vec![("origin".to_string(), origin.to_string())],
                body: body
                    .map(|value| serde_json::to_vec(value).expect("序列化"))
                    .unwrap_or_default(),
            };
            let paths = self.workspace.paths();
            let context = CertApiContext {
                paths: &paths,
                probe: &self.probe,
                restart_required: &self.restart_required,
                listen: None,
            };
            handle_request_with_certs(
                &mut self.conn,
                false,
                None,
                allowed,
                &request,
                actor,
                None,
                "zh-CN",
                Some(&context),
            )
        }

        fn get(&mut self, path: &str, actor: &Actor) -> HttpResponse {
            self.send(&request(Method::Get, path, false), actor)
        }

        fn post(&mut self, path: &str, body: &serde_json::Value, actor: &Actor) -> HttpResponse {
            self.send(&post(path, body), actor)
        }
    }

    fn assert_no_private_key(response: &HttpResponse) {
        let text = String::from_utf8_lossy(&response.body);
        assert!(
            !text.contains("PRIVATE KEY"),
            "任何响应都不得含私钥（ADR-040 决策 1／4）：{text}"
        );
    }

    /// `GET /api/certs`：状态字段齐全、`restart_required=false`、不含私钥。
    #[test]
    fn cert_status_reads_without_private_material() {
        let mut fixture = CertFixture::new("status", false);
        let actor = actor_with_all_capabilities("cert-admin");
        let response = fixture.get("/api/certs", &actor);
        assert_eq!(
            response.status,
            200,
            "{}",
            String::from_utf8_lossy(&response.body)
        );
        assert_no_private_key(&response);
        let body = json_of(&response);
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["outbound"]["mode"], "builtin");
        assert_eq!(body["outbound"]["source"], "builtin");
        assert!(
            body["outbound"]["builtin"]["cert_count"]
                .as_u64()
                .is_some_and(|count| count > 0),
            "内置副本份数必须可见：{}",
            body["outbound"]["builtin"]["cert_count"]
        );
        assert_eq!(body["outbound"]["builtin"]["modified"], false);
        assert_eq!(body["inbound"]["mode"], "builtin");
        assert_eq!(body["inbound"]["cert_present"], true);
        assert_eq!(body["inbound"]["key_present"], true, "只报告存在性");
        assert_eq!(body["restart_required"], false);
        assert!(
            body["inbound"]["sha256"]
                .as_str()
                .is_some_and(|sha| sha.len() == 64)
        );
    }

    /// 未接线（`cert = None`）：明确 `invalid_state`，不伪装成功、不以 404 掩盖。
    #[test]
    fn cert_routes_without_context_report_not_wired() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &request(Method::Get, "/api/certs", false),
            &actor,
        );
        assert_eq!(response.status, 400);
        let body = json_of(&response);
        assert_eq!(body["code"], "invalid_state");
        assert!(
            body["message"].as_str().unwrap_or("").contains("未接线"),
            "{body}"
        );
    }

    /// 能力判定：读能力不得写；写面要么拒绝、要么不落文件。
    #[test]
    fn cert_writes_require_write_capability() {
        let mut fixture = CertFixture::new("perm", false);
        let reader = Actor::new("cert-reader", [Capability::SettingsCertRead]);
        let response = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "off", "confirm": true}),
            &reader,
        );
        assert_eq!(response.status, 403);
        let body = json_of(&response);
        assert_eq!(body["code"], "permission_denied");
        assert_eq!(body["retryable"], false);
        assert_eq!(
            whcode_app::cert::load_settings(&fixture.paths())
                .expect("读取设置")
                .inbound,
            InboundMode::Builtin,
            "权限拒绝不得改文件"
        );
        assert_eq!(fixture.get("/api/certs", &reader).status, 200, "读面允许");
    }

    /// TLS 回环：非空 `https` 允许集生效（认证关闭），明文与跨站均拒绝。
    #[test]
    fn tls_origin_allowlist_is_enforced_without_auth() {
        let mut fixture = CertFixture::new("origin", false);
        let actor = actor_with_all_capabilities("cert-admin");
        let https_origins = ["https://127.0.0.1:8443"];
        let allowed = fixture.send_with_origins(
            Method::Get,
            "/api/certs",
            None,
            "https://127.0.0.1:8443",
            &https_origins,
            &actor,
        );
        assert_eq!(
            allowed.status, 200,
            "TLS 模式 https 回环来源必须放行（ADR-022 2026-10-25 修订）"
        );
        let plain = fixture.send_with_origins(
            Method::Get,
            "/api/certs",
            None,
            "http://127.0.0.1:8443",
            &https_origins,
            &actor,
        );
        assert_eq!(plain.status, 403, "TLS 模式下明文 scheme 必须拒绝");
        let cross_site = fixture.send_with_origins(
            Method::Post,
            "/api/certs/modes",
            Some(&serde_json::json!({"inbound": "off", "confirm": true})),
            "https://evil.example",
            &https_origins,
            &actor,
        );
        assert_eq!(cross_site.status, 403, "跨站写请求必须拒绝");
        assert_eq!(
            json_of(&fixture.get("/api/certs", &actor))["inbound"]["mode"],
            "builtin",
            "跨站请求不得改文件"
        );
    }

    /// 档位切换、CA 读取／写入／重置与未知 kind／档位的明确错误。
    #[test]
    fn cert_modes_and_ca_routes_are_bounded_and_explicit() {
        let mut fixture = CertFixture::new("modes-ca", false);
        let actor = actor_with_all_capabilities("cert-admin");

        // 入站 off 未确认 → 400（说明 confirm 语义）；未知档位 → parse_error。
        let denied = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "off"}),
            &actor,
        );
        assert_eq!(denied.status, 400);
        assert!(
            json_of(&denied)["message"]
                .as_str()
                .unwrap_or("")
                .contains("confirm")
        );
        let unknown = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "maybe"}),
            &actor,
        );
        assert_eq!(unknown.status, 400);
        assert_eq!(json_of(&unknown)["code"], "parse_error");
        // 空档位请求 → invalid_state。
        let empty = fixture.post("/api/certs/modes", &serde_json::json!({}), &actor);
        assert_eq!(empty.status, 400);
        assert_eq!(json_of(&empty)["code"], "invalid_state");

        // 确认后执行：入站 off + restart_required = true。
        let off = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "off", "confirm": true}),
            &actor,
        );
        assert_eq!(off.status, 200, "{}", String::from_utf8_lossy(&off.body));
        assert_eq!(json_of(&off)["inbound"]["mode"], "off");
        assert_eq!(json_of(&off)["restart_required"], true);
        fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "builtin"}),
            &actor,
        );

        // CA：追加为空 → 写入一份证书 → 重置回 0；未知 kind 明确 invalid_state。
        let initial = fixture.get("/api/certs/ca?kind=extra", &actor);
        assert_eq!(initial.status, 200);
        assert_eq!(json_of(&initial)["cert_count"], 0);
        assert_no_private_key(&initial);
        let server_pem = whcode_app::cert::read_server_material(&fixture.paths())
            .expect("读取受管材料")
            .cert_pem;
        let written = fixture.post(
            "/api/certs/ca",
            &serde_json::json!({"kind": "extra", "pem": server_pem}),
            &actor,
        );
        assert_eq!(
            written.status,
            200,
            "{}",
            String::from_utf8_lossy(&written.body)
        );
        assert_no_private_key(&written);
        let extra = json_of(&fixture.get("/api/certs/ca?kind=extra", &actor));
        assert_eq!(extra["kind"], "extra");
        assert_eq!(extra["cert_count"], 1);
        assert_eq!(extra["modified"], false, "追加文件没有“已修改”判定");
        assert!(extra["sha256"].as_str().is_some_and(|sha| sha.len() == 64));
        assert!(
            extra["pem"]
                .as_str()
                .is_some_and(|pem| pem.contains("BEGIN CERTIFICATE")),
            "读面返回公开证书 PEM"
        );
        let reset = fixture.post(
            "/api/certs/ca/reset",
            &serde_json::json!({"kind": "extra"}),
            &actor,
        );
        assert_eq!(reset.status, 200);
        assert_eq!(
            json_of(&fixture.get("/api/certs/ca?kind=extra", &actor))["cert_count"],
            0
        );
        let bad_kind = fixture.get("/api/certs/ca?kind=bogus", &actor);
        assert_eq!(bad_kind.status, 400);
        assert_eq!(json_of(&bad_kind)["code"], "invalid_state");
        let missing_kind = fixture.get("/api/certs/ca", &actor);
        assert_eq!(missing_kind.status, 400);
    }

    /// 服务端材料：公开读面、匹配上传（切 external + 重启标记）、不匹配与未确认拒绝。
    #[test]
    fn cert_server_routes_publish_public_material_only() {
        let mut fixture = CertFixture::new("server", false);
        let actor = actor_with_all_capabilities("cert-admin");

        let initial = fixture.get("/api/certs/server", &actor);
        assert_eq!(initial.status, 200);
        let body = json_of(&initial);
        assert!(
            body["cert_pem"]
                .as_str()
                .is_some_and(|pem| pem.contains("BEGIN CERTIFICATE")),
            "读面返回公开证书 PEM"
        );
        assert_eq!(body["inbound"]["mode"], "builtin");
        assert_no_private_key(&initial);

        let material =
            whcode_app::cert::read_server_material(&fixture.paths()).expect("读取受管材料");

        // 未确认 → 400 invalid_state（上传外部私钥属降档）。
        let unconfirmed = fixture.post(
            "/api/certs/server",
            &serde_json::json!({
                "cert_pem": material.cert_pem,
                "key_pem": material.key_pem,
            }),
            &actor,
        );
        assert_eq!(unconfirmed.status, 400);
        assert!(
            json_of(&unconfirmed)["message"]
                .as_str()
                .unwrap_or("")
                .contains("confirm")
        );

        // 匹配材料（本工作区自身）+ 确认 → 200，档位切到 external 并标记重启。
        let uploaded = fixture.post(
            "/api/certs/server",
            &serde_json::json!({
                "cert_pem": material.cert_pem,
                "key_pem": material.key_pem,
                "confirm": true,
            }),
            &actor,
        );
        assert_eq!(
            uploaded.status,
            200,
            "{}",
            String::from_utf8_lossy(&uploaded.body)
        );
        assert_no_private_key(&uploaded);
        let body = json_of(&uploaded);
        assert_eq!(body["inbound"]["mode"], "external");
        assert_eq!(body["restart_required"], true);
        assert!(
            whcode_app::cert::load_settings(&fixture.paths())
                .expect("读取设置")
                .inbound
                == InboundMode::External,
            "上传成功后档位必须切换（不静默留在旧档位）"
        );

        // 不匹配：用另一工作区的证书 + 本工作区私钥 → parse_error，材料不变。
        let other = CertFixture::new("server-other", false);
        let other_material =
            whcode_app::cert::read_server_material(&other.paths()).expect("另一工作区材料");
        let before_cert = std::fs::read(fixture.paths().server_cert()).expect("读取当前证书");
        let mismatch = fixture.post(
            "/api/certs/server",
            &serde_json::json!({
                "cert_pem": other_material.cert_pem,
                "key_pem": material.key_pem,
                "confirm": true,
            }),
            &actor,
        );
        assert_eq!(mismatch.status, 400);
        assert!(
            json_of(&mismatch)["message"]
                .as_str()
                .unwrap_or("")
                .contains("不匹配")
        );
        assert_eq!(
            std::fs::read(fixture.paths().server_cert()).expect("读取"),
            before_cert,
            "不匹配不得改变材料"
        );

        // 重新生成自签：指纹变化、档位回 builtin、SAN 覆盖默认集合。
        let before_sha = json_of(&fixture.get("/api/certs", &actor))["inbound"]["sha256"].clone();
        let regenerated = fixture.post(
            "/api/certs/server/self-signed",
            &serde_json::json!({}),
            &actor,
        );
        assert_eq!(
            regenerated.status,
            200,
            "{}",
            String::from_utf8_lossy(&regenerated.body)
        );
        assert_no_private_key(&regenerated);
        let body = json_of(&regenerated);
        assert_ne!(
            body["inbound"]["sha256"], before_sha,
            "重新生成后指纹必须变化"
        );
        assert_eq!(body["inbound"]["mode"], "builtin");
        assert_eq!(body["restart_required"], true);
        let sans = body["inbound"]["sans"].as_array().expect("SAN 数组");
        for expected in ["localhost", "127.0.0.1", "::1"] {
            assert!(
                sans.iter().any(|value| value == expected),
                "SAN 必须覆盖 {expected}：{sans:?}"
            );
        }

        // 无材料：`cert_pem = null`（不是错误）。
        std::fs::remove_file(fixture.paths().server_cert()).expect("删除证书");
        std::fs::remove_file(fixture.paths().server_key()).expect("删除私钥");
        let missing = fixture.get("/api/certs/server", &actor);
        assert_eq!(missing.status, 200, "无证书不是错误");
        let body = json_of(&missing);
        assert!(body["cert_pem"].is_null());
        assert_eq!(body["inbound"]["cert_present"], false);
        assert_no_private_key(&missing);
    }

    /// 连通性校验：成功载荷 + 主机／端口校验 + 超时结构化错误。
    #[test]
    fn cert_verify_reports_probe_result_and_structured_errors() {
        let mut fixture = CertFixture::new("verify", false);
        let actor = actor_with_all_capabilities("cert-admin");

        let ok = fixture.post(
            "/api/certs/verify",
            &serde_json::json!({"host": "probe.local", "port": 8443}),
            &actor,
        );
        assert_eq!(ok.status, 200, "{}", String::from_utf8_lossy(&ok.body));
        let body = json_of(&ok);
        assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(body["ok"], true);
        assert_eq!(body["host"], "probe.local");
        assert_eq!(body["port"], 8443);
        assert_eq!(body["subject"], "CN=probe.local");
        assert_eq!(body["tls_version"], "TLSv1_3");
        assert_no_private_key(&ok);

        // 缺省端口 443。
        let default_port = fixture.post(
            "/api/certs/verify",
            &serde_json::json!({"host": "probe.local"}),
            &actor,
        );
        assert_eq!(json_of(&default_port)["port"], 443);

        for (payload, expected) in [
            (
                serde_json::json!({"host": "https://probe.local"}),
                "不得包含",
            ),
            (serde_json::json!({"host": "user@probe.local"}), "不得包含"),
            (serde_json::json!({"host": "probe.local/path"}), "不得包含"),
            (
                serde_json::json!({"host": "probe.local", "port": 0}),
                "1..=65535",
            ),
            (
                serde_json::json!({"host": "probe.local", "port": 70000}),
                "1..=65535",
            ),
        ] {
            let response = fixture.post("/api/certs/verify", &payload, &actor);
            assert_eq!(response.status, 400, "{payload}");
            assert!(
                json_of(&response)["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains(expected),
                "{payload} → 响应消息须包含预期原因"
            );
        }

        // 探针失败：结构化错误信封（不返回 ok:true）。
        let mut failing = CertFixture::new("verify-timeout", true);
        let response = failing.post(
            "/api/certs/verify",
            &serde_json::json!({"host": "probe.local"}),
            &actor,
        );
        assert_eq!(response.status, 500);
        let body = json_of(&response);
        assert_eq!(body["code"], "timeout");
        assert_eq!(body["retryable"], true);
        assert!(body["ok"].is_null(), "错误信封不得携带 ok:true");
    }

    /// 重启标记：入站变更置位、根证书与读操作不置位，且置位后读面保持可见。
    #[test]
    fn restart_flag_tracks_inbound_changes_only() {
        let mut fixture = CertFixture::new("restart", false);
        let actor = actor_with_all_capabilities("cert-admin");
        assert_eq!(
            json_of(&fixture.get("/api/certs", &actor))["restart_required"],
            false
        );

        let server_pem = whcode_app::cert::read_server_material(&fixture.paths())
            .expect("读取受管材料")
            .cert_pem;
        let written = fixture.post(
            "/api/certs/ca",
            &serde_json::json!({"kind": "extra", "pem": server_pem}),
            &actor,
        );
        assert_eq!(written.status, 200);
        assert_eq!(
            json_of(&written)["restart_required"],
            false,
            "根证书变更不需要重启"
        );
        assert!(
            !fixture.restart_required.load(Ordering::Relaxed),
            "读操作与根证书写入不置位"
        );

        let off = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "off", "confirm": true}),
            &actor,
        );
        assert_eq!(json_of(&off)["restart_required"], true);
        assert!(fixture.restart_required.load(Ordering::Relaxed));
        assert_eq!(
            json_of(&fixture.get("/api/certs", &actor))["restart_required"],
            true,
            "置位后读面必须持续可见"
        );
    }

    /// 请求体上限：超出 `CERT_JSON_MAX_BYTES` 在解析前拒绝（不明文解析超限载荷）。
    #[test]
    fn cert_request_body_is_rejected_before_parsing() {
        let mut fixture = CertFixture::new("limit", false);
        let actor = actor_with_all_capabilities("cert-admin");
        let oversized = HttpRequest {
            method: Method::Post,
            path: "/api/certs/modes".to_string(),
            headers: vec![("origin".to_string(), "http://127.0.0.1".to_string())],
            body: vec![b'x'; whcode_domain::CERT_JSON_MAX_BYTES + 1],
        };
        let response = fixture.send(&oversized, &actor);
        assert_eq!(response.status, 400);
        let body = json_of(&response);
        assert_eq!(body["code"], "parse_error");
        assert!(
            body["message"].as_str().unwrap_or("").contains("上限"),
            "{body}"
        );
        // 上限内的空体按空对象处理（self-signed 只需可选 confirm）。
        let empty = HttpRequest {
            method: Method::Post,
            path: "/api/certs/server/self-signed".to_string(),
            headers: vec![("origin".to_string(), "http://127.0.0.1".to_string())],
            body: Vec::new(),
        };
        assert_eq!(fixture.send(&empty, &actor).status, 200);
    }

    /// 写审计：成功的证书变更写 `tls_config_change`，detail 不含 PEM 正文。
    #[test]
    fn cert_writes_are_audited_without_pem_bodies() {
        let mut fixture = CertFixture::new("audit", false);
        let actor = actor_with_all_capabilities("cert-admin");
        let off = fixture.post(
            "/api/certs/modes",
            &serde_json::json!({"inbound": "off", "confirm": true}),
            &actor,
        );
        assert_eq!(off.status, 200);
        let settings_rows: i64 = fixture
            .conn
            .query_row(
                "SELECT count(*) FROM audit WHERE action = 'tls_config_change' \
                 AND target = 'tls:settings'",
                [],
                |row| row.get(0),
            )
            .expect("统计审计");
        assert_eq!(
            settings_rows, 1,
            "档位变更必须写一条 tls_config_change 审计"
        );
        let (detail,): (String,) = fixture
            .conn
            .query_row(
                "SELECT CAST(detail_json AS VARCHAR) FROM audit WHERE target = 'tls:settings'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("读取审计 detail");
        assert!(
            !detail.contains("PRIVATE KEY"),
            "审计正文不得含私钥：{detail}"
        );
        assert!(!detail.contains("BEGIN CERTIFICATE"), "审计不得含 PEM 正文");
        assert!(
            detail.contains("inbound") && detail.contains("off"),
            "审计须含档位变化：{detail}"
        );
    }

    /// T251：对话尾部路由——缺参数显式报错；未知会话 `not_found`（JSON 信封与
    /// CUI 同源，不把不存在的会话伪装成“正确的空”）。
    #[test]
    fn chat_tail_route_rejects_missing_and_unknown_session() {
        let mut conn = migrated();
        let call = |conn: &mut Connection, path: &str| {
            handle_request(
                conn,
                false,
                None,
                &[],
                &HttpRequest {
                    method: Method::Get,
                    path: path.to_string(),
                    headers: Vec::new(),
                    body: Vec::new(),
                },
                &actor_with_all_capabilities("t251"),
            )
        };
        let missing = call(&mut conn, "/api/chat/tail");
        assert_eq!(missing.status, 400, "缺 session 参数必须显式报错");
        let unknown = call(&mut conn, "/api/chat/tail?session=S-NOPE");
        assert_eq!(unknown.status, 404, "未知会话必须 not_found");
        let body = String::from_utf8(unknown.body).expect("UTF-8 信封");
        assert!(body.contains("not_found"), "信封错误码必须可见：{body}");
        let projection_missing = call(&mut conn, "/api/chat/projection");
        assert_eq!(
            projection_missing.status, 400,
            "投影缺 session 必须显式报错"
        );
        let projection_unknown = call(&mut conn, "/api/chat/projection?session=S-NOPE");
        assert_eq!(projection_unknown.status, 404, "投影未知会话必须 not_found");
    }

    /// T439／FR-810：重同步端点——缺 base／epoch 不同／base 超前回快照（带原因码），
    /// 同水位回空 resume；缺参数与未知会话保持既有显式错误。
    #[test]
    fn usage_endpoint_returns_totals_and_turns() {
        fn seed(conn: &Connection, seq: i64, session: &str, kind: &str, payload: &str, ts: i64) {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, kind, payload_json, ts,
                                     persistence_level)
                 VALUES (?, ?, ?, ?, CAST(? AS JSON)::VARIANT, make_timestamp(?), 'redacted')",
                duckdb::params![seq, format!("EV-{seq}"), session, kind, payload, ts],
            )
            .expect("插入事件");
        }

        let mut conn = migrated();
        let actor = actor_with_all_capabilities("rec006-usage");
        let create = handle_request(
            &mut conn,
            false,
            None,
            &[],
            &method_with_json(
                Method::Post,
                "/api/sessions/new",
                &serde_json::json!({ "title": "用量会话" }),
            ),
            &actor,
        );
        assert_eq!(create.status, 201);
        let created: serde_json::Value =
            serde_json::from_slice(&create.body).expect("会话 JSON 信封");
        let session = created["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        seed(
            &conn,
            1,
            &session,
            "TurnStarted",
            r#"{"kind":"TurnStarted","turn_id":"T-1"}"#,
            1_000,
        );
        seed(
            &conn,
            2,
            &session,
            "RequestStarted",
            r#"{"kind":"RequestStarted","turn_id":"T-1","request_id":"R-1","iteration":1}"#,
            2_000,
        );
        seed(
            &conn,
            3,
            &session,
            "RequestCompleted",
            r#"{"kind":"RequestCompleted","turn_id":"T-1","request_id":"R-1","iteration":1,"usage":{"prompt_tokens":7,"completion_tokens":3}}"#,
            3_000,
        );
        seed(
            &conn,
            4,
            &session,
            "TurnFinished",
            r#"{"kind":"TurnFinished","turn_id":"T-1","termination_reason":"model_finished","iterations":1}"#,
            4_000,
        );

        let response = handle_request(
            &mut conn,
            false,
            None,
            &[],
            &HttpRequest {
                method: Method::Get,
                path: format!("/api/usage?session={session}"),
                headers: Vec::new(),
                body: Vec::new(),
            },
            &actor,
        );
        assert_eq!(response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("用量 JSON");
        assert_eq!(body["totals"]["turns"], 1);
        assert_eq!(body["totals"]["model_requests"], 1);
        assert_eq!(body["totals"]["input_tokens"], 7);
        assert_eq!(body["totals"]["output_tokens"], 3);
        assert_eq!(body["turns"][0]["turn_id"], "T-1");
        assert_eq!(body["turns"][0]["status"], "completed");

        // 缺 session 参数：显式错误，不得以零报告冒充。
        let missing = handle_request(
            &mut conn,
            false,
            None,
            &[],
            &HttpRequest {
                method: Method::Get,
                path: "/api/usage".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
            },
            &actor,
        );
        assert_ne!(missing.status, 200, "缺 session 参数必须报错");
    }

    #[test]
    fn projection_resync_returns_snapshot_or_resume_by_base() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("t439-resync");
        let create = handle_request(
            &mut conn,
            false,
            None,
            &[],
            &method_with_json(
                Method::Post,
                "/api/sessions/new",
                &serde_json::json!({ "title": "重同步会话" }),
            ),
            &actor,
        );
        assert_eq!(create.status, 201);
        let created: serde_json::Value =
            serde_json::from_slice(&create.body).expect("会话 JSON 信封");
        let session = created["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let call = |conn: &mut Connection, path: &str| {
            handle_request(
                conn,
                false,
                None,
                &[],
                &HttpRequest {
                    method: Method::Get,
                    path: path.to_string(),
                    headers: Vec::new(),
                    body: Vec::new(),
                },
                &actor_with_all_capabilities("t439-resync"),
            )
        };
        let snapshot = call(
            &mut conn,
            &format!("/api/chat/projection?session={session}"),
        );
        assert_eq!(snapshot.status, 200);
        let snapshot: serde_json::Value =
            serde_json::from_slice(&snapshot.body).expect("投影 JSON");
        let epoch = snapshot["epoch"].as_str().expect("epoch").to_string();
        let seq = snapshot["seq"].as_u64().expect("seq");
        assert!(!epoch.is_empty());

        // 同水位：空 resume（不需要传快照）。
        let resume = call(
            &mut conn,
            &format!("/api/chat/projection/resync?session={session}&epoch={epoch}&seq={seq}"),
        );
        assert_eq!(resume.status, 200);
        let resume: serde_json::Value = serde_json::from_slice(&resume.body).expect("resync JSON");
        assert_eq!(resume["mode"], "resume");
        assert_eq!(resume["deltas"].as_array().map(Vec::len), Some(0));

        // 无 base：快照 + no_base。
        let no_base = call(
            &mut conn,
            &format!("/api/chat/projection/resync?session={session}"),
        );
        let no_base: serde_json::Value =
            serde_json::from_slice(&no_base.body).expect("resync JSON");
        assert_eq!(no_base["mode"], "snapshot");
        assert_eq!(no_base["reason"], "no_base");
        assert!(no_base["snapshot"]["rows"].is_array());

        // epoch 不同：快照 + epoch_mismatch。
        let other_epoch = call(
            &mut conn,
            &format!("/api/chat/projection/resync?session={session}&epoch=ep-other&seq=0"),
        );
        let other_epoch: serde_json::Value =
            serde_json::from_slice(&other_epoch.body).expect("resync JSON");
        assert_eq!(other_epoch["reason"], "epoch_mismatch");

        // base 超前：不信任客户端水位，回快照。
        let ahead = call(
            &mut conn,
            &format!(
                "/api/chat/projection/resync?session={session}&epoch={epoch}&seq={}",
                seq + 1
            ),
        );
        let ahead: serde_json::Value = serde_json::from_slice(&ahead.body).expect("resync JSON");
        assert_eq!(ahead["mode"], "snapshot");
        assert_eq!(ahead["reason"], "base_ahead");

        // 非法 seq：显式 parse_error，不当作 0 处理。
        let invalid = call(
            &mut conn,
            &format!("/api/chat/projection/resync?session={session}&epoch={epoch}&seq=abc"),
        );
        assert_eq!(invalid.status, 400);
    }

    /// T439／FR-810：请求体 `commandId` 提取——缺字段非 JSON 为 `None`；非法值显式报错。
    #[test]
    fn command_id_extraction_is_explicit() {
        assert_eq!(request_command_id(b"").expect("空体"), None);
        assert_eq!(
            request_command_id(br#"{"title":"x"}"#).expect("无 commandId"),
            None
        );
        assert_eq!(
            request_command_id(br#"{"title":"x","commandId":"cmd-1"}"#).expect("合法"),
            Some("cmd-1".to_string())
        );
        let err = request_command_id(br#"{"commandId":3}"#).expect_err("非字符串必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
        let err = request_command_id(br#"{"commandId":"a b"}"#).expect_err("空白必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
    }

    /// T439／FR-810：幂等响应台账——只记 2xx（调用方判定）、同 ID 覆盖、容量有界。
    #[test]
    fn command_ledger_is_bounded_and_replays() {
        let mut ledger = CommandLedger::new();
        assert!(ledger.is_empty());
        ledger.record(
            "cmd-1",
            HttpResponse::json(201, &serde_json::json!({"n": 1})),
        );
        let cached = ledger.get("cmd-1").expect("命中");
        assert_eq!(cached.status, 201);
        // 同 ID 覆盖为最新响应。
        ledger.record(
            "cmd-2",
            HttpResponse::json(200, &serde_json::json!({"n": 2})),
        );
        ledger.record(
            "cmd-1",
            HttpResponse::json(200, &serde_json::json!({"n": 3})),
        );
        assert_eq!(ledger.get("cmd-1").map(|r| r.status), Some(200));
        for index in 0..(MAX_COMMAND_RESPONSES + 5) {
            ledger.record(
                &format!("cmd-extra-{index}"),
                HttpResponse::json(200, &serde_json::json!({})),
            );
        }
        assert!(ledger.len() <= MAX_COMMAND_RESPONSES, "台账必须有界");
        assert!(ledger.get("cmd-1").is_none(), "最旧记录被淘汰");
    }

    /// 有界性（NFR-215）：超单条上限不记账；总量超预算淘汰最旧。
    #[test]
    fn command_ledger_bounds_cached_bytes() {
        let mut ledger = CommandLedger::new();
        ledger.record(
            "too-big",
            HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: vec![0u8; MAX_COMMAND_RESPONSE_BYTES + 1],
            },
        );
        assert!(ledger.get("too-big").is_none(), "超单条上限不记账");

        for index in 0..(MAX_COMMAND_RESPONSE_TOTAL_BYTES / MAX_COMMAND_RESPONSE_BYTES + 2) {
            ledger.record(
                &format!("cmd-bytes-{index}"),
                HttpResponse {
                    status: 200,
                    headers: Vec::new(),
                    body: vec![0u8; MAX_COMMAND_RESPONSE_BYTES],
                },
            );
        }
        assert!(
            ledger.cached_bytes() <= MAX_COMMAND_RESPONSE_TOTAL_BYTES,
            "缓存字节必须有界"
        );
    }

    /// T447／FR-818：`GET/POST /api/goal` 读、设置／替换、恢复；未知 action、缺
    /// session／text 显式拒绝；从未设置时 `goal` 为 null（正确的空）。
    #[test]
    fn goal_routes_set_read_resume_and_reject_bad_input() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("tester");
        let session = whcode_app::new_session(
            &conn,
            &whcode_app::DefaultPolicy,
            &actor,
            whcode_app::NewSession {
                title: "目标会话".to_string(),
                model: None,
                cwd: None,
            },
            1_700_000_000_000,
        )
        .expect("会话")
        .id;
        let call = |conn: &mut Connection, request: &HttpRequest| {
            handle_request(
                conn,
                false,
                None,
                &security::ALLOWED_ORIGINS,
                request,
                &actor,
            )
        };

        let response = call(
            &mut conn,
            &request(Method::Get, &format!("/api/goal?session={session}"), false),
        );
        assert_eq!(response.status, 200);
        let body = json_of(&response);
        assert!(body["goal"].is_null(), "从未设置必须是正确的空");

        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({ "session": session, "text": "完成 G4" }),
            ),
        );
        assert_eq!(response.status, 200);
        let body = json_of(&response);
        assert_eq!(body["goal"]["text"], "完成 G4");
        assert_eq!(body["goal"]["status"], "active");

        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({ "session": session, "action": "resume" }),
            ),
        );
        assert_eq!(response.status, 200, "恢复既有目标");

        // 随目标设验证命令 / 单独设改 / 立即验证在未注入 shell 治理时显式拒绝。
        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({
                    "session": session,
                    "text": "完成 G4",
                    "verify": "cargo test"
                }),
            ),
        );
        assert_eq!(response.status, 200);
        let body = json_of(&response);
        assert_eq!(body["goal"]["verify"], "cargo test");

        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({
                    "session": session,
                    "action": "verify-command",
                    "command": "cargo test --all"
                }),
            ),
        );
        assert_eq!(response.status, 200);
        let body = json_of(&response);
        assert_eq!(body["goal"]["verify"], "cargo test --all");
        assert_eq!(body["goal"]["text"], "完成 G4", "改命令不改目标文本");

        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({ "session": session, "action": "verify" }),
            ),
        );
        assert_eq!(response.status, 400, "未启用 shell 治理时验证不可用");
        assert!(
            json_of(&response)["message"]
                .as_str()
                .is_some_and(|message| message.contains("验证不可用")),
            "错误须可操作"
        );

        // 未知 action、缺 session、缺 text 都显式拒绝。
        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({ "session": session, "action": "pause" }),
            ),
        );
        assert_eq!(response.status, 400);
        let response = call(&mut conn, &request(Method::Get, "/api/goal", false));
        assert_eq!(response.status, 400);
        let response = call(
            &mut conn,
            &method_with_json(
                Method::Post,
                "/api/goal",
                &serde_json::json!({ "session": session }),
            ),
        );
        assert_eq!(response.status, 400);
    }

    /// 安全审计 2026-12-20：Debug 不得输出头值与请求体（可能含凭据）。
    #[test]
    fn http_request_debug_omits_header_values_and_body() {
        let request = HttpRequest {
            method: Method::Post,
            path: "/api/x".to_string(),
            headers: vec![
                (
                    "authorization".to_string(),
                    "Bearer secret-value".to_string(),
                ),
                ("content-type".to_string(), "application/json".to_string()),
            ],
            body: b"secret-body".to_vec(),
        };
        let debug = format!("{request:?}");
        assert!(debug.contains("authorization"), "头名可保留：{debug}");
        assert!(!debug.contains("secret-value"), "头值不得输出：{debug}");
        assert!(!debug.contains("secret-body"), "请求体不得输出：{debug}");
        assert!(debug.contains("body_len"), "{debug}");
    }
}
