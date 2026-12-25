-- 004 号段（z.A.001／FR-810）：选区副会话的父会话回链。
--
-- 可空：普通会话没有父会话。不建外键（与 0050 同口径：DuckDB 外键限制与
-- 会话归档／清理的独立生命周期）；父会话归档不级联删除副会话，读取方按存在性
-- 自行裁决（不伪造父链）。
ALTER TABLE sessions ADD COLUMN parent_session_id TEXT;
