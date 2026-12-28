//! 运行时共享状态类型：回复、阶段与客户端（006 SA-002 从 `serve.rs` 按面拆出）。

use super::*;

/// 一次响应：HTTP 响应 + WS 升级标记。
pub(crate) struct Reply {
    pub(crate) response: HttpResponse,
    /// 101 握手成功：连接转入订阅者复用（事件广播，Check 199/209）——不再立即关闭。
    pub(crate) ws_upgrade: bool,
    /// turn 工作线程通道（ADR-058）：`Some` 时连接转入 [`Phase::TurnPending`]，
    /// `response` 字段不使用。
    pub(crate) turn_pending: Option<TurnPendingReply>,
}

/// turn 工作线程的通道组（ADR-058）：增量**有损**回传（`try_send` 满即丢）＋完成
/// 保证送达。
///
/// `session`/`request_id` 随每个 delta 帧广播（评审 M9）：缺了它们，两个活跃 turn
/// 的增量在同一条订阅者流上无法区分。`dropped` 累计通道满时丢弃的帧数，收敛时以
/// `llm.loss` 帧公开——丢帧可见，不静默吞掉。
pub(crate) struct TurnPendingReply {
    pub(crate) session: String,
    pub(crate) request_id: Option<String>,
    pub(crate) progress: std::sync::mpsc::Receiver<(u64, String)>,
    pub(crate) done: std::sync::mpsc::Receiver<Result<whcode_app::turn::TurnOutcome, WhError>>,
    pub(crate) worker: Option<std::thread::JoinHandle<()>>,
    pub(crate) dropped: Arc<AtomicU64>,
}

impl Reply {
    pub(crate) fn plain(response: HttpResponse) -> Self {
        Self {
            response,
            ws_upgrade: false,
            turn_pending: None,
        }
    }
}

/// 连接阶段（单线程状态机；阶段转移只发生在服务循环内）。
pub(crate) enum Phase {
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
pub(crate) struct Client {
    pub(crate) io: ConnIo,
    pub(crate) phase: Phase,
    pub(crate) last_active: Instant,
    /// 连接建立时刻：读阶段总时限的起点（见 [`REQUEST_READ_DEADLINE`]）。
    pub(crate) accepted_at: Instant,
    /// 对端地址：按来源限制并发连接数（见 [`MAX_CLIENTS_PER_PEER`]）。
    pub(crate) peer: SocketAddr,
    /// 标记待回收：tick 末统一移除并注销（[`super::ws_frames::reap`]）。
    pub(crate) dead: bool,
    /// 本连接响应使用的 CSP（按启动时实际监听来源生成；F-07）。
    pub(crate) csp: String,
}
