# 会话分享 v1（WHCode 适配，FR-822／FR-844／T474）

- **状态**：部分实现（2026-12-14）。本机脱敏导出、降级分组、预检令牌与 CUI／GUI 两段式确认已落；
  Web 确认路由与撤销／删除确认未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/conversation-share-v1.md`。

## 1. 格式与边界

- 分享包是本地文件（`kind = whcode-session-share`、`share_schema_version`、规范的
  `schema_version`、`sha256` 外层包装），**不上传**、无落地页、无账号体系。
- 追踪固定 `redacted`：不提供 full 入口；默认排除凭据、会话标识与证书派生值
  （分享包不写会话 ID）。
- 事件／任务有上限，截断显式标记；主体超过字节上限即拒绝。
- 降级摘要分两类：**未上传的文件**与**以简化形式显示**；文件类在前，全局最多 5 条，
  其余计 `omitted`，空组不生成。
- 目标文件已存在即拒绝（不覆盖）；路径与读写错误可操作。

## 2. 两段式确认

- `plan_session`：材料计数、降级摘要与确认令牌（对材料规范 JSON 求 SHA-256，不写包）。
- `export_session_confirmed`：重新收集材料并比对令牌，不符或材料变化即拒绝且不写盘。
- CUI：`session share` 缺省只预检，`--confirm <令牌>` 才写盘。
- GUI：顶栏分享入口 → 材料／降级展示 → 确认导出；取消不生成包。导出路径固定为工作区相对
  路径 `.whcode/share/<session>.json`，装配根拒绝越界与已存在目标。

## 3. 未取得

- Web 分享确认路由；
- 撤销与删除确认：本地导出没有签名 URL 与服务端 TTL，附件可下载时长不适用（登记而非伪造）。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 令牌绑定材料 | `git grep -n 'confirmation' crates/whcode-app/src/share.rs` | 消失即复审 |
| 不写会话 ID | `git grep -n 'session_id' crates/whcode-app/src/share.rs` | 进入包体即复审 |
| 默认脱敏 | `git grep -n 'TraceLevel::Redacted' crates/whcode-app/src/share.rs` | 变化即复审 |
