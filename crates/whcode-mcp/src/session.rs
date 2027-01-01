//! # MCP 会话（FR-736、ADR-054 §2.4—2.6；ADR-055 §2.1 传输抽象）
//!
//! [`McpSession`] 是**传输无关**的协议会话：initialize 握手、tools/list、tools/call、
//! 请求/响应配对、外来消息计数、失效标记。实际 I/O 经 [`Transport`] 六原语解耦——
//! stdio 子进程（[`StdioTransport`]，ADR-054 §2.4—2.6）与 HTTP 端点（后续批次，
//! ADR-055 §2.2）各实现；协议/投影/权限层保持传输无关。
//!
//! 并发/线程模型（NFR-216、ADR-054 §2.5）：会话本身零常驻线程；每个在途请求由
//! `Watchdog` 创建一条瞬态看门狗线程——到点（超时或取消）调用 [`Transport`] 的
//! `abort_handle` 终止传输（stdio：`terminate_tree` 使阻塞中的读以 EOF 解锁）。
//! 看门狗为分离线程，退出由 `done` 标志驱动（至多存活到 deadline + 一个轮询周期），
//! 不 join。
//!
//! 超时窗口覆盖**写与读全程**：看门狗在写请求行之前武装（大参数写入同样受保护）。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use whcode_domain::{ErrorCode, WhError};

use crate::config::McpServerConfig;
use crate::manager::{MAX_TOOLS_PER_SERVER, McpToolSet};
use crate::protocol::{
    self, CLIENT_NAME, Incoming, InitializeResult, METHOD_NOT_FOUND, PROTOCOL_VERSION,
    ToolCallResult,
};

/// 单行入站消息上限（字节；超出即会话失效并终止传输，防无界累积）。
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// 单次请求容忍的外来消息上限（未配对响应/通知/服务器请求；超出即会话失效，
/// 防服务器刷屏造成实际上的无界读取）。
const MAX_FOREIGN_MESSAGES: u32 = 64;

/// tools/list 分页的页数上限：空页加新游标不得让循环永不结束（有界，NFR-215）。
const MAX_TOOL_LIST_PAGES: usize = 8;

/// shutdown 对优雅退出的宽限时长。
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// 看门狗轮询间隔（同时是取消请求的响应上限）。
const WATCHDOG_POLL: Duration = Duration::from_millis(50);

/// 取消标志（`Arc<AtomicBool>`；whcode-app 由 `whcode_llm::CancelToken::shared_flag`
/// 桥接构造，跨线程共享给看门狗）。
#[derive(Clone, Default, Debug)]
pub struct CancelFlag {
    flag: Arc<AtomicBool>,
}

impl CancelFlag {
    /// 从共享原子标志构造。
    #[must_use]
    pub fn from_shared(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }

    /// 是否已请求取消。
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// 是否 OAuth 未授权（HTTP 401）错误；仅用于管理器决定是否刷新令牌重试一次。
#[must_use]
pub fn is_unauthorized(err: &WhError) -> bool {
    err.code == ErrorCode::RuntimeUnavailable && err.message.contains("需鉴权")
}

/// EOF 归因种类（传输自检退出状态后报告；会话层据此格式化错误消息）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EofKind {
    /// 取消标志已置位（请求被上层取消）。
    Cancelled,
    /// 对端已退出（超时看门狗杀树，或服务器自行退出）。
    Exited,
    /// 对端意外关闭（非取消非退出——传输中断）。
    Closed,
}

/// 传输抽象（ADR-055 §2.1）：会话层只依赖以下原语；写帧/读帧/终止各自实现。
///
/// 对象安全（`Box<dyn Transport>` 由 [`McpSession`] 持有）；stdio 与 HTTP 两实现
/// 共享同一协议层。`abort_handle` 返回**侧信道**终止句柄（不借用 `self`，避免与
/// 阻塞中的 `read_message` 互锁——看门狗在独立线程调用）。
pub trait Transport: Send {
    /// 写一帧（stdio：单行换行分帧；http：POST JSON 帧）。`timeout`/`cancel` 供
    /// http 的请求超时与取消前置检查（stdio 由看门狗覆盖，忽略之）。失败即传输失效。
    fn write_message(
        &mut self,
        line: &str,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<(), WhError>;

    /// 读一帧；`Ok(None)` 表示对端关闭（EOF）。必须受 `cap` 上限约束（有界）。
    fn read_message(&mut self, cap: usize) -> Result<Option<String>, WhError>;

    /// 独立终止句柄（看门狗侧信道；不借用 `self`）。
    fn abort_handle(&self) -> Arc<dyn Fn() + Send + Sync>;

    /// EOF 归因（`&mut self` 允许传输自检退出状态，如 `try_wait` 去竞态）。
    fn eof_kind(&mut self, cancel: Option<CancelFlag>) -> EofKind;

    /// 优雅/强制关闭（幂等）：stdio 关管道→宽限→杀树→reap；http 发 DELETE+释放连接。
    fn shutdown(&mut self);

    /// 诊断/零残留断言 pid（HTTP 无进程，返回 0）。
    fn pid(&self) -> u32;

    /// 通知传输层 initialize 协商后的协议版本：HTTP 需在后续每个 POST 的
    /// `MCP-Protocol-Version` 头回带该版本（MCP Streamable HTTP，2025-06-18+）。
    /// stdio 无此头，默认空操作。
    fn set_protocol_version(&mut self, _version: &str) {}

    /// 注入 OAuth 访问令牌（`Authorization: Bearer <token>`）；仅 HTTP 使用。
    /// 令牌只在本层持有，绝不经日志/事件/错误消息外泄（调用方保证求值即用即弃）。
    fn set_bearer(&mut self, _token: Option<String>) {}
}

/// 测试用空传输（ADR-097 清单过滤单测）：所有协议操作返回错误、读为 EOF。
#[cfg(test)]
struct NullTransport;

#[cfg(test)]
impl Transport for NullTransport {
    fn write_message(
        &mut self,
        _line: &str,
        _timeout: Duration,
        _cancel: Option<CancelFlag>,
    ) -> Result<(), WhError> {
        Err(WhError::internal("NullTransport 不支持写入"))
    }

    fn read_message(&mut self, _cap: usize) -> Result<Option<String>, WhError> {
        Ok(None)
    }

    fn abort_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }

    fn eof_kind(&mut self, _cancel: Option<CancelFlag>) -> EofKind {
        EofKind::Closed
    }

    fn shutdown(&mut self) {}

    fn pid(&self) -> u32 {
        0
    }
}

/// 瞬态看门狗：轮询（deadline / 取消 / done），到点调用终止句柄解锁阻塞读。
struct Watchdog {
    done: Arc<AtomicBool>,
}

impl Watchdog {
    fn arm(
        abort: Arc<dyn Fn() + Send + Sync>,
        deadline: Instant,
        cancel: Option<CancelFlag>,
    ) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let done_thread = Arc::clone(&done);
        std::thread::spawn(move || {
            loop {
                if done_thread.load(Ordering::SeqCst) {
                    return;
                }
                if Instant::now() >= deadline
                    || cancel.as_ref().is_some_and(CancelFlag::is_cancelled)
                {
                    // 终止传输（stdio：杀进程树使阻塞读以 EOF 解锁）。
                    abort();
                    return;
                }
                std::thread::sleep(WATCHDOG_POLL);
            }
        });
        Self { done }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
    }
}

/// stdio 子进程传输（ADR-054 §2.4—2.6；行为与重构前一致）。
///
/// 持有子进程 + stdin/stdout 管道 + 进程组/看门狗逻辑；stderr 丢弃（ADR-054
/// §2.6，防日志管道填满阻塞服务器；诊断靠退出码与协议错误）。
#[derive(Debug)]
pub struct StdioTransport {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    pid: u32,
}

impl StdioTransport {
    /// 启动服务器子进程（不做 initialize——握手由会话层显式执行）。
    ///
    /// 环境净化（ADR-054 §2.9）：`apply_minimal_env` 先收敛父环境为最小白名单，
    /// 显式 `env` 随后回填（用户为服务器声明的授权通道）；**不再过
    /// `strip_credentials`**——显式配置即用户意图，父环境继承已被 env_clear 断绝。
    ///
    /// # Errors
    ///
    /// 子进程启动失败时返回 [`ErrorCode::IoError`]。
    pub fn spawn(config: &McpServerConfig) -> Result<Self, WhError> {
        let mut command = Command::new(&config.command);
        command.args(&config.args);
        for (key, value) in &config.env {
            command.env(key, value);
        }
        let _ = whcode_runtime::worker::apply_minimal_env(&mut command);
        // 进程组（FR-409 口径）：Unix 自成进程组供按组终止；Windows 空操作。
        whcode_platform::process::configure_child_process_group(&mut command);
        // 窗口抑制（Windows）：GUI 宿主 spawn 服务器进程不闪控制台窗；被配置为
        // GUI 程序的服务器其首窗按 SW_HIDE 初始隐藏。非 Windows 空操作。
        whcode_platform::process::configure_child_window(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // stderr 丢弃（ADR-054 §2.6）：防日志管道填满阻塞服务器；诊断靠退出码。
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|err| {
            WhError::new(ErrorCode::IoError, format!("MCP 服务器启动失败：{err}"))
        })?;
        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map(BufReader::new);
        Ok(Self {
            child,
            stdin,
            stdout,
            pid,
        })
    }
}

impl Transport for StdioTransport {
    fn write_message(
        &mut self,
        line: &str,
        _timeout: Duration,
        _cancel: Option<CancelFlag>,
    ) -> Result<(), WhError> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(WhError::new(
                ErrorCode::IoError,
                "stdin 不可写（会话已关闭）",
            ));
        };
        let result = writeln!(stdin, "{line}").and_then(|()| stdin.flush());
        if let Err(err) = result {
            return Err(WhError::new(
                ErrorCode::IoError,
                format!("写入 MCP 服务器失败：{err}"),
            ));
        }
        Ok(())
    }

    fn read_message(&mut self, cap: usize) -> Result<Option<String>, WhError> {
        let Some(reader) = self.stdout.as_mut() else {
            return Err(WhError::new(
                ErrorCode::IoError,
                "stdout 不可读（会话已关闭）",
            ));
        };
        read_line_bounded(reader, cap)
            .map_err(|err| WhError::new(ErrorCode::IoError, err.to_string()))
    }

    fn abort_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        let pid = self.pid;
        Arc::new(move || {
            let _terminated = whcode_platform::process::terminate_tree(pid);
        })
    }

    fn eof_kind(&mut self, cancel: Option<CancelFlag>) -> EofKind {
        // 杀树与退出状态登记存在竞态：`try_wait` 短暂轮询确认（≤ 500ms），
        // 仍存活才归因为"对端意外关闭"。
        let mut exited = self.child.try_wait().ok().flatten().is_some();
        for _ in 0..50 {
            if exited {
                break;
            }
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        if cancel.is_some_and(|flag| flag.is_cancelled()) {
            EofKind::Cancelled
        } else if exited {
            EofKind::Exited
        } else {
            EofKind::Closed
        }
    }

    fn shutdown(&mut self) {
        // 先关读写端再等/杀：避免杀树后残留管道句柄。
        self.stdout = None;
        self.stdin = None;
        for _ in 0..(SHUTDOWN_GRACE.as_millis() / 10) {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        if self.pid != 0 {
            let _terminated = whcode_platform::process::terminate_tree(self.pid);
        }
        let _waited = self.child.wait();
    }

    fn pid(&self) -> u32 {
        self.pid
    }
}

/// Streamable HTTP 请求-响应传输（ADR-055 §2.2、§2.5—2.6；ZA-019 补 SSE 语义）。
///
/// 每请求一次 POST（JSON-RPC 帧为请求体）。响应可为**单条 JSON**（`Content-Type:
/// application/json`）或**SSE 流**（`Content-Type: text/event-stream`）——后者可携带
/// 多条 `notifications/*` 后跟最终响应，全部提取到 `pending` 队列
/// 供 `read_message` 逐条取出（有界）。`initialize` 响应头 `Mcp-Session-Id` 被捕获并
/// 回带于后续请求；`shutdown` 尽力发 DELETE 结束会话（best-effort，失败忽略）。
///
/// 无进程树（`pid`=0）；无看门狗杀树——超时由 ureq 请求超时承担，取消在请求前
/// 检查（阻塞中的 ureq 不可中断；见 ADR-055 §5 复审触发）。
pub struct HttpTransport {
    url: String,
    session_id: Option<String>,
    /// 上一次 POST 提取的消息队列（`read_message` 逐条弹出；通知为 202 时为空）。
    pending: VecDeque<String>,
    /// 协商后的协议版本（`MCP-Protocol-Version` 头回带；initialize 前为默认版本）。
    protocol_version: String,
    /// OAuth 访问令牌（仅用于 `Authorization: Bearer` 头；绝不进入日志/错误消息）。
    bearer: Option<String>,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpTransport")
            .field("url", &self.url)
            .field("has_session", &self.session_id.is_some())
            .field("pending", &self.pending.len())
            .field("protocol_version", &self.protocol_version)
            .field("has_bearer", &self.bearer.is_some())
            .finish_non_exhaustive()
    }
}

/// DELETE 结束会话的超时（best-effort 清理不得悬挂——服务器无响应时快速放弃）。
const HTTP_DELETE_TIMEOUT: Duration = Duration::from_secs(2);

impl HttpTransport {
    /// 构造（不做握手——握手由会话层显式执行）。
    #[must_use]
    pub fn spawn(url: &str) -> Self {
        Self {
            url: url.to_string(),
            session_id: None,
            pending: VecDeque::new(),
            protocol_version: PROTOCOL_VERSION.to_string(),
            bearer: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 设置协商后的协议版本（`MCP-Protocol-Version` 头；initialize 之后由会话层调用）。
    pub fn set_negotiated_version(&mut self, version: &str) {
        if !version.is_empty() {
            self.protocol_version = version.to_string();
        }
    }

    /// 注入/清除 OAuth 访问令牌（仅用于 `Authorization: Bearer` 头）。
    pub fn set_bearer_token(&mut self, token: Option<String>) {
        self.bearer = token;
    }

    /// POST 一帧；提取响应消息到 `Self::pending`（单条 JSON 或 SSE 多条）。错误按状态码归因。
    fn post(&mut self, line: &str, timeout: Duration) -> Result<(), WhError> {
        self.pending.clear();
        // ureq 3.5 无 per-request 超时：每请求独立 agent（连接池随 agent drop 释放）。
        // MCP HTTP 请求低频，重建代价可忽略；`timeout_global` 覆盖整个操作预算
        // （连接 + 写 + 读响应），即 ADR-055 §2.5 的"ureq 请求超时承担超时"。
        // `http_status_as_error(false)`：4xx/5xx 不短路——由下方按状态码归因
        // （404 会话失效、401 鉴权、405 SSE/GET，其余显式报状态）。
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build()
            .new_agent();
        let mut request = agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", self.protocol_version.as_str());
        if let Some(sid) = &self.session_id {
            request = request.header("Mcp-Session-Id", sid);
        }
        if let Some(token) = &self.bearer {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let response = request.send(line).map_err(|err| {
            let code = match &err {
                ureq::Error::Timeout(_) => ErrorCode::Timeout,
                ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => ErrorCode::IoError,
                _ => ErrorCode::RuntimeUnavailable,
            };
            // ureq 的错误 Display 不回显请求头，Bearer 令牌不会进入该消息。
            WhError::new(code, format!("MCP HTTP 请求失败：{err}"))
        })?;
        let status = response.status().as_u16();
        match status {
            200 => {
                if let Some(sid) = response
                    .headers()
                    .get("Mcp-Session-Id")
                    .and_then(|v| v.to_str().ok())
                {
                    self.session_id = Some(sid.to_string());
                }
                // 响应可为单条 JSON 或 SSE 流：客户端 MUST 两者皆支持
                // （MCP Streamable HTTP，2025-03-26—2025-11-25）。据 Content-Type 分流。
                let is_sse = response
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
                let reader = response.into_body().into_reader();
                let mut buf = Vec::with_capacity(4096.min(MAX_LINE_BYTES));
                reader
                    .take((MAX_LINE_BYTES as u64) + 1)
                    .read_to_end(&mut buf)
                    .map_err(|err| {
                        WhError::new(ErrorCode::IoError, format!("MCP HTTP 读响应失败：{err}"))
                    })?;
                if buf.len() > MAX_LINE_BYTES {
                    return Err(WhError::new(ErrorCode::ParseError, "MCP HTTP 响应体超上限"));
                }
                let body = String::from_utf8(buf).map_err(|err| {
                    WhError::new(
                        ErrorCode::ParseError,
                        format!("MCP HTTP 响应非 UTF-8：{err}"),
                    )
                })?;
                if is_sse {
                    for message in protocol::parse_sse_messages(&body) {
                        self.pending.push_back(message);
                    }
                    if self.pending.is_empty() {
                        return Err(WhError::new(
                            ErrorCode::ParseError,
                            "MCP HTTP SSE 响应不含任何 data 消息",
                        ));
                    }
                } else {
                    self.pending.push_back(body);
                }
                Ok(())
            }
            202 => Ok(()),
            404 => Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "MCP HTTP 会话已失效（需重建会话）",
            )),
            405 => Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "MCP HTTP 服务器拒绝该方法（要求 SSE／GET 等本批次不支持的语义，ADR-055 §5）",
            )),
            401 => Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "MCP HTTP 需鉴权（401：需 OAuth 访问令牌，见 ZA-019 OAuth）",
            )),
            _ => Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                format!("MCP HTTP 状态 {status}"),
            )),
        }
    }
}

impl Transport for HttpTransport {
    fn write_message(
        &mut self,
        line: &str,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<(), WhError> {
        if cancel.is_some_and(|flag| flag.is_cancelled()) {
            return Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "MCP HTTP 请求被取消",
            ));
        }
        self.post(line, timeout)
    }

    fn read_message(&mut self, cap: usize) -> Result<Option<String>, WhError> {
        let Some(body) = self.pending.pop_front() else {
            return Ok(None);
        };
        if body.len() > cap {
            return Err(WhError::new(
                ErrorCode::ParseError,
                format!("MCP HTTP 消息超过 {cap} 字节上限"),
            ));
        }
        Ok(Some(body))
    }

    fn abort_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        let cancel = Arc::clone(&self.cancel);
        Arc::new(move || {
            cancel.store(true, Ordering::SeqCst);
        })
    }

    fn eof_kind(&mut self, cancel: Option<CancelFlag>) -> EofKind {
        if cancel.is_some_and(|flag| flag.is_cancelled()) {
            EofKind::Cancelled
        } else {
            EofKind::Closed
        }
    }

    fn shutdown(&mut self) {
        // best-effort DELETE 结束会话（失败忽略）；独立 agent 带短超时，不悬挂。
        if let Some(sid) = self.session_id.take() {
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(HTTP_DELETE_TIMEOUT))
                .build()
                .new_agent();
            let _deleted = agent
                .delete(&self.url)
                .header("Mcp-Session-Id", &sid)
                .call();
        }
        self.pending.clear();
    }

    fn pid(&self) -> u32 {
        0
    }

    fn set_protocol_version(&mut self, version: &str) {
        self.set_negotiated_version(version);
    }

    fn set_bearer(&mut self, token: Option<String>) {
        self.set_bearer_token(token);
    }
}

/// MCP 服务器会话（per-turn 生命周期；`Drop` 负责全部回收路径）。
///
/// 传输无关：持有 `Box<dyn Transport>`（stdio 或 http），协议层只调用
/// [`Transport`] 原语。`broken` 置位后所有协议调用拒绝（失效即中止）。
pub struct McpSession {
    server_name: String,
    transport: Box<dyn Transport>,
    next_id: u64,
    initialized: bool,
    broken: bool,
    /// 入站通知计数（saturating；不累积消息本体）。
    notifications_seen: u64,
    /// 服务器 `instructions`（已按上限截断；外部内容，注入时须标注来源）。
    instructions: Option<String>,
    /// 服务器是否声明 `capabilities.resources`（P6.2／FR-785）。
    resources: bool,
    /// 协商后的协议版本（initialize 前为客户端默认；initialize 后为服务器回显）。
    negotiated_version: String,
}

impl std::fmt::Debug for McpSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpSession")
            .field("server_name", &self.server_name)
            .field("transport", &"<dyn Transport>")
            .field("next_id", &self.next_id)
            .field("initialized", &self.initialized)
            .field("broken", &self.broken)
            .field("notifications_seen", &self.notifications_seen)
            .field("has_instructions", &self.instructions.is_some())
            .field("resources", &self.resources)
            .field("negotiated_version", &self.negotiated_version)
            .finish_non_exhaustive()
    }
}

impl McpSession {
    /// 启动 stdio 服务器会话（不做 initialize——握手由调用方显式执行）。
    ///
    /// # Errors
    ///
    /// 子进程启动失败时返回 [`ErrorCode::IoError`]。
    pub fn spawn(config: &McpServerConfig) -> Result<Self, WhError> {
        let transport = StdioTransport::spawn(config)?;
        Ok(Self {
            server_name: config.name.clone(),
            transport: Box::new(transport),
            next_id: 0,
            initialized: false,
            broken: false,
            notifications_seen: 0,
            instructions: None,
            resources: false,
            negotiated_version: PROTOCOL_VERSION.to_string(),
        })
    }

    /// 按传输类型连接（ADR-055 §2.2—2.3）：`url` 存在 → HTTP 端点，否则 stdio
    /// 子进程。握手仍由调用方显式执行。
    ///
    /// # Errors
    ///
    /// 子进程启动失败（stdio）时返回 [`ErrorCode::IoError`]。
    pub fn connect(config: &McpServerConfig) -> Result<Self, WhError> {
        let transport: Box<dyn Transport> = match config.url.as_deref() {
            Some(url) => Box::new(HttpTransport::spawn(url)),
            None => Box::new(StdioTransport::spawn(config)?),
        };
        Ok(Self {
            server_name: config.name.clone(),
            transport,
            next_id: 0,
            initialized: false,
            broken: false,
            notifications_seen: 0,
            instructions: None,
            resources: false,
            negotiated_version: PROTOCOL_VERSION.to_string(),
        })
    }

    /// 服务器名（配置声明）。
    #[must_use]
    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    /// 会话是否已失效（IO 失败、协议越界或已 shutdown）。
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// 测试辅助：构造一个已失效的会话（ADR-097 清单过滤的单测需要，
    /// 真实失效只能由传输失败触发，无法在单测中稳定复现）。
    #[cfg(test)]
    pub(crate) fn broken_for_test() -> Self {
        Self {
            server_name: "test-broken".to_string(),
            transport: Box::new(NullTransport),
            next_id: 1,
            initialized: true,
            broken: true,
            notifications_seen: 0,
            instructions: None,
            resources: false,
            negotiated_version: PROTOCOL_VERSION.to_string(),
        }
    }

    /// 测试辅助：构造一个正常会话（对照 broken_for_test）。
    #[cfg(test)]
    pub(crate) fn alive_for_test() -> Self {
        Self {
            server_name: "test-alive".to_string(),
            transport: Box::new(NullTransport),
            next_id: 1,
            initialized: true,
            broken: false,
            notifications_seen: 0,
            instructions: None,
            resources: false,
            negotiated_version: PROTOCOL_VERSION.to_string(),
        }
    }

    /// 入站通知计数（诊断用）。
    #[must_use]
    pub fn notifications_seen(&self) -> u64 {
        self.notifications_seen
    }

    /// 服务器进程 PID（零残留断言与诊断用；HTTP 传输返回 0；会话关闭后无意义）。
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.transport.pid()
    }

    /// initialize 握手：请求 → 版本协商（未知版本中止）→ `notifications/initialized`。
    ///
    /// # Errors
    ///
    /// 请求失败、结果非法或服务器版本不在受支持集合时返回 [`WhError`]。
    pub fn initialize(
        &mut self,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<InitializeResult, WhError> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION") },
        });
        let result = self.request("initialize", &params, timeout, cancel.clone())?;
        let info = protocol::parse_initialize_result(&result).map_err(|err| self.poison(err))?;
        // instructions 与 resources 能力在此固化：投影与注入都以会话自持的事实为准，
        // 不二次解析原始 JSON（P6.2／FR-785）。
        self.instructions = info.instructions.clone();
        self.resources = info.resources;
        // 版本协商结果固化：HTTP 传输后续每个 POST 的 `MCP-Protocol-Version` 头回带该版本
        // （MCP Streamable HTTP，2025-06-18+）。
        self.negotiated_version = info.protocol_version.clone();
        self.transport.set_protocol_version(&info.protocol_version);
        let notification = protocol::encode_notification("notifications/initialized", &json!({}));
        self.write(&notification, timeout, cancel)?;
        self.initialized = true;
        Ok(info)
    }

    /// 服务器 `instructions`（已截断；`None`＝服务器未提供）。
    #[must_use]
    pub fn instructions(&self) -> Option<&str> {
        self.instructions.as_deref()
    }

    /// 服务器是否声明 `capabilities.resources`。
    #[must_use]
    pub fn supports_resources(&self) -> bool {
        self.resources
    }

    /// 协商后的协议版本（initialize 前为客户端默认；initialize 后为服务器回显）。
    #[must_use]
    pub fn negotiated_version(&self) -> &str {
        &self.negotiated_version
    }

    /// 注入 OAuth 访问令牌（`Authorization: Bearer`；仅 HTTP 传输生效）。
    /// 令牌只存活于传输层，不进入日志/事件/错误消息。
    pub fn set_bearer(&mut self, token: Option<String>) {
        self.transport.set_bearer(token);
    }

    /// `resources/list`（跟随 cursor 分页，累计 [`protocol::MAX_RESOURCES_PER_SERVER`]
    /// 条上限与 [`protocol::MAX_RESOURCE_PAGES`] 页上限；超限显式标记截断）。
    ///
    /// # Errors
    ///
    /// 未 initialize、请求失败或结果非法时返回 [`WhError`]。
    pub fn list_resources(
        &mut self,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<protocol::McpResourceList, WhError> {
        self.require_initialized()?;
        let mut resources: Vec<protocol::McpResource> = Vec::new();
        let mut truncated = false;
        let mut cursor: Option<String> = None;
        for _ in 0..protocol::MAX_RESOURCE_PAGES {
            let mut params = serde_json::Map::new();
            if let Some(current) = &cursor {
                params.insert("cursor".to_string(), Value::from(current.clone()));
            }
            let result = self.request(
                "resources/list",
                &Value::Object(params),
                timeout,
                cancel.clone(),
            )?;
            let listing =
                protocol::parse_resources_list(&result).map_err(|err| self.poison(err))?;
            truncated |= listing.truncated;
            for resource in listing.resources {
                if resources.len() >= protocol::MAX_RESOURCES_PER_SERVER {
                    truncated = true;
                    break;
                }
                resources.push(resource);
            }
            cursor = listing.next_cursor.clone();
            if cursor.is_none() || resources.len() >= protocol::MAX_RESOURCES_PER_SERVER {
                break;
            }
        }
        if cursor.is_some() {
            truncated = true;
        }
        Ok(protocol::McpResourceList {
            resources,
            truncated,
            next_cursor: None,
        })
    }

    /// `resources/read`（文本有界、blob 只计数；不伪造文本内容）。
    ///
    /// # Errors
    ///
    /// 未 initialize、URI 为空/超长、请求失败或结果非法时返回 [`WhError`]。
    pub fn read_resource(
        &mut self,
        uri: &str,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<protocol::McpResourceContent, WhError> {
        self.require_initialized()?;
        let uri = uri.trim();
        if uri.is_empty() || uri.chars().count() > protocol::MAX_RESOURCE_URI_CHARS {
            return Err(WhError::invalid_state(format!(
                "resource URI 长度非法（1..={} 字符）",
                protocol::MAX_RESOURCE_URI_CHARS
            )));
        }
        let result = self.request("resources/read", &json!({"uri": uri}), timeout, cancel)?;
        protocol::parse_resource_read(&result).map_err(|err| self.poison(err))
    }

    /// tools/list（跟随 cursor 分页，累计 [`MAX_TOOLS_PER_SERVER`] 条上限；
    /// 超限 `truncated=true` 显式标记）。
    ///
    /// # Errors
    ///
    /// 未 initialize、请求失败或结果非法时返回 [`WhError`]。
    pub fn list_tools(
        &mut self,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<McpToolSet, WhError> {
        self.require_initialized()?;
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_TOOL_LIST_PAGES {
                // 恶意服务器可用空页 + 新游标无限拖延：达到页数上限即显式收口。
                return Ok(McpToolSet {
                    tools,
                    truncated: true,
                });
            }
            let mut params = serde_json::Map::new();
            if let Some(current) = &cursor {
                params.insert("cursor".to_string(), Value::from(current.clone()));
            }
            let result = self.request(
                "tools/list",
                &Value::Object(params),
                timeout,
                cancel.clone(),
            )?;
            let listing = protocol::parse_tools_list(&result).map_err(|err| self.poison(err))?;
            let remaining = MAX_TOOLS_PER_SERVER - tools.len();
            if listing.tools.len() > remaining {
                tools.extend_from_slice(&listing.tools[..remaining]);
                return Ok(McpToolSet {
                    tools,
                    truncated: true,
                });
            }
            tools.extend(listing.tools);
            match listing.next_cursor {
                Some(next) => cursor = Some(next),
                None => {
                    return Ok(McpToolSet {
                        tools,
                        truncated: false,
                    });
                }
            }
        }
    }

    /// tools/call：单次工具调用（超时看门狗 + 取消感知；输出按 max_output 截断）。
    ///
    /// # Errors
    ///
    /// 未 initialize、会话失效、请求失败或超时/取消时返回 [`WhError`]；
    /// 服务器声明 `isError` 的执行失败**不是** `Err`——以
    /// [`ToolCallResult::is_error`] 区分（回填语义由调用方决定）。
    pub fn call_tool(
        &mut self,
        tool: &str,
        arguments: &Value,
        timeout: Duration,
        cancel: Option<CancelFlag>,
        max_output_bytes: usize,
    ) -> Result<ToolCallResult, WhError> {
        self.require_initialized()?;
        let params = json!({ "name": tool, "arguments": arguments });
        let result = self.request("tools/call", &params, timeout, cancel)?;
        let mut call = protocol::parse_tools_call(&result).map_err(|err| self.poison(err))?;
        if call.text.len() > max_output_bytes {
            let mut end = max_output_bytes;
            while end > 0 && !call.text.is_char_boundary(end) {
                end -= 1;
            }
            call.text.truncate(end);
            call.truncated = true;
        }
        Ok(call)
    }

    /// 会话级请求：写请求帧 → 逐帧读入站消息直到配对响应（外来消息计数丢弃）。
    ///
    /// # Errors
    ///
    /// 会话失效、写失败、读失败、超时、取消、帧越界、外来消息越限或服务器返回
    /// JSON-RPC 错误时返回 [`WhError`]。
    fn request(
        &mut self,
        method: &str,
        params: &Value,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<Value, WhError> {
        if self.broken {
            return Err(WhError::new(
                ErrorCode::InvalidState,
                format!("MCP 服务器 {} 会话已失效", self.server_name),
            ));
        }
        let id = self.next_id;
        self.next_id += 1;
        // 看门狗在写之前武装：大参数写阻塞与读阻塞同受超时/取消保护。
        let deadline = Instant::now() + timeout;
        let abort = self.transport.abort_handle();
        let _watchdog = Watchdog::arm(abort, deadline, cancel.clone());
        self.write(
            &protocol::encode_request(id, method, params),
            timeout,
            cancel.clone(),
        )?;

        self.await_response(id, timeout, cancel)
    }

    /// 逐帧读入站消息直到配对响应（读/写/计数均经 [`Transport`] 原语）。
    fn await_response(
        &mut self,
        id: u64,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<Value, WhError> {
        let mut foreign = 0u32;
        loop {
            let line = match self.transport.read_message(MAX_LINE_BYTES) {
                Ok(Some(line)) => line,
                Ok(None) => {
                    let kind = self.transport.eof_kind(cancel);
                    let err = match kind {
                        EofKind::Cancelled => WhError::new(
                            ErrorCode::RuntimeUnavailable,
                            format!("MCP 服务器 {} 因取消请求被终止", self.server_name),
                        ),
                        EofKind::Exited => WhError::new(
                            ErrorCode::Timeout,
                            format!(
                                "MCP 服务器 {} 在 {}ms 内未响应，已被终止",
                                self.server_name,
                                timeout.as_millis()
                            ),
                        ),
                        EofKind::Closed => WhError::new(
                            ErrorCode::IoError,
                            format!("MCP 服务器 {} 的传输提前关闭", self.server_name),
                        ),
                    };
                    return Err(self.poison(err));
                }
                Err(err) => return Err(self.poison(err)),
            };
            let incoming = protocol::parse_line(&line).map_err(|err| self.poison(err))?;
            match incoming {
                Incoming::Response { id: other, .. } if other != id => foreign += 1,
                Incoming::Response { result, error, .. } => {
                    return match (result, error) {
                        (Some(result), _) => Ok(result),
                        (None, Some(err)) => Err(WhError::new(
                            ErrorCode::RuntimeUnavailable,
                            format!(
                                "MCP 服务器 {} 返回错误 {}：{}",
                                self.server_name, err.code, err.message
                            ),
                        )),
                        (None, None) => Err(self.poison(WhError::new(
                            ErrorCode::ParseError,
                            "响应缺 result 与 error",
                        ))),
                    };
                }
                Incoming::Notification { .. } => {
                    self.notifications_seen = self.notifications_seen.saturating_add(1);
                }
                Incoming::ServerRequest { id: other, .. } => {
                    // 未声明任何服务器→客户端能力：统一拒绝（规范上不应出现）。
                    let rejection = protocol::encode_error_response(
                        other,
                        METHOD_NOT_FOUND,
                        "whcode-mcp 未声明该方法能力",
                    );
                    self.write(&rejection, timeout, cancel.clone())?;
                    foreign += 1;
                }
            }
            if foreign > MAX_FOREIGN_MESSAGES {
                return Err(self.poison(WhError::new(
                    ErrorCode::InvalidState,
                    format!(
                        "MCP 服务器 {} 外来消息超限（{MAX_FOREIGN_MESSAGES}）",
                        self.server_name
                    ),
                )));
            }
        }
    }

    /// 失败路径统一：会话失效并返回原错误。
    fn poison(&mut self, err: WhError) -> WhError {
        self.broken = true;
        err
    }

    fn require_initialized(&self) -> Result<(), WhError> {
        if self.broken {
            return Err(WhError::new(
                ErrorCode::InvalidState,
                format!("MCP 服务器 {} 会话已失效", self.server_name),
            ));
        }
        if !self.initialized {
            return Err(WhError::new(
                ErrorCode::InvalidState,
                format!("MCP 服务器 {} 未完成 initialize 握手", self.server_name),
            ));
        }
        Ok(())
    }

    /// 写一帧；失败即 poison（传输不可恢复）。`timeout`/`cancel` 传给传输
    /// （http 请求超时与取消检查；stdio 忽略）。
    fn write(
        &mut self,
        line: &str,
        timeout: Duration,
        cancel: Option<CancelFlag>,
    ) -> Result<(), WhError> {
        self.transport
            .write_message(line, timeout, cancel)
            .map_err(|err| self.poison(err))
    }

    /// 关闭会话（幂等）：置失效并交由传输层回收（stdio：宽限→杀树→reap）。
    pub fn shutdown(&mut self) {
        self.broken = true;
        self.transport.shutdown();
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 有界行读取：`fill_buf`/`consume` 分块扫描，超上限立即拒绝（不做无界累积）。
///
/// 返回 `Ok(None)` 表示流已结束且无残留字节（EOF）。行内容必须是 UTF-8
/// （规范要求 JSON-RPC MUST UTF-8）。
fn read_line_bounded<R: BufRead>(reader: &mut R, cap: usize) -> std::io::Result<Option<String>> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024.min(cap));
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "消息行未以换行结束即遇 EOF",
            ));
        }
        match available.iter().position(|&b| b == b'\n') {
            Some(pos) => {
                buf.extend_from_slice(&available[..pos]);
                reader.consume(pos + 1);
                if buf.len() > cap {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("消息行超过 {cap} 字节上限"),
                    ));
                }
                return String::from_utf8(buf)
                    .map(Some)
                    .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err));
            }
            None => {
                let len = available.len();
                buf.extend_from_slice(available);
                reader.consume(len);
                if buf.len() > cap {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("消息行超过 {cap} 字节上限"),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_line_bounded_enforces_cap_and_utf8() {
        let mut data: &[u8] = b"hello\n";
        let line = read_line_bounded(&mut data, 16)
            .expect("正常行")
            .expect("非 EOF");
        assert_eq!(line, "hello");

        let mut data: &[u8] = b"abcdef\n";
        let err = read_line_bounded(&mut data, 3).expect_err("超上限拒绝");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        let mut data: &[u8] = b"";
        assert!(read_line_bounded(&mut data, 16).expect("EOF").is_none());

        let mut data: &[u8] = b"abc";
        let err = read_line_bounded(&mut data, 16).expect_err("无换行 EOF");
        assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);

        // 多字节 UTF-8 行不因分块边界被截断（分块经 fill_buf 天然安全）。
        let mut data: &[u8] = "中文行\n".as_bytes();
        let line = read_line_bounded(&mut data, 64)
            .expect("中文行")
            .expect("非 EOF");
        assert_eq!(line, "中文行");
    }

    #[test]
    fn cancel_flag_defaults_to_not_cancelled() {
        let flag = CancelFlag::default();
        assert!(!flag.is_cancelled());
        let shared = Arc::new(AtomicBool::new(true));
        assert!(CancelFlag::from_shared(shared).is_cancelled());
    }

    // ── Streamable HTTP 集成测试（真实回环 socket，不 mock 协议层；ZA-019） ──────────

    /// 极简回环 HTTP/1.1 服务器：每个连接读完整请求（头＋体），由 `responder`
    /// 依据原始请求文本决定 `(状态码, Content-Type, 响应体)`。用于验证真实 ureq
    /// 客户端对单条 JSON 与 SSE 两类响应的处理，以及请求头回带。
    struct LoopbackServer {
        url: String,
        stop: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for LoopbackServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                {
                    let _value = handle.join();
                }
            }
        }
    }

    fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    fn spawn_loopback<F>(responder: F) -> LoopbackServer
    where
        F: Fn(&str) -> (u16, &'static str, String) + Send + Sync + 'static,
    {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定回环");
        listener.set_nonblocking(true).expect("非阻塞 accept");
        let port = listener.local_addr().expect("本地地址").port();
        let url = format!("http://127.0.0.1:{port}/mcp");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let responder = Arc::new(responder);
        let handle = std::thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        {
                            let _value = stream.set_nonblocking(false);
                        }
                        {
                            let _value = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        }
                        let raw = read_http_request(&mut stream);
                        let (status, content_type, payload) = responder(&raw);
                        let reason = match status {
                            200 => "OK",
                            202 => "Accepted",
                            404 => "Not Found",
                            _ => "OK",
                        };
                        let response = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                            payload.len()
                        );
                        {
                            let _value = stream.write_all(response.as_bytes());
                        }
                        {
                            let _value = stream.flush();
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        LoopbackServer {
            url,
            stop,
            handle: Some(handle),
        }
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    if let Some(pos) = find_subsequence(&data, b"\r\n\r\n") {
                        let header_end = pos + 4;
                        let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
                        let length = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                if name.eq_ignore_ascii_case("content-length") {
                                    value.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        if data.len() >= header_end + length {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&data).to_string()
    }

    /// SSE 响应端到端：服务器返回两条 `data:` 事件（通知＋最终响应），传输层
    /// `read_message` 必须逐条取出，且最终响应可被 `parse_line` 解析为 Response。
    #[test]
    fn http_transport_reads_sse_stream() {
        let server = spawn_loopback(|raw| {
            if raw.contains("\"method\":\"tools/list\"") {
                let body = concat!(
                    "event: message\r\n",
                    "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\",\"params\":{}}\r\n\r\n",
                    "event: message\r\n",
                    "data: {\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"tools\":[]}}\r\n\r\n",
                );
                (200, "text/event-stream", body.to_string())
            } else {
                (202, "text/plain", String::new())
            }
        });
        let mut transport = HttpTransport::spawn(&server.url);
        let request = protocol::encode_request(0, "tools/list", &json!({}));
        transport
            .write_message(&request, Duration::from_secs(5), None)
            .expect("POST 成功");
        let first = transport
            .read_message(MAX_LINE_BYTES)
            .expect("读第一条")
            .expect("非 EOF");
        assert!(
            first.contains("notifications/message"),
            "先读到通知：{first}"
        );
        let second = transport
            .read_message(MAX_LINE_BYTES)
            .expect("读第二条")
            .expect("非 EOF");
        match protocol::parse_line(&second).expect("最终响应可解析") {
            protocol::Incoming::Response { id, result, .. } => {
                assert_eq!(id, 0);
                assert!(result.is_some());
            }
            other => panic!("应为 Response，实得 {other:?}"),
        }
        assert!(
            transport
                .read_message(MAX_LINE_BYTES)
                .expect("队列空")
                .is_none(),
            "队列取尽后为 EOF"
        );
    }

    /// 请求头回带：`MCP-Protocol-Version` 使用协商后的版本；设置了 Bearer 时
    /// `Authorization` 头出现（此处只断言存在，不落令牌值）。
    #[test]
    fn http_transport_sends_version_and_bearer_headers() {
        let server = spawn_loopback(|raw| {
            let version = raw
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("mcp-protocol-version") {
                        Some(value.trim().to_string())
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            let has_auth = raw.lines().any(|line| {
                line.split_once(':')
                    .is_some_and(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            });
            let body = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 0,
                "result": {"echoVersion": version, "hasAuth": has_auth},
            })
            .to_string();
            (200, "application/json", body)
        });
        let mut transport = HttpTransport::spawn(&server.url);
        transport.set_negotiated_version("2024-11-05");
        transport.set_bearer_token(Some("test-token-value".to_string()));
        let request = protocol::encode_request(0, "tools/list", &json!({}));
        transport
            .write_message(&request, Duration::from_secs(5), None)
            .expect("POST 成功");
        let line = transport
            .read_message(MAX_LINE_BYTES)
            .expect("读取")
            .expect("非 EOF");
        let value: Value = serde_json::from_str(&line).expect("JSON 响应");
        assert_eq!(
            value["result"]["echoVersion"], "2024-11-05",
            "MCP-Protocol-Version 应回带协商版本"
        );
        assert_eq!(
            value["result"]["hasAuth"], true,
            "设置令牌后应带 Authorization 头"
        );
    }
}
