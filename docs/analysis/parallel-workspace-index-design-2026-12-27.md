# 工作区文件索引并行设计档案（z.M.064／ADR-106／NFR-223）

- **日期**：2026-12-27
- **任务**：004 z.M.064“工作区文件索引并行”（缺 4 格）；目标 FR-826／T455
- **状态**：设计完成，实现随批提交

## 1. 现状（可复现）

`crates/whcode-tools/src/builtins.rs` 的 `glob`／`grep` 共用 `walk()`：**单线程递归**，
共享 `WalkState`（`visited_dirs`、`ScanDeadline`、`dir_limit_hit`、`skipped`）。
有界语义三条：目录数 `MAX_WALK_DIRS`、结果数 `MAX_MATCH_ENTRIES`、`ScanDeadline`
（默认 30 s）；不跟随符号链接；结果最后 `sort`；跳过与截断必须显式打信号。

复现：`cargo test -p whcode-tools glob`。

## 2. 矛盾与目标

大工作区（顶层目录多、单目录浅）下，单线程遍历受单核限制；ADR-106 要求“能并发的并发”，
NFR-223 要求固定有界执行器与显式 I/O 上限。目标：**顶层目录分片并行**，语义与有界性不变。

## 3. 方案

1. **分片粒度＝顶层子目录**：`read_dir(workspace)` 的目录条目按轮转分到 N 个 worker；
   顶层文件直接匹配（不开线程）。
2. **有界线程数**：`N = min(available_parallelism(), 8)`；顶层目录数 < `N` 时按实际数开线程；
   顶层目录数 < 4 时走原单线程路径（并行开销大于收益，显式阈值）。
3. **全局预算原子化**：目录预算与结果计数用 `AtomicUsize`（跨 worker 共享）；
   deadline 共享 `Instant`（`Copy`）；截断与跳过信号由原子标志汇总。
4. **结果合并**：每 worker 局部 `Vec<String>`，汇合后统一 `sort`（与现状字节序一致）。
5. **不跟随符号链接、跳过计数、错误传播**保持不变；worker panic 不吞（`thread::scope` 传播）。
6. **零 unsafe**：只用 `std::thread::scope`＋`AtomicUsize`／`Mutex<Vec<String>>`。

## 4. 一手文献

- Rust 官方 `std::thread::scope`（作用域线程与 panic 传播，1.63+）：<
  https://doc.rust-lang.org/std/thread/fn.scope.html>（访问 2026-12-27）
- Rust 官方 `AtomicUsize`／`Ordering::Relaxed` 计数用途：<
  https://doc.rust-lang.org/std/sync/atomic/>（访问 2026-12-27）
- 本仓：ADR-106（有界执行器与并发优先）、NFR-223、ADR-015（并发设计档案门槛）

## 5. 测量计划（同夹具前后）

- 夹具：仓库根 `crates/`（约 17 crate）＋ `target/` 排除项；`glob **/*.rs` 三次取中位 wall。
- 指标：wall time、峰值 RSS（进程内 `Vec` 峰值可由结果上限界定）、线程数（`std::thread::available_parallelism`）。
- 判定：并行 wall < 串行 wall × 0.8 为达标；否则回退单线程路径并登记。

## 6. 回退与失效条件

- **回退**：`N < 4` 时走单线程（已内置）；若测量未达标，删并行路径、保留单线程实现（revert 单个提交）。
- **失效条件**：顶层目录极少而单目录极深（并行无收益）→ 阈值已覆盖；
  Windows 上 `read_dir` 的 I/O 并发上限未单列 → 以 `N ≤ 8` 约束。
