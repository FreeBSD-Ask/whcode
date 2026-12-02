-- v20（T442／FR-813）：会话未读读取游标。
-- 语义：last_read_seq 是用户最近一次标记已读时的事件 seq；未读 = 会话内 seq 大于该游标的
-- 事件数。可空列由读取层兜底为 0（旧库全部视为未读基线 0，不伪造已读）。
ALTER TABLE sessions ADD COLUMN last_read_seq BIGINT;
UPDATE sessions SET last_read_seq = 0 WHERE last_read_seq IS NULL;