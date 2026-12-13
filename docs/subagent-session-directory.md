# 子代理会话目录登记（WHCode，FR-840／T470）

- **状态**：登记（2026-12-14）。WHCode 没有子代理会话目录：子代理运行记录只存在于父运行
  时的内存登记表，不落盘为独立会话。
- **上游依据**：ZCode `82a618d4` 的 `docs/subagent-session-directory.md`。

## 1. WHCode 现状

- `whcode-runtime` 的编排器登记 `SubagentRecord`（状态、`parked`、最近事件），
  `JoinRow` 汇总在途结果；`mark_parked` 只改变展示状态，不改变在途计数；
  `mark_orphans_lost` 在父运行时登记表缺失时把子代理判为终态并释放槽位。
- 子代理的模型覆盖三态（默认／跟随主模型／指定模型）持久化在**用户级配置目录**的
  `subagent-models.json`（ADR-125 同类信任边界），不是会话目录。
- 不存在“每个子代理一个会话文件／目录”的结构，也没有跨重启恢复子代理会话的路径。

## 2. 差异与理由

上游把子代理会话当作可恢复的独立会话；WHCode 的子代理是父 turn 内的并发工作单元，
结果写回父会话事件流。独立目录会制造第二份状态源，并让“子代理是否还活着”出现两个答案。
代价：子代理不能单独恢复或分叉；收益：`parked`／`lost` 判定只有父运行时一个事实源，
不需要轮询或恢复协议。

## 3. 若将来引入的最小约束

- 目录必须由父运行时在创建时给出，不能由子代理自行选择位置；
- 条目有界（数量、单文件字节）、损坏显式、原子写；
- 恢复只能从父会话登记的检查点出发，不引入第二套轮询。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 仍是内存登记 | `git grep -n 'SubagentRecord' crates/whcode-runtime/src` | 出现落盘目录即复审 |
| lost 判定仍单一 | `git grep -n 'mark_orphans_lost' crates/whcode-runtime/src` | 消失即复审 |
| 模型覆盖仍在用户级配置 | `git grep -n 'subagent-models.json' crates/whcode-bin/src` | 移入会话目录即复审 |
