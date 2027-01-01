//! # MCP OAuth 授权码与机器凭据流程（ADR-145）
//!
//! 本模块在 [`crate::oauth`] 的安全原语上补齐可运行的客户端流程：
//!
//! - PRM（RFC 9728）→ 授权服务器元数据（RFC 8414）发现；
//! - PKCE S256、动态客户端注册（RFC 7591）、resource 指示（RFC 8707）；
//! - 授权码 + localhost 回环回调、令牌交换与刷新；
//! - client_credentials 机器凭据；
//! - OS 凭据库为主、私有文件回退的令牌持久化。
//!
//! 安全边界：令牌、刷新令牌、PKCE verifier、授权 code 与 client secret 不进入日志、
//! 事件、错误文本与测试断言；`Debug` 全部脱敏。HTTP 端点必须为 HTTPS 或回环 HTTP；
//! 令牌端点不自动跟随重定向。

use std::collections::BTreeMap;
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use whcode_domain::hash::Sha256Hex;
use whcode_domain::{ErrorCode, WhError};

use crate::config::{McpServerConfig, OAuthConfig};
use crate::oauth::{
    AuthorizationRequest, AuthorizationServerMetadata, PkcePair, ProtectedResourceMetadata,
    TokenResponse, base64url_no_pad, build_authorization_url, canonical_resource_uri,
    parse_authorization_server_metadata, parse_protected_resource_metadata, parse_token_response,
    percent_encode, require_pkce_s256,
};

/// OAuth 网络请求的默认超时。
pub const DEFAULT_OAUTH_TIMEOUT: Duration = Duration::from_secs(15);
/// 交互式授权等待的默认预算（CLI 显式 login；非后台事务）。
pub const INTERACTIVE_WAIT_TIMEOUT: Duration = Duration::from_secs(300);
/// 令牌过期前多少毫秒开始尝试刷新（仅当有 refresh token）。
pub const TOKEN_EXPIRY_SKEW_MS: u64 = 60_000;
/// OAuth 端点响应体字节上限。
pub const MAX_OAUTH_HTTP_BYTES: usize = 256 * 1024;

/// 当前 Unix 毫秒时间。
#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// 令牌持久化记录（`Debug` 脱敏；序列化只用于凭据存储，不用于日志）。
#[derive(Clone, PartialEq, Eq)]
pub struct StoredCredential {
    /// 访问令牌（勿记录）。
    pub access_token: String,
    /// 刷新令牌（可选；勿记录）。
    pub refresh_token: Option<String>,
    /// 令牌类型（恒为 Bearer）。
    pub token_type: String,
    /// 绝对过期时刻（Unix 毫秒；`None` 表示不自动过期）。
    pub expires_at_ms: Option<u64>,
    /// 令牌 scope。
    pub scope: Option<String>,
    /// 目标资源（RFC 8707）。
    pub resource: String,
    /// 令牌端点（刷新用）。
    pub token_endpoint: String,
    /// client id（静态或动态注册）。
    pub client_id: String,
    /// client secret（若服务器签发；勿记录）。
    pub client_secret: Option<String>,
    /// 服务器配置键（绑定配置语义，变化即失效）。
    pub config_key: String,
}

impl fmt::Debug for StoredCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredCredential")
            .field("access_token", &"<redacted>")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<redacted>"),
            )
            .field("token_type", &self.token_type)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("scope", &self.scope)
            .field("resource", &self.resource)
            .field("token_endpoint", &self.token_endpoint)
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "<redacted>"),
            )
            .field("config_key", &self.config_key)
            .finish()
    }
}

impl StoredCredential {
    /// 是否已到期（`now_ms >= expires_at_ms`）；无过期时刻恒为 `false`。
    #[must_use]
    pub fn is_expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms
            .is_some_and(|deadline| now_ms >= deadline)
    }

    /// 是否进入刷新提前量。
    #[must_use]
    pub fn needs_refresh(&self, now_ms: u64) -> bool {
        self.expires_at_ms
            .is_some_and(|deadline| now_ms.saturating_add(TOKEN_EXPIRY_SKEW_MS) >= deadline)
    }

    fn to_json(&self) -> Result<String, WhError> {
        serde_json::to_string(&json!({
            "version": 1,
            "access_token": self.access_token,
            "refresh_token": self.refresh_token,
            "token_type": self.token_type,
            "expires_at_ms": self.expires_at_ms,
            "scope": self.scope,
            "resource": self.resource,
            "token_endpoint": self.token_endpoint,
            "client_id": self.client_id,
            "client_secret": self.client_secret,
            "config_key": self.config_key,
        }))
        .map_err(|_| WhError::internal("序列化 OAuth 令牌记录失败"))
    }

    fn from_json(raw: &str) -> Result<Self, WhError> {
        let value: Value = serde_json::from_str(raw)
            .map_err(|_| WhError::new(ErrorCode::ParseError, "OAuth 令牌记录不是合法 JSON"))?;
        let text = |key: &str| -> Result<String, WhError> {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .ok_or_else(|| {
                    WhError::new(ErrorCode::ParseError, format!("OAuth 令牌记录缺字段 {key}"))
                })
        };
        let optional = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let version = value.get("version").and_then(Value::as_u64).unwrap_or(0);
        if version != 1 {
            return Err(WhError::new(
                ErrorCode::ParseError,
                "OAuth 令牌记录版本不支持",
            ));
        }
        Ok(Self {
            access_token: text("access_token")?,
            refresh_token: optional("refresh_token"),
            token_type: text("token_type")?,
            expires_at_ms: value.get("expires_at_ms").and_then(Value::as_u64),
            scope: optional("scope"),
            resource: text("resource")?,
            token_endpoint: text("token_endpoint")?,
            client_id: text("client_id")?,
            client_secret: optional("client_secret"),
            config_key: text("config_key")?,
        })
    }
}

/// 服务器配置语义键：工作区内的 OAuth 令牌必须随配置语义变化失效。
#[must_use]
pub fn server_config_key(server: &McpServerConfig) -> String {
    let oauth = server.oauth.as_ref();
    let mut canonical = String::new();
    canonical.push_str(&server.name);
    canonical.push('\u{1f}');
    canonical.push_str(server.url.as_deref().unwrap_or(""));
    canonical.push('\u{1f}');
    if let Some(oauth) = oauth {
        for part in oauth.key_parts() {
            canonical.push_str(&part);
            canonical.push('\u{1f}');
        }
        match oauth {
            OAuthConfig::AuthorizationCode { client_secret, .. } => {
                canonical.push_str(client_secret.as_deref().unwrap_or(""));
            }
            OAuthConfig::ClientCredentials { client_secret, .. } => {
                canonical.push_str(client_secret);
            }
        }
    }
    Sha256Hex::digest_hex(canonical.as_bytes())
}

/// 令牌存储：OS 凭据库优先（Windows），显式私有文件回退。
#[derive(Clone)]
pub struct TokenStore {
    config_root: Option<PathBuf>,
    workspace_hash: String,
    allow_file_fallback: bool,
    enable_keyring: bool,
}

impl fmt::Debug for TokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenStore")
            .field("workspace_hash", &self.workspace_hash)
            .field("allow_file_fallback", &self.allow_file_fallback)
            .field("enable_keyring", &self.enable_keyring)
            .finish()
    }
}

impl TokenStore {
    /// 为工作区构造默认存储（用户配置目录；允许文件回退）。
    ///
    /// # Errors
    ///
    /// 用户配置目录不可用时返回 [`ErrorCode::RuntimeUnavailable`]。
    pub fn for_workspace(workspace: &Path, allow_file_fallback: bool) -> Result<Self, WhError> {
        let root = whcode_platform::paths::user_config_dir().ok_or_else(|| {
            WhError::new(
                ErrorCode::RuntimeUnavailable,
                "用户配置目录不可用，无法保存 MCP OAuth 令牌",
            )
        })?;
        Ok(Self::with_root(root, workspace, allow_file_fallback))
    }

    /// 以显式配置根目录构造（测试与 CLI 覆盖用；默认启用 keyring）。
    #[must_use]
    pub fn with_root(root: PathBuf, workspace: &Path, allow_file_fallback: bool) -> Self {
        Self::with_options(root, workspace, allow_file_fallback, true)
    }

    /// 测试用：完全禁用 OS 凭据库，只写文件回退。
    #[must_use]
    pub fn file_only(root: PathBuf, workspace: &Path) -> Self {
        Self::with_options(root, workspace, true, false)
    }

    fn with_options(
        root: PathBuf,
        workspace: &Path,
        allow_file_fallback: bool,
        enable_keyring: bool,
    ) -> Self {
        let canonical = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace.to_path_buf());
        let workspace_hash = Sha256Hex::digest_hex(canonical.to_string_lossy().as_bytes());
        Self {
            config_root: Some(root),
            workspace_hash,
            allow_file_fallback,
            enable_keyring,
        }
    }

    fn target(&self, server_name: &str) -> String {
        format!("whcode/mcp-oauth/{}/{server_name}", self.workspace_hash)
    }

    fn file_path(&self, server_name: &str) -> Option<PathBuf> {
        self.config_root.as_ref().map(|root| {
            root.join("mcp-oauth")
                .join(&self.workspace_hash)
                .join(format!("{server_name}.json"))
        })
    }

    /// 读取有效令牌；不存在或配置键不匹配返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 存储不可用、格式损坏或超出上限时返回错误（不输出秘密值）。
    pub fn load(&self, server: &McpServerConfig) -> Result<Option<StoredCredential>, WhError> {
        if server.oauth.is_none() {
            return Ok(None);
        }
        let expected_key = server_config_key(server);
        let target = self.target(&server.name);
        let mut raw = None;
        if self.enable_keyring && whcode_platform::credentials::keyring_available() {
            match whcode_platform::credentials::keyring_get(&target, "oauth") {
                Ok(Some(value)) => raw = Some(value),
                Ok(None) => {}
                Err(_) if self.allow_file_fallback => {}
                Err(err) => return Err(err),
            }
        }
        if raw.is_none()
            && self.allow_file_fallback
            && let Some(path) = self.file_path(&server.name)
        {
            raw = whcode_platform::credentials::file_secret_read(&path)?;
        }
        let Some(raw) = raw else {
            return Ok(None);
        };
        let credential = StoredCredential::from_json(&raw)?;
        if credential.config_key != expected_key {
            return Ok(None);
        }
        Ok(Some(credential))
    }

    /// 写入令牌记录；OS 凭据库不可用时仅在 `allow_file_fallback` 下写私有文件。
    ///
    /// # Errors
    ///
    /// 两个后端均不可用、超限或写入失败时返回错误。
    pub fn save(
        &self,
        server: &McpServerConfig,
        credential: &StoredCredential,
    ) -> Result<(), WhError> {
        let raw = credential.to_json()?;
        if self.enable_keyring && whcode_platform::credentials::keyring_available() {
            let target = self.target(&server.name);
            match whcode_platform::credentials::keyring_put(&target, "oauth", &raw) {
                Ok(()) => {
                    if let Some(path) = self.file_path(&server.name) {
                        let _removed = whcode_platform::credentials::file_secret_delete(&path);
                    }
                    return Ok(());
                }
                Err(_err) if self.allow_file_fallback => {}
                Err(err) => return Err(err),
            }
        }
        if !self.allow_file_fallback {
            return Err(WhError::new(
                ErrorCode::NotSupported,
                "OS 凭据库不可用且未允许显式文件回退",
            ));
        }
        let path = self.file_path(&server.name).ok_or_else(|| {
            WhError::new(
                ErrorCode::RuntimeUnavailable,
                "没有可用的 OAuth 令牌文件路径",
            )
        })?;
        whcode_platform::credentials::file_secret_write(&path, &raw)
    }

    /// 删除令牌；返回是否有任一后端确实删除。
    ///
    /// # Errors
    ///
    /// 删除失败时返回错误。
    pub fn delete(&self, server: &McpServerConfig) -> Result<bool, WhError> {
        let mut removed = false;
        let target = self.target(&server.name);
        if self.enable_keyring && whcode_platform::credentials::keyring_available() {
            match whcode_platform::credentials::keyring_delete(&target, "oauth") {
                Ok(true) => removed = true,
                Ok(false) => {}
                Err(_err) if self.allow_file_fallback => {}
                Err(err) => return Err(err),
            }
        }
        if let Some(path) = self.file_path(&server.name) {
            removed |= whcode_platform::credentials::file_secret_delete(&path)?;
        }
        Ok(removed)
    }

    /// 后端标签（诊断用，不含任何秘密）。
    #[must_use]
    pub fn backend_label(&self) -> &'static str {
        if self.enable_keyring && whcode_platform::credentials::keyring_available() {
            "os-keyring"
        } else if self.allow_file_fallback {
            "private-file-fallback"
        } else {
            "unavailable"
        }
    }
}

/// 一次 HTTP 响应（状态 + 有界响应体）。
struct HttpReply {
    status: u16,
    body: Vec<u8>,
}

fn oauth_http(
    method: &str,
    url: &str,
    content_type: Option<&str>,
    body: Option<&str>,
    basic_auth: Option<&str>,
    timeout: Duration,
) -> Result<HttpReply, WhError> {
    if !(url.starts_with("https://")
        || url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
        || url.starts_with("http://[::1]"))
    {
        return Err(WhError::new(
            ErrorCode::ParseError,
            "OAuth 端点必须是 HTTPS 或回环 HTTP",
        ));
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent();
    let response = match method {
        "GET" => agent.get(url).call(),
        "POST" => {
            let mut request = agent.post(url);
            if let Some(content_type) = content_type {
                request = request.header("Content-Type", content_type);
            }
            if let Some(auth) = basic_auth {
                request = request.header("Authorization", format!("Basic {auth}"));
            }
            request.send(body.unwrap_or(""))
        }
        _ => {
            return Err(WhError::new(
                ErrorCode::NotSupported,
                "OAuth 仅支持 GET 与 POST",
            ));
        }
    }
    .map_err(|_| WhError::new(ErrorCode::IoError, "OAuth HTTP 请求失败"))?;
    let status = response.status().as_u16();
    let reader = response.into_body().into_reader();
    let mut body_bytes = Vec::new();
    reader
        .take(u64::try_from(MAX_OAUTH_HTTP_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut body_bytes)
        .map_err(|_| WhError::new(ErrorCode::IoError, "OAuth HTTP 响应读取失败"))?;
    if body_bytes.len() > MAX_OAUTH_HTTP_BYTES {
        return Err(WhError::new(
            ErrorCode::ParseError,
            "OAuth HTTP 响应超过大小上限",
        ));
    }
    Ok(HttpReply {
        status,
        body: body_bytes,
    })
}

fn response_json(reply: &HttpReply) -> Result<Value, WhError> {
    if !(200..=299).contains(&reply.status) {
        return Err(WhError::new(
            ErrorCode::RuntimeUnavailable,
            format!("OAuth 端点返回 HTTP {}", reply.status),
        ));
    }
    serde_json::from_slice(&reply.body)
        .map_err(|_| WhError::new(ErrorCode::ParseError, "OAuth 端点响应不是合法 JSON"))
}

/// 规范 URL 拆为 `(origin, path)`；origin 形如 `https://host:port`。
fn split_origin_path(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if scheme.is_empty() || authority.is_empty() {
        return None;
    }
    Some((
        format!("{scheme}://{authority}"),
        path.trim_end_matches('/').to_string(),
    ))
}

fn protected_resource_urls(resource_url: &str) -> Result<Vec<String>, WhError> {
    let (origin, path) = split_origin_path(resource_url)
        .ok_or_else(|| WhError::parse_error("MCP URL 无法构造受保护资源元数据地址"))?;
    let mut urls = Vec::new();
    if !path.is_empty() {
        urls.push(format!(
            "{origin}/.well-known/oauth-protected-resource{path}"
        ));
    }
    urls.push(format!("{origin}/.well-known/oauth-protected-resource"));
    Ok(urls)
}

fn authorization_server_urls(issuer: &str, oidc: bool) -> Result<Vec<String>, WhError> {
    let (origin, path) =
        split_origin_path(issuer).ok_or_else(|| WhError::parse_error("授权服务器 issuer 非法"))?;
    let suffix = if oidc {
        "/.well-known/openid-configuration"
    } else {
        "/.well-known/oauth-authorization-server"
    };
    let mut urls = Vec::new();
    if !path.is_empty() {
        urls.push(format!("{origin}{suffix}{path}"));
        urls.push(format!("{origin}{path}{suffix}"));
    } else {
        urls.push(format!("{origin}{suffix}"));
    }
    Ok(urls)
}

/// 读取受保护资源元数据（RFC 9728）。
///
/// # Errors
///
/// 网络失败、HTTP 非 200 或 JSON 非法时返回错误。
pub fn discover_protected_resource(
    resource_url: &str,
    timeout: Duration,
) -> Result<ProtectedResourceMetadata, WhError> {
    let mut last_error = None;
    for url in protected_resource_urls(resource_url)? {
        match oauth_http("GET", &url, None, None, None, timeout) {
            Ok(reply) if reply.status == 200 => match response_json(&reply) {
                Ok(value) => return parse_protected_resource_metadata(&value),
                Err(err) => last_error = Some(err),
            },
            Ok(reply) => {
                last_error = Some(WhError::new(
                    ErrorCode::RuntimeUnavailable,
                    format!("受保护资源元数据端点返回 HTTP {}", reply.status),
                ))
            }
            Err(err) => last_error = Some(err),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        WhError::new(
            ErrorCode::RuntimeUnavailable,
            "未能发现 MCP 受保护资源元数据",
        )
    }))
}

/// 读取授权服务器元数据（RFC 8414，失败时尝试 OIDC Discovery）。
///
/// # Errors
///
/// 网络失败、HTTP 非 200 或 JSON 非法时返回错误。
pub fn discover_authorization_server(
    issuer: &str,
    timeout: Duration,
) -> Result<AuthorizationServerMetadata, WhError> {
    let mut last_error = None;
    for oidc in [false, true] {
        for url in authorization_server_urls(issuer, oidc)? {
            match oauth_http("GET", &url, None, None, None, timeout) {
                Ok(reply) if reply.status == 200 => match response_json(&reply) {
                    Ok(value) => return parse_authorization_server_metadata(&value),
                    Err(err) => last_error = Some(err),
                },
                Ok(reply) => {
                    last_error = Some(WhError::new(
                        ErrorCode::RuntimeUnavailable,
                        format!("授权服务器元数据端点返回 HTTP {}", reply.status),
                    ))
                }
                Err(err) => last_error = Some(err),
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        WhError::new(
            ErrorCode::RuntimeUnavailable,
            "未能发现 MCP 授权服务器元数据",
        )
    }))
}

fn base64_standard(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn basic_auth(client_id: &str, client_secret: &str) -> String {
    base64_standard(format!("{client_id}:{client_secret}").as_bytes())
}

fn random_token() -> Result<String, WhError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| WhError::internal("OS 随机数生成失败（OAuth state／PKCE）"))?;
    Ok(base64url_no_pad(&bytes))
}

fn pkce_pair() -> Result<PkcePair, WhError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| WhError::internal("OS 随机数生成失败（OAuth PKCE）"))?;
    PkcePair::from_entropy(&bytes)
}

/// 动态客户端注册结果。
pub struct RegisteredClient {
    /// 注册得到的 client id。
    pub client_id: String,
    /// 注册得到的 client secret（可选；`Debug` 脱敏）。
    pub client_secret: Option<String>,
}

impl fmt::Debug for RegisteredClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredClient")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

fn register_client(
    metadata: &AuthorizationServerMetadata,
    redirect_uri: &str,
    client_name: &str,
    timeout: Duration,
) -> Result<RegisteredClient, WhError> {
    let endpoint = metadata
        .registration_endpoint
        .as_deref()
        .ok_or_else(|| WhError::not_supported("授权服务器未提供动态客户端注册端点"))?;
    let body = json!({
        "client_name": client_name,
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    })
    .to_string();
    let reply = oauth_http(
        "POST",
        endpoint,
        Some("application/json"),
        Some(&body),
        None,
        timeout,
    )?;
    let value = response_json(&reply)?;
    let client_id = value
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| WhError::parse_error("动态注册响应缺 client_id"))?;
    let client_secret = value
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    Ok(RegisteredClient {
        client_id,
        client_secret,
    })
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn token_request(
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    pairs: &[(&str, &str)],
    timeout: Duration,
) -> Result<TokenResponse, WhError> {
    let body = form_body(pairs);
    let auth = client_secret.map(|secret| basic_auth(client_id, secret));
    let reply = oauth_http(
        "POST",
        token_endpoint,
        Some("application/x-www-form-urlencoded"),
        Some(&body),
        auth.as_deref(),
        timeout,
    )?;
    let value = response_json(&reply)?;
    parse_token_response(&value)
}

struct StoredContext<'a> {
    server: &'a McpServerConfig,
    token_endpoint: &'a str,
    resource: &'a str,
    client_id: &'a str,
    client_secret: Option<String>,
    previous_refresh: Option<String>,
    now_ms_value: u64,
}

fn stored_from_response(response: TokenResponse, context: StoredContext<'_>) -> StoredCredential {
    let expires_at_ms = response.expires_in.map(|seconds| {
        context
            .now_ms_value
            .saturating_add(seconds.saturating_mul(1000))
    });
    StoredCredential {
        access_token: response.access_token,
        refresh_token: response.refresh_token.or(context.previous_refresh),
        token_type: response.token_type,
        expires_at_ms,
        scope: response.scope,
        resource: context.resource.to_string(),
        token_endpoint: context.token_endpoint.to_string(),
        client_id: context.client_id.to_string(),
        client_secret: context.client_secret,
        config_key: server_config_key(context.server),
    }
}

/// 令牌端点请求的公共参数：端点、客户端身份与超时。
#[derive(Clone, Copy)]
pub struct TokenExchange<'a> {
    /// 令牌端点 URL。
    pub token_endpoint: &'a str,
    /// 客户端标识。
    pub client_id: &'a str,
    /// 客户端秘密（公共客户端为 `None`）。
    pub client_secret: Option<&'a str>,
    /// 单次请求超时。
    pub timeout: Duration,
}

impl std::fmt::Debug for TokenExchange<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenExchange")
            .field("token_endpoint", &self.token_endpoint)
            .field("client_id", &self.client_id)
            .field("client_secret", &self.client_secret.map(|_| "<redacted>"))
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// 授权码交换令牌。
///
/// # Errors
///
/// 令牌端点失败或响应非法时返回错误；错误文本不含 code／verifier／令牌。
pub fn exchange_authorization_code(
    exchange: &TokenExchange<'_>,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
) -> Result<TokenResponse, WhError> {
    token_request(
        exchange.token_endpoint,
        exchange.client_id,
        exchange.client_secret,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", exchange.client_id),
            ("code_verifier", code_verifier),
            ("resource", resource),
        ],
        exchange.timeout,
    )
}

/// 刷新访问令牌。
///
/// # Errors
///
/// 令牌端点失败或响应非法时返回错误。
pub fn refresh_access_token(
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
    resource: &str,
    timeout: Duration,
) -> Result<TokenResponse, WhError> {
    token_request(
        token_endpoint,
        client_id,
        client_secret,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("resource", resource),
        ],
        timeout,
    )
}

/// 机器凭据换取令牌。
///
/// # Errors
///
/// 令牌端点失败或响应非法时返回错误。
pub fn fetch_client_credentials_token(
    token_endpoint: &str,
    client_id: &str,
    client_secret: &str,
    scope: Option<&str>,
    timeout: Duration,
) -> Result<TokenResponse, WhError> {
    let mut pairs = vec![
        ("grant_type", "client_credentials"),
        ("client_id", client_id),
    ];
    if let Some(scope) = scope {
        pairs.push(("scope", scope));
    }
    token_request(
        token_endpoint,
        client_id,
        Some(client_secret),
        &pairs,
        timeout,
    )
}

/// 待授权回调监听器：绑定 `127.0.0.1:0`，返回随机端口的 redirect URI。
#[derive(Debug)]
pub struct CallbackListener {
    listener: TcpListener,
    path: String,
    redirect_uri: String,
}

impl CallbackListener {
    /// 绑定回环随机端口。
    ///
    /// # Errors
    ///
    /// 路径非法或端口绑定失败时返回错误。
    pub fn bind(redirect_path: &str) -> Result<Self, WhError> {
        if !redirect_path.starts_with('/') || redirect_path.contains(['?', '#', ' ']) {
            return Err(WhError::parse_error("OAuth redirect_path 非法"));
        }
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|_| WhError::new(ErrorCode::IoError, "绑定 OAuth 回环回调端口失败"))?;
        let port = listener
            .local_addr()
            .map_err(|_| WhError::new(ErrorCode::IoError, "读取 OAuth 回调端口失败"))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}{redirect_path}");
        Ok(Self {
            listener,
            path: redirect_path.to_string(),
            redirect_uri,
        })
    }

    /// 本次回调 URI（随机端口）。
    #[must_use]
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// 等待一次回调并校验 `state`，返回授权 code。
    ///
    /// # Errors
    ///
    /// 超时、请求非法、state 不匹配、服务器返回 error 或缺 code 时返回错误。
    pub fn wait_for_code(
        &self,
        expected_state: &str,
        timeout: Duration,
    ) -> Result<String, WhError> {
        self.listener
            .set_nonblocking(true)
            .map_err(|_| WhError::new(ErrorCode::IoError, "设置 OAuth 回环监听非阻塞失败"))?;
        let deadline = Instant::now() + timeout;
        loop {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _nonblocking = stream.set_nonblocking(false);
                    let _read_timeout = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    return handle_callback(&mut stream, &self.path, expected_state);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(WhError::new(ErrorCode::Timeout, "等待 OAuth 授权回调超时"));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    return Err(WhError::new(ErrorCode::IoError, "接受 OAuth 授权回调失败"));
                }
            }
        }
    }
}

fn percent_decode(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    out
}

fn query_pairs(query: &str) -> BTreeMap<String, String> {
    let mut pairs = BTreeMap::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        pairs.insert(
            String::from_utf8_lossy(&percent_decode(key)).into_owned(),
            String::from_utf8_lossy(&percent_decode(value)).into_owned(),
        );
    }
    pairs
}

fn respond_callback(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _written = stream.write_all(response.as_bytes());
    let _flushed = stream.flush();
}

fn handle_callback(
    stream: &mut TcpStream,
    expected_path: &str,
    expected_state: &str,
) -> Result<String, WhError> {
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|_| WhError::new(ErrorCode::IoError, "克隆 OAuth 回调连接失败"))?,
    );
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|_| WhError::new(ErrorCode::IoError, "读取 OAuth 回调请求失败"))?;
    if request_line.len() > 8192 {
        respond_callback(stream, 400, "request too large");
        return Err(WhError::parse_error("OAuth 回调请求行过长"));
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 || parts[0] != "GET" {
        respond_callback(stream, 400, "method not allowed");
        return Err(WhError::parse_error("OAuth 回调只接受 GET"));
    }
    let target = parts[1];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != expected_path {
        respond_callback(stream, 400, "path mismatch");
        return Err(WhError::parse_error("OAuth 回调路径不匹配"));
    }
    let params = query_pairs(query);
    if params.get("state").map(String::as_str) != Some(expected_state) {
        respond_callback(stream, 400, "state mismatch");
        return Err(WhError::new(
            ErrorCode::PermissionDenied,
            "OAuth 回调 state 不匹配",
        ));
    }
    if params.contains_key("error") {
        respond_callback(stream, 400, "authorization denied");
        return Err(WhError::new(
            ErrorCode::PermissionDenied,
            "OAuth 授权被拒绝或失败",
        ));
    }
    let code = params.get("code").cloned().ok_or_else(|| {
        respond_callback(stream, 400, "missing code");
        WhError::parse_error("OAuth 回调缺少 code")
    })?;
    respond_callback(
        stream,
        200,
        "authorization complete; you may close this window",
    );
    Ok(code)
}

/// 交互式授权码流程需要用户操作时的回调钩子（CLI 打印 URL 用）。
pub type UrlHook<'a> = &'a dyn Fn(&str);

/// 执行授权码交互流程并保存令牌；不自动打开浏览器，由 [`UrlHook`] 或调用方展示 URL。
///
/// `network_timeout` 约束发现与令牌请求，`wait_timeout` 约束等待用户浏览器回调。
///
/// # Errors
///
/// 元数据发现、PKCE 校验、回调超时、令牌交换或持久化失败时返回错误。
pub fn authorize_interactive(
    server: &McpServerConfig,
    store: &TokenStore,
    network_timeout: Duration,
    wait_timeout: Duration,
    hook: Option<UrlHook<'_>>,
) -> Result<StoredCredential, WhError> {
    let oauth = server
        .oauth
        .as_ref()
        .ok_or_else(|| WhError::invalid_state("该 MCP 服务器未配置 OAuth"))?;
    let OAuthConfig::AuthorizationCode {
        client_id: configured_client_id,
        client_secret: configured_client_secret,
        scope,
        client_name,
        ..
    } = oauth
    else {
        return Err(WhError::invalid_state(
            "client_credentials 不需要交互式授权",
        ));
    };
    let resource_url = server
        .url
        .as_deref()
        .ok_or_else(|| WhError::invalid_state("OAuth 仅支持 HTTP MCP 服务器"))?;
    let protected = discover_protected_resource(resource_url, network_timeout)?;
    let issuer = protected
        .authorization_servers
        .first()
        .ok_or_else(|| WhError::runtime_unavailable("受保护资源元数据未列出授权服务器"))?;
    let metadata = discover_authorization_server(issuer, network_timeout)?;
    require_pkce_s256(&metadata)?;
    let authorization_endpoint = metadata
        .authorization_endpoint
        .as_deref()
        .ok_or_else(|| WhError::parse_error("授权服务器元数据缺 authorization_endpoint"))?;
    let token_endpoint = metadata
        .token_endpoint
        .as_deref()
        .ok_or_else(|| WhError::parse_error("授权服务器元数据缺 token_endpoint"))?;
    let resource = canonical_resource_uri(protected.resource.as_deref().unwrap_or(resource_url))?;
    let redirect_path = oauth.redirect_path(&server.name);
    let listener = CallbackListener::bind(&redirect_path)?;
    let redirect_uri = listener.redirect_uri().to_string();
    let (client_id, client_secret) = match configured_client_id {
        Some(client_id) => (client_id.clone(), configured_client_secret.clone()),
        None => {
            let name = client_name.as_deref().unwrap_or(&server.name);
            let registered = register_client(&metadata, &redirect_uri, name, network_timeout)?;
            (registered.client_id, registered.client_secret)
        }
    };
    let state = random_token()?;
    let pkce = pkce_pair()?;
    let authorization_url = build_authorization_url(
        authorization_endpoint,
        &AuthorizationRequest {
            client_id: client_id.clone(),
            redirect_uri: redirect_uri.clone(),
            scope: scope.clone(),
            state: state.clone(),
            code_challenge: pkce.challenge().to_string(),
            resource: resource.clone(),
        },
    )?;
    if let Some(hook) = hook {
        hook(&authorization_url);
    }
    let code = listener.wait_for_code(&state, wait_timeout)?;
    let response = exchange_authorization_code(
        &TokenExchange {
            token_endpoint,
            client_id: &client_id,
            client_secret: client_secret.as_deref(),
            timeout: network_timeout,
        },
        &code,
        &redirect_uri,
        pkce.verifier(),
        &resource,
    )?;
    let credential = stored_from_response(
        response,
        StoredContext {
            server,
            token_endpoint,
            resource: &resource,
            client_id: &client_id,
            client_secret,
            previous_refresh: None,
            now_ms_value: now_ms(),
        },
    );
    store.save(server, &credential)?;
    Ok(credential)
}

fn discovered_token_endpoint(
    server: &McpServerConfig,
    timeout: Duration,
) -> Result<(String, String), WhError> {
    let resource_url = server
        .url
        .as_deref()
        .ok_or_else(|| WhError::invalid_state("OAuth 仅支持 HTTP MCP 服务器"))?;
    let protected = discover_protected_resource(resource_url, timeout)?;
    let issuer = protected
        .authorization_servers
        .first()
        .ok_or_else(|| WhError::runtime_unavailable("受保护资源元数据未列出授权服务器"))?;
    let metadata = discover_authorization_server(issuer, timeout)?;
    require_pkce_s256(&metadata)?;
    let token_endpoint = metadata
        .token_endpoint
        .clone()
        .ok_or_else(|| WhError::parse_error("授权服务器元数据缺 token_endpoint"))?;
    let resource = canonical_resource_uri(protected.resource.as_deref().unwrap_or(resource_url))?;
    Ok((token_endpoint, resource))
}

/// 取得当前可用的令牌；`Ok(None)` 表示需要用户显式完成交互授权。
///
/// # Errors
///
/// 存储、发现、刷新或机器凭据请求失败时返回错误（不输出秘密）。
pub fn ensure_valid_token(
    server: &McpServerConfig,
    store: &TokenStore,
    timeout: Duration,
    now_ms_value: u64,
) -> Result<Option<StoredCredential>, WhError> {
    let Some(oauth) = server.oauth.as_ref() else {
        return Ok(None);
    };
    let existing = store.load(server)?;
    match oauth {
        OAuthConfig::ClientCredentials {
            client_id,
            client_secret,
            scope,
        } => {
            if let Some(credential) = &existing
                && !credential.needs_refresh(now_ms_value)
            {
                return Ok(Some(credential.clone()));
            }
            let (token_endpoint, resource) = if let Some(credential) = &existing {
                (
                    credential.token_endpoint.clone(),
                    credential.resource.clone(),
                )
            } else {
                discovered_token_endpoint(server, timeout)?
            };
            let response = fetch_client_credentials_token(
                &token_endpoint,
                client_id,
                client_secret,
                scope.as_deref(),
                timeout,
            )?;
            let credential = stored_from_response(
                response,
                StoredContext {
                    server,
                    token_endpoint: &token_endpoint,
                    resource: &resource,
                    client_id,
                    client_secret: Some(client_secret.clone()),
                    previous_refresh: None,
                    now_ms_value,
                },
            );
            store.save(server, &credential)?;
            Ok(Some(credential))
        }
        OAuthConfig::AuthorizationCode { .. } => {
            let Some(credential) = existing else {
                return Ok(None);
            };
            if !credential.needs_refresh(now_ms_value) {
                return Ok(Some(credential));
            }
            let Some(refresh_token) = credential.refresh_token.clone() else {
                return if credential.is_expired(now_ms_value) {
                    Ok(None)
                } else {
                    Ok(Some(credential))
                };
            };
            match refresh_access_token(
                &credential.token_endpoint,
                &credential.client_id,
                credential.client_secret.as_deref(),
                &refresh_token,
                &credential.resource,
                timeout,
            ) {
                Ok(response) => {
                    let refreshed = stored_from_response(
                        response,
                        StoredContext {
                            server,
                            token_endpoint: &credential.token_endpoint,
                            resource: &credential.resource,
                            client_id: &credential.client_id,
                            client_secret: credential.client_secret.clone(),
                            previous_refresh: credential.refresh_token.clone(),
                            now_ms_value,
                        },
                    );
                    store.save(server, &refreshed)?;
                    Ok(Some(refreshed))
                }
                Err(err) => {
                    if credential.is_expired(now_ms_value) {
                        Err(err)
                    } else {
                        Ok(Some(credential))
                    }
                }
            }
        }
    }
}

/// 强制刷新令牌（401 重试路径）；`Ok(None)` 表示没有可刷新路径，需要重新授权。
///
/// # Errors
///
/// 刷新网络失败或持久化失败时返回错误。
pub fn force_refresh_token(
    server: &McpServerConfig,
    store: &TokenStore,
    timeout: Duration,
    now_ms_value: u64,
) -> Result<Option<StoredCredential>, WhError> {
    let Some(oauth) = server.oauth.as_ref() else {
        return Ok(None);
    };
    let existing = store.load(server)?;
    match oauth {
        OAuthConfig::ClientCredentials {
            client_id,
            client_secret,
            scope,
        } => {
            let (token_endpoint, resource) = if let Some(credential) = &existing {
                (
                    credential.token_endpoint.clone(),
                    credential.resource.clone(),
                )
            } else {
                discovered_token_endpoint(server, timeout)?
            };
            let response = fetch_client_credentials_token(
                &token_endpoint,
                client_id,
                client_secret,
                scope.as_deref(),
                timeout,
            )?;
            let credential = stored_from_response(
                response,
                StoredContext {
                    server,
                    token_endpoint: &token_endpoint,
                    resource: &resource,
                    client_id,
                    client_secret: Some(client_secret.clone()),
                    previous_refresh: None,
                    now_ms_value,
                },
            );
            store.save(server, &credential)?;
            Ok(Some(credential))
        }
        OAuthConfig::AuthorizationCode { .. } => {
            let Some(credential) = existing else {
                return Ok(None);
            };
            let Some(refresh_token) = credential.refresh_token.clone() else {
                return Ok(None);
            };
            let response = refresh_access_token(
                &credential.token_endpoint,
                &credential.client_id,
                credential.client_secret.as_deref(),
                &refresh_token,
                &credential.resource,
                timeout,
            )?;
            let refreshed = stored_from_response(
                response,
                StoredContext {
                    server,
                    token_endpoint: &credential.token_endpoint,
                    resource: &credential.resource,
                    client_id: &credential.client_id,
                    client_secret: credential.client_secret.clone(),
                    previous_refresh: credential.refresh_token.clone(),
                    now_ms_value,
                },
            );
            store.save(server, &refreshed)?;
            Ok(Some(refreshed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_with_oauth(kind: &str) -> McpServerConfig {
        McpServerConfig {
            name: "remote".to_string(),
            command: String::new(),
            url: Some("https://mcp.example.com/mcp".to_string()),
            args: Vec::new(),
            env: BTreeMap::new(),
            timeout_ms: 30_000,
            max_output_bytes: 64 * 1024,
            enabled: true,
            oauth: Some(match kind {
                "credentials" => OAuthConfig::ClientCredentials {
                    client_id: "cid".to_string(),
                    client_secret: "sec".to_string(),
                    scope: Some("tools".to_string()),
                },
                _ => OAuthConfig::AuthorizationCode {
                    client_id: Some("cid".to_string()),
                    client_secret: Some("sec".to_string()),
                    scope: Some("mcp:connect".to_string()),
                    client_name: Some("WHCode".to_string()),
                    redirect_path: None,
                },
            }),
        }
    }

    fn stored(server: &McpServerConfig, access: &str) -> StoredCredential {
        StoredCredential {
            access_token: access.to_string(),
            refresh_token: Some("refresh-secret".to_string()),
            token_type: "Bearer".to_string(),
            expires_at_ms: Some(now_ms() + 3_600_000),
            scope: Some("tools".to_string()),
            resource: "https://mcp.example.com".to_string(),
            token_endpoint: "https://auth.example.com/token".to_string(),
            client_id: "cid".to_string(),
            client_secret: Some("client-secret".to_string()),
            config_key: server_config_key(server),
        }
    }

    #[test]
    fn stored_credential_redacts_and_roundtrips() {
        let server = server_with_oauth("code");
        let credential = stored(&server, "access-secret");
        let debug = format!("{credential:?}");
        assert!(!debug.contains("access-secret"));
        assert!(!debug.contains("refresh-secret"));
        assert!(!debug.contains("client-secret"));
        let raw = credential.to_json().expect("序列化");
        let parsed = StoredCredential::from_json(&raw).expect("解析");
        assert_eq!(parsed, credential);
        assert!(!parsed.is_expired(now_ms()));
    }

    #[test]
    fn token_store_roundtrip_and_config_change_invalidates() {
        let root =
            whcode_platform::testing::temp_dir_path("whcode-oauth-store").expect("创建临时目录");
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&workspace).expect("工作区");
        let store = TokenStore::file_only(root.clone(), &workspace);
        let server = server_with_oauth("credentials");
        let credential = stored(&server, "access-secret");
        store.save(&server, &credential).expect("保存");
        assert_eq!(
            store
                .load(&server)
                .expect("读取")
                .expect("存在")
                .access_token,
            "access-secret"
        );
        let mut changed = server.clone();
        changed.oauth = Some(OAuthConfig::ClientCredentials {
            client_id: "other".to_string(),
            client_secret: "sec".to_string(),
            scope: Some("tools".to_string()),
        });
        assert!(
            store.load(&changed).expect("读取").is_none(),
            "配置变化失效"
        );
        assert!(store.delete(&server).expect("删除"));
        assert!(store.load(&server).expect("读取").is_none());
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn callback_rejects_state_mismatch_and_accepts_code() {
        let listener = CallbackListener::bind("/cb").expect("绑定");
        let port = listener
            .redirect_uri()
            .rsplit(':')
            .next()
            .and_then(|rest| rest.split('/').next())
            .and_then(|port| port.parse::<u16>().ok())
            .expect("端口");
        let bad = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("连接");
            {
                let _value =
                    stream.write_all(b"GET /cb?state=bad&code=c HTTP/1.1\r\nHost: x\r\n\r\n");
            }
        });
        let err = listener
            .wait_for_code("good", Duration::from_secs(2))
            .expect_err("state 不匹配必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        bad.join().expect("线程");

        let listener = CallbackListener::bind("/cb").expect("再次绑定");
        let port = listener
            .redirect_uri()
            .rsplit(':')
            .next()
            .and_then(|rest| rest.split('/').next())
            .and_then(|port| port.parse::<u16>().ok())
            .expect("端口");
        let good = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("连接");
            {
                let _value =
                    stream.write_all(b"GET /cb?state=good&code=abc HTTP/1.1\r\nHost: x\r\n\r\n");
            }
        });
        let code = listener
            .wait_for_code("good", Duration::from_secs(2))
            .expect("code");
        assert_eq!(code, "abc");
        good.join().expect("线程");
    }

    #[test]
    fn base64_standard_matches_basic_auth_vector() {
        assert_eq!(
            base64_standard(b"Aladdin:open sesame"),
            "QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }
}
