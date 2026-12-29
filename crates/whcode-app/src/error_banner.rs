//! 会话错误横幅的 pane-local 关闭语义（z.M.079／FR-812）。
//!
//! 上游依据：`docs/chat/error-banner-restore-dismissal.md`（ZCode `82a618d4`）。
//! 关闭状态是 pane-local UI 状态，不属于投影，也不写入工作区数据库：
//! - 指纹由 session、error code、时间与 message 组合；
//! - 当前 pane 只保留最近 [`MAX_DISMISSED_ERRORS`] 个 dismissed 指纹，防止同一错误
//!   在本次视图中反复出现；
//! - 切换／重建 pane 后允许再次展示仍然存在的权威错误；关闭横幅不清除错误状态；
//! - 新 error 指纹到达时正常展示。
//!
//! 本模块只提供三端共享的纯模型（指纹、有界 dismissed 列表与消息有界脱敏），
//! 不触库、不联网、不依赖前端。

use std::collections::VecDeque;

use crate::feedback::redact_text;

/// 当前 pane 保留的 dismissed 指纹上限（上游“最近约 20 个”）。
pub const MAX_DISMISSED_ERRORS: usize = 20;
/// 横幅消息的字符上限（有界；超出截断并加省略号）。
pub const MAX_BANNER_MESSAGE_CHARS: usize = 512;

/// 一条会话错误横幅的权威事实（来自 turn 失败或操作失败；不含凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerError {
    /// 所属会话 ID。
    pub session_id: String,
    /// 稳定错误码（无错误码时用 `"error"`）。
    pub code: String,
    /// 发生时间（Unix 微秒）。
    pub ts_us: i64,
    /// 已脱敏、有界的展示消息。
    pub message: String,
}

impl BannerError {
    /// 构造横幅错误：消息经 [`redact_text`] 脱敏并按字符截断到
    /// [`MAX_BANNER_MESSAGE_CHARS`]；会话与错误码按字符截断到 128。
    #[must_use]
    pub fn new(
        session_id: impl Into<String>,
        code: impl Into<String>,
        ts_us: i64,
        message: impl AsRef<str>,
    ) -> Self {
        Self {
            session_id: bound_chars(&session_id.into(), 128),
            code: bound_chars(&code.into(), 128),
            ts_us,
            message: bound_chars(&redact_text(message.as_ref()), MAX_BANNER_MESSAGE_CHARS),
        }
    }

    /// 稳定指纹：session、error code、时间与 message 的组合（上游四元组）。
    ///
    /// 使用不可打印分隔符避免字段内容中的分隔符造成碰撞；同一错误重渲染得到同一指纹，
    /// 新错误（任一字段变化）得到新指纹。
    #[must_use]
    pub fn fingerprint(&self) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.session_id, self.code, self.ts_us, self.message
        )
    }
}

/// 当前 pane 的 dismissed 指纹列表（有界 FIFO；最多保留最近
/// [`MAX_DISMISSED_ERRORS`] 条）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DismissedBanners {
    keys: VecDeque<String>,
}

impl DismissedBanners {
    /// 空列表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 该错误是否已被当前 pane 关闭。
    #[must_use]
    pub fn is_dismissed(&self, error: &BannerError) -> bool {
        let key = error.fingerprint();
        self.keys.iter().any(|item| item == &key)
    }

    /// 记录一次关闭：重复指纹不重复追加；超出上限时丢弃最旧指纹。
    pub fn dismiss(&mut self, error: &BannerError) {
        let key = error.fingerprint();
        if self.keys.iter().any(|item| item == &key) {
            return;
        }
        if self.keys.len() >= MAX_DISMISSED_ERRORS {
            self.keys.pop_front();
        }
        self.keys.push_back(key);
    }

    /// 切换／重建 pane 时清空（之后仍存在的权威错误允许再次展示）。
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// 当前保留的指纹数量。
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// 列表是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

fn bound_chars(input: &str, max: usize) -> String {
    let count = input.chars().count();
    if count <= max {
        return input.to_string();
    }
    let mut out: String = input.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_combines_session_code_time_and_message() {
        let base = BannerError::new("S-1", "provider_error", 100, "boom");
        let same = BannerError::new("S-1", "provider_error", 100, "boom");
        assert_eq!(base.fingerprint(), same.fingerprint());
        for changed in [
            BannerError::new("S-2", "provider_error", 100, "boom"),
            BannerError::new("S-1", "io_error", 100, "boom"),
            BannerError::new("S-1", "provider_error", 101, "boom"),
            BannerError::new("S-1", "provider_error", 100, "other"),
        ] {
            assert_ne!(base.fingerprint(), changed.fingerprint());
        }
    }

    #[test]
    fn dismissed_list_is_bounded_and_keeps_newest() {
        let mut dismissed = DismissedBanners::new();
        for index in 0..(MAX_DISMISSED_ERRORS + 5) {
            dismissed.dismiss(&BannerError::new(
                "S-1",
                "provider_error",
                index as i64,
                "boom",
            ));
        }
        assert_eq!(dismissed.len(), MAX_DISMISSED_ERRORS);
        let oldest = BannerError::new("S-1", "provider_error", 0, "boom");
        let newest = BannerError::new(
            "S-1",
            "provider_error",
            (MAX_DISMISSED_ERRORS + 4) as i64,
            "boom",
        );
        assert!(!dismissed.is_dismissed(&oldest), "最旧指纹应被挤出");
        assert!(dismissed.is_dismissed(&newest), "最新指纹应保留");
    }

    #[test]
    fn duplicate_dismiss_is_idempotent_and_clear_resets() {
        let error = BannerError::new("S-1", "provider_error", 1, "boom");
        let mut dismissed = DismissedBanners::new();
        dismissed.dismiss(&error);
        dismissed.dismiss(&error);
        assert_eq!(dismissed.len(), 1);
        assert!(dismissed.is_dismissed(&error));
        dismissed.clear();
        assert!(dismissed.is_empty());
        assert!(!dismissed.is_dismissed(&error));
    }

    #[test]
    fn message_is_redacted_and_bounded() {
        let error = BannerError::new(
            "S-1",
            "provider_error",
            1,
            format!("api_key=sk-abcdefghijklmnop {}", "x".repeat(1000)),
        );
        assert!(!error.message.contains("sk-abcdefghijklmnop"));
        assert!(error.message.chars().count() <= MAX_BANNER_MESSAGE_CHARS);
    }
}
