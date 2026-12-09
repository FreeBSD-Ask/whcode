//! # 远程项目连接状态机（FR-837／TB-17）
//!
//! 五态固定：`connected`／`disconnected`／`reconnecting`／`failed`／`unknown`。
//! 断连后自动恢复，保留最后可见事件游标与位置；恢复耗尽停在 `failed` 并给出**实际**
//! 尝试次数与原因，不静默丢帧，也不把未知写成正常。
//!
//! 边界：本模块只做状态与计数（纯内存、不建线程、不触网络）；真实 SSH／Server 通道、
//! 项目目录与图标渲染由 Host 接线（未取得，登记在 T467）。

/// 默认自动恢复尝试上限。
pub const MAX_RECONNECT_ATTEMPTS: u32 = 3;

/// 硬上限（配置超过即钳制）。
pub const MAX_ATTEMPTS_CAP: u32 = 10;

/// 单条失败原因的字符上限（展示有界）。
pub const MAX_ERROR_CHARS: usize = 200;

/// 五态（稳定码见 [`RemoteProjectState::as_str`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteProjectState {
    /// 已连接。
    Connected,
    /// 已断开（尚未开始或已停止自动恢复）。
    Disconnected,
    /// 重连中（含自动恢复与首次握手）。
    Reconnecting,
    /// 自动恢复耗尽，停在失败。
    Failed,
    /// 未知（证据不足；显式标注，不推测为正常）。
    Unknown,
}

impl RemoteProjectState {
    /// 稳定码（UI 与 JSON 共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Reconnecting => "reconnecting",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }

    /// 是否在线（只有已连接算在线）。
    #[must_use]
    pub const fn is_online(self) -> bool {
        matches!(self, Self::Connected)
    }
}

/// 一个远程项目的连接状态与恢复计数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteProjectConnection {
    state: RemoteProjectState,
    attempts: u32,
    max_attempts: u32,
    last_error: Option<String>,
    cursor: Option<u64>,
    visible_anchor: Option<String>,
}

fn bounded_reason(reason: &str) -> String {
    let single_line: String = reason
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    single_line.trim().chars().take(MAX_ERROR_CHARS).collect()
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_codes_are_stable_and_only_connected_is_online() {
        let states = [
            (RemoteProjectState::Connected, "connected"),
            (RemoteProjectState::Disconnected, "disconnected"),
            (RemoteProjectState::Reconnecting, "reconnecting"),
            (RemoteProjectState::Failed, "failed"),
            (RemoteProjectState::Unknown, "unknown"),
        ];
        for (state, code) in states {
            assert_eq!(state.as_str(), code);
        }
        assert!(RemoteProjectState::Connected.is_online());
        for state in [
            RemoteProjectState::Disconnected,
            RemoteProjectState::Reconnecting,
            RemoteProjectState::Failed,
            RemoteProjectState::Unknown,
        ] {
            assert!(!state.is_online(), "{} 不算在线", state.as_str());
        }
    }

    #[test]
    fn automatic_recovery_exhausts_with_real_attempt_count() {
        let mut connection = RemoteProjectConnection::new(2);
        assert_eq!(
            connection.state(),
            RemoteProjectState::Unknown,
            "未握手即未知"
        );
        connection.on_event(7, "session:S-1");
        connection.on_connected();
        assert_eq!(connection.state(), RemoteProjectState::Connected);

        connection.on_disconnected("连接被对端关闭");
        assert_eq!(connection.state(), RemoteProjectState::Reconnecting);
        assert_eq!(connection.cursor(), Some(7), "断连保留游标");
        assert_eq!(connection.visible_anchor(), Some("session:S-1"));

        assert_eq!(
            connection.on_attempt_failed("握手超时"),
            RemoteProjectState::Reconnecting
        );
        assert_eq!(
            connection.on_attempt_failed("凭据被拒绝"),
            RemoteProjectState::Failed,
            "达到上限转失败"
        );
        assert_eq!(connection.attempts(), 2);
        let summary = connection.failure_summary().expect("失败摘要");
        assert!(summary.contains("第 2/2 次"), "{summary}");
        assert!(summary.contains("凭据被拒绝"), "{summary}");
    }

    #[test]
    fn success_resets_and_manual_retry_restarts_from_zero() {
        let mut connection = RemoteProjectConnection::new(1);
        connection.on_connected();
        connection.on_disconnected("网络中断");
        connection.on_attempt_failed("超时");
        assert_eq!(connection.state(), RemoteProjectState::Failed);
        assert!(connection.retry(), "失败态可手动重试");
        assert_eq!(connection.state(), RemoteProjectState::Reconnecting);
        assert_eq!(connection.attempts(), 0, "手动重试重新计数");

        connection.on_connected();
        assert_eq!(connection.state(), RemoteProjectState::Connected);
        assert_eq!(connection.attempts(), 0);
        assert_eq!(connection.last_error(), None, "成功清除旧错误");
        assert!(!connection.retry(), "已连接不重试");
    }

    #[test]
    fn reasons_are_bounded_to_one_line() {
        let mut connection = RemoteProjectConnection::new(2);
        connection.on_disconnected(&format!("第一行\n第二行\t{}", "x".repeat(500)));
        let reason = connection.last_error().expect("原因");
        assert!(!reason.contains('\n'), "换行被替换");
        assert!(!reason.contains('\t'), "制表符被替换");
        assert!(reason.chars().count() <= MAX_ERROR_CHARS, "有界");
    }
}
