# 后台 shell 任务与输出查询：设计档案（草案）

- **日期**：2026-12-08 | **状态**：草案，待用户批准后立 ADR 再实施
- **范围**：`shell` 工具的后台执行、任务输出查询与停止；不涉及 side pane 的 UI 标签页
- **依据**：ADR-070（shell 工具威胁模型）、ADR-015（并发设计先行）、ADR-106（并发优先）、
  ADR-018（SQL 只在 store）、NFR-211／216／223；矩阵行“B 工具系统 后台 Bash 与输出详情”
  （FR-814／T443／Check 515）
- **行为规格（净室输入，只读）**：`local/zcode-src/docs/background-bash-output-details.md`、
  `docs/bash-background-parity.md`；本文只提取行为语义，不复制其代码与文案

## 1. 背景与真实矛盾

当前 `shell` 工具是**同步**执行：`ShellExecutor::execute`（`crates/whcode-tools/src/shell.rs`）
一次调用走完进程生命周期，超时（缺省 30 s、上限 600 s，`registry.rs` 的
`DEFAULT_TOOL_TIMEOUT_MS`／`MAX_TOOL_TIMEOUT_MS`）即杀树。由此产生三个具体问题：

1. **长任务阻塞 turn**：构建、测试、服务等超过工具超时的命令只能被杀，或在超时内空等，
   turn 无法继续做别的事。
2. **无输出查询与停止**：进程启动后，用户与模型都无法在看一眼进度后决定停止或继续；
   只能等结果或超时。
3. **无法并发多条命令**：独立命令被迫串行，与 ADR-106“能并发就并发”冲突。

上游（ZCode 4.x）把后台 Bash 当作一等能力：后台条目有 canonical 输出文件、有界尾读
（8 KiB）、状态查询、停止／关闭杀树，并可在右侧标签页观察。WHCode 目前完全没有这一面。

## 2. 现状证据（代码锚点）

| 项 | 现状 | 锚点 |
|---|---|---|
| 执行契约 | 同步阻塞，返回 `ShellOutcome`（退出码／有界尾部／超时标记） | `whcode-tools::shell::ShellExecutor::execute` |
| 执行实现 | `GitBashProvider::execute_in` → runtime worker | `whcode-bin::shell_tool::GitBashShellExecutor` |
| 受控执行 | 子进程组、最小环境、凭据剥离、超时 `kill`、输出上限 | `whcode-runtime::worker::execute_with_cancel` |
| 进程树回收 | 平台层配置子进程组；Windows 走 `taskkill /T` | `whcode-platform::process::configure_child_process_group` |
| 治理束 | 执行器＋免审批白名单 | `whcode-tools::shell::ShellGovernance` |
| 工具注册 | 仅在工作区 opt-in 且 bash 可用时注册 shell | `whcode-bin::shell_tool::build_governance` |

## 3. 设计

### 3.1 组件与数据流

```text
模型 ──shell(run_in_background=true)──▶ 任务注册表（装配根持有，全局上限 4）
                                          │  spawn：子进程组＋输出文件
                                          ▼
                                      runtime worker（既有最小环境／凭据剥离）
模型 ──task_output(task_id)──▶ 注册表 ──▶ 有界尾读（8 KiB）＋状态
模型 ──task_stop(task_id)────▶ 注册表 ──▶ 杀进程树并回收槽位
turn 结束／会话关闭 ──▶ 注册表 Drop ──▶ 全部终止
```

### 3.2 契约扩展（向后兼容）

`ShellExecutor` 增三个带默认实现的方法，既有实现与测试替身不破坏：

- `spawn_background(&self, request: ShellRequest) -> Result<BackgroundTaskId, WhError>`
  默认返回 `Err(RuntimeUnavailable)`（未支持即显式失败，不静默）；
- `task_output(&self, id: &BackgroundTaskId, max_bytes: usize) -> Result<TaskSnapshot, WhError>`
- `task_stop(&self, id: &BackgroundTaskId) -> Result<TaskSnapshot, WhError>`

`TaskSnapshot` 只含：任务 id、状态（`running`／`exited`／`stopped`／`failed`）、退出码、
有界输出尾部、是否截断、起止时间。**不含**命令行全文（避免把脚本内容带进事件与日志，
与审批审计“不复制参数”同口径）。

### 3.3 任务注册表

- **有界**：全局同时在跑的任务上限 `MAX_BACKGROUND_TASKS = 4`（与 `io_gate()` 的 I/O 并发
  上限同量级；满额显式 `Backpressure`，不排队、不静默丢弃）。
- **输出有界**：每任务一个输出文件（工作区外的运行目录，权限 0600），写完 8 MiB 后停止
  追加并标记 `truncated`；查询只读尾部 8 KiB。文件在任务被查询终态一次后或会话关闭时删除。
- **线程**：不新增常驻线程；每任务至多两条读线程（stdout／stderr），随任务结束退出并 join。
  这符合 NFR-211“每个会话不得新增常驻线程”的判据（线程数上限＝2×4）。
- **回收**：注册表 `Drop` 与显式停止都先杀进程树。
- **Windows 限制（2026-12-08 实测）**：Git Bash 的孙进程（如 `sleep`）可能脱离
  `taskkill /T` 的进程树（MSYS 派发模型），并继续持有管道写端。读线程因此采用**有界
  join**（2 s 宽限，超时分离），线程随管道关闭自行退出；线程数有界（≤2×任务上限）且
  不常驻。彻底解决需 Job Object（`windows-sys` 依赖＋ADR），登记为后续。

### 3.4 工具面

- `shell` 增可选参数 `run_in_background`（布尔，默认 false）：为 true 时立即返回任务 id，
  不再等待。
- 新工具 `task_output`（`task_id` 必填、`max_bytes` 可选并被钳到 8 KiB）与 `task_stop`
  （`task_id` 必填）。两者只在注册表注入时注册（与 `spawn_subagent` 按能力暴露同模式）。
- 审批：`run_in_background` 仍是 `ProcessSpawn` 副作用，走同一审批闸门；`task_stop` 属
  进程控制，`task_output` 属只读。yolo 模式的语义不变（ask 自动批准、deny 仍拒绝）。

### 3.5 超时与转后台

- 前台超时**保持现有语义**（杀树并报 `ToolTimeout`），不自动转后台——自动转换会让“超时
  即失败”的可判定事实消失。上游的“超时转后台”登记为缺口，待有显式开关再议。
- 后台任务自身的超时：由任务上限（总时长上限 1 小时，可配）与显式停止共同约束，超时即杀树
  并落终态。

### 3.6 事件与审计

- 落 `TaskStarted`／`TaskFinished` 两个事件（`task_id`、状态、退出码、耗时；不含输出正文）。
  事件进入既有事件表，可重放，不需要 schema 变更（`kind` 为稳定名）。
- 输出正文只在输出文件与查询返回中，不进快照、事件与日志（与上游“正文不进入 snapshot、
  event log 或持久化”同口径）。

## 4. 并发设计档案（ADR-015）

### 4.1 一手文献

- **Microsoft Learn, Job Objects**（2025-07-16 更新，本日已读）：job object 把进程组作为一个
  单元管理，可设置工作集／优先级／时间上限，`TerminateJobObject` 终止全部关联进程；
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 让最后一个句柄关闭时终止全部进程。结论：Windows
  进程树回收优先用既有子进程组＋`taskkill /T`，job object 是更强的可选收口（登记为后续）。
- **IEEE Std 1003.1（POSIX）进程组与会话**：`setpgid`／`kill(-pgid, sig)` 以进程组为单位
  投递信号；WHCode 已在 `whcode-platform::process` 使用该语义。
- **Rust std 文档 `std::process::Child`**：`kill` 只结束子进程本身，不负责其后代；因此必须
  依赖进程组／作业对象，而不是只调 `Child::kill`。

### 4.2 并发模型

- 任务注册表由装配根以 `Arc<Mutex<...>>` 持有（无全局单例），锁只保护小结构，持锁期间
  不做 I/O；输出读取在锁外。
- 上限 4 个任务（固定有界），每任务 2 条读线程；线程随任务生灭，不常驻。
- 取消路径：`task_stop` 与 `close_all` 是幂等的；状态机 `running → exited｜stopped｜failed`
  单向，终态后槽位归还（RAII guard）。

### 4.3 测量与回退判据

同夹具：4 个后台任务各输出 1 MiB，前后对照采样 RSS／线程／句柄／CPU（沿用
`measure-resources` 口径）。判据：

- 线程增量 ≤ 2×任务数，且任务结束后回到基线；
- RSS 增量 ≤ 8 MiB×任务数＋2 MiB；
- 句柄在任务结束后回到基线；
- 不达标即回退（缩小输出上限或任务数），在 ADR 里记录回退。

### 4.4 实测记录（2026-12-08，单次）

- 夹具：`whcode-bin` 的 `background_tasks_are_bounded_and_unknown_ids_are_explicit`
  （4 个在途 `sleep 30` 任务）。
- 方法：直接运行测试 exe（`target/debug/build/whcode-bin/<hash>/out/whcode-<hash>.exe`，
  PATH 前置 `target/debug` 以加载 `duckdb.dll`），PowerShell 每 40 ms 采样 `Get-Process`
  的线程／句柄／工作集，取峰值。
- 结果（2026-12-09 复测 5 轮，每轮用例均实际执行并通过）：峰值线程恒为 10、句柄 166、
  工作集 10.8—10.9 MB（单次首测 10.7 MB）；读线程＝2×4，与上限一致；RSS 远低于 34 MB
  判据。样本间波动可忽略，说明峰值由固定并发上限决定，而非负载波动。
- **未取得**：Drop 后线程／句柄回到基线的进程内证据（进程随即退出，需进程内断言）；
  多轮样本与 CPU 分位数。`measure-resources` 已于 2026-12-09 支持 `--bin` 目标
  （`bin:whcode` 实测 PASS：峰值 RSS 308.3 MB ≤ 512，157 样本），但该口径测整个 bin 测试套件，
  不是本夹具的单项数值，故夹具证据仍以上述外部采样为准。

## 5. 正负和解

- **正面**：长任务不阻塞 turn；可查询、可停止；独立命令可并发；与上游能力面对齐。
- **负面**：多 4 个并发进程与 8 条读线程的峰值；输出文件占磁盘（上限 32 MiB）；多一组
  进程控制工具面（误用即多杀进程的风险）。
- **承担者**：运行长命令的用户与模型；资源峰值由会话承担。
- **和解理由**：上限固定且小、线程不常驻、文件有界且会被清理、杀树复用既有进程组语义；
  收益（不阻塞、可停止）大于固定的小成本。

## 6. 分阶段实施与验收

1. **工具与注册表（无 UI）**：契约扩展、注册表、`task_output`／`task_stop`、事件、单测
   （正向：后台跑通并读到输出；失败：满额 backpressure、未知 id、停止后查询终态、Drop 回收）。
2. **装配与真实进程**：`GitBashShellExecutor` 实现三方法；真实 bash 冒烟（后台跑 5 s 任务、
   查询、停止、退出码）。
3. **并发测量**：按 §4.3 取证并回填。
4. **（可选）UI**：side pane 的 bash 输出标签与 TUI 指示，另立任务。

## 7. 已知限制与失效条件

- 只做有界尾读，不做完整的 5 GiB 级输出文件与 UI 观察面；上游的输出标签页交互（暂停跟随、
   悬浮下箭头、渐隐）不在本设计范围。
- 任务注册表是进程内的：应用重启后后台任务即被视为丢失（进程已由 Drop 终止）。
- 输出文件位于运行目录（非工作区）；若工作区被移动到另一台机器，后台任务状态不随之迁移。
- 若未来引入 PTY／交互式终端，本设计的管道输出模型不再适用，需重开设计。
- 失效条件：ADR-015 或 ADR-070 被修订、全局执行器上限变化、或上游协议改为任务服务化。

## 8. 复审触发

1. `rg -n "spawn_background|task_output" crates/` 为空 ⇒ 设计未实施或已被移除，复审。
2. `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- measure-resources --test session_switch`
   或并发测量不达标 ⇒ 回退并复审 §4.3 判据。
3. 上游 `local/zcode-src/docs/background-bash-output-details.md` 内容变化
   （`git -C local/zcode-src log -1 --format=%H -- docs/background-bash-output-details.md` 变化）⇒ 重读行为规格。
