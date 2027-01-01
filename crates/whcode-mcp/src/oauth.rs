//! # MCP OAuth 客户端安全原语（ZA-019；FR-820／T449）
//!
//! 本模块只实现**可离线判定、可测**的授权规范原语，不含浏览器交互与网络发现——
//! 交互式授权码流程（打开浏览器、回环回调监听、令牌持久化位置）属应用层决策，
//! 见 ZA-019 报告“待用户批准的决策点”。
//!
//! 覆盖的一手规范（联网核验，访问 2026-12-27）：
//! - MCP Authorization：OAuth 2.1；PKCE 强制 S256；`code_challenge_methods_supported`
//!   缺失即拒绝；`resource` 参数（RFC 8707）在授权与令牌请求中都必须携带；
//!   令牌只经 `Authorization: Bearer`，401 表示无效/过期；禁止令牌透传。
//! - RFC 7636（PKCE）：verifier 43—128 个 unreserved 字符；S256 挑战为
//!   `BASE64URL-ENCODE(SHA256(ASCII(verifier)))`，无填充。
//! - RFC 8707（Resource Indicators）：`resource` 为绝对 URI，不得含 fragment。
//! - RFC 9728（Protected Resource Metadata）、RFC 8414（Authorization Server Metadata）。
//!
//! 安全口径：令牌一律不进入日志、事件、错误消息与测试断言；[`TokenResponse`] 与
//! [`AccessToken`] 的 `Debug` 已脱敏。默认拒绝：未信任服务器由 `crate::trust` 把关，
//! 本层不改变该边界。

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;
use std::time::Instant;

use serde_json::Value;
use sha2::{Digest, Sha256};
use whcode_domain::{ErrorCode, WhError};

/// PKCE verifier 最小长度（RFC 7636 §4.1）。
pub const PKCE_VERIFIER_MIN_LEN: usize = 43;
/// PKCE verifier 最大长度（RFC 7636 §4.1）。
pub const PKCE_VERIFIER_MAX_LEN: usize = 128;
/// 32 字节熵经 base64url 编码恰为 43 字符（RFC 7636 §4.1 NOTE 推荐）。
pub const PKCE_MIN_ENTROPY_BYTES: usize = 32;

/// `authorization_servers` 条目上限（防恶意元数据膨胀）。
pub const MAX_AUTHORIZATION_SERVERS: usize = 16;
/// 元数据中的 URI 字符上限。
pub const MAX_METADATA_URI_CHARS: usize = 2048;
/// 访问令牌字符上限（超长视为非法）。
pub const MAX_ACCESS_TOKEN_CHARS: usize = 8192;

/// base64url（RFC 4648 §5，URL 安全字母表，去尾部 `=` 填充）。
#[must_use]
pub fn base64url_no_pad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        match chunk.len() {
            1 => {}
            2 => out.push(ALPHABET[((n >> 6) & 0x3f) as usize] as char),
            _ => {
                out.push(ALPHABET[((n >> 6) & 0x3f) as usize] as char);
                out.push(ALPHABET[(n & 0x3f) as usize] as char);
            }
        }
    }
    out
}

/// 百分号编码（RFC 3986）：仅保留 unreserved（`A-Z a-z 0-9 - . _ ~`），其余编码为大写 `%XX`。
#[must_use]
pub fn percent_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 0x0f)] as char);
        }
    }
    out
}

/// verifier 是否满足 RFC 7636 的字符集与长度约束。
#[must_use]
pub fn is_valid_code_verifier(verifier: &str) -> bool {
    let len = verifier.chars().count();
    (PKCE_VERIFIER_MIN_LEN..=PKCE_VERIFIER_MAX_LEN).contains(&len)
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// PKCE S256 挑战：`BASE64URL-ENCODE(SHA256(ASCII(verifier)))`（无填充）。
#[must_use]
pub fn code_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_no_pad(digest.as_slice())
}

/// PKCE 配对（verifier 与 S256 challenge）。`Debug` 对 verifier 脱敏。
pub struct PkcePair {
    verifier: String,
    challenge: String,
}

impl PkcePair {
    /// 由既有 verifier 构造（校验字符集与长度）。
    ///
    /// # Errors
    ///
    /// verifier 不满足 RFC 7636 约束时返回 [`ErrorCode::ParseError`]。
    pub fn new(verifier: &str) -> Result<Self, WhError> {
        if !is_valid_code_verifier(verifier) {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!(
                    "PKCE verifier 非法（需 {PKCE_VERIFIER_MIN_LEN}—{PKCE_VERIFIER_MAX_LEN} 个 unreserved 字符）"
                ),
            ));
        }
        Ok(Self {
            challenge: code_challenge_s256(verifier),
            verifier: verifier.to_string(),
        })
    }

    /// 由熵字节派生（至少 [`PKCE_MIN_ENTROPY_BYTES`]；base64url 后作为 verifier）。
    ///
    /// # Errors
    ///
    /// 熵不足或编码后超出长度上限时返回 [`ErrorCode::ParseError`]。
    pub fn from_entropy(bytes: &[u8]) -> Result<Self, WhError> {
        if bytes.len() < PKCE_MIN_ENTROPY_BYTES {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!("PKCE 熵不足：至少需要 {PKCE_MIN_ENTROPY_BYTES} 字节"),
            ));
        }
        let verifier = base64url_no_pad(bytes);
        Self::new(&verifier)
    }

    /// verifier（令牌请求时回送；勿记录）。
    #[must_use]
    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    /// S256 challenge（授权请求时携带）。
    #[must_use]
    pub fn challenge(&self) -> &str {
        &self.challenge
    }

    /// 挑战方法（恒为 `S256`；本客户端不实现 `plain`）。
    #[must_use]
    pub fn method(&self) -> &'static str {
        "S256"
    }
}

impl fmt::Debug for PkcePair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PkcePair")
            .field("verifier", &"<redacted>")
            .field("challenge", &self.challenge)
            .finish()
    }
}

/// RFC 9728 受保护资源元数据（只取客户端需要的字段，全部有界）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProtectedResourceMetadata {
    /// 资源标识（用于 `resource` 参数与令牌受众校验）。
    pub resource: Option<String>,
    /// 该资源信任的授权服务器列表。
    pub authorization_servers: Vec<String>,
    /// 支持的 bearer 令牌承载方式。
    pub bearer_methods_supported: Vec<String>,
}

fn bound_uri(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_METADATA_URI_CHARS {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 解析受保护资源元数据（`/.well-known/oauth-protected-resource` 或
/// `WWW-Authenticate: resource_metadata` 指向的 JSON）。
///
/// # Errors
///
/// 顶层非对象时返回 [`ErrorCode::ParseError`]。缺 `authorization_servers` 不报错，
/// 由调用方按“无法发现授权服务器”显式失败。
pub fn parse_protected_resource_metadata(
    value: &Value,
) -> Result<ProtectedResourceMetadata, WhError> {
    let Some(object) = value.as_object() else {
        return Err(WhError::parse_error(
            "MCP OAuth 受保护资源元数据必须是 JSON 对象",
        ));
    };
    let resource = object
        .get("resource")
        .and_then(Value::as_str)
        .and_then(bound_uri);
    let mut authorization_servers = Vec::new();
    if let Some(servers) = object
        .get("authorization_servers")
        .and_then(Value::as_array)
    {
        for entry in servers {
            if authorization_servers.len() >= MAX_AUTHORIZATION_SERVERS {
                break;
            }
            if let Some(uri) = entry.as_str().and_then(bound_uri) {
                authorization_servers.push(uri);
            }
        }
    }
    let bearer_methods_supported = object
        .get("bearer_methods_supported")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .take(8)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(ProtectedResourceMetadata {
        resource,
        authorization_servers,
        bearer_methods_supported,
    })
}

/// RFC 8414 授权服务器元数据（只取客户端需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthorizationServerMetadata {
    /// 授权端点。
    pub authorization_endpoint: Option<String>,
    /// 令牌端点。
    pub token_endpoint: Option<String>,
    /// 动态客户端注册端点（可选）。
    pub registration_endpoint: Option<String>,
    /// 支持的 PKCE 挑战方法（必须含 `S256` 才能继续）。
    pub code_challenge_methods_supported: Vec<String>,
    /// 支持的 scope。
    pub scopes_supported: Vec<String>,
}

/// 解析授权服务器元数据。
///
/// # Errors
///
/// 顶层非对象时返回 [`ErrorCode::ParseError`]。
pub fn parse_authorization_server_metadata(
    value: &Value,
) -> Result<AuthorizationServerMetadata, WhError> {
    let Some(object) = value.as_object() else {
        return Err(WhError::parse_error(
            "MCP OAuth 授权服务器元数据必须是 JSON 对象",
        ));
    };
    let uri_field = |name: &str| object.get(name).and_then(Value::as_str).and_then(bound_uri);
    let strings = |name: &str| {
        object
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .take(64)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(AuthorizationServerMetadata {
        authorization_endpoint: uri_field("authorization_endpoint"),
        token_endpoint: uri_field("token_endpoint"),
        registration_endpoint: uri_field("registration_endpoint"),
        code_challenge_methods_supported: strings("code_challenge_methods_supported"),
        scopes_supported: strings("scopes_supported"),
    })
}

/// 校验授权服务器支持 PKCE S256（MCP：缺失即拒绝，不得降级到 `plain`）。
///
/// # Errors
///
/// `code_challenge_methods_supported` 不含 `S256` 时返回 [`ErrorCode::NotSupported`]。
pub fn require_pkce_s256(metadata: &AuthorizationServerMetadata) -> Result<(), WhError> {
    let supported = metadata
        .code_challenge_methods_supported
        .iter()
        .any(|method| method.eq_ignore_ascii_case("S256"));
    if supported {
        Ok(())
    } else {
        Err(WhError::new(
            ErrorCode::NotSupported,
            "MCP OAuth 授权服务器未声明 PKCE S256（code_challenge_methods_supported），拒绝继续",
        ))
    }
}

/// 授权码流程的授权请求参数（构造授权 URL 用）。
pub struct AuthorizationRequest {
    /// 客户端标识（预注册 / Client ID Metadata / DCR 取得）。
    pub client_id: String,
    /// 回环回调 URI。
    pub redirect_uri: String,
    /// 请求的 scope（可选）。
    pub scope: Option<String>,
    /// 防 CSRF 的 state（调用方生成；本函数只透传并编码）。
    pub state: String,
    /// S256 challenge。
    pub code_challenge: String,
    /// 目标资源（MCP 服务器 canonical URI，RFC 8707）。
    pub resource: String,
}

impl std::fmt::Debug for AuthorizationRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizationRequest")
            .field("client_id", &self.client_id)
            .field("redirect_uri", &self.redirect_uri)
            .field("scope", &self.scope)
            .field("state", &"<redacted>")
            .field("code_challenge", &self.code_challenge)
            .field("resource", &self.resource)
            .finish()
    }
}

/// 构造授权码流程的授权 URL（`response_type=code` + PKCE S256 + `resource`）。
///
/// # Errors
///
/// 端点非绝对 URI 或 `resource` 非法时返回 [`ErrorCode::ParseError`]。
pub fn build_authorization_url(
    authorization_endpoint: &str,
    request: &AuthorizationRequest,
) -> Result<String, WhError> {
    if !authorization_endpoint.starts_with("https://")
        && !authorization_endpoint.starts_with("http://")
    {
        return Err(WhError::parse_error(
            "MCP OAuth 授权端点必须是绝对 http(s) URI",
        ));
    }
    // 校验并规范化 resource（RFC 8707）。
    let resource = canonical_resource_uri(&request.resource)?;
    let separator = if authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    let mut url = String::with_capacity(authorization_endpoint.len() + 256);
    url.push_str(authorization_endpoint);
    url.push(separator);
    url.push_str("response_type=code");
    url.push_str("&client_id=");
    url.push_str(&percent_encode(&request.client_id));
    url.push_str("&redirect_uri=");
    url.push_str(&percent_encode(&request.redirect_uri));
    if let Some(scope) = &request.scope {
        url.push_str("&scope=");
        url.push_str(&percent_encode(scope));
    }
    url.push_str("&state=");
    url.push_str(&percent_encode(&request.state));
    url.push_str("&code_challenge=");
    url.push_str(&percent_encode(&request.code_challenge));
    url.push_str("&code_challenge_method=S256");
    url.push_str("&resource=");
    url.push_str(&percent_encode(&resource));
    Ok(url)
}

/// 规范化 `resource`（RFC 8707）：绝对 URI、无 fragment、scheme/host 小写、去尾斜杠。
///
/// # Errors
///
/// 缺 scheme、含 fragment 或超长时返回 [`ErrorCode::ParseError`]。
pub fn canonical_resource_uri(url: &str) -> Result<String, WhError> {
    let trimmed = url.trim();
    if trimmed.chars().count() > MAX_METADATA_URI_CHARS {
        return Err(WhError::parse_error("resource URI 超长"));
    }
    if trimmed.contains('#') {
        return Err(WhError::parse_error(
            "resource URI 不得包含 fragment（RFC 8707）",
        ));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(WhError::parse_error(
            "resource 必须是绝对 URI（缺 scheme，RFC 8707）",
        ));
    };
    if scheme.is_empty() || rest.is_empty() {
        return Err(WhError::parse_error("resource URI 非法"));
    }
    // host 段（到首个 '/', '?' 为止）小写；路径与查询原样保留。
    let (authority, tail) = match rest.find(['/', '?']) {
        Some(pos) => (&rest[..pos], &rest[pos..]),
        None => (rest, ""),
    };
    let authority_lower = authority.to_ascii_lowercase();
    let mut canonical = format!("{scheme}://{authority_lower}{tail}");
    // 去尾斜杠（RFC 8707 / MCP：除非语义需要，否则用无尾斜杠形式）。仅剥离根路径 "/"。
    if tail == "/" && canonical.ends_with('/') {
        canonical.pop();
    }
    Ok(canonical)
}

/// OAuth 令牌端点响应（`Debug` 对令牌脱敏）。
#[derive(Clone, PartialEq, Eq)]
pub struct TokenResponse {
    /// 访问令牌（勿记录）。
    pub access_token: String,
    /// 令牌类型（必须为 Bearer）。
    pub token_type: String,
    /// 有效期（秒）。
    pub expires_in: Option<u64>,
    /// 刷新令牌（可选；勿记录）。
    pub refresh_token: Option<String>,
    /// 授予的 scope。
    pub scope: Option<String>,
}

impl fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenResponse")
            .field("access_token", &"<redacted>")
            .field("token_type", &self.token_type)
            .field("expires_in", &self.expires_in)
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<redacted>"),
            )
            .field("scope", &self.scope)
            .finish()
    }
}

/// 解析令牌端点响应。`token_type` 必须是 `Bearer`（大小写不敏感）。
///
/// # Errors
///
/// 缺 `access_token`、`token_type` 非 Bearer 或超长时返回 [`ErrorCode::ParseError`]。
pub fn parse_token_response(value: &Value) -> Result<TokenResponse, WhError> {
    let Some(object) = value.as_object() else {
        return Err(WhError::parse_error("MCP OAuth 令牌响应必须是 JSON 对象"));
    };
    let access_token = object
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty() && token.chars().count() <= MAX_ACCESS_TOKEN_CHARS)
        .ok_or_else(|| WhError::parse_error("令牌响应缺少有效的 access_token"))?
        .to_string();
    let token_type = object
        .get("token_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !token_type.eq_ignore_ascii_case("bearer") {
        return Err(WhError::new(
            ErrorCode::NotSupported,
            "MCP OAuth 令牌类型必须是 Bearer",
        ));
    }
    let refresh_token = object
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty() && token.chars().count() <= MAX_ACCESS_TOKEN_CHARS)
        .map(str::to_string);
    Ok(TokenResponse {
        access_token,
        token_type,
        expires_in: object.get("expires_in").and_then(Value::as_u64),
        refresh_token,
        scope: object
            .get("scope")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// 不透明访问令牌包装（`Debug` 脱敏；显式取值经 [`AccessToken::value`]）。
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken {
    token: String,
}

impl AccessToken {
    /// 由原始令牌构造。
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
        }
    }

    /// 取值（仅用于设置 `Authorization` 头；勿记录）。
    #[must_use]
    pub fn value(&self) -> &str {
        &self.token
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(<redacted>)")
    }
}

/// 单条缓存令牌。
struct CachedToken {
    token: String,
    expires_at: Option<Instant>,
}

/// 有界、可撤销、可过期的进程内令牌缓存（`resource` → 令牌）。
///
/// “可撤销”：调用 [`TokenCache::revoke`] 立即失效某资源的令牌（用户断开授权、
/// 服务器返回 401、配置变更）。容量封顶，超出按资源键序淘汰。
pub struct TokenCache {
    inner: Mutex<BTreeMap<String, CachedToken>>,
    capacity: usize,
}

impl std::fmt::Debug for TokenCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let entries = self.inner.lock().map_or(0, |guard| guard.len());
        f.debug_struct("TokenCache")
            .field("entries", &entries)
            .field("capacity", &self.capacity)
            .finish()
    }
}

impl Default for TokenCache {
    fn default() -> Self {
        Self::with_capacity(64)
    }
}

impl TokenCache {
    /// 以容量上限构造。
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(BTreeMap::new()),
            capacity: capacity.max(1),
        }
    }

    /// 读取未过期令牌；过期即移除并返回 `None`。
    #[must_use]
    pub fn get(&self, resource: &str, now: Instant) -> Option<AccessToken> {
        let mut inner = self.inner.lock().ok()?;
        if inner
            .get(resource)
            .is_some_and(|entry| entry.expires_at.is_some_and(|deadline| now >= deadline))
        {
            inner.remove(resource);
            return None;
        }
        inner
            .get(resource)
            .map(|entry| AccessToken::new(entry.token.clone()))
    }

    /// 写入令牌（`expires_at` 为绝对过期时刻；`None` 表示不过期）。
    pub fn put(&self, resource: &str, token: AccessToken, expires_at: Option<Instant>) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        if !inner.contains_key(resource)
            && inner.len() >= self.capacity
            && let Some(first) = inner.keys().next().cloned()
        {
            inner.remove(&first);
        }
        inner.insert(
            resource.to_string(),
            CachedToken {
                token: token.token,
                expires_at,
            },
        );
    }

    /// 撤销某资源的令牌；返回是否命中移除。
    pub fn revoke(&self, resource: &str) -> bool {
        self.inner
            .lock()
            .map(|mut inner| inner.remove(resource).is_some())
            .unwrap_or(false)
    }

    /// 当前条目数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.lock().map(|inner| inner.len()).unwrap_or(0)
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// RFC 7636 Appendix B 官方测试向量：verifier 与对应 S256 challenge。
    #[test]
    fn pkce_s256_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = code_challenge_s256(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let pair = PkcePair::new(verifier).expect("合法 verifier");
        assert_eq!(pair.challenge(), challenge);
        assert_eq!(pair.method(), "S256");
        assert!(!format!("{pair:?}").contains(verifier), "Debug 必须脱敏");
    }

    #[test]
    fn base64url_matches_rfc4648_vector() {
        // RFC 4648 / RFC 7636 附录 A：octets {3,236,255,224,193} → "A-z_4ME"
        assert_eq!(base64url_no_pad(&[3, 236, 255, 224, 193]), "A-z_4ME");
        assert_eq!(base64url_no_pad(b""), "");
    }

    #[test]
    fn verifier_validation_bounds() {
        assert!(!is_valid_code_verifier("short"));
        assert!(!is_valid_code_verifier(&"a".repeat(129)));
        assert!(is_valid_code_verifier(&"a".repeat(43)));
        assert!(is_valid_code_verifier(&"a".repeat(128)));
        // 非法字符（空格）。
        assert!(!is_valid_code_verifier(&format!("{} ", "a".repeat(43))));
        assert!(PkcePair::new("short").is_err());
        assert!(PkcePair::from_entropy(&[0u8; 8]).is_err(), "熵不足拒绝");
        assert!(PkcePair::from_entropy(&[7u8; 32]).is_ok(), "32 字节熵足够");
    }

    #[test]
    fn protected_resource_metadata_parsing() {
        let meta = parse_protected_resource_metadata(&json!({
            "resource": "https://mcp.example.com",
            "authorization_servers": ["https://auth.example.com"],
            "bearer_methods_supported": ["header"]
        }))
        .expect("解析");
        assert_eq!(meta.resource.as_deref(), Some("https://mcp.example.com"));
        assert_eq!(meta.authorization_servers, vec!["https://auth.example.com"]);
        assert!(parse_protected_resource_metadata(&json!([])).is_err());

        // 超量 authorization_servers 有界截断。
        let many: Vec<String> = (0..(MAX_AUTHORIZATION_SERVERS + 5))
            .map(|index| format!("https://a{index}.example.com"))
            .collect();
        let meta = parse_protected_resource_metadata(&json!({"authorization_servers": many}))
            .expect("解析");
        assert_eq!(meta.authorization_servers.len(), MAX_AUTHORIZATION_SERVERS);
    }

    #[test]
    fn authorization_server_metadata_and_pkce_gate() {
        let ok = parse_authorization_server_metadata(&json!({
            "authorization_endpoint": "https://auth.example.com/authorize",
            "token_endpoint": "https://auth.example.com/token",
            "code_challenge_methods_supported": ["S256"]
        }))
        .expect("解析");
        assert!(require_pkce_s256(&ok).is_ok());

        // 缺 S256（只有 plain）→ 拒绝（MCP：不得降级）。
        let plain = parse_authorization_server_metadata(&json!({
            "code_challenge_methods_supported": ["plain"]
        }))
        .expect("解析");
        let err = require_pkce_s256(&plain).expect_err("缺 S256 必须拒绝");
        assert_eq!(err.code, ErrorCode::NotSupported);

        let absent = parse_authorization_server_metadata(&json!({})).expect("解析");
        assert!(require_pkce_s256(&absent).is_err(), "缺声明必须拒绝");
    }

    #[test]
    fn token_response_parsing_and_redaction() {
        let token = parse_token_response(&json!({
            "access_token": "secret-access-value",
            "token_type": "Bearer",
            "expires_in": 3600,
            "refresh_token": "secret-refresh-value",
            "scope": "read"
        }))
        .expect("解析");
        assert_eq!(token.access_token, "secret-access-value");
        assert_eq!(token.expires_in, Some(3600));
        let debug = format!("{token:?}");
        assert!(
            !debug.contains("secret-access-value"),
            "访问令牌不得出现在 Debug"
        );
        assert!(
            !debug.contains("secret-refresh-value"),
            "刷新令牌不得出现在 Debug"
        );

        // token_type 非 Bearer → 拒绝。
        let err = parse_token_response(&json!({
            "access_token": "x",
            "token_type": "mac"
        }))
        .expect_err("非 Bearer 拒绝");
        assert_eq!(err.code, ErrorCode::NotSupported);

        // 缺 access_token → 拒绝。
        assert!(parse_token_response(&json!({"token_type": "Bearer"})).is_err());
    }

    #[test]
    fn authorization_url_carries_pkce_and_resource() {
        let pair = PkcePair::new(&"a".repeat(43)).expect("verifier");
        let url = build_authorization_url(
            "https://auth.example.com/authorize",
            &AuthorizationRequest {
                client_id: "client-1".to_string(),
                redirect_uri: "http://127.0.0.1:12345/callback".to_string(),
                scope: Some("mcp:read".to_string()),
                state: "xyz".to_string(),
                code_challenge: pair.challenge().to_string(),
                resource: "https://MCP.Example.com/".to_string(),
            },
        )
        .expect("构造");
        assert!(url.starts_with("https://auth.example.com/authorize?"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("&state=xyz"));
        // resource 已规范化：host 小写、去尾斜杠，并百分号编码。
        assert!(
            url.contains("resource=https%3A%2F%2Fmcp.example.com"),
            "resource 必须规范化并编码：{url}"
        );
        // redirect_uri 编码。
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A12345%2Fcallback"));
    }

    #[test]
    fn canonical_resource_uri_rules() {
        assert_eq!(
            canonical_resource_uri("https://MCP.Example.COM/").expect("合法"),
            "https://mcp.example.com"
        );
        assert_eq!(
            canonical_resource_uri("https://mcp.example.com/server/mcp").expect("合法"),
            "https://mcp.example.com/server/mcp"
        );
        assert!(
            canonical_resource_uri("mcp.example.com").is_err(),
            "缺 scheme"
        );
        assert!(
            canonical_resource_uri("https://mcp.example.com#frag").is_err(),
            "含 fragment"
        );
    }

    #[test]
    fn token_cache_expiry_and_revoke() {
        let cache = TokenCache::with_capacity(4);
        let now = Instant::now();
        cache.put(
            "r1",
            AccessToken::new("tok-1"),
            Some(now + std::time::Duration::from_secs(10)),
        );
        assert!(cache.get("r1", now).is_some(), "TTL 内命中");
        // 过期后 miss。
        assert!(
            cache
                .get("r1", now + std::time::Duration::from_secs(11))
                .is_none(),
            "过期失效"
        );
        // 不过期令牌。
        cache.put("r2", AccessToken::new("tok-2"), None);
        assert!(cache.get("r2", now).is_some());
        // 撤销。
        assert!(cache.revoke("r2"));
        assert!(!cache.revoke("r2"));
        assert!(cache.get("r2", now).is_none());
        // 有界：容量 4，写 6 条只保留 ≤4。
        for index in 0..6 {
            cache.put(&format!("k{index}"), AccessToken::new("t"), None);
        }
        assert!(cache.len() <= 4, "容量封顶：{}", cache.len());
        assert!(!format!("{:?}", AccessToken::new("top-secret")).contains("top-secret"));
    }
}
