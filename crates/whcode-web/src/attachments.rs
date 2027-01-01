//! # Web 附件暂存（T463／FR-833／ADR-128）
//!
//! Web 请求体上限（[`crate::security::MAX_MESSAGE_BYTES`]，1 MiB）小于附件单件上限
//! （5 MiB）。因此图片不随 `/api/llm/run` 内联发送，而是先经 `POST /api/attachments`
//! 上传，校验后存入**进程内有界暂存**，`/api/llm/run` 以附件 ID 引用。
//!
//! 边界（已在 ADR-128 §2.5 登记）：暂存不落盘、不跨进程；`serve` 重启后未消费的附件
//! 丢失（用户重传）。总量上限 40 MiB／进程、64 件，按 FIFO 回收最旧项；每会话累计
//! 不超 20 MiB（与一次请求的图片总量上限同值）。单写者：Web 请求处理线程独占。

use std::collections::VecDeque;

use whcode_app::attachments::AttachmentSpec;
use whcode_app::media::{
    AttachmentError, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_TOTAL_ATTACHMENT_BYTES,
};
use whcode_domain::{ErrorCode, WhError};

/// 进程内暂存总量上限（两倍单请求上限：容纳两个会话的完整附件集）。
pub const STASH_TOTAL_BYTES: usize = 2 * MAX_TOTAL_ATTACHMENT_BYTES;

/// 进程内暂存条目上限（有界；FIFO 回收）。
pub const STASH_MAX_ENTRIES: usize = 64;

/// 附件展示名长度上限（字符）。
pub const MAX_ATTACHMENT_NAME_CHARS: usize = 128;

struct StashEntry {
    id: String,
    session: String,
    name: String,
    bytes: Vec<u8>,
}

/// 进程内附件暂存（单写者；无内部锁，不建后台线程）。
#[derive(Default)]
pub struct AttachmentStash {
    entries: VecDeque<StashEntry>,
    total_bytes: usize,
    next_id: u64,
}

impl std::fmt::Debug for AttachmentStash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentStash")
            .field("entries", &self.entries.len())
            .field("total_bytes", &self.total_bytes)
            .field("next_id", &self.next_id)
            .finish_non_exhaustive()
    }
}

impl AttachmentStash {
    /// 空暂存。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 存入一件附件，返回附件 ID（`att-<序号>`）。
    ///
    /// # Errors
    ///
    /// 会话为空、名为空／超长／含控制字符、字节为空、单件超 5 MiB 或会话累计超
    /// 20 MiB 时返回结构化错误（不截断、不静默接受）。
    pub fn insert(&mut self, session: &str, name: &str, bytes: Vec<u8>) -> Result<String, WhError> {
        let session = session.trim();
        if session.is_empty() {
            return Err(WhError::invalid_state("附件上传需要非空 session"));
        }
        let name = validate_name(name)?;
        if bytes.is_empty() {
            return Err(AttachmentError::Empty { index: 0 }.into_error());
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(AttachmentError::TooLarge {
                index: 0,
                bytes: bytes.len(),
            }
            .into_error());
        }
        let session_bytes = self.session_bytes(session).saturating_add(bytes.len());
        if session_bytes > MAX_TOTAL_ATTACHMENT_BYTES {
            return Err(AttachmentError::TotalTooLarge {
                bytes: session_bytes,
            }
            .into_error());
        }
        // 全局容量：FIFO 回收最旧项，直到新件可容纳。
        while !self.entries.is_empty()
            && (self.entries.len() >= STASH_MAX_ENTRIES
                || self.total_bytes.saturating_add(bytes.len()) > STASH_TOTAL_BYTES)
        {
            if let Some(evicted) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.bytes.len());
            }
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = format!("att-{}", self.next_id);
        self.total_bytes = self.total_bytes.saturating_add(bytes.len());
        self.entries.push_back(StashEntry {
            id: id.clone(),
            session: session.to_string(),
            name,
            bytes,
        });
        Ok(id)
    }

    /// 把附件 ID 解析为请求素材（只读；turn 成功后调用 [`Self::remove`] 消费）。
    ///
    /// # Errors
    ///
    /// 数量超 10、ID 不存在、已过期或属于其他会话时返回结构化错误（统一文案，
    /// 不泄漏其他会话是否存在）。
    pub fn resolve(&self, session: &str, ids: &[String]) -> Result<Vec<AttachmentSpec>, WhError> {
        if ids.len() > MAX_ATTACHMENTS {
            return Err(AttachmentError::TooMany { count: ids.len() }.into_error());
        }
        let mut specs = Vec::with_capacity(ids.len());
        for id in ids {
            let entry = self
                .entries
                .iter()
                .find(|entry| entry.id == *id && entry.session == session)
                .ok_or_else(|| {
                    WhError::new(ErrorCode::NotFound, "附件不存在或已过期（请重新上传）")
                })?;
            specs.push(AttachmentSpec::Inline {
                name: entry.name.clone(),
                bytes: entry.bytes.clone(),
            });
        }
        Ok(specs)
    }

    /// 移除已消费的附件（turn 成功后调用；重复移除是幂等的空操作）。
    pub fn remove(&mut self, session: &str, ids: &[String]) {
        self.entries
            .retain(|entry| !(entry.session == session && ids.contains(&entry.id)));
        self.total_bytes = self.entries.iter().map(|entry| entry.bytes.len()).sum();
    }

    /// 当前条目数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 当前总字节数。
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    fn session_bytes(&self, session: &str) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.session == session)
            .map(|entry| entry.bytes.len())
            .sum()
    }
}

fn validate_name(name: &str) -> Result<String, WhError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(WhError::parse_error("附件名不能为空"));
    }
    if trimmed.chars().count() > MAX_ATTACHMENT_NAME_CHARS {
        return Err(WhError::parse_error(format!(
            "附件名超过 {MAX_ATTACHMENT_NAME_CHARS} 字符"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(WhError::parse_error("附件名含控制字符"));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_resolve_remove_roundtrip() {
        let mut stash = AttachmentStash::new();
        let id = stash.insert("S-1", "a.png", vec![1, 2, 3]).expect("存入");
        assert_eq!(stash.len(), 1);
        assert_eq!(stash.total_bytes(), 3);
        let specs = stash
            .resolve("S-1", std::slice::from_ref(&id))
            .expect("解析");
        assert_eq!(specs.len(), 1);
        let AttachmentSpec::Inline { name, bytes } = &specs[0] else {
            panic!("暂存来源必须是内联字节");
        };
        assert_eq!(name, "a.png");
        assert_eq!(bytes, &vec![1, 2, 3]);
        stash.remove("S-1", std::slice::from_ref(&id));
        assert!(stash.is_empty());
        assert_eq!(stash.total_bytes(), 0);
        assert!(stash.resolve("S-1", &[id]).is_err(), "移除后不可解析");
    }

    #[test]
    fn resolve_rejects_other_session_and_unknown_ids() {
        let mut stash = AttachmentStash::new();
        let id = stash.insert("S-1", "a.png", vec![1]).expect("存入");
        let err = stash.resolve("S-2", &[id]).expect_err("跨会话必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = stash
            .resolve("S-1", &["att-999".to_string()])
            .expect_err("未知 ID 必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn resolve_rejects_more_than_ten_ids() {
        let stash = AttachmentStash::new();
        let ids: Vec<String> = (0..=MAX_ATTACHMENTS).map(|i| format!("att-{i}")).collect();
        let err = stash.resolve("S-1", &ids).expect_err("数量超限必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);
    }

    #[test]
    fn insert_rejects_empty_oversized_and_bad_names() {
        let mut stash = AttachmentStash::new();
        assert_eq!(
            stash
                .insert("S-1", "a.png", Vec::new())
                .expect_err("空")
                .code,
            ErrorCode::ParseError
        );
        assert_eq!(
            stash.insert("S-1", "  ", vec![1]).expect_err("空名").code,
            ErrorCode::ParseError
        );
        assert_eq!(
            stash
                .insert("S-1", "a\u{7}.png", vec![1])
                .expect_err("控制字符")
                .code,
            ErrorCode::ParseError
        );
        let long = "x".repeat(MAX_ATTACHMENT_NAME_CHARS + 1);
        assert_eq!(
            stash.insert("S-1", &long, vec![1]).expect_err("超长").code,
            ErrorCode::ParseError
        );
        let mut big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        big[0] = 1;
        assert_eq!(
            stash.insert("S-1", "big.png", big).expect_err("超限").code,
            ErrorCode::ParseError
        );
    }

    #[test]
    fn session_total_is_bounded() {
        let mut stash = AttachmentStash::new();
        let chunk = vec![0u8; MAX_ATTACHMENT_BYTES];
        for i in 0..4 {
            stash
                .insert("S-1", &format!("{i}.png"), chunk.clone())
                .expect("20 MiB 内可存入");
        }
        let err = stash
            .insert("S-1", "5.png", chunk)
            .expect_err("会话总量超限必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);
    }

    #[test]
    fn global_capacity_evicts_oldest() {
        let mut stash = AttachmentStash::new();
        let mut first = String::new();
        for i in 0..STASH_MAX_ENTRIES {
            let id = stash
                .insert("S-1", &format!("{i}.png"), vec![1])
                .expect("容量内");
            if i == 0 {
                first = id;
            }
        }
        {
            let _value = stash.insert("S-1", "last.png", vec![1]).expect("可容纳");
        }
        assert_eq!(stash.len(), STASH_MAX_ENTRIES);
        let err = stash
            .resolve("S-1", &[first])
            .expect_err("最旧条目必须被回收");
        assert_eq!(err.code, ErrorCode::NotFound, "{err}");
    }
}
