# Composer 编辑态（WHCode 适配，FR-833／T464）

- **状态**：GUI 已落；Web／CUI 编辑入口未取得（2026-12-14）。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/composer-edit-mode.md`。
- **关联**：`docs/ui/user-message-plain-text.md`、`docs/ui/chat-file-attachments.md`。

## 1. 行为

- 只有**最后一条**用户消息在**无进行中回合**时可编辑；裁决唯一来源是
  `edit::can_edit_user_message`（GUI 按钮与投影 `can_edit` 都取它）。
- 点击编辑：预填原消息草稿，显示编辑状态条，可取消（取消不动对话与文件）。
- 提交：先 `SessionRewind { to_seq }`（回退边界取目标之前最近的 `TurnFinished`，首轮为 0），
  成功后退出编辑态并复用普通发送；回退失败不发送。
- 可选“同时重置文件”（默认关，发送后复位）：勾选时经装配根 `edit_replace` 先写回被回退
  轮次的文件前像，再回退对话；任一文件恢复失败即中止，不产生回退事件。
- 事件表不改写：旧消息只是移出模型上下文，记录仍在。

## 2. 未取得

- Web／CUI 的编辑入口；
- 编辑期间游标漂移的 e2e。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 单一裁决 | `git grep -n 'can_edit_user_message' crates/whcode-gui/src crates/whcode-app/src` | 出现第二套规则即复审 |
| 先回退再重发 | `git grep -n 'SessionRewind' crates/whcode-gui/src/lib.rs` | 顺序变化即复审 |
| 重置文件先写回 | `git grep -n 'edit_replace' crates/whcode-app/src/commands.rs` | 消失即复审 |
