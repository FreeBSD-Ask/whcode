//! 四态审批桥（z.C.013／FR-745／FR-754）。
//!
//! turn 在后台线程经 [`whcode_app::approval::ApprovalAnswerer`] 请求人工审批；本桥把请求
//! 投递到 TUI 事件循环，并等待用户在卡上按键给出的应答。超预算、关闭或无人作答一律
//! 返回 `None`（`unavailable`，fail-closed 不降级为允许）。
//!
//! 并发纪律：`answer()` 在 turn 线程持有锁后经 `wait_timeout` 等待；等待期间释放锁，
//! 事件循环可安全调用 [`ApprovalBridge::pending`]／[`ApprovalBridge::respond`]。不建线程、
//! 无界队列——同一时刻至多一个待审批请求（闸门同步串行询问）。

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use whcode_app::approval::{ApprovalAnswerer, MAX_APPROVAL_WAIT_MS};
use whcode_domain::WhError;
use whcode_domain::approval::{ApprovalAnswer, ApprovalRequest};

/// 桥内共享状态。
#[derive(Debug, Default)]
struct BridgeInner {
    /// 当前待审批请求（turn 线程置入，事件循环读取渲染）。
    request: Option<ApprovalRequest>,
    /// 用户按键给出的应答（事件循环置入，turn 线程取走）。
    answer: Option<ApprovalAnswer>,
    /// 已关闭（退出）：阻塞中的 turn 立即按无人作答返回。
    closed: bool,
}

/// 四态审批桥（`Send + Sync`；turn 线程与 TUI 事件循环共享）。
#[derive(Debug, Default)]
pub struct ApprovalBridge {
    inner: Mutex<BridgeInner>,
    cond: Condvar,
}

impl ApprovalBridge {
    /// 新建空桥。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前待审批请求（事件循环 tick 读取；克隆后渲染，不跨 tick 持锁）。
    #[must_use]
    pub fn pending(&self) -> Option<ApprovalRequest> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner.request.clone()
    }

    /// 事件循环在用户按键后给出应答；无待审批请求时为无害空操作。
    pub fn respond(&self, answer: ApprovalAnswer) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if inner.request.is_some() {
            inner.answer = Some(answer);
            self.cond.notify_all();
        }
    }

    /// 退出时关闭：阻塞中的 turn 立即按“无人作答”返回，不静默等待到预算耗尽。
    pub fn close(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner.closed = true;
        self.cond.notify_all();
    }
}

impl ApprovalAnswerer for ApprovalBridge {
    fn answer(
        &self,
        request: &ApprovalRequest,
        budget_ms: u64,
    ) -> Result<Option<ApprovalAnswer>, WhError> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if inner.closed {
            return Ok(None);
        }
        inner.request = Some(request.clone());
        inner.answer = None;
        self.cond.notify_all();
        let deadline =
            Instant::now() + Duration::from_millis(budget_ms.clamp(1, MAX_APPROVAL_WAIT_MS));
        loop {
            if inner.closed {
                inner.request = None;
                return Ok(None);
            }
            if let Some(answer) = inner.answer.take() {
                inner.request = None;
                return Ok(Some(answer));
            }
            let now = Instant::now();
            if now >= deadline {
                inner.request = None;
                return Ok(None);
            }
            let (guard, _) = self
                .cond
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            inner = guard;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ApprovalRequest {
        ApprovalRequest::new(
            "AP-1".to_string(),
            "exec-1".to_string(),
            "write_file".to_string(),
            "tui-local".to_string(),
            whcode_domain::approval::ApprovalRule::Ask,
            Some("规则 ask".to_string()),
            1_000,
        )
        .expect("请求")
    }

    /// 事件循环 respond 后，阻塞的 answer 取回对应应答。
    #[test]
    fn respond_wakes_blocked_answer() {
        let bridge = std::sync::Arc::new(ApprovalBridge::new());
        let waiter = {
            let bridge = std::sync::Arc::clone(&bridge);
            let req = request();
            std::thread::spawn(move || bridge.answer(&req, 5_000).expect("应答"))
        };
        // 等 turn 线程把请求放进桥（有界自旋，避免 flaky）。
        let deadline = Instant::now() + Duration::from_secs(2);
        while bridge.pending().is_none() {
            assert!(Instant::now() < deadline, "请求未在预算内进入桥");
            std::thread::sleep(Duration::from_millis(5));
        }
        bridge.respond(ApprovalAnswer::ApproveRemember);
        assert_eq!(
            waiter.join().expect("线程"),
            Some(ApprovalAnswer::ApproveRemember)
        );
        assert!(bridge.pending().is_none(), "应答后请求必须清空");
    }

    /// 超预算无人作答 → None（unavailable，不隐式批准）。
    #[test]
    fn budget_exhaustion_returns_none() {
        let bridge = ApprovalBridge::new();
        assert_eq!(bridge.answer(&request(), 20).expect("应答"), None);
        assert!(bridge.pending().is_none());
    }

    /// 关闭后立即按无人作答返回。
    #[test]
    fn close_returns_none() {
        let bridge = ApprovalBridge::new();
        bridge.close();
        assert_eq!(bridge.answer(&request(), 5_000).expect("应答"), None);
    }
}
