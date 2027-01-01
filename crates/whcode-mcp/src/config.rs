//! # MCP 服务器配置（FR-736、ADR-054 §2.3）
//!
//! 配置文件 `<workspace>/.whcode/mcp.json`，显式 opt-in、无自动发现：
//! 无配置文件 = 功能关闭（正确的空）；配置存在但解析失败 = 显式报错（错误的空）。
//!
//! 上限校验在加载层强制：服务器数、env 键数、名称字符集、超时范围——越界即拒绝，
//! 不静默截断（截断类上限在投影层另有显式标记，见 [`crate::manager`]）。

use std::collections::BTreeMap;
use std::fmt;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use whcode_domain::{ErrorCode, WhError};

/// 配置文件相对工作区根的路径（与技能目录 `.whcode/skills/` 同一约定前缀）。
pub const CONFIG_PATH: &str = ".whcode/mcp.json";

/// 配置文件字节上限（CWE-502：反序列化输入必须有界）。
pub const MAX_CONFIG_BYTES: usize = 1024 * 1024;

/// 服务器数量上限（ADR-054 §2.3）。
pub const MAX_SERVERS: usize = 8;

/// 单服务器显式 env 键数上限（ADR-054 §2.9：授权通道收口，防配置膨胀）。
pub const MAX_ENV_KEYS: usize = 16;

/// 默认请求超时（毫秒；与 whcode `MCP_TOOL_TIMEOUT_MS` 同口径，ADR-054 §2.5）。
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// 请求超时上限（毫秒）。
pub const MAX_TIMEOUT_MS: u64 = 600_000;

/// 默认单次工具输出上限（字节；与内置工具 64 KiB 口径一致）。
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// 单次工具输出上限（字节）。
pub const MAX_OUTPUT_LIMIT: usize = 1024 * 1024;

/// OAuth 配置中单字段字符上限（client id／secret／scope／客户端名／回调路径）。
pub const MAX_OAUTH_FIELD_CHARS: usize = 512;

/// MCP HTTP 服务器 OAuth 配置（ADR-145；仅 HTTP/SSE，stdio 拒绝）。
#[derive(Clone, PartialEq, Eq)]
pub enum OAuthConfig {
    /// 交互式授权码流程：PKCE S256＋localhost callback；client_id 省略时尝试动态注册。
    AuthorizationCode {
        /// 预注册 client id；`None` 时向动态注册端点取得。
        client_id: Option<String>,
        /// 预注册 client secret（confidential client 可选）。
        client_secret: Option<String>,
        /// 请求的 scope（可选）。
        scope: Option<String>,
        /// 客户端显示名（可选；默认取服务器名）。
        client_name: Option<String>,
        /// 回环回调路径（可选；默认 `/oauth/callback/mcp/<serverName>`）。
        redirect_path: Option<String>,
    },
    /// 机器凭据流程：client_id＋client_secret 直接换取令牌。
    ClientCredentials {
        /// client id（必填）。
        client_id: String,
        /// client secret（必填；不进入日志与错误消息）。
        client_secret: String,
        /// 请求的 scope（可选）。
        scope: Option<String>,
    },
}

impl fmt::Debug for OAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AuthorizationCode {
                client_id,
                scope,
                client_name,
                redirect_path,
                ..
            } => f
                .debug_struct("OAuthConfig::AuthorizationCode")
                .field("client_id", client_id)
                .field("client_secret", &self.has_secret())
                .field("scope", scope)
                .field("client_name", client_name)
                .field("redirect_path", redirect_path)
                .finish(),
            Self::ClientCredentials {
                client_id, scope, ..
            } => f
                .debug_struct("OAuthConfig::ClientCredentials")
                .field("client_id", client_id)
                .field("client_secret", &self.has_secret())
                .field("scope", scope)
                .finish(),
        }
    }
}

impl OAuthConfig {
    /// 是否携带 client secret（`Debug` 只报告布尔值，不输出值）。
    #[must_use]
    pub fn has_secret(&self) -> bool {
        match self {
            Self::AuthorizationCode { client_secret, .. } => client_secret.is_some(),
            Self::ClientCredentials { .. } => true,
        }
    }

    /// 配置身份摘要字段（用于令牌键；不包含 client secret 明文）。
    #[must_use]
    pub fn key_parts(&self) -> Vec<String> {
        match self {
            Self::AuthorizationCode {
                client_id,
                scope,
                redirect_path,
                ..
            } => vec![
                "authorization_code".to_string(),
                client_id.clone().unwrap_or_default(),
                scope.clone().unwrap_or_default(),
                redirect_path.clone().unwrap_or_default(),
            ],
            Self::ClientCredentials {
                client_id, scope, ..
            } => vec![
                "client_credentials".to_string(),
                client_id.clone(),
                scope.clone().unwrap_or_default(),
                String::new(),
            ],
        }
    }

    /// 回调路径（仅授权码流程；默认 `/oauth/callback/mcp/<serverName>`）。
    #[must_use]
    pub fn redirect_path(&self, server_name: &str) -> String {
        match self {
            Self::AuthorizationCode { redirect_path, .. } => redirect_path
                .clone()
                .unwrap_or_else(|| format!("/oauth/callback/mcp/{server_name}")),
            Self::ClientCredentials { .. } => String::new(),
        }
    }
}

/// 单服务器配置。
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    /// 服务器名（`[a-z0-9_-]{1,32}`；命名空间 `mcp__<name>__<tool>` 的组成部分）。
    pub name: String,
    /// 启动命令（可执行文件名或路径；PATH 解析交给父环境最小白名单）。
    /// stdio 服务器必填；HTTP 服务器为空（与 [`Self::url`] 互斥，ADR-055 §2.3）。
    pub command: String,
    /// Streamable HTTP 端点（`https://…`，或 `http://127.0.0.1|localhost` 回环）。
    /// HTTP 服务器必填；stdio 服务器为 `None`（与 [`Self::command`] 互斥）。
    pub url: Option<String>,
    /// 启动参数（≤ 32 条）。
    pub args: Vec<String>,
    /// 显式 env（≤ [`MAX_ENV_KEYS`] 键；用户为该服务器声明的授权通道，ADR-054 §2.9）。
    pub env: BTreeMap<String, String>,
    /// 请求超时（毫秒）。
    pub timeout_ms: u64,
    /// 单次工具输出上限（字节）。
    pub max_output_bytes: usize,
    /// 是否启用（关闭的服务器不 spawn、不投影）。
    pub enabled: bool,
    /// OAuth 配置（仅 HTTP/SSE；stdio 为 `None`，配置出现即拒绝）。
    pub oauth: Option<OAuthConfig>,
}

/// 全量配置：服务器列表（≤ [`MAX_SERVERS`]，重名拒绝）。
#[derive(Debug, Clone, Default)]
pub struct McpConfig {
    /// 启用的服务器（加载时校验与排序后的稳定列表）。
    pub servers: Vec<McpServerConfig>,
}

/// serde 中间形态（`deny_unknown_fields` 拒绝未知字段；缺省值显式）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawServer {
    name: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    max_output_bytes: Option<usize>,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    oauth: Option<RawOAuth>,
}

/// OAuth 配置的 serde 中间形态（拒绝未知字段；建库/文件字段与上游 camelCase 均接受）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOAuth {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, alias = "clientId")]
    client_id: Option<String>,
    #[serde(default, alias = "clientSecret")]
    client_secret: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default, alias = "clientName")]
    client_name: Option<String>,
    #[serde(default, alias = "redirectPath")]
    redirect_path: Option<String>,
}

fn default_true() -> bool {
    true
}

/// 配置文件顶层形态（`deny_unknown_fields`）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    servers: Vec<RawServer>,
}

impl McpConfig {
    /// 从工作区加载配置：文件缺失返回 `Ok(None)`（功能关闭），存在则解析并校验。
    ///
    /// # Errors
    ///
    /// 读取失败（IO）或解析/校验失败（[`ErrorCode::ParseError`]）时返回 [`WhError`]。
    pub fn load(workspace: &Path) -> Result<Option<Self>, WhError> {
        let Some(bytes) = Self::read_bytes(workspace)? else {
            return Ok(None);
        };
        Self::parse(&bytes).map(Some)
    }

    /// 有界读取工作区 MCP 配置的原始字节；文件缺失返回 `Ok(None)`。
    ///
    /// 信任清单的内容绑定复用本函数，保证哈希与解析读取的是同一份字节。
    ///
    /// # Errors
    ///
    /// 非普通文件（符号链接、设备、FIFO）、超过上限或读取失败时返回 [`WhError`]。
    pub(crate) fn read_bytes(workspace: &Path) -> Result<Option<Vec<u8>>, WhError> {
        let path = workspace.join(CONFIG_PATH);
        // 先看元数据：拒绝符号链接、设备、FIFO，并在读取前检查大小，
        // 避免 std::fs::read 对 /dev/zero、FIFO 或超大文件挂起／耗尽内存。
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(WhError::new(
                    ErrorCode::IoError,
                    format!("读取 MCP 配置失败 {}: {err}", path.display()),
                ));
            }
        };
        if !meta.file_type().is_file() {
            return Err(WhError::parse_error(format!(
                "MCP 配置不是普通文件（拒绝符号链接、设备与 FIFO）：{}",
                path.display()
            )));
        }
        if meta.len() > u64::try_from(MAX_CONFIG_BYTES).unwrap_or(u64::MAX) {
            return Err(WhError::parse_error(format!(
                "MCP 配置超过 {} 字节上限：{}",
                MAX_CONFIG_BYTES,
                path.display()
            )));
        }
        let handle = std::fs::File::open(&path).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("读取 MCP 配置失败 {}: {err}", path.display()),
            )
        })?;
        // 打开后以句柄元数据复核，缩小检查与读取之间的竞态窗口。
        let opened = handle.metadata().map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("读取 MCP 配置元数据失败 {}: {err}", path.display()),
            )
        })?;
        if !opened.is_file() || opened.len() > u64::try_from(MAX_CONFIG_BYTES).unwrap_or(u64::MAX) {
            return Err(WhError::parse_error(format!(
                "MCP 配置必须是上限内的普通文件：{}",
                path.display()
            )));
        }
        let mut bytes = Vec::new();
        handle
            .take(u64::try_from(MAX_CONFIG_BYTES).unwrap_or(u64::MAX) + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("读取 MCP 配置失败 {}: {err}", path.display()),
                )
            })?;
        // 有界读取（CWE-502 DoS 防御）：配置文件超过上限直接拒绝，不进入反序列化。
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(WhError::parse_error(format!(
                "MCP 配置超过 {} 字节上限：{}",
                MAX_CONFIG_BYTES,
                path.display()
            )));
        }
        Ok(Some(bytes))
    }

    /// 从字节解析并校验配置（测试与 [`Self::load`] 共用）。
    ///
    /// # Errors
    ///
    /// JSON 非法、未知字段、服务器重名、名称/命令/env/超时越界时返回
    /// [`ErrorCode::ParseError`]。
    pub fn parse(bytes: &[u8]) -> Result<Self, WhError> {
        let raw: RawConfig = serde_json::from_slice(bytes).map_err(|err| {
            WhError::new(
                ErrorCode::ParseError,
                format!("MCP 配置解析失败（拒绝未知字段）：{err}"),
            )
        })?;
        if raw.servers.len() > MAX_SERVERS {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!("MCP 服务器数 {} 超上限 {MAX_SERVERS}", raw.servers.len()),
            ));
        }
        let mut servers = Vec::with_capacity(raw.servers.len());
        let mut seen = std::collections::BTreeSet::new();
        for server in raw.servers {
            validate_server(&server)?;
            if !seen.insert(server.name.clone()) {
                return Err(WhError::new(
                    ErrorCode::ParseError,
                    format!("MCP 服务器重名：{}", server.name),
                ));
            }
            let oauth = parse_oauth(&server.name, server.url.is_some(), server.oauth)?;
            servers.push(McpServerConfig {
                name: server.name,
                command: server.command,
                url: server.url,
                args: server.args,
                env: server.env,
                timeout_ms: server.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
                max_output_bytes: server.max_output_bytes.unwrap_or(DEFAULT_MAX_OUTPUT_BYTES),
                enabled: server.enabled,
                oauth,
            });
        }
        Ok(Self { servers })
    }

    /// 启用的服务器配置（投影与连接只看这些）。
    #[must_use]
    pub fn enabled_servers(&self) -> Vec<&McpServerConfig> {
        self.servers.iter().filter(|s| s.enabled).collect()
    }
}

/// 名称字符集：`[a-z0-9_-]`、长度 1—32，且**禁止连续下划线**（`mcp__<server>__<tool>`
/// 命名空间按首个 `__` 切分，服务器名含 `__` 会与工具名歧义，ADR-054 §2.7）。
pub(crate) fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !name.contains("__")
}

/// env 键字符集：`[A-Za-z0-9_]`、长度 1—64。
fn valid_env_key(key: &str) -> bool {
    (1..=64).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// URL scheme 校验（ADR-055 §2.3）：`https` 任意主机；`http` 仅限回环（远程明文拒绝）。
fn valid_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    // 主机段（IPv6 括号剥除；host:port 去端口）。
    let host = host_port
        .strip_prefix('[')
        .and_then(|h| h.split(']').next())
        .unwrap_or_else(|| host_port.split(':').next().unwrap_or(""));
    match scheme {
        "https" => !host_port.is_empty(),
        "http" => matches!(host, "127.0.0.1" | "localhost" | "::1"),
        _ => false,
    }
}

fn validate_server(server: &RawServer) -> Result<(), WhError> {
    if !valid_name(&server.name) {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器名 `{}` 非法（要求 [a-z0-9_-]，长度 1—32）",
                server.name
            ),
        ));
    }
    if server.command.trim().is_empty() && server.url.is_none() {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} 必须提供 command（stdio）或 url（HTTP）之一",
                server.name
            ),
        ));
    }
    if !server.command.trim().is_empty() && server.url.is_some() {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} 的 command 与 url 互斥（只能二选一）",
                server.name
            ),
        ));
    }
    if let Some(url) = &server.url
        && !valid_url(url)
    {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} 的 url `{url}` 非法（要求 https，或 http 仅限回环 127.0.0.1/localhost/::1）",
                server.name
            ),
        ));
    }
    if server.args.len() > 32 {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} 启动参数数 {} 超上限 32",
                server.name,
                server.args.len()
            ),
        ));
    }
    if server.env.len() > MAX_ENV_KEYS {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} env 键数 {} 超上限 {MAX_ENV_KEYS}",
                server.name,
                server.env.len()
            ),
        ));
    }
    for key in server.env.keys() {
        if !valid_env_key(key) {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!(
                    "MCP 服务器 {} 的 env 键 `{key}` 非法（要求 [A-Za-z0-9_]，长度 1—64）",
                    server.name
                ),
            ));
        }
    }
    if let Some(timeout) = server.timeout_ms
        && (timeout == 0 || timeout > MAX_TIMEOUT_MS)
    {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} timeout_ms {timeout} 越界（1—{MAX_TIMEOUT_MS}）",
                server.name
            ),
        ));
    }
    if let Some(limit) = server.max_output_bytes
        && (limit == 0 || limit > MAX_OUTPUT_LIMIT)
    {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP 服务器 {} max_output_bytes {limit} 越界（1—{MAX_OUTPUT_LIMIT}）",
                server.name
            ),
        ));
    }
    Ok(())
}

/// 校验并规范化 OAuth 字段；错误消息只含字段名，不含 secret 值。
fn bounded_oauth_field(field: &str, value: Option<String>) -> Result<Option<String>, WhError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_OAUTH_FIELD_CHARS || trimmed.chars().any(char::is_control) {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!(
                "MCP oauth.{field} 非法（需非空、无控制字符且不超过 {MAX_OAUTH_FIELD_CHARS} 字符）"
            ),
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_oauth(
    server_name: &str,
    is_http: bool,
    raw: Option<RawOAuth>,
) -> Result<Option<OAuthConfig>, WhError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if !is_http {
        return Err(WhError::new(
            ErrorCode::ParseError,
            format!("MCP 服务器 {server_name} 是 stdio，不支持 oauth（仅 HTTP/SSE）"),
        ));
    }
    let client_id = bounded_oauth_field("client_id", raw.client_id)?;
    let client_secret = bounded_oauth_field("client_secret", raw.client_secret)?;
    let scope = bounded_oauth_field("scope", raw.scope)?;
    let client_name = bounded_oauth_field("client_name", raw.client_name)?;
    let redirect_path = bounded_oauth_field("redirect_path", raw.redirect_path)?;
    if let Some(path) = &redirect_path
        && (!path.starts_with('/') || path.contains('?') || path.contains('#'))
    {
        return Err(WhError::new(
            ErrorCode::ParseError,
            "MCP oauth.redirect_path 非法（需以 / 开头且不含查询或片段）",
        ));
    }
    match raw.kind.trim() {
        "authorization_code" => Ok(Some(OAuthConfig::AuthorizationCode {
            client_id,
            client_secret,
            scope,
            client_name,
            redirect_path,
        })),
        "client_credentials" => {
            if client_id.is_none() || client_secret.is_none() {
                return Err(WhError::new(
                    ErrorCode::ParseError,
                    "MCP oauth client_credentials 需要 client_id 与 client_secret",
                ));
            }
            if redirect_path.is_some() || client_name.is_some() {
                return Err(WhError::new(
                    ErrorCode::ParseError,
                    "MCP oauth client_credentials 不接受 redirect_path 或 client_name",
                ));
            }
            Ok(Some(OAuthConfig::ClientCredentials {
                client_id: client_id.unwrap_or_default(),
                client_secret: client_secret.unwrap_or_default(),
                scope,
            }))
        }
        other => Err(WhError::new(
            ErrorCode::ParseError,
            format!("MCP oauth.type 不支持：{other}（仅 authorization_code／client_credentials）"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::ErrorCode;

    #[test]
    fn parse_valid_config_with_defaults() {
        let config = McpConfig::parse(
            br#"{"servers":[{"name":"fs","command":"npx","args":["-y","server-fs"]}]}"#,
        )
        .expect("合法配置");
        assert_eq!(config.servers.len(), 1);
        let server = &config.servers[0];
        assert_eq!(server.timeout_ms, DEFAULT_TIMEOUT_MS, "缺省超时 30s");
        assert_eq!(server.max_output_bytes, DEFAULT_MAX_OUTPUT_BYTES);
        assert!(server.enabled, "缺省启用");
        assert_eq!(config.enabled_servers().len(), 1);
    }

    #[test]
    fn missing_file_is_correct_empty() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-cfg").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _created = std::fs::create_dir_all(&dir);
        let loaded = McpConfig::load(&dir).expect("缺文件=Ok(None)");
        assert!(loaded.is_none(), "无配置文件=功能关闭（正确的空）");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_present_but_malformed_is_explicit_error() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-bad").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let cfg_dir = dir.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建目录");
        std::fs::write(cfg_dir.join("mcp.json"), b"{ not json }").expect("写坏配置");
        let err = McpConfig::load(&dir).expect_err("坏配置必须显式报错（错误的空）");
        assert_eq!(err.code, ErrorCode::ParseError);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_fields_duplicate_names_and_bounds() {
        let err = McpConfig::parse(br#"{"servers":[{"name":"a","command":"c","bogus":1}]}"#)
            .expect_err("未知字段拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);

        let dup = br#"{"servers":[{"name":"a","command":"c"},{"name":"a","command":"c"}]}"#;
        let err = McpConfig::parse(dup).expect_err("重名拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);

        let err = McpConfig::parse(br#"{"servers":[{"name":"BadName","command":"c"}]}"#)
            .expect_err("大写名拒绝");
        assert!(err.message.contains("非法"), "指名非法原因：{err}");

        let err =
            McpConfig::parse(br#"{"servers":[{"name":"a","command":"c","timeout_ms":900000}]}"#)
                .expect_err("超时越上限拒绝");
        assert!(err.message.contains("越界"), "指名越界：{err}");

        let err =
            McpConfig::parse(br#"{"servers":[{"name":"a","command":"c","env":{"BAD KEY":"v"}}]}"#)
                .expect_err("env 键非法拒绝");
        assert!(err.message.contains("env 键"), "指名 env 键：{err}");
    }

    #[test]
    fn server_count_and_disabled_filter() {
        let mut json = String::from(r#"{"servers":["#);
        for i in 0..MAX_SERVERS {
            if i > 0 {
                json.push(',');
            }
            json.push_str(&format!(r#"{{"name":"s{i}","command":"c"}}"#));
        }
        json.push_str(r#"]}"#);
        let config = McpConfig::parse(json.as_bytes()).expect("恰好 8 台");
        assert_eq!(config.servers.len(), MAX_SERVERS);

        let err = McpConfig::parse(
            br#"{"servers":[{"name":"s0","command":"c"},{"name":"s1","command":"c"},{"name":"s2","command":"c"},{"name":"s3","command":"c"},{"name":"s4","command":"c"},{"name":"s5","command":"c"},{"name":"s6","command":"c"},{"name":"s7","command":"c"},{"name":"s8","command":"c"}]}"#,
        )
        .expect_err("第 9 台拒绝");
        assert!(err.message.contains("超上限"), "指名超上限：{err}");

        let config = McpConfig::parse(
            br#"{"servers":[{"name":"on","command":"c"},{"name":"off","command":"c","enabled":false}]}"#,
        )
        .expect("合法配置");
        assert_eq!(
            config.enabled_servers().len(),
            1,
            "enabled=false 不参与连接"
        );
        assert_eq!(config.enabled_servers()[0].name, "on");
    }

    #[test]
    fn url_field_xor_command_and_scheme() {
        // url 与 command 互斥（ADR-055 §2.3）。
        let err = McpConfig::parse(
            br#"{"servers":[{"name":"a","command":"c","url":"https://example.com/mcp"}]}"#,
        )
        .expect_err("command+url 互斥拒绝");
        assert!(err.message.contains("互斥"), "指名互斥：{err}");

        // 两者皆无 → 拒绝。
        let err =
            McpConfig::parse(br#"{"servers":[{"name":"a"}]}"#).expect_err("缺 command+url 拒绝");
        assert!(err.message.contains("之一"), "指名缺一：{err}");

        // 仅 url（https）→ 合法，command 为空。
        let config =
            McpConfig::parse(br#"{"servers":[{"name":"a","url":"https://example.com/mcp"}]}"#)
                .expect("https 合法");
        assert_eq!(config.servers[0].command, "");
        assert_eq!(
            config.servers[0].url.as_deref(),
            Some("https://example.com/mcp")
        );

        // http 回环（含端口）→ 合法。
        let config =
            McpConfig::parse(br#"{"servers":[{"name":"a","url":"http://127.0.0.1:8080/mcp"}]}"#)
                .expect("http 回环合法");
        assert_eq!(
            config.servers[0].url.as_deref(),
            Some("http://127.0.0.1:8080/mcp")
        );

        // http 远程 → 拒绝（远程明文禁止）。
        let err = McpConfig::parse(br#"{"servers":[{"name":"a","url":"http://example.com/mcp"}]}"#)
            .expect_err("http 远程拒绝");
        assert!(err.message.contains("回环"), "指名回环：{err}");

        // 非 http(s) scheme → 拒绝。
        let err = McpConfig::parse(br#"{"servers":[{"name":"a","url":"ftp://example.com/mcp"}]}"#)
            .expect_err("ftp 拒绝");
        assert!(err.message.contains("非法"), "指名非法：{err}");
    }

    /// 加载层先看元数据：超大文件在读取前即拒绝，不进入反序列化。
    #[test]
    fn oversized_config_is_rejected_before_parse() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-config-oversize")
            .expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建目录");
        std::fs::write(
            dir.join(".whcode").join("mcp.json"),
            vec![b' '; MAX_CONFIG_BYTES + 1],
        )
        .expect("写超大配置");
        let err = McpConfig::load(&dir).expect_err("超大配置必须拒绝");
        assert!(err.message.contains("上限"), "指名上限：{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_config_parses_camel_case_and_snake_case() {
        let camel = br#"{"servers":[{"name":"remote","url":"https://mcp.example/mcp",
            "oauth":{"type":"authorization_code","clientId":"cid","clientSecret":"csecret",
            "scope":"mcp:connect","clientName":"WHCode","redirectPath":"/cb"}}]}"#;
        let config = McpConfig::parse(camel).expect("camelCase OAuth 合法");
        let OAuthConfig::AuthorizationCode {
            client_id,
            client_secret,
            scope,
            client_name,
            redirect_path,
        } = config.servers[0].oauth.clone().expect("oauth")
        else {
            panic!("类型应为 authorization_code");
        };
        assert_eq!(client_id.as_deref(), Some("cid"));
        assert_eq!(client_secret.as_deref(), Some("csecret"));
        assert_eq!(scope.as_deref(), Some("mcp:connect"));
        assert_eq!(client_name.as_deref(), Some("WHCode"));
        assert_eq!(redirect_path.as_deref(), Some("/cb"));
        assert!(!format!("{:?}", config.servers[0].oauth).contains("csecret"));

        let snake = br#"{"servers":[{"name":"machine","url":"https://mcp.example/mcp",
            "oauth":{"type":"client_credentials","client_id":"cid","client_secret":"s3cret",
            "scope":"tools"}}]}"#;
        let config = McpConfig::parse(snake).expect("snake_case OAuth 合法");
        assert!(matches!(
            config.servers[0].oauth,
            Some(OAuthConfig::ClientCredentials { .. })
        ));
        assert!(!format!("{:?}", config.servers[0].oauth).contains("s3cret"));
    }

    #[test]
    fn oauth_config_rejects_stdio_and_incomplete_fields() {
        let stdio = br#"{"servers":[{"name":"local","command":"server",
            "oauth":{"type":"client_credentials","client_id":"cid","client_secret":"s"}}]}"#;
        let err = McpConfig::parse(stdio).expect_err("stdio 不得 OAuth");
        assert!(err.message.contains("stdio"), "{}", err.message);

        let missing = br#"{"servers":[{"name":"remote","url":"https://mcp.example/mcp",
            "oauth":{"type":"client_credentials","client_id":"cid"}}]}"#;
        let err = McpConfig::parse(missing).expect_err("缺 secret 拒绝");
        assert!(err.message.contains("client_secret"), "{}", err.message);

        let unknown = br#"{"servers":[{"name":"remote","url":"https://mcp.example/mcp",
            "oauth":{"type":"bogus"}}]}"#;
        let err = McpConfig::parse(unknown).expect_err("未知类型拒绝");
        assert!(err.message.contains("不支持"), "{}", err.message);

        let bad_redirect = br#"{"servers":[{"name":"remote","url":"https://mcp.example/mcp",
            "oauth":{"type":"authorization_code","redirectPath":"no-slash"}}]}"#;
        let err = McpConfig::parse(bad_redirect).expect_err("回调路径必须 / 开头");
        assert!(err.message.contains("redirect_path"), "{}", err.message);
    }
}
