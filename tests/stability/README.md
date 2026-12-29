# tests/stability

稳定性与基准测试（tasks.md T008、T027、T116；任务书 §11.5、§5.2 测量纪律）。

## 当前包含

- `baseline_check.rs`：基线基准夹具的**正确性**检查（T027、V-006）。固定数据规模
  （500 条/次 × 3 次重复 + 每次 200 个关键事件延迟样本）下验证：
  - 写入后事件行数等于吞吐样本与延迟样本之和；
  - 同一幂等键重复提交不增加行数（V-106）；
  - 报告分位数单调（p50 ≤ p95 ≤ p99）且样本数正确；
  - 运行期 DuckDB 引擎版本非空，报告含全部测量纪律字段。
- 夹具实现：`crates/whcode-bin/src/bench.rs`（`whcode bench baseline` 子命令）。
  本目录的测试通过 `#[path]` 引入**同一份源码**，不复制第二套逻辑。
- 编排入口：`whcode-xtask run-baseline`（`--features bench-measure`，T457 迁 Rust），产出
  `artifacts/baseline-<系统>-<体系结构>.json`（本机为 `baseline-windows-amd64.json`）。
- `test_process_cleanup.rs`：进程树终止后**零残留**验证（Check 201、FR-409、§10.2）。
  启动真实的 `cmd → ping` 进程树，经 `whcode_platform::terminate_tree` 终止后逐个断言
  父、子 PID 消失。平台边界：非 Windows 的 `child_pids`/`process_exists` 返回结构化
  “延后”错误，用例显式跳过并打印原因，不产生通过结论。
- `test_residency_memory.rs`：空闲会话卸载后**内存可观测下降**（Check 221、FR-614）。
  装载 128 个会话 × 240 KiB 事件缓冲（占用统计约 30 MiB），卸载后断言占用归零、
  工作集（`whcode_platform::current_rss_bytes`）下降 ≥ 8 MiB，唤醒不预分配缓冲。
  平台边界：非 Windows 的 RSS 读取返回结构化错误，此时只跑占用统计断言。
- `test_failure_modes.rs`：四类稳定性故障（Check 206、§11.5）——LLM 请求失败、
  断网（临时端口 + 补拉无重复无缺失）、只读库写入失败（零半完成状态）、磁盘不足
  （`WhError::io` 分类 `StorageFull`/Windows 112）。真实满盘写入需设置
  `WHCODE_DISK_FULL_DIR` 指向已耗尽卷；未设置时用例打印“未执行”，不伪造通过。
- `test_nfr_budget.rs`：ADR-025 冻结预算的测量夹具。NFR-207（会话切换 p50/p95/p99 ≤ 200 ms）
  与 NFR-209（历史单页 p95 ≤ 30 ms）为常规回归可复现项，但因需独占 CPU/磁盘而标 `#[ignore]`，
  由 `platform-verification-scheduled.yml` 的 `perf-budget` job（仅 `workflow_dispatch` 且 `perf=true`，
  SA-010 拆分后所在）独立步骤驱动；
  NFR-203（20 次切换 RSS 增量 ≤ 10 MB）与 NFR-206（流式 CPU ≤ 8% 单核）由 `nfr_budget`
  测试自采样（ADR-130）；NFR-201／202 的真实进程测量由 `whcode-xtask measure-nfr-budgets`
  （`--features bench-measure`）驱动。
- `test_stability_run.rs`：T116 长跑采集器——**单进程**持续写入/查询/切换/清理，
  按间隔自采样 RSS、累计 CPU 与单核占比、线程数、句柄数、数据库与 WAL 大小、
  事件缺失计数、failed 任务数、提交/查询/切换延迟，逐行追加 JSONL（中断不丢已采
  样本）。写者队列深度与最老队列项年龄取自**事件写者原型**（`whcode_store::EventWriter`）
  的待写缓冲：每周期同一批事件经其提交到 `m0_events`，采样时读 `pending_len()` 与
  `oldest_pending_age_ms(now)`；`events` 表的初始生成与持续写入/清理仍直连 `Connection`，
  **不进入该队列**（口径分开报告，不以本队列冒充 `events` 直连写入的排队）。队列为空时
  `writer_queue_depth = 0` 且 `writer_queue_empty = true`，与“指标不可得”的 `null` 区分。
  `EventWriter` 为同步原型、无后台定时器，故最老条目年龄包含本周期到下次提交的等待，
  不等于 `WriterService` 写者线程的刷新延迟。
- `run_stability.sh`：长跑入口，创建 `artifacts/stability-<N>h-<时间戳>/`，启动上述
  采集器并写 `run.log`；`STABILITY_SMOKE=1` 为 30 秒冒烟（验证采集链路，不作结论）。

## 如何运行

### GitHub Actions（2026-10-25 起：全部测试统一走 platform-verification.yml）

`.github/workflows/platform-verification.yml` 的 `measurements` job 在 push `main`、PR 与手动触发时运行，
单 job 上限 350 分钟，按顺序执行：

1. `writer_stress`、`memory_limit`、`query_plan` 三个 `--ignored` 实验；
2. `nfr_budget` 的 NFR-203／NFR-206（合并为一个步骤）；
3. NFR-201／202 的真实进程测量（`whcode-xtask measure-nfr-budgets --only nfr201,nfr202`，`--features bench-measure`）；
4. `stability_run` 的 30 秒／5 秒采样冒烟（验证采集链路，不作 24 h 结论）。

NFR-207／209 与 `session_switch` 的测试进程 RSS/CPU 属**受控性能测量**，放在同一工作流的
`perf-budget` job（仅 `workflow_dispatch` 且 `perf=true` 触发）：托管 runner 为共享环境，
绝对延迟受邻居负载影响，结果只作测量信号；冻结预算的通过/否决仍以独占复跑与 ADR-025 口径为准。

日志与 JSON 产物写入 `artifacts/stability-ci/` 并作为 artifact 归档。
同一工作流的每周一 schedule **只做 action 版本审计**，不跑测试。

**5.5 小时长跑在 CI 内**（ADR-033）：`.github/workflows/long-run.yml`
（`long-run`，仅手动触发，`timeout-minutes: 355`）运行 19 800 秒、300 秒采样，
产物归档。24/72 小时深检保留为可选的 self-hosted／本机运行，不再作为 CI 门槛；
**5.5 h 不得表述为 24/72 小时已验证**。

### 本机

```powershell
# 仅运行基线夹具正确性检查（不判定性能达标）
cargo test -p whcode-tests --test baseline_check

# 零残留验证（Windows 上会真实启停进程树）
cargo test -p whcode-tests --test process_cleanup

# 卸载内存观测（需要 Windows 工作集读取）
cargo test -p whcode-tests --test residency_memory -- --nocapture

# 四类故障情形（真实满盘需先设置 WHCODE_DISK_FULL_DIR）
cargo test -p whcode-tests --test failure_modes -- --nocapture

# NFR-207／NFR-209 冻结预算（独占运行；勿与其它测试并行）
cargo test -p whcode-tests --test nfr_budget nfr207 -- --ignored --nocapture
cargo test -p whcode-tests --test nfr_budget nfr209 -- --ignored --nocapture

# NFR-203／NFR-206（自采样夹具，ADR-130）
cargo test -p whcode-tests --test nfr_budget nfr203 -- --ignored --nocapture
cargo test -p whcode-tests --test nfr_budget nfr206 -- --ignored --nocapture

# NFR-201／NFR-202 真实进程测量
cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-nfr-budgets --only nfr201,nfr202

# 长跑采集器（默认 5.5 小时，ADR-033；冒烟用 STABILITY_SMOKE=1）
./tests/stability/run_stability.sh
STABILITY_SMOKE=1 ./tests/stability/run_stability.sh

# 本机基线测量（release 构建；结果写入 artifacts/baseline-windows-amd64.json）
cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- run-baseline
```

## 尚未实现（明确标记）

- **5.5 小时结论尚未取得**：采集器与 CI 长跑入口已交付（T116、ADR-033），数据须跑满后
  由 `timeseries.jsonl` 的 summary 行判定；24/72 小时深检为可选 self-hosted／本机运行；
- **写者队列指标口径有限**：已改由事件写者原型（目标表 `m0_events`）提供，但 `events`
  表初始生成与持续写入/清理仍直连，不经写者；该队列不覆盖直连写入的排队情况；
- 慢客户端、重启与迁移中断场景仍需并入长跑编排；
- 真实满盘写入需专用环境（`WHCODE_DISK_FULL_DIR`）。

## 输出路径

稳定性与测量脚本的运行期产物（数据库、JSONL、日志）只写 `artifacts/`（如
`artifacts/stability-<N>h-<时间戳>/`、`artifacts/stability-ci/`）或系统临时目录；
不得写回 `tests/`——`layout` 门禁只允许 `tests/` 下存在六类测试目录、`src/` 与 `Cargo.toml`。

## 纪律（§11.5、R-12）

- 先完成常规功能测试，再运行 5.5 小时稳定性测试（ADR-033）；24/72 小时深检可选；
- 稳定性报告必须记录：RSS 时间序列、CPU、线程数、文件大小、WAL 大小、写者队列深度、
  最老队列项年龄、提交延迟、查询延迟、事件缺失计数、失败任务数；
- 必须覆盖：慢客户端、LLM 请求失败、断网、磁盘空间不足、数据库写入失败、重启、终止子进程、
  迁移中断；
- 报告须区分产品缺陷、环境限制与测试工具偏差；**不得以“没有崩溃”代替一致性验证**；
- 测量记录必须含 OS、硬件、编译类型、工具链、DuckDB 版本、数据库参数、数据规模、采样窗口、
  脚本；不同平台分别报告，不混平均；分位数不得以平均值代替；
- 基线数值是**单机单次样本**，不构成预算冻结；预算冻结或修订由 T028 依据固定夹具与
  分平台证据决定。
