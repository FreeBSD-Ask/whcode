# 用户消息纯文本与编辑（WHCode 适配，FR-834／T464）

- **状态**：部分实现（2026-12-14）。GUI 纯文本渲染、编辑计划与投影 `can_edit` 已落；
  Web／CUI 编辑入口未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/user-message-plain-text.md`。

## 1. 已落

- 用户历史消息默认**纯文本**渲染（不经 markdown），附复制按钮；assistant／tool 保持
  markdown。用户输入的 `<tag>` 或代码不被解释执行。
- `edit::plan_edit`：校验权限（`session.rewind`）、会话存在、目标在有效对话区且 role=user；
  回退边界取目标之前最近的 `TurnFinished`（首轮为 0），返回草稿正文；扫描有界
  （消息 1000／事件 2000）。
- `edit::can_edit_user_message` 是**唯一**可编辑性裁决：最后一条用户消息且无进行中回合。
  GUI 编辑按钮、投影用户输入行的 `can_edit`（schema v4）都从这里取值，前端不得自写规则。
- 编辑提交：先 `SessionRewind { to_seq }`，成功后退出编辑态并复用普通发送；失败不发送。
  可选“同时重置文件”：先写回被回退轮次前像再回退，文件恢复失败即中止。
- 事件表不改写：回退只是把旧消息移出模型上下文，记录仍在。

## 2. 未取得

- Web／CUI 的编辑入口；
- 编辑并存期间的游标漂移 e2e。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 单一裁决点 | `git grep -n 'can_edit_user_message' crates/whcode-gui/src crates/whcode-app/src` | 出现第二套规则即复审 |
| 用户消息纯文本 | `git grep -n 'CopyText' crates/whcode-gui/src/lib.rs` | 消失即复审 |
| 回退不改写事件 | `git grep -n 'SessionRewind' crates/whcode-app/src/commands.rs` | 消失即复审 |
