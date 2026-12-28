# 工作区文件索引并行设计档案（z.M.064／ADR-106／NFR-223）

- **日期**：2026-12-27
- **任务**：004 z.M.064“工作区文件索引并行”（缺 4 格）；目标 FR-826／T455
- **状态**：实现随批提交；同夹具前后测量已取得（2026-12-29 §5）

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

## 5. 测量计划与结果（同夹具前后）

- 原计划夹具为仓库根 `crates/`（约 17 crate）＋ `target/` 排除项，`glob **/*.rs` 三次取中位 wall；
  实测改为合成夹具：仓库 `crates/` 下 393 个 `.rs` 超过 `MAX_MATCH_ENTRIES`（200）会提前截断，
  且总耗时毫秒级噪声大于差异，无法支撑同夹具前后判定。
- **实际夹具（2026-12-29）**：临时工作区 50 个目录／4802 个文件——48 个顶层目录各含 1 个
  `hit.rs`＋99 个 `txt`，另加夹具自带的 `src/lib.rs` 与 `README.md`；`glob **/*.rs` 命中 49 项
  （＜ `MAX_MATCH_ENTRIES` 200，不提前截断），目录数 50（＜ `MAX_WALK_DIRS` 200）。
- **方法**：测试 `builtins::tests::glob_parallel_path_measures_against_serial_on_same_fixture`
  （`crates/whcode-tools/src/builtins.rs`）预热两路后，3 轮交替先后，每轮每路重复 20 次遍历取
  总时长的中位；串行基线为保留的单线程 `walk`，并行为 `run_walk`；两路结果集合与排序逐项断言
  一致（排序后 49 项）。
- **本地实跑**（2026-12-29，Windows 11 amd64，`cargo test -p whcode-tools --release --locked --
  glob_parallel_path_measures --nocapture`，`available_parallelism=4`）：
  - 样本一：`serial=318.45ms parallel=140.80ms speedup=2.26`（serial 各轮 308.58／318.45／
    370.78ms，parallel 各轮 126.26／140.80／174.64ms）；
  - 样本二：`serial=403.19ms parallel=141.58ms speedup=2.85`（serial 各轮 362.19／403.19／
    408.13ms，parallel 各轮 119.93／141.58／179.05ms）。
- **判定**：`parallel wall < serial wall × 0.8` 达标（ratio 约 0.44／0.35），不触发 §6 回退。
- **口径**：只作本地单机前后对照，不作 Windows perf 通道分位数或跨平台性能结论；分位数与
  RSS／线程／句柄测量仍未取得（perf 通道只覆盖 Windows）。指标：wall time（命中项数、目录数
  与线程上限受 `MAX_MATCH_ENTRIES`／`MAX_WALK_DIRS`／`min(核数, 8)` 约束）。

## 6. 回退与失效条件

- **回退**：`N < 4` 时走单线程（已内置）；若测量未达标，删并行路径、保留单线程实现（revert 单个提交）。
- **失效条件**：顶层目录极少而单目录极深（并行无收益）→ 阈值已覆盖；
  Windows 上 `read_dir` 的 I/O 并发上限未单列 → 以 `N ≤ 8` 约束。
