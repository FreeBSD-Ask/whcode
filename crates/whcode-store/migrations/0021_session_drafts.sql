-- v21（T442／FR-813）：会话级草稿。
-- 每个会话最多一行；正文有应用层上限（超出显式拒绝，不静默截断）。
-- 草稿属本地暂存，不进入事件与消息事实源；会话删除时一并清理。
CREATE TABLE IF NOT EXISTS session_drafts (
    session_id TEXT PRIMARY KEY,
    body       TEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT current_timestamp
);