# 自动化 serve 循环接线：并发设计档案（T450／FR-821／NFR-216）

- **日期**：2026-12-05
- **范围**：把 `whcode_app::automation` 的状态机接进 `whcode-bin` 的 `serve_loop`，使定时任务在真实
  `Command::Serve` 中到期触发并投递提示 turn（ADR-117 已批准的动作语义）。
- **前置**：ADR-058（turn 执行模型）、ADR-106（并发优先）、ADR-117（到期动作＝提示 turn）、
  ADR-114（Hook 信任）。本档案是 NFR-216 要求的并发档案；配套 ADR-119 记录决策。
- **状态**：设计（实现待 ADR-119 批准）。

## 1. 目标与判据

判据（对应 Check 522 剩余项）：

- **幂等**：同一时间槽跨重启、跨 tick 不重复产出（既有 `<task>:<slot>` 幂等键保持）。
- **不重复建会话**：同一任务的多次投递落在同一会话（会话 id 由任务 id 派生，找或建幂等）。
- **空闲不轮询**：无到期任务时循环不进额外忙轮询；`idle_only` 任务仅在无活跃 turn 时触发。
- **有界**：唤醒预算 ≤4（既有）、后台 turn 并发 ≤ `MAX_ACTIVE_TURNS`、零常驻线程。
- **可撤销**：任务停用／移除后不再派发。
- **不伪造**：投递失败或未接线时表现为结构化失败，不得假成功。

非目标：云端调度、跨进程协调、动态改间隔的运行时编辑。

## 2. 现状与矛盾

- `serve_loop`（`crates/whcode-bin/src/serve.rs:714`）是**单线程事件循环**（Reactor）：每 tick
  `accept_ready` → 逐客户端 `pump_client` → `drain_turn_pending` → 每 200 ms `poll_events` 广播
  → 空闲 `sleep(IDLE_PARK)`。设计明确“生产路径零新增线程（NFR-211）”。LLM turn 经
  `turn-worker` 线程（Active Object）执行，受 `MAX_ACTIVE_TURNS` 槽位约束；连接被 worker 持锁时
  循环 `conn.try_lock()` 取不到、置忙（`ADR-058`）。
- `whcode_app::automation::run_due`（`automation.rs:361`）是**同步**契约：`execute` 回调同步返回
  `RunOutcome`（`Succeeded`／`Failed`），随后立即 `scheduler.complete` 并 `persist`。
- **矛盾一**：后台 LLM turn 是**异步**（Active Object，耗时远超一次 tick），无法在同步回调里返回
  真实结果。若在回调里同步跑 turn，会阻塞整个 Reactor（文献明确禁止在 reactor 做长耗时操作）。
- **矛盾二**：`AutomationTaskSpec` 无会话目标；“提示 turn”要落到某个会话。
- **矛盾三**：`RunOutcome` 只有成功／失败两态；不投递的 tick 会假成功或假失败（违反信号链完备）。

## 3. 一手文献依据

- **Reactor 模式**（Douglas C. Schmidt, 1995, PLoP；原文
  `https://www.dre.vanderbilt.edu/~schmidt/PDF/Reactor.pdf`）：单线程事件循环整合 I/O 与
  **timer-based 事件**的分用与派发；明确“Event Handler 在执行期内不可抢占，不得做阻塞 I/O；
  长耗时操作应交给 **Active Object** 线程，与主事件循环并行”。→ 周期 tick 是 reactor 的
  **timer 事件**；实际 turn 必须派给 Active Object（既有 `turn-worker`），不得在循环内同步执行。
- **同一文献 §9**：单线程 reactor 可消除全部同步原语；跨 Active Object 的共享状态需最小化。
  → 使用既有的 `Arc<AtomicUsize>` 槽位与 `mpsc` 完成通道，不引入新的共享可变状态。

## 4. 设计

### 4.1 契约拆分（`whcode_app::automation`）

把同步 `run_due` 拆成“认领”与“完成”两段，保留幂等键：

- `claim_due(conn, now_ms, idle) -> Result<Vec<(DueSlot, AutomationTaskSpec)>, WhError>`：
  加载→`tick`→**立即 `persist`（推进 `last_slot`）**，但**不 complete**。返回认领的到期槽与快照。
  语义：槽位一经认领即被消费（跨重启不重复），与既有幂等键一致。
- `complete_due(conn, task_id, outcome)`：按 `RunOutcome` 更新 `attempts`（成功清零、失败累计、达上限
  停用）并 `persist`。由 worker 完成后在循环内调用。
- 兼容：保留 `run_due`（同步）供既有测试与可能的同步调用方；新增两段供 serve 使用。测试覆盖
  “认领后不自动推进 attempts”“完成后按结果推进”“认领中途失败不落库”。

### 4.2 会话幂等（不重复建会话）

- 会话 id 由任务 id 派生：`automation:<task_id>`（命名空间前缀，避免与用户会话冲突）。
- 到期派发前**找或建**该会话（幂等）：已存在则复用；不存在则创建一次。同一任务跨多次投递
  落在同一会话，满足“重复投递不重复建会话”。会话创建走 store 既有会话原语，带能力检查与审计。

### 4.3 serve 循环 tick（Reactor timer 事件）

在 `serve_loop` 内、`conn_guard.is_some()` 且 `active_turns.load() < MAX_ACTIVE_TURNS` 时：

- 节流：`last_automation: Instant`，`elapsed() >= AUTOMATION_TICK_INTERVAL`（默认 60 s，可常量化；
  远大于 200 ms 事件轮询节流，避免频繁触库）。
- `idle` 入参 = `active_turns == 0`（无活跃 turn 才放行 `idle_only` 任务；忙碌不轮询空闲任务）。
- 认领：`claim_due(conn, now, idle)`；空即无到期，不进入任何派发（正确的空）。
- 派发：对每个认领槽（提示非空才算动作；空提示＝尚无动作，按“不派发但认领”留痕，不伪造）：
  - 找或建 `automation:<task_id>` 会话；
  - 构造后台 `TurnRequest`（提示为消息体）；
  - **spawn Active Object**：复用 `turn-worker` 形态但**无 HTTP 回复客户端**——不写响应，只运行
    turn 并写事件（事件经既有 `poll_events` 异步广播，无需额外接线）；
  - 占用 `active_turns` 槽（与 HTTP turn 共用上界）；
  - worker 完成后经完成通道把 `RunOutcome` 回送循环；循环在连接空闲时 `complete_due` 落库；
    worker panic／通道断开按 `Failed` 收敛（结构化失败，不假成功）。
- `shutdown` 置位即不再 spawn；已在途 worker 在收敛时 join（`JoinHandle` RAII，无常驻线程）。

### 4.4 有界与取消

- 唤醒预算 ≤4（既有 `WAKEUP_BUDGET`）；后台 worker ≤ `MAX_ACTIVE_TURNS`；单循环线程不变。
- turn 自身超时由 LLM 客户端约束（既有）；审批闸门 `wait_ms` 有界，超时→`Failed`。
- `idle_only` 与“无活跃 turn”共同作为空闲判据；无到期任务不新增任何轮询。
- 关停：`shutdown` 停止派发；已认领未完成的槽在重启后按 `last_slot` 不重复。

## 5. 并发预算与同夹具测量（NFR-216／217）

- **不变项**：唯一循环线程、唯一写连接、`active_turns` 上界、事件广播节流 200 ms。
- **新增项**：仅一个 `last_automation` 时间戳；后台 worker 为瞬时线程（非常驻），复用既有槽位。
- **测量计划**（实现后执行，同夹具）：
  - 空闲（无任务）：RSS／线程／句柄与基线一致（预期零增）；
  - 单任务到期：一个瞬时 `turn-worker`，结束后线程数回落；连接锁窗口与 HTTP turn 同口径；
  - 失败停用：连续失败达上限后任务停用且不再派发（落库验证）。
  - 命令：`python .github/scripts/benchmarks/measure-resources.py`（资源铁律）＋服务侧定向用例。
- **不达标即回退**：线程数不回落在上限外、RSS 超预算即回退到“仅设计、不接线”。

## 6. 失效条件与复审触发

- 若 IPC／审批闸门的默认等待使自动 turn 频繁超时失败，需复审审批策略（是否给自动 turn 单独
  的“默认拒绝且不阻塞”档）。
- 若单循环线程因自动化派发出现可测的延迟抬升（事件广播节流被挤压），复审是否把 dispatch 从
  循环内移出（但仍不得新增常驻线程）。
- 绑定命令：`cargo test -p whcode-bin automation`、`cargo test -p whcode-app automation`、资源测量脚本；
  命令或阈值失效即触发复审。

## 7. 回退

- 全部落在新增函数与 `serve_loop` 内的**开关式**接线：`AUTOMATION_TICK_INTERVAL` 常量化并向 `None`
  （关闭派发）即回到“仅状态机＋只读视图”，不影响 HTTP turn 与事件广播既有路径。
- 契约拆分保留 `run_due` 同步原语，回退时无需回改测试以外的调用方。

## 8. 与公理的对应

- `COH-` 相对无新增不可判定项；对应公理：形式主义（矛盾先行）、正负和解（自主 turn 的代价＝
  后台算力与审批阻塞，承担者＝用户配置）、三重时间（来源：Reactor/ADR-058；现在：本档案；
  将来失效：见 §6）、0 信任（不假成功，失败结构化）。