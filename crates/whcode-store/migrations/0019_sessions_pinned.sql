-- v19（T442／FR-813）：会话置顶组织态。
-- 可逆元数据；排序由读取层处理（置顶在前），不改变事件与消息事实源。
ALTER TABLE sessions ADD COLUMN pinned BOOLEAN;
UPDATE sessions SET pinned = FALSE WHERE pinned IS NULL;
