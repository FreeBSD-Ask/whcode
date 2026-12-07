# T455 并发面同夹具测量记录（文件索引分片）

- **日期**：2026-12-08 | **范围**：`whcode-bin::file_index` 顶层目录分片并行（`run_bounded`＋`io_gate()`）
- **依据**：ADR-106、NFR-216／NFR-217、ADR-015、`docs/guides/performance-and-concurrency.md` §2.3／§7.4
- **证据层级**：本地复现证据（非 CI 验收；ADR-037 的验收结论仍以 GitHub Actions 日志为准）
- **测量代码状态**：HEAD `7805c68`；`crates/whcode-bin/src/file_index.rs`、`crates/whcode-runtime/src/parallel.rs`、
  `crates/whcode-runtime/src/executor.rs` 在测量时无本地修改（工作树其余修改来自并行会话，与测量路径无关）

## 1. 测量入口

| 项 | 内容 |
|---|---|
| 用例 | `crates/whcode-bin/src/file_index.rs::tests::bounded_shards_do_not_regress_against_serial_on_same_fixture` |
| 入口函数 | `run_bounded(items, gate, task)`（`crates/whcode-runtime/src/parallel.rs`） |
| 串行（回退）路径 | `ConcurrencyGate::new(1)` ⇒ `effective_workers == 1` ⇒ 调用线程逐个执行，不建线程 |
| 有界并行路径 | `io_gate()`（`crates/whcode-runtime/src/executor.rs`，上限 4） |
| 命令 | `cargo test -p whcode-bin --bin whcode bounded_shards_do_not_regress_against_serial_on_same_fixture -- --nocapture --test-threads=1` |

用例内部每轮依次跑串行与并行各 1 次并累加 `as_millis()`；每轮先预热一次。串行在前、并行在后，
冷缓存只会惩罚串行，故并行收益方向偏乐观。用例只打印 3 轮累加值，本文每个样本即一次
`cargo test` 运行得到的 3 轮累加（毫秒整数）；未修改测试代码，无法取得逐轮原始值。

## 2. 环境

- 主机：Windows 11 amd64（`win32 10.0.26300`），12th Gen Intel Core i7-1260P，16 逻辑处理器，约 16 GiB 内存
- 工具链：`rustc 1.100.1 (20ddd0171 2026-11-25)`，host `x86_64-pc-windows-gnullvm`，LLVM 23.1.5；
  `cargo 1.100.1`。注：`rust-toolchain.toml` 声明 1.100.0，本机实际解析到 1.100.1（机器级 override），如实记录
- 构建配置：`test` profile（unoptimized＋debuginfo），同一配置下前后对照

## 3. 夹具

`temp_workspace("measure")`：临时目录下 48 个顶层目录 `g00`—`g47`×100 个文件 `f000`—`f099.rs`，
另有 `README.md`、`src/main.rs` 与 `target/artifact.bin`（`target` 按跳过名单排除）。
共 4801 个文件；分片数 `shards=49`（48 个组目录＋`src`）。

## 4. 原始值与统计

单位：毫秒（ms），每样本＝3 轮累加。

| 轮 | serial（门限 1） | bounded（`io_gate()`=4） | 比值 |
|---|---|---|---|
| 1 | 24 | 7 | 3.43 |
| 2 | 19 | 6 | 3.17 |
| 3 | 23 | 6 | 3.83 |
| 4 | 18 | 7 | 2.57 |
| 5 | 20 | 7 | 2.86 |
| 6 | 20 | 7 | 2.86 |
| 7 | 19 | 7 | 2.71 |
| 8 | 19 | 6 | 3.17 |
| 9 | 19 | 7 | 2.71 |
| 10 | 23 | 9 | 2.56 |
| 11 | 19 | 6 | 3.17 |

| 统计 | serial | bounded |
|---|---|---|
| 样本数 | 11 | 11 |
| 最小值 | 18 | 6 |
| **p50（中位）** | **19** | **7** |
| 均值 | 20.3 | 6.8 |
| 最大值 | 24 | 9 |

- **中位比**：19／7 ≈ **2.7×**；逐轮比值中位 2.86×，11／11 轮 bounded < serial。
- **p95／p99 未取得**：样本仅 11 个且计时按毫秒截断；p95 在 n=11 时退化为最大值，p99 无法估计，
  故不写分位数数值，避免把最大值冒充 p95。
- 与矩阵已登记的 2026-12-03 单次 `serial=37ms bounded=16ms` 不同：两者均为本机样本，
  缓存与负载状态不同，不构成趋势或因果结论；方向一致（并行更短）。

## 5. 回退路径验证

1. **回退分支已实际执行**：测量用例的串行侧就是运行时回退路径（门限 1 ⇒ 调用线程内执行）。
   11／11 轮完成；用例内断言串行与并行的分片数一致（49）且输出索引顺序一致。
2. **单元测试**（`cargo test -p whcode-runtime --lib`，54 passed／1 ignored）：
   `parallel::tests::single_task_runs_on_calling_thread`（单任务不另起线程）、
   `parallel::tests::effective_workers_is_clamped`（门限 0 按 1 处理）、
   `parallel::tests::parallelism_is_bounded_and_observed`（在途 ≤ 门限且实际并行）、
   `parallel::tests::results_are_sorted_by_input_index_even_when_completion_differs`（顺序重排）、
   `parallel::tests::empty_input_returns_empty_without_acquiring`；
   `executor::tests::limits_are_bounded_and_stable`（I/O 上限＝4）、
   `executor::tests::gates_are_process_wide_singletons`、`executor::tests::permits_are_bounded_and_released`。
3. **文件索引全量用例**：`cargo test -p whcode-bin --bin whcode file_index:: -- --test-threads=1` 5/5 通过
   （含并行合并无重复与排序确定、预览边界）。
4. **未验证的端到端回退**：`io_gate()` 上限是编译期常量（`IO_LIMIT = 4`），公共 API 无注入点，
   因此无法在不改代码的前提下强制 `files()` 走门限 1 做逐路径差分；文档中的回退（把 `files`
   改回串行 `collect_into`）属代码变更，本次未执行。
5. **已知限制**（设计档案 §11）：条目超过 4000 时，并行合并顺序可能与串行 DFS 选取不同子集；
   本夹具 4801 个文件，但测量直接调用 `collect_subtree`，不经过 `files()` 的 4000 条截断。

## 6. 未取得项与退出条件

| 未取得项 | 原因 | 退出条件 |
|---|---|---|
| p95／p99 | 样本 11 个、毫秒截断；需 ≥100 样本才有意义 | 专用测量夹具（高分辨率计时、每路径 ≥100 样本） |
| RSS／线程／句柄／CPU | 本用例不测资源；`measure-resources` 与 measurements 通道未覆盖该面 | `measure-resources` 增加文件索引用例或在 Windows perf 通道取得 |
| 端到端串行回退差分 | `io_gate` 上限为编译期常量，无注入点 | 测试专用门限注入（不改生产默认）后重跑同一夹具 |
| CI 证据 | 本机无远端实跑 | 推送后由 GitHub Actions measurements 通道覆盖 |

## 7. 结论

在同夹具、同构建配置、11 轮样本下，有界并行中位耗时 7 ms，串行回退中位 19 ms（约 2.7×），
无一轮回归；回退分支可运行且输出分片数与顺序一致。分位数（p95／p99）与资源指标未取得，
端到端回退未验证，故该测量只作本地复现证据，不宣称加速比，也不作性能验收结论。
003 清单 C-G4 的 T455 项因上述缺口保持未勾。
