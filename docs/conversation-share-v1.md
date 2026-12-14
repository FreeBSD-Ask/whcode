# 会话分享 v1（WHCode 适配，FR-822／FR-844／T474）

- **状态**：已实现（2026-12-14；本地脱敏导出范围）。导出、撤销与删除均为两段式确认；
  服务端 TTL 与附件可下载时长不适用（无上传与服务端）。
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
- Web：`POST /api/sessions/share/plan` 预检、`POST /api/sessions/share/export` 携带
  `confirm_token` 才写盘；目标限定工作区内相对路径，绝对路径、`..` 与越界拒绝。

## 3. 撤销

- `plan_revoke`：只接受 `kind = whcode-session-share` 且重算 sha256 与文件内记录一致的
  分享包，返回确认令牌（＝自校验和）；不删除文件。
- `revoke_export_confirmed`：令牌不符、文件被改动或不是分享包即拒绝且不删除。
- CUI：`session share-revoke` 缺省只预检，`--confirm <令牌>` 才删除。
- Web：`POST /api/sessions/share/revoke/plan` 预检、`/revoke` 携带 `confirmation` 才删除；
  路径同导出口径（工作区相对路径，绝对路径与 `..` 拒绝）。
- GUI：导出成功后面板出现“撤销已导出包”，预检显示将删除字节数，确认才删除、取消保留。

## 4. 不适用项

- 服务端 TTL 与附件可下载时长：本地导出没有签名 URL 与服务端托管，无从告知（登记而非伪造）。

## 5. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 令牌绑定材料 | `git grep -n 'confirmation' crates/whcode-app/src/share.rs` | 消失即复审 |
| 不写会话 ID | `git grep -n 'session_id' crates/whcode-app/src/share.rs` | 进入包体即复审 |
| 默认脱敏 | `git grep -n 'TraceLevel::Redacted' crates/whcode-app/src/share.rs` | 变化即复审 |
| 撤销只删分享包 | `git grep -n 'plan_revoke\|revoke_export_confirmed' crates/whcode-app/src/share.rs` | 格式／自校验守卫消失即复审 |
