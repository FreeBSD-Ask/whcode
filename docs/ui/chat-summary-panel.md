# 会话摘要四类胶囊（WHCode 适配，FR-832／T462）

- **状态**：部分实现（2026-12-14）。GUI 已有 Goal→Todo→Changes→Activity 有序胶囊与详情；
  手机远控同源对照不排期（T477 登记）。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/chat-summary-panel.md`。

## 1. 已落

- 摘要行固定顺序 Goal → Todo → Changes → Activity，空类别不占位。
- Changes 胶囊打开既有 Changes 浮层（只读最近修改轮次与已保存 Diff）；Git 入口独立（顶部
  目录 Git 浮层），不把 Git 暂存区混入 Changes。
- Activity 胶囊按当前批次统计工具卡：运行中显示运行数，否则显示已结束数；成功与失败分别
  计数，**停止不进入胶囊数字**，只在展开详情中列出（≤8 行＋“另有 N 项”）。
- Todo 胶囊：`FrontendCommand::Todos` 取快照，文案“待办 {done}/{total}”，空清单不占位；
  详情三态文案走目录，未知状态原样显示。
- 提交新 turn 即清空工具卡（批次边界），历史活动不混入当前批次计数。
- 全部文案在十六套内建目录中同键。

## 2. 差异与未取得

- 手机远控端的同源 snapshot／delta 对照：手机端登记不排期（T477）。
- Goals 胶囊目前只显示计数与状态，不提供新增操作（目标命令在对话输入 `/goal`）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 胶囊顺序固定 | `git grep -n 'summary_capsule_labels_keep_order_and_skip_empty' crates/whcode-gui/src` | 测试消失即复审 |
| 停止不进数字 | `git grep -n 'activity_summary_counts_states_and_hides_stopped' crates/whcode-gui/src` | 测试消失即复审 |
| 批次边界 | `git grep -n 'turn_submit_clears_tool_cards_batch_boundary' crates/whcode-gui/src` | 测试消失即复审 |
