//! HTTP 基础类型与最小请求解析（从 `api.rs` 抽出，SA-002；M6 口径）。
//!
//! 只含协议层的最小类型与解析：方法、请求、响应、请求解析与错误响应构造；
//! 认证、Origin 检查与路由仍在 [`crate::api`]。解析规则不变：不支持分块传输，
//! 重复 `Content-Length` 拒绝，体长按路径校验（`security::check_message_size_for_path`）。

use whcode_domain::{ErrorCode, WhError};

use crate::security;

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

/// 错误 → HTTP 响应（状态码映射 + 统一 JSON 形状）。
#[must_use]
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
