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
//!   [`Phase::TurnPending`]，循环每 tick 排水 ≤[`TURN_DELTA_DRAIN_PER_TICK`] 帧
//!   （＝出站队列容量）广播给订阅者并收敛完成响应；`JoinHandle` 在收敛时 join。
//! - **正**：FR-742 WS 逐块达成（tick 粒度）；`llm.run` 同步契约零变化（HTTP 响应
//!   仍在 turn 完成后返回）；静态资产在 turn 期间照常服务。
//! - **负（承担者）**：turn 期间连接锁被工作线程持有——事件轮询跳过（结束后补齐）、
//!   触库请求显式 503 busy（可重试，不阻塞循环）；并发上限 [`MAX_ACTIVE_TURNS`]＝2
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
pub struct ServeCli {
    /// `--web`：启动 Web 服务。
    pub web: bool,
    /// `--ssh`：SSH 服务（M7 延后，未实现）。
    pub ssh: bool,
    /// `--bind host:port`（默认 `whcode_web::bind::DEFAULT_BIND`；仅回环或 RFC1918）。
    pub bind: Option<String>,
    /// `--token-file PATH`：认证 token 文件（局域网监听必填；token 只从文件读取）。
    pub token_file: Option<PathBuf>,
    /// `--tls <builtin|external|off>`：入站 TLS 档位按次覆盖工作区设置
    /// （ADR-040 决策 3；仅 `--web` 适用，不写回 `settings.json`）。
    pub tls: Option<String>,
}

impl ServeCli {
    /// 解析 `serve` 参数；未知参数报错（错误可操作：列出可用参数）。
    ///
    /// # Errors
    ///
    /// 未知参数、缺值、`--web` 与 `--ssh` 同时给出或缺一时返回 [`WhError`]。
    pub fn parse(args: &[String]) -> Result<Self, WhError> {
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
                    let _ = next_value(&mut iter, "--workspace")?;
                }
                // `--config PATH` 由 `load_config` 统一处理；此处跳过其值。
                "--config" => {
                    let _ = next_value(&mut iter, "--config")?;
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
pub fn serve_command(args: &[String]) -> ExitCode {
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
        return match serve_ssh(&workspace, &config, cli.bind.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("SSH 服务失败：{err}");
                ExitCode::FAILURE
            }
        };
    }
    match serve_web(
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

/// `serve --ssh` 装配（T096—T098、ADR-030）：工作区库 → SSH 状态目录（主机密钥/
/// 授权清单）→ 单写者执行器 → russh 监听。默认仅回环（`127.0.0.1:0`，OS 分配端口，
/// 启动时打印实际地址）；`--bind` 显式指定。`--token-file` 不适用于 SSH（认证是公钥）。
fn serve_ssh(workspace: &Path, config: &Config, bind_addr: Option<&str>) -> Result<(), WhError> {
    let bind = bind_addr.unwrap_or(whcode_ssh::server::DEFAULT_BIND_ADDR);
    validate_ssh_bind(bind)?;
    let connection = workspace::open_workspace_db(workspace, config)?;
    let params = whcode_ssh::server::SshServeParams {
        workspace_dir: workspace.to_path_buf(),
        connection,
        bind: bind.to_string(),
        // M7 默认装配：只读能力 + 无 Shell（FR-608 安全默认；显式授权属配置面，见 ADR-030）。
        config: whcode_ssh::server::SshServerConfig::default(),
    };
    whcode_ssh::server::serve_ssh_blocking(params)
}

/// SSH 监听地址边界（与 Web 同口径，ADR-023）：仅回环或 RFC1918 私网；公网/通配拒绝。
///
/// SSH 始终是公钥认证，故局域网监听无需额外的认证开关。
fn validate_ssh_bind(bind: &str) -> Result<(), WhError> {
    if whcode_web::bind::is_loopback(bind) || whcode_web::bind::is_lan(bind) {
        return Ok(());
    }
    Err(WhError::new(
        ErrorCode::InvalidState,
        format!("SSH 绑定 {bind} 不在局域网范围（仅回环或 RFC1918 私网，ADR-023）：拒绝启动"),
    ))
}

/// 服务安全配置（认证/Origin 允许集，ADR-023）。
struct ServeSecurity {
    auth_enabled: bool,
    token: Option<String>,
    /// Origin 允许集：`serve_web` 一律按协议注入（TLS → `https`，明文 → `http`）；
    /// 为空时 `security::check_origin` 回落到明文回环默认（ADR-022 2026-10-25 修订）。
    origins: Vec<String>,
    /// Host 允许集（DNS rebinding 防线，2026-12-20 安全审计）：绑定 IP + 回环别名。
    /// 每个请求都先过 [`whcode_web::security::check_host`]，静态资源同样适用。
    hosts: Vec<String>,
    /// FR-625 默认语言（`ui.locale` → `WHCODE_UI_LOCALE` → LANG/LC_ALL → zh-CN）。
    default_locale: String,
    /// FR-612 默认主题（`ui.theme` → `WHCODE_UI_THEME`）。
    default_theme: String,
    /// 证书设置面上下文（`/api/certs/*`，T190）；测试装配为 `None`（未接线语义）。
    certs: Option<ServeCerts>,
    /// LLM 调用上下文（`/api/llm/*`，T167）：剖面 + 工厂 + 取消标记目录。
    /// Arc：turn 工作线程（ADR-058）只捕获本字段，避免 `ServeSecurity` 整体跨线程
    /// （证书探针等字段无须满足 Send/Sync）。
    llm: Arc<ServeLlm>,
    /// 审批面（T257／FR-745）：策略、等待预算与共享应答表。
    approvals: Arc<ServeApprovals>,
    /// Web 写请求幂等台账（T439／FR-810）：同 `commandId` 重放原响应。
    /// `Mutex` 只提供单线程循环内的内部可变性，无跨线程竞争、不新增线程。
    dedup: Mutex<api::CommandLedger>,
    /// 会话级中途投喂队列注册表（z.A.002／FR-808，ADR-100）：turn 工作线程派发时
    /// 注册队列、结束时清理；`POST /api/chat/steer` 按会话取同一队列投喂。`Arc`
    /// 让 turn worker 与路由共用同一注册表，满足跨线程共享（与 `llm`／`approvals` 同口径）。
    steer: whcode_app::steer::SharedSteerRegistry,
}

/// Web 审批面装配：策略在启动时解析一次（配置 → 内置 shell=ask → 本地已存规则），
/// 应答表由 turn 工作线程与循环线程共享（`Mutex` + `Condvar`，不额外建线程）。
struct ServeApprovals {
    policy: whcode_app::approval::ApprovalPolicy,
    wait_ms: u64,
    answers: whcode_app::approval::InteractiveApprovals,
}

/// 证书设置面装配（T190、ADR-040 决策 4）：证书库路径、出站探针与本次会话的重启标记。
///
/// `restart_required` 在入站档位或服务端证书变更后置位；API 读操作只读取，写操作按需置位。
struct ServeCerts {
    paths: CertPaths,
    probe: LlmCertProbe,
    restart_required: AtomicBool,
    /// 本进程实际监听地址（供 `/api/certs/verify` 拒绝“自探本进程”的必然超时）。
    listen: Option<SocketAddr>,
}

impl ServeSecurity {
    /// 回环默认（无认证；仅测试使用）。
    #[cfg(test)]
    fn loopback() -> Self {
        Self {
            auth_enabled: false,
            token: None,
            origins: Vec::new(),
            hosts: host_allowlist(SocketAddr::from(([127, 0, 0, 1], 0))),
            default_locale: "zh-CN".to_string(),
            default_theme: "amoled-night".to_string(),
            certs: None,
            // 测试装配不读环境变量：显式标记未注入剖面（请求返回结构化错误）。
            llm: Arc::new(ServeLlm {
                registry: None,
                registry_error: Some("测试装配未注入 LLM 剖面".to_string()),
                factory: Arc::new(crate::llm_provider::LocalProviderFactory::default()),
                cancel_dir: whcode_app::llm::cancel_dir_from_env(),
                shell: None,
                lsp: None,
                subagents: true,
            }),
            approvals: Arc::new(ServeApprovals {
                // 测试装配默认全 allow：既有用例行为不变；需要审批的用例显式注入策略。
                policy: whcode_app::approval::ApprovalPolicy::default(),
                wait_ms: whcode_app::approval::DEFAULT_APPROVAL_WAIT_MS,
                answers: whcode_app::approval::InteractiveApprovals::new(),
            }),
            dedup: Mutex::new(api::CommandLedger::new()),
            steer: whcode_app::steer::shared(),
        }
    }
}

/// Web 装配的审批策略：内置 `shell = ask` → 配置 → 本地已存规则（后者优先）。
///
/// 单独成函数是为了让“装配期确实启用交互口径”可判定：Web 有四态按钮，因此破坏性
/// 工具默认询问（用户 2026-11-10 决定）；CUI／TUI 仍走默认全 allow，行为不变。
///
/// # Errors
///
/// 配置非法或已存规则非法／超限时返回错误（不静默降级为“无规则”）。
fn serve_approval_policy(
    config: &Config,
    stored: impl IntoIterator<Item = (String, whcode_domain::approval::ApprovalRule)>,
) -> Result<whcode_app::approval::ApprovalPolicy, WhError> {
    config
        .approval
        .to_policy_interactive()?
        .with_stored_rules(stored)
}

/// 启动 Web 服务：工作区库 → 入站 TLS 材料 → 监听（回环或 RFC1918）→ 单线程多路复用
/// 服务循环。
///
/// 安全边界（ADR-023）：局域网监听必须提供 `--token-file`（认证 + Origin 检查）；
/// 公网/通配地址由 `bind` 层拒绝。入站 TLS 档位优先级为**参数 > 工作区设置 > 默认
/// `builtin`**（ADR-040 决策 3）：启用 TLS 时 Origin 允许集使用 `https` scheme，
/// 材料不可用时拒绝启动，不静默降级明文。
fn serve_web(
    workspace: &Path,
    config: &Config,
    bind_addr: Option<&str>,
    token_file: Option<&Path>,
    tls_param: Option<&str>,
) -> Result<(), WhError> {
    let db_path = workspace::workspace_db_path(workspace);
    // 写命令（FR-609）需要 `&mut Connection`（store 的事务签名）；服务循环本就单线程
    // 顺序处理请求，不存在并发共享（ADR-002）。
    let conn = workspace::open_workspace_db(workspace, config)?;
    let actor = actor_with_all_capabilities("web-local");
    // 审批面（T257／FR-745）：内置 `shell = ask` → 配置 → 本地已存规则（后者优先）。
    // Web 四态按钮已落地，因此这里使用交互口径：破坏性工具默认询问（用户 2026-11-10
    // 决定“仅 shell 默认询问”）。已存规则读失败不得静默降级为“无规则”（那等于放宽
    // 权限），启动即失败。
    // 已存规则来自用户级授权清单（ADR-135），不是工作区库。
    let stored_rules = whcode_app::approval_rules::load_stored_rules(&conn)?;
    let approval_policy = serve_approval_policy(config, stored_rules)?;
    let approvals = Arc::new(ServeApprovals {
        policy: approval_policy,
        wait_ms: config.approval.wait_ms,
        answers: whcode_app::approval::InteractiveApprovals::new(),
    });

    let addr_text = bind_addr
        .unwrap_or(whcode_web::bind::DEFAULT_BIND)
        .to_string();
    let lan = whcode_web::bind::is_lan(&addr_text);
    let token = match token_file {
        Some(path) => {
            // 有界读取（NFR-215）：token 文件只应是短串，超限显式失败。
            let length = fs::metadata(path)
                .map_err(|err| {
                    WhError::new(
                        ErrorCode::IoError,
                        format!("读取 token 文件失败（{}）：{err}", path.display()),
                    )
                })?
                .len();
            if length > 64 * 1024 {
                return Err(WhError::invalid_state(format!(
                    "token 文件超过 64 KiB 上限（{}）：拒绝启动（ADR-023）",
                    path.display()
                )));
            }
            let raw = fs::read_to_string(path).map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("读取 token 文件失败（{}）：{err}", path.display()),
                )
            })?;
            let token = raw.trim().to_string();
            if token.is_empty() {
                return Err(WhError::invalid_state(format!(
                    "token 文件为空（{}）：拒绝启动（ADR-023）",
                    path.display()
                )));
            }
            Some(token)
        }
        None => None,
    };
    if lan && token.is_none() {
        return Err(WhError::invalid_state(
            "局域网监听必须提供 --token-file（ADR-023：认证仅在显式 token 下启用；\
             token 只从文件读取，不经命令行传递）",
        ));
    }
    let auth_enabled = token.is_some();

    // 入站档位（ADR-040 决策 3）：参数 > 设置 > 默认。`--tls` 为按次覆盖，不回写设置；
    // 未给参数时才读设置文件，因此 `--tls off` 不会被损坏的设置文件阻断。
    let now_ms = now_unix_ms();
    let cert_paths = CertPaths::for_workspace(workspace);
    let inbound = match tls_param {
        Some(value) => resolve_inbound_mode(Some(value), InboundMode::default())?,
        None => {
            let settings = load_settings(&cert_paths).map_err(|err| {
                WhError::new(
                    err.code,
                    format!(
                        "{}；证书库设置 {}（请修正该文件，或用 --tls off 显式回到明文 HTTP，\
                         ADR-040 决策 3）",
                        err.message,
                        cert_paths.settings().display()
                    ),
                )
            })?;
            resolve_inbound_mode(None, settings.inbound)?
        }
    };
    let sans = required_sans(bind_addr);
    let tls_config = prepare_tls(workspace, inbound, &sans, now_ms)?;
    let fingerprint = if tls_config.is_some() {
        match cert::status(&cert_paths, now_ms) {
            Ok(status) => status.inbound.sha256,
            Err(err) => {
                eprintln!("证书状态读取失败（不影响启动，指纹记为未取得）：{err}");
                None
            }
        }
    } else {
        None
    };

    let bind_config = BindConfig {
        addr: addr_text,
        auth_enabled,
        origin_check_enabled: auth_enabled,
    };
    let listener = bind(&bind_config)?;
    let addr = listener
        .local_addr()
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("读取监听地址失败：{err}")))?;
    let origins = origin_allowlist(addr, tls_config.is_some());
    let scheme = if tls_config.is_some() {
        "https"
    } else {
        "http"
    };
    if lan {
        println!(
            "WHCode Web 服务：{scheme}://{addr}/（局域网 · 认证启用 · 入站 TLS {}；\
             Ctrl-C 退出；ADR-023／ADR-040）",
            inbound.as_str()
        );
    } else {
        println!(
            "WHCode Web 服务：{scheme}://{addr}/（仅回环 · 入站 TLS {}，Ctrl-C 退出；\
             FR-606：外网地址被 bind 门禁拒绝）",
            inbound.as_str()
        );
    }
    match (&tls_config, fingerprint.as_deref()) {
        (Some(_), Some(sha256)) => println!("入站证书指纹（SHA-256）：{sha256}"),
        (Some(_), None) => {
            println!("入站证书指纹（SHA-256）：未取得（证书状态读取失败，见上方错误）");
        }
        (None, _) => println!(
            "入站 TLS 已关闭（{}）：明文 HTTP，Origin 允许集为 http://（ADR-040 决策 3）",
            inbound.as_str()
        ),
    }
    println!(
        "证书设置页：{scheme}://{addr}/settings/certs（入站档位与证书变更需重启 serve --web 后生效）"
    );
    println!("工作区数据库：{}", db_path.display());
    let security = ServeSecurity {
        auth_enabled,
        token,
        origins,
        hosts: host_allowlist(addr),
        default_locale: config.effective_locale(),
        default_theme: config.effective_theme().as_str().to_string(),
        certs: Some(ServeCerts {
            paths: cert_paths,
            probe: LlmCertProbe,
            restart_required: AtomicBool::new(false),
            listen: Some(addr),
        }),
        // LLM 面（T167）：启动时解析剖面与出站信任（不做网络请求；无剖面即无请求）。
        // Arc：turn 工作线程（ADR-058）跨线程借用，ServeLlm 本体不随安全配置整体跨线程。
        llm: Arc::new(ServeLlm::from_env(workspace)?.with_subagents()),
        approvals,
        dedup: Mutex::new(api::CommandLedger::new()),
        steer: whcode_app::steer::shared(),
    };
    serve_loop(
        listener,
        Arc::new(Mutex::new(conn)),
        actor,
        security,
        tls_config,
        Some(workspace),
        None,
    )
}

/// 有效入站档位：`--tls` 参数 > 工作区设置 > 默认 `builtin`（ADR-040 决策 3）。
///
/// # Errors
///
/// `--tls` 取值不是 `builtin`／`external`／`off` 时返回 `parse_error`，不回落默认档位。
fn resolve_inbound_mode(
    param: Option<&str>,
    settings: InboundMode,
) -> Result<InboundMode, WhError> {
    match param {
        Some(value) => InboundMode::parse(value),
        None => Ok(settings),
    }
}

/// 入站自签证书必须覆盖的 SAN：`localhost`、`127.0.0.1`、`::1`、本机名，以及 `--bind`
/// 为 IP 字面量时的该 IP（ADR-040 决策 3）。默认项补齐与去重由 `whcode-app::cert` 负责。
fn required_sans(bind_addr: Option<&str>) -> Vec<String> {
    let mut sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    if let Some(name) = whcode_platform::hostname() {
        sans.push(name);
    }
    let host = bind_addr.unwrap_or(whcode_web::bind::DEFAULT_BIND);
    if let Ok(socket) = host.parse::<SocketAddr>() {
        sans.push(socket.ip().to_string());
    } else if let Ok(ip) = host.parse::<IpAddr>() {
        sans.push(ip.to_string());
    }
    sans
}

/// Origin 允许集：启用 TLS 时 scheme 为 `https`，`--tls off` 为 `http`（ADR-040 决策 3）。
///
/// host 与端口语义不变：端口不参与匹配（`whcode-web::security::origin_scheme_host`），
/// 非回环监听额外允许 `localhost` 与 `127.0.0.1`（ADR-022）。
fn origin_allowlist(addr: SocketAddr, tls_enabled: bool) -> Vec<String> {
    let scheme = if tls_enabled { "https" } else { "http" };
    let mut origins = vec![format!("{scheme}://{addr}")];
    if !addr.ip().is_loopback() {
        origins.push(format!("{scheme}://localhost:{}", addr.port()));
        origins.push(format!("{scheme}://127.0.0.1:{}", addr.port()));
    }
    origins
}

/// Host 允许集（DNS rebinding 防线）：绑定 IP + 回环别名；端口不参与匹配。
///
/// 回环监听允许 `localhost`／`127.0.0.1`／`::1`；非回环监听允许绑定 IP 与本机
/// 回环别名（与 [`origin_allowlist`] 同口径）。不含机器名与任意域名：rebinding
/// 的 `Host` 是攻击者域名，必须落在允许集之外。
fn host_allowlist(addr: SocketAddr) -> Vec<String> {
    let mut hosts = vec![
        addr.ip().to_string(),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    hosts.sort();
    hosts.dedup();
    hosts
}

/// 按入站档位准备 TLS 服务端配置。
///
/// `off` 返回 `None` 且**不触碰证书库**（只读工作区不因无关写入被阻断）；`builtin`／
/// `external` 初始化证书库并读取受管材料，任一失败即拒绝启动——错误列出证书库路径与
/// `--tls off`，不静默降级明文（ADR-040 决策 3）。
///
/// # Errors
///
/// 证书库不可写、设置损坏、证书材料缺失／超限、或证书与私钥不可用时返回 [`WhError`]。
fn prepare_tls(
    workspace: &Path,
    inbound: InboundMode,
    required_sans: &[String],
    now_ms: u64,
) -> Result<Option<Arc<ServerConfig>>, WhError> {
    if inbound == InboundMode::Off {
        return Ok(None);
    }
    let paths = CertPaths::for_workspace(workspace);
    let report = ensure_initialized(&paths, required_sans, now_ms).map_err(|err| {
        WhError::new(
            err.code,
            format!(
                "{}；证书库目录 {}（可删除该目录重建，或用 --tls off 显式回到明文 HTTP，\
                 ADR-040 决策 3）",
                err.message,
                paths.dir.display()
            ),
        )
    })?;
    for note in &report.notes {
        println!("证书库：{note}");
    }
    let material = read_server_material(&paths).map_err(|err| {
        WhError::new(
            err.code,
            format!(
                "{}（入站档位 {} 必须有证书材料；--tls off 为显式退路）",
                err.message,
                inbound.as_str()
            ),
        )
    })?;
    let config = tls::server_config(&material.cert_pem, &material.key_pem).map_err(|err| {
        WhError::new(
            err.code,
            format!("{}；证书库目录 {}", err.message, paths.dir.display()),
        )
    })?;
    Ok(Some(config))
}

/// 当前 Unix 毫秒（证书有效期判定与审计时间戳）。
fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// 一次响应：HTTP 响应 + WS 升级标记。
struct Reply {
    response: HttpResponse,
    /// 101 握手成功：连接转入订阅者复用（事件广播，Check 199/209）——不再立即关闭。
    ws_upgrade: bool,
    /// turn 工作线程通道（ADR-058）：`Some` 时连接转入 [`Phase::TurnPending`]，
    /// `response` 字段不使用。
    turn_pending: Option<TurnPendingReply>,
}

/// turn 工作线程的通道组（ADR-058）：增量**有损**回传（`try_send` 满即丢）＋完成
/// 保证送达。
///
/// `session`/`request_id` 随每个 delta 帧广播（评审 M9）：缺了它们，两个活跃 turn
/// 的增量在同一条订阅者流上无法区分。`dropped` 累计通道满时丢弃的帧数，收敛时以
/// `llm.loss` 帧公开——丢帧可见，不静默吞掉。
struct TurnPendingReply {
    session: String,
    request_id: Option<String>,
    progress: std::sync::mpsc::Receiver<(u64, String)>,
    done: std::sync::mpsc::Receiver<Result<whcode_app::turn::TurnOutcome, WhError>>,
    worker: Option<std::thread::JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
}

impl Reply {
    fn plain(response: HttpResponse) -> Self {
        Self {
            response,
            ws_upgrade: false,
            turn_pending: None,
        }
    }
}

/// 连接阶段（单线程状态机；阶段转移只发生在服务循环内）。
enum Phase {
    /// 读 HTTP 请求：有界累积缓冲 + 5 s 空闲上限（超时回 400，同原 read_timeout）。
    Reading {
        buf: Vec<u8>,
        header_end: Option<usize>,
        content_length: usize,
    },
    /// 写响应/握手字节；写完按 `become_subscriber` 转移（`Some` = 已注册的订阅者 id）
    /// 或关闭（`connection: close` 语义不变）。
    Writing {
        buf: Vec<u8>,
        pos: usize,
        become_subscriber: Option<ClientId>,
    },
    /// 已订阅：入站攒帧缓冲有界（[`WS_INPUT_CAP`]）；`out` 是写了一半的出站帧残余
    /// （PartialWrite 处理；至多一帧）。
    Subscriber {
        id: ClientId,
        input: Vec<u8>,
        out: Option<Vec<u8>>,
    },
    /// 写完剩余字节（错误响应/关闭帧）后断开；写停滞超时同样断开。
    Closing { buf: Vec<u8>, pos: usize },
    /// turn 工作线程执行中（ADR-058）：增量帧由服务循环排水广播，完成后组装
    /// 与同步路径相同的 JSON 信封。worker 在相位收敛时 join（RAII；客户端提前
    /// 断开则随 turn 自然结束——通道断开，无常驻线程）。
    TurnPending {
        session: String,
        request_id: Option<String>,
        progress: std::sync::mpsc::Receiver<(u64, String)>,
        done: std::sync::mpsc::Receiver<Result<whcode_app::turn::TurnOutcome, WhError>>,
        worker: Option<std::thread::JoinHandle<()>>,
        dropped: Arc<AtomicU64>,
    },
}

/// 一条客户端连接（连接层 RAII：从连接表移除即关闭并注销订阅者）。
///
/// `io` 统一明文与 TLS：服务循环的全部读写都经 [`ConnIo`]，不直接触碰 socket。
struct Client {
    io: ConnIo,
    phase: Phase,
    last_active: Instant,
    /// 连接建立时刻：读阶段总时限的起点（见 [`REQUEST_READ_DEADLINE`]）。
    accepted_at: Instant,
    /// 对端地址：按来源限制并发连接数（见 [`MAX_CLIENTS_PER_PEER`]）。
    peer: SocketAddr,
    /// 标记待回收：tick 末统一移除并注销（[`reap`]）。
    dead: bool,
    /// 本连接响应使用的 CSP（按启动时实际监听来源生成；F-07）。
    csp: String,
}

/// 服务循环：单线程非阻塞多路复用（结构、正负与失效条件见模块文档并发设计档案）。
///
/// `tls` 为 `Some` 时新连接先完成 TLS 握手（在既有循环线程内推进，无新增线程）；
/// 为 `None` 时保持 `--tls off` 的明文语义（ADR-040 决策 3）。
fn serve_loop(
    listener: TcpListener,
    conn: Arc<Mutex<Connection>>,
    actor: Actor,
    security: ServeSecurity,
    tls: Option<Arc<ServerConfig>>,
    workspace_root: Option<&Path>,
    shutdown: Option<&AtomicBool>,
) -> Result<(), WhError> {
    listener.set_nonblocking(true).map_err(|err| {
        WhError::new(ErrorCode::IoError, format!("监听套接字非阻塞化失败：{err}"))
    })?;
    let policy = DefaultPolicy;
    let mut state = BroadcastState::new();
    let mut clients: Vec<Client> = Vec::new();
    // 每连接响应共享同一 CSP（按实际监听来源生成；F-07）。
    let csp = security_policy(&security.origins);
    // 游标起点 = 启动时工作区最大 seq（与 build_snapshot().event_cursor 同一底层
    // `query::latest_seq`；直接取它是因为快照还要求已存在会话，空库会 NotFound）。
    // v1 只广播启动后的新事件；历史经 /api/events 补拉（FR-202/605）。
    let mut cursor = {
        let guard = conn.lock_or_recover();
        whcode_store::query::latest_seq(&guard)?
    };
    // 投影增量缓存（T439）：单线程所有权、会话数有界；只存投影行，不存凭据。
    let mut projection_cache = whcode_app::projection::ProjectionCache::new();
    let mut last_poll = Instant::now();
    // 活跃 turn 槽位（ADR-058 §2.4）：请求线程原子占用、worker 退出时释放——
    // 同 tick 多请求共用陈旧计数会超发（评审 M3），所以判定与递增必须不可分割。
    let active_turns = Arc::new(AtomicUsize::new(0));
    // 附件暂存（T463／ADR-128）：Web 请求体上限 1 MiB 与附件单件上限 5 MiB 之间的桥。
    // 有界、进程内、不落盘；请求线程写入，turn worker 在结束后消费（`Arc<Mutex<…>>`）。
    let attachment_stash = Arc::new(std::sync::Mutex::new(
        whcode_web::attachments::AttachmentStash::new(),
    ));
    // 自动化到期派发状态（ADR-119）：节流时钟、完成回送通道、在途 worker 跟踪。
    // worker 有界——每个对应一个占用的 turn 槽（≤`MAX_ACTIVE_TURNS`），收口时 join，无常驻线程。
    let mut last_automation = Instant::now();
    let (automation_done_tx, automation_done_rx) =
        std::sync::mpsc::channel::<(String, whcode_app::automation::RunOutcome)>();
    let mut automation_workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    // 子代理后台 turn 编排（ADR-111 §2.3 修订·子会话策略）：父 turn 经 `TurnOutcome::subagent_spawns`
    // 登记派发意图 → drain 经 `subagent_spawn_tx` 送循环 → 循环占槽位派发到子会话、join 已结束
    // worker、据完成结果把父会话 spawn 标记升级为终态。两条通道分流：完成回送带 parent_session
    // 与 tool_call_id（终态落父会话），与自动化 `done_tx` 区分。worker 与待派列表有界（见下）。
    let (subagent_spawn_tx, subagent_spawn_rx) =
        std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
    let (subagent_done_tx, subagent_done_rx) = std::sync::mpsc::channel::<SubagentCompletion>();
    let mut subagent_workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut subagent_pending: Vec<whcode_app::turn::SubagentSpawn> = Vec::new();
    let automation_dispatch = AutomationDispatch {
        conn: Arc::clone(&conn),
        llm: Arc::clone(&security.llm),
        approvals: Arc::clone(&security.approvals),
        actor: actor.clone(),
        active_turns: Arc::clone(&active_turns),
        done_tx: automation_done_tx.clone(),
        subagent_done_tx: subagent_done_tx.clone(),
    };
    loop {
        // ADR-096：可选停止信号（仅测试基建注入；生产传 `None`，语义不变）。
        // 测试线程必须在进程退出前有序退出——否则仍在 DuckDB 静态注册表上查询，
        // 与静态析构竞争（A2 SIGSEGV 根因）。
        if shutdown.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Ok(());
        }
        let mut progressed = false;
        accept_ready(&listener, &mut clients, &mut progressed, tls.as_ref(), &csp);
        // 连接槽（ADR-058）：turn 工作线程持锁时为 `None`——静态资产照常服务，
        // 触库请求显式 503 busy（不静默阻塞唯一循环线程）；事件轮询跳过，
        // turn 结束后批次自然补齐（实时流量由 delta 帧承载）。
        let mut conn_guard = match conn.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::WouldBlock) => None,
            Err(std::sync::TryLockError::Poisoned(_)) => {
                // 单连接＝唯一写路径（Check 98）：一致性被破坏即 fail-fast。
                return Err(WhError::new(
                    ErrorCode::IoError,
                    "store 连接锁中毒（turn 工作线程 panic）".to_string(),
                ));
            }
        };
        // 参数组（不是新状态）：把装配根注入的共享只读句柄与 turn 槽位打包，
        // 避免泵函数参数个数继续膨胀（clippy too_many_arguments）。
        let pumps = PumpContext {
            turn_conn: &conn,
            actor: &actor,
            security: &security,
            workspace_root,
            active_turns: &active_turns,
            attachments: &attachment_stash,
        };
        for client in clients.iter_mut() {
            pump_client(
                client,
                &mut state,
                conn_guard.as_deref_mut(),
                &pumps,
                &mut progressed,
            );
        }
        drain_turn_pending(
            &mut clients,
            &mut state,
            &mut progressed,
            &subagent_spawn_tx,
        );
        // 命令面板之外的投影面（T439）：resync 请求在同 tick 内应答（有界：每
        // 订阅者一条，tick 内一次）；连接锁被 turn 占用时显式回 busy，不阻塞循环。
        drain_projection_resync(
            &mut clients,
            &mut state,
            conn_guard.as_deref(),
            &policy,
            &actor,
            &mut projection_cache,
            &mut progressed,
        );
        if conn_guard.is_some() && last_poll.elapsed() >= EVENT_POLL_INTERVAL {
            last_poll = Instant::now();
            match broadcast::poll_events(
                conn_guard.as_deref().expect("上方刚判定可用"),
                &policy,
                &actor,
                cursor,
            ) {
                Ok(batch) => {
                    cursor = batch.cursor;
                    let affected = batch.sessions.clone();
                    broadcast_and_flush(batch.frames, &mut clients, &mut state, &mut progressed);
                    // 事件广播之后按受影响会话重算投影并只发增量（V4 投影，T439）：
                    // 只对已建立 base 的订阅者扇出，gap 留给客户端 resync。
                    broadcast_projection_deltas(
                        ProjectionContext {
                            conn: conn_guard.as_deref().expect("上方刚判定可用"),
                            policy: &policy,
                            actor: &actor,
                        },
                        &affected,
                        &mut projection_cache,
                        &mut clients,
                        &mut state,
                        &mut progressed,
                    );
                }
                Err(err) => {
                    eprintln!("事件轮询失败：{err}");
                }
            }
            // 投影重算与事件广播共用 200 ms 节流；单 tick 成本已由受影响会话数上界
            // 约束（`MAX_PROJECTION_SESSIONS`＋`POLL_BATCH_FRAMES`）。
        }
        // 自动化到期派发（ADR-119）：连接空闲且 turn 槽位有余量时，按节流认领到期任务并
        // 派发后台 turn（Reactor timer 事件 + Active Object；不阻塞循环、不新增常驻线程）。
        // 连接被 turn 占用时整块跳过——不触库、不认领（空闲不轮询，NFR-211）。
        if conn_guard.is_some() {
            // 先回收已结束的在途 worker（join 后移除，保持 Vec 有界）。
            let mut index = 0;
            while index < automation_workers.len() {
                if automation_workers[index].is_finished() {
                    let _ = automation_workers.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }
            // 完成通道回送的 RunOutcome 落库（连接此刻空闲可写）；失败显式记日志、不静默。
            while let Ok((task_id, outcome)) = automation_done_rx.try_recv() {
                if let Err(err) = whcode_app::automation::complete_due(
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &task_id,
                    outcome,
                ) {
                    eprintln!("自动化完成落库失败：{err}");
                }
            }
            if active_turns.load(Ordering::Acquire) < MAX_ACTIVE_TURNS
                && last_automation.elapsed() >= AUTOMATION_TICK_INTERVAL
            {
                last_automation = Instant::now();
                run_automation_tick(
                    &automation_dispatch,
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &active_turns,
                    &mut automation_workers,
                    &mut progressed,
                    workspace_root,
                    serve_now_ms(),
                );
            }
            // 子代理后台 turn 编排（ADR-111 §2.3 修订·子会话策略）：派发 drain 收集的派发意图、
            // join 已结束 worker、据完成结果把父会话 spawn 标记升级为终态。连接空闲时整块进行
            // （终态写父会话需单写者持锁）。worker 与待派列表有界（在途受 active_turns 上界约束）。
            // 1) 派发意图：占槽满则留待下 tick（不丢弃、不静默扩容、不伪造）。
            while let Ok(spawn) = subagent_spawn_rx.try_recv() {
                subagent_pending.push(spawn);
            }
            let mut retry = Vec::new();
            for spawn in std::mem::take(&mut subagent_pending) {
                match dispatch_subagent_turn(
                    &automation_dispatch,
                    &spawn.parent_session,
                    &spawn.tool_call_id,
                    &spawn.subagent_id,
                    &spawn.prompt,
                    &spawn.provider,
                    spawn.workspace_root.as_deref().map(std::path::Path::new),
                ) {
                    Some(handle) => subagent_workers.push(handle),
                    None => retry.push(spawn),
                }
            }
            subagent_pending = retry;
            // 2) join 已结束 worker（有界：收口即移除，不无界累积）。
            let mut sub_index = 0;
            while sub_index < subagent_workers.len() {
                if subagent_workers[sub_index].is_finished() {
                    let _ = subagent_workers.swap_remove(sub_index).join();
                } else {
                    sub_index += 1;
                }
            }
            // 3) 收完成回送、落父会话终态（连接此刻空闲可写；失败记日志、不静默）。
            while let Ok(completion) = subagent_done_rx.try_recv() {
                if let Err(err) = finalize_subagent_completion(
                    conn_guard.as_deref_mut().expect("上方刚判定空闲"),
                    &completion,
                ) {
                    eprintln!("子代理终态落父会话失败：{err}");
                }
            }
        }
        reap(&mut clients, &mut state);
        if !progressed {
            std::thread::sleep(IDLE_PARK);
        }
    }
}

/// turn 增量排水与完成收敛（ADR-058 §2.2）：每 tick 至多 [`TURN_DELTA_DRAIN_PER_TICK`]
/// 帧增量（＝出站队列容量，整批入队不溢出）经 [`broadcast_and_flush`] 广播给订阅者；
/// 完成即组装与同步路径**相同**的 JSON 信封并把发起连接转入响应写出；工作线程在
/// 此 join（`JoinHandle` RAII，无常驻线程）。完成通道断开（工作线程 panic 或发送端
/// 先行销毁）按结构化失败收敛——不把“无响应”伪装成成功，也不让连接悬挂。
///
/// 组装单 tick 的 turn 流帧（纯函数）：`llm.chunk` 逐条 ＋ `llm.loss` 汇总。
///
/// 帧内必须带 `session`/`request_id`（评审 M9）：两个活跃 turn 的增量在同一条订阅
/// 流上混排，缺这两个字段消费端无法归属；`llm.loss` 公布丢帧数，避免有损通道把
/// “少了几块”伪装成“模型只输出了这些”。
fn turn_stream_frames(
    session: &str,
    request_id: Option<&str>,
    deltas: &[(u64, String)],
    lost: u64,
) -> Vec<Vec<u8>> {
    let mut frames = Vec::with_capacity(deltas.len() + 1);
    for (index, delta) in deltas {
        frames.push(
            serde_json::to_vec(&serde_json::json!({
                "type": "llm.chunk",
                "session": session,
                "request_id": request_id,
                "index": index,
                "delta": delta,
            }))
            .unwrap_or_default(),
        );
    }
    if lost > 0 {
        frames.push(
            serde_json::to_vec(&serde_json::json!({
                "type": "llm.loss",
                "session": session,
                "request_id": request_id,
                "dropped": lost,
            }))
            .unwrap_or_default(),
        );
    }
    frames
}

/// 独立成函数以便对状态机做确定性单测（不依赖真实 provider）。
fn drain_turn_pending(
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
    subagent_spawn_tx: &std::sync::mpsc::Sender<whcode_app::turn::SubagentSpawn>,
) {
    // turn 增量排水与完成收敛（ADR-058）：每 tick 至多 TURN_DELTA_DRAIN_PER_TICK
    // 帧（＝出站队列容量，整批入队不溢出）；完成即组装与同步路径相同的信封并
    // join 工作线程（客户端提前断开 → 通道断开按结构化失败收敛，无泄漏）。
    let mut delta_frames: Vec<Vec<u8>> = Vec::new();
    let mut finished: Vec<(usize, Result<whcode_app::turn::TurnOutcome, WhError>)> = Vec::new();
    let mut aborted: Vec<usize> = Vec::new();
    for (index, client) in clients.iter_mut().enumerate() {
        let Phase::TurnPending {
            session,
            request_id,
            progress,
            done,
            dropped,
            ..
        } = &mut client.phase
        else {
            continue;
        };
        let mut batch: Vec<(u64, String)> = Vec::new();
        for _ in 0..TURN_DELTA_DRAIN_PER_TICK {
            match progress.try_recv() {
                Ok(chunk) => batch.push(chunk),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        // 丢帧公开（评审 M5）：有损通道满即丢，但丢了多少必须可观测——以
        // `llm.loss` 帧随同一订阅流下发，不静默。
        let lost = dropped.swap(0, Ordering::AcqRel);
        if !batch.is_empty() || lost > 0 {
            *progressed = true;
            // `turn_stream_frames` 产出 JSON 载荷；广播队列收的是**已编码**的 WS 帧
            // （与 `poll_events` 同口径）。不在这里编码，delta 会以裸 JSON 写进 WS 流，
            // 客户端按 RFC 6455 解析必然帧错位（用例 9 的 socket 级回归捕获）。
            delta_frames.extend(
                turn_stream_frames(session.as_str(), request_id.as_deref(), &batch, lost)
                    .into_iter()
                    .map(|payload| ws::encode_text_frame(&payload)),
            );
        }
        match done.try_recv() {
            Ok(outcome) => finished.push((index, outcome)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => aborted.push(index),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    if !delta_frames.is_empty() {
        broadcast_and_flush(delta_frames, clients, state, progressed);
    }
    for index in aborted {
        // 工作线程提前终止（panic 或发送端先行销毁）：按结构化失败收敛，
        // 不把“无响应”伪装成成功，也不让客户端悬挂在 TurnPending。
        finished.push((
            index,
            Err(WhError::internal("turn 工作线程提前终止（完成通道关闭）")),
        ));
    }
    for (index, outcome) in finished {
        let Some(client) = clients.get_mut(index) else {
            continue;
        };
        let response = match outcome {
            Ok(mut outcome) => {
                // 子代理派发意图送循环编排（ADR-111 §2.3）：父 turn 已结束、连接空闲，循环据
                // active_turns 占槽派发到子会话。发送失败＝循环已退出（进程收尾），不重试。
                for spawn in std::mem::take(&mut outcome.subagent_spawns) {
                    let _ = subagent_spawn_tx.send(spawn);
                }
                let value = serde_json::to_value(&outcome).unwrap_or_else(|err| {
                    serde_json::json!({
                        "error": {
                            "code": "internal",
                            "message": format!("LLM 结果序列化失败：{err}"),
                        }
                    })
                });
                HttpResponse::json(200, &value)
            }
            Err(err) => api::error_response(&err),
        };
        if let Phase::TurnPending { worker, .. } = &mut client.phase {
            // join 失败＝工作线程 panic：响应已按失败信封收敛，join 结果不传播
            // （毒锁由下个 tick 的 try_lock fail-fast 承担）。
            if let Some(worker) = worker.take() {
                let _ = worker.join();
            }
        }
        enter_writing(client, &Reply::plain(response), None);
        *progressed = true;
    }
}

/// 帧广播＋慢客户端断开＋逐帧刷新（事件轮询与 turn delta 共用的落点，Check 199）。
fn broadcast_and_flush(
    frames: Vec<Vec<u8>>,
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    for frame in frames {
        *progressed = true;
        for slow in state.broadcast_frame(frame) {
            // 慢客户端策略：断开慢者，不停别人。队列已满的连接不再写
            // 关闭帧（只会继续积压），直接断开（Check 199）。
            if let Some(client) = clients.iter_mut().find(
                |candidate| matches!(&candidate.phase, Phase::Subscriber { id, .. } if *id == slow),
            ) {
                client.dead = true;
            }
        }
        // 逐帧即时刷新：正常客户端当帧送达（队列不积压），慢客户端
        // 队列抬升、涨满即被断——广播延迟无劣化的落点（Check 199）。
        flush_queues(clients, state, progressed);
    }
}

/// 解析客户端文本帧中的投影 resync 请求（T439／FR-810）。
///
/// 三态：`Ok(None)` = 非 resync（既有 v1 客户端文本，忽略且不改变状态）；
/// `Ok(Some(_))` = 合法请求；`Err(reason)` = 意图是 resync 但字段非法（回显式错误帧）。
fn parse_projection_resync(text: &str) -> Result<Option<ProjectionResyncRequest>, &'static str> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    if value.get("type").and_then(serde_json::Value::as_str) != Some("projection.resync") {
        return Ok(None);
    }
    let session = value
        .get("session")
        .and_then(serde_json::Value::as_str)
        .filter(|session| !session.trim().is_empty() && session.len() <= 128)
        .ok_or("invalid_session")?;
    let epoch = match value.get("epoch") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(epoch)) if !epoch.is_empty() && epoch.len() <= 128 => {
            Some(epoch.clone())
        }
        Some(_) => return Err("invalid_epoch"),
    };
    let seq = match value.get("seq") {
        None | Some(serde_json::Value::Null) => None,
        Some(seq) => Some(seq.as_u64().ok_or("invalid_seq")?),
    };
    Ok(Some(ProjectionResyncRequest {
        session: session.to_string(),
        epoch,
        seq,
    }))
}

/// 订阅者按 id 标记断开（慢客户端／错误帧溢出；只断该连接）。
fn kill_subscriber(clients: &mut [Client], id: ClientId) {
    if let Some(client) = clients
        .iter_mut()
        .find(|candidate| matches!(&candidate.phase, Phase::Subscriber { id: existing, .. } if *existing == id))
    {
        client.dead = true;
    }
}

/// 投影 resync 应答载荷（纯函数，路由与测试共用同一形状）。
fn projection_resync_payload(
    request: &ProjectionResyncRequest,
    snapshot: &whcode_app::projection::ProjectionSnapshot,
    plan: &whcode_app::projection::ResyncPlan,
) -> serde_json::Value {
    match plan {
        whcode_app::projection::ResyncPlan::ResumeEmpty => serde_json::json!({
            "type": "projection.resume",
            "session": request.session,
            "epoch": snapshot.epoch,
            "seq": snapshot.seq,
            "deltas": [],
        }),
        whcode_app::projection::ResyncPlan::Resume(deltas) => serde_json::json!({
            "type": "projection.resume",
            "session": request.session,
            "epoch": snapshot.epoch,
            "seq": snapshot.seq,
            "deltas": deltas,
        }),
        whcode_app::projection::ResyncPlan::Snapshot { reason } => serde_json::json!({
            "type": "projection.snapshot",
            "session": request.session,
            "reason": reason,
            "snapshot": snapshot,
        }),
    }
}

/// 处理本 tick 内的投影 resync 请求（T439）：每订阅者至多一条，取出即消费。
///
/// 连接锁被 turn 工作线程占用时回 `busy`（显式、可重试），不阻塞唯一循环线程。
/// 快照与 resume 都会把订阅者水位推进到 `snapshot.seq`；后续增量按该水位扇出。
fn drain_projection_resync(
    clients: &mut [Client],
    state: &mut BroadcastState,
    conn: Option<&Connection>,
    policy: &dyn Policy,
    actor: &Actor,
    cache: &mut whcode_app::projection::ProjectionCache,
    progressed: &mut bool,
) {
    for id in state.subscriber_ids() {
        let Some(request) = state.take_resync(id) else {
            continue;
        };
        *progressed = true;
        let Some(conn) = conn else {
            let payload = serde_json::json!({
                "type": "projection.error",
                "session": request.session,
                "reason": "busy",
                "message": "数据库连接被 turn 占用；稍后重试 resync",
            })
            .to_string();
            match state.push_text(id, &payload) {
                Ok(true) => kill_subscriber(clients, id),
                Ok(false) => {}
                Err(err) => eprintln!("投影忙回复超限：{err}"),
            }
            continue;
        };
        let snapshot = match whcode_app::projection::projection_snapshot_with_epoch(
            conn,
            policy,
            actor,
            &request.session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
            whcode_app::projection::process_epoch(),
        ) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                let payload = serde_json::json!({
                    "type": "projection.error",
                    "session": request.session,
                    "reason": "query_failed",
                    "message": err.message,
                })
                .to_string();
                match state.push_text(id, &payload) {
                    Ok(true) => kill_subscriber(clients, id),
                    Ok(false) => {}
                    Err(err) => eprintln!("投影错误帧超限：{err}"),
                }
                continue;
            }
        };
        // 缓存覆盖到的会话可从保留窗续传；否则由本次快照裁决（no_base／epoch 等）。
        let plan = match cache.get(&request.session) {
            Some(log) if log.epoch() == snapshot.epoch && log.seq() == snapshot.seq => {
                log.resync(request.base())
            }
            _ => whcode_app::projection::ProjectionLog::from_snapshot(snapshot.clone())
                .resync(request.base()),
        };
        // 无论回复形式，缓存与订阅者水位都推进到本次快照。
        let _ = cache.update(snapshot.clone());
        let payload = projection_resync_payload(&request, &snapshot, &plan).to_string();
        match state.push_text(id, &payload) {
            Ok(true) => {
                kill_subscriber(clients, id);
                continue;
            }
            Ok(false) => {}
            Err(err) => {
                eprintln!("投影回复帧超限（{id:?}）：{err}");
                continue;
            }
        }
        state.record_projection(id, &request.session, &snapshot.epoch, snapshot.seq);
    }
}

/// 事件轮询后按受影响会话重算投影，并向已对齐的订阅者广播增量（T439）。
///
/// 只处理本批事件涉及的会话（≤ [`broadcast::POLL_BATCH_FRAMES`]），缓存条目有界；
/// 无实际变化不发帧；投影计算失败只留 stderr，不影响事件广播本身。
struct ProjectionContext<'a> {
    conn: &'a Connection,
    policy: &'a dyn Policy,
    actor: &'a Actor,
}

fn broadcast_projection_deltas(
    ctx: ProjectionContext<'_>,
    sessions: &[String],
    cache: &mut whcode_app::projection::ProjectionCache,
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    for session in sessions
        .iter()
        .take(whcode_app::projection::MAX_PROJECTION_SESSIONS)
    {
        let snapshot = match whcode_app::projection::projection_snapshot_with_epoch(
            ctx.conn,
            ctx.policy,
            ctx.actor,
            session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
            whcode_app::projection::process_epoch(),
        ) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                eprintln!("投影重算失败（{session}）：{err}");
                continue;
            }
        };
        let Some(delta) = cache.update(snapshot) else {
            continue;
        };
        *progressed = true;
        match state.broadcast_projection_delta(session, &delta) {
            Ok(overflowed) => {
                for slow in overflowed {
                    kill_subscriber(clients, slow);
                }
            }
            Err(err) => eprintln!("投影增量广播失败（{session}）：{err}"),
        }
    }
}

/// 接受就绪连接（非阻塞：一次 accept 尽可能多；超并发上限时显式丢弃——不静默排队
/// 无限连接）。
///
/// 超限的**明文**连接尽力回 503（既有语义）；**TLS** 连接无法在握手前回任何 HTTP
/// 响应，直接关闭（ADR-040 决策 3）。
fn accept_ready(
    listener: &TcpListener,
    clients: &mut Vec<Client>,
    progressed: &mut bool,
    tls: Option<&Arc<ServerConfig>>,
    csp: &str,
) {
    loop {
        match listener.accept() {
            Ok((stream, addr)) => {
                *progressed = true;
                // 单源并发上限：慢连接攻击不得由一个来源占满全部槽位（NFR-215）。
                let peer_full = clients
                    .iter()
                    .filter(|client| client.peer.ip() == addr.ip())
                    .count()
                    >= MAX_CLIENTS_PER_PEER;
                // 非阻塞化失败的连接会卡死唯一循环线程，与超限连接同样丢弃。
                if stream.set_nonblocking(true).is_err()
                    || clients.len() >= MAX_CLIENTS
                    || peer_full
                {
                    if tls.is_none() {
                        let mut rejected = stream;
                        let _ = rejected.write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                        );
                    }
                    continue;
                }
                let io = match tls {
                    Some(config) => match ServerConnection::new(config.clone()) {
                        Ok(session) => ConnIo::tls(stream, session),
                        Err(err) => {
                            eprintln!("入站 TLS 会话创建失败，连接已关闭：{err}");
                            continue;
                        }
                    },
                    None => ConnIo::plain(stream),
                };
                clients.push(Client {
                    io,
                    phase: Phase::Reading {
                        buf: Vec::with_capacity(4096),
                        header_end: None,
                        content_length: 0,
                    },
                    last_active: Instant::now(),
                    accepted_at: Instant::now(),
                    peer: addr,
                    dead: false,
                    csp: csp.to_string(),
                });
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                eprintln!("接受连接失败：{err}");
                return;
            }
        }
    }
}

/// 请求泵的参数组：装配根注入的共享只读服务句柄 ＋ 每 tick 的活跃 turn 计数。
///
/// 分组只为把泵函数参数个数收在 clippy 默认阈值（7）内，不引入新状态；生命周期
/// 与调用帧同长（`&'a`），不跨 tick 持有。
struct PumpContext<'a> {
    turn_conn: &'a Arc<Mutex<Connection>>,
    actor: &'a Actor,
    security: &'a ServeSecurity,
    workspace_root: Option<&'a Path>,
    /// 活跃 turn 槽位（原子；见 `serve_loop` 的创建处）。
    active_turns: &'a Arc<AtomicUsize>,
    /// 附件暂存（T463／ADR-128；请求线程与 turn worker 共享）。
    attachments: &'a Arc<Mutex<whcode_web::attachments::AttachmentStash>>,
}

/// 推进单个连接：按阶段读（请求/WS 帧）与写（响应/出站队列）各尽力一次。
fn pump_client(
    client: &mut Client,
    state: &mut BroadcastState,
    conn: Option<&mut Connection>,
    pumps: &PumpContext<'_>,
    progressed: &mut bool,
) {
    if client.dead {
        return;
    }
    if matches!(&client.phase, Phase::TurnPending { .. }) {
        // 增量排水与完成收敛在服务循环层统一做（需访问全部客户端做广播/收敛）。
        return;
    }
    if matches!(&client.phase, Phase::Reading { .. }) {
        pump_reading(client, conn, pumps, state, progressed);
        return;
    }
    if matches!(&client.phase, Phase::Subscriber { .. }) {
        pump_subscriber(client, state, progressed);
        return;
    }
    if matches!(&client.phase, Phase::Writing { .. }) {
        pump_writing(client, state, progressed);
        return;
    }
    pump_closing(client, progressed);
}

/// HTTP 请求读取泵：非阻塞读 + 有界累积 + 完整性判定；完成后路由。
fn pump_reading(
    client: &mut Client,
    conn: Option<&mut Connection>,
    pumps: &PumpContext<'_>,
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    read_request_bytes(client, progressed);
    if client.dead {
        return;
    }
    // 空闲超时之外还有总时限：每 4 秒发一字节即可让空闲计时永不触发，
    // 慢连接会无限占用连接槽（slowloris，NFR-215）。
    let reading_deadline = if client.io.is_handshaking() {
        TLS_HANDSHAKE_DEADLINE
    } else {
        REQUEST_READ_DEADLINE
    };
    if client.last_active.elapsed() >= REQUEST_IDLE_TIMEOUT
        || client.accepted_at.elapsed() >= reading_deadline
    {
        // TLS 握手沿用同一空闲上限（ADR-040 决策 3）：握手未完成时还没有 HTTPS 明文
        // 通道，回 400 无意义，直接关闭；握手完成后保持既有 400 语义。
        if client.io.is_handshaking() {
            client.dead = true;
            return;
        }
        let reply = Reply::plain(HttpResponse::text(400, "bad request"));
        enter_writing(client, &reply, None);
        return;
    }
    let outcome = {
        let Phase::Reading {
            buf,
            header_end,
            content_length,
        } = &mut client.phase
        else {
            return;
        };
        let total_limit =
            security::message_limit_for_path(request_path_prefix(buf)) + REQUEST_HEADER_CAP;
        judge_request(buf, header_end, content_length, total_limit)
    };
    match outcome {
        RequestOutcome::Pending => {}
        RequestOutcome::Oversize => {
            let reply = Reply::plain(HttpResponse::text(400, "bad request"));
            enter_writing(client, &reply, None);
        }
        RequestOutcome::Complete(raw) => {
            let reply = match conn {
                Some(conn) => respond(
                    conn,
                    pumps.turn_conn,
                    &raw,
                    pumps.actor,
                    pumps.security,
                    pumps.workspace_root,
                    pumps.active_turns,
                    Some(pumps.attachments),
                ),
                None => busy_or_static(&raw, pumps.security, pumps.actor),
            };
            route_reply(client, reply, state);
        }
    }
}

/// 请求完整性判定结果（把判定与副作用分开，避免阶段借用纠缠）。
enum RequestOutcome {
    /// 还没读齐，等下一个 tick。
    Pending,
    /// 超过请求上限 → 400。
    Oversize,
    /// 完整请求字节。
    Complete(Vec<u8>),
}

/// 判定请求是否完整（纯函数：读循环与请求泵共用同一判据）。
///
/// 上限判定先于完整性判定；总长加法一律饱和，绝不因 `usize` 回绕把越限请求
/// 误判为完整（安全审计 2026-12-20）。
fn judge_request(
    buf: &mut Vec<u8>,
    header_end: &mut Option<usize>,
    content_length: &mut usize,
    total_limit: usize,
) -> RequestOutcome {
    if buf.len() > total_limit {
        return RequestOutcome::Oversize;
    }
    if header_end.is_none()
        && let Some(position) = find_subsequence(buf, b"\r\n\r\n")
    {
        *header_end = Some(position);
        *content_length = header_content_length(&buf[..position]);
    }
    match *header_end {
        // 声明的总长本身越限 → 直接 400。
        Some(end) if end.saturating_add(4).saturating_add(*content_length) > total_limit => {
            RequestOutcome::Oversize
        }
        Some(end) if buf.len() >= end.saturating_add(4).saturating_add(*content_length) => {
            RequestOutcome::Complete(std::mem::take(buf))
        }
        _ => RequestOutcome::Pending,
    }
}

/// 非阻塞读尽当前可读字节（有界累积在 [`Phase::Reading`] 的 buf 中）。
/// 从缓冲中的请求行取路径（未读齐请求行时返回空串＝按默认上限）。
///
/// 只读第一行，不做完整 HTTP 解析——用于在读取阶段选择请求体上限
/// （T463／ADR-128 §2.5：仅附件上传路由放宽）。
fn request_path_prefix(buf: &[u8]) -> &str {
    let end = buf
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap_or(buf.len());
    let line = std::str::from_utf8(&buf[..end]).unwrap_or("");
    let mut parts = line.split_whitespace();
    let _method = parts.next();
    parts.next().unwrap_or("")
}

/// 非阻塞读尽当前可读字节（有界累积在 [`Phase::Reading`] 的 buf 中）。
fn read_request_bytes(client: &mut Client, progressed: &mut bool) {
    let mut chunk = [0u8; 4096];
    loop {
        match client.io.read_plain(&mut chunk) {
            Ok(0) => {
                // 对端关闭：半途请求无法也不必响应（原实现读到 EOF 同样失败）。
                client.dead = true;
                return;
            }
            Ok(n) => {
                *progressed = true;
                client.last_active = Instant::now();
                // 上限必须在循环内即时生效：只在 WouldBlock 后判定的话，
                // 持续压满套接字缓冲的发送方能让 buf 无界增长（NFR-215）。
                let over_limit = if let Phase::Reading { buf, .. } = &mut client.phase {
                    buf.extend_from_slice(&chunk[..n]);
                    buf.len()
                        > security::message_limit_for_path(request_path_prefix(buf))
                            + REQUEST_HEADER_CAP
                } else {
                    false
                };
                if over_limit {
                    return;
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                report_tls_failure(client, &err);
                client.dead = true;
                return;
            }
        }
    }
}

/// 打印 TLS 协议层失败原因（不含密钥/证书正文），并保留明文 socket 错误的既有静默语义。
fn report_tls_failure(client: &Client, err: &std::io::Error) {
    if err.kind() != ErrorKind::InvalidData {
        return;
    }
    let peer = client
        .io
        .peer_addr()
        .map_or_else(|_| "未知地址".to_string(), |addr| addr.to_string());
    eprintln!("TLS 连接 {peer} 握手或解密失败，已关闭：{err}");
}

/// 路由响应：普通 HTTP → 写完即断（`connection: close` 不变）；WS 101 → 注册为
/// 订阅者并保持连接；注册被拒（超订阅者上限）→ 握手 + 1013 关闭帧后断开（显式拒绝）。
fn route_reply(client: &mut Client, reply: Reply, state: &mut BroadcastState) {
    if let Some(pending) = reply.turn_pending {
        // ADR-058：连接转入 TurnPending——响应待写，增量在服务循环层排水广播。
        client.phase = Phase::TurnPending {
            session: pending.session,
            request_id: pending.request_id,
            progress: pending.progress,
            done: pending.done,
            worker: pending.worker,
            dropped: pending.dropped,
        };
        client.last_active = Instant::now();
        return;
    }
    if !reply.ws_upgrade {
        enter_writing(client, &reply, None);
        return;
    }
    match state.register() {
        Ok(id) => enter_writing(client, &reply, Some(id)),
        Err(_) => {
            let mut bytes = render_response(&reply.response, &client.csp);
            bytes.extend_from_slice(&close_frame(CLOSE_TRY_AGAIN_LATER));
            enter_writing_bytes(client, bytes, None);
        }
    }
}

/// 进入响应写出阶段（`pos: 0`；写停滞计时从此刻起）。
fn enter_writing(client: &mut Client, reply: &Reply, become_subscriber: Option<ClientId>) {
    let bytes = render_response(&reply.response, &client.csp);
    enter_writing_bytes(client, bytes, become_subscriber);
}

fn enter_writing_bytes(client: &mut Client, buf: Vec<u8>, become_subscriber: Option<ClientId>) {
    client.phase = Phase::Writing {
        buf,
        pos: 0,
        become_subscriber,
    };
    client.last_active = Instant::now();
}

/// 响应写出泵：非阻塞写，PartialWrite 留待下个 tick；写完按语义转移或关闭。
fn pump_writing(client: &mut Client, state: &mut BroadcastState, progressed: &mut bool) {
    if client.last_active.elapsed() >= WRITE_STALL_TIMEOUT {
        // 对端不读：放弃。已注册但握手未写完的订阅者必须注销（注册发生在写出前）。
        if let Phase::Writing {
            become_subscriber: Some(id),
            ..
        } = &client.phase
        {
            state.unregister(*id);
        }
        client.dead = true;
        return;
    }
    let (mut buf, mut pos, become_subscriber) = match &mut client.phase {
        Phase::Writing {
            buf,
            pos,
            become_subscriber,
        } => (std::mem::take(buf), *pos, *become_subscriber),
        _ => return,
    };
    while pos < buf.len() {
        match client.io.write_plain(&buf[pos..]) {
            Ok(0) => break,
            Ok(n) => {
                pos += n;
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                if let Some(id) = become_subscriber {
                    state.unregister(id);
                }
                client.dead = true;
                return;
            }
        }
    }
    if pos >= buf.len() {
        // TLS 下“接受明文字节”不等于“已发送”：仍有暂存明文或待写密文时保持本阶段，
        // 下一 tick 继续刷出（写停滞上限照旧生效）。
        if pending_after_flush(client, progressed) {
            if let Phase::Writing { buf: slot, pos, .. } = &mut client.phase {
                slot.clear();
                *pos = 0;
            }
            return;
        }
        match become_subscriber {
            Some(id) => {
                client.phase = Phase::Subscriber {
                    id,
                    input: Vec::new(),
                    out: None,
                };
            }
            None => client.dead = true,
        }
    } else {
        buf.drain(..pos);
        if let Phase::Writing { buf: slot, .. } = &mut client.phase {
            *slot = buf;
        }
    }
}

/// 尽力刷出待写字节；返回 `true` 表示仍有未送达字节（调用方不得结束阶段）。
///
/// 明文连接恒为 `false`（无 TLS 缓冲），因此既有明文语义不变。刷出有进展时刷新
/// `last_active`，避免“慢但对端仍在读”的连接被写停滞上限误杀。
fn pending_after_flush(client: &mut Client, progressed: &mut bool) -> bool {
    match client.io.flush_written() {
        Ok(written) => {
            if written > 0 {
                *progressed = true;
                client.last_active = Instant::now();
            }
        }
        Err(_) => {
            client.dead = true;
            return true;
        }
    }
    client.io.has_pending_output()
}

/// 收尾写出泵（错误响应/关闭帧）：写完即断；停滞超 [`WRITE_STALL_TIMEOUT`] 断开。
fn pump_closing(client: &mut Client, progressed: &mut bool) {
    if client.last_active.elapsed() >= WRITE_STALL_TIMEOUT {
        client.dead = true;
        return;
    }
    let (mut buf, mut pos) = match &mut client.phase {
        Phase::Closing { buf, pos } => (std::mem::take(buf), *pos),
        _ => return,
    };
    while pos < buf.len() {
        match client.io.write_plain(&buf[pos..]) {
            Ok(0) => break,
            Ok(n) => {
                pos += n;
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                client.dead = true;
                return;
            }
        }
    }
    if pos >= buf.len() {
        // TLS 待写密文未送达时不提前断开（否则关闭帧会被截断）。
        if pending_after_flush(client, progressed) {
            if let Phase::Closing { buf: slot, pos, .. } = &mut client.phase {
                slot.clear();
                *pos = 0;
            }
            return;
        }
        client.dead = true;
    } else {
        buf.drain(..pos);
        if let Phase::Closing { buf: slot, .. } = &mut client.phase {
            *slot = buf;
        }
    }
}

/// 订阅者泵：读入站帧（ping→pong、close→注销、超限/分片/非文本→只断该客户端）
/// 并写出站队列。
fn pump_subscriber(client: &mut Client, state: &mut BroadcastState, progressed: &mut bool) {
    let id = match &client.phase {
        Phase::Subscriber { id, .. } => *id,
        _ => return,
    };
    read_subscriber_bytes(client, state, progressed);
    if !client.dead {
        write_subscriber_queue(client, state, id, progressed);
    }
}

/// 订阅者入站读取：非阻塞读 + 逐块消化完整帧（入站缓冲不随流水帧无界增长）。
fn read_subscriber_bytes(client: &mut Client, state: &mut BroadcastState, progressed: &mut bool) {
    let id = match &client.phase {
        Phase::Subscriber { id, .. } => *id,
        _ => return,
    };
    let mut chunk = [0u8; 4096];
    loop {
        match client.io.read_plain(&mut chunk) {
            Ok(0) => {
                client.dead = true; // 对端关闭
                return;
            }
            Ok(n) => {
                *progressed = true;
                client.last_active = Instant::now();
                if let Phase::Subscriber { input, .. } = &mut client.phase {
                    input.extend_from_slice(&chunk[..n]);
                }
                process_ws_frames(client, state, id);
                if client.dead {
                    return;
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                report_tls_failure(client, &err);
                client.dead = true;
                return;
            }
        }
    }
}

/// WS 帧头（客户端→服务端；连接管理属本模块——`whcode-web::ws` 只做字节变换）。
struct WsFrameHeader {
    fin: bool,
    opcode: u8,
    masked: bool,
    payload_len: usize,
    header_len: usize,
}

/// 单帧解析结论。
enum WsDecision {
    /// 头未齐或载荷未齐：攒帧，等下一个 tick。
    Wait,
    /// 拒绝（附关闭码）：只断该客户端。
    Reject(u16),
    /// 一帧完整字节与帧头。
    Frame(WsFrameHeader, Vec<u8>),
}

/// 帧头解析结果。
enum WsHeader {
    NeedMore,
    /// 声明载荷超过 `MAX_MESSAGE_BYTES`：不等后续字节，立即拒绝（§10.2）。
    Oversize,
    Ready(WsFrameHeader),
}

/// 解析帧头（前 2/4/10 字节）；64 位长度立即按上限判定，避免为巨帧攒缓冲。
fn parse_ws_header(bytes: &[u8]) -> WsHeader {
    if bytes.len() < 2 {
        return WsHeader::NeedMore;
    }
    let fin = bytes[0] & 0x80 != 0;
    let opcode = bytes[0] & 0x0F;
    let masked = bytes[1] & 0x80 != 0;
    let mut header_len = 2usize;
    let payload_len = match (bytes[1] & 0x7F) as usize {
        126 => {
            if bytes.len() < 4 {
                return WsHeader::NeedMore;
            }
            header_len = 4;
            u16::from_be_bytes([bytes[2], bytes[3]]) as usize
        }
        127 => {
            if bytes.len() < 10 {
                return WsHeader::NeedMore;
            }
            header_len = 10;
            let declared = u64::from_be_bytes([
                bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
            ]);
            if declared > security::MAX_MESSAGE_BYTES as u64 {
                return WsHeader::Oversize;
            }
            declared as usize
        }
        len7 => len7,
    };
    if payload_len > security::MAX_MESSAGE_BYTES {
        return WsHeader::Oversize;
    }
    WsHeader::Ready(WsFrameHeader {
        fin,
        opcode,
        masked,
        payload_len,
        header_len,
    })
}

/// 逐帧消化入站缓冲：攒齐一帧处理一帧（增量解析）。
fn process_ws_frames(client: &mut Client, state: &mut BroadcastState, id: ClientId) {
    loop {
        if client.dead {
            return;
        }
        let decision = {
            let Phase::Subscriber { input, .. } = &mut client.phase else {
                return;
            };
            match parse_ws_header(input) {
                WsHeader::NeedMore => {
                    if input.len() > WS_INPUT_CAP {
                        // 纵深防御：合法流的部分帧不会触及该上限（单帧超限在头部即拒）。
                        WsDecision::Reject(CLOSE_MESSAGE_TOO_BIG)
                    } else {
                        WsDecision::Wait
                    }
                }
                WsHeader::Oversize => WsDecision::Reject(CLOSE_MESSAGE_TOO_BIG),
                WsHeader::Ready(header) => {
                    let total =
                        header.header_len + usize::from(header.masked) * 4 + header.payload_len;
                    if input.len() < total {
                        WsDecision::Wait
                    } else {
                        let frame: Vec<u8> = input.drain(..total).collect();
                        WsDecision::Frame(header, frame)
                    }
                }
            }
        };
        match decision {
            WsDecision::Wait => return,
            WsDecision::Reject(code) => {
                reject_subscriber(client, state, id, code);
                return;
            }
            WsDecision::Frame(header, frame) => {
                handle_client_frame(client, state, id, &header, &frame);
            }
        }
    }
}

/// 处理一帧：控制帧（ping/close）与文本帧；非文本/分片/未掩码 → 拒绝（语义与
/// `decode_client_frame` 一致，只断该客户端——Check 209）。
fn handle_client_frame(
    client: &mut Client,
    state: &mut BroadcastState,
    id: ClientId,
    header: &WsFrameHeader,
    frame: &[u8],
) {
    match header.opcode {
        0x8 => {
            // close：注销并回正常关闭帧（Closing 写完即断）。
            state.unregister(id);
            let buf = close_frame(CLOSE_NORMAL);
            client.phase = Phase::Closing { buf, pos: 0 };
            client.last_active = Instant::now();
        }
        0x9 => {
            // ping → pong（控制帧必须不分片且 ≤ 125 字节，RFC 6455 §5.5）。
            if !header.fin || !header.masked || header.payload_len > CONTROL_PAYLOAD_MAX {
                reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR);
                return;
            }
            let payload = unmask(header, frame);
            let mut pong = Vec::with_capacity(payload.len() + 2);
            pong.push(0x8A);
            pong.push(payload.len() as u8);
            pong.extend_from_slice(&payload);
            if let Some(queue) = state.queue_mut(id)
                && queue.push(pong) == PushResult::Overflowed
            {
                client.dead = true; // reap 统一注销
            }
        }
        0xA => {
            // pong：忽略（心跳回执，无状态）。
        }
        _ => {
            // 数据帧：文本、无分片、掩码语义与 decode_client_frame 一致。
            // v1 事件广播是单向流；唯一被消费的客户端文本是投影 resync（T439）：
            // 登记到该订阅者待处理槽（每订阅者一条，tick 内应答）。
            if !header.fin {
                // 分片不支持（M6 口径），拒绝语义不变。
                reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR);
                return;
            }
            match ws::decode_client_frame(frame, security::MAX_MESSAGE_BYTES) {
                Ok(text) => match parse_projection_resync(&text) {
                    Ok(Some(request)) => {
                        state.request_resync(id, request);
                    }
                    Ok(None) => {}
                    Err(reason) => {
                        let payload = serde_json::json!({
                            "type": "projection.error",
                            "reason": reason,
                            "message": "resync 请求字段非法（session 必填；epoch／seq 成对）",
                        })
                        .to_string();
                        match state.push_text(id, &payload) {
                            Ok(true) => client.dead = true,
                            Ok(false) => {}
                            Err(err) => eprintln!("投影请求错误帧超限：{err}"),
                        }
                    }
                },
                Err(_) => reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR),
            }
        }
    }
}

/// 提取并去掩码的帧载荷（frame 已含完整头 + 掩码 + 载荷）。
fn unmask(header: &WsFrameHeader, frame: &[u8]) -> Vec<u8> {
    let mask_start = header.header_len;
    let payload_start = mask_start + 4;
    let mask = &frame[mask_start..payload_start];
    frame[payload_start..]
        .iter()
        .enumerate()
        .map(|(index, byte)| byte ^ mask[index % 4])
        .collect()
}

/// 拒绝订阅者：注销 + 尽力发送关闭帧后断开（只断该客户端，不影响他人）。
fn reject_subscriber(client: &mut Client, state: &mut BroadcastState, id: ClientId, code: u16) {
    state.unregister(id);
    let buf = close_frame(code);
    client.phase = Phase::Closing { buf, pos: 0 };
    client.last_active = Instant::now();
}

/// 订阅者出站写出：先写上一帧残余（PartialWrite），再从队列续弹；
/// 每帧写尽或 WouldBlock 为止（队列深度因此保持浅——Check 199 的时延保证落点）。
fn write_subscriber_queue(
    client: &mut Client,
    state: &mut BroadcastState,
    id: ClientId,
    progressed: &mut bool,
) {
    let mut pending = match &mut client.phase {
        Phase::Subscriber { out, .. } => out.take().unwrap_or_default(),
        _ => return,
    };
    loop {
        if pending.is_empty()
            && let Some(frame) = state.queue_mut(id).and_then(|queue| queue.pop())
        {
            pending = frame;
        }
        if pending.is_empty() {
            break;
        }
        match client.io.write_plain(&pending) {
            Ok(0) => break,
            Ok(n) => {
                pending.drain(..n);
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                client.dead = true; // reap 统一注销（socket RAII）
                break;
            }
        }
    }
    if let Phase::Subscriber { out, .. } = &mut client.phase {
        *out = (!pending.is_empty()).then_some(pending);
    }
}

/// 广播后即时刷新所有订阅者出站队列（正常客户端当帧送达；慢客户端队列抬升，
/// 涨满即被断——Check 199 的“断开慢者不停别人”落点）。
fn flush_queues(clients: &mut [Client], state: &mut BroadcastState, progressed: &mut bool) {
    for client in clients.iter_mut() {
        if client.dead {
            continue;
        }
        let id = match &client.phase {
            Phase::Subscriber { id, .. } => *id,
            _ => continue,
        };
        write_subscriber_queue(client, state, id, progressed);
    }
}

/// 回收死连接（socket RAII：移除即关闭；订阅者移除即注销——重复注销幂等）。
fn reap(clients: &mut Vec<Client>, state: &mut BroadcastState) {
    for client in clients.iter_mut().filter(|client| client.dead) {
        if let Phase::Subscriber { id, .. } = &client.phase {
            state.unregister(*id);
        }
        // 断开前尽力送出已交给 TLS 的字节（关闭帧不得被静默丢弃）；错误可忽略——
        // 连接本就要关闭，失败不影响其他客户端。
        let _ = client.io.flush();
    }
    clients.retain(|client| !client.dead);
}

/// 服务端→客户端关闭帧（不掩码；2 字节状态码）。
fn close_frame(code: u16) -> Vec<u8> {
    vec![0x88, 0x02, (code >> 8) as u8, (code & 0xFF) as u8]
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 从请求头提取 `Content-Length`（缺失或非法按 0——本服务只消费 GET）。
fn header_content_length(headers: &[u8]) -> usize {
    let text = String::from_utf8_lossy(headers);
    text.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0)
}

/// 认证与 Origin 前置守卫（ADR-022／ADR-023）：turn 拦截，以及 turn 期间仍可达的
/// 取消与 WS 握手，都必须先过这里——它们会写库或消耗凭据，而
/// `api::handle_request_with_llm` 的守卫在路由内部，覆盖不到 serve 层提前分流的路径。
fn check_request_guards(
    security: &ServeSecurity,
    request: &api::HttpRequest,
) -> Result<(), WhError> {
    security::check_auth(
        security.auth_enabled,
        security.token.as_deref(),
        request.header("authorization"),
    )?;
    let origins: Vec<&str> = security.origins.iter().map(String::as_str).collect();
    security::check_origin(&origins, request.header("origin"))
}

/// turn 繁忙的统一响应（ADR-058 §2.3）：503 ＋ 标准错误信封（`backpressure`，
/// `retryable = true`）＋ `Retry-After`。
///
/// 不用 `invalid_state`：同一错误码在 HTTP 面不能既映射 400 又映射 503，按码分派
/// 的客户端会产生歧义（评审异议 1）。
fn busy_response() -> HttpResponse {
    let error = WhError::backpressure(
        "turn 并发已满（上限 2）：请稍后重试，或用 POST /api/llm/cancel 取消进行中的 turn",
    );
    let mut response = api::error_response(&error);
    response
        .headers
        .push(("retry-after".to_string(), "1".to_string()));
    response
}

/// 路由一个请求：静态资产（GET，路由前剥离查询串）→ `/api/*`（handle_request，
/// ADR-022 Origin 语义）。
///
/// 写请求的 `commandId` 幂等（T439／FR-810）在此收口：命中台账直接回放原响应，
/// 未命中则路由，成功后记账；失败不记账（允许同 ID 重试）。非 JSON 体与无
/// `commandId` 的请求保持原语义。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文（连接、turn 连接、原始请求、主体、安全、工作区、在途计数、附件）；收敛为结构体属独立重构，且与 respond_dispatch 同形"
)]
fn respond(
    conn: &mut Connection,
    turn_conn: &Arc<Mutex<Connection>>,
    raw: &[u8],
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
) -> Reply {
    let request = match api::parse_request(raw) {
        Ok(request) => request,
        Err(_) => return Reply::plain(HttpResponse::text(400, "bad request")),
    };
    // Host 头先行（DNS rebinding 防线，2026-12-20 安全审计）：rebinding 后的请求
    // 对浏览器是同源、不带 Origin，只有攻击者域名的 Host 能识别；静态资源同样校验。
    if let Err(error) = security::check_host(&security.hosts, request.header("host")) {
        return Reply::plain(api::error_response(&error));
    }
    let command_id = if request.method == Method::Post {
        match api::request_command_id(&request.body) {
            Ok(value) => value,
            Err(error) => return Reply::plain(api::error_response(&error)),
        }
    } else {
        None
    };
    // 台账是跨客户端共享的：命中回放前必须先过认证与 Origin，否则未认证方可凭
    // 已知 `commandId` 读到他人响应（2026-12-20 安全审计）。
    if command_id.is_some()
        && let Err(error) = check_request_guards(security, &request)
    {
        return Reply::plain(api::error_response(&error));
    }
    if let Some(command_id) = command_id.as_deref() {
        let ledger = security
            .dedup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = ledger.get(command_id) {
            return Reply::plain(cached.clone());
        }
    }
    let reply = respond_dispatch(
        conn,
        turn_conn,
        &request,
        actor,
        security,
        workspace_root,
        active_turns,
        attachments,
    );
    // turn 工作线程路径的 `response` 字段未使用（完成信封由 worker 产出），
    // 不得把它记进台账——否则同 ID 重放会拿到空 200 而不是原始结果。
    if let Some(command_id) = command_id.as_deref()
        && reply.turn_pending.is_none()
        && (200..300).contains(&reply.response.status)
    {
        security
            .dedup
            .lock_or_recover()
            .record(command_id, reply.response.clone());
    }
    reply
}

/// 路由实现（不含幂等台账；`respond` 已解析请求）。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文；收敛为结构体属独立重构，且与 respond 同形"
)]
fn respond_dispatch(
    conn: &mut Connection,
    turn_conn: &Arc<Mutex<Connection>>,
    request: &api::HttpRequest,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
) -> Reply {
    // 审批面（T257／FR-745）：认证与 Origin 先行，随后直接应答（不触库）。
    let route_path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if route_path == "/api/approvals/pending" || route_path == "/api/approvals/decide" {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_route(request, security) {
            return reply;
        }
    }
    // 审批规则设置面（T259／FR-751）：触库路由，turn 期间由 busy 兜底 503。
    if route_path.starts_with("/api/approvals/rules") {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_rules_route(conn, actor, request) {
            return reply;
        }
    }
    // B4 高级面板（T258／T259、FR-749／FR-750）：只读、触库路由，turn 期间 503。
    if matches!(route_path, "/api/skills" | "/api/mcp" | "/api/subagents") {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = panels_route(conn, actor, workspace_root, request) {
            return reply;
        }
    }
    // 中途投喂（z.A.002／FR-808，ADR-100）：turn 运行期间前端把新输入投喂进该会话队列。
    // 认证与 Origin 先行（与 turn 同口径）；不触库，取会话活跃 turn 的队列并 send。
    // 队列满／空文本→背压拒绝；该会话无活跃 turn→拒绝（不把它当新 turn 的起点）。
    if request.method == Method::Post && route_path == "/api/chat/steer" {
        if let Err(error) = check_request_guards(security, request) {
            return Reply::plain(api::error_response(&error));
        }
        return steer_route(security, request);
    }
    // 认证与 Origin 必须先于 turn 拦截（P0 安全修复，ADR-023）：拦截分支会写库并消耗
    // LLM 凭据，而 `api::handle_request_with_llm` 的守卫在其路由内部——不前置就存在
    // “启用认证仍能触发 turn”的绕过。判据与 api 路由同源、错误信封同一（不自造文案），
    // 不放宽任何默认值（docs/guides/web-deployment-security.md §4.1 口径）。
    let is_llm_run =
        request.method == Method::Post && request.path.split('?').next() == Some("/api/llm/run");
    if is_llm_run && let Err(error) = check_request_guards(security, request) {
        return Reply::plain(api::error_response(&error));
    }
    // turn 工作线程拦截（ADR-058）：LLM 已接线时把 turn 移出循环线程执行——
    // 解析/校验失败与未接线照旧走 api 路由（同一错误信封，不重复实现）；
    // 并发上限满 → 显式 503（不排队、不 burst）。
    if is_llm_run && security.llm.registry.is_some() {
        match turn_intercept(
            turn_conn,
            actor,
            security,
            workspace_root,
            request,
            active_turns,
            attachments,
            &security.steer,
        ) {
            TurnIntercept::Pending(reply) => return reply,
            TurnIntercept::Busy(response) => return Reply::plain(response),
            TurnIntercept::Command(reply) => return reply,
            TurnIntercept::Passthrough => {}
        }
    }
    if request.method == Method::Get {
        // 首页可带查询串（`/?session=S-DEMO-1`）：静态路由只看路径部分。
        let path = request
            .path
            .split('?')
            .next()
            .unwrap_or(request.path.as_str());
        // 首页服务端直出：注入只读会话快照（无 JS 时 `<noscript>` 可见，FR-618）。
        // 启用认证时不注入数据：业务数据只经认证后的 `/api/*`（ADR-022）。
        if path == "/" || path == "/index.html" {
            return Reply::plain(index_response(conn, actor, security));
        }
        // 设置页服务端直出（T190）：先于 `static_asset` 处理，把只读状态摘要注入
        // `<noscript>`（无 JS 时可见，FR-618／Check 286）。
        if path == "/settings/certs" {
            return Reply::plain(settings_response(security));
        }
        // 对话页服务端直出（T251/FR-742）：历史尾部注入（认证启用时不注入数据）。
        if path == "/chat" {
            return Reply::plain(chat_response(conn, actor, security, request.path.as_str()));
        }
        if let Some((content_type, body)) = assets::static_asset(path) {
            return Reply::plain(HttpResponse {
                status: 200,
                headers: vec![("content-type".to_string(), content_type.to_string())],
                body: body.to_vec(),
            });
        }
    }
    let is_ws = request.path == "/ws";
    let origins: Vec<&str> = security.origins.iter().map(String::as_str).collect();
    // 三档能力等级（FR-702、Check 101）：只注入声明，不在请求路径启动子进程。
    let runtime_inventory = serde_json::to_value(crate::runtimes::inventory(false))
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()));
    // 证书设置面（T190）：装配根持有路径与探针，Web 层只经 trait 使用（ADR-031 边界）。
    let cert_context = security.certs.as_ref().map(|certs| api::CertApiContext {
        paths: &certs.paths,
        probe: &certs.probe,
        restart_required: &certs.restart_required,
        listen: certs
            .listen
            .map(|addr| (addr.ip().to_string(), addr.port())),
    });
    // FR-625 语言链由装配根在启动时解析（`ServeSecurity::default_locale`）；
    // Web 的 `?locale=` 与 Accept-Language 在该默认值之上显式覆盖。
    // LLM 调用上下文（T167）：剖面注册表在启动时解析；请求路径不读取环境变量。
    let llm_context = security.llm.context();
    // 附件暂存（T463）：`None` = 通道未接线（测试与无附件场景），上传与带附件的 run 显式拒绝。
    let mut stash =
        attachments.map(|stash| stash.lock().unwrap_or_else(|poison| poison.into_inner()));
    let response = api::handle_request_with_llm(
        conn,
        security.auth_enabled,
        security.token.as_deref(),
        &origins,
        request,
        actor,
        Some(&runtime_inventory),
        &security.default_locale,
        cert_context.as_ref(),
        Some(&llm_context),
        workspace_root,
        stash.as_deref_mut(),
    );
    Reply {
        ws_upgrade: is_ws && response.status == 101,
        response,
        turn_pending: None,
    }
}

/// 对话页服务端直出（T251/FR-742）：历史尾部注入 `<main>` 标记位置（HTML 转义、
/// 无 JS 可读）；认证启用时不注入数据（与首页同口径，ADR-022）。会话缺省取
/// 首个会话（与会话视图选中语义一致）；无会话则空态。发送经 chat.js 渐进增强。
fn chat_response(
    conn: &Connection,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    path_with_query: &str,
) -> HttpResponse {
    if security.auth_enabled {
        return HttpResponse {
            status: 200,
            headers: vec![(
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            )],
            body: assets::render_chat_auth_required(&security.default_theme).into_bytes(),
        };
    }
    let query = path_with_query.split('?').nth(1).unwrap_or("");
    let requested = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("session="))
        .unwrap_or("");
    let session = if requested.is_empty() {
        whcode_app::session::list_sessions(conn, &DefaultPolicy, actor, false, 1)
            .ok()
            .and_then(|rows| rows.into_iter().next())
            .map(|row| row.id)
            .unwrap_or_default()
    } else {
        requested.to_string()
    };
    let history_html = if session.is_empty() {
        "<p>暂无会话：请先在会话页创建（<a href=\"/\">返回</a>）。</p>".to_string()
    } else {
        match whcode_app::llm::conversation_tail(
            conn,
            &DefaultPolicy,
            actor,
            &session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
        ) {
            Ok(entries) => {
                let mut html = format!(
                    "<p><strong>会话 {}</strong>（最近 {} 条，历史读取有界）</p>",
                    assets::escape_html(&session),
                    entries.len()
                );
                for entry in &entries {
                    html.push_str(&format!(
                        "<p data-role=\"entry\"><strong>[{}]</strong> {}</p>",
                        assets::escape_html(&entry.role),
                        assets::escape_html(&entry.content),
                    ));
                }
                html
            }
            Err(err) => format!(
                "<p>历史读取失败：{}（错误可见，不静默为空）</p>",
                assets::escape_html(&err.to_string())
            ),
        }
    };
    HttpResponse {
        status: 200,
        headers: vec![(
            "content-type".to_string(),
            "text/html; charset=utf-8".to_string(),
        )],
        body: assets::with_direction(
            assets::render_chat(&history_html, &security.default_theme),
            &security.default_locale,
        )
        .into_bytes(),
    }
}

/// 首页首屏只读快照的会话上限（HTML 直出需守住 DOM 预算，比 TUI/GUI 的 200 更小）。
const INITIAL_SESSION_LIMIT: usize = 50;

/// turn 工作线程拦截结果（ADR-058）：`Pending`＝已 spawn（连接转 TurnPending）；
/// `Busy`＝并发上限满（显式 503，不排队不 burst）；`Passthrough`＝解析失败或
/// spawn 失败，交回 api 路由（同步 burst 语义，行为正确仅无直播）。
enum TurnIntercept {
    Pending(Reply),
    Busy(HttpResponse),
    /// 非文本提交意图（z.A.001／FR-810）：Goal 命令面、压缩、副会话——不启动 turn。
    Command(Reply),
    Passthrough,
}

/// 并发上限：同时活跃 turn 工作线程（ADR-058 §2.2；超限显式拒绝不排队）。
const MAX_ACTIVE_TURNS: usize = 2;
/// 每 tick 排水的增量帧上限（＝出站队列容量：整批入队不溢出，Check 199 口径）。
const TURN_DELTA_DRAIN_PER_TICK: usize = 64;
/// 增量回传通道容量（有损：满即丢并计数，见 `TurnPendingReply::dropped`）。
const TURN_PROGRESS_CAPACITY: usize = 64;

/// turn 工作线程拦截（ADR-058 §2.2）：解析并构造 turn 请求 → 原子占用槽位 →
/// spawn 工作线程（增量经有损通道回传、完成经 mpsc 保证送达）；解析失败 →
/// Passthrough（api 路由给出同一错误信封）；槽位已满 → 503 `backpressure`（不排队）；
/// 中途投喂端点（z.A.002／FR-808，ADR-100）：把前端在 turn 运行中提交的文本投喂进该
/// 会话的活跃 turn 队列。语义：空文本／队列已满→背压拒绝（不阻塞、不丢已有）；
/// 该会话无活跃 turn→拒绝（不是把投喂当新 turn 的起点）。错误信封与 api 路由同源。
fn steer_route(security: &ServeSecurity, request: &api::HttpRequest) -> Reply {
    let empty_error = WhError::invalid_state("投喂请求体非法");
    let Ok(body) = api::json_body(request) else {
        return Reply::plain(api::error_response(&empty_error));
    };
    let Some(session) = body
        .get("session")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return Reply::plain(api::error_response(&WhError::invalid_state(
            "投喂请求缺少会话标识",
        )));
    };
    let text = body
        .get("text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let Some(handle) = security.steer.handle(session) else {
        return Reply::plain(api::error_response(&WhError::invalid_state(
            "该会话没有进行中的 turn",
        )));
    };
    match handle.send(text) {
        Ok(()) => Reply::plain(HttpResponse {
            status: 200,
            headers: vec![("content-type".to_string(), "application/json".to_string())],
            body: br#"{"ok":true}"#.to_vec(),
        }),
        Err(error) => Reply::plain(api::error_response(&error)),
    }
}

/// 意图分派（z.A.001／FR-810）：非文本提交意图不启动 turn，按 4.2.0 同源
/// 原语执行——Goal 命令面（设目标／恢复目标）、手动压缩、选区副会话，逐意图返回
/// 结构化 JSON，不占用 turn 槽位、不把命令文本当提示词运行。
fn serve_intent_dispatch(
    turn_conn: &Arc<Mutex<Connection>>,
    actor: &whcode_app::Actor,
    llm: &whcode_app::llm::LlmContext<'_>,
    session: String,
    prompt: String,
    provider: String,
    intent: whcode_app::intent::ReplacementInputKind,
) -> Reply {
    use whcode_app::intent::ReplacementInputKind;
    let outcome: Result<serde_json::Value, WhError> = (|| {
        let mut guard = turn_conn
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let policy = whcode_app::DefaultPolicy;
        let goal_json = |view: &whcode_app::GoalView| {
            serde_json::json!({
                "intent": intent.as_str(),
                "goal": api::goal_payload(view),
            })
        };
        match intent {
            ReplacementInputKind::SendGoalCommand => {
                match whcode_app::parse_goal_command(&prompt) {
                    whcode_app::ParsedGoal::Set { text, verify, .. } => {
                        let view = whcode_app::set_goal_with_verify(
                            &guard,
                            &policy,
                            actor,
                            &session,
                            &text,
                            verify.as_deref(),
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::NotGoal => {
                        // bare objective：编辑 Goal 消息时以纯文本替换目标（4.2.0 兼容口径；
                        // 普通发送的纯文本不会进入意图分派）。
                        let text = prompt.trim();
                        if text.is_empty() {
                            return Err(WhError::invalid_state("目标不能为空"));
                        }
                        let view = whcode_app::set_goal_with_verify(
                            &guard, &policy, actor, &session, text, None,
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::SetVerify { command } => {
                        let view = whcode_app::set_verify_command(
                            &guard, &policy, actor, &session, &command,
                        )?;
                        Ok(goal_json(&view))
                    }
                    whcode_app::ParsedGoal::Resume => {
                        let view = whcode_app::resume_goal(&guard, &policy, actor, &session)?;
                        Ok(goal_json(&view))
                    }
                    other => Err(WhError::invalid_state(format!(
                        "替换意图为 Goal 命令，但内容不是合法 Goal 操作（{other:?}）"
                    ))),
                }
            }
            ReplacementInputKind::ResumeGoal => {
                let view = whcode_app::resume_goal(&guard, &policy, actor, &session)?;
                Ok(goal_json(&view))
            }
            ReplacementInputKind::Compact => {
                let outcome = whcode_app::compaction::compact_now(
                    &mut guard,
                    &whcode_app::DefaultPolicy,
                    actor,
                    llm,
                    &session,
                    &provider,
                    None,
                    whcode_domain::time::now_ms(),
                )?;
                Ok(serde_json::json!({
                    "intent": intent.as_str(),
                    "request_id": outcome.request_id,
                    "applied": outcome.applied,
                    "summary": outcome.summary,
                    "folded": outcome.folded,
                    "provider": outcome.provider,
                    "model": outcome.model,
                }))
            }
            ReplacementInputKind::CreateSelectionSideSession => {
                let objective = match whcode_app::intent::parse_visible_slash_command(&prompt) {
                    Some(whcode_app::intent::VisibleSlashCommand::SideSession { objective }) => {
                        objective
                    }
                    _ => prompt.trim().to_string(),
                };
                let child = whcode_app::session::new_side_session(
                    &mut guard,
                    &whcode_app::DefaultPolicy,
                    actor,
                    &session,
                    &objective,
                    whcode_domain::time::now_ms(),
                )?;
                Ok(serde_json::json!({
                    "intent": intent.as_str(),
                    "session_id": child.id,
                    "parent_session_id": session,
                }))
            }
            ReplacementInputKind::SendText => {
                Err(WhError::invalid_state("内部错误：文本意图不应进入意图分派"))
            }
        }
    })();
    match outcome {
        Ok(payload) => Reply::plain(HttpResponse::json(200, &payload)),
        Err(error) => Reply::plain(api::error_response(&error)),
    }
}

/// spawn 失败 → 释放槽位并 Passthrough（极端场景回退同步，语义不丢）。
#[allow(
    clippy::too_many_arguments,
    reason = "8 个参数是正交的请求上下文（连接、身份、安全、工作区、请求、槽位、附件、投喂队列）；收敛为结构体属独立重构，与 respond 同形"
)]
fn turn_intercept(
    turn_conn: &Arc<Mutex<Connection>>,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
    workspace_root: Option<&Path>,
    request: &api::HttpRequest,
    active_turns: &Arc<AtomicUsize>,
    attachments: Option<&Arc<Mutex<whcode_web::attachments::AttachmentStash>>>,
    steer: &whcode_app::steer::SharedSteerRegistry,
) -> TurnIntercept {
    let Ok(body) = api::json_body(request) else {
        return TurnIntercept::Passthrough;
    };
    let Ok(attachment_ids) = api::attachment_ids_from_body(&body) else {
        return TurnIntercept::Passthrough;
    };
    // 单一构造器（ADR-058 §2.7）：与 `api` 同步路由共用同一份字段映射，避免两份漂移。
    // 附件 ID 在锁内解析为内联字节（T463／ADR-128），turn 构造完成后释放锁。
    let mut turn_request = {
        let guard =
            attachments.map(|stash| stash.lock().unwrap_or_else(|poison| poison.into_inner()));
        match api::turn_request_from_body(&body, workspace_root, guard.as_deref()) {
            Ok(turn_request) => turn_request,
            Err(_) => return TurnIntercept::Passthrough,
        }
    };
    // z.A.001／FR-810：提交意图分派。编辑重发已解析出替换类型；普通发送按同一
    // 解析器判定（`/goal`、`/compact`、`/side`、`/btw`）。非文本意图不启动 turn。
    let intent = match turn_request.replacement_kind {
        Some(kind) => kind,
        None => match whcode_app::intent::resolve_submission_kind(&turn_request.prompt) {
            Ok(kind) => kind,
            Err(error) => {
                return TurnIntercept::Command(Reply::plain(api::error_response(&error)));
            }
        },
    };
    if intent != whcode_app::intent::ReplacementInputKind::SendText {
        return TurnIntercept::Command(serve_intent_dispatch(
            turn_conn,
            actor,
            &security.llm.context(),
            turn_request.session_id.clone(),
            turn_request.prompt.clone(),
            turn_request.provider.clone(),
            intent,
        ));
    }
    // 判定与递增必须不可分割（评审 M3）：先读计数再 spawn 会让同 tick 的多个请求
    // 共用陈旧值，真实上界退化为 MAX_CLIENTS。
    let acquired = active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < MAX_ACTIVE_TURNS).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return TurnIntercept::Busy(busy_response());
    }
    let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel(TURN_PROGRESS_CAPACITY);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let dropped = Arc::new(AtomicU64::new(0));
    let worker_dropped = Arc::clone(&dropped);
    let slot = Arc::clone(active_turns);
    let conn = Arc::clone(turn_conn);
    let llm = Arc::clone(&security.llm);
    let approvals = Arc::clone(&security.approvals);
    let actor = actor.clone();
    let session = turn_request.session_id.clone();
    let request_id = turn_request.request_id.clone();
    let stash = attachments.cloned();
    let stash_session = session.clone();
    // z.A.002／FR-808（ADR-100）：turn 派发时登记投喂队列并注入 turn；前端在生成中
    // 再次提交时经 `POST /api/chat/steer` 取同一队列投喂。队列随 worker 退出清理
    // （`SteerGuard`，含 panic），不跨 turn 保留。注册在占槽之后、spawn 之前。
    let steer_for_worker = Arc::clone(steer);
    turn_request.steer = Some(steer.register(session.clone()));
    let steer_session = session.clone();
    let worker = std::thread::Builder::new()
        .name("turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：`Drop` 保证计数不泄漏（评审 M3）。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(slot);
            // 投喂队列随 worker 退出清理（含 panic）：turn 结束后队列作废，
            // 前端再投喂会拿到“无活跃 turn”而不是塞进已结束 turn。
            struct SteerGuard {
                steer: whcode_app::steer::SharedSteerRegistry,
                session: String,
            }
            impl Drop for SteerGuard {
                fn drop(&mut self) {
                    self.steer.clear(&self.session);
                }
            }
            let _steer_guard = SteerGuard {
                steer: steer_for_worker,
                session: steer_session,
            };
            let llm = llm.context();
            let mut connection = conn.lock_or_recover();
            // 审批闸门（T257／FR-745）：审计与“记住规则”直接写 turn 自身的连接
            // （DuckDB 连接不可跨线程共享）；应答表由循环线程投递。
            let mut gate = whcode_app::approval::ApprovalGate::for_store(
                actor.id.clone(),
                approvals.policy.clone(),
                Some(&approvals.answers),
                approvals.wait_ms,
            )
            // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
            .with_yolo(
                whcode_app::permission_mode_is_yolo(&connection, &turn_request.session_id)
                    .unwrap_or(false),
            );
            let outcome = whcode_app::turn::run_turn_with_approval(
                &mut connection,
                &DefaultPolicy,
                &actor,
                &llm,
                &turn_request,
                Some(&|count: u64, delta: &str| {
                    // 有损通道（ADR-058 §2.5）：满即丢，绝不在工作线程里阻塞——
                    // 阻塞会拉长持锁窗口、拖住其他客户端（评审 M5）。丢帧数由服务
                    // 循环以 `llm.loss` 帧公开，不静默。
                    if progress_tx.try_send((count, delta.to_string())).is_err() {
                        worker_dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }),
                // Web 的工具卡由 `/ws` 事件帧驱动（事件表是同一事实源），
                // 不经观察回调（T257 口径）。
                None,
                &mut gate,
                serve_now_ms(),
            );
            // 附件一次性消费（T463／ADR-128）：turn 结束后从暂存移除（成功或失败都
            // 移除——重试需重新上传，避免暂存长期驻留；文档登记该语义）。
            if let Some(stash) = &stash
                && let Ok(mut stash) = stash.lock()
            {
                stash.remove(&stash_session, &attachment_ids);
            }
            let _ = done_tx.send(outcome);
        });
    let Ok(worker) = worker else {
        active_turns.fetch_sub(1, Ordering::AcqRel);
        return TurnIntercept::Passthrough;
    };
    TurnIntercept::Pending(Reply {
        response: HttpResponse::text(200, ""),
        ws_upgrade: false,
        turn_pending: Some(TurnPendingReply {
            session,
            request_id,
            progress: progress_rx,
            done: done_rx,
            worker: Some(worker),
            dropped,
        }),
    })
}

/// 派发一次自动化后台 turn（ADR-119）：复用 `turn-worker` 形态但**无 HTTP 回复客户端**，
/// 占用与 HTTP turn 同一 `active_turns` 上界，完成后经通道回送 `RunOutcome`（由循环在
/// 连接空闲时 `complete_due` 落库）。turn 只写事件，经既有 `poll_events` 异步广播。
///
/// 占用失败（槽位满）返回 `None`，不重试不伪造（调用方已按可用槽位认领，正常不触发）。
/// 自动化后台 turn 派发的共享依赖（打包避免参数过多，与 `PumpContext` 同口径，ADR-119）。
struct AutomationDispatch {
    conn: Arc<Mutex<Connection>>,
    llm: Arc<crate::llm_provider::ServeLlm>,
    approvals: Arc<ServeApprovals>,
    actor: Actor,
    active_turns: Arc<AtomicUsize>,
    done_tx: std::sync::mpsc::Sender<(String, whcode_app::automation::RunOutcome)>,
    /// 子代理后台 turn 的完成回送通道（与自动化 `done_tx` 分流：回送带 parent_session，
    /// 供循环把父会话 spawn 标记升级为终态，ADR-111 §2.3 join 点）。
    subagent_done_tx: std::sync::mpsc::Sender<SubagentCompletion>,
}

/// 派发一次自动化后台 turn（ADR-119）：复用 `turn-worker` 形态但**无 HTTP 回复客户端**，
/// 占用与 HTTP turn 同一 `active_turns` 上界，完成后经通道回送 `RunOutcome`（由循环在
/// 连接空闲时 `complete_due` 落库）。turn 只写事件，经既有 `poll_events` 异步广播。
///
/// 占用失败（槽位满）返回 `None`，不重试不伪造（调用方已按可用槽位认领，正常不触发）。
fn dispatch_automation_turn(
    dispatch: &AutomationDispatch,
    request: whcode_app::turn::TurnRequest,
    task_id: String,
) -> Option<std::thread::JoinHandle<()>> {
    // 判定与递增必须不可分割（与 HTTP turn 同口径，评审 M3）。
    let acquired = dispatch
        .active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < MAX_ACTIVE_TURNS).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return None;
    }
    // 依赖克隆给工作线程：spawn 失败时仍需用原 `active_turns` 回退释放（避免泄漏）。
    let slot_arc = Arc::clone(&dispatch.active_turns);
    let conn = Arc::clone(&dispatch.conn);
    let llm = Arc::clone(&dispatch.llm);
    let approvals = Arc::clone(&dispatch.approvals);
    let actor = dispatch.actor.clone();
    let done_tx = dispatch.done_tx.clone();
    let worker = std::thread::Builder::new()
        .name("automation-turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：Drop 保证计数不泄漏。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(Arc::clone(&slot_arc));
            // 先释放连接再回送结果：循环收到 outcome 时连接已空闲，可立即 `complete_due`。
            let outcome = (|| {
                let mut connection = match conn.lock() {
                    Ok(guard) => guard,
                    Err(_) => return whcode_app::automation::RunOutcome::Failed,
                };
                let context = llm.context();
                let mut gate = whcode_app::approval::ApprovalGate::for_store(
                    actor.id.clone(),
                    approvals.policy.clone(),
                    Some(&approvals.answers),
                    approvals.wait_ms,
                )
                // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
                .with_yolo(
                    whcode_app::permission_mode_is_yolo(&connection, &request.session_id)
                        .unwrap_or(false),
                );
                match whcode_app::turn::run_turn_with_approval(
                    &mut connection,
                    &DefaultPolicy,
                    &actor,
                    &context,
                    &request,
                    None,
                    None,
                    &mut gate,
                    serve_now_ms(),
                ) {
                    Ok(_) => whcode_app::automation::RunOutcome::Succeeded,
                    Err(_) => whcode_app::automation::RunOutcome::Failed,
                }
            })();
            let _ = done_tx.send((task_id, outcome));
        });
    match worker {
        Ok(handle) => Some(handle),
        Err(err) => {
            dispatch.active_turns.fetch_sub(1, Ordering::AcqRel);
            eprintln!("自动化 turn 工作线程启动失败：{err}");
            None
        }
    }
}

/// 幂等取得自动化任务的会话 id：由任务 id 派生 `automation:<task_id>`（命名空间前缀，避免
/// 与用户会话冲突），存在即复用、否则建一次——同一任务多次投递落在同一会话（ADR-119：
/// “重复投递不重复建会话”）。建会话走 store 原语（带审计由上层 turn 路径负责）。
///
/// # Errors
///
/// 查询或建会话失败时返回 [`WhError`]（调用方记日志并跳过该任务，不伪造成功）。
fn ensure_automation_session(conn: &Connection, task_id: &str) -> Result<String, WhError> {
    let session_id = format!("automation:{task_id}");
    let exists = matches!(
        whcode_store::directory::get_session(conn, &session_id),
        Ok(Some(_))
    );
    if !exists {
        whcode_store::directory::create_session_with_id(
            conn,
            &session_id,
            &format!("自动化任务 {task_id}"),
            "active",
            serve_now_ms(),
        )?;
    }
    Ok(session_id)
}

/// 子代理后台 turn 的独立子会话 id（ADR-111 §2.3 修订·子会话策略）：`subagent:<parent>:<id>`。
/// 由父会话＋子代理 id 确定派生——父 turn 在 join 点可据此找回子代理的产出（无需额外存列）。
///
/// 下列四个子代理派发原语（`subagent_session_id`／`ensure_subagent_session`／
/// `dispatch_subagent_turn`／`subagent_result_from_outcome`）经 `subagent_turn_dispatches_in_subsession_and_completes`
/// 端到端取证；serve-loop 编排驱动与父 turn 生成触发点是 T448 的剩余集成（登记不排期），
/// 故原语标记 `#[allow(dead_code)]`（与本仓 spec.rs／config.rs 惯例一致），不静默绕过安全告警。
#[allow(
    dead_code,
    reason = "子代理派发原语由端到端测试取证；serve-loop 编排驱动属 T448 剩余集成（登记不排期）"
)]
pub(crate) fn subagent_session_id(parent_session: &str, subagent_id: &str) -> String {
    format!("subagent:{parent_session}:{subagent_id}")
}

/// 幂等取得子代理子会话（ADR-111 §2.3 修订·子会话策略）：存在即复用、否则建一次。
///
/// 子 turn 落在此独立会话（单写者经连接锁保持）；父 turn 在 join 点据结果落 orchestrator 终态。
///
/// # Errors
///
/// 查询或建会话失败时返回 [`WhError`]（调用方记日志并跳过该子代理，不伪造成功）。
#[allow(
    dead_code,
    reason = "子代理派发原语由端到端测试取证；serve-loop 编排驱动属 T448 剩余集成（登记不排期）"
)]
pub(crate) fn ensure_subagent_session(
    conn: &Connection,
    parent_session: &str,
    subagent_id: &str,
) -> Result<String, WhError> {
    let session_id = subagent_session_id(parent_session, subagent_id);
    let exists = matches!(
        whcode_store::directory::get_session(conn, &session_id),
        Ok(Some(_))
    );
    if !exists {
        whcode_store::directory::create_session_with_id(
            conn,
            &session_id,
            &format!("子代理 {subagent_id}"),
            "active",
            serve_now_ms(),
        )?;
    }
    Ok(session_id)
}

/// 子代理后台 turn 派发（ADR-111 §2.3 修订·子会话策略）：在独立子会话 `subagent:<parent>:<id>`
/// 跑一次真实 turn（turn-worker 形态，单写者经连接锁保持），完成经 `subagent_done_tx` 回送
/// [`SubagentCompletion`]，由循环在连接空闲时 join 已结束 worker、据结果把父会话的 spawn
/// `queued` 标记升级为终态（join 点落表，ADR-111 §2.3）。
///
/// **连接锁安全（关键）**：建子会话与跑子 turn 都在**工作线程内**经连接锁完成——调用方（serve
/// 循环）此刻持有 `conn_guard`，若在本函数内 `conn.lock()` 会与其互锁而死锁。故本函数不触库，
/// 仅占 `active_turns` 槽位并 spawn 工作线程，立即返回。
///
/// 在途受 `active_turns` 上界约束（ADR-106，与 HTTP／自动化 turn 共享）。占槽失败返回 `None`
/// （调用方登记待派、下 tick 重试，不静默丢弃、不伪造）。
#[allow(
    clippy::too_many_arguments,
    reason = "参数是正交的派发上下文（派发记录、父会话、连接、turn 槽、审批面等）；收敛为结构体属独立重构"
)]
fn dispatch_subagent_turn(
    dispatch: &AutomationDispatch,
    parent_session: &str,
    tool_call_id: &str,
    subagent_id: &str,
    prompt: &str,
    provider: &str,
    workspace_root: Option<&Path>,
) -> Option<std::thread::JoinHandle<()>> {
    // 判定与递增必须不可分割（与 HTTP／自动化 turn 同口径，评审 M3）。
    let acquired = dispatch
        .active_turns
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < MAX_ACTIVE_TURNS).then_some(current + 1)
        })
        .is_ok();
    if !acquired {
        return None;
    }
    // 依赖克隆给工作线程：spawn 失败时仍需用原 `active_turns` 回退释放（避免泄漏）。
    let slot_arc = Arc::clone(&dispatch.active_turns);
    let conn = Arc::clone(&dispatch.conn);
    let llm = Arc::clone(&dispatch.llm);
    let approvals = Arc::clone(&dispatch.approvals);
    let actor = dispatch.actor.clone();
    let done_tx = dispatch.subagent_done_tx.clone();
    let parent_session = parent_session.to_string();
    let tool_call_id = tool_call_id.to_string();
    let subagent_id = subagent_id.to_string();
    let provider = provider.to_string();
    let prompt = prompt.to_string();
    let workspace_root = workspace_root.map(Path::to_path_buf);
    let worker = std::thread::Builder::new()
        .name("subagent-turn-worker".to_string())
        .spawn(move || {
            // 槽位随 worker 退出释放（含 panic）：Drop 保证计数不泄漏。
            struct SlotGuard(Arc<AtomicUsize>);
            impl Drop for SlotGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _slot = SlotGuard(Arc::clone(&slot_arc));
            // 建子会话 + 跑子 turn 都在本帧持锁内完成（单写者）：先释放连接再回送结果，
            // 循环收到 completion 时连接已空闲，可立即把父会话 spawn 标记升级为终态。
            let completion = (|| {
                let mut connection = match conn.lock() {
                    Ok(guard) => guard,
                    Err(_) => {
                        return SubagentCompletion {
                            tool_call_id: tool_call_id.clone(),
                            subagent_id: subagent_id.clone(),
                            parent_session: parent_session.clone(),
                            outcome: whcode_app::automation::RunOutcome::Failed,
                        };
                    }
                };
                // 幂等建子会话（存在即复用）；失败按结构化失败回送，不伪造成功。
                let session_id =
                    match ensure_subagent_session(&connection, &parent_session, &subagent_id) {
                        Ok(id) => id,
                        Err(err) => {
                            eprintln!("子代理会话建立失败：{err}");
                            return SubagentCompletion {
                                tool_call_id: tool_call_id.clone(),
                                subagent_id: subagent_id.clone(),
                                parent_session: parent_session.clone(),
                                outcome: whcode_app::automation::RunOutcome::Failed,
                            };
                        }
                    };
                let request_id = Some(whcode_app::llm::generate_request_id(
                    &session_id,
                    &provider,
                    &prompt,
                    serve_now_ms(),
                ));
                let request = whcode_app::turn::TurnRequest {
                    session_id,
                    provider: provider.clone(),
                    prompt: prompt.clone(),
                    model: None,
                    max_tokens: None,
                    thinking_level: None,
                    request_id,
                    iterations_limit: None,
                    budget_tokens: None,
                    workspace_root: workspace_root.clone(),
                    depth: 1,
                    steer: None,
                    attachments: Vec::new(),
                    client_id: None,
                    tool_search: false,
                    replacement_kind: None,
                };
                let context = llm.context();
                let mut gate = whcode_app::approval::ApprovalGate::for_store(
                    actor.id.clone(),
                    approvals.policy.clone(),
                    Some(&approvals.answers),
                    approvals.wait_ms,
                )
                // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
                .with_yolo(
                    whcode_app::permission_mode_is_yolo(&connection, &request.session_id)
                        .unwrap_or(false),
                );
                let outcome = match whcode_app::turn::run_turn_with_approval(
                    &mut connection,
                    &DefaultPolicy,
                    &actor,
                    &context,
                    &request,
                    None,
                    None,
                    &mut gate,
                    serve_now_ms(),
                ) {
                    Ok(_) => whcode_app::automation::RunOutcome::Succeeded,
                    Err(_) => whcode_app::automation::RunOutcome::Failed,
                };
                SubagentCompletion {
                    tool_call_id: tool_call_id.clone(),
                    subagent_id: subagent_id.clone(),
                    parent_session: parent_session.clone(),
                    outcome,
                }
            })();
            let _ = done_tx.send(completion);
        });
    match worker {
        Ok(handle) => Some(handle),
        Err(err) => {
            dispatch.active_turns.fetch_sub(1, Ordering::AcqRel);
            eprintln!("子代理 turn 工作线程启动失败：{err}");
            None
        }
    }
}

/// 子代理后台 turn 的完成回送（join 点据它把父会话 spawn 标记升级为终态）。
struct SubagentCompletion {
    /// 父 turn 中 `spawn_subagent` 调用的工具调用 ID（终态事件据此与 `queued` 标记配对）。
    tool_call_id: String,
    /// 子代理稳定 id（父会话内单调）。
    subagent_id: String,
    /// 父会话 id（终态事件落此会话）。
    parent_session: String,
    /// 子 turn 结果（成功／失败，结构化不吞错）。
    outcome: whcode_app::automation::RunOutcome,
}

/// 子代理 join 点落父会话终态（ADR-111 §2.3：父 turn 在 join 点据完成结果落 orchestrator 终态，
/// 按提交序与 ADR-052 “父会话落表”一致）。把父 turn 已落的 `ToolCallStarted`（面板“运行中”）
/// 升级为 `ToolCallFinished`（state=completed/failed）——面板按 `tool_call_id` 配对（panels::subagent_runs）。
/// 产出正文在子会话 `subagent:<parent>:<id>`，父侧据 `subagent_id` 派生找回，不另存列、不重复回填。
///
/// # Errors
///
/// 写父会话事件失败时返回 [`WhError`]（调用方记日志、不静默；父会话 spawn 标记停留在“运行中”）。
fn finalize_subagent_completion(
    conn: &mut Connection,
    completion: &SubagentCompletion,
) -> Result<(), WhError> {
    use whcode_app::automation::RunOutcome;
    use whcode_store::turn::TurnEventDraft;
    let state = match completion.outcome {
        RunOutcome::Succeeded => "completed",
        RunOutcome::Failed => "failed",
    };
    let event = TurnEventDraft {
        kind: whcode_domain::EventKind::ToolCallFinished,
        request_id: Some(completion.subagent_id.clone()),
        tool_call_id: Some(completion.tool_call_id.clone()),
        client_id: None,
        payload: serde_json::json!({
            "kind": whcode_domain::EventKind::ToolCallFinished.as_str(),
            "request_id": completion.subagent_id,
            "tool_call_id": completion.tool_call_id,
            "tool_name": "spawn_subagent",
            "state": state,
            "subagent_id": completion.subagent_id,
        }),
    };
    whcode_store::turn::append_turn(conn, &completion.parent_session, &[event], &[])
        .map(|_| ())
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("子代理终态落父会话失败：{err}")))
}

/// 一次自动化到期 tick（ADR-119）：循环判定节流到达、连接空闲后调用——按可用 turn 槽位
/// 认领到期任务、幂等建会话、派发后台 turn。认领即派发（不重投漏投）；空提示／无剖面即
/// 跳过、不伪造。抽出以便对状态机与派发决策做确定性单测（不依赖 60s 节流与真实循环）。
fn run_automation_tick(
    dispatch: &AutomationDispatch,
    conn: &mut Connection,
    active_turns: &Arc<AtomicUsize>,
    workers: &mut Vec<std::thread::JoinHandle<()>>,
    progressed: &mut bool,
    workspace_root: Option<&Path>,
    now_ms: u64,
) {
    let active = active_turns.load(Ordering::Acquire);
    if active >= MAX_ACTIVE_TURNS {
        return;
    }
    let idle = active == 0;
    // 认领数＝可用 turn 槽位：认领即派发，避免认领多于派发而漏投（ADR-119）。
    let capacity = MAX_ACTIVE_TURNS - active;
    let claims = match whcode_app::automation::claim_due(conn, now_ms, idle, capacity) {
        Ok(claims) => claims,
        Err(err) => {
            eprintln!("自动化到期认领失败：{err}");
            return;
        }
    };
    let mut dispatched = 0usize;
    for (slot, spec) in claims {
        if spec.prompt.is_empty() {
            continue; // 空提示＝尚无动作，认领留痕、不派发、不伪造
        }
        // 无剖面即不派发（ADR-031：无剖面即无请求，默认离线）。
        let Some(provider) = dispatch.llm.registry.as_ref().and_then(|registry| {
            registry
                .profiles()
                .first()
                .map(|profile| profile.name.clone())
        }) else {
            continue;
        };
        // 会话幂等：由任务 id 派生 `automation:<task_id>`，找或建，不重复建。
        let session_id = match ensure_automation_session(conn, &slot.task_id) {
            Ok(id) => id,
            Err(err) => {
                eprintln!("自动化会话建立失败：{err}");
                continue;
            }
        };
        let request = whcode_app::turn::TurnRequest {
            session_id: session_id.clone(),
            provider: provider.clone(),
            prompt: spec.prompt.clone(),
            model: None,
            max_tokens: None,
            thinking_level: None,
            request_id: Some(whcode_app::llm::generate_request_id(
                &session_id,
                &provider,
                &spec.prompt,
                now_ms,
            )),
            iterations_limit: None,
            budget_tokens: None,
            workspace_root: workspace_root.map(std::path::Path::to_path_buf),
            depth: 0,
            steer: None,
            attachments: Vec::new(),
            client_id: None,
            tool_search: false,
            replacement_kind: None,
        };
        if let Some(handle) = dispatch_automation_turn(dispatch, request, slot.task_id.clone()) {
            workers.push(handle);
            dispatched += 1;
        }
    }
    if dispatched > 0 {
        *progressed = true;
    }
}

/// 审批面路由（T257／FR-745）：不触库，turn 期间仍可达（与 `/api/llm/cancel` 同口径）。
///
/// 调用方必须先做认证与 Origin 校验（本函数只处理已授权的请求）。
fn approval_route(request: &api::HttpRequest, security: &ServeSecurity) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if request.method == Method::Get && path == "/api/approvals/pending" {
        let requests: Vec<serde_json::Value> = security
            .approvals
            .answers
            .pending()
            .into_iter()
            .map(|request| {
                serde_json::json!({
                    "id": request.id,
                    "exec_id": request.exec_id,
                    "tool": request.tool,
                    "rule": request.rule.as_str(),
                    "display_reason": request.display_reason,
                    "created_at_ms": request.created_at_ms,
                })
            })
            .collect();
        return Some(Reply::plain(HttpResponse::json(
            200,
            &serde_json::json!({ "requests": requests }),
        )));
    }
    if request.method == Method::Post && path == "/api/approvals/decide" {
        let result = (|| -> Result<serde_json::Value, WhError> {
            let body = api::json_body(request)?;
            let request_id = api::body_str(&body, "request_id")?;
            let raw = api::body_str(&body, "answer")?;
            let answer = whcode_domain::approval::ApprovalAnswer::parse(raw)
                .ok_or_else(|| WhError::parse_error("未知的审批答案（四态之外的值一律拒绝）"))?;
            security.approvals.answers.decide(request_id, answer)?;
            Ok(serde_json::json!({ "status": "ok" }))
        })();
        return Some(match result {
            Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
            Err(error) => Reply::plain(api::error_response(&error)),
        });
    }
    None
}

/// 审批规则的设置面（T259／FR-751）：列出、写入、撤销本地规则。
///
/// 与审批面不同，这里**触库**：turn 运行期间由 `busy_or_static` 统一 503（设置页
/// 不在 turn 内使用，用户看到忙即可重试）。写入与撤销都走应用门面，因而带能力检查
/// 与 `permission_change` 审计（审计失败阻断变更）。
fn approval_rules_route(
    conn: &mut Connection,
    actor: &whcode_app::Actor,
    request: &api::HttpRequest,
) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    match (request.method, path) {
        (Method::Get, "/api/approvals/rules") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let rows = whcode_app::approval_rules::list_rules(conn, &DefaultPolicy, actor)?;
                let rules: Vec<serde_json::Value> = rows
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "tool": row.tool,
                            "rule": row.rule.as_str(),
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "rules": rules }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Post, "/api/approvals/rules") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = api::json_body(request)?;
                let tool = api::body_str(&body, "tool")?;
                let raw = api::body_str(&body, "rule")?;
                let rule = whcode_domain::approval::ApprovalRule::parse(raw)
                    .ok_or_else(|| WhError::parse_error("未知的审批规则（只接受 allow／deny）"))?;
                if rule == whcode_domain::approval::ApprovalRule::Ask {
                    // `ask` 不是可持久化的规则：它是“配置默认值”的一种，写进本地规则表
                    // 会让撤销语义含混（撤销后回到什么值？）。
                    return Err(WhError::parse_error(
                        "本地规则只存 allow／deny；ask 由配置段的默认值表达",
                    ));
                }
                whcode_app::approval_rules::remember_rule(
                    conn,
                    &DefaultPolicy,
                    actor,
                    tool,
                    rule,
                    now_unix_ms(),
                )?;
                Ok(serde_json::json!({
                    "status": "ok",
                    "tool": tool.trim(),
                    "rule": rule.as_str(),
                }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Post, "/api/approvals/rules/revoke") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = api::json_body(request)?;
                let tool = api::body_str(&body, "tool")?;
                let removed = whcode_app::approval_rules::revoke_rule(
                    conn,
                    &DefaultPolicy,
                    actor,
                    tool,
                    now_unix_ms(),
                )?;
                Ok(serde_json::json!({ "status": "ok", "removed": removed }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        _ => None,
    }
}

/// B4 高级面板只读路由（T258／T259、FR-749／FR-750）：
/// `/api/skills`、`/api/mcp`、`/api/subagents`。
///
/// 三者都在准备阶段读文件或读事件，**不 spawn 进程、不联网**；turn 期间由
/// `busy_or_static` 统一 503（与设置页其他触库路由同口径）。会话缺省取“最近创建”
/// 的会话，响应里回显实际使用的 `session`，避免调用方猜测。
fn panels_route(
    conn: &mut Connection,
    actor: &whcode_app::Actor,
    workspace_root: Option<&Path>,
    request: &api::HttpRequest,
) -> Option<Reply> {
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    let session = || -> Result<Option<String>, WhError> {
        if let Some(explicit) = query_value(&request.path, "session") {
            let trimmed = explicit.trim();
            if trimmed.is_empty() {
                return Err(WhError::invalid_state("session 参数不得为空"));
            }
            return Ok(Some(trimmed.to_string()));
        }
        let rows = whcode_app::list_sessions(conn, &DefaultPolicy, actor, true, 1)?;
        Ok(rows.into_iter().next().map(|row| row.id))
    };
    match (request.method, path) {
        (Method::Get, "/api/skills") => {
            let panel = whcode_app::panels::skills_panel(workspace_root);
            let skills: Vec<serde_json::Value> = panel
                .skills
                .into_iter()
                .map(|row| {
                    serde_json::json!({
                        "name": row.name,
                        "description": row.description,
                        "path": row.path,
                        "issues": row.issues,
                    })
                })
                .collect();
            let value = serde_json::json!({
                "skills": skills,
                "warnings": panel.warnings,
            });
            Some(Reply::plain(HttpResponse::json(200, &value)))
        }
        (Method::Get, "/api/mcp") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let session = session()?;
                let panel =
                    whcode_app::panels::mcp_panel(workspace_root, conn, session.as_deref())?;
                let servers: Vec<serde_json::Value> = panel
                    .servers
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "name": row.name,
                            "transport": row.transport,
                            "enabled": row.enabled,
                            "timeout_ms": row.timeout_ms,
                            "max_output_bytes": row.max_output_bytes,
                            "status": row.status.as_str(),
                            "tools": row.tools,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({
                    "configured": panel.configured,
                    "session": session,
                    "servers": servers,
                    "error": panel.error,
                }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        (Method::Get, "/api/subagents") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let session = session()?;
                let runs = whcode_app::panels::subagent_runs(conn, session.as_deref())?;
                let runs: Vec<serde_json::Value> = runs
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "exec_id": row.exec_id,
                            "state": row.state.as_str(),
                            "output_summary": row.output_summary,
                            "termination": row.termination,
                            "iterations": row.iterations,
                            "duration_ms": row.duration_ms,
                            "error_code": row.error_code,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "session": session, "runs": runs }))
            })();
            Some(match result {
                Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
                Err(error) => Reply::plain(api::error_response(&error)),
            })
        }
        _ => None,
    }
}

/// 查询串单值（`?session=...`；同名取首个，与 Web 层既有口径一致）。
fn query_value(path: &str, name: &str) -> Option<String> {
    let (_, query) = path.split_once('?')?;
    query.split('&').find_map(|pair| {
        let (key, value) = pair
            .split_once('=')
            .map_or((pair, ""), |(key, value)| (key, value));
        (key == name).then(|| value.to_string())
    })
}

/// turn 工作线程持锁时的降级响应（ADR-058 §2.3 确定性清单）：静态资产照常
/// （不触库）；`/ws` 握手与 `/api/llm/cancel` 仍可达——两者不触库，且取消必须在
/// turn 期间可用（FR-723）；其余请求 503 `backpressure`＋`Retry-After`，
/// 不静默阻塞唯一循环线程，也不伪造成功。
fn busy_or_static(raw: &[u8], security: &ServeSecurity, actor: &whcode_app::Actor) -> Reply {
    let Ok(request) = api::parse_request(raw) else {
        return Reply::plain(HttpResponse::text(400, "bad request"));
    };
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    // 审批面不触库：turn 期间必须可达，否则“需要人确认”会与“忙时不可达”互相死锁。
    if path == "/api/approvals/pending" || path == "/api/approvals/decide" {
        if let Err(error) = check_request_guards(security, &request) {
            return Reply::plain(api::error_response(&error));
        }
        if let Some(reply) = approval_route(&request, security) {
            return reply;
        }
    }
    if request.method == Method::Get {
        if let Some((content_type, body)) = assets::static_asset(path) {
            return Reply::plain(HttpResponse {
                status: 200,
                headers: vec![("content-type".to_string(), content_type.to_string())],
                body: body.to_vec(),
            });
        }
        if path == "/ws" {
            if let Err(error) = check_request_guards(security, &request) {
                return Reply::plain(api::error_response(&error));
            }
            let Some(key) = request.header("sec-websocket-key") else {
                return Reply::plain(api::error_response(&WhError::invalid_state(
                    "WebSocket 升级缺 Sec-WebSocket-Key（RFC 6455）",
                )));
            };
            return Reply {
                response: HttpResponse::websocket_upgrade(&whcode_web::ws::accept_key(key)),
                ws_upgrade: true,
                turn_pending: None,
            };
        }
    }
    if request.method == Method::Post && path == "/api/llm/cancel" {
        if let Err(error) = check_request_guards(security, &request) {
            return Reply::plain(api::error_response(&error));
        }
        let context = security.llm.context();
        let result = (|| -> Result<serde_json::Value, WhError> {
            let body = api::json_body(&request)?;
            let request_id = api::body_str(&body, "request_id")?;
            let outcome = whcode_app::llm::cancel(&DefaultPolicy, actor, &context, request_id)?;
            serde_json::to_value(&outcome)
                .map_err(|err| WhError::internal(format!("取消结果序列化失败：{err}")))
        })();
        return match result {
            Ok(value) => Reply::plain(HttpResponse::json(200, &value)),
            Err(error) => Reply::plain(api::error_response(&error)),
        };
    }
    Reply::plain(busy_response())
}

/// 循环线程用的毫秒时间源（与 `api::now_ms` 同口径；工作线程内使用，非墙钟持久化）。
pub(crate) fn serve_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 服务端直出首页（FR-618）：把会话快照渲染进 `<noscript>`。
///
/// 查询失败必须渲染成可见错误——不得用“空列表”冒充“没有会话”（信号链完备原则）。
/// 启用认证时**不注入任何业务数据**（ADR-022）：首页是浏览器导航，无法携带 Bearer 头，
/// 直出快照会绕过认证边界。
fn index_response(
    conn: &Connection,
    actor: &whcode_app::Actor,
    security: &ServeSecurity,
) -> HttpResponse {
    let body = if security.auth_enabled {
        assets::with_direction(
            assets::render_index_auth_required(&security.default_theme),
            &security.default_locale,
        )
    } else {
        let listing = whcode_app::session::list_sessions(
            conn,
            &DefaultPolicy,
            actor,
            false,
            // 多取一条：用来区分“恰好 50 条”与“被截断”，不得让读者误判总量。
            INITIAL_SESSION_LIMIT + 1,
        );
        let (sessions, truncated, error) = match listing {
            Ok(mut rows) => {
                let truncated = rows.len() > INITIAL_SESSION_LIMIT;
                if truncated {
                    rows.truncate(INITIAL_SESSION_LIMIT);
                }
                (
                    rows.into_iter()
                        .map(|row| assets::InitialSession {
                            id: row.id,
                            title: row.title,
                            status: row.status,
                        })
                        .collect::<Vec<_>>(),
                    truncated,
                    None,
                )
            }
            Err(err) => (Vec::new(), false, Some(err.message)),
        };
        assets::render_index(
            &sessions,
            truncated,
            error.as_deref(),
            &security.default_theme,
        )
    };
    HttpResponse {
        status: 200,
        headers: vec![
            (
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            ),
            ("cache-control".to_string(), "no-store".to_string()),
        ],
        body: assets::with_direction(body, &security.default_locale).into_bytes(),
    }
}

/// 服务端直出证书设置页（T190/FR-627）：把只读状态摘要注入 `<noscript>`。
///
/// - 未接线（`security.certs = None`）与状态读取失败分别渲染**不同**的可见错误，
///   都不返回 404/500 空页，也不把两者渲染成“没有证书”（信号链完备原则）；
/// - 摘要只含公开信息与文件路径；私钥只进不出，任何响应都不含私钥内容
///   （ADR-040 决策 4）；
/// - 默认主题与首页同机制（`with_default_theme`），语言取装配根解析的 `default_locale`；
/// - 页面与 `/api/*` 一样不缓存（状态随时可能因写操作变化）。
fn settings_response(security: &ServeSecurity) -> HttpResponse {
    // 启用认证时不直出证书库状态（路径／SAN／指纹／剩余天数）：与首页、对话页同口径
    // （ADR-022）；认证后的状态经 /api/certs 提供。
    let html = if security.auth_enabled {
        assets::render_settings_auth_required(&security.default_locale)
    } else {
        match security.certs.as_ref() {
            Some(certs) => match cert::status(&certs.paths, now_unix_ms()) {
                Ok(mut status) => {
                    status.restart_required = certs.restart_required.load(Ordering::Relaxed);
                    assets::render_settings_page(Some(&status), &security.default_locale)
                }
                Err(err) => {
                    assets::render_settings_page_error(&err.message, &security.default_locale)
                }
            },
            None => assets::render_settings_page(None, &security.default_locale),
        }
    };
    HttpResponse {
        status: 200,
        headers: vec![
            (
                "content-type".to_string(),
                "text/html; charset=utf-8".to_string(),
            ),
            ("cache-control".to_string(), "no-store".to_string()),
        ],
        body: assets::with_direction(
            assets::with_default_theme(html, &security.default_theme),
            &security.default_locale,
        )
        .into_bytes(),
    }
}

/// 统一安全响应头（纵深防御；L-3）。CSP 按实际监听来源单独生成（见
/// [`security_policy`]），不放在本表里。
///
/// 默认回环监听、Bearer 头认证、无 cookie 已限制了攻击面，但 HTML／JSON 响应仍应防
/// MIME 嗅探、点击劫持与 Referer 泄漏。前端资源全部为同源外部文件（无内联脚本／样式）。
const SECURITY_HEADERS: [(&str, &str); 3] = [
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
];

/// 生成 CSP：`connect-src` 只允许同源与**本进程实际监听来源**的 WebSocket（F-07）。
///
/// 不用 scheme 源 `ws:`／`wss:`——按 CSP3 它会放行任意主机的 WebSocket，与“只允许同源
/// 连接”的声明不符。也不能只写 `'self'`：各浏览器对 `'self'` 是否覆盖 ws 方案并不一致
/// （MDN connect-src 注记、w3c/webappsec-csp#7）。因此按启动时的 Origin 允许集逐个展开
/// `ws://host:port`（TLS 档位为 `wss://host:port`），实际监听地址之外一律不放行。
#[must_use]
fn security_policy(origins: &[String]) -> String {
    let mut connect = vec!["'self'".to_string()];
    for origin in origins {
        if let Some(authority) = origin.strip_prefix("https://") {
            connect.push(format!("wss://{authority}"));
        } else if let Some(authority) = origin.strip_prefix("http://") {
            connect.push(format!("ws://{authority}"));
        }
    }
    connect.sort();
    connect.dedup();
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
         connect-src {}; object-src 'none'; base-uri 'none'; form-action 'self'; \
         frame-ancestors 'none'",
        connect.join(" ")
    )
}

/// 渲染响应字节：状态行 + 头 + 体。101 不带 Content-Length 与 `connection: close`
/// （RFC 7230：升级后连接保持——订阅复用，不再立即关闭）。
fn render_response(response: &HttpResponse, csp: &str) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason(response.status)
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if response.status != 101 {
        // 安全头统一追加；响应已显式设置同名头时不重复（后者优先）。
        for (name, value) in SECURITY_HEADERS {
            if !response
                .headers
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
            {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        if !response
            .headers
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case("content-security-policy"))
        {
            head.push_str(&format!("content-security-policy: {csp}\r\n"));
        }
        head.push_str(&format!("content-length: {}\r\n", response.body.len()));
        head.push_str("connection: close\r\n");
    }
    head.push_str("\r\n");
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(&response.body);
    bytes
}

/// 状态码短语（响应可读性；未知码返回空）。
fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write as _};
    use std::net::{SocketAddr, TcpStream};
    use std::time::{Duration, Instant};

    use duckdb::{Connection, params};
    use rustls::pki_types::pem::PemObject as _;
    use rustls::pki_types::{CertificateDer, ServerName};
    use whcode_web::ws::accept_key;

    use super::{
        AutomationDispatch, BroadcastState, Client, INITIAL_SESSION_LIMIT, MAX_ACTIVE_TURNS,
        MAX_CLIENTS, Phase, ProjectionResyncRequest, Reply, RequestOutcome, ServeApprovals,
        ServeCerts, ServeCli, ServeSecurity, SubagentCompletion, TURN_PROGRESS_CAPACITY,
        TurnIntercept, accept_ready, approval_rules_route, busy_or_static, dispatch_subagent_turn,
        drain_projection_resync, drain_turn_pending, ensure_automation_session,
        finalize_subagent_completion, find_subsequence, header_content_length, judge_request,
        origin_allowlist, panels_route, parse_projection_resync, prepare_tls, reason,
        render_response, resolve_inbound_mode, respond, run_automation_tick, serve_approval_policy,
        serve_loop, serve_now_ms, serve_ssh, steer_route, subagent_session_id, turn_intercept,
        turn_stream_frames,
    };
    use crate::tls;
    use crate::workspace::WORKSPACE_DB_FILE;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use whcode_app::cert::{CertPaths, load_settings};
    use whcode_app::{Actor, actor_with_all_capabilities};
    use whcode_domain::sync::MutexExt as _;
    use whcode_domain::{ErrorCode, InboundMode, SCHEMA_VERSION};
    use whcode_llm::StubProvider;
    use whcode_store::apply_migrations;
    use whcode_web::api;

    /// 测试用已接线安全上下文：`registry` 非 `None` 才会走 turn 拦截路径。
    fn wired_security(auth_enabled: bool, token: Option<&str>) -> ServeSecurity {
        let profile: whcode_llm::http::profile::ProviderProfile = serde_json::from_str(
            r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                "model":"test-model","auth":{"type":"none"}}"#,
        )
        .expect("剖面");
        ServeSecurity {
            auth_enabled,
            token: token.map(str::to_string),
            llm: Arc::new(crate::llm_provider::ServeLlm {
                registry: Some(
                    whcode_app::llm::ProviderRegistry::from_profiles(vec![profile])
                        .expect("注册表"),
                ),
                registry_error: None,
                factory: Arc::new(crate::llm_provider::LocalProviderFactory::default()),
                cancel_dir: whcode_app::llm::cancel_dir_from_env(),
                shell: None,
                lsp: None,
                subagents: true,
            }),
            ..ServeSecurity::loopback()
        }
    }

    /// 测试用 turn 槽位：每个用例一份，避免用例间共享计数。
    fn turn_slots() -> Arc<std::sync::atomic::AtomicUsize> {
        Arc::new(std::sync::atomic::AtomicUsize::new(0))
    }

    /// 测试用 turn 工作线程连接槽（ADR-058）：未接线路径不会 spawn 工作线程，
    /// 此处仅为满足 respond 签名；独立内存库避免与用例连接纠缠。
    fn dummy_turn_conn() -> Arc<Mutex<Connection>> {
        Arc::new(Mutex::new(Connection::open_in_memory().expect("内存库")))
    }

    fn migrated_memory_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn raw_request(request: &str) -> Vec<u8> {
        request.as_bytes().to_vec()
    }

    #[test]
    fn parse_accepts_ssh_mode_with_bind() {
        let ssh: [String; 3] = ["--ssh".into(), "--bind".into(), "127.0.0.1:2222".into()];
        let cli = ServeCli::parse(&ssh).expect("解析");
        assert!(cli.ssh);
        assert!(!cli.web);
        assert_eq!(cli.bind.as_deref(), Some("127.0.0.1:2222"));
    }

    /// `serve --ssh` 装配链（fail closed）：工作区没有授权公钥清单时必须报错且错误可操作，
    /// 不得静默回退为“无授权”或“全授权”（T096、ADR-030）。
    #[test]
    fn ssh_assembly_fails_closed_without_authorized_keys() {
        use crate::config::Config;
        let dir = std::env::temp_dir().join(format!("whcode-serve-ssh-{}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        let config = Config::for_workspace(&dir);
        let outcome = serve_ssh(&dir, &config, None);
        let _ = std::fs::remove_dir_all(&dir);
        let err = outcome.expect_err("缺授权清单必须失败");
        assert!(
            err.message.contains("authorized_keys"),
            "错误必须指明缺什么、怎么补：{err}"
        );
    }

    #[test]
    fn parse_requires_exactly_one_mode() {
        let web: [String; 1] = ["--web".into()];
        assert!(ServeCli::parse(&web).expect("解析").web);
        let both: [String; 2] = ["--web".into(), "--ssh".into()];
        let err = ServeCli::parse(&both).expect_err("--web 与 --ssh 只能选其一");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let none: [String; 0] = [];
        assert!(ServeCli::parse(&none).is_err(), "缺模式必须报错");
        let unknown: [String; 1] = ["--port".into()];
        let err = ServeCli::parse(&unknown).expect_err("未知参数必须报错");
        assert!(err.message.contains("--web"), "错误须列出可用参数：{err}");
        // 带值参数解析。
        let with_bind: [String; 2] = ["--web".into(), "--bind".into()];
        assert!(ServeCli::parse(&with_bind).is_err(), "--bind 缺值必须报错");
        // --token-file：缺值报错；有值时解析为路径（ADR-023）。
        let with_token: [String; 2] = ["--web".into(), "--token-file".into()];
        assert!(
            ServeCli::parse(&with_token).is_err(),
            "--token-file 缺值必须报错"
        );
        let token_file: [String; 3] = [
            "--web".into(),
            "--token-file".into(),
            "C:/tmp/token.txt".into(),
        ];
        assert_eq!(
            ServeCli::parse(&token_file).expect("解析").token_file,
            Some(std::path::PathBuf::from("C:/tmp/token.txt"))
        );
    }

    /// 装配路由：静态资产、API（ADR-022 Origin 语义）、写命令、404 与 WS 握手。
    #[test]
    fn assembled_routes_serve_static_api_and_ws_handshake() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let security = ServeSecurity::loopback();
        let mut send = |request: &str| {
            respond(
                &mut conn,
                &dummy_turn_conn(),
                &raw_request(request),
                &actor,
                &security,
                None,
                &turn_slots(),
                None,
            )
        };

        // 静态资产（GET）。
        let reply = send("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        assert_eq!(reply.response.status, 200);
        assert_eq!(
            reply.response.header("content-type"),
            Some("text/html; charset=utf-8")
        );
        assert!(String::from_utf8_lossy(&reply.response.body).contains("WHCode"));
        let reply = send("GET /app.js HTTP/1.1\r\n\r\n");
        assert!(
            reply
                .response
                .header("content-type")
                .is_some_and(|value| value.starts_with("text/javascript"))
        );
        // 带查询串的首页（`/?session=`）必须命中静态路由（回归：曾落 404）。
        let reply = send("GET /?session=S-DEMO-1 HTTP/1.1\r\n\r\n");
        assert_eq!(reply.response.status, 200);
        assert!(String::from_utf8_lossy(&reply.response.body).contains("WHCode"));

        // POST 不属于静态路由 → 404。
        let reply = send("POST / HTTP/1.1\r\n\r\n");
        assert_eq!(reply.response.status, 404);

        // API：回环模式缺 Origin 放行（ADR-022）；数据为空数组（正确的空）。
        let reply = send("GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        assert_eq!(reply.response.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
        assert_eq!(body["schema_version"], SCHEMA_VERSION);
        assert_eq!(body["sessions"], serde_json::json!([]));

        // 写命令（FR-609）：POST + JSON 体 → 201 创建；随后列表可见。
        let payload = r#"{"title":"装配根写命令"}"#;
        let reply = send(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{payload}",
            payload.len()
        ));
        assert_eq!(reply.response.status, 201);
        let body: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
        assert_eq!(body["session"]["title"], "装配根写命令");

        // API：非回环 Origin 拒绝（威胁模型不变）。
        let reply = send("GET /api/sessions HTTP/1.1\r\norigin: http://evil.example\r\n\r\n");
        assert_eq!(reply.response.status, 403);

        // WS：缺 Sec-WebSocket-Key → 400；有 key → 101 + 升级标记（订阅复用）。
        let reply = send("GET /ws HTTP/1.1\r\n\r\n");
        assert_eq!(reply.response.status, 400);
        let reply = send("GET /ws HTTP/1.1\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n");
        assert_eq!(reply.response.status, 101);
        assert!(
            reply.ws_upgrade,
            "握手成功必须标记升级（连接保持进入订阅复用，不再立即关闭）"
        );

        // 未知 API 路径 → 404。
        let reply = send("GET /api/nope HTTP/1.1\r\n\r\n");
        assert_eq!(reply.response.status, 404);
    }

    /// 无 JS 兜底（Check 229）：首页由服务端直出会话快照，标题必须转义。
    #[test]
    fn index_page_renders_readonly_snapshot_server_side() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let security = ServeSecurity::loopback();
        let payload = r#"{"title":"<script>alert(1)</script> 只读标题"}"#;
        let create = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{payload}",
                payload.len()
            )),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(
            create.response.status,
            201,
            "{}",
            String::from_utf8_lossy(&create.response.body)
        );

        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(reply.response.status, 200);
        let body = String::from_utf8_lossy(&reply.response.body).into_owned();
        assert!(body.contains("<noscript>"), "无 JS 时必须有只读快照");
        assert!(body.contains("只读快照"), "快照必须有可读标题");
        assert!(
            body.contains("&lt;script&gt;alert(1)&lt;/script&gt; 只读标题"),
            "数据库文本必须经 HTML 转义"
        );
        assert!(
            !body.contains("<script>alert(1)</script>"),
            "不得把会话标题原样注入 HTML"
        );
    }

    /// ADR-120 §7：Web 会话创建路由成功后自动触发 `session_start`——已信任 Hook 受限执行
    /// 并写执行审计（可归因）；证明 web 路由层接线（`workspace_root` 经装配根注入）。
    #[test]
    fn web_session_new_route_dispatches_trusted_session_start_hook() {
        let workspace =
            std::env::temp_dir().join(format!("whcode-serve-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&workspace);
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode").join("hooks.json"),
            r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
        )
        .expect("写配置");

        // 文件库：授权清单按工作区路径定位（ADR-135），Hook 分派线程与测试线程共享同一来源。
        let mut conn = Connection::open(workspace.join("whcode.duckdb")).expect("打开库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        // 写持久信任（指纹匹配），使 session_start Hook 进入 ready。
        let registry = whcode_app::hooks::load_workspace_hooks(&workspace).expect("加载");
        let fingerprint = registry.hooks()[0].fingerprint();
        whcode_app::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
            .expect("授权句柄")
            .update(|auth| {
                auth.hook_trust
                    .push(whcode_app::workspace_auth::HookTrustEntry {
                        hook_id: "notify".to_string(),
                        fingerprint,
                    });
            })
            .expect("写信任");

        let actor = actor_with_all_capabilities("tester");
        let payload = r#"{"title":"web 会话"}"#;
        let create = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{payload}",
                payload.len()
            )),
            &actor,
            &ServeSecurity::loopback(),
            Some(&workspace),
            &turn_slots(),
            None,
        );
        assert_eq!(
            create.response.status,
            201,
            "{}",
            String::from_utf8_lossy(&create.response.body)
        );

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE target = 'hook:notify' AND id LIKE 'A-hook-run-%'",
                [],
                |row| row.get(0),
            )
            .expect("查询审计");
        assert_eq!(count, 1, "web 会话创建应触发 session_start 并写执行审计");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// 认证边界（ADR-022）：启用认证时首页不注入业务数据（浏览器导航无法带 Bearer 头）。
    #[test]
    fn index_page_withholds_snapshot_when_auth_enabled() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let payload = r#"{"title":"认证模式秘密标题"}"#;
        let create = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{payload}",
                payload.len()
            )),
            &actor,
            &ServeSecurity::loopback(),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(create.response.status, 201);

        let authenticated = ServeSecurity {
            auth_enabled: true,
            token: Some("secret-token".to_string()),
            origins: vec!["http://127.0.0.1".to_string()],
            ..ServeSecurity::loopback()
        };
        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
            &actor,
            &authenticated,
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(reply.response.status, 200);
        let body = String::from_utf8_lossy(&reply.response.body).into_owned();
        assert!(
            !body.contains("认证模式秘密标题"),
            "认证模式不得直出会话数据（ADR-022）"
        );
        assert!(body.contains("<noscript>"), "仍需无 JS 说明");
        assert!(body.contains("仅在本机回环模式"), "必须写明快照的提供条件");
        assert!(
            !body.contains("<!-- WHCODE_INITIAL_VIEW -->"),
            "标记必须被替换"
        );
    }

    /// 安全审计：声明超大的 content-length 不得因 usize 回绕被判为完整请求。
    #[test]
    fn judge_request_rejects_overflowing_content_length() {
        let mut buf =
            b"POST /api/x HTTP/1.1\r\ncontent-length: 18446744073709551615\r\n\r\n".to_vec();
        let mut header_end = None;
        let mut content_length = 0;
        let outcome = judge_request(&mut buf, &mut header_end, &mut content_length, 64 * 1024);
        assert!(
            matches!(outcome, RequestOutcome::Oversize),
            "越限必须 400，不得判为完整"
        );
        assert_eq!(content_length, usize::MAX, "解析值原样保留，判定靠饱和加法");

        // 正例：正常长度仍判完整。
        let mut ok = b"POST /api/x HTTP/1.1\r\ncontent-length: 2\r\n\r\n{}".to_vec();
        let mut header_end = None;
        let mut content_length = 0;
        let outcome = judge_request(&mut ok, &mut header_end, &mut content_length, 64 * 1024);
        assert!(matches!(outcome, RequestOutcome::Complete(_)));
    }

    /// 地址边界（ADR-023）：SSH 与 Web 同口径，公网/通配拒绝启动。
    #[test]
    fn ssh_bind_policy_allows_loopback_and_lan_only() {
        for ok in [
            "127.0.0.1:0",
            "127.0.0.1:22",
            "192.168.1.5:22",
            "10.0.0.2:22",
        ] {
            super::validate_ssh_bind(ok)
                .unwrap_or_else(|err| panic!("{ok} 应允许：{}", err.message));
        }
        for bad in ["0.0.0.0:22", "8.8.8.8:22", "::1:22"] {
            let err = super::validate_ssh_bind(bad).expect_err("公网/通配必须拒绝");
            assert!(err.message.contains("局域网"), "{}", err.message);
        }
    }

    /// 认证边界（ADR-022）：启用认证时证书设置页不直出证书库状态。
    #[test]
    fn settings_page_withholds_cert_status_when_auth_enabled() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let dir =
            std::env::temp_dir().join(format!("whcode-serve-settings-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        let paths = CertPaths::for_workspace(&dir);
        whcode_app::cert::ensure_initialized(&paths, &["127.0.0.1".to_string()], 1_793_000_000_000)
            .expect("初始化证书库");
        let security = ServeSecurity {
            auth_enabled: true,
            token: Some("secret-token".to_string()),
            certs: Some(ServeCerts {
                paths,
                probe: crate::cert_probe::LlmCertProbe,
                restart_required: std::sync::atomic::AtomicBool::new(false),
                listen: None,
            }),
            ..ServeSecurity::loopback()
        };
        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request("GET /settings/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(reply.response.status, 200);
        let body = String::from_utf8_lossy(&reply.response.body).into_owned();
        assert!(body.contains("认证已启用"), "{body}");
        assert!(
            !body.contains("ca-builtin.pem") && !body.contains("server-key.pem"),
            "认证模式不得直出证书库路径：{body}"
        );
    }

    /// 截断必须显式（信号链完备）：超过上限时写明“可能还有更多”，而不是静默切掉。
    #[test]
    fn index_page_flags_truncated_snapshot_instead_of_silent_cut() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let security = ServeSecurity::loopback();
        for index in 1..=(INITIAL_SESSION_LIMIT + 1) {
            let payload = format!(r#"{{"title":"会话 {index}"}}"#);
            let create = respond(
                &mut conn,
                &dummy_turn_conn(),
                &raw_request(&format!(
                    "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\n\r\n{payload}",
                    payload.len()
                )),
                &actor,
                &security,
                None,
                &turn_slots(),
                None,
            );
            assert_eq!(
                create.response.status,
                201,
                "第 {index} 个会话创建失败：{}",
                String::from_utf8_lossy(&create.response.body)
            );
        }

        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        let body = String::from_utf8_lossy(&reply.response.body).into_owned();
        assert_eq!(
            body.matches("<li><code>").count(),
            INITIAL_SESSION_LIMIT,
            "快照必须严格截到上限"
        );
        assert!(
            body.contains("noscript-truncated"),
            "超限时必须写明列表已截断"
        );
    }

    #[test]
    fn content_length_and_reason_helpers() {
        assert_eq!(
            header_content_length(b"GET / HTTP/1.1\r\ncontent-length: 12\r\n"),
            12
        );
        assert_eq!(
            header_content_length(b"GET / HTTP/1.1\r\nx-other: 1\r\n"),
            0
        );
        assert_eq!(reason(200), "OK");
        assert_eq!(reason(101), "Switching Protocols");
        assert_eq!(reason(418), "");
        assert_eq!(WORKSPACE_DB_FILE, "whcode.duckdb");
        let reply = Reply::plain(whcode_web::api::HttpResponse::text(200, "x"));
        assert!(!reply.ws_upgrade);
    }

    /// 演示 actor 的能力语义：web-local 全授（单用户本机 harness，与 TUI 同一用户）。
    #[test]
    fn local_actor_has_read_capabilities() {
        let actor: Actor = actor_with_all_capabilities("web-local");
        assert!(!actor.id.is_empty());
        assert!(!actor.capabilities.is_empty(), "本机用户必须具备能力集合");
    }

    /// 装配根接线（T190）：`respond` 注入证书上下文后 `/api/certs` 可用；
    /// 未接线时返回 `invalid_state`（不伪装成功），且响应始终不含私钥。
    #[test]
    fn cert_api_is_wired_through_serve_security() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let request = raw_request("GET /api/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");

        // 未接线（测试默认 loopback）：明确 invalid_state。
        let unwired = respond(
            &mut conn,
            &dummy_turn_conn(),
            &request,
            &actor,
            &ServeSecurity::loopback(),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(unwired.response.status, 400);
        let body: serde_json::Value = serde_json::from_slice(&unwired.response.body).expect("JSON");
        assert_eq!(body["code"], "invalid_state");
        assert!(body["message"].as_str().unwrap_or("").contains("未接线"));

        // 接线：临时工作区证书库初始化后 200，状态可见且不含私钥。
        let dir = std::env::temp_dir().join(format!("whcode-serve-cert-{}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        let paths = CertPaths::for_workspace(&dir);
        let sans = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        whcode_app::cert::ensure_initialized(&paths, &sans, 1_793_000_000_000)
            .expect("初始化证书库");
        let security = ServeSecurity {
            certs: Some(ServeCerts {
                paths,
                probe: crate::cert_probe::LlmCertProbe,
                restart_required: std::sync::atomic::AtomicBool::new(false),
                // 测试不绑定真实监听地址：连通性校验不进入“自探本进程”分支。
                listen: None,
            }),
            ..ServeSecurity::loopback()
        };
        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &request,
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            reply.response.status,
            200,
            "{}",
            String::from_utf8_lossy(&reply.response.body)
        );
        let body = String::from_utf8_lossy(&reply.response.body);
        assert!(!body.contains("PRIVATE KEY"), "状态响应不得含私钥：{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["inbound"]["mode"], "builtin");
    }

    /// 设置页（T190/FR-627）：`GET /settings/certs` 服务端直出只读摘要——未接线与接线
    /// 都返回 200 HTML（不是 404/500 空页），摘要含文件路径与重启标记，且不含私钥；
    /// `/settings.js` 作为静态资产可达。
    #[test]
    fn settings_page_is_served_with_readonly_summary() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("tester");
        let page = raw_request("GET /settings/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");

        // 未接线：明确“未接线”，不渲染成“没有证书”。
        let unwired = respond(
            &mut conn,
            &dummy_turn_conn(),
            &page,
            &actor,
            &ServeSecurity::loopback(),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(unwired.response.status, 200, "设置页不得 404/500 空页");
        assert!(
            unwired
                .response
                .header("content-type")
                .unwrap_or_default()
                .starts_with("text/html")
        );
        assert_eq!(unwired.response.header("cache-control"), Some("no-store"));
        let body = String::from_utf8_lossy(&unwired.response.body);
        assert!(body.contains("<noscript>"), "必须有服务端直出摘要");
        assert!(body.contains("未初始化或未接线"), "{body}");
        assert!(
            body.contains("data-theme=\"amoled-night\""),
            "默认主题必须注入（与首页同机制）：{body}"
        );

        // 接线：摘要含证书库路径与重启标记；任何字段都不含私钥内容。
        let dir =
            std::env::temp_dir().join(format!("whcode-serve-settings-{}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        let paths = CertPaths::for_workspace(&dir);
        let sans = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        whcode_app::cert::ensure_initialized(&paths, &sans, 1_793_000_000_000)
            .expect("初始化证书库");
        let security = ServeSecurity {
            certs: Some(ServeCerts {
                paths,
                probe: crate::cert_probe::LlmCertProbe,
                restart_required: std::sync::atomic::AtomicBool::new(true),
                listen: None,
            }),
            ..ServeSecurity::loopback()
        };
        let wired = respond(
            &mut conn,
            &dummy_turn_conn(),
            &page,
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(wired.response.status, 200);
        let body = String::from_utf8_lossy(&wired.response.body);
        assert!(
            body.contains("ca-builtin.pem"),
            "摘要必须给出证书库路径：{body}"
        );
        assert!(
            body.contains("server-cert.pem") && body.contains("server-key.pem"),
            "摘要必须给出入站证书与私钥路径：{body}"
        );
        assert!(
            body.contains("重启后生效：是"),
            "会话内的重启标记必须如实呈现：{body}"
        );
        assert!(!body.contains("PRIVATE KEY"), "页面不得含私钥：{body}");

        // 脚本资产：`/settings.js` 走静态白名单，非空且声明原生 ESM 的 API 路径。
        let script = raw_request("GET /settings.js HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        let reply = respond(
            &mut conn,
            &dummy_turn_conn(),
            &script,
            &actor,
            &ServeSecurity::loopback(),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(reply.response.status, 200);
        assert!(
            reply
                .response
                .header("content-type")
                .unwrap_or_default()
                .starts_with("text/javascript")
        );
        let body = String::from_utf8_lossy(&reply.response.body);
        assert!(
            body.contains("/api/certs"),
            "设置页脚本必须走受控 API：{body}"
        );
    }

    /// steer 端点（z.A.002／FR-808，ADR-100）：已登记队列投喂成功并进入同一队列；
    /// 无活跃 turn、空文本、满队列一律 `invalid_state` 400（背压，不阻塞、不丢已有）。
    #[test]
    fn steer_route_accepts_registered_queue_and_backpressures() {
        let security = ServeSecurity::loopback();
        let request = |session: &str, text: &str| {
            let body = format!("{{\"session\":\"{session}\",\"text\":\"{text}\"}}");
            let raw = format!(
                "POST /api/chat/steer HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            api::parse_request(&raw_request(&raw)).expect("解析请求")
        };

        // 无活跃 turn：拒绝，不把投喂当新 turn 的起点。
        let reply = steer_route(&security, &request("S-1", "x"));
        assert_eq!(reply.response.status, 400, "无活跃 turn 必须拒绝");
        let envelope: serde_json::Value =
            serde_json::from_slice(&reply.response.body).expect("JSON");
        assert_eq!(envelope["code"], "invalid_state");

        // 登记队列：投喂成功，且进入 turn 侧同一队列（长度证明同一队列）。
        let handle = security.steer.register("S-2");
        let reply = steer_route(&security, &request("S-2", "纠偏"));
        assert_eq!(reply.response.status, 200);
        assert_eq!(handle.len(), 1, "端点与 turn 必须看到同一队列");

        // 空文本：拒绝（与 turn 内 send 同口径），不入队。
        let reply = steer_route(&security, &request("S-2", "   "));
        assert_eq!(reply.response.status, 400, "空文本必须拒绝");
        assert_eq!(handle.len(), 1, "空文本不得入队");

        // 满队列：背压拒绝，已有条目保留（长度不再增长）。
        while handle.len() < whcode_app::turn::STEER_QUEUE_CAPACITY {
            let index = handle.len();
            handle.send(format!("t{index}")).expect("填满队列");
        }
        let reply = steer_route(&security, &request("S-2", "第五"));
        assert_eq!(reply.response.status, 400, "满队列必须背压");
        let envelope: serde_json::Value =
            serde_json::from_slice(&reply.response.body).expect("JSON");
        assert_eq!(envelope["code"], "invalid_state");
        assert_eq!(
            handle.len(),
            whcode_app::turn::STEER_QUEUE_CAPACITY,
            "背压不得丢已有条目（满容量保持不变；FIFO 保序见 turn 的 handle 测试）"
        );
    }

    /// P0 安全回归：turn 拦截会写库并消耗 LLM 凭据，认证与 Origin 必须在拦截之前
    /// （ADR-023）。三项断言分别覆盖：缺 Bearer 拒绝、非允许 Origin 拒绝、持合法
    /// Bearer 仍走拦截——拒绝路径一律不得 spawn turn（`turn_pending` 为 `None`）。
    #[test]
    fn llm_run_requires_auth_before_turn_intercept() {
        fn request(extra_header: &str) -> Vec<u8> {
            let body = r#"{"session":"S-ABSENT","provider":"p","prompt":"hi"}"#;
            raw_request(&format!(
                "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\n{extra_header}\
                 content-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            ))
        }

        let mut conn = migrated_memory_conn();
        let turn_conn = Arc::new(Mutex::new(migrated_memory_conn()));
        let actor = actor_with_all_capabilities("tester");

        // ① 认证启用 + 无 Authorization：拦截之前即拒绝，不产生 turn。
        let denied = respond(
            &mut conn,
            &turn_conn,
            &request(""),
            &actor,
            &wired_security(true, Some("secret")),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(denied.response.status, 403, "缺 Bearer 必须在拦截之前拒绝");
        let envelope: serde_json::Value =
            serde_json::from_slice(&denied.response.body).expect("错误信封为 JSON");
        assert_eq!(envelope["code"], "permission_denied");
        assert!(denied.turn_pending.is_none(), "认证失败不得 spawn turn");

        // ② Origin 不在允许集（DNS rebinding 场景）：同样拒绝且不产生 turn。
        let blocked = respond(
            &mut conn,
            &turn_conn,
            &request("origin: http://evil.example\r\n"),
            &actor,
            &wired_security(false, None),
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(blocked.response.status, 403, "非允许 Origin 必须拒绝");
        assert!(blocked.turn_pending.is_none(), "Origin 拒绝不得 spawn turn");

        // ③ 持合法 Bearer：守卫放行，仍转入 turn 拦截；会话不存在使 worker 快速
        //    失败（不触网），这里 join 掉工作线程以免测试退出时悬挂。
        let mut allowed = respond(
            &mut conn,
            &turn_conn,
            &request("authorization: Bearer secret\r\n"),
            &actor,
            &wired_security(true, Some("secret")),
            None,
            &turn_slots(),
            None,
        );
        assert!(allowed.turn_pending.is_some(), "认证通过必须仍走 turn 拦截");
        if let Some(worker) = allowed
            .turn_pending
            .as_mut()
            .and_then(|pending| pending.worker.take())
        {
            let _ = worker.join();
        }
    }

    /// M9：delta 帧必须带会话与请求标识；丢帧以 `llm.loss` 公开（不是静默）。
    #[test]
    fn turn_stream_frames_carry_identity_and_loss() {
        let frames = turn_stream_frames(
            "S-1",
            Some("R-9"),
            &[(0, "你".to_string()), (1, "好".to_string())],
            3,
        );
        assert_eq!(frames.len(), 3);
        let first: serde_json::Value = serde_json::from_slice(&frames[0]).expect("JSON");
        assert_eq!(first["type"], "llm.chunk");
        assert_eq!(first["session"], "S-1");
        assert_eq!(first["request_id"], "R-9");
        assert_eq!(first["index"], 0);
        assert_eq!(first["delta"], "你");
        let loss: serde_json::Value = serde_json::from_slice(&frames[2]).expect("JSON");
        assert_eq!(loss["type"], "llm.loss");
        assert_eq!(loss["dropped"], 3);
        assert_eq!(loss["session"], "S-1");
    }

    /// M3：槽位已满时必须 503 + `backpressure` + `Retry-After`，且不 spawn 工作线程。
    #[test]
    fn turn_slot_limit_rejects_with_backpressure() {
        let slots = Arc::new(std::sync::atomic::AtomicUsize::new(MAX_ACTIVE_TURNS));
        let body = r#"{"session":"S-1","provider":"p","prompt":"hi"}"#;
        let raw = raw_request(&format!(
            "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        ));
        let request = api::parse_request(&raw).expect("解析请求");
        let security = wired_security(false, None);
        let intercept = turn_intercept(
            &dummy_turn_conn(),
            &actor_with_all_capabilities("tester"),
            &security,
            None,
            &request,
            &slots,
            None,
            &security.steer,
        );
        match intercept {
            TurnIntercept::Busy(response) => {
                assert_eq!(response.status, 503);
                let envelope: serde_json::Value =
                    serde_json::from_slice(&response.body).expect("JSON");
                assert_eq!(envelope["code"], "backpressure");
                assert_eq!(envelope["retryable"], true);
                assert!(
                    response
                        .headers
                        .iter()
                        .any(|(name, _)| name == "retry-after"),
                    "繁忙响应必须带 Retry-After"
                );
            }
            _ => panic!("槽位已满必须拒绝"),
        }
    }

    /// M3：worker 退出（含失败路径）即归还槽位，计数不泄漏。
    #[test]
    fn turn_slot_released_when_worker_exits() {
        let slots = turn_slots();
        let body = r#"{"session":"S-ABSENT","provider":"p","prompt":"hi"}"#;
        let raw = raw_request(&format!(
            "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        ));
        let request = api::parse_request(&raw).expect("解析请求");
        let security = wired_security(false, None);
        let reply = turn_intercept(
            &dummy_turn_conn(),
            &actor_with_all_capabilities("tester"),
            &security,
            None,
            &request,
            &slots,
            None,
            &security.steer,
        );
        let TurnIntercept::Pending(mut reply) = reply else {
            panic!("LLM 已接线必须转入工作线程");
        };
        assert_eq!(slots.load(Ordering::Acquire), 1, "spawn 即占槽");
        let pending = reply.turn_pending.take().expect("通道组");
        pending.worker.expect("worker").join().expect("join");
        assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
    }

    /// M7：完成通道断开（worker panic／发送端先行销毁）→ 结构化失败收敛。
    #[test]
    fn turn_pending_aborted_channel_converges_to_failure() {
        let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel(4);
        drop(progress_tx);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        drop(done_tx);
        let mut client = dummy_client();
        client.phase = Phase::TurnPending {
            session: "S-1".to_string(),
            request_id: None,
            progress: progress_rx,
            done: done_rx,
            worker: None,
            dropped: Arc::new(AtomicU64::new(0)),
        };
        let mut state = BroadcastState::new();
        let mut progressed = false;
        let mut clients = [client];
        let (subagent_spawn_tx, _subagent_spawn_rx) =
            std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
        drain_turn_pending(
            &mut clients,
            &mut state,
            &mut progressed,
            &subagent_spawn_tx,
        );
        match &clients[0].phase {
            Phase::Writing { buf, .. } => {
                let text = String::from_utf8_lossy(buf);
                assert!(text.contains("500"), "应写 500 信封：{text}");
                assert!(
                    text.contains("\"code\":\"internal\""),
                    "应给结构化错误：{text}"
                );
            }
            _ => panic!("必须收敛为响应写出，不得悬挂在 TurnPending"),
        }
    }

    /// M4：turn 期间取消与 WS 握手仍可达（都不触库）；其余请求 503 `backpressure`。
    #[test]
    fn busy_degrade_keeps_cancel_and_ws_reachable() {
        let security = wired_security(false, None);
        let actor = actor_with_all_capabilities("tester");
        let cancel_body = r#"{"request_id":"R-1"}"#;
        let cancel_raw = raw_request(&format!(
            "POST /api/llm/cancel HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{cancel_body}",
            cancel_body.len()
        ));
        let cancel = busy_or_static(&cancel_raw, &security, &actor);
        assert_ne!(cancel.response.status, 503, "取消在 turn 期间必须可达");
        let ws = busy_or_static(
            &raw_request(
                "GET /ws HTTP/1.1\r\nhost: 127.0.0.1\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            ),
            &security,
            &actor,
        );
        assert!(
            ws.ws_upgrade && ws.response.status == 101,
            "WS 握手在 turn 期间必须可达"
        );
        let other = busy_or_static(
            &raw_request("GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
            &security,
            &actor,
        );
        assert_eq!(other.response.status, 503);
        let envelope: serde_json::Value =
            serde_json::from_slice(&other.response.body).expect("JSON");
        assert_eq!(envelope["code"], "backpressure");
    }

    // ── 真实 socket 测试（Check 199/209 证据）───────────────────────────────
    /// 测试服务器：内存库 + 随机端口。服务器线程与测试线程经 `Connection::try_clone`
    /// 共享同一内存库实例（DuckDB 同实例多连接）；起线程属测试基建，生产路径零新增
    /// 线程（NFR-211）。
    struct TestServer {
        addr: SocketAddr,
        /// 测试侧连接：直接 INSERT 事件驱动广播。
        conn: Connection,
        /// ADR-096：停止标志与线程句柄。Drop 时置位并 join——serve_loop 线程若在
        /// 进程退出时仍运行，会与 DuckDB 静态注册表析构竞争（A2 SIGSEGV 根因）。
        shutdown: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            // 句柄被移交（如 TlsTestServer）时不在此停服，由接收方负责。
            if let Some(handle) = self.handle.take() {
                self.shutdown.store(true, Ordering::Relaxed);
                let _ = handle.join();
            }
        }
    }

    /// 明文档位测试服务器（`--tls off` 的既有语义回归）。
    fn spawn_test_server() -> TestServer {
        spawn_loop_server(None)
    }

    /// 起一个真实服务循环（测试基建线程；生产路径零新增线程，NFR-211）。
    fn spawn_loop_server(tls: Option<Arc<rustls::ServerConfig>>) -> TestServer {
        let conn = migrated_memory_conn();
        let server_conn = conn.try_clone().expect("克隆内存库连接");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定随机端口");
        let addr = listener.local_addr().expect("读取端口");
        let actor = actor_with_all_capabilities("test-web");
        let security = ServeSecurity::loopback();
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_flag = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("serve-loop-test".into())
            .spawn(move || {
                let _ = serve_loop(
                    listener,
                    Arc::new(Mutex::new(server_conn)),
                    actor,
                    security,
                    tls,
                    None,
                    Some(&thread_flag),
                );
            })
            .expect("启动服务器线程");
        TestServer {
            addr,
            conn,
            shutdown,
            handle: Some(handle),
        }
    }

    /// 测试用自签证书与私钥（运行期生成，不写入仓库、不进日志）。
    fn test_material() -> (String, String) {
        let key = rcgen::KeyPair::generate().expect("生成测试私钥");
        let params =
            rcgen::CertificateParams::new(vec!["localhost".to_string()]).expect("证书参数");
        let cert = params.self_signed(&key).expect("生成测试证书");
        (cert.pem(), key.serialize_pem())
    }

    /// TLS 测试服务器（服务循环与明文测试共用同一实现，只多一份 `ServerConfig`）。
    /// 内嵌 `TestServer` 以复用其 Drop（有序停服）；`Deref` 让 `server.addr`／
    /// `server.conn` 的使用点保持不变。
    struct TlsTestServer {
        inner: TestServer,
        /// 叶子证书（客户端信任根）。
        cert: CertificateDer<'static>,
    }

    impl std::ops::Deref for TlsTestServer {
        type Target = TestServer;
        fn deref(&self) -> &TestServer {
            &self.inner
        }
    }

    fn spawn_tls_test_server() -> TlsTestServer {
        let (cert_pem, key_pem) = test_material();
        let cert = CertificateDer::from_pem_slice(cert_pem.as_bytes()).expect("证书 DER");
        let config = tls::server_config(&cert_pem, &key_pem).expect("TLS 服务端配置");
        TlsTestServer {
            inner: spawn_loop_server(Some(config)),
            cert,
        }
    }

    /// 构造一个已占位的连接（等价于已接受但尚未泵动的明文连接）。
    fn dummy_client() -> Client {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定占位连接");
        let addr = listener.local_addr().expect("读取占位端口");
        let peer = TcpStream::connect(addr).expect("连接占位服务端");
        let (stream, _) = listener.accept().expect("接受占位连接");
        stream.set_nonblocking(true).expect("占位连接非阻塞");
        let peer_addr = stream.peer_addr().expect("占位连接对端地址");
        drop(peer);
        Client {
            io: tls::ConnIo::plain(stream),
            phase: Phase::Reading {
                buf: Vec::with_capacity(4096),
                header_end: None,
                content_length: 0,
            },
            last_active: Instant::now(),
            accepted_at: Instant::now(),
            peer: peer_addr,
            dead: false,
            csp: super::security_policy(&[]),
        }
    }

    /// Check 284：并发上限处 TLS 连接直接关闭，不进入等待队列。
    ///
    /// 预填 [`MAX_CLIENTS`] 个占位连接后让 `accept_ready` 接收第 97 条 TLS 连接；
    /// 该连接必须被关闭（EOF／RST），客户端列表保持上限，且不产生 503——TLS 握手
    /// 尚未完成，无法发送任何 HTTP 响应。
    #[test]
    fn tls_client_cap_closes_excess_without_queueing() {
        let (cert_pem, key_pem) = test_material();
        let config = tls::server_config(&cert_pem, &key_pem).expect("TLS 服务端配置");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定监听");
        listener.set_nonblocking(true).expect("监听非阻塞");
        let addr = listener.local_addr().expect("读取端口");

        let mut clients: Vec<Client> = (0..MAX_CLIENTS).map(|_| dummy_client()).collect();
        let mut peer = TcpStream::connect(addr).expect("连接第 97 条");
        peer.set_read_timeout(Some(Duration::from_secs(2)))
            .expect("读超时");
        let mut progressed = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        while !progressed && Instant::now() < deadline {
            accept_ready(
                &listener,
                &mut clients,
                &mut progressed,
                Some(&config),
                &super::security_policy(&[]),
            );
            if !progressed {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(progressed, "第 97 条连接必须被 accept 观察到");
        assert_eq!(
            clients.len(),
            MAX_CLIENTS,
            "超限连接不得进入客户端列表（不静默排队）"
        );

        let mut buf = [0u8; 64];
        match peer.read(&mut buf) {
            Ok(0) => {}
            Err(err) if err.kind() == ErrorKind::ConnectionReset => {}
            other => panic!("TLS 超限连接必须直接关闭（EOF／RST），实际 {other:?}"),
        }
    }

    /// Check 284：HTTP 请求累积超过上限时返回 400，不无界增长缓冲。
    #[test]
    fn oversized_http_request_is_rejected_without_unbounded_buffer() {
        let server = spawn_test_server();
        let mut stream = TcpStream::connect(server.addr).expect("连接测试服务器");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("读超时");
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .expect("写超时");

        let body_len = whcode_web::security::MAX_MESSAGE_BYTES + 32 * 1024;
        let head = format!(
            "POST /api/sessions HTTP/1.1\r\nhost: localhost\r\ncontent-length: {body_len}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).expect("写请求头");
        // 服务端在累积超过上限后会立即回 400 并关闭；写体可能因提前关闭而失败，
        // 这不是失败判据，响应才是。
        let body = vec![b'x'; body_len];
        let _ = stream.write_all(&body);

        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        let text = String::from_utf8_lossy(&response);
        assert!(
            text.contains("400"),
            "超过请求上限必须返回 400（实际：{text}）"
        );
    }

    /// TLS 客户端（阻塞 socket + `StreamOwned`：握手在首次读写时完成）。
    struct TlsClient {
        stream: rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
    }

    fn tls_connect(addr: SocketAddr, cert: &CertificateDer<'static>) -> TlsClient {
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert.clone()).expect("加入信任根");
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(rustls::DEFAULT_VERSIONS)
        .expect("客户端协议版本")
        .with_root_certificates(roots)
        .with_no_client_auth();
        let session = rustls::ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("localhost").expect("服务器名"),
        )
        .expect("客户端会话");
        let tcp = TcpStream::connect(addr).expect("连接 TLS 测试服务器");
        tcp.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("读超时");
        tcp.set_write_timeout(Some(Duration::from_secs(5)))
            .expect("写超时");
        TlsClient {
            stream: rustls::StreamOwned::new(session, tcp),
        }
    }

    fn seed_event(conn: &Connection, session_id: &str, seq: i64, payload: &str) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
            params![seq, format!("E-{seq}"), session_id, payload],
        )
        .expect("插入事件");
    }

    /// 建立并完成 WS 握手（RFC 6455 §1.3 示例 key），返回升级后的 socket。
    fn ws_connect(addr: SocketAddr) -> TcpStream {
        let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
        stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("设置读超时");
        // RFC 6455 §1.3 的示例 nonce：公开测试向量，不是凭据。
        let handshake_sample = "dGhlIHNhbXBsZSBub25jZQ==";
        let request = format!(
            "GET /ws HTTP/1.1\r\nhost: {addr}\r\nsec-websocket-key: {handshake_sample}\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).expect("写握手请求");
        let head = read_http_head(&mut stream);
        assert!(head.starts_with("HTTP/1.1 101"), "握手必须 101：{head}");
        assert!(
            head.contains(accept_key(handshake_sample).as_str()),
            "Sec-WebSocket-Accept 必须匹配（RFC 6455 §1.3）"
        );
        stream
    }

    /// 读取 HTTP 响应头（至 `\r\n\r\n`；上限 5 s）。明文与 TLS 流共用。
    fn read_http_head(stream: &mut impl Read) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 512];
        while !buf.ends_with(b"\r\n\r\n") {
            if Instant::now() >= deadline {
                break;
            }
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => continue, // 读超时（100 ms）→ 回到 deadline 判定
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// 读取完整 HTTP 响应（头 + 按 `content-length` 取体）；明文与 TLS 流共用。
    fn read_http_response(stream: &mut impl Read) -> (String, Vec<u8>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 512];
        let mut head_end: Option<usize> = None;
        let mut body_len = 0usize;
        loop {
            if head_end.is_none()
                && let Some(position) = find_subsequence(&buf, b"\r\n\r\n")
            {
                head_end = Some(position + 4);
                body_len = header_content_length(&buf[..position]);
            }
            if let Some(end) = head_end
                && buf.len() >= end + body_len
            {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => continue,
            }
        }
        let end = head_end.unwrap_or(buf.len()).min(buf.len());
        let head = String::from_utf8_lossy(&buf[..end]).into_owned();
        (head, buf[end..].to_vec())
    }

    /// 从持久缓冲读出一个服务端帧（不掩码）；缓冲跨调用保留残余字节——一次 read
    /// 可能带回多帧，逐帧消费不得丢弃。到 deadline 未齐或对端关闭返回 `None`。
    fn read_server_frame(
        buf: &mut Vec<u8>,
        stream: &mut impl Read,
        deadline: Instant,
    ) -> Option<(u8, Vec<u8>)> {
        let mut chunk = [0u8; 4096];
        loop {
            if let Some((header_len, total, opcode)) = try_parse_server_frame(buf) {
                let payload = buf[header_len..total].to_vec();
                buf.drain(..total);
                return Some((opcode, payload));
            }
            if Instant::now() >= deadline {
                return None;
            }
            match stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => continue, // 读超时（100 ms）→ 回到 deadline 判定
            }
        }
    }

    /// 尝试从缓冲解析一个完整服务端帧；返回（帧头长，帧总长，opcode）。未齐返回 `None`。
    fn try_parse_server_frame(buf: &[u8]) -> Option<(usize, usize, u8)> {
        if buf.len() < 2 {
            return None;
        }
        let opcode = buf[0] & 0x0F;
        let (header_len, payload_len) = match (buf[1] & 0x7F) as usize {
            126 => {
                if buf.len() < 4 {
                    return None;
                }
                (4, u16::from_be_bytes([buf[2], buf[3]]) as usize)
            }
            127 => {
                if buf.len() < 10 {
                    return None;
                }
                (
                    10,
                    u64::from_be_bytes([
                        buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
                    ]) as usize,
                )
            }
            len7 => (2, len7),
        };
        let total = header_len + payload_len;
        if buf.len() < total {
            return None;
        }
        Some((header_len, total, opcode))
    }

    /// 同步读 `count` 个文本帧；返回（收到数，最大帧间隔，首帧时延）。
    fn drain_frames(
        stream: &mut TcpStream,
        count: usize,
        budget: Duration,
    ) -> (usize, Duration, Duration) {
        let start = Instant::now();
        let deadline = start + budget;
        let mut buf: Vec<u8> = Vec::new();
        let mut received = 0usize;
        let mut max_interval = Duration::ZERO;
        let mut last_frame = start;
        let mut first_frame = Duration::ZERO;
        while received < count {
            let Some((_opcode, _payload)) = read_server_frame(&mut buf, stream, deadline) else {
                break;
            };
            let now = Instant::now();
            if received == 0 {
                first_frame = now - start;
            } else {
                max_interval = max_interval.max(now - last_frame);
            }
            last_frame = now;
            received += 1;
        }
        (received, max_interval, first_frame)
    }

    /// 并发读帧线程（测试基建）：读 `count` 个文本帧并记录到达时刻与 `seq`；
    /// 返回原 socket 以便复用。budget 内未收满则返回已收到的部分。
    fn spawn_frame_reader(
        stream: TcpStream,
        count: usize,
        budget: Duration,
    ) -> std::thread::JoinHandle<(TcpStream, Vec<(Instant, i64)>)> {
        std::thread::Builder::new()
            .name("ws-frame-reader".into())
            .spawn(move || {
                let mut stream = stream;
                let deadline = Instant::now() + budget;
                let mut buf: Vec<u8> = Vec::new();
                let mut received = Vec::new();
                while received.len() < count && Instant::now() < deadline {
                    let Some((opcode, payload)) =
                        read_server_frame(&mut buf, &mut stream, deadline)
                    else {
                        break;
                    };
                    if opcode != 0x1 {
                        continue; // 非文本帧（不应出现）：不计数
                    }
                    let event: serde_json::Value =
                        serde_json::from_slice(&payload).expect("帧载荷为 JSON");
                    received.push((Instant::now(), event["seq"].as_i64().expect("seq 字段")));
                }
                (stream, received)
            })
            .expect("启动读帧线程")
    }

    /// 探测连接已被服务器关闭（明文/TLS 流共用；读超时视为“仍开放”）。
    fn wait_for_close(stream: &mut impl Read, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let mut probe = [0u8; 4096];
        loop {
            match stream.read(&mut probe) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(err)
                    if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut =>
                {
                    if Instant::now() >= deadline {
                        return false;
                    }
                }
                // EINTR 是信号中断，不代表连接已关闭（FreeBSD 实测）。
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return true,
            }
        }
    }

    /// 探测连接已被服务器关闭：EOF 或非超时错误；`wait` 内仅超时（连接仍开放）
    /// 返回 `false`。
    fn connection_closed(stream: &mut TcpStream, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let mut probe = [0u8; 4096];
        loop {
            match stream.read(&mut probe) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(err)
                    if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut =>
                {
                    if Instant::now() >= deadline {
                        return false;
                    }
                }
                // EINTR 是信号中断，不代表连接已关闭（FreeBSD 实测）。
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return true,
            }
        }
    }

    /// Check 199/209 正向路径：握手 → 写 3 条事件 → 按 seq 升序收到 3 帧（游标不重复）。
    #[test]
    fn ws_client_receives_incremental_events() {
        let server = spawn_test_server();
        whcode_store::create_session_with_id(&server.conn, "S-1", "增量", "active", 1_000)
            .expect("创建会话");
        // 握手完成（服务循环已运行、游标已取）后再写事件：广播只发新事件。
        let mut client = ws_connect(server.addr);
        for seq in 1..=3 {
            seed_event(&server.conn, "S-1", seq, &format!(r#"{{"n":{seq}}}"#));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut frame_buf: Vec<u8> = Vec::new();
        let mut seqs = Vec::new();
        for _ in 0..3 {
            let (_, payload) =
                read_server_frame(&mut frame_buf, &mut client, deadline).expect("5 s 内收到帧");
            let event: serde_json::Value = serde_json::from_slice(&payload).expect("帧载荷为 JSON");
            seqs.push(event["seq"].as_i64().expect("seq 字段"));
        }
        assert_eq!(seqs, vec![1, 2, 3], "按工作区 seq 升序，游标推进不重复");
    }

    /// Check 199：慢客户端存在时，正常客户端的广播延迟无劣化（对比测试）。
    ///
    /// B 握手后停止读；写入 200 条约 8 KiB 载荷的事件（约 1.6 MiB，超过 B 的内核
    /// 接收缓冲与 64 帧出站队列之和），断言：A 收满 200 帧、最大帧间隔 ≤ 1 s
    /// （广播周期 200 ms × 5 宽松倍数）、第 200 帧在写入完成后 ≤ 2 s 到达
    /// （64 帧/批 × 5 批/秒的节奏上限，见 serve 模块文档），且 B 被断开。
    /// 基线（无 B）与对比（有 B）的最大帧间隔均以 println! 留证。
    #[test]
    #[ignore = "需独占执行：并行跑 80+ 用例时正常读帧线程会被调度饥饿，\
                误判为慢客户端；CI 以 --ignored --test-threads=1 单独运行"]
    fn slow_client_does_not_delay_other_subscribers() {
        let server = spawn_test_server();
        whcode_store::create_session_with_id(&server.conn, "S-1", "慢客户端", "active", 1_000)
            .expect("创建会话");
        let mut fast = ws_connect(server.addr);

        // 基线：无慢客户端时 20 帧。
        for seq in 1..=20 {
            seed_event(&server.conn, "S-1", seq, r#"{"n":1}"#);
        }
        let (baseline_count, baseline_interval, _) =
            drain_frames(&mut fast, 20, Duration::from_secs(5));
        assert_eq!(baseline_count, 20, "基线 20 帧必须全部到达");
        println!("基线（无慢客户端）：最大帧间隔 {baseline_interval:?}");

        // 慢客户端 B：握手后停止读。
        let mut slow = ws_connect(server.addr);

        // A 由读帧线程持续读取（正常读），不会被内核缓冲或队列积压误判为慢；
        // 200 条 × 约 8 KiB ≈ 1.6 MiB > 内核缓冲 + 64 帧队列：B 必然溢出被断。
        let big = format!(r#"{{"pad":"{}"}}"#, "x".repeat(8192));
        let reader = spawn_frame_reader(fast, 200, Duration::from_secs(20));
        let insert_start = Instant::now();
        for seq in 21..=220 {
            seed_event(&server.conn, "S-1", seq, &big);
            // 事件按 5 ms 间隔写入：测试二进制内 80+ 用例并行，瞬时 200 条突发会让
            // 读帧线程被调度饥饿、把“测试自身没读”误判成“慢客户端拖累”。节流后
            // 正常客户端仍读满 200 帧，慢客户端 B 仍会因 64 帧队列溢出被断开。
            std::thread::sleep(Duration::from_millis(5));
        }
        let insert_elapsed = insert_start.elapsed();
        let insert_done = Instant::now();
        let (_fast, frames) = reader.join().expect("读帧线程完成");
        let max_interval = frames
            .windows(2)
            .map(|pair| pair[1].0 - pair[0].0)
            .max()
            .unwrap_or(Duration::ZERO);
        let tail = frames.last().map_or(Duration::ZERO, |(ts, _)| {
            ts.saturating_duration_since(insert_done)
        });
        println!(
            "有慢客户端 B：写入 200 条耗时 {insert_elapsed:?}；A 最大帧间隔 {max_interval:?}；\
             最后一条事件写入后到第 200 帧到达 {tail:?}"
        );
        assert_eq!(frames.len(), 200, "慢客户端存在时 A 仍须收满 200 帧");
        // 时延上界：广播周期 200 ms × 5（宽松倍数，覆盖 tick 停靠与调度抖动）。
        assert!(
            max_interval <= Duration::from_millis(1000),
            "A 的最大帧间隔 {max_interval:?} 超过 1 s 上界（Check 199）"
        );
        // 尾时延：200 事件 ÷ 64 帧/批 = 4 批 × 200 ms = 800 ms 理论值，取 2.5 倍余量。
        assert!(
            tail <= Duration::from_millis(2000),
            "第 200 帧在写入完成后 {tail:?} 才到达，超过 2 s 上界（Check 199）"
        );
        assert!(
            max_interval <= baseline_interval * 10 + Duration::from_millis(1000),
            "有 B 的最大帧间隔 {max_interval:?} 相对基线 {baseline_interval:?} 出现数量级劣化"
        );

        // B 被断开：读到关闭帧，或连接关闭（读尽残余后 EOF / 重置）。
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut slow_buf: Vec<u8> = Vec::new();
        let mut saw_close = false;
        while let Some((opcode, _payload)) = read_server_frame(&mut slow_buf, &mut slow, deadline) {
            if opcode == 0x8 {
                saw_close = true;
                break;
            }
        }
        assert!(
            saw_close || connection_closed(&mut slow, Duration::from_secs(5)),
            "慢客户端 B 必须被断开（Check 199）"
        );
    }

    /// Check 209：超限入站帧被拒且不中断其他订阅者。
    ///
    /// C 发送声明 >1 MiB 载荷的掩码文本帧（帧头 + 掩码 + 512 KiB 真实字节分片）——
    /// 服务端按帧头立即拒绝（§10.2），不等载荷发满；随后 A 仍能收到后续广播帧。
    #[test]
    fn oversized_client_frame_is_rejected_without_dropping_subscribers() {
        let server = spawn_test_server();
        whcode_store::create_session_with_id(&server.conn, "S-1", "超限", "active", 1_000)
            .expect("创建会话");
        let mut subscriber = ws_connect(server.addr);
        let mut offender = ws_connect(server.addr);

        let declared = (whcode_web::security::MAX_MESSAGE_BYTES + 1) as u64;
        let mut frame = vec![0x81, 0x80 | 127];
        frame.extend_from_slice(&declared.to_be_bytes());
        frame.extend_from_slice(&[0x01, 0x02, 0x03, 0x04]); // 掩码
        offender.write_all(&frame).expect("写帧头与掩码");
        let chunk = vec![0xAAu8; 64 * 1024];
        for _ in 0..8 {
            if offender.write_all(&chunk).is_err() {
                break; // 服务端已拒绝并断开：剩余分片写失败属预期
            }
        }
        // 拒绝：关闭帧（1009）或连接关闭。
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut offender_buf: Vec<u8> = Vec::new();
        let mut saw_close = false;
        while let Some((opcode, payload)) =
            read_server_frame(&mut offender_buf, &mut offender, deadline)
        {
            if opcode == 0x8 {
                assert_eq!(payload, [0x03, 0xF1], "关闭码应为 1009（Message Too Big）");
                saw_close = true;
                break;
            }
        }
        assert!(
            saw_close || connection_closed(&mut offender, Duration::from_secs(5)),
            "超限发送者必须被拒绝（关闭帧或连接关闭，Check 209）"
        );

        // 其他订阅者不受影响：后续广播照常到达。
        for seq in 1..=2 {
            seed_event(&server.conn, "S-1", seq, &format!(r#"{{"n":{seq}}}"#));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut subscriber_buf: Vec<u8> = Vec::new();
        let (_, payload) = read_server_frame(&mut subscriber_buf, &mut subscriber, deadline)
            .expect("订阅者仍收到帧");
        let event: serde_json::Value = serde_json::from_slice(&payload).expect("JSON");
        assert_eq!(
            event["seq"].as_i64(),
            Some(1),
            "订阅者未被超限帧中断（Check 209）"
        );
    }

    // ── 入站 TLS（T189、ADR-040 决策 3）────────────────────────────────────

    /// 参数 > 设置 > 默认（`builtin`）；未知取值报错且不回落默认档位。
    #[test]
    fn tls_mode_parameter_overrides_settings_and_rejects_unknown_values() {
        assert_eq!(
            resolve_inbound_mode(Some("off"), InboundMode::Builtin).expect("参数覆盖设置"),
            InboundMode::Off
        );
        assert_eq!(
            resolve_inbound_mode(Some("external"), InboundMode::Off).expect("参数覆盖设置"),
            InboundMode::External
        );
        assert_eq!(
            resolve_inbound_mode(Some("builtin"), InboundMode::External).expect("参数覆盖设置"),
            InboundMode::Builtin
        );
        // 未给参数时以设置文件为准；设置缺失时 `load_settings` 返回默认 `builtin`。
        let dir = TempDir::new("tls-precedence");
        let paths = CertPaths::for_workspace(&dir.path);
        assert_eq!(
            resolve_inbound_mode(None, load_settings(&paths).expect("缺失取默认").inbound)
                .expect("设置生效"),
            InboundMode::Builtin,
            "默认档位必须是 builtin（ADR-040 决策 3）"
        );
        std::fs::create_dir_all(&paths.dir).expect("创建证书库目录");
        std::fs::write(
            paths.settings(),
            br#"{"schema_version":1,"outbound":"builtin","inbound":"off"}"#,
        )
        .expect("写设置");
        assert_eq!(
            resolve_inbound_mode(None, load_settings(&paths).expect("读取设置").inbound)
                .expect("设置生效"),
            InboundMode::Off,
            "设置文件覆盖默认档位"
        );

        let err =
            resolve_inbound_mode(Some("maybe"), InboundMode::Off).expect_err("未知取值必须报错");
        assert_eq!(err.code, ErrorCode::ParseError);
        assert!(err.message.contains("off"), "{}", err.message);
    }

    /// `--tls` 只适用于 `--web`：`serve --ssh --tls off` 明确报错而不是静默忽略。
    #[test]
    fn parse_accepts_tls_for_web_and_rejects_it_for_ssh() {
        let web: [String; 3] = ["--web".into(), "--tls".into(), "off".into()];
        let cli = ServeCli::parse(&web).expect("解析");
        assert_eq!(cli.tls.as_deref(), Some("off"));
        assert!(cli.web);

        let missing: [String; 2] = ["--web".into(), "--tls".into()];
        assert!(ServeCli::parse(&missing).is_err(), "--tls 缺值必须报错");

        let ssh: [String; 3] = ["--ssh".into(), "--tls".into(), "off".into()];
        let err = ServeCli::parse(&ssh).expect_err("SSH 不接受 --tls");
        assert_eq!(err.code, ErrorCode::ParseError);
        assert!(err.message.contains("--web"), "{}", err.message);
    }

    /// Origin 允许集：启用 TLS 为 `https://`，明文为 `http://`；端口语义不变。
    #[test]
    fn origin_allowlist_uses_tls_scheme() {
        let loopback: SocketAddr = "127.0.0.1:8443".parse().expect("地址");
        assert_eq!(
            origin_allowlist(loopback, true),
            vec!["https://127.0.0.1:8443"]
        );
        assert_eq!(
            origin_allowlist(loopback, false),
            vec!["http://127.0.0.1:8443"]
        );

        let lan: SocketAddr = "192.168.1.10:8443".parse().expect("地址");
        let https = origin_allowlist(lan, true);
        assert_eq!(
            https,
            vec![
                "https://192.168.1.10:8443".to_string(),
                "https://localhost:8443".to_string(),
                "https://127.0.0.1:8443".to_string(),
            ]
        );
        assert!(
            https.iter().all(|origin| origin.starts_with("https://")),
            "TLS 档位下不得保留 http:// 来源：{https:?}"
        );
        assert!(
            origin_allowlist(lan, false)
                .iter()
                .all(|origin| origin.starts_with("http://")),
            "明文档位下来源为 http://"
        );
    }

    /// TLS 正向路径：`GET /api/sessions` 经受信握手返回 200 与 JSON。
    #[test]
    fn tls_serves_api_over_verified_handshake() {
        let server = spawn_tls_test_server();
        let mut client = tls_connect(server.addr, &server.cert);
        client
            .stream
            .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
            .expect("写请求");
        let (head, body) = read_http_response(&mut client.stream);
        assert!(head.starts_with("HTTP/1.1 200"), "响应头：{head}");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("JSON 响应体");
        assert_eq!(json["schema_version"], SCHEMA_VERSION);
        assert_eq!(json["sessions"], serde_json::json!([]));
    }

    /// TLS 下 WebSocket 升级（101）与双向帧通路（ping→pong、事件广播）均工作。
    #[test]
    fn tls_websocket_upgrade_and_frame_roundtrip() {
        let server = spawn_tls_test_server();
        whcode_store::create_session_with_id(&server.conn, "S-1", "TLS 订阅", "active", 1_000)
            .expect("创建会话");
        let mut client = tls_connect(server.addr, &server.cert);
        // RFC 6455 §1.3 的示例 nonce：公开测试向量，不是凭据。
        let handshake_sample = "dGhlIHNhbXBsZSBub25jZQ==";
        client
            .stream
            .write_all(
                format!(
                    "GET /ws HTTP/1.1\r\nhost: localhost\r\nsec-websocket-key: {handshake_sample}\r\n\r\n"
                )
                .as_bytes(),
            )
            .expect("写握手请求");
        let head = read_http_head(&mut client.stream);
        assert!(head.starts_with("HTTP/1.1 101"), "握手必须 101：{head}");
        assert!(
            head.contains(accept_key(handshake_sample).as_str()),
            "Sec-WebSocket-Accept 必须匹配（ws 协议字节不得改动）：{head}"
        );

        // 客户端发一帧掩码 ping，服务端回 pong（双向明文通路）。
        let mask = [0x01u8, 0x02, 0x03, 0x04];
        let mut ping = vec![0x89u8, 0x80 | 4];
        ping.extend_from_slice(&mask);
        for (index, byte) in b"ping".iter().enumerate() {
            ping.push(byte ^ mask[index % 4]);
        }
        client.stream.write_all(&ping).expect("写 ping 帧");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut buf: Vec<u8> = Vec::new();
        let mut saw_pong = false;
        while let Some((opcode, payload)) =
            read_server_frame(&mut buf, &mut client.stream, deadline)
        {
            if opcode == 0xA {
                assert_eq!(payload, b"ping");
                saw_pong = true;
                break;
            }
        }
        assert!(saw_pong, "TLS 下必须收到 pong（双向通路）");

        // 广播：写一条事件 → 收一帧文本事件。
        seed_event(&server.conn, "S-1", 1, r#"{"n":1}"#);
        let deadline = Instant::now() + Duration::from_secs(5);
        let (opcode, payload) = read_server_frame(&mut buf, &mut client.stream, deadline)
            .expect("TLS 订阅者必须收到广播帧");
        assert_eq!(opcode, 0x1, "广播帧应为文本帧");
        let event: serde_json::Value = serde_json::from_slice(&payload).expect("帧载荷为 JSON");
        assert_eq!(event["seq"].as_i64(), Some(1));
    }

    /// 10 个客户端并发握手/请求：服务循环单线程有界推进，无死锁、全部 200。
    #[test]
    fn ten_tls_clients_handshake_and_request_interleaved() {
        let server = spawn_tls_test_server();
        let cert = server.cert.clone();
        let addr = server.addr;
        let mut handles = Vec::new();
        for index in 0..10 {
            let cert = cert.clone();
            handles.push(
                std::thread::Builder::new()
                    .name(format!("tls-client-{index}"))
                    .spawn(move || {
                        let mut client = tls_connect(addr, &cert);
                        client
                            .stream
                            .write_all(
                                format!(
                                    "GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\
                                     x-test-index: {index}\r\n\r\n"
                                )
                                .as_bytes(),
                            )
                            .expect("写请求");
                        let (head, body) = read_http_response(&mut client.stream);
                        assert!(head.starts_with("HTTP/1.1 200"), "第 {index} 个：{head}");
                        let json: serde_json::Value =
                            serde_json::from_slice(&body).expect("JSON 响应体");
                        assert_eq!(json["schema_version"], SCHEMA_VERSION);
                    })
                    .expect("启动客户端线程"),
            );
        }
        for handle in handles {
            handle.join().expect("客户端线程必须正常结束（无死锁）");
        }
    }

    /// 分片 ClientHello（逐字节写）在真实服务循环上仍能握手并完成请求。
    #[test]
    fn fragmented_client_hello_is_accepted_by_serve_loop() {
        let server = spawn_tls_test_server();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(server.cert.clone()).expect("加入信任根");
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(rustls::DEFAULT_VERSIONS)
        .expect("客户端协议版本")
        .with_root_certificates(roots)
        .with_no_client_auth();
        let session = rustls::ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("localhost").expect("服务器名"),
        )
        .expect("客户端会话");
        let mut session = session;
        // 首飞（ClientHello）先取到内存缓冲，随后逐字节写出（真实分片）。
        let mut first: Vec<u8> = Vec::new();
        loop {
            match session.write_tls(&mut first) {
                Ok(0) => break,
                Ok(_) => {}
                Err(err) => panic!("取 ClientHello 首飞失败：{err}"),
            }
        }
        assert!(!first.is_empty(), "ClientHello 首飞不得为空");
        let mut tcp = TcpStream::connect(server.addr).expect("连接");
        tcp.set_read_timeout(Some(Duration::from_secs(10)))
            .expect("读超时");
        tcp.set_write_timeout(Some(Duration::from_secs(5)))
            .expect("写超时");
        // 每 16 字节小睡 1 ms：保留真实分片，同时把总时长压到高负载下也不会被
        // 调度抖动拉长到撞上服务端空闲上限的量级。
        for (index, byte) in first.iter().enumerate() {
            tcp.write_all(std::slice::from_ref(byte))
                .expect("逐字节写 ClientHello");
            if index % 16 == 15 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let mut stream = rustls::StreamOwned::new(session, tcp);
        stream
            .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
            .expect("写请求");
        let (head, body) = read_http_response(&mut stream);
        assert!(head.starts_with("HTTP/1.1 200"), "响应头：{head}");
        assert!(!body.is_empty(), "响应体不得为空");
    }

    /// 非法/超大 ClientHello：连接被关闭，服务循环仍存活（后续 TLS 请求成功）。
    #[test]
    fn invalid_client_hello_closes_connection_and_server_survives() {
        let server = spawn_tls_test_server();
        let mut raw = TcpStream::connect(server.addr).expect("连接");
        raw.set_read_timeout(Some(Duration::from_millis(200)))
            .expect("读超时");
        let mut garbage = vec![0x16u8, 0x03, 0x01, 0xFF, 0xFF];
        garbage.extend(std::iter::repeat_n(0xAAu8, 64 * 1024));
        let _ = raw.write_all(&garbage);
        assert!(
            wait_for_close(&mut raw, Duration::from_secs(10)),
            "非法握手必须关闭连接（不无限等待）"
        );

        // 服务循环仍存活：新 TLS 客户端可以完成请求。
        let mut client = tls_connect(server.addr, &server.cert);
        client
            .stream
            .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
            .expect("写请求");
        let (head, _) = read_http_response(&mut client.stream);
        assert!(head.starts_with("HTTP/1.1 200"), "服务循环必须存活：{head}");
    }

    /// 长时间不完成握手：在既有 5 s 空闲上限内被关闭（无法回 400）。
    #[test]
    fn tls_handshake_timeout_closes_connection() {
        let server = spawn_tls_test_server();
        let mut raw = TcpStream::connect(server.addr).expect("连接");
        raw.set_read_timeout(Some(Duration::from_millis(200)))
            .expect("读超时");
        // 只发半截 ClientHello 头，随后沉默。
        raw.write_all(&[0x16, 0x03, 0x01, 0x00]).expect("写半截头");
        assert!(
            wait_for_close(&mut raw, Duration::from_secs(9)),
            "握手必须在上限（5 s）附近被终止"
        );
    }

    /// 启用档位在证书库不可用时拒绝启动（错误列出 `--tls off` 与路径）；`off` 不触碰证书库。
    #[test]
    fn enabled_modes_refuse_to_start_when_cert_store_unusable() {
        let dir = TempDir::new("tls-unusable");
        std::fs::create_dir_all(dir.path.join(".whcode")).expect("创建 .whcode");
        std::fs::write(dir.path.join(".whcode").join("certs"), b"occupied")
            .expect("占用证书库目录名");

        let err = prepare_tls(
            &dir.path,
            InboundMode::Builtin,
            &["localhost".to_string()],
            1_793_000_000_000,
        )
        .expect_err("证书库不可用必须拒绝启动");
        assert!(
            err.message.contains("--tls off"),
            "错误必须给出显式退路：{}",
            err.message
        );
        assert!(err.message.contains("certs"), "{}", err.message);

        // 明文档位不触碰证书库：同一不可写工作区也能通过。
        assert!(
            prepare_tls(
                &dir.path,
                InboundMode::Off,
                &["localhost".to_string()],
                1_793_000_000_000
            )
            .expect("off 不初始化证书库")
            .is_none()
        );
    }

    /// `external` 档位缺材料：拒绝启动且错误含文件路径与上传入口（不静默降级明文）。
    #[test]
    fn external_mode_without_uploaded_material_is_refused() {
        let dir = TempDir::new("tls-external-missing");
        let paths = CertPaths::for_workspace(&dir.path);
        std::fs::create_dir_all(&paths.dir).expect("创建证书库目录");
        std::fs::write(
            paths.settings(),
            br#"{"schema_version":1,"outbound":"builtin","inbound":"external"}"#,
        )
        .expect("写设置");

        let err = prepare_tls(
            &dir.path,
            InboundMode::External,
            &["localhost".to_string()],
            1_793_000_000_000,
        )
        .expect_err("外部证书缺失必须拒绝启动");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(
            err.message.contains("server-cert.pem"),
            "错误必须指明缺失文件：{}",
            err.message
        );
        assert!(
            err.message.contains("--tls off"),
            "错误必须给出显式退路：{}",
            err.message
        );
        assert!(
            err.message.contains("settings/certs"),
            "错误必须给出上传入口：{}",
            err.message
        );
    }

    /// 默认 `builtin`：初始化即生成材料、可构造配置并给出 64 位十六进制指纹。
    #[test]
    fn builtin_mode_prepares_material_and_fingerprint() {
        let dir = TempDir::new("tls-builtin");
        let now_ms = 1_793_000_000_000u64;
        let config = prepare_tls(
            &dir.path,
            InboundMode::Builtin,
            &["localhost".to_string()],
            now_ms,
        )
        .expect("默认档位必须可准备好材料")
        .expect("builtin 必须返回服务端配置");
        assert!(Arc::strong_count(&config) >= 1);

        let paths = CertPaths::for_workspace(&dir.path);
        for path in [paths.server_cert(), paths.server_key(), paths.settings()] {
            assert!(path.is_file(), "{} 必须存在", path.display());
        }
        let status = whcode_app::cert::status(&paths, now_ms).expect("读取状态");
        let sha256 = status.inbound.sha256.expect("必须给出证书指纹");
        assert_eq!(sha256.len(), 64, "指纹必须是 64 位十六进制：{sha256}");
        assert!(status.inbound.cert_present && status.inbound.key_present);
    }

    /// 测试用临时目录（Drop 清理；不写入仓库）。
    struct TempDir {
        path: std::path::PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "whcode-serve-tls-{}-{tag}-{stamp}-{seq}",
                std::process::id()
            ));
            // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
            let path_checked = path.display().to_string();
            if path_checked.contains("..") {
                panic!("临时目录路径不得包含 ..");
            }
            let path = std::path::PathBuf::from(path_checked);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("创建测试目录");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    // ── ADR-058 §2.8.8 用例 7—11（桩 Provider 剧本驱动）──────────────────────

    /// 用例 7—11 的桩工厂：返回 [`StubProvider`] 剧本（不触网、不起常驻线程）。
    ///
    /// `hold` 在 `create` 内睡眠——工厂由 turn 工作线程在**持有连接锁之后**调用，
    /// 因此 `hold` 就是确定性的“turn 进行中”窗口（用例 8 的降级探测依赖它）。
    struct RelayStubFactory {
        steps: Vec<whcode_llm::provider::StubStep>,
        hold: Duration,
    }

    impl whcode_app::llm::ProviderFactory for RelayStubFactory {
        fn create(
            &self,
            _profile: &whcode_llm::http::profile::ProviderProfile,
        ) -> Result<Box<dyn whcode_llm::Provider>, whcode_domain::WhError> {
            if !self.hold.is_zero() {
                std::thread::sleep(self.hold);
            }
            Ok(Box::new(StubProvider::with_script(self.steps.clone())))
        }
    }

    /// 用例 7—11 的接线安全上下文：剖面名 `p` ＋ 剧本工厂。
    fn relay_security(steps: Vec<whcode_llm::provider::StubStep>, hold: Duration) -> ServeSecurity {
        let profile: whcode_llm::http::profile::ProviderProfile = serde_json::from_str(
            r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                "model":"test-model","auth":{"type":"none"}}"#,
        )
        .expect("剖面");
        ServeSecurity {
            llm: Arc::new(crate::llm_provider::ServeLlm {
                registry: Some(
                    whcode_app::llm::ProviderRegistry::from_profiles(vec![profile])
                        .expect("注册表"),
                ),
                registry_error: None,
                factory: Arc::new(RelayStubFactory { steps, hold }),
                cancel_dir: whcode_app::llm::cancel_dir_from_env(),
                shell: None,
                lsp: None,
                subagents: true,
            }),
            ..ServeSecurity::loopback()
        }
    }

    /// 单步剧本：按给定正文逐块流式，终止原因 `stop`。
    fn chunk_script(chunks: &[&str]) -> Vec<whcode_llm::provider::StubStep> {
        vec![whcode_llm::provider::StubStep {
            chunks: chunks.iter().map(|chunk| (*chunk).to_string()).collect(),
            finish_reason: "stop".to_string(),
            tool_calls: Vec::new(),
        }]
    }

    /// 已建会话的内存工作区（两条路径各用一份，避免互相污染）。
    fn seeded_session(session: &str, title: &str) -> Connection {
        let conn = migrated_memory_conn();
        whcode_store::create_session_with_id(&conn, session, title, "active", 1_000)
            .expect("创建会话");
        conn
    }

    /// `/api/llm/run` 的原始请求字节（`Host` 用回环，Origin 语义同既有用例）。
    fn llm_run_request(body: &str) -> Vec<u8> {
        raw_request(&format!(
            "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{body}",
            body.len()
        ))
    }

    /// 用例 7／11 的忽略项：时间与耗时随运行时刻、调度与机器负载变化，两条路径不共享
    /// 时钟，不可能同值。除此之外的字段必须逐字段一致（I5：只允许增值在 WS 帧）。
    const NONDETERMINISTIC_KEYS: [&str; 4] = ["latency_ms", "ts_ms", "duration_ms", "elapsed_ms"];

    /// 递归剔除忽略项（信封、事件 payload 共用）。
    fn strip_nondeterministic(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                for key in NONDETERMINISTIC_KEYS {
                    map.remove(key);
                }
                for child in map.values_mut() {
                    strip_nondeterministic(child);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    strip_nondeterministic(item);
                }
            }
            _ => {}
        }
    }

    /// 读会话消息（读面与 `/chat`、`/api/llm/conversation` 同源：`conversation_tail`）。
    fn conversation_of(conn: &Connection, session: &str) -> Vec<(String, String)> {
        let actor = actor_with_all_capabilities("tester");
        whcode_app::llm::conversation_tail(
            conn,
            &whcode_app::DefaultPolicy,
            &actor,
            session,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
        )
        .expect("读会话尾部")
        .into_iter()
        .map(|entry| (entry.role, entry.content))
        .collect()
    }

    /// 读事件表（按 seq 升序；只取与确定性无关的时间列之外的字段，`ts` 列不取）。
    fn event_rows(conn: &Connection, session: &str) -> Vec<serde_json::Value> {
        let mut statement = conn
            .prepare(
                "SELECT kind, request_id, tool_call_id, CAST(CAST(payload_json AS JSON) AS VARCHAR)
                   FROM events WHERE session_id = ? ORDER BY seq",
            )
            .expect("准备事件查询");
        let rows = statement
            .query_map([session], |row| {
                let payload: String = row.get(3)?;
                let mut payload: serde_json::Value =
                    serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null);
                strip_nondeterministic(&mut payload);
                Ok(serde_json::json!({
                    "kind": row.get::<_, String>(0)?,
                    "request_id": row.get::<_, Option<String>>(1)?,
                    "tool_call_id": row.get::<_, Option<String>>(2)?,
                    "payload": payload,
                }))
            })
            .expect("查询事件");
        rows.collect::<Result<Vec<_>, _>>().expect("逐行读取")
    }

    /// 某会话的事件 seq 列表（升序）——用例 9 的“不丢事件”判据取数。
    fn session_seqs(conn: &Connection, session: &str) -> Vec<i64> {
        let mut statement = conn
            .prepare("SELECT seq FROM events WHERE session_id = ? ORDER BY seq")
            .expect("准备 seq 查询");
        statement
            .query_map([session], |row| row.get(0))
            .expect("查询 seq")
            .collect::<Result<Vec<_>, _>>()
            .expect("读取 seq")
    }

    /// 会话的消息序号（`messages.id` 为 `MSG-<seq>`，与事件共用同一序号池）。
    fn session_message_seqs(conn: &Connection, session: &str) -> Vec<i64> {
        let mut statement = conn
            .prepare("SELECT id FROM messages WHERE session_id = ? AND id LIKE 'MSG-%'")
            .expect("准备消息序号查询");
        let mut seqs: Vec<i64> = statement
            .query_map([session], |row| {
                let id: String = row.get(0)?;
                Ok(id
                    .strip_prefix("MSG-")
                    .and_then(|value| value.parse::<i64>().ok())
                    .unwrap_or_default())
            })
            .expect("查询消息序号")
            .collect::<Result<Vec<_>, _>>()
            .expect("读取消息序号");
        seqs.sort_unstable();
        seqs
    }

    /// 拆分 `Phase::Writing` 的原始响应字节（状态行 ＋ 按 `content-length` 截取的体）。
    fn split_http_response(bytes: &[u8]) -> (String, Vec<u8>) {
        let end = find_subsequence(bytes, b"\r\n\r\n").expect("响应头不完整");
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        let length = header_content_length(&bytes[..end]);
        let body = bytes[end + 4..(end + 4 + length).min(bytes.len())].to_vec();
        (head, body)
    }

    /// 一对已建立的明文连接：（服务端侧连接, 测试侧对端流）。
    ///
    /// 与 [`dummy_client`] 的差别只在保留对端：用例 9 需要从测试线程读服务端写出的帧。
    fn client_pair() -> (Client, TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定占位连接");
        let addr = listener.local_addr().expect("读取占位端口");
        let peer = TcpStream::connect(addr).expect("连接占位服务端");
        let (stream, _) = listener.accept().expect("接受占位连接");
        stream.set_nonblocking(true).expect("占位连接非阻塞");
        peer.set_read_timeout(Some(Duration::from_millis(100)))
            .expect("对端读超时");
        let peer_addr = stream.peer_addr().expect("占位连接对端地址");
        (
            Client {
                io: tls::ConnIo::plain(stream),
                phase: Phase::Reading {
                    buf: Vec::with_capacity(4096),
                    header_end: None,
                    content_length: 0,
                },
                last_active: Instant::now(),
                accepted_at: Instant::now(),
                peer: peer_addr,
                dead: false,
                csp: super::security_policy(&[]),
            },
            peer,
        )
    }

    /// 起一个真实服务循环，安全上下文由调用方注入（`spawn_loop_server` 的桩版）。
    fn spawn_loop_server_with(security: ServeSecurity) -> TestServer {
        let conn = migrated_memory_conn();
        let server_conn = conn.try_clone().expect("克隆内存库连接");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定随机端口");
        let addr = listener.local_addr().expect("读取端口");
        let actor = actor_with_all_capabilities("test-web");
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_flag = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("serve-loop-test".into())
            .spawn(move || {
                let _ = serve_loop(
                    listener,
                    Arc::new(Mutex::new(server_conn)),
                    actor,
                    security,
                    None,
                    None,
                    Some(&thread_flag),
                );
            })
            .expect("启动服务器线程");
        TestServer {
            addr,
            conn,
            shutdown,
            handle: Some(handle),
        }
    }

    /// 一次阻塞式 HTTP 探测：返回（状态行, 体, 头原文）。
    fn http_probe(addr: SocketAddr, request: &str) -> (String, Vec<u8>, String) {
        let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("读超时");
        stream.write_all(request.as_bytes()).expect("写探测请求");
        let (head, body) = read_http_response(&mut stream);
        let status = head.lines().next().unwrap_or("").to_string();
        (status, body, head)
    }

    /// 归档目录（工作区根下的 `artifacts/turn-ws-relay-2026-11-09`，见该目录 README）。
    fn relay_artifact_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("工作区根")
            .join("artifacts/turn-ws-relay-2026-11-09")
    }

    /// 写一份归档 JSON 并打印路径（只有显式运行的实验用例会走到这里）。
    fn write_relay_artifact(name: &str, value: &serde_json::Value) {
        let dir = relay_artifact_dir();
        std::fs::create_dir_all(&dir).expect("创建归档目录");
        let path = dir.join(name);
        std::fs::write(
            &path,
            serde_json::to_string_pretty(value).expect("归档 JSON") + "\n",
        )
        .expect("写归档文件");
        println!("归档已写入 {}", path.display());
    }

    /// 轮询 `GET /api/sessions` 直到触库路径降级为 503（turn 持锁窗口的确定性判据）。
    ///
    /// 不能靠固定睡眠：单线程服务循环要先接受并解析 `POST /api/llm/run` 才 spawn 工作
    /// 线程，固定等待会在“尚未进入 turn”时探测到 200。降级本身就是要断言的信号。
    fn wait_until_busy(addr: SocketAddr, deadline: Duration) -> (String, Vec<u8>, String) {
        let end = Instant::now() + deadline;
        loop {
            let probe = http_probe(
                addr,
                "GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
            );
            if probe.0.split_whitespace().nth(1) == Some("503") {
                return probe;
            }
            assert!(
                Instant::now() < end,
                "turn 持锁窗口内触库路径必须降级为 503，实测：{}",
                probe.0
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 发起第二个 turn，并在**确认受理**后返回连接。
    ///
    /// 并发槽位只有 `MAX_ACTIVE_TURNS` 个：前一个 turn 已流完正文但尚未释放槽位时，
    /// 紧接着的 POST 会被 503 拒绝——这不是产品缺陷，而是“窗口内恰好满了”。测试若把
    /// 被拒的请求当作“正在持锁”，随后探测 `GET /api/sessions` 会一直 200（没有 turn 在跑），
    /// 在慢机器（CI 的 arm64 runner）上表现为假失败。故这里：503 重试；无响应＝已受理
    /// （拦截路径在 turn 结束时才回信封）；其他响应视为真实错误。
    fn post_turn_until_accepted(addr: SocketAddr, body: &str, deadline: Instant) -> TcpStream {
        loop {
            assert!(
                Instant::now() < deadline,
                "第二个 turn 在预算内未被受理（并发槽位始终未释放？）"
            );
            let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
            stream
                .set_read_timeout(Some(Duration::from_millis(150)))
                .expect("读超时");
            stream
                .write_all(&llm_run_request(body))
                .expect("写第二个 turn 请求");
            let mut probe = [0u8; 32];
            match stream.read(&mut probe) {
                Ok(0) => {}
                Ok(read) => {
                    let line = String::from_utf8_lossy(&probe[..read]);
                    if line.starts_with("HTTP/1.1 503") {
                        // 槽位未释放：关闭本次连接，稍后重试。
                    } else if line.starts_with("HTTP/1.1 200") {
                        return stream;
                    } else {
                        panic!("第二个 turn 被拒绝：{line}");
                    }
                }
                Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    // 无响应＝请求已被受理，turn 正在运行（信封在结束时才返回）。
                    stream
                        .set_read_timeout(Some(Duration::from_secs(20)))
                        .expect("读超时");
                    return stream;
                }
                // EINTR：信号中断读不是失败（FreeBSD 上实测出现，run 43327197256）。
                // 关闭本次探测连接、按预算重试，不把中断当成真实错误。
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(err) => panic!("读取第二个 turn 响应失败：{err}"),
            }
            drop(stream);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// 清理本用例用到的 turn/取消标记（显式取消目录；避免上次异常退出的残留把下一次
    /// 运行判成“已有活跃 turn”——残留本身就是测试基建的噪声，不是产品行为）。
    fn clear_relay_markers(sessions: &[&str], request_ids: &[&str]) {
        let dir = whcode_app::llm::cancel_dir_from_env();
        for session in sessions {
            let _ = std::fs::remove_file(dir.join(format!("turn-{session}.live")));
        }
        for request_id in request_ids {
            let _ = std::fs::remove_file(dir.join(format!("{request_id}.live")));
            let _ = std::fs::remove_file(dir.join(format!("{request_id}.cancel")));
        }
    }

    /// 用例 7：拦截路径（WS 逐块 relay）与同步路径逐字段一致。
    ///
    /// 同一剧本（三块正文）在两条入口各跑一遍，比对（a）HTTP 信封、（b）`messages` 读面
    /// （与 `/chat` 同源）、（c）`events` 表（`kind`/`request_id`/`tool_call_id`/`payload`，
    /// 按 `seq` 升序），并验证逐块 relay 帧拼回的正文与信封 `text` 相同。忽略项只有
    /// [`NONDETERMINISTIC_KEYS`]（时间戳与耗时），理由见该常量文档。
    #[test]
    fn turn_intercept_envelope_matches_sync_path_field_by_field() {
        const SESSION: &str = "S-REL-7";
        let body =
            r#"{"session":"S-REL-7","provider":"p","prompt":"逐块一致性","request_id":"R-REL-7"}"#;
        let raw = llm_run_request(body);
        let request = api::parse_request(&raw).expect("解析请求");
        let actor = actor_with_all_capabilities("tester");
        let security = relay_security(chunk_script(&["甲", "乙", "丙"]), Duration::ZERO);

        // ── 同步路径：api 路由直调 run_turn（serve 未拦截时的口径）──
        let mut sync_conn = seeded_session(SESSION, "同步路径");
        let sync_llm = security.llm.context();
        let no_origins: Vec<&str> = Vec::new();
        let sync_response = api::handle_request_with_llm(
            &mut sync_conn,
            false,
            None,
            &no_origins,
            &request,
            &actor,
            None,
            &security.default_locale,
            None,
            Some(&sync_llm),
            None,
            None,
        );
        assert_eq!(
            sync_response.status,
            200,
            "同步路径必须 200：{}",
            String::from_utf8_lossy(&sync_response.body)
        );
        let sync_value: serde_json::Value =
            serde_json::from_slice(&sync_response.body).expect("信封为 JSON");

        // ── 拦截路径：turn_intercept → TurnPending → drain_turn_pending 收敛信封──
        let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "拦截路径")));
        let slots = turn_slots();
        let TurnIntercept::Pending(mut reply) = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &slots,
            None,
            &security.steer,
        ) else {
            panic!("LLM 已接线必须转入工作线程拦截");
        };
        let pending = reply.turn_pending.take().expect("通道组");
        let mut initiator = dummy_client();
        initiator.phase = Phase::TurnPending {
            session: pending.session,
            request_id: pending.request_id,
            progress: pending.progress,
            done: pending.done,
            worker: pending.worker,
            dropped: pending.dropped,
        };
        let mut clients = [initiator];
        let mut state = BroadcastState::new();
        // 注册一个“不接 socket”的订阅者：relay 帧留在队列里，供本用例逐帧核对。
        let subscriber = state.register().expect("订阅者");
        let mut progressed = false;
        let deadline = Instant::now() + Duration::from_secs(30);
        while !matches!(&clients[0].phase, Phase::Writing { .. }) {
            assert!(
                Instant::now() < deadline,
                "拦截路径必须在 30 s 内收敛为响应写出"
            );
            let (subagent_spawn_tx, _subagent_spawn_rx) =
                std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
            drain_turn_pending(
                &mut clients,
                &mut state,
                &mut progressed,
                &subagent_spawn_tx,
            );
            if !matches!(&clients[0].phase, Phase::Writing { .. }) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let Phase::Writing { buf, .. } = &clients[0].phase else {
            unreachable!("上方循环条件已判定为 Writing");
        };
        let (head, intercept_body) = split_http_response(buf);
        assert!(head.starts_with("HTTP/1.1 200"), "拦截路径状态行：{head}");
        let head_content_type = head
            .lines()
            .find_map(|line| line.strip_prefix("content-type: ").map(str::trim));
        assert_eq!(
            sync_response.header("content-type"),
            head_content_type,
            "两条路径的 content-type 必须一致"
        );
        let intercept_value: serde_json::Value =
            serde_json::from_slice(&intercept_body).expect("信封为 JSON");

        // (a) 信封逐字段一致。
        let mut sync_envelope = sync_value.clone();
        let mut intercept_envelope = intercept_value.clone();
        strip_nondeterministic(&mut sync_envelope);
        strip_nondeterministic(&mut intercept_envelope);
        assert_eq!(
            sync_envelope, intercept_envelope,
            "拦截路径与同步路径的信封必须同字段同值（I5）"
        );
        assert_eq!(intercept_value["text"].as_str(), Some("甲乙丙"));

        // (b) messages 与 (c) events 逐字段一致。
        let guard = turn_conn.lock_or_recover();
        let intercept_messages = conversation_of(&guard, SESSION);
        let intercept_events = event_rows(&guard, SESSION);
        drop(guard);
        assert_eq!(
            conversation_of(&sync_conn, SESSION),
            intercept_messages,
            "messages 必须逐字段一致"
        );
        assert_eq!(
            event_rows(&sync_conn, SESSION),
            intercept_events,
            "events 必须逐字段一致（时间列 ts 与 *_ms 已按忽略项剔除）"
        );
        assert!(
            !intercept_events.is_empty(),
            "事件表不得为空（否则一致性断言无意义）"
        );

        // (d) WS 逐块 relay：帧拼回的正文等于同一信封的 text，且带会话与请求标识。
        let mut relayed: Vec<serde_json::Value> = Vec::new();
        while let Some(frame) = state
            .queue_mut(subscriber)
            .and_then(whcode_web::broadcast::ClientQueue::pop)
        {
            // 广播队列里是已编码的 WS 帧（服务端→客户端，不掩码）：先剥帧头再解析。
            let (header_len, total, opcode) =
                try_parse_server_frame(&frame).expect("relay 帧必须是完整的 WS 帧");
            assert_eq!(opcode, 0x1, "relay 帧必须是文本帧（RFC 6455）");
            assert_eq!(total, frame.len(), "单条队列项不得夹带多帧或残余字节");
            relayed
                .push(serde_json::from_slice(&frame[header_len..total]).expect("relay 帧为 JSON"));
        }
        let chunk_frames: Vec<&serde_json::Value> = relayed
            .iter()
            .filter(|frame| frame["type"] == "llm.chunk")
            .collect();
        assert_eq!(chunk_frames.len(), 3, "三块正文必须逐块下发");
        let relayed_text: String = chunk_frames
            .iter()
            .map(|frame| frame["delta"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            Some(relayed_text.as_str()),
            intercept_value["text"].as_str(),
            "逐块 relay 必须拼回与信封相同的正文"
        );
        for frame in &chunk_frames {
            assert_eq!(frame["session"], SESSION);
            assert_eq!(frame["request_id"], "R-REL-7");
        }
        assert!(
            relayed.iter().all(|frame| frame["type"] != "llm.loss"),
            "本用例无丢帧，不得出现 llm.loss"
        );
    }

    /// z.A.001／FR-810：普通发送的 Goal 意图走命令面（不启动 turn）；`/compact` 与
    /// `/side` 走手动压缩与选区副会话原语（接线完成，返回结构化 JSON）。
    #[test]
    fn intent_dispatch_routes_non_text_submissions_to_commands() {
        const SESSION: &str = "S-INTENT-1";
        let actor = actor_with_all_capabilities("tester");
        let security = relay_security(
            chunk_script(&["上下文摘要：交付对齐要点与日志结论"]),
            Duration::ZERO,
        );

        let dispatch = |body: &str| -> (u16, serde_json::Value) {
            let raw = llm_run_request(body);
            let request = api::parse_request(&raw).expect("解析请求");
            let mut conn = seeded_session(SESSION, "意图分派");
            // 预置一段可折叠历史（user 锚点 + assistant 回复），让 `/compact` 有可压缩的
            // 中段；其余意图不受影响（Goal 读目标状态、副会话新建子会话）。
            whcode_store::turn::append_turn(
                &mut conn,
                SESSION,
                &[],
                &[
                    whcode_store::turn::TurnMessageDraft {
                        role: "user",
                        content: "任务锚点：交付对齐".to_string(),
                        token_count: Some(8),
                        parent_id: None,
                        tool_call_id: None,
                        tool_calls_json: None,
                    },
                    whcode_store::turn::TurnMessageDraft {
                        role: "assistant",
                        content: "先看日志再动手".to_string(),
                        token_count: Some(8),
                        parent_id: None,
                        tool_call_id: None,
                        tool_calls_json: None,
                    },
                ],
            )
            .expect("预置可折叠历史");
            let turn_conn = Arc::new(Mutex::new(conn));
            let TurnIntercept::Command(reply) = turn_intercept(
                &turn_conn,
                &actor,
                &security,
                None,
                &request,
                &turn_slots(),
                None,
                &security.steer,
            ) else {
                panic!("非文本意图必须走命令分派：{body}");
            };
            (
                reply.response.status,
                serde_json::from_slice(&reply.response.body).expect("命令回复为 JSON"),
            )
        };

        let (status, value) = dispatch(&format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"/goal 交付对齐"}}"#
        ));
        assert_eq!(
            status,
            200,
            "Goal 命令必须落命令面：{}",
            String::from_utf8_lossy(value.to_string().as_bytes())
        );
        assert_eq!(value["intent"], "sendGoalCommand");
        assert_eq!(value["goal"]["text"], "交付对齐");

        let (status, value) = dispatch(&format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"/compact"}}"#
        ));
        assert_eq!(
            status,
            200,
            "手动压缩接线后必须成功：{}",
            String::from_utf8_lossy(value.to_string().as_bytes())
        );
        assert!(
            value["applied"].is_string(),
            "压缩必须回执已应用策略：{value}"
        );

        let (status, value) = dispatch(&format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"/side 看看这段"}}"#
        ));
        assert_eq!(
            status,
            200,
            "选区副会话接线后必须成功：{}",
            String::from_utf8_lossy(value.to_string().as_bytes())
        );
        assert_eq!(value["intent"], "createSelectionSideSession");
        assert!(
            value["session_id"]
                .as_str()
                .is_some_and(|id| id.starts_with("S-")),
            "副会话必须返回子会话 ID：{value}"
        );
        assert_eq!(value["parent_session_id"], SESSION);
    }

    /// z.A.001：编辑重发带回 `editOriginalKind` 时按 4.2.0 兼容规则解析——原消息是
    /// Goal、新文本是 bare objective 时保持 Goal（走命令面），不启动纯文本 turn。
    #[test]
    fn edit_replacement_kind_resolves_from_body_and_keeps_goal() {
        const SESSION: &str = "S-INTENT-2";
        let actor = actor_with_all_capabilities("tester");
        let security = relay_security(chunk_script(&["甲"]), Duration::ZERO);
        let body = format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"继续交付","editOriginalKind":"sendGoalCommand"}}"#
        );
        let raw = llm_run_request(&body);
        let request = api::parse_request(&raw).expect("解析请求");
        let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "编辑意图")));
        let TurnIntercept::Command(reply) = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &turn_slots(),
            None,
            &security.steer,
        ) else {
            panic!("bare objective 替换 Goal 必须走命令面，不启动纯文本 turn");
        };
        assert_eq!(reply.response.status, 200);
        let value: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
        assert_eq!(value["intent"], "sendGoalCommand");
        assert_eq!(value["goal"]["text"], "继续交付");
    }

    /// z.A.001：编辑重发解析为普通文本时正常启动 turn（`TurnStarted` 载荷携带
    /// `replacementKind`，投影 v7 据此标记“已编辑”；分派不拦文本意图）。
    #[test]
    fn edit_replacement_text_starts_turn() {
        const SESSION: &str = "S-INTENT-3";
        let actor = actor_with_all_capabilities("tester");
        let security = relay_security(chunk_script(&["甲"]), Duration::ZERO);
        let body = format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"改过的输入","editOriginalKind":"sendText"}}"#
        );
        let raw = llm_run_request(&body);
        let request = api::parse_request(&raw).expect("解析请求");
        let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "编辑文本")));
        let intercept = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &turn_slots(),
            None,
            &security.steer,
        );
        assert!(
            matches!(intercept, TurnIntercept::Pending(..)),
            "文本替换意图必须启动 turn（标记进 TurnStarted 载荷）"
        );
    }

    /// 用例 8：三指标端到端——首帧 delta 延迟、turn 期间三路径响应码、`event_missing == 0`。
    ///
    /// 归档：设 `WHCODE_TURN_WS_RELAY_ARCHIVE=<目录>` 时把原始测量写成
    /// `turn-ws-relay-e2e.json`（默认不写，测试不依赖环境变量，亦不污染工作树）；
    /// 命令见 `artifacts/turn-ws-relay-2026-11-09/README.md`。
    #[test]
    fn turn_ws_relay_first_delta_busy_codes_and_event_missing() {
        let steps = chunk_script(&["首", "次", "末"]);
        // 工厂持锁 900 ms：足够完成 turn 期间的降级探测，又短于测试预算。
        let security = relay_security(steps, Duration::from_millis(900));
        clear_relay_markers(&["S-REL-8A", "S-REL-8B"], &["R-REL-8A", "R-REL-8B"]);
        let server = spawn_loop_server_with(security);
        whcode_store::create_session_with_id(&server.conn, "S-REL-8A", "指标", "active", 1_000)
            .expect("创建会话 A");
        whcode_store::create_session_with_id(&server.conn, "S-REL-8B", "取消", "active", 1_001)
            .expect("创建会话 B");
        let mut subscriber = ws_connect(server.addr);

        // ── 指标 (a)：从发起到收到首个 llm.chunk 的毫秒数 ──
        let body_a =
            r#"{"session":"S-REL-8A","provider":"p","prompt":"三指标","request_id":"R-REL-8A"}"#;
        let mut poster = TcpStream::connect(server.addr).expect("连接测试服务器");
        poster
            .set_read_timeout(Some(Duration::from_secs(20)))
            .expect("读超时");
        let started = Instant::now();
        poster
            .write_all(&llm_run_request(body_a))
            .expect("写 turn 请求");

        // ── 指标 (b)：turn 持锁窗口内的降级清单（ADR-058 §2.3／§3.1）──
        // 判据：触库路径 503；首页返回**未注入业务数据**的外壳 200（静态模板不触库，
        // §3.1 已写明“页面壳与静态资源仍可取”）；`/ws` 握手可达。
        let api = wait_until_busy(server.addr, Duration::from_secs(10));
        let home = http_probe(server.addr, "GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        let ws_probe = ws_connect(server.addr); // 内部断言 101
        drop(ws_probe);

        // ── 指标 (a) 收数：首个 llm.chunk 到达时刻 ──
        let mut frame_buf: Vec<u8> = Vec::new();
        let mut chunk_frames: Vec<serde_json::Value> = Vec::new();
        let mut first_delta = Duration::ZERO;
        let deadline = Instant::now() + Duration::from_secs(20);
        while chunk_frames.len() < 3 {
            let Some((_opcode, payload)) =
                read_server_frame(&mut frame_buf, &mut subscriber, deadline)
            else {
                panic!("20 s 内未收满 3 个 delta 帧");
            };
            let frame: serde_json::Value = serde_json::from_slice(&payload).expect("帧为 JSON");
            if frame["type"] == "llm.chunk" && frame["session"] == "S-REL-8A" {
                if chunk_frames.is_empty() {
                    first_delta = started.elapsed();
                }
                chunk_frames.push(frame);
            }
        }

        // ── 指标 (b) 第三项：turn 进行中取消可达（第二个 turn 的睡眠窗口内探测）──
        let body_b =
            r#"{"session":"S-REL-8B","provider":"p","prompt":"取消可达","request_id":"R-REL-8B"}"#;
        let _poster_b = post_turn_until_accepted(
            server.addr,
            body_b,
            Instant::now() + Duration::from_secs(15),
        );
        // 第二个 turn 的持锁窗口（同样以首页降级为判据）。
        let busy_b = wait_until_busy(server.addr, Duration::from_secs(15));
        assert_eq!(busy_b.0.split_whitespace().nth(1), Some("503"));
        let cancel_body = r#"{"request_id":"R-REL-8B"}"#;
        let cancel_request = format!(
            "POST /api/llm/cancel HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{cancel_body}",
            cancel_body.len()
        );
        // 可闭判据是“取消不被 busy 拒绝（不触库）”：app 层对**尚未登记**的调用返回
        // `not_found`，而占槽与 `CancelMarker::begin` 之间有毫秒级窗口，故重试到受理为止；
        // 任何一次 503 都记下来作为反证。
        let cancel_deadline = Instant::now() + Duration::from_secs(5);
        let mut cancel_attempts = 0u32;
        let mut cancel_rejected_by_busy = false;
        let cancel = loop {
            cancel_attempts += 1;
            let probe = http_probe(server.addr, &cancel_request);
            let status = probe.0.split_whitespace().nth(1).unwrap_or("");
            if status == "503" {
                cancel_rejected_by_busy = true;
            }
            if status == "200" {
                break probe;
            }
            assert!(
                Instant::now() < cancel_deadline,
                "turn 期间取消必须最终受理（第 {cancel_attempts} 次响应：{} {}）",
                probe.0,
                String::from_utf8_lossy(&probe.1)
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(
            !cancel_rejected_by_busy,
            "取消请求在 turn 期间被 busy 拒绝（判定：取消不触库、恒可达）：第 {cancel_attempts} 次受理"
        );

        // ── turn A 的完成信封（拦截路径 200 ＋ 同步信封）──
        let (head_a, body_a) = read_http_response(&mut poster);
        assert!(
            head_a.starts_with("HTTP/1.1 200"),
            "拦截路径必须 200：{head_a}"
        );
        let outcome_a: serde_json::Value = serde_json::from_slice(&body_a).expect("信封为 JSON");
        assert_eq!(outcome_a["text"].as_str(), Some("首次末"));

        // ── 指标 (c)：event_missing == 0（事件表条数 vs 订阅者实收帧数，逐 seq 对齐）──
        let expected_seqs = {
            let actor = actor_with_all_capabilities("tester");
            let export = whcode_app::events_export(
                &server.conn,
                &whcode_app::DefaultPolicy,
                &actor,
                "S-REL-8A",
                0,
                500,
                whcode_domain::TraceLevel::default(),
            )
            .expect("导出事件");
            export
                .events
                .iter()
                .map(|row| row.seq)
                .collect::<Vec<i64>>()
        };
        let mut received_seqs: Vec<i64> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        while received_seqs.len() < expected_seqs.len() && Instant::now() < deadline {
            let Some((_opcode, payload)) =
                read_server_frame(&mut frame_buf, &mut subscriber, deadline)
            else {
                break;
            };
            let frame: serde_json::Value = serde_json::from_slice(&payload).expect("帧为 JSON");
            if frame.get("type").is_some() {
                continue; // relay 帧不带 seq
            }
            if let Some(seq) = frame["seq"].as_i64() {
                received_seqs.push(seq);
            }
        }
        let event_missing = expected_seqs
            .iter()
            .filter(|seq| !received_seqs.contains(seq))
            .count();

        // ── 判定与归档 ──
        let api_status = api.0.clone();
        let home_status = home.0.clone();
        let cancel_status = cancel.0.clone();
        assert_eq!(
            api_status.split_whitespace().nth(1),
            Some("503"),
            "turn 期间触库路径必须 503：{}",
            api.0
        );
        let busy_envelope: serde_json::Value =
            serde_json::from_slice(&api.1).expect("繁忙信封为 JSON");
        assert_eq!(busy_envelope["code"], "backpressure");
        assert_eq!(busy_envelope["retryable"], true);
        assert!(api.2.contains("retry-after: 1"), "繁忙响应须带 Retry-After");
        assert_eq!(
            home_status.split_whitespace().nth(1),
            Some("200"),
            "首页外壳在 turn 期间仍可取（ADR-058 §3.1：页面壳与静态资源仍可取）：{}",
            home.0
        );
        let home_body = String::from_utf8_lossy(&home.1).into_owned();
        assert!(
            home_body.contains("<!-- WHCODE_INITIAL_VIEW -->"),
            "turn 期间首页不得注入业务数据（注入标记必须原样保留）"
        );
        assert!(
            !home_body.contains("<li><code>"),
            "turn 期间首页不得直出会话列表"
        );
        assert!(
            !cancel_rejected_by_busy,
            "turn 期间取消不得被 busy 拒绝（只有触库路径降级）"
        );
        assert_ne!(
            cancel_status.split_whitespace().nth(1),
            Some("503"),
            "turn 期间取消必须可达（不触库）：{}",
            cancel.0
        );
        assert_eq!(
            cancel_status.split_whitespace().nth(1),
            Some("200"),
            "取消应正常受理：{} / {}",
            cancel.0,
            String::from_utf8_lossy(&cancel.1)
        );
        assert_eq!(event_missing, 0, "turn 结束后事件必须全部送达订阅者");
        assert!(
            first_delta >= Duration::from_millis(900),
            "首帧 delta 不应早于工厂睡眠窗口：{first_delta:?}"
        );
        assert!(
            first_delta <= Duration::from_secs(5),
            "首帧 delta 延迟异常：{first_delta:?}"
        );

        let archive = serde_json::json!({
            "adr": "ADR-058 §2.8.8 用例 8（三指标端到端）",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "build": if cfg!(debug_assertions) { "debug" } else { "release" },
            "command": "cargo test -p whcode-bin turn_ws_relay_first_delta_busy_codes_and_event_missing -- --nocapture",
            "scenario": {
                "provider": "stub",
                "script_chunks": ["首", "次", "末"],
                "factory_hold_ms": 900,
                "subscriber": "GET /ws（WebSocket 订阅者）",
            },
            "measurements": {
                "first_delta_ms": u64::try_from(first_delta.as_millis()).unwrap_or(u64::MAX),
                "chunk_frames": chunk_frames.len(),
                "loss_frames": 0,
                "envelope_text": outcome_a["text"],
                "probe_db_touching_status": api_status,
                "probe_db_touching_code": busy_envelope["code"],
                "probe_home_status": home_status,
                "probe_home_injected": false,
                "probe_cancel_status": cancel_status,
                "probe_cancel_attempts": cancel_attempts,
                "probe_ws_status": "HTTP/1.1 101（ws_connect 内断言）",
                "events_expected": expected_seqs.len(),
                "events_received": received_seqs.len(),
                "event_missing": event_missing,
            },
            "verdict": {
                "first_delta": "pass",
                "busy_codes": "pass",
                "event_missing_zero": "pass",
            },
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&archive).expect("归档 JSON")
        );
        if std::env::var_os("WHCODE_TURN_WS_RELAY_ARCHIVE").is_some() {
            write_relay_artifact("turn-ws-relay-e2e.json", &archive);
        }
    }

    /// 用例 9：慢消费者变体——服务循环不排水导致有界通道满时，丢帧以 `llm.loss` 公开、
    /// 计数正确，数据库事件表不丢事件（事件数与 seq 连续）。
    ///
    /// 生产路径照原样执行：`turn_intercept` spawn 的工作线程在**无排水**的情况下跑完整个
    /// turn，`sync_channel(TURN_PROGRESS_CAPACITY)` 只能接住前 64 块，其余 `try_send`
    /// 失败并逐一计数——丢帧数是确定值，不是统计推断。
    #[test]
    fn slow_consumer_loss_is_published_and_events_survive() {
        const SESSION: &str = "S-REL-9";
        const CHUNKS: usize = 70;
        let chunks: Vec<String> = (0..CHUNKS).map(|index| format!("块{index}")).collect();
        let steps = vec![whcode_llm::provider::StubStep {
            chunks: chunks.clone(),
            finish_reason: "stop".to_string(),
            tool_calls: Vec::new(),
        }];
        let security = relay_security(steps, Duration::ZERO);
        let actor = actor_with_all_capabilities("tester");
        let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "慢消费者")));
        let body = format!(
            r#"{{"session":"{SESSION}","provider":"p","prompt":"慢消费者","request_id":"R-REL-9"}}"#
        );
        let request = api::parse_request(&llm_run_request(&body)).expect("解析请求");
        let slots = turn_slots();
        let TurnIntercept::Pending(mut reply) = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &slots,
            None,
            &security.steer,
        ) else {
            panic!("LLM 已接线必须转入工作线程拦截");
        };
        let pending = reply.turn_pending.take().expect("通道组");
        // 关键：先不排水，等工作线程把整轮块生产完（生产快于消费＝慢消费者）。
        pending
            .worker
            .expect("worker")
            .join()
            .expect("工作线程结束");
        assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
        let lost = pending.dropped.load(Ordering::Acquire);
        assert_eq!(
            lost,
            (CHUNKS - TURN_PROGRESS_CAPACITY) as u64,
            "超出通道容量的每一块都必须被计数（丢帧数确定）"
        );

        // 慢消费者就位：不读 socket 的订阅者；发起连接转入 TurnPending。
        let mut state = BroadcastState::new();
        let subscriber_id = state.register().expect("订阅者");
        let (mut subscriber, mut peer) = client_pair();
        subscriber.phase = Phase::Subscriber {
            id: subscriber_id,
            input: Vec::new(),
            out: None,
        };
        let mut initiator = dummy_client();
        initiator.phase = Phase::TurnPending {
            session: pending.session,
            request_id: pending.request_id,
            progress: pending.progress,
            done: pending.done,
            worker: None,
            dropped: pending.dropped,
        };
        let mut clients = [initiator, subscriber];
        let mut progressed = false;
        let mut relayed: Vec<serde_json::Value> = Vec::new();
        let mut frame_buf: Vec<u8> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let (subagent_spawn_tx, _subagent_spawn_rx) =
                std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
            drain_turn_pending(
                &mut clients,
                &mut state,
                &mut progressed,
                &subagent_spawn_tx,
            );
            // 正常读尽当前可读帧（不参与丢帧判定；丢帧由通道侧计数）。
            let quiet = Instant::now() + Duration::from_millis(50);
            while let Some((opcode, payload)) = read_server_frame(&mut frame_buf, &mut peer, quiet)
            {
                if opcode != 0x1 {
                    continue; // 控制帧（ping/pong/close）不参与断言
                }
                match serde_json::from_slice(&payload) {
                    Ok(frame) => relayed.push(frame),
                    Err(err) => panic!(
                        "帧为 JSON：opcode={opcode:#x} len={} bytes={payload:?}：{err}",
                        payload.len()
                    ),
                }
            }
            if matches!(&clients[0].phase, Phase::Writing { .. }) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "发起连接必须在 30 s 内收敛为响应写出"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let Phase::Writing { buf, .. } = &clients[0].phase else {
            unreachable!("上方循环条件已判定为 Writing");
        };
        let (head, body) = split_http_response(buf);
        assert!(head.starts_with("HTTP/1.1 200"), "完成信封必须 200：{head}");
        let outcome: serde_json::Value = serde_json::from_slice(&body).expect("信封为 JSON");

        let chunk_frames: Vec<&serde_json::Value> = relayed
            .iter()
            .filter(|frame| frame["type"] == "llm.chunk")
            .collect();
        let loss_frames: Vec<&serde_json::Value> = relayed
            .iter()
            .filter(|frame| frame["type"] == "llm.loss")
            .collect();
        assert_eq!(
            chunk_frames.len(),
            TURN_PROGRESS_CAPACITY,
            "通道容量内的块必须逐块送达"
        );
        assert_eq!(loss_frames.len(), 1, "丢帧必须以单条 llm.loss 公开");
        assert_eq!(
            loss_frames[0]["dropped"].as_u64(),
            Some(lost),
            "llm.loss 的计数必须等于实际丢弃数"
        );
        assert_eq!(loss_frames[0]["session"], SESSION);
        assert_eq!(loss_frames[0]["request_id"], "R-REL-9");
        assert_eq!(
            chunk_frames.len() as u64 + lost,
            CHUNKS as u64,
            "守恒：送达帧 ＋ 丢弃数 = 本 turn 产出块数"
        );
        assert_eq!(
            outcome["text"].as_str(),
            Some(chunks.concat().as_str()),
            "丢帧只影响 WS 呈现，不改变完成信封（I5）"
        );

        // 事件表不丢事件：每块一条 StreamingChunk，且 seq 连续无空洞。
        let guard = turn_conn.lock_or_recover();
        let seqs = session_seqs(&guard, SESSION);
        let message_seqs = session_message_seqs(&guard, SESSION);
        let workspace_total: i64 = guard
            .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
            .expect("全库事件计数");
        let workspace_max: i64 = guard
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM events", [], |row| {
                row.get(0)
            })
            .expect("全库最大 seq");
        let streaming: i64 = guard
            .query_row(
                "SELECT count(*) FROM events WHERE session_id = ? AND kind = 'StreamingChunk'",
                [SESSION],
                |row| row.get(0),
            )
            .expect("计数 StreamingChunk");
        drop(guard);
        let total = seqs.len() as i64;
        // 事件与消息共用同一序号池（`MAX(seq)+1` 分配，消息序号编码在 `MSG-<seq>`）：
        // 两表合并后必须连续无空洞——已分配序号未落到任一表，就是丢行。
        let mut combined: Vec<i64> = seqs.iter().chain(message_seqs.iter()).copied().collect();
        combined.sort_unstable();
        let contiguous = combined
            .iter()
            .enumerate()
            .all(|(offset, seq)| *seq == offset as i64 + 1);
        println!(
            "用例 9 事件表：会话 {SESSION} 共 {total} 条事件（首 {:?} 末 {:?}）；消息序号 {message_seqs:?}；全库 {workspace_total} 条事件、最大 seq {workspace_max}；StreamingChunk {streaming} 条（产出块数 {CHUNKS}）",
            seqs.first(),
            seqs.last()
        );
        assert_eq!(
            streaming, CHUNKS as i64,
            "每个流式块必须落一条事件（丢帧不得丢事件）"
        );
        assert!(
            total > streaming,
            "事件总数必须包含流式块事件与 turn 生命周期事件"
        );
        assert_eq!(
            message_seqs.len(),
            2,
            "本 turn 应落两条消息（user ＋ assistant）：{message_seqs:?}"
        );
        assert!(
            contiguous,
            "事件与消息合并后的序号必须连续无空洞（事件 seq {seqs:?}；消息序号 {message_seqs:?}）"
        );
    }

    /// 用例 10：turn 前后线程与句柄差——turn 期间线程增量 ≤ 2，结束后回到基线。
    ///
    /// 口径与 `whcode-xtask measure-resources`（ADR-121）同源：进程快照取自
    /// [`whcode_platform::process_stats`]（Windows 经 `Get-Process` 读取线程数/句柄数）。
    /// 非 Windows 平台该函数返回结构化错误（不返回 0 伪装成功），此时显式打印“未取得”
    /// 并跳过：验收目标为 Windows 11 amd64（ADR-013），不把未实现平台当作通过。
    ///
    /// 为什么单独执行：本二进制其余用例并行跑真实服务循环、客户端线程与套接字，进程级
    /// 线程/句柄计数会被这些测试基建抬高，严格断言留在常规套件里会变成不稳定门禁。
    /// 实验按仓库既有口径以显式命令运行并归档，见 `artifacts/turn-ws-relay-2026-11-09/`。
    #[test]
    #[ignore = "资源实验：须单独执行（并行用例会污染进程线程/句柄计数）：\
                cargo test -p whcode-bin turn_resources -- --ignored --test-threads=1 --nocapture"]
    fn turn_resources_return_to_baseline() {
        let security = relay_security(chunk_script(&["资源"]), Duration::from_secs(4));
        let actor = actor_with_all_capabilities("tester");
        let turn_conn = Arc::new(Mutex::new(seeded_session("S-REL-10", "资源")));
        clear_relay_markers(&["S-REL-10"], &["R-REL-10", "R-REL-10-WARM"]);
        let body =
            r#"{"session":"S-REL-10","provider":"p","prompt":"资源","request_id":"R-REL-10"}"#;
        let request = api::parse_request(&llm_run_request(body)).expect("解析请求");
        let slots = turn_slots();

        // 预热：先跑一个不测量的 turn。DuckDB 线程池、工具注册表、取消目录等在首轮惰性
        // 建立；不预热，基线会把“一次性初始化”记到被测 turn 头上，测到的就不是增量。
        let warm_security = relay_security(chunk_script(&["预热"]), Duration::ZERO);
        let warm_body =
            r#"{"session":"S-REL-10","provider":"p","prompt":"预热","request_id":"R-REL-10-WARM"}"#;
        let warm_request = api::parse_request(&llm_run_request(warm_body)).expect("解析预热请求");
        let TurnIntercept::Pending(mut warm) = turn_intercept(
            &turn_conn,
            &actor,
            &warm_security,
            None,
            &warm_request,
            &slots,
            None,
            &warm_security.steer,
        ) else {
            panic!("预热 turn 必须转入工作线程拦截");
        };
        warm.turn_pending
            .take()
            .expect("预热通道组")
            .worker
            .expect("预热 worker")
            .join()
            .expect("预热工作线程结束");
        std::thread::sleep(Duration::from_millis(300));

        let baseline = match whcode_platform::process_stats(std::process::id()) {
            Ok(stats) => stats,
            Err(err) => {
                println!(
                    "用例 10 未取得：进程资源读取不可用（{}）；验收目标 Windows 11 amd64",
                    err.message
                );
                return;
            }
        };
        let TurnIntercept::Pending(mut reply) = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &slots,
            None,
            &security.steer,
        ) else {
            panic!("LLM 已接线必须转入工作线程拦截");
        };
        let pending = reply.turn_pending.take().expect("通道组");
        // 工作线程在工厂 hold 期间持锁睡眠：此窗口即“turn 进行中”。
        let worker_deadline = Instant::now() + Duration::from_secs(5);
        while slots.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < worker_deadline, "工作线程未按时占用槽位");
            std::thread::sleep(Duration::from_millis(5));
        }
        let during = match whcode_platform::process_stats(std::process::id()) {
            Ok(stats) => stats,
            Err(err) => {
                println!("用例 10 未取得（turn 期间采样失败）：{}", err.message);
                let _ = pending.worker.map(std::thread::JoinHandle::join);
                return;
            }
        };
        pending
            .worker
            .expect("worker")
            .join()
            .expect("工作线程结束");
        assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
        // 收敛后再采样：给线程退出与文件句柄释放留出余量。
        std::thread::sleep(Duration::from_millis(200));
        let after = match whcode_platform::process_stats(std::process::id()) {
            Ok(stats) => stats,
            Err(err) => {
                println!("用例 10 未取得（结束后采样失败）：{}", err.message);
                return;
            }
        };
        println!(
            "用例 10 原始测量：基线 线程 {} 句柄 {}；turn 中 线程 {} 句柄 {}；\
             结束后 线程 {} 句柄 {}",
            baseline.threads,
            baseline.handles,
            during.threads,
            during.handles,
            after.threads,
            after.handles
        );
        let thread_delta = during.threads.saturating_sub(baseline.threads);
        let archive = serde_json::json!({
            "adr": "ADR-058 §2.8.8 用例 10（资源：线程与句柄差）",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "build": if cfg!(debug_assertions) { "debug" } else { "release" },
            "command": "cargo test -p whcode-bin turn_resources -- --ignored --test-threads=1 --nocapture",
            "measurement_note": "口径修正（2026-11-09）：首次测量把 baseline 采在 relay_security／seeded_session 之前，DuckDB 线程池、TLS/HTTP 客户端与套接字的一次性装配被算进 turn 增量（旧读数：基线 2 线程／153 句柄、turn 中 82／236、结束 81／234，差 79—80）。修正后先完成装配并跑一个预热 turn，再采基线，使增量只归因于被测 turn 的 worker 线程与套接字；原始三组采样与判定照旧保留。",
            "measurement_source": "whcode_platform::process_stats（Windows 经 Get-Process 读线程数/句柄数）",
            "raw": {
                "baseline": { "threads": baseline.threads, "handles": baseline.handles },
                "during_turn": { "threads": during.threads, "handles": during.handles },
                "after_turn": { "threads": after.threads, "handles": after.handles },
            },
            "derived": {
                "thread_delta_during": thread_delta,
                "thread_delta_after": after.threads as i64 - baseline.threads as i64,
                "handle_delta_after": after.handles as i64 - baseline.handles as i64,
            },
            "verdict": {
                "thread_delta_within_2": thread_delta <= 2,
                "threads_back_to_baseline": after.threads <= baseline.threads,
                "handles_not_increased": after.handles <= baseline.handles,
            },
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&archive).expect("资源归档 JSON")
        );
        write_relay_artifact("turn-resources.json", &archive);
        assert!(
            thread_delta <= 2,
            "turn 期间线程增量必须 ≤2（实际 {thread_delta}：基线 {} → turn 中 {}）",
            baseline.threads,
            during.threads
        );
        assert!(
            after.threads <= baseline.threads,
            "turn 结束后线程必须回到基线（不归零即失败）：基线 {} → 结束后 {}",
            baseline.threads,
            after.threads
        );
        assert!(
            after.handles <= baseline.handles,
            "turn 结束后句柄不得高于基线：基线 {} → 结束后 {}",
            baseline.handles,
            after.handles
        );
    }

    #[test]
    fn approval_routes_list_and_decide_on_the_busy_path() {
        use std::sync::Arc;
        use whcode_app::approval::ApprovalAnswerer;

        let security = ServeSecurity {
            approvals: Arc::new(ServeApprovals {
                policy: whcode_app::approval::ApprovalPolicy::default(),
                wait_ms: 5_000,
                answers: whcode_app::approval::InteractiveApprovals::new(),
            }),
            ..ServeSecurity::loopback()
        };
        let answers = Arc::clone(&security.approvals);
        let request = whcode_domain::approval::ApprovalRequest::new(
            "AR-ROUTE",
            "TX-ROUTE",
            "shell",
            "S-1",
            whcode_domain::approval::ApprovalRule::Ask,
            Some("测试请求".to_string()),
            9,
        )
        .expect("请求");
        let waiter = {
            let answers = Arc::clone(&answers);
            let request = request.clone();
            std::thread::spawn(move || answers.answers.answer(&request, 5_000))
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while answers.answers.pending_len() == 0 {
            assert!(Instant::now() < deadline, "请求未登记");
            std::thread::sleep(Duration::from_millis(5));
        }

        // 忙时路径也必须可达（busy_or_static 直接调用，验证路由先于 503 兜底）。
        let actor = actor_with_all_capabilities("approval-route");
        let pending = busy_or_static(
            b"GET /api/approvals/pending HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
            &security,
            &actor,
        );
        let body = String::from_utf8_lossy(&pending.response.body).to_string();
        assert_eq!(pending.response.status, 200);
        assert!(body.contains("AR-ROUTE"), "{body}");
        assert!(body.contains("\"tool\":\"shell\""), "{body}");

        let decide_body = r#"{"request_id":"AR-ROUTE","answer":"approve_turn"}"#;
        let decide_raw = format!(
            "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{decide_body}",
            decide_body.len()
        );
        let decided = busy_or_static(decide_raw.as_bytes(), &security, &actor);
        assert_eq!(decided.response.status, 200);
        assert_eq!(
            waiter.join().expect("等待线程").expect("应答"),
            Some(whcode_domain::approval::ApprovalAnswer::ApproveTurn)
        );

        // 四态之外的值拒绝；未知请求 404。
        let bad_body = r#"{"request_id":"AR-ROUTE","answer":"yolo"}"#;
        let bad_raw = format!(
            "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{bad_body}",
            bad_body.len()
        );
        let bad = busy_or_static(bad_raw.as_bytes(), &security, &actor);
        assert_eq!(bad.response.status, 400);
        // 未知请求 id：体长度按实际内容重算（请求边界只取声明长度）。
        let missing_body = decide_body.replace("AR-ROUTE", "AR-MISSING");
        let missing_raw = format!(
            "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{missing_body}",
            missing_body.len()
        );
        let missing = busy_or_static(missing_raw.as_bytes(), &security, &actor);
        assert_eq!(missing.response.status, 404);
    }

    /// 审批规则设置面（T259／FR-751）：列表、写入、撤销；`ask` 不得持久化。
    /// ADR-119：自动化会话幂等——同一任务 id 多次取会话不重复建（第二次复用），不同任务
    /// 派生不同会话，库中恰好各一条。
    #[test]
    fn ensure_automation_session_is_idempotent_per_task() {
        let conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");

        let first = ensure_automation_session(&conn, "nightly").expect("首次建会话");
        assert_eq!(first, "automation:nightly");
        let second = ensure_automation_session(&conn, "nightly").expect("复用会话");
        assert_eq!(second, first, "同一任务必须复用同一会话，不重复建");

        let other = ensure_automation_session(&conn, "weekly").expect("另一任务");
        assert_eq!(other, "automation:weekly");
        assert_ne!(other, first, "不同任务派生不同会话");

        let count = whcode_store::directory::list_sessions(
            &conn,
            false,
            whcode_store::directory::MAX_LIST_LIMIT,
        )
        .expect("列会话")
        .len();
        assert_eq!(count, 2, "两个任务各一条会话，无重复行");
    }

    /// ADR-119 端到端（确定性，不经 60s 节流与真实循环）：到期任务经 `run_automation_tick`
    /// 认领→幂等建会话→派发后台 turn（stub LLM 完成整轮）→槽位归还→`complete_due` 落库。
    /// 闭合 serve 循环派发的信号链（注册缺口的端到端收口）。
    #[test]
    fn automation_tick_dispatches_turn_end_to_end_with_stub_llm() {
        use whcode_app::automation::{
            AutomationScheduler, AutomationTaskSpec, RunOutcome, persist,
        };

        let security = relay_security(
            vec![whcode_llm::provider::StubStep {
                chunks: vec!["完成".to_string()],
                finish_reason: "stop".to_string(),
                tool_calls: Vec::new(),
            }],
            Duration::ZERO,
        );
        let actor = actor_with_all_capabilities("automation-e2e");
        let conn = Arc::new(Mutex::new({
            let mut conn = Connection::open_in_memory().expect("内存库");
            apply_migrations(&conn).expect("迁移");
            // 到期任务（interval 1000、first_run 0、prompt 非空）：now=0 即到期 slot 0。
            let mut scheduler = AutomationScheduler::new();
            scheduler
                .add(AutomationTaskSpec {
                    id: "nightly".to_string(),
                    interval_ms: 1_000,
                    first_run_ms: 0,
                    idle_only: false,
                    max_retries: 2,
                    prompt: "巡检并汇报".to_string(),
                })
                .expect("添加任务");
            persist(&mut conn, &scheduler).expect("写入任务");
            conn
        }));
        let active_turns = Arc::new(AtomicUsize::new(0));
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let dispatch = AutomationDispatch {
            conn: Arc::clone(&conn),
            llm: Arc::clone(&security.llm),
            approvals: Arc::clone(&security.approvals),
            actor: actor.clone(),
            active_turns: Arc::clone(&active_turns),
            done_tx: done_tx.clone(),
            subagent_done_tx: std::sync::mpsc::channel::<SubagentCompletion>().0,
        };
        let mut workers = Vec::new();
        let mut progressed = false;
        // 认领 + 派发（持锁调用；派发后立即返回，后台 worker 待连接空闲再跑 turn）。
        {
            let mut guard = conn.lock_or_recover();
            run_automation_tick(
                &dispatch,
                &mut guard,
                &active_turns,
                &mut workers,
                &mut progressed,
                None,
                serve_now_ms(),
            );
        }
        assert!(
            matches!(
                whcode_store::directory::get_session(&conn.lock_or_recover(), "automation:nightly"),
                Ok(Some(_))
            ),
            "到期任务必须建立幂等会话"
        );
        assert_eq!(
            active_turns.load(Ordering::Acquire),
            1,
            "派发占用一个 turn 槽"
        );
        assert!(progressed, "有派发即标记进展");
        assert_eq!(workers.len(), 1);

        // 连接空闲后 join worker：stub LLM 完成整轮，槽位归还、回送 Succeeded。
        workers
            .pop()
            .expect("一个在途 worker")
            .join()
            .expect("worker 结束");
        assert_eq!(
            active_turns.load(Ordering::Acquire),
            0,
            "worker 退出归还槽位"
        );

        let (task_id, outcome) = done_rx.try_recv().expect("worker 回送结果");
        assert_eq!(task_id, "nightly");
        assert_eq!(outcome, RunOutcome::Succeeded, "stub 完成整轮即成功");
        {
            let mut guard = conn.lock_or_recover();
            whcode_app::automation::complete_due(&mut guard, &task_id, outcome).expect("完成落库");
        }
        let after = whcode_app::automation::load(&conn.lock_or_recover()).expect("重载");
        assert_eq!(after.tasks()[0].attempts, 0, "成功后 attempts 清零");
    }

    /// ADR-111 §2.3（修订·子会话策略）端到端（确定性，stub LLM）：子代理经
    /// `dispatch_subagent_turn` 在独立子会话 `subagent:parent:s1` 跑一次真实 turn（stub
    /// 完成整轮）→槽位归还→回送 `(s1, Succeeded)`→`subagent_result_from_outcome`→
    /// `orchestrator.complete`→`join` 取终态。闭合“真实子 turn 后台接线＋子会话单写者”
    /// 信号链（T448 注册缺口的端到端收口）。
    #[test]
    fn subagent_turn_dispatches_in_subsession_and_completes() {
        let security = relay_security(
            vec![whcode_llm::provider::StubStep {
                chunks: vec!["子任务完成".to_string()],
                finish_reason: "stop".to_string(),
                tool_calls: Vec::new(),
            }],
            Duration::ZERO,
        );
        let actor = actor_with_all_capabilities("subagent-e2e");
        let conn = Arc::new(Mutex::new({
            let conn = Connection::open_in_memory().expect("内存库");
            apply_migrations(&conn).expect("迁移");
            conn
        }));
        let active_turns = Arc::new(AtomicUsize::new(0));
        let (done_tx, _done_rx) = std::sync::mpsc::channel();
        let (subagent_done_tx, subagent_done_rx) = std::sync::mpsc::channel::<SubagentCompletion>();
        let dispatch = AutomationDispatch {
            conn: Arc::clone(&conn),
            llm: Arc::clone(&security.llm),
            approvals: Arc::clone(&security.approvals),
            actor: actor.clone(),
            active_turns: Arc::clone(&active_turns),
            done_tx: done_tx.clone(),
            subagent_done_tx: subagent_done_tx.clone(),
        };

        // 派发后台 turn（stub LLM 在子会话 `subagent:parent:s1` 完成整轮；单写者经连接锁保持）。
        let handle =
            dispatch_subagent_turn(&dispatch, "parent", "call-1", "s1", "巡检并汇报", "p", None)
                .expect("派发子代理 turn");
        assert_eq!(
            active_turns.load(Ordering::Acquire),
            1,
            "派发占一个 turn 槽"
        );
        handle.join().expect("worker 结束");
        assert_eq!(
            active_turns.load(Ordering::Acquire),
            0,
            "worker 退出归还槽位"
        );

        // 回送完成（带 parent_session + tool_call_id，join 点落父会话终态用）。
        let completion = subagent_done_rx.try_recv().expect("worker 回送");
        assert_eq!(completion.subagent_id, "s1");
        assert_eq!(completion.parent_session, "parent");
        assert_eq!(completion.tool_call_id, "call-1");
        assert_eq!(
            completion.outcome,
            whcode_app::automation::RunOutcome::Succeeded,
            "stub 完成整轮即成功"
        );

        // 子会话单写者：真实 turn 在子会话 `subagent:parent:s1` 落了 turn 事件（可归因）。
        let subsession = subagent_session_id("parent", "s1");
        let conn_guard = conn.lock_or_recover();
        assert!(
            matches!(
                whcode_store::directory::get_session(&conn_guard, &subsession),
                Ok(Some(_))
            ),
            "子代理 turn 必须建立独立子会话"
        );
        let events: i64 = conn_guard
            .query_row(
                "SELECT COUNT(*) FROM events WHERE session_id = ?",
                duckdb::params![subsession],
                |row| row.get(0),
            )
            .expect("查询事件");
        assert!(
            events > 0,
            "子会话必须承载子代理 turn 的事件（真实 turn 已跑）"
        );
    }

    /// join 点落父会话终态：把父 turn 委派的 `ToolCallStarted`（面板“运行中”）升级为
    /// `ToolCallFinished`（state=completed/failed）——面板按 `tool_call_id` 配对（ADR-111 §2.3）。
    #[test]
    fn finalize_subagent_completion_writes_paired_terminal_to_parent() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        let parent = whcode_store::directory::create_session(&conn, "父会话", None, "active", 1)
            .expect("父会话")
            .id;
        // 先落一个 spawn 的 ToolCallStarted（模拟父 turn 委派，面板显示“运行中”）。
        let started = whcode_store::turn::TurnEventDraft {
            kind: whcode_domain::EventKind::ToolCallStarted,
            request_id: Some("req-1".to_string()),
            tool_call_id: Some("call-9".to_string()),
            client_id: None,
            payload: serde_json::json!({
                "kind": "ToolCallStarted",
                "tool_name": "spawn_subagent",
                "tool_call_id": "call-9",
                "subagent_id": "s1",
            }),
        };
        whcode_store::turn::append_turn(&mut conn, &parent, &[started], &[]).expect("落 started");
        // join 点据完成结果落终态（completed）。
        let completion = SubagentCompletion {
            tool_call_id: "call-9".to_string(),
            subagent_id: "s1".to_string(),
            parent_session: parent.clone(),
            outcome: whcode_app::automation::RunOutcome::Succeeded,
        };
        finalize_subagent_completion(&mut conn, &completion).expect("落终态");
        // 面板子代理行：按 tool_call_id 配对 Started/Finished，completed→Ok。
        let rows = whcode_app::panels::subagent_runs(&conn, Some(&parent)).expect("子代理行");
        assert_eq!(rows.len(), 1, "一个子代理行");
        assert!(
            matches!(rows[0].state, whcode_app::panels::SubagentState::Ok),
            "completed 终态须映射为 Ok（面板配对成功）"
        );
    }

    #[test]
    fn approval_rules_routes_list_set_and_revoke() {
        use api::{HttpRequest, Method};

        let mut conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        let actor = actor_with_all_capabilities("rules-route");
        let get = |path: &str| HttpRequest {
            method: Method::Get,
            path: path.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        };
        let post = |path: &str, body: serde_json::Value| HttpRequest {
            method: Method::Post,
            path: path.to_string(),
            headers: vec![("content-type".to_string(), "application/json".to_string())],
            body: body.to_string().into_bytes(),
        };
        let body_of = |reply: &Reply| String::from_utf8_lossy(&reply.response.body).to_string();

        let empty = approval_rules_route(&mut conn, &actor, &get("/api/approvals/rules"))
            .expect("列表路由");
        assert_eq!(empty.response.status, 200);
        assert!(
            body_of(&empty).contains("\"rules\":[]"),
            "{}",
            body_of(&empty)
        );

        let set = approval_rules_route(
            &mut conn,
            &actor,
            &post(
                "/api/approvals/rules",
                serde_json::json!({ "tool": "shell", "rule": "deny" }),
            ),
        )
        .expect("写入路由");
        assert_eq!(set.response.status, 200);

        let list = approval_rules_route(&mut conn, &actor, &get("/api/approvals/rules"))
            .expect("列表路由");
        let body = body_of(&list);
        assert!(
            body.contains("\"tool\":\"shell\"") && body.contains("\"rule\":\"deny\""),
            "{body}"
        );

        // `ask` 不是可持久化的规则：写进去会让“撤销后回到什么值”含混。
        let ask = approval_rules_route(
            &mut conn,
            &actor,
            &post(
                "/api/approvals/rules",
                serde_json::json!({ "tool": "shell", "rule": "ask" }),
            ),
        )
        .expect("写入路由");
        assert_eq!(ask.response.status, 400);

        let revoke = approval_rules_route(
            &mut conn,
            &actor,
            &post(
                "/api/approvals/rules/revoke",
                serde_json::json!({ "tool": "shell" }),
            ),
        )
        .expect("撤销路由");
        assert_eq!(revoke.response.status, 200);
        assert!(body_of(&revoke).contains("\"removed\":true"));

        // 重复撤销：200 但 removed=false（幂等、不伪造删除）。
        let again = approval_rules_route(
            &mut conn,
            &actor,
            &post(
                "/api/approvals/rules/revoke",
                serde_json::json!({ "tool": "shell" }),
            ),
        )
        .expect("撤销路由");
        assert!(body_of(&again).contains("\"removed\":false"));

        // 非规则路径不归本路由（交由后续路由/503 兜底）。
        assert!(approval_rules_route(&mut conn, &actor, &get("/api/approvals/pending")).is_none());
    }

    /// B4 只读面板路由（T259／FR-749／750）：空态显式、空白会话参数拒绝、
    /// 非面板路径不接管。
    #[test]
    fn panels_routes_report_explicit_empty_and_reject_blank_session() {
        use api::{HttpRequest, Method};

        let mut conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        let actor = actor_with_all_capabilities("panels-route");
        let get = |path: &str| HttpRequest {
            method: Method::Get,
            path: path.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        };
        let body_of = |reply: &Reply| String::from_utf8_lossy(&reply.response.body).to_string();

        let runs =
            panels_route(&mut conn, &actor, None, &get("/api/subagents")).expect("子代理路由");
        assert_eq!(runs.response.status, 200);
        assert!(body_of(&runs).contains("\"runs\":[]"), "{}", body_of(&runs));

        let skills = panels_route(&mut conn, &actor, None, &get("/api/skills")).expect("技能路由");
        assert_eq!(skills.response.status, 200);
        assert!(
            body_of(&skills).contains("\"skills\":[]"),
            "{}",
            body_of(&skills)
        );

        let mcp = panels_route(&mut conn, &actor, None, &get("/api/mcp")).expect("MCP 路由");
        assert_eq!(mcp.response.status, 200);
        assert!(
            body_of(&mcp).contains("\"configured\":false"),
            "未配置必须是显式 false，不是伪装成空列表：{}",
            body_of(&mcp)
        );

        // 空白会话参数显式拒绝（不静默回退到最近会话）。
        let blank =
            panels_route(&mut conn, &actor, None, &get("/api/mcp?session=")).expect("MCP 路由");
        assert_eq!(blank.response.status, 400);

        // 非面板路径不归本路由（交由后续路由/503 兜底）。
        assert!(panels_route(&mut conn, &actor, None, &get("/api/approvals/pending")).is_none());
    }

    /// 装配期策略（T257／Check 350 的装配证据）：Web 有四态按钮，因此 `shell` 默认
    /// 询问；配置可改回 allow；本地已存规则优先于配置。
    #[test]
    fn web_assembly_asks_for_shell_and_lets_stored_rules_win() {
        use crate::config::Config;
        use whcode_app::approval::SideEffectScope;
        use whcode_domain::approval::ApprovalRule;

        let dir = std::env::temp_dir().join(format!("whcode-serve-policy-{}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let mut config = Config::for_workspace(&dir);
        let none = std::iter::empty::<(String, ApprovalRule)>();

        let policy = serve_approval_policy(&config, none.clone()).expect("默认策略");
        assert_eq!(
            policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
            ApprovalRule::Ask,
            "Web 装配必须默认询问破坏性工具"
        );
        assert_eq!(
            policy.rule_for("read_file", SideEffectScope::ReadOnly),
            ApprovalRule::Allow
        );

        config
            .approval
            .tools
            .insert("shell".to_string(), ApprovalRule::Allow);
        let policy = serve_approval_policy(&config, none.clone()).expect("配置策略");
        assert_eq!(
            policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
            ApprovalRule::Allow,
            "显式配置优先于内置默认"
        );

        let stored = [("shell".to_string(), ApprovalRule::Deny)];
        let policy = serve_approval_policy(&config, stored).expect("已存规则");
        assert_eq!(
            policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
            ApprovalRule::Deny,
            "本地已存规则优先于配置与内置默认"
        );
    }

    /// 剥 WS 帧头取文本载荷（测试断言用；服务端帧不掩码）。
    fn ws_payload(frame: &[u8]) -> String {
        let header_len = match (frame[1] & 0x7F) as usize {
            126 => 4,
            127 => 10,
            _ => 2,
        };
        String::from_utf8(frame[header_len..].to_vec()).expect("UTF-8 帧载荷")
    }

    /// T439：resync 帧解析——非 resync 文本忽略；字段非法给稳定原因码。
    #[test]
    fn projection_resync_frame_parsing_is_explicit() {
        assert!(
            parse_projection_resync(r#"{"type":"llm.chunk","delta":"x"}"#)
                .expect("非 resync 忽略")
                .is_none()
        );
        assert!(
            parse_projection_resync("not json")
                .expect("非法 JSON 忽略")
                .is_none()
        );
        let request = parse_projection_resync(
            r#"{"type":"projection.resync","session":"S-1","epoch":"ep-1","seq":3}"#,
        )
        .expect("合法")
        .expect("是 resync");
        assert_eq!(request.base(), Some(("ep-1", 3)));
        assert_eq!(
            parse_projection_resync(r#"{"type":"projection.resync","session":""}"#)
                .expect_err("空 session"),
            "invalid_session"
        );
        assert_eq!(
            parse_projection_resync(r#"{"type":"projection.resync","session":"S-1","epoch":3}"#)
                .expect_err("epoch 非字符串"),
            "invalid_epoch"
        );
        assert_eq!(
            parse_projection_resync(r#"{"type":"projection.resync","session":"S-1","seq":-1}"#)
                .expect_err("seq 负数"),
            "invalid_seq"
        );
    }

    /// T439：resync 应答闭环——无 base 回快照并记录水位；同水位回空 resume；
    /// 连接忙回显式 busy。
    #[test]
    fn projection_resync_replies_snapshot_and_resume() {
        let conn = migrated_memory_conn();
        let policy = whcode_app::DefaultPolicy;
        let actor = actor_with_all_capabilities("t439-resync");
        let session = whcode_app::new_session(
            &conn,
            &policy,
            &actor,
            whcode_app::NewSession {
                title: "投影会话".to_string(),
                model: None,
                cwd: None,
            },
            1_700_000_000_000,
        )
        .expect("会话");
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        let mut cache = whcode_app::projection::ProjectionCache::new();
        let mut clients: Vec<Client> = Vec::new();
        let mut progressed = false;

        // 忙碌路径：无连接 → busy（显式、可重试）。
        assert!(state.request_resync(
            id,
            ProjectionResyncRequest {
                session: session.id.clone(),
                epoch: None,
                seq: None,
            }
        ));
        drain_projection_resync(
            &mut clients,
            &mut state,
            None,
            &policy,
            &actor,
            &mut cache,
            &mut progressed,
        );
        let frame = state.queue_mut(id).expect("在册").pop().expect("忙回复");
        let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
        assert_eq!(payload["type"], "projection.error");
        assert_eq!(payload["reason"], "busy");

        // resync 有节流窗口（RESYNC_MIN_INTERVAL）：等窗口过后再发下一条。
        std::thread::sleep(whcode_web::broadcast::RESYNC_MIN_INTERVAL);
        // 无 base → 完整快照。
        assert!(state.request_resync(
            id,
            ProjectionResyncRequest {
                session: session.id.clone(),
                epoch: None,
                seq: None,
            }
        ));
        drain_projection_resync(
            &mut clients,
            &mut state,
            Some(&conn),
            &policy,
            &actor,
            &mut cache,
            &mut progressed,
        );
        let frame = state.queue_mut(id).expect("在册").pop().expect("快照回复");
        let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
        assert_eq!(payload["type"], "projection.snapshot");
        assert_eq!(payload["reason"], "no_base");
        let epoch = payload["snapshot"]["epoch"]
            .as_str()
            .expect("epoch")
            .to_string();
        let seq = payload["snapshot"]["seq"].as_u64().expect("seq");
        assert_eq!(
            state.projection_base(id, &session.id),
            Some((epoch.as_str(), seq)),
            "快照回复后必须记录订阅者水位"
        );

        // 同水位 → 空 resume（同样等待节流窗口）。
        std::thread::sleep(whcode_web::broadcast::RESYNC_MIN_INTERVAL);
        assert!(state.request_resync(
            id,
            ProjectionResyncRequest {
                session: session.id.clone(),
                epoch: Some(epoch.clone()),
                seq: Some(seq),
            }
        ));
        drain_projection_resync(
            &mut clients,
            &mut state,
            Some(&conn),
            &policy,
            &actor,
            &mut cache,
            &mut progressed,
        );
        let frame = state
            .queue_mut(id)
            .expect("在册")
            .pop()
            .expect("resume 回复");
        let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
        assert_eq!(payload["type"], "projection.resume");
        assert_eq!(payload["deltas"].as_array().map(Vec::len), Some(0));
    }

    /// T439／FR-810：Web 写请求 `commandId` 重放回原响应且不重复执行；非法 ID 显式 400。
    #[test]
    fn command_id_replay_reuses_response_without_reexecuting() {
        let mut conn = migrated_memory_conn();
        let actor = actor_with_all_capabilities("t439-idem");
        let security = ServeSecurity::loopback();
        let post = |command_id: &str| {
            let body = format!(r#"{{"title":"幂等会话","commandId":"{command_id}"}}"#);
            raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{body}",
                body.len()
            ))
        };
        let call = |conn: &mut Connection, raw: Vec<u8>| {
            respond(
                conn,
                &dummy_turn_conn(),
                &raw,
                &actor,
                &security,
                None,
                &turn_slots(),
                None,
            )
        };
        let first = call(&mut conn, post("cmd-1"));
        assert_eq!(
            first.response.status,
            201,
            "{}",
            String::from_utf8_lossy(&first.response.body)
        );
        let replayed = call(&mut conn, post("cmd-1"));
        assert_eq!(replayed.response.status, first.response.status);
        assert_eq!(
            replayed.response.body, first.response.body,
            "重放必须回原响应（不重新执行）"
        );
        let sessions =
            whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
                .expect("列会话");
        assert_eq!(sessions.len(), 1, "重放不得重复创建会话");

        // 另一个 ID 是另一条命令：正常执行。
        let other = call(&mut conn, post("cmd-2"));
        assert_eq!(other.response.status, 201);
        let sessions =
            whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
                .expect("列会话");
        assert_eq!(sessions.len(), 2);

        // 非法 ID：显式 400（不静默忽略，不执行）。
        let invalid_body = r#"{"title":"x","commandId":"a b"}"#;
        let invalid = call(
            &mut conn,
            raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{invalid_body}",
                invalid_body.len()
            )),
        );
        assert_eq!(invalid.response.status, 400, "非法 commandId 必须显式拒绝");
        let sessions =
            whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
                .expect("列会话");
        assert_eq!(sessions.len(), 2, "非法 ID 不得执行");
    }

    /// L-3：普通响应统一携带安全头；101 升级响应不带（升级后不是 HTTP 消息）。
    #[test]
    fn responses_carry_security_headers_except_upgrade() {
        let response = api::HttpResponse {
            status: 200,
            headers: vec![("content-type".to_string(), "text/html".to_string())],
            body: b"x".to_vec(),
        };
        let csp = super::security_policy(&["http://127.0.0.1:8080".to_string()]);
        let rendered = String::from_utf8(render_response(&response, &csp)).expect("UTF-8 头");
        let lowered = rendered.to_ascii_lowercase();
        assert!(
            lowered.contains("connect-src 'self' ws://127.0.0.1:8080"),
            "CSP 必须只放行实际监听来源的 ws 来源（F-07）：{rendered}"
        );
        assert!(
            !lowered.contains("connect-src 'self' ws: wss:"),
            "不得再用 scheme 源放行任意主机：{rendered}"
        );
        for name in [
            "x-content-type-options: nosniff",
            "x-frame-options: deny",
            "referrer-policy: no-referrer",
            "content-security-policy:",
        ] {
            assert!(lowered.contains(name), "缺少安全头 {name}：{rendered}");
        }
        // 显式同名头优先，不重复追加。
        let custom = api::HttpResponse {
            status: 200,
            headers: vec![("x-frame-options".to_string(), "SAMEORIGIN".to_string())],
            body: Vec::new(),
        };
        let rendered = String::from_utf8(render_response(&custom, &csp)).expect("UTF-8 头");
        assert_eq!(rendered.matches("x-frame-options").count(), 1, "{rendered}");
        assert!(rendered.contains("SAMEORIGIN"), "{rendered}");

        let upgrade = api::HttpResponse {
            status: 101,
            headers: vec![("upgrade".to_string(), "websocket".to_string())],
            body: Vec::new(),
        };
        let rendered = String::from_utf8(render_response(&upgrade, &csp)).expect("UTF-8 头");
        assert!(!rendered.contains("content-security-policy"), "{rendered}");
    }
}
