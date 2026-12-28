//! turn 投喂队列与每 turn 可选开关（006 SA-002 从 `turn.rs` 按面拆出）。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use whcode_domain::WhError;

/// turn 中途投喂的有界队列（ADR-100）。
///
/// 调用方持有 handle 并在另一线程 `send`；turn 循环每步开始前取一条。
/// 满则拒绝（不阻塞、不丢弃已有）；队列随 handle 最后一次引用释放而消失，不跨 turn 保留。
#[derive(Debug, Clone, Default)]
pub struct SteerHandle {
    queue: Arc<Mutex<VecDeque<String>>>,
}

/// 投喂队列容量（ADR-100）：足以容纳少量纠偏，又不让内存随交互频次增长。
pub const STEER_QUEUE_CAPACITY: usize = 4;

impl SteerHandle {
    /// 新建空队列。
    #[must_use]
    pub fn new() -> Self {
        Self {
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// 追加一条投喂；空文本或队列已满时返回 `invalid_state`（拒绝，不阻塞、不丢弃已有）。
    ///
    /// # Errors
    ///
    /// 文本为空、队列已满或锁中毒（内部一致性破坏）时返回 [`WhError`]。
    pub fn send(&self, text: impl Into<String>) -> Result<(), WhError> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(WhError::invalid_state("投喂内容不能为空"));
        }
        let mut queue = self
            .queue
            .lock()
            .map_err(|_| WhError::internal("steer 队列锁中毒"))?;
        if queue.len() >= STEER_QUEUE_CAPACITY {
            return Err(WhError::invalid_state("投喂队列已满"));
        }
        queue.push_back(text);
        Ok(())
    }

    /// 取走至多一条（每步一次）；锁中毒视为无投喂（降级，不阻断 turn）。
    pub(crate) fn drain_one(&self) -> Option<String> {
        self.queue.lock().ok()?.pop_front()
    }

    /// 当前排队条数（有界，≤ [`STEER_QUEUE_CAPACITY`]）：供前端显示队列深度与
    /// 背压判定。锁中毒按空队列上报（不阻断调用方）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.queue.lock().map(|queue| queue.len()).unwrap_or(0)
    }

    /// 队列是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// TurnRequest 派生 PartialEq/Eq 所需：按队列内容比较（各自 clone 后比，避免双锁死锁）。
impl PartialEq for SteerHandle {
    fn eq(&self, other: &Self) -> bool {
        let a = self.queue.lock().map(|q| q.clone()).unwrap_or_default();
        let b = other.queue.lock().map(|q| q.clone()).unwrap_or_default();
        a == b
    }
}

impl Eq for SteerHandle {}

/// 前端 → 执行器的每 turn 可选开关（TUI／GUI 两个执行器契约共用；
/// 装配根映射为 [`super::TurnRequest`] 的 `steer`／`tool_search` 字段）。
///
/// 收敛为结构体的原因：`ChatExecutor::run_streaming` 与
/// `GuiLlmExecutor::run_with_progress` 参数已多，新增开关不应继续膨胀签名。
#[derive(Debug, Clone, Default)]
pub struct TurnControls {
    /// 运行中投喂队列（ADR-100）；`None`＝本端不投喂。
    pub steer: Option<SteerHandle>,
    /// 工具搜索（z.B.012／FR-810）：延迟工具 schema 按需加载；缺省关。
    pub tool_search: bool,
}
