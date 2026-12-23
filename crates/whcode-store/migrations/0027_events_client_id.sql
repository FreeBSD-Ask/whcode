-- v27（z.A.001／FR-810）：事件行的客户端安装身份。
--
-- 启动该工作的输入在命令信封上携带 clientId 时，TurnStarted 事件写入该列；
-- 未携带时为 NULL（不写空串、不由服务端代填）。投影据此派生 activeInputClientId。
-- 纯增量可空列：历史事件保持 NULL，读取为“正确的缺席”。
ALTER TABLE events ADD COLUMN client_id TEXT;
