//! `RemoteProjectConnection` 的恢复状态机实现（从 `remote.rs` 拆出，SA-002 第四批）。

use super::*;

impl RemoteProjectConnection {
    /// 初始为未知态（尚未握手）；`max_attempts` 钳在 1..=[`MAX_ATTEMPTS_CAP`]。
    #[must_use]
    pub fn new(max_attempts: u32) -> Self {
        Self {
            state: RemoteProjectState::Unknown,
            attempts: 0,
            max_attempts: max_attempts.clamp(1, MAX_ATTEMPTS_CAP),
            last_error: None,
            cursor: None,
            visible_anchor: None,
        }
    }

    /// 默认上限（[`MAX_RECONNECT_ATTEMPTS`]）。
    #[must_use]
    pub fn with_defaults() -> Self {
        Self::new(MAX_RECONNECT_ATTEMPTS)
    }

    /// 当前状态。
    #[must_use]
    pub fn state(&self) -> RemoteProjectState {
        self.state
    }

    /// 已失败的自动恢复次数（成功后清零）。
    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// 自动恢复上限。
    #[must_use]
    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    /// 最近一次失败原因（有界、已去控制字符）。
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// 最后可见事件游标（重连后从这里补齐）。
    #[must_use]
    pub fn cursor(&self) -> Option<u64> {
        self.cursor
    }

    /// 最后可见位置（会话／行身份；重连后保持）。
    #[must_use]
    pub fn visible_anchor(&self) -> Option<&str> {
        self.visible_anchor.as_deref()
    }

    /// 握手或重连成功：回到已连接，计数与错误清零；游标与位置保留。
    pub fn on_connected(&mut self) {
        self.state = RemoteProjectState::Connected;
        self.attempts = 0;
        self.last_error = None;
    }

    /// 连接中断：进入重连中，保留游标与位置，记录有界原因。
    pub fn on_disconnected(&mut self, reason: &str) {
        self.state = RemoteProjectState::Reconnecting;
        self.last_error = Some(bounded_reason(reason));
    }

    /// 一次恢复尝试失败：计数加一；达到上限转失败，否则继续重连。
    pub fn on_attempt_failed(&mut self, reason: &str) -> RemoteProjectState {
        self.attempts = self.attempts.saturating_add(1);
        self.last_error = Some(bounded_reason(reason));
        self.state = if self.attempts >= self.max_attempts {
            RemoteProjectState::Failed
        } else {
            RemoteProjectState::Reconnecting
        };
        self.state
    }

    /// 收到一条事件：推进游标并更新最后可见位置。
    pub fn on_event(&mut self, seq: u64, anchor: &str) {
        self.cursor = Some(self.cursor.map_or(seq, |current| current.max(seq)));
        if !anchor.is_empty() {
            self.visible_anchor = Some(anchor.to_string());
        }
    }

    /// 证据不足：显式未知（不保留“上次看起来正常”的推测）。
    pub fn on_unknown(&mut self) {
        self.state = RemoteProjectState::Unknown;
    }

    /// 用户手动重试：失败／未知／已断开可重试，计数清零后进入重连中。
    ///
    /// 已连接或重连中重复点击返回 `false`（不打断在途恢复）。
    pub fn retry(&mut self) -> bool {
        match self.state {
            RemoteProjectState::Failed
            | RemoteProjectState::Unknown
            | RemoteProjectState::Disconnected => {
                self.state = RemoteProjectState::Reconnecting;
                self.attempts = 0;
                true
            }
            RemoteProjectState::Connected | RemoteProjectState::Reconnecting => false,
        }
    }

    /// 失败摘要：只在失败态给出实际次数与原因（不写“无限重试”）。
    #[must_use]
    pub fn failure_summary(&self) -> Option<String> {
        if self.state != RemoteProjectState::Failed {
            return None;
        }
        let reason = self.last_error.as_deref().unwrap_or("unknown");
        Some(format!(
            "自动恢复已在第 {}/{} 次尝试后停止：{reason}",
            self.attempts, self.max_attempts
        ))
    }
}
