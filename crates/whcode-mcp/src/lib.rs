//! # MCP 客户端最小集（FR-736/FR-737、ADR-054；ZA-019 补 HTTP/SSE、版本矩阵、目录缓存与 OAuth 原语）
//!
//! stdio 与 Streamable HTTP 两传输的 MCP（Model Context Protocol）客户端：显式配置
//! 驱动的子进程会话、newline 分帧 JSON-RPC 2.0 协议层、`tools/list` 投影与
//! `tools/call` 调用；HTTP 传输支持单条 JSON 与 SSE 流两类响应。
//!
//! 范围（ADR-054 §2）：stdio 与 Streamable HTTP（2025-03-26—2025-11-25 语义）；
//! 现代 era（2026-07-28 的 `server/discover` ＋ 每请求 `_meta` 信封）不在本批次，
//! 另行登记。自研最小 JSON-RPC 客户端——官方 Rust SDK（rmcp）强依赖 tokio，与本仓
//! 全同步架构冲突。
//!
//! 有界性（NFR-215/ADR-054 §2.5—2.7）：
//! - 服务器数 ≤ [`config::MAX_SERVERS`]、单行消息 ≤ [`session::MAX_LINE_BYTES`]、
//!   单次 SSE 消息数 ≤ [`protocol::MAX_SSE_MESSAGES`]；
//! - 每服务器工具 ≤ [`manager::MAX_TOOLS_PER_SERVER`]、MCP 清单总预算
//!   [`manager::MAX_MANIFEST_BYTES`]；目录缓存四重上限见 [`cache`]；
//! - 请求超时默认 30 s（上限 600 s），看门狗线程到点 `terminate_tree` 解锁阻塞读
//!   （瞬态线程，每在途请求一条）；turn 取消令牌同权生效；
//! - 会话生命周期 per-turn：组装清单时 spawn，turn 结束（含早退）经 `Drop` 回收，
//!   无空闲连接池、无常驻线程；多服务器握手经固定有界执行器并行（FR-826／ADR-106）。

#![warn(missing_docs)]

pub mod cache;
pub mod config;
pub mod manager;
pub mod oauth;
pub mod oauth_flow;
pub mod protocol;
pub mod session;
pub mod trust;

pub use cache::{ToolCatalogCache, cache_key};
pub use config::{McpConfig, McpServerConfig, OAuthConfig};
pub use manager::{
    MAX_INSTRUCTIONS_TOTAL_CHARS, MAX_TOOLS_PER_SERVER, MCP_TOOL_PREFIX, McpConnectOptions,
    McpManager, McpManifest, McpToolSet, RESOURCE_LIST_TOOL, RESOURCE_READ_TOOL, parse_tool_name,
    tool_display_name,
};
pub use oauth::{
    AccessToken, AuthorizationRequest, AuthorizationServerMetadata, PkcePair,
    ProtectedResourceMetadata, TokenCache, TokenResponse, build_authorization_url,
    canonical_resource_uri, code_challenge_s256, parse_authorization_server_metadata,
    parse_protected_resource_metadata, parse_token_response, require_pkce_s256,
};
pub use oauth_flow::{
    CallbackListener, DEFAULT_OAUTH_TIMEOUT, INTERACTIVE_WAIT_TIMEOUT, StoredCredential,
    TokenStore, authorize_interactive, ensure_valid_token, force_refresh_token, server_config_key,
};
pub use protocol::{
    MAX_INSTRUCTIONS_CHARS, MAX_RESOURCE_BYTES, MAX_RESOURCES_PER_SERVER, McpResource,
    McpResourceContent, McpResourceList, McpTool, PROTOCOL_VERSION, SUPPORTED_VERSIONS,
    ToolCallResult, parse_sse_messages,
};
pub use session::{CancelFlag, EofKind, HttpTransport, McpSession, StdioTransport, Transport};
