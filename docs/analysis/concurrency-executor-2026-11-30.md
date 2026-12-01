# 有界并行执行器：并发设计档案（T455／FR-826／ADR-106）

- **日期**：2026-11-30 | **状态**：首批实现（MCP 握手接入） | **依据**：NFR-216、ADR-106
- **范围**：`whcode-runtime::parallel::run_bounded` 与 `whcode-mcp` 多服务器握手。
  不改变 DuckDB 单写者（ADR-001／018），不改变每会话线程预算（NFR-211）。

## 1. 问题与边界

**问题**：MCP 工作区可能有多个独立服务器；当前 `connect_workspace` 逐个 `spawn`＋
`initialize`＋`list_tools`，总等待时间随服务器数线性增长。它们是独立进程／独立 HTTP
端点，彼此无数据依赖，符合“能并发的并发”。

**边界**：

- 共享状态只有配置快照与结果表；握手期间不写数据库、不触发审批、不执行业务工具。
- 并发只发生在握手批次内；批次结束线程全部回收，不驻留、不跨会话复用。
- DuckDB 写者、turn 事件 seq、审计顺序不在本批次内；接入其他面时另行设计。

## 2. 不变量

1. **有界**：同时在执行的握手数 `≤ min(4, 服务器数)`；不得因服务器数增长而提高上限。
2. **批次内生命周期**：线程由 `std::thread::scope` 管理，作用域退出即 join；无游离线程。
3. **失败隔离**：单服务器失败只写入 `connect_errors`，不影响其他服务器；成功集合与
   失败集合的并集等于启用服务器集合。
4. **确定性输出**：结果按配置索引排序后写回；`servers` 仍是 `BTreeMap`，`connect_errors`
   按配置序，不因完成顺序漂移。
5. **门限复用**：并发许可由既有 `ConcurrencyGate` 发放；许可 `Drop` 归还，异常路径也归还。
6. **无 unsafe、无无界队列**：队列是固定长度 `VecDeque`（配置上限 `MAX_SERVERS`），
   结果表容量等于任务数。

## 3. 线性化点

- 任务出队：`Mutex<VecDeque>::pop_front` 的临界区；每个任务恰好被一个 worker 取走。
- 许可获取：`ConcurrencyGate::acquire` 在 `active < limit` 时增加计数并返回许可；
  该点是“开始执行”的线性化点。
- 结果写回：`Mutex<Vec<(usize, R)>>::push` 的临界区；写回顺序不承诺，最终按索引排序。

## 4. 内存序与同步

- 全部共享状态用 `Mutex` 保护；Rust 的锁获取／释放提供 happens-before，不需要手写
  原子内存序。测试中的 `AtomicUsize` 仅用于观测最大在途数，使用 `SeqCst` 便于诊断。
- 不使用 `unsafe`、不使用无锁结构、不共享 `&mut`。

## 5. 进展保证

- 阻塞型（blocking）：worker 数等于许可上限，许可获取不会因本批次内部竞争而死锁；
  外部持有许可时等待，属于有界阻塞。
- 单任务超时仍由 MCP 自身 `timeout`／看门狗承担；执行器不重复实现超时。
- 取消：本批次不可取消（握手是短生命周期启动步骤）；turn 级取消不作用于本批次。

## 6. 数据所有权与失败模式

| 失败 | 行为 |
|---|---|
| 单服务器 spawn 失败 | 记入 `connect_errors`，其他继续 |
| 单服务器 initialize／list_tools 超时 | 同上；会话随 `Drop` 关闭 |
| worker panic | `scope` 传播 panic；批次不静默成功，调用方看到失败 |
| Mutex 中毒 | 用 `PoisonError::into_inner` 继续取数据；不把中毒当成功信号 |
| 服务器数为 0／1 | 0 返回空；1 在调用线程内执行，不创建线程 |

## 7. 验证计划

1. 单元测试：空输入、单任务在调用线程执行、最大在途数 ≤ 上限且实际发生并行、
   结果按输入索引排序、`effective_workers` 钳制。
2. MCP 测试：两个失败服务器都进入 `connect_errors`，顺序按配置；既有单服务器／信任
   测试保持通过。
3. 资源：线程数不随会话数增长；批次结束线程回收（scope join）。
4. 后续面（turn 工具、LSP、索引、检索、Web、门禁、GUI 后台）各自补档案与测量。

## 8. 回退方案

- 删除 `run_bounded` 调用，恢复串行 `for` 循环即可；执行器本身无持久状态。
- 不改变数据库 schema、事件格式或公开 API；回退不影响已连接服务器。

## 9. 一手文献

1. Herlihy, M. & Shavit, N., *The Art of Multiprocessor Programming*, 2nd ed.,
   Morgan Kaufmann, 2020：线性化点、阻塞进展与有界队列；本档案的线性化点与进展分类。
2. Rust 标准库 `std::thread::scope` 文档（Rust 1.63+）：
   <https://doc.rust-lang.org/std/thread/fn.scope.html>：作用域线程在退出时 join，
   借用非 `'static` 数据；本档案的批次生命周期依据。
3. Amdahl, G. M., “Validity of the single processor approach to achieving large scale
   computing capabilities”, *AFIPS Spring Joint Computer Conference*, 1967：
   加速比受串行部分限制；本档案把上限设为 4，避免为短握手引入过多调度开销。

**与本案差异**：文献讨论通用并行算法与模型；本案是短生命周期进程／HTTP 握手，
以“有界、确定性、失败隔离”优先，不以最大吞吐为目标。文献不替代测量。

## 10. 复审触发

1. `cargo test -p whcode-runtime parallel::` 或 MCP 测试失败 ⇒ 复审本档案与实现。
2. 并发上限、线程数或握手时延超预算 ⇒ 复审上限与调度策略。
3. 新增并行面（turn 工具、LSP、索引、检索、Web、门禁、GUI）⇒ 每面补档案后再接入。
4. Rust MSRV 或 `std::thread::scope` 行为变化 ⇒ 复审生命周期假设。

## 11. 文件索引分片（2026-12-01，第二面）

**问题**：GUI“@ 文件”索引原为单线程 DFS；大仓库下顶层目录遍历可并行。

**实现**：`whcode-bin::file_index` 先读顶层，直接文件留在主线程；未跳过目录作为分片交给
`run_bounded`（上限 4），每片独立 `collect_subtree`，合并后统一截断与排序。

**不变量**：

1. 深度上限 8、条目上限 4000、返回上限 50 不变；并行不提高任何上限。
2. 不跟随符号链接；跳过目录名单不变。
3. 输出与串行版同集合（在 4000 条上限内），排序规则不变（短路径优先、同长字典序）。
4. 线程只存在于一次调用内，scope 退出全部回收；不常驻、不跨会话。
5. 单分片 panic 经 scope 传播，不静默成功。

**线性化点**：分片结果合并到主线程 `all` 的瞬间；最终 `sort_by` 与 `truncate` 是唯一
输出裁决点。

**失败模式**：目录不可读时该分片返回空；截断按合并后条目数执行，可能因并行合并顺序与
串行 DFS 在“超过 4000 条”时选取不同子集——这是已知限制，输出仍确定（分片按目录序合并），
但不保证与串行逐条相同。

**验证**：`cargo test -p whcode-bin file_index` 2/2；未取得同夹具前后时延测量，故不宣称
加速比。回退：把 `files` 改回 `collect_into(&self.root, 0, &mut all)` 即可。
