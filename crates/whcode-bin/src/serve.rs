//! `whcode serve --web`：Web 服务进程入口（T090—T095 的装配根接线）。
//!
//! 契约（`contracts/cui-cli.md` §1）：`serve --web [--bind 127.0.0.1:PORT]`。
//!
//! 本模块只做**装配**：打开/初始化工作区库 → 绑定监听（V-110 门禁在
//! `whcode-web::bind`：默认仅回环，对外监听被拒）→ **单线程非阻塞多路复用**服务
//! 循环——DuckDB `Connection` 为 `Send` 非 `Sync`（ADR-002 的证据），请求处理不并发
//! 共享连接；请求体与 WS 帧有界（`MAX_MESSAGE_BYTES`）。
//!
//! WebSocket（Check 199/209、FR-603）：RFC 6455 握手成功后**保持连接**并注册为
//! 工作区事件订阅者——事件经 `whcode_web::broadcast` 增量轮询后广播下发。游标起点
//! 为启动时工作区最大 `seq`，历史事件经 `/api/events` 补拉（FR-202/605）；v1 不再
//! 立即关闭（原 M6 的“握手 + 关闭帧 1000”契约被事件推送取代）。订阅者上限
//! `broadcast::MAX_WS_CLIENTS`，超出在握手后回 `1013 Try Again Later` 并断开。
//!
//! ## 并发设计档案（ADR-015 口径；单线程多路复用）
//! - **结构**：listener 与全部客户端 socket 非阻塞；唯一循环线程每 tick：accept →
//!   请求/帧读泵 → 出站写泵 → 事件轮询（`Instant` 节流 [`EVENT_POLL_INTERVAL`]）→
//!   广播并逐帧刷新出站队列；整 tick 无进展时停靠 [`IDLE_PARK`]——空闲 CPU 近零。
//!   生产路径零新增线程（NFR-211）；测试内 spawn 的服务器/读帧线程属测试基建。
//! - **正**：无锁——`Connection` 单线程顺序使用即是当前和解（ADR-002）；无 async
//!   运行时与线程池的内存/调度开销；每 tick 最坏工作量有界：连接 ≤ [`MAX_CLIENTS`]、
//!   订阅者 ≤ `MAX_WS_CLIENTS`、单批帧 ≤ `broadcast::POLL_BATCH_FRAMES`（= 出站队列
//!   容量 64：一批帧即使全部入队也不溢出，溢出即真慢）、每客户端出站 ≤ 64 帧、
//!   入站帧缓冲 ≤ `MAX_MESSAGE_BYTES + 14`。
//! - **负（承担者：广播尾延迟与单核 CPU）**：广播延迟下界 = 轮询周期 200 ms；
//!   一次广播成本 O(订阅者数 × 帧数)；吞吐上限 = 64 帧/批 × 5 批/秒 = 320 事件/秒。
//!   慢客户端策略是“断开慢者，不停别人”：出站队列满即断开该连接（Check 199），
//!   超限入站帧只断发送者（Check 209）。
//! - **失效条件**：事件产生速率持续超过 320 事件/秒（尾延迟线性增长），或订阅者
//!   接近 32 且帧增大时单核成为瓶颈；此时本设计不再适配。
//! - **回退路径**：`broadcast::BroadcastState` 为纯逻辑（web 层），另立 ADR 评估
//!   线程池/async 后，可在不动协议字节变换（`whcode-web::ws`）与安全判定
//!   （`whcode-web::security`）的前提下替换并发模型。
//!
//! 认证/Origin 语义见 `whcode-web::security` 与 ADR-022：回环模式认证关闭、缺失
//! `Origin` 放行（同源 GET 与本机 CLI 客户端）；`serve` 无 token 参数——对外监听
//! 由 bind 层直接拒绝（FR-606），token 配置属未来任务。
//!
//! ## 并发设计档案二（ADR-058：turn 工作线程＋WS 逐块转发）
//! - **结构**：工作区连接升级 `Arc<Mutex<Connection>>`（单连接＝唯一写路径不变，
//!   Check 98）；`POST /api/llm/run`（LLM 已接线）spawn `turn-worker` 线程——增量经
//!   `sync_channel(64)` 有界背压回传、完成经 mpsc 保证送达；发起客户端转入
//!   [`state::Phase::TurnPending`]，循环每 tick 排水 ≤[`routes::TURN_DELTA_DRAIN_PER_TICK`] 帧
//!   （＝出站队列容量）广播给订阅者并收敛完成响应；`JoinHandle` 在收敛时 join。
//! - **正**：FR-742 WS 逐块达成（tick 粒度）；`llm.run` 同步契约零变化（HTTP 响应
//!   仍在 turn 完成后返回）；静态资产在 turn 期间照常服务。
//! - **负（承担者）**：turn 期间连接锁被工作线程持有——事件轮询跳过（结束后补齐）、
//!   触库请求显式 503 busy（可重试，不阻塞循环）；并发上限 [`routes::MAX_ACTIVE_TURNS`]＝2
//!   （超限显式拒绝）；毒锁 fail-fast 关停服务（一致性优先）。
//! - **失效条件**：delta 帧速率超排水能力（64 帧/tick × tick 频率）——出站队列涨满
//!   按慢客户端策略断开；或单核 CPU 成为泵瓶颈（同档案一失效条件）。
//! - **回退**：git revert 本批次（无 schema/配置变化）；回退验证三指标见
//!   `docs/adr/ADR-058-turn-stream-ws-relay.md` §2.5。

use std::fs;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use duckdb::Connection;
use rustls::{ServerConfig, ServerConnection};
use whcode_app::cert::{self, CertPaths, ensure_initialized, load_settings, read_server_material};
use whcode_app::{Actor, DefaultPolicy, Policy, actor_with_all_capabilities};
use whcode_domain::sync::MutexExt as _;
use whcode_domain::{ErrorCode, InboundMode, WhError};
use whcode_web::api::{self, HttpResponse, Method};
use whcode_web::assets;
use whcode_web::bind::{BindConfig, bind};
use whcode_web::broadcast::{self, BroadcastState, ClientId, ProjectionResyncRequest, PushResult};
use whcode_web::security;
use whcode_web::ws;

use crate::cert_probe::LlmCertProbe;
use crate::config::Config;
use crate::llm_provider::ServeLlm;
use crate::load_config;
use crate::tls::{self, ConnIo};
use crate::workspace;

// 006 SA-002：原 `serve.rs` 按面拆为 `serve/*.rs`，根文件只保留入口装配与常量。

/// 空闲停靠时长：整 tick 无任何 I/O 进展时休眠，避免忙转（空闲 CPU 近零）。
const IDLE_PARK: Duration = Duration::from_millis(25);
/// 事件轮询周期（`Instant` 节流）：广播延迟下界，与订阅者上限构成显式取舍
/// （见模块文档并发设计档案）。
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(200);
/// 自动化到期认领节流（`Instant` 周期，ADR-119）：远大于事件轮询，按时间槽低频触发，
/// 无到期任务即不触库（空闲不常驻轮询）。
const AUTOMATION_TICK_INTERVAL: Duration = Duration::from_secs(60);
/// HTTP 请求读取空闲上限（沿用原 `set_read_timeout(5 s)` 语义：超时回 400）。
const REQUEST_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
/// TLS 握手总时限（不是空闲时限）：慢握手不得无限占用连接槽（NFR-215）。
const TLS_HANDSHAKE_DEADLINE: Duration = Duration::from_secs(15);
/// 请求读取总时限（自连接建立起算，含握手）：慢请求不得无限占用连接槽（NFR-215）。
const REQUEST_READ_DEADLINE: Duration = Duration::from_secs(120);
/// 单个来源地址的并发连接上限：一个来源不得占满全部 [`MAX_CLIENTS`] 槽位。
const MAX_CLIENTS_PER_PEER: usize = 32;
/// 响应/关闭帧写停滞上限：对端不读超过该时长即断开（写泵有界，NFR-215）。
const WRITE_STALL_TIMEOUT: Duration = Duration::from_secs(5);
/// 并发连接上限（HTTP 读取 + 写响应 + WS 订阅者总和；资源有界，NFR-215）。
const MAX_CLIENTS: usize = 96;
/// 请求头缓冲上限（与原 read_request 一致：16 KiB 头 + 1 MiB 体）。
const REQUEST_HEADER_CAP: usize = 16 * 1024;
/// WS 帧头最大字节数（2 固定 + 8 为 64 位长度 + 4 掩码）。
const WS_HEADER_MAX: usize = 14;
/// 订阅者入站帧缓冲上限：单帧最大载荷 + 最大帧头（超限断开，Check 209）。
const WS_INPUT_CAP: usize = security::MAX_MESSAGE_BYTES + WS_HEADER_MAX;
/// 控制帧（ping/close）载荷上限（RFC 6455 §5.5）。
const CONTROL_PAYLOAD_MAX: usize = 125;

const CLOSE_NORMAL: u16 = 1000;
const CLOSE_PROTOCOL_ERROR: u16 = 1002;
const CLOSE_MESSAGE_TOO_BIG: u16 = 1009;
const CLOSE_TRY_AGAIN_LATER: u16 = 1013;

/// `serve` 命令参数。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ServeCli {
    /// `--web`：启动 Web 服务。
    pub(crate) web: bool,
    /// `--ssh`：SSH 服务（M7 延后，未实现）。
    pub(crate) ssh: bool,
    /// `--bind host:port`（默认 `whcode_web::bind::DEFAULT_BIND`；仅回环或 RFC1918）。
    pub(crate) bind: Option<String>,
    /// `--token-file PATH`：认证 token 文件（局域网监听必填；token 只从文件读取）。
    pub(crate) token_file: Option<PathBuf>,
    /// `--tls <builtin|external|off>`：入站 TLS 档位按次覆盖工作区设置
    /// （ADR-040 决策 3；仅 `--web` 适用，不写回 `settings.json`）。
    pub(crate) tls: Option<String>,
}

impl ServeCli {
    /// 解析 `serve` 参数；未知参数报错（错误可操作：列出可用参数）。
    ///
    /// # Errors
    ///
    /// 未知参数、缺值、`--web` 与 `--ssh` 同时给出或缺一时返回 [`WhError`]。
    pub(crate) fn parse(args: &[String]) -> Result<Self, WhError> {
        let mut cli = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--web" => cli.web = true,
                "--ssh" => cli.ssh = true,
                "--bind" => cli.bind = Some(next_value(&mut iter, "--bind")?),
                "--token-file" => {
                    cli.token_file = Some(PathBuf::from(next_value(&mut iter, "--token-file")?));
                }
                "--tls" => {
                    cli.tls = Some(next_value(&mut iter, "--tls")?);
                }
                "--workspace" => {
                    // 值由 `workspace::resolve_workspace` 统一读取；此处仅校验缺值。
                    next_value(&mut iter, "--workspace")?;
                }
                // `--config PATH` 由 `load_config` 统一处理；此处跳过其值。
                "--config" => {
                    next_value(&mut iter, "--config")?;
                }
                other => {
                    return Err(WhError::parse_error(format!(
                        "未知参数 {other:?}：可用 --web / --ssh / --bind host:port / \
                         --token-file PATH / --tls <builtin|external|off> / --workspace DIR / \
                         --config PATH"
                    )));
                }
            }
        }
        if cli.web && cli.ssh {
            return Err(WhError::invalid_state("--web 与 --ssh 只能选其一"));
        }
        if !cli.web && !cli.ssh {
            return Err(WhError::parse_error(
                "serve 缺少模式参数：可用 --web / --ssh",
            ));
        }
        // SSH 认证是公钥，不经过 HTTP/TLS 链路：`--tls` 在 SSH 下没有语义，明确拒绝
        // 而不是静默忽略（ADR-030；ADR-040 决策 3 只针对入站 Web）。
        if cli.ssh && cli.tls.is_some() {
            return Err(WhError::parse_error(
                "--tls 仅适用于 --web：SSH 认证由公钥完成，不经过入站 HTTP/TLS 链路",
            ));
        }
        Ok(cli)
    }
}

fn next_value<'a>(
    iter: &mut impl Iterator<Item = &'a String>,
    flag: &str,
) -> Result<String, WhError> {
    iter.next()
        .cloned()
        .ok_or_else(|| WhError::parse_error(format!("{flag} 缺少值")))
}

/// `serve` 命令入口。
pub(crate) fn serve_command(args: &[String]) -> ExitCode {
    let cli = match ServeCli::parse(args) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("serve 参数错误：{err}");
            return ExitCode::FAILURE;
        }
    };
    let config = match load_config(args) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("配置加载失败：{err}");
            return ExitCode::FAILURE;
        }
    };
    let workspace = match workspace::resolve_workspace(args, &config) {
        Ok(workspace) => workspace,
        Err(err) => {
            eprintln!("工作区解析失败：{err}");
            return ExitCode::FAILURE;
        }
    };
    if cli.ssh {
        return match ssh::serve_ssh(&workspace, &config, cli.bind.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("SSH 服务失败：{err}");
                ExitCode::FAILURE
            }
        };
    }
    match web::serve_web(
        &workspace,
        &config,
        cli.bind.as_deref(),
        cli.token_file.as_deref(),
        cli.tls.as_deref(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Web 服务失败：{err}");
            ExitCode::FAILURE
        }
    }
}

mod automation;
mod event_loop;
mod inbound_tls;
mod panels;
mod pump;
mod routes;
mod serve_security;
mod ssh;
mod state;
mod web;
mod ws_frames;

pub(crate) use automation::{ensure_subagent_session, subagent_session_id};
pub(crate) use panels::serve_now_ms;

#[cfg(test)]
mod tests;
