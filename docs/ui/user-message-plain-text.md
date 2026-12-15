# 用户消息纯文本与编辑（WHCode 适配，FR-834／T464）

- **状态**：实现（2026-12-15）。GUI 纯文本渲染、编辑计划与投影 `can_edit`，以及
  GUI／Web／CUI 的编辑入口均已落；TUI 无对话编辑键位，登记为差异。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/user-message-plain-text.md`。

## 1. 已落

- 用户历史消息默认**纯文本**渲染（不经 markdown），附复制按钮；assistant／tool 保持
  markdown。用户输入的 `<tag>` 或代码不被解释执行。Web 的对话页与投影行同口径：
  历史与 `user_input` 行都以 `textContent` 输出纯文本（不经 markdown 渲染器）。
- `edit::plan_edit`：校验权限（`session.rewind`）、会话存在、目标在有效对话区且 role=user；
  回退边界取目标之前最近的 `TurnFinished`（首轮为 0），返回草稿正文；扫描有界
  （消息 1000／事件 2000）。
- `edit::can_edit_user_message` 是**唯一**可编辑性裁决：最后一条用户消息且无进行中回合。
  GUI 编辑按钮、投影用户输入行的 `can_edit`（schema v4）都从这里取值，前端不得自写规则。
- `edit::chat_edit_plan`（T464 续，2026-12-15）：以 `MSG-<seq>` 为输入，先读投影确认
  `can_edit=true`，再返回回退计划；非最后一条、已回退、非法 ID 与回合进行中一律拒绝。
  Web 路由 `POST /api/chat/edit` 与 CUI `session edit --session --message` 都只消费本函数，
  且都**只给计划、不写状态**。
- 编辑提交（GUI）：先 `SessionRewind { to_seq }`，成功后退出编辑态并复用普通发送；失败不发送。
  可选“同时重置文件”：先写回被回退轮次前像再回退，文件恢复失败即中止。
- 编辑提交（Web）：用户行的 `can_edit=true` 时出现“编辑”按钮；点击调用
  `POST /api/chat/edit` 取回退边界并预填输入框，发送时先 `POST /api/rewind` 再走
  `POST /api/llm/run`；回退失败即不发送。
- 编辑提交（CUI）：`session edit` 输出 `rewind_to_seq` 与草稿，回退用既有
  `session rewind`、发送用 `llm run`，组合语义与 GUI 相同。
- 事件表不改写：回退只是把旧消息移出模型上下文，记录仍在（app 测试断言原始消息表条数
  不变、被编辑消息仍在存储）。

## 2. 未取得与差异

- TUI 无对话编辑键位（六视图不含对话 Composer，登记为差异）；
- 跨端编辑并发的游标漂移 e2e（当前以 app 层边界与消息保留测试覆盖）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 单一裁决点 | `git grep -n 'can_edit_user_message' crates/whcode-gui/src crates/whcode-app/src` | 出现第二套规则即复审 |
| 编辑入口仍消费裁决 | `git grep -n 'chat_edit_plan' crates/whcode-app/src crates/whcode-web/src crates/whcode-bin/src` | 出现绕开裁决的入口即复审 |
| 用户消息纯文本 | `git grep -n 'CopyText' crates/whcode-gui/src/lib.rs` | 消失即复审 |
| 回退不改写事件 | `git grep -n 'SessionRewind' crates/whcode-app/src/commands.rs` | 消失即复审 |
