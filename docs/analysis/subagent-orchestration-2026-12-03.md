# 并发设计档案：后台子代理编排（T448／ADR-111）

- **日期**：2026-12-03
- **范围**：`whcode-app::subagents` 状态机与调度上限；不含真实子 turn 线程接线
- **结论**：首批以状态机冻结语义；并行只允许无共享写者的批次，写库仍由父 turn 在
  join 点串行落表

## 1. 不变量

1. 任务阶段单调：`queued → running → 终态`，终态不可回退；
2. 每会话在途（queued＋running）≤ 2，累计任务 ≤ 16，深度 ≤ 1；
3. 看门狗只把 `running` 置 `timed_out`，不改写已终结结果；
4. `join` 输出按提交顺序，完成顺序不影响顺序；
5. 取消与超时都是结构化结果，不吞错、不重试。

## 2. 线性化点与所有权

- 线性化点：`spawn`／`mark_running`／`complete`／`tick` 对记录的独占可变借用；单线程
  状态机内即为程序顺序，未来接线时以 `Mutex<Orchestrator>` 或 actor 消息串行化。
- 数据所有权：任务记录归编排器；结果摘要归父 turn；取消标记为 `AtomicBool`，
  仅允许 `false → true`。
- 内存序：取消标记使用 `SeqCst`（保守，规模小）；不使用 `unsafe`，不共享裸指针。

## 3. 进展保证

- 无锁自由（lock-free）承诺：状态机本身不阻塞；接线后任务推进依赖执行器线程，父 turn
  在 join 点等待，超时由看门狗兜底，不会无限等待。
- 看门狗默认 120 000 ms；到期即终结，父 turn 继续。

## 4. 失败模式

| 失败 | 行为 |
|---|---|
| 满载（在途 2 或累计 16） | `backpressure`，不丢弃已有任务 |
| 重复任务 ID | `invalid_state`，不覆盖既有记录 |
| 深度 > 1 | `invalid_state` |
| 看门狗到期 | `timed_out` ＋取消标记 |
| 子任务失败 | `failed { code, message }`，父 turn 继续 |

## 5. 验证计划

- 单元测试：上限、重复 ID、深度、超时、取消、join 顺序、终态不可回退、提示词长度上限；
- 接线批次：同夹具前后测量 p50／p95／p99、RSS、线程、句柄（落 `artifacts/`）；
- 回退：状态机模块可独立移除，父 turn 回落到 ADR-052 v1 同步路径。

## 6. 一手文献

1. Rust 标准库 `std::thread::scope` 与 `std::sync::atomic` 文档（作用域线程、内存序）；
2. Carpenter 等，结构化并发（父作用域收敛取消与错误）；
3. Herlihy & Shavit，《The Art of Multiprocessor Programming》（线性化点与进展保证）。

## 7. 失效条件

- 真实任务 p95 > 90 s 或超时率 > 10%：复审看门狗默认值；
- store 改为多写者（须新 ADR）：join 点落表条款失效，需重新设计事件序；
- 任务书并发上限变化：同步修订 2／16／深度。