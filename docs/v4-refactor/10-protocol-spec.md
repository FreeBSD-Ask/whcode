# V4 协议规范（WHCode 适配，FR-810／T461）

- **状态**：已落核心协议（2026-12-14）。快照、增量、恢复与错误帧都已实现；多端并发订阅
  对照未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/v4-refactor/10-protocol-spec.md`。
- **关联**：`02-projection.md`（行类型与字段）。

## 1. 帧类型

| 帧 | 形状 | 语义 |
|---|---|---|
| 快照 | `{schema_version, session_id, epoch, seq, rows, truncated, latest_file_changes?, completed_activity_count}` | 全量替换；前端丢弃旧的 base |
| 增量 | `{epoch, from_seq, to_seq, ops:[{op:"upsert", row_id, row} | {op:"removed", row_id}]}` | 按行身份原地 upsert／remove，不重排 |
| 恢复 | `projection.resume`（带 epoch／seq／deltas） | 断线后从游标续订 |
| 错误 | `projection.error` | 显式失败；不静默重试成假成功 |

## 2. 应用结论

增量应用结果与 Rust `ApplyOutcome` 一一对应：

- `applied`：`from_seq` 与当前游标衔接，应用到 `to_seq`；
- `duplicate`：`to_seq` 不高于当前游标，丢弃；
- `gap`：`from_seq` 大于当前游标，保留窗口无法补齐，必须快照重同步；
- `epoch_mismatch`：服务端重启或会话切换，必须快照重同步；
- `schema_mismatch`：版本不认识，前端拒绝并提示刷新；
- `no_base`：尚未收到快照，任何增量都不应用。

## 3. 版本与身份

- `schema_version` 是单调递增整数；字段变化必须递增，前端按版本拒绝未知形态，
  不做“尽力解析”。
- 行身份（`row_id`）与 Rust `ProjectionRow::row_id` 完全一致：同一事实的更新落在同一
  rowId（如工具调用 Started→Finished），行消失发 remove。
- `epoch` 标识一次服务端投影实例；`seq` 是事件游标。两者都在帧里显式出现，不从时间推断。

## 4. 未取得

- 多端并发订阅（两个浏览器／手机同时观看）的帧序对照；
- 投影错误帧的前端完整呈现。

## 5. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 结论集合不扩张 | `git grep -n 'ApplyOutcome' crates/whcode-app/src/projection.rs crates/whcode-web/frontend/projection.js` | 任一端新增结论即复审 |
| 版本拒绝 | `git grep -n 'schema_mismatch' crates/whcode-web/frontend/projection.js` | 消失即复审 |
| 行身份一致 | `git grep -n 'fn row_id' crates/whcode-app/src/projection.rs` | 变化即复审 |
