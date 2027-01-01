//! 活跃 turn 标记与落表器（006 SA-002 从 `turn.rs` 按面拆出）。

use std::path::Path;

use whcode_domain::{ErrorCode, WhError};
use whcode_llm::provider::{LlmMessage, Role};
use whcode_store::{TurnEventDraft, TurnMessageDraft, append_turn};

use super::TURN_LIVE_SUFFIX;

/// 活跃 turn 标记（RAII）：`turn-<session>.live` 存在即拒绝第二个 turn（FR-723）。
pub(crate) struct TurnMarker {
    dir: std::path::PathBuf,
    session: String,
}

impl TurnMarker {
    pub(crate) fn begin(dir: &Path, session: &str) -> Result<Self, WhError> {
        std::fs::create_dir_all(dir).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("turn 标记目录不可用（{}）：{err}", dir.display()),
            )
        })?;
        let live = dir.join(format!("turn-{session}{TURN_LIVE_SUFFIX}"));
        if live.exists() {
            return Err(WhError::invalid_state(format!(
                "会话 {session} 已有活跃 turn：单会话同进程至多一个活跃 turn（FR-723）；\
                 残留标记请先 llm cancel 或清理 {}",
                live.display()
            )));
        }
        std::fs::write(&live, b"turn").map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("写入活跃 turn 标记失败（{}）：{err}", live.display()),
            )
        })?;
        Ok(Self {
            dir: dir.to_path_buf(),
            session: session.to_string(),
        })
    }
}

impl Drop for TurnMarker {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_file(
            self.dir
                .join(format!("turn-{}{TURN_LIVE_SUFFIX}", self.session)),
        );
    }
}

/// turn 落表器：把待写事件与尚未落表的消息后缀在单事务内追加（增量、不重放）。
pub(crate) struct TurnPersister {
    pub(crate) session: String,
    /// messages 中已落表的前缀长度。
    pub(crate) persisted: usize,
}

impl TurnPersister {
    pub(crate) fn flush(
        &mut self,
        conn: &mut duckdb::Connection,
        pending_events: &mut Vec<TurnEventDraft>,
        messages: &[LlmMessage],
    ) -> Result<(), WhError> {
        // 系统消息是**每轮派生**的上下文（技能描述／MCP 告示／计划引导），不是对话历史：
        // 不落 `messages`（FR-722 只接受 user／assistant／tool），下轮重新派生。
        let message_drafts: Vec<TurnMessageDraft> = messages[self.persisted..]
            .iter()
            .filter(|m| m.role != Role::System)
            .map(|m| TurnMessageDraft {
                role: match m.role {
                    Role::Tool => "tool",
                    Role::Assistant => "assistant",
                    Role::User => "user",
                    Role::System => "system",
                },
                content: m.content.clone(),
                // 落表即估算 token（4 字符/token，FR-207 口径）：预算检查据此可见
                // turn 自身的输出增长（R2 引入、重构中丢失，本批恢复并回归固化）。
                token_count: Some((m.content.chars().count() as i64 / 4).max(1)),
                parent_id: None,
                // T389／ADR-088：工具链路落表——tool 消息携带关联 ID，assistant
                // 携带模型声明的调用数组（JSON 文本，落 VARIANT 列）。
                tool_call_id: m.tool_call_id.clone(),
                tool_calls_json: (!m.tool_calls.is_empty())
                    .then(|| serde_json::to_string(&m.tool_calls).ok())
                    .flatten(),
            })
            .collect();
        append_turn(conn, &self.session, pending_events, &message_drafts)?;
        self.persisted = messages.len();
        pending_events.clear();
        Ok(())
    }
}
