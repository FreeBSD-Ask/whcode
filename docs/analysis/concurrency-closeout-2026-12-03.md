# 并发收口：全局有界执行器与首批并行面（T455／FR-826／ADR-106）

- **日期**：2026-12-03 | **状态**：G4 批次三（全局闸门接线＋同夹具本地测量） | **依据**：
  ADR-106、NFR-211／NFR-216／NFR-217、ADR-015
- **范围**：`whcode-runtime::executor` 的进程级 CPU／I/O 闸门，MCP 握手与工作区文件索引的
  接线，其余并行面的书面串行理由与后续计划。不改变 DuckDB 单写者（ADR-001／018）、事件
  seq 与每会话线程预算。

## 1. 全局执行器

| 项 | 值 | 说明 |
|---|---|---|
| CPU 闸门 | `min(可用并行度, 8)` | `whcode_runtime::cpu_gate()`；惰性初始化，进程内唯一 |
| I/O 闸门 | 4 | `whcode_runtime::io_gate()`；MCP 握手、文件索引共用 |
| 线程生命周期 | 批次内 | `run_bounded` 用 `std::thread::scope`，批次结束 join；无常驻线程 |
| 队列 | 固定长度 | 任务队列长度等于本批任务数；结果表容量等于任务数 |
| 许可 | RAII | `GatePermit` Drop 归还；异常路径同样归还 |

接入点（本批）：

- `whcode-mcp::manager::connect_workspace`：多服务器握手改用 `io_gate()`（原为每调用
  新建 `ConcurrencyGate::new(4)`）；
- `whcode-bin::file_index::WorkspaceFileIndex::files`：顶层目录分片改用 `io_gate()`。

大于 1 的并发由 `run_bounded` 保证结果按输入索引排序；单任务批次在调用线程内执行，不
新建线程。

## 2. 并行面清单与理由

| 面 | 现状 | 并行／上限 | 取消与超时 | 串行理由或后续 |
|---|---|---|---|---|
| MCP 多服务器握手 | 并行 | `io_gate()`（4） | 每服务器 `timeout_ms`；批次本身不可取消（启动步骤） | 已接线；测量待 perf 通道 |
| 工作区文件索引 | 并行 | `io_gate()`（4） | 遍历有 `MAX_ENTRIES`／`MAX_DEPTH` 上界；无中途取消 | 已接线；本批同夹具本地单次测量 |
| turn 独立工具 | 串行 | —— | turn 级取消 | 事件 seq 与单写者要求同一 turn 内顺序确定；并行执行读工具需先设计事件提交序与失败重排，登记后续 |
| LSP 请求 | 串行 | —— | 每请求超时 | 单 stdio 会话共享帧通道；并发请求需请求 ID 路由与乱序结果缓冲，登记后续 |
| 会话内容检索 | 串行 | —— | SQL 有 LIMIT | 单 DuckDB 连接；并行查询会与写者竞争，登记后续 |
| Web 独立请求 | 单事件循环 | `MAX_CLIENTS` 连接上限 | 慢客户端断连；1 MiB 请求体上限 | 非阻塞 accept＋轮转；当前负载为本地回环小请求，串行是和解；压测后再评估工作池 |
| 构建与门禁 | 串行 | —— | 子进程超时 | 每个门禁是独立进程、结果需按固定顺序汇总；并行化收益低于进程启动成本，登记后续 |
| GUI 后台 | 每回合一个执行线程 | 进度通道 64（`try_send` 丢弃） | 回合取消标记；线程随回合结束 | 并非常驻线程，符合 NFR-211；GUI 渲染线程不做阻塞 I/O |

未并行面不写成“已完成”：上表“登记后续”项在并入前须各自补档案与测量。

## 3. 不变量与失败模式

1. **有界**：任一时刻在途任务数 ≤ 对应闸门上限；闸门上限不随任务数或会话数增长。
2. **无无界 spawn**：`run_bounded` 的 worker 数 = `min(门限, 任务数)`，作用域退出即回收。
3. **顺序重排**：结果按输入索引升序；完成顺序不影响输出。
4. **失败隔离**：单任务失败由任务自身返回结构化结果；worker panic 经作用域传播，批次不
   静默成功。
5. **许可归还**：`GatePermit` RAII；`active()` 在批次结束后回到批次前值。
6. **无 unsafe**：全部共享状态用 `Mutex`／`Condvar`；不使用无锁结构。

## 4. 同夹具测量（本地单次，不作验收结论）

- 夹具：临时工作区 48 个顶层目录 × 100 个文件（共 4 800 个文件），同一目录树先后以
  门限 1 与 `io_gate()` 各走 3 轮累加；预热一次后串行在前、并行在后（冷缓存只惩罚串行，
  方向安全）。
- 命令：`cargo test -p whcode-bin file_index -- --nocapture`，用例
  `bounded_shards_do_not_regress_against_serial_on_same_fixture` 打印
  `serial=<ms> bounded=<ms> shards=<n>`。
- **2026-12-03 本地实跑**：`serial=37ms bounded=16ms shards=49`（3 轮累加，约 2.3 倍）；
  结果分片数与索引顺序一致，宽松上界断言通过。
- 判据：结果分片数与索引顺序一致；并行耗时 ≤ 串行 4 倍＋250 ms（只拦灾难性回归）。
- 证据口径：本地单次样本只作复现与排障；p50／p95／p99、RSS、线程、句柄、CPU 由 Windows
  perf 通道（`bench baseline`／measurements job）取得，未取得前不写性能结论。

## 5. 回退方案

- 删除 `io_gate()` 调用，恢复 `ConcurrencyGate::new(4)` 或串行 `for` 循环；执行器无持久
  状态，回退不影响 schema、事件格式与公开 API。
- 若全局闸门在真实负载下形成锁竞争热点（测量显示 p95 回归），按 ADR-106 第 6 条回退该
  面并记录理由。

## 6. 一手文献

1. Herlihy, M. & Shavit, N., *The Art of Multiprocessor Programming*, 2nd ed., Morgan
   Kaufmann, 2020：线性化点、有界队列与阻塞进展。
2. Rust 标准库 `std::thread::scope` 与 `std::sync::Condvar` 文档：
   <https://doc.rust-lang.org/std/thread/fn.scope.html>、<https://doc.rust-lang.org/std/sync/struct.Condvar.html>。
3. ADR-106 的并行面清单与“串行须给出理由”条款。