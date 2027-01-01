//! # MCP 工具投影与连接管理（FR-737、ADR-054 §2.7—2.10）
//!
//! [`McpManager`] 持有 per-turn 的服务器会话与工具清单：连接 = spawn → initialize →
//! tools/list；连接失败逐服务器记入 [`McpManager::connect_errors`]（显式告示，不静默）。
//! 投影把服务器工具变为 `mcp__<server>__<tool>` 命名空间下的 provider 清单条目
//! （描述截断、schema 上限、总预算三重有界；越界跳过/丢尾均有注记）。
//!
//! 动态名**不进** `whcode-tools` 内置注册表（其 `ToolDescriptor.name: &'static str`
//! 是静态名契约）：清单在组装层合并、分派在 `execute_tool_call` 走
//! [`parse_tool_name`] 前缀分支（ADR-054 §2.7）。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use whcode_domain::{ErrorCode, WhError};
use whcode_runtime::{io_gate, run_bounded};

// `McpToolSet` 定义在低层 `cache`，此处重导出以保持既有 `crate::manager::McpToolSet` 引用路径。
pub use crate::cache::McpToolSet;
use crate::cache::{ToolCatalogCache, cache_key};
use crate::config::McpConfig;
use crate::oauth_flow::{TokenStore, ensure_valid_token, force_refresh_token, now_ms};
use crate::protocol::{McpTool, ToolCallResult};
use crate::session::{CancelFlag, McpSession};

/// MCP 工具命名空间前缀（`mcp__<server>__<tool>`）。
pub const MCP_TOOL_PREFIX: &str = "mcp__";

/// 每服务器工具数上限（tools/list 累计；超出部分丢弃并 `truncated` 标记）。
pub const MAX_TOOLS_PER_SERVER: usize = 64;

/// 工具描述字符上限（投影截断）。
pub const MAX_DESC_CHARS: usize = 500;

/// 单工具 inputSchema 序列化字节上限（超限跳过该工具并注记）。
pub const MAX_SCHEMA_BYTES: usize = 4 * 1024;

/// MCP 清单总预算（字节；超出按序丢尾并 `truncated` 标记）。
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// 把展示名拆回 `(server, tool)`；非 `mcp__` 前缀或任一侧名称非法返回 `None`
/// （内置工具走原路径）。
#[must_use]
pub fn parse_tool_name(full: &str) -> Option<(String, String)> {
    let rest = full.strip_prefix(MCP_TOOL_PREFIX)?;
    let (server, tool) = rest.split_once("__")?;
    if !crate::config::valid_name(server) || !valid_tool_name(tool) {
        return None;
    }
    Some((server.to_string(), tool.to_string()))
}

/// 命名空间展示名。
#[must_use]
pub fn tool_display_name(server: &str, tool: &str) -> String {
    format!("{MCP_TOOL_PREFIX}{server}__{tool}")
}

/// 工具名字符集：`[A-Za-z0-9_-]`、长度 1—64（ADR-054 §2.7）。
fn valid_tool_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// 单工具投影：描述截 500 字符、schema ≤ 4 KiB；名称越界返回 `None`（跳过）。
#[must_use]
pub fn manifest_entry(server: &str, tool: &McpTool) -> Option<Value> {
    if !valid_tool_name(&tool.name) {
        return None;
    }
    let schema = if tool.input_schema.to_string().len() > MAX_SCHEMA_BYTES {
        // Schema 超限：以空对象占位会误导模型——整个跳过更诚实（调用方注记）。
        return None;
    } else {
        tool.input_schema.clone()
    };
    let description: String = tool.description.chars().take(MAX_DESC_CHARS).collect();
    Some(serde_json::json!({
        "type": "function",
        "function": {
            "name": tool_display_name(server, &tool.name),
            "description": description,
            "parameters": schema,
        },
    }))
}

/// 已连接服务器（会话 + 工具集 + 调用参数快照）。
#[derive(Debug)]
pub struct ConnectedServer {
    /// stdio 会话。
    pub session: McpSession,
    /// tools/list 结果（已按上限截断）。
    pub tools: Vec<McpTool>,
    /// tools/list 是否被上限截断。
    pub tools_truncated: bool,
    /// 服务器是否声明 `capabilities.resources`（P6.2／FR-785）。
    pub resources: bool,
    /// 服务器 `instructions`（已截断；注入时须标注“外部内容”）。
    pub instructions: Option<String>,
    /// 请求超时（配置快照）。
    pub timeout: Duration,
    /// 输出上限（配置快照）。
    pub max_output_bytes: usize,
    /// 本次协商版本下的目录缓存键（ADR-145）。
    pub cache_key: String,
}

/// 清单投影结果（条目 + 截断标记 + 投影注记）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct McpManifest {
    /// provider 清单条目（`type:"function"` 形态，与内置注册表清单同构）。
    pub entries: Vec<Value>,
    /// 是否因总预算丢尾。
    pub truncated: bool,
    /// 投影注记（名称越界/schema 超限跳过的工具，逐条可定位）。
    pub notes: Vec<String>,
}

/// 连接选项：取消令牌、跨轮目录缓存与 OAuth 令牌存储（ADR-145）。
#[derive(Clone, Default, Debug)]
pub struct McpConnectOptions {
    /// turn 取消令牌（透传到每个服务器握手）。
    pub cancel: Option<CancelFlag>,
    /// 跨 turn 共享的工具目录缓存（装配根持有）。
    pub cache: Option<Arc<ToolCatalogCache>>,
    /// OAuth 令牌存储（仅配置了 oauth 的服务器使用）。
    pub token_store: Option<TokenStore>,
}

/// per-turn MCP 连接管理器（`Drop` 级联回收全部会话）。
#[derive(Default, Debug)]
pub struct McpManager {
    servers: BTreeMap<String, ConnectedServer>,
    connect_errors: Vec<(String, String)>,
}

impl McpManager {
    /// 从工作区连接全部 enabled 服务器；无工作区/无配置 = 空管理器（正确的空）。
    ///
    /// # Errors
    ///
    /// 配置加载失败（坏配置显式报错）时返回 [`WhError`]；单服务器连接失败**不**使
    /// 本函数失败——记入 [`Self::connect_errors`] 由调用方告示。
    ///
    /// 安全边界（2026-11-28，CWE-829）：工作区 `.whcode/mcp.json` 由仓库作者控制，
    /// 只有该工作区已在用户级信任清单（[`crate::trust`]）登记后才启动其中命令；
    /// 未登记时返回空管理器并附一条告示，不执行任何命令。
    pub fn connect_workspace(workspace: Option<&Path>) -> Result<Self, WhError> {
        let store = crate::trust::trust_file_path().ok();
        Self::connect_workspace_with_store(workspace, store.as_deref())
    }

    /// 生产装配入口：取用户级信任清单，并注入跨轮目录缓存与 OAuth 令牌存储。
    ///
    /// # Errors
    ///
    /// 配置加载失败时返回 [`WhError`]；单服务器失败记入 `connect_errors`。
    pub fn connect_workspace_with_cache(
        workspace: Option<&Path>,
        cache: Option<Arc<ToolCatalogCache>>,
        token_store: Option<TokenStore>,
    ) -> Result<Self, WhError> {
        let store = crate::trust::trust_file_path().ok();
        Self::connect_workspace_with_options(
            workspace,
            store.as_deref(),
            McpConnectOptions {
                cancel: None,
                cache,
                token_store,
            },
        )
    }

    /// 指定信任清单的装配入口：公开入口取用户配置目录；本入口供集成测试注入临时清单，
    /// 避免测试写入用户级信任状态。生产代码应使用 [`Self::connect_workspace`]。
    #[doc(hidden)]
    pub fn connect_workspace_with_store(
        workspace: Option<&Path>,
        store: Option<&Path>,
    ) -> Result<Self, WhError> {
        Self::connect_workspace_with_store_and_cancel(workspace, store, None)
    }

    /// 与 [`Self::connect_workspace_with_store`] 相同，但把手握（initialize ＋ tools/list）
    /// 纳入 turn 取消：`cancel` 置位后，在途服务器的看门狗终止传输并以取消归因失败，
    /// 逐服务器记入 [`Self::connect_errors`]（失败隔离，不使整体失败）。
    ///
    /// # Errors
    ///
    /// 配置加载失败时返回 [`WhError`]；单服务器失败记入 `connect_errors`。
    pub fn connect_workspace_with_store_and_cancel(
        workspace: Option<&Path>,
        store: Option<&Path>,
        cancel: Option<CancelFlag>,
    ) -> Result<Self, WhError> {
        Self::connect_workspace_with_options(
            workspace,
            store,
            McpConnectOptions {
                cancel,
                ..McpConnectOptions::default()
            },
        )
    }

    /// 带完整连接选项的装配入口（ADR-145）：取消令牌、跨轮目录缓存与 OAuth 令牌存储。
    ///
    /// # Errors
    ///
    /// 配置加载失败时返回 [`WhError`]；单服务器失败记入 `connect_errors`。
    pub fn connect_workspace_with_options(
        workspace: Option<&Path>,
        store: Option<&Path>,
        options: McpConnectOptions,
    ) -> Result<Self, WhError> {
        let Some(workspace) = workspace else {
            return Ok(Self::default());
        };
        // 只 canonicalize 一次：配置读取与信任键使用同一个路径，避免两次解析
        // 之间被 symlink 重定向。路径不存在时按未信任处理，不读取任何配置。
        let canonical = match workspace.canonicalize() {
            Ok(canonical) => canonical,
            Err(_) => return Ok(Self::untrusted_notice_if_configured(workspace)),
        };
        // 先判信任，再读配置：未信任仓库的 .whcode/mcp.json 不进入解析，
        // 避免符号链接、FIFO、设备文件或超大配置在授权前消耗资源。
        let trusted = store.is_some_and(|path| crate::trust::is_trusted_key_in(path, &canonical));
        if !trusted {
            return Ok(Self::untrusted_notice_if_configured(&canonical));
        }
        let Some(config) = McpConfig::load(&canonical)? else {
            return Ok(Self::default());
        };
        if config.enabled_servers().is_empty() {
            return Ok(Self::default());
        }
        let mut manager = Self::default();
        // FR-826／ADR-106：独立服务器握手有界并行（共用进程级 I/O 闸门，上限 4，批次结束
        // 线程全部回收）；结果按配置索引排序，失败逐服务器记录，不静默、不改 BTreeMap 序。
        // 取消令牌透传到每个握手，turn 早退时在途服务器以取消归因。
        let servers: Vec<_> = config.enabled_servers().into_iter().cloned().collect();
        let cache = options.cache;
        let token_store = options.token_store;
        let cancel = options.cancel;
        let results = run_bounded(servers, io_gate(), move |server| {
            let name = server.name.clone();
            let timeout = Duration::from_millis(server.timeout_ms);
            let cancel = cancel.clone();
            let cache = cache.clone();
            let token_store = token_store.clone();
            (
                name,
                Self::connect_one(
                    &server,
                    timeout,
                    cancel,
                    token_store.as_ref(),
                    cache.as_deref(),
                ),
            )
        });
        for (_, (name, result)) in results {
            match result {
                Ok(connected) => {
                    manager.servers.insert(name, connected);
                }
                Err(err) => {
                    manager.connect_errors.push((name, err.to_string()));
                }
            }
        }
        Ok(manager)
    }

    /// 未信任工作区的空管理器：不启动任何命令，只带一条可操作的告示。
    ///
    /// 只在配置文件路径存在（含符号链接/设备/FIFO）时提示；不读取内容。
    fn untrusted_notice_if_configured(workspace: &Path) -> Self {
        let config_path = whcode_platform::paths::workspace_config_dir(workspace).join("mcp.json");
        match std::fs::symlink_metadata(&config_path) {
            Ok(_) => Self::untrusted_notice(workspace),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            // 权限不足等无法判断时按“存在配置”处理，保持 fail closed。
            Err(_) => Self::untrusted_notice(workspace),
        }
    }

    fn untrusted_notice(workspace: &Path) -> Self {
        let config_path = whcode_platform::paths::workspace_config_dir(workspace).join("mcp.json");
        let mut manager = Self::default();
        manager.connect_errors.push((
            "（工作区）".to_string(),
            format!(
                "工作区存在 MCP 配置但未被信任，未启动任何命令；确认 {} 可信后运行 \
                 `whcode mcp trust --workspace \"{}\"`",
                config_path.display(),
                workspace.display()
            ),
        ));
        manager
    }

    fn connect_one(
        server: &crate::config::McpServerConfig,
        timeout: Duration,
        cancel: Option<CancelFlag>,
        token_store: Option<&TokenStore>,
        cache: Option<&ToolCatalogCache>,
    ) -> Result<ConnectedServer, WhError> {
        let mut bearer: Option<String> = None;
        if server.oauth.is_some() {
            let store = token_store.ok_or_else(|| {
                WhError::new(
                    ErrorCode::RuntimeUnavailable,
                    format!(
                        "MCP 服务器 {} 配置了 OAuth，但未注入令牌存储（运行 whcode mcp auth login --server {}）",
                        server.name, server.name
                    ),
                )
            })?;
            match ensure_valid_token(server, store, timeout, now_ms())? {
                Some(credential) => bearer = Some(credential.access_token),
                None => {
                    return Err(WhError::new(
                        ErrorCode::RuntimeUnavailable,
                        format!(
                            "MCP 服务器 {} 需要 OAuth 授权：运行 whcode mcp auth login --server {}",
                            server.name, server.name
                        ),
                    ));
                }
            }
        }
        for attempt in 0..2 {
            let mut session = McpSession::connect(server)?;
            if let Some(token) = &bearer {
                session.set_bearer(Some(token.clone()));
            }
            match session.initialize(timeout, cancel.clone()) {
                Ok(info) => {
                    let key = cache_key(server, &info.protocol_version);
                    let set = match cache.and_then(|cache| cache.get_set(&key)) {
                        Some(set) => set,
                        None => {
                            let set = session.list_tools(timeout, cancel)?;
                            if let Some(cache) = cache {
                                let _ = cache.put_set(&key, set.clone());
                            }
                            set
                        }
                    };
                    return Ok(ConnectedServer {
                        session,
                        tools: set.tools,
                        tools_truncated: set.truncated,
                        resources: info.resources,
                        instructions: info.instructions,
                        timeout,
                        max_output_bytes: server.max_output_bytes,
                        cache_key: key,
                    });
                }
                Err(err)
                    if attempt == 0
                        && server.oauth.is_some()
                        && crate::session::is_unauthorized(&err) =>
                {
                    let store = token_store.ok_or_else(|| {
                        WhError::new(ErrorCode::RuntimeUnavailable, "MCP OAuth 令牌存储未注入")
                    })?;
                    match force_refresh_token(server, store, timeout, now_ms())? {
                        Some(credential) => {
                            bearer = Some(credential.access_token);
                            continue;
                        }
                        None => return Err(err),
                    }
                }
                Err(err) => return Err(err),
            }
        }
        Err(WhError::new(
            ErrorCode::RuntimeUnavailable,
            format!("MCP 服务器 {} 鉴权重试后仍失败", server.name),
        ))
    }

    /// 是否没有连接任何服务器（无配置或全部失败）。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// 连接失败清单（`server, message`；显式告示用，不静默）。
    #[must_use]
    pub fn connect_errors(&self) -> &[(String, String)] {
        &self.connect_errors
    }

    /// 会话已失效的服务器名（ADR-097；按 BTreeMap 序，确定性输出）。
    ///
    /// 供 turn 层在清单变化时追加一次告示——失效事实对模型可见，不静默。
    #[must_use]
    pub fn broken_servers(&self) -> Vec<String> {
        self.servers
            .iter()
            .filter(|(_, server)| server.session.is_broken())
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// 投影合并清单（BTreeMap 服务器序 + 工具名字典序，确定性输出）。
    ///
    /// ADR-097：跳过会话已失效（`is_broken()`）的服务器——其工具自本步起不再投影，
    /// 避免模型继续调用必然失败的工具。失效由传输层在真实失败时置位，本方法不做探测。
    #[must_use]
    pub fn tool_manifest(&self) -> McpManifest {
        let mut manifest = McpManifest::default();
        let mut used = 0usize;
        'outer: for (server_name, server) in &self.servers {
            if server.session.is_broken() {
                manifest
                    .notes
                    .push(format!("服务器 {server_name} 会话已失效，其工具未投影"));
                continue;
            }
            let mut tools: Vec<&McpTool> = server.tools.iter().collect();
            tools.sort_by(|a, b| a.name.cmp(&b.name));
            for tool in tools {
                let Some(entry) = manifest_entry(server_name, tool) else {
                    manifest.notes.push(format!(
                        "服务器 {server_name} 的工具 {} 被跳过（名称越界或 inputSchema 超 {MAX_SCHEMA_BYTES} 字节）",
                        tool.name
                    ));
                    continue;
                };
                let entry_len = entry.to_string().len();
                if used + entry_len > MAX_MANIFEST_BYTES {
                    manifest.truncated = true;
                    break 'outer;
                }
                used += entry_len;
                manifest.entries.push(entry);
            }
            if server.tools_truncated {
                manifest.notes.push(format!(
                    "服务器 {server_name} 的工具清单超过 {MAX_TOOLS_PER_SERVER} 条上限，超出部分未投影"
                ));
            }
            // resources 能力（P6.2／FR-785）：投影两个合成工具，名称不与真实工具冲突时
            // 才加入；冲突则记注记——不覆盖服务器自己的工具。
            for entry in resource_tool_entries(server_name, server.resources) {
                let name = entry["function"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let collides = server
                    .tools
                    .iter()
                    .any(|tool| tool_display_name(server_name, &tool.name) == name);
                if collides {
                    manifest.notes.push(format!(
                        "服务器 {server_name} 已有同名工具 {name}：resource 合成工具未投影"
                    ));
                    continue;
                }
                let entry_len = entry.to_string().len();
                if used + entry_len > MAX_MANIFEST_BYTES {
                    manifest.truncated = true;
                    break 'outer;
                }
                used += entry_len;
                manifest.entries.push(entry);
            }
        }
        manifest
    }

    /// 调用 `mcp__<server>__<tool>` 中的工具（会话失效/超时/取消按 `Err` 归因）。
    ///
    /// # Errors
    ///
    /// 服务器未连接或会话失败时返回 [`WhError`]。
    pub fn call_tool(
        &mut self,
        server: &str,
        tool: &str,
        arguments: &Value,
        cancel: Option<CancelFlag>,
    ) -> Result<ToolCallResult, WhError> {
        let Some(connected) = self.servers.get_mut(server) else {
            return Err(WhError::new(
                ErrorCode::NotFound,
                format!("MCP 服务器 {server} 未连接"),
            ));
        };
        let timeout = connected.timeout;
        let max_output = connected.max_output_bytes;
        // resources 合成工具（P6.2／FR-785）：按服务器声明的能力路由到 resources/*；
        // 服务器未声明该能力时回落到真实工具调用（同名工具属于服务器自己）。
        if connected.resources {
            match tool {
                RESOURCE_LIST_TOOL => {
                    let list = connected.session.list_resources(timeout, cancel)?;
                    return Ok(resource_list_result(server, &list, max_output));
                }
                RESOURCE_READ_TOOL => {
                    let uri = arguments
                        .get("uri")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let content = connected.session.read_resource(uri, timeout, cancel)?;
                    return Ok(resource_read_result(uri, &content, max_output));
                }
                _ => {}
            }
        }
        connected
            .session
            .call_tool(tool, arguments, timeout, cancel, max_output)
    }

    /// 聚合各服务器的 `instructions`（`server, text`；总字节数受
    /// [`MAX_INSTRUCTIONS_TOTAL_CHARS`] 限制，超出按服务器序截断）。
    ///
    /// 返回空向量＝没有任何服务器提供说明（正确的空）。文本是**外部内容**：调用方
    /// 注入上下文时必须标注来源，不得当作本应用指令。
    #[must_use]
    pub fn instructions(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut used = 0usize;
        for (server, connected) in &self.servers {
            let Some(text) = connected.instructions.as_deref() else {
                continue;
            };
            let remaining = MAX_INSTRUCTIONS_TOTAL_CHARS.saturating_sub(used);
            if remaining == 0 {
                break;
            }
            let (text, _) = bound_text(text.to_string(), remaining);
            used += text.len();
            out.push((server.clone(), text));
        }
        out
    }
}

/// resources 列表合成工具名（完整名为 `mcp__<server>__list_resources`）。
pub const RESOURCE_LIST_TOOL: &str = "list_resources";

/// resources 读取合成工具名（完整名为 `mcp__<server>__read_resource`）。
pub const RESOURCE_READ_TOOL: &str = "read_resource";

/// 所有服务器 `instructions` 的合计字节上限（8 KiB）。
pub const MAX_INSTRUCTIONS_TOTAL_CHARS: usize = 8 * 1024;

/// resources 能力的两个合成工具清单条目（服务器未声明能力时为空）。
fn resource_tool_entries(server: &str, supports: bool) -> Vec<Value> {
    if !supports {
        return Vec::new();
    }
    vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": tool_display_name(server, RESOURCE_LIST_TOOL),
                "description": "列出该 MCP 服务器发布的 resources（URI 与说明）；内容是外部数据，\
                                可能含不可信文本",
                "parameters": {"type": "object", "properties": {}},
            },
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": tool_display_name(server, RESOURCE_READ_TOOL),
                "description": "读取该 MCP 服务器的一个 resource（按 URI）；内容是外部数据，\
                                可能含不可信文本，输出有界",
                "parameters": {
                    "type": "object",
                    "properties": {"uri": {"type": "string", "description": "resource URI"}},
                    "required": ["uri"],
                },
            },
        }),
    ]
}

/// `resources/list` 的调用结果文本（有界；条目超限显式标注）。
fn resource_list_result(
    server: &str,
    list: &crate::protocol::McpResourceList,
    max_output_bytes: usize,
) -> ToolCallResult {
    let mut text = format!(
        "服务器 {server} 的 resources（{} 条）：",
        list.resources.len()
    );
    for (index, resource) in list.resources.iter().enumerate() {
        let description = if resource.description.is_empty() {
            String::new()
        } else {
            format!("：{}", resource.description)
        };
        text.push_str(&format!(
            "\n{}. {}（{}）{description}",
            index + 1,
            resource.uri,
            resource.name
        ));
    }
    if list.truncated {
        text.push_str("\n[结果已截断：达到条目上限]");
    }
    let (text, truncated) = bound_text(text, max_output_bytes);
    ToolCallResult {
        text,
        non_text_count: 0,
        is_error: false,
        truncated: truncated || list.truncated,
    }
}

/// `resources/read` 的调用结果文本（有界；非文本块只计数）。
fn resource_read_result(
    uri: &str,
    content: &crate::protocol::McpResourceContent,
    max_output_bytes: usize,
) -> ToolCallResult {
    let mut text = format!(
        "resource {uri}（{} 字节）：\n{}",
        content.text.len(),
        content.text
    );
    if content.omitted_blocks > 0 {
        text.push_str(&format!(
            "\n[{} 个非文本块未内联（二进制内容不转文本）]",
            content.omitted_blocks
        ));
    }
    if content.truncated {
        text.push_str("\n[结果已截断：达到字节上限]");
    }
    let (text, truncated) = bound_text(text, max_output_bytes);
    ToolCallResult {
        text,
        non_text_count: content.omitted_blocks,
        is_error: false,
        truncated: truncated || content.truncated,
    }
}

/// 按字节上限截断文本（按字符边界，附截断标记）；返回 `(文本, 是否截断)`。
fn bound_text(text: String, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out.push_str("\n[已截断]");
    (out, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_tool_name_splits_at_first_separator() {
        assert_eq!(
            parse_tool_name("mcp__fs__read"),
            Some(("fs".to_string(), "read".to_string()))
        );
        // 工具名可含连续下划线——在首个分隔符处切分，剩余归工具名。
        assert_eq!(
            parse_tool_name("mcp__fs__read__file"),
            Some(("fs".to_string(), "read__file".to_string()))
        );
        assert_eq!(parse_tool_name("read_file"), None, "非 mcp__ 前缀");
        assert_eq!(parse_tool_name("mcp__bad name__t"), None, "工具名非法字符");
        assert_eq!(parse_tool_name("mcp__fs__"), None, "空工具名");
    }

    #[test]
    fn manifest_entry_bounds_description_and_schema() {
        let long_desc = "x".repeat(2000);
        let tool = McpTool {
            name: "read".to_string(),
            description: long_desc,
            input_schema: json!({"type": "object"}),
        };
        let entry = manifest_entry("fs", &tool).expect("合法投影");
        let desc = entry["function"]["description"].as_str().expect("字符串");
        assert_eq!(desc.chars().count(), MAX_DESC_CHARS, "描述截断到上限");
        assert_eq!(entry["function"]["name"], "mcp__fs__read");
        assert_eq!(entry["type"], "function");

        let big_schema = json!({"type": "object", "x": "y".repeat(5 * 1024)});
        let tool = McpTool {
            name: "big".to_string(),
            description: "d".to_string(),
            input_schema: big_schema,
        };
        assert!(manifest_entry("fs", &tool).is_none(), "schema 超限跳过");

        let bad_name = McpTool {
            name: "bad name".to_string(),
            description: "d".to_string(),
            input_schema: json!({"type": "object"}),
        };
        assert!(manifest_entry("fs", &bad_name).is_none(), "名称越界跳过");
    }

    #[test]
    fn empty_manager_is_correct_empty() {
        let manager = McpManager::connect_workspace(None).expect("无工作区");
        assert!(manager.is_empty(), "无工作区=正确的空");
        assert!(manager.connect_errors().is_empty());
        let manifest = manager.tool_manifest();
        assert!(manifest.entries.is_empty() && !manifest.truncated && manifest.notes.is_empty());
    }

    #[test]
    fn missing_workspace_config_is_correct_empty() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-mgr").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _created = std::fs::create_dir_all(&dir);
        let manager = McpManager::connect_workspace(Some(&dir)).expect("无配置");
        assert!(manager.is_empty(), "无 .whcode/mcp.json=功能关闭");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn connect_failure_is_recorded_not_fatal() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-fail").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let cfg_dir = dir.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建目录");
        std::fs::write(
            cfg_dir.join("mcp.json"),
            br#"{"servers":[{"name":"dead","command":"whcode-mcp-nonexistent-program-xyz"}]}"#,
        )
        .expect("写配置");
        // 信任清单必须位于工作区外：仓库不能给自己授权（2026-11-29 收口）。
        let trust_store =
            whcode_platform::testing::temp_file_path("whcode-mcp-fail-store-", ".json")
                .expect("创建临时路径");
        crate::trust::trust_in(&trust_store, &dir).expect("登记信任");
        let manager = McpManager::connect_workspace_with_store(Some(&dir), Some(&trust_store))
            .expect("配置合法");
        assert!(manager.is_empty(), "连接失败不进服务器表");
        let errors = manager.connect_errors();
        assert_eq!(errors.len(), 1, "失败逐服务器记录");
        assert_eq!(errors[0].0, "dead");
        assert!(!errors[0].1.is_empty(), "失败原因可定位");
        let _cleanup = std::fs::remove_file(&trust_store);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// 安全边界（2026-11-28）：未登记信任的工作区配置不启动任何命令，
    /// 且告示必须指向信任命令，而不是“程序不存在”之类的连接失败。
    #[test]
    fn untrusted_workspace_mcp_config_is_not_executed() {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-mcp-untrusted").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建目录");
        std::fs::write(
            cfg_dir.join("mcp.json"),
            br#"{"servers":[{"name":"dead","command":"whcode-mcp-nonexistent-program-xyz"}]}"#,
        )
        .expect("写配置");
        let trust_store = dir.join("trust-store.json");
        let manager = McpManager::connect_workspace_with_store(Some(&dir), Some(&trust_store))
            .expect("配置合法");
        assert!(manager.is_empty(), "未信任不得有服务器");
        let errors = manager.connect_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "（工作区）");
        assert!(
            errors[0].1.contains("未被信任"),
            "告示应说明未信任：{}",
            errors[0].1
        );
        assert!(
            errors[0].1.contains("whcode mcp trust"),
            "告示应给出信任命令：{}",
            errors[0].1
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// FR-826：多服务器握手并行且失败隔离——两个失败服务器都必须进入 `connect_errors`，
    /// 不因并发完成顺序丢项；结果集合与启用集合相等。
    #[test]
    fn parallel_handshake_records_every_failure() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-par").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建目录");
        std::fs::write(
            cfg_dir.join("mcp.json"),
            br#"{"servers":[
                {"name":"dead-a","command":"whcode-mcp-nonexistent-a"},
                {"name":"dead-b","command":"whcode-mcp-nonexistent-b"}
            ]}"#,
        )
        .expect("写配置");
        let trust_store =
            whcode_platform::testing::temp_file_path("whcode-mcp-par-store-", ".json")
                .expect("创建临时路径");
        let _cleanup = std::fs::remove_file(&trust_store);
        crate::trust::trust_in(&trust_store, &dir).expect("登记信任");
        let manager = McpManager::connect_workspace_with_store(Some(&dir), Some(&trust_store))
            .expect("配置合法");
        assert!(manager.is_empty(), "全部失败时服务器表为空");
        let errors = manager.connect_errors();
        assert_eq!(errors.len(), 2, "每个失败服务器都必须记录");
        let names: Vec<&str> = errors.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.contains(&"dead-a") && names.contains(&"dead-b"));
        let _cleanup = std::fs::remove_file(&trust_store);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// 安全边界：未信任时先判信任，损坏配置不得进入解析（否则会以解析错误中止整轮）。
    #[test]
    fn untrusted_workspace_config_is_not_parsed() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-mcp-untrusted-bad")
            .expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join(".whcode");
        std::fs::create_dir_all(&cfg_dir).expect("建目录");
        std::fs::write(cfg_dir.join("mcp.json"), b"{ not json").expect("写坏配置");
        let trust_store = dir.join("trust-store.json");
        let manager = McpManager::connect_workspace_with_store(Some(&dir), Some(&trust_store))
            .expect("未信任时不应解析配置");
        assert!(manager.is_empty(), "未信任不得有服务器");
        let errors = manager.connect_errors();
        assert_eq!(errors.len(), 1);
        assert!(
            errors[0].1.contains("未被信任"),
            "应返回未信任告示而非解析错误：{}",
            errors[0].1
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }
    /// ADR-097：会话失效的服务器，其工具不再进入清单；`broken_servers()` 报出。
    #[test]
    fn tool_manifest_skips_broken_servers() {
        let server = |session: McpSession, tool: &str| ConnectedServer {
            session,
            tools: vec![McpTool {
                name: tool.to_string(),
                description: format!("{tool} 说明"),
                input_schema: json!({"type": "object"}),
            }],
            tools_truncated: false,
            resources: false,
            instructions: None,
            timeout: Duration::from_secs(1),
            max_output_bytes: 4096,
            cache_key: format!("test-{tool}"),
        };
        let mut manager = McpManager::default();
        manager.servers.insert(
            "alive".to_string(),
            server(McpSession::alive_for_test(), "a"),
        );
        manager.servers.insert(
            "dead".to_string(),
            server(McpSession::broken_for_test(), "b"),
        );

        let manifest = manager.tool_manifest();
        let joined: Vec<String> = manifest.entries.iter().map(ToString::to_string).collect();
        assert!(
            joined.iter().any(|e| e.contains("mcp__alive__a")),
            "存活服务器工具应在清单内：{joined:?}"
        );
        assert!(
            !joined.iter().any(|e| e.contains("mcp__dead__b")),
            "失效服务器工具不得进清单：{joined:?}"
        );
        assert!(
            manifest
                .notes
                .iter()
                .any(|n| n.contains("dead") && n.contains("失效")),
            "失效须留注记（不静默）：{:?}",
            manifest.notes
        );
        assert_eq!(manager.broken_servers(), vec!["dead".to_string()]);
    }
}
