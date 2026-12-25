# V4 投影（WHCode 适配，FR-831／T461）

- **状态**：大部分已落（2026-12-14，2026-12-26 更新）。投影行、快照／增量协议、轮次文件摘要、
  批次活动计数、`can_edit`、`activeInputClientId` 与用户输入行的 `replacementKind` 已实现；
  仅剩真实多端并发订阅的投影对照未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/v4-refactor/02-projection.md`、`10-protocol-spec.md`。

## 1. 已落

- 行类型：turn 头、用户输入、assistant 正文、工具调用（开始／结束合并）、交付物、目标、
  时间线标记；未覆盖的 reasoning 增量、hook 调用、子代理专用行不伪造。
- 快照：`schema_version`（当前 **v7**）、`session_id`、`epoch`、`seq`、`rows`、`truncated`、
  `latest_file_changes`（可缺席，≤32 条）、`completed_activity_count`。
- 增量：按 `row_id` upsert／remove；重复、缺口、epoch 不符、schema 不符分别有明确结论，
  早于窗口只能快照重同步。
- `latest_file_changes`：只认成功完成的 `write_file`／`edit_file`，按轮次开始序取最近，
  迟到完成的旧轮不抢占，规范路径去重。
- `completed_activity_count`：按 turn 归并，只计成功完成的工具调用；空轮保留最近一个有活动
  的轮次；失败／超时／停止／拒绝不计；不受预览条数限制。
- 用户输入行 `can_edit`：最后由 `edit::can_edit_user_message` 统一标记（最后一条用户输入且
  无进行中回合）。
- 用户输入行 `replacement_kind`（v7，z.A.001）：编辑重发在 `TurnStarted` 载荷携带替换意图，
  投影挂到该轮第一条用户输入；普通发送缺席，非法值按 0 信任丢弃（不伪造编辑来源）。
- 浏览器侧 reducer（`projection.js`）只透传快照字段、按 rowId 应用增量，不自行推导。

## 2. 未取得

- 真实多端并发订阅的投影对照。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| schema 常量两端同步 | `git grep -n 'PROJECTION_SCHEMA_VERSION' crates/whcode-app/src/projection.rs crates/whcode-web/frontend/projection.js` | 两端不一致即复审 |
| 迟到旧轮不抢占 | `git grep -n 'latest_file_changes' crates/whcode-app/src/projection.rs` | 测试消失即复审 |
| 可编辑性单一裁决 | `git grep -n 'can_edit_user_message' crates/whcode-app/src/projection.rs` | 出现第二套规则即复审 |
