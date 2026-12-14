# 时间线权威（WHCode 适配，FR-810／T461）

- **状态**：已落核心规则（2026-12-14）。turn 边界、终态与活动计数都由事件裁决；多端对照未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/v4-refactor/16-timeline-authority-plan.md`。
- **关联**：`02-projection.md`、`10-protocol-spec.md`。

## 1. 规则

- **事件是权威**：turn 的开始与结束只由 `TurnStarted`／`TurnFinished` 决定；UI、投影
  行和工具卡都不自行推导 turn 边界。
- **终态映射封闭**：`TurnFinished.termination_reason` 经固定映射得到
  `completed_success`／`completed_interrupted`／`failed`／`unknown`；未知原因不得透传成
  新状态。没有结束事件即 `running`。
- **空轮规则**：`completed_activity_count` 按 turn 归并，只计成功完成的工具调用；空轮
  保留最近一个有活动的轮次，不从 0 重算。
- **迟到消息**：完成之后送达的旧轮消息不得抢占最近轮摘要，也不得复活 turn 状态。
- **停止不是完成**：取消／超时／停止不计入活动成功数，只在详情中列出。

## 2. 未取得

- 多端同时订阅时的时间线一致性对照；
- 后台结果／目标继续等新 origin 的 turn 头来源。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 终态映射封闭 | `git grep -n 'fn turn_state' crates/whcode-app/src/projection.rs` | 出现透传未知原因即复审 |
| 空轮保留 | `git grep -n 'completed_activity_count' crates/whcode-app/src/projection.rs` | 语义变化即复审 |
| 迟到旧轮不抢占 | `git grep -n 'latest_file_changes' crates/whcode-app/src/projection.rs` | 测试消失即复审 |
