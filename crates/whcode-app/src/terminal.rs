//! # 终端宿主端口（ADR-115）
//!
//! 前端（GUI side pane Terminal 标签、TUI 终端面板）共用的管道式 shell 端口：前端不触
//! 进程，由装配根实现 [`TerminalHost`] 并注入。输出经有界同步通道（容量
//! [`TERMINAL_CHANNEL_CAP`]）交付，慢消费者形成背压；读线程只在子进程存活或管道未
//! EOF 时写。约束与差异见 ADR-115（单会话、无 PTY、ANSI 屏幕不支持）。

use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use whcode_domain::WhError;

/// 终端输出通道容量（ADR-115；读线程与前端之间的有界背压）。
pub const TERMINAL_CHANNEL_CAP: usize = 16;

/// 终端输出事件（ADR-115）：一次读取的行、截断标记与进程是否已退出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalEvent {
    /// 本次新增的行（已按 UTF-8 有损解码）。
    pub lines: Vec<String>,
    /// 该会话是否已发生截断（环形缓冲丢过最旧行）。
    pub truncated: bool,
    /// 子进程是否已退出（EOF）。
    pub exited: bool,
}

/// 读线程唤醒句柄：把输出事件交给异步订阅（GUI 的 iced 订阅流）。
struct TerminalWake {
    state: Arc<Mutex<TerminalChannelState>>,
}

impl TerminalWake {
    fn wake(&self) {
        let waker = match self.state.lock() {
            Ok(mut guard) => guard.waker.take(),
            Err(poisoned) => poisoned.into_inner().waker.take(),
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// 终端输出发送端（装配根读线程持有；ADR-115）：有界同步通道，慢消费者形成背压。
#[derive(Clone)]
pub struct TerminalSender {
    tx: std::sync::mpsc::SyncSender<TerminalEvent>,
    wake: Arc<TerminalWake>,
}

impl std::fmt::Debug for TerminalSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalSender").finish_non_exhaustive()
    }
}

impl TerminalSender {
    /// 发送一批输出并唤醒订阅流；接收端关闭时返回 `false`（读线程据此退出）。
    #[must_use]
    pub fn send(&self, event: TerminalEvent) -> bool {
        if self.tx.send(event).is_err() {
            return false;
        }
        self.wake.wake();
        true
    }

    /// 标记会话结束并唤醒订阅流（读线程退出前调用）。
    pub fn close(&self) {
        match self.wake.state.lock() {
            Ok(mut guard) => guard.closed = true,
            Err(poisoned) => poisoned.into_inner().closed = true,
        }
        self.wake.wake();
    }
}

struct TerminalChannelState {
    rx: std::sync::mpsc::Receiver<TerminalEvent>,
    waker: Option<Waker>,
    closed: bool,
}

/// 终端输出通道（ADR-115）：前端侧读取，读线程经 [`TerminalSender`] 写入。
#[derive(Clone)]
pub struct TerminalChannel {
    id: u64,
    state: Arc<Mutex<TerminalChannelState>>,
}

impl std::fmt::Debug for TerminalChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalChannel")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl TerminalChannel {
    /// 创建一对通道；`id` 只用于订阅身份，单调递增。
    #[must_use]
    pub fn pair() -> (Self, TerminalSender) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::sync_channel(TERMINAL_CHANNEL_CAP);
        let state = Arc::new(Mutex::new(TerminalChannelState {
            rx,
            waker: None,
            closed: false,
        }));
        let wake = Arc::new(TerminalWake {
            state: Arc::clone(&state),
        });
        (Self { id, state }, TerminalSender { tx, wake })
    }

    /// 非阻塞取一条事件（TUI 轮询与宿主自检用）。
    #[must_use]
    pub fn try_next(&self) -> Option<TerminalEvent> {
        match self.state.lock() {
            Ok(guard) => guard.rx.try_recv().ok(),
            Err(poisoned) => poisoned.into_inner().rx.try_recv().ok(),
        }
    }

    /// 异步订阅轮询（GUI 的 iced 订阅流用）：空且未关闭时登记 waker 并返回 `Pending`。
    pub fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<TerminalEvent>> {
        use std::sync::mpsc::TryRecvError;
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        match state.rx.try_recv() {
            Ok(event) => Poll::Ready(Some(event)),
            Err(TryRecvError::Empty) => {
                if state.closed {
                    return Poll::Ready(None);
                }
                state.waker = Some(cx.waker().clone());
                // 设置 waker 前可能刚写入：再试一次，避免丢失唤醒。
                match state.rx.try_recv() {
                    Ok(event) => {
                        state.waker = None;
                        Poll::Ready(Some(event))
                    }
                    Err(TryRecvError::Empty) => Poll::Pending,
                    Err(TryRecvError::Disconnected) => Poll::Ready(None),
                }
            }
            Err(TryRecvError::Disconnected) => Poll::Ready(None),
        }
    }
}

impl std::hash::Hash for TerminalChannel {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// 终端会话（ADR-115）：行输入、存活探测与关闭；实现由装配根注入。
pub trait TerminalSession {
    /// 写入一行（实现方追加平台行结束符）。
    ///
    /// # Errors
    ///
    /// 子进程已退出或写入失败时返回错误（显式失败，不静默丢弃输入）。
    fn write_line(&mut self, line: &str) -> Result<(), WhError>;
    /// 子进程是否仍在运行（只读探测）。
    fn is_running(&mut self) -> bool;
    /// 关闭会话并回收子进程（幂等）。
    fn close(&mut self);
}

/// 终端宿主（ADR-115）：由装配根实现进程与读线程；前端不触进程。
pub trait TerminalHost {
    /// 启动一个 shell 会话；输出经 `output` 交付。
    ///
    /// # Errors
    ///
    /// shell 不可用或管道创建失败时返回可操作错误。
    fn open(&self, output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError>;
}
