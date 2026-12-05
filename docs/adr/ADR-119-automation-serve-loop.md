# ADR-119：自动化 serve 循环接线（Reactor timer 事件＋Active Object 后台 turn）

- **状态**：已批准（2026-12-05，用户批准 ADR-119 与“完整接线”实施；语义依据为 ADR-117）
- **关联**：ADR-117（到期动作＝提示 turn，已批准语义）、ADR-058（turn 执行模型与单循环
  Reactor＋turn-worker 槽位）、ADR-106（并发优先与有界执行器）、ADR-114（Hook 信任）、
  ADR-096（stop 信号）、T450／FR-821／Check 522；并发档案
  `docs/analysis/automation-serve-loop-2026-12-05.md`（NFR-216）
- **上游依据**：Douglas C. Schmidt《Reactor: An Object Behavioral Pattern for Demultiplexing and
  Dispatching Handles for Synchronous Events》（1995, PLoP；
  `https://www.dre.vanderbilt.edu/~schmidt/PDF/Reactor.pdf`）——单线程事件循环整合 I/O 与
  timer 事件；长耗时操作交给 Active Object，不阻塞 reactor

## 1. 问题

T450 的调度状态机、持久化、`run_due` 与只读视图（CUI／Web／GUI）已落地，但**周期驱动调用方
（`Command::Serve`）未接线**：`automation::run_due` 只在测试里被调用，生产 serve 中定时任务
永不到期。三个结构性矛盾：

1. `run_due` 的 `execute` 回调**同步**返回 `RunOutcome`，而后台 LLM turn 是**异步**（Active Object，
   耗时远超一次 tick）；在回调里同步跑 turn 会阻塞唯一 Reactor 循环（文献禁止）。
2. `AutomationTaskSpec` 无会话目标，“提示 turn”需要落到某个会话，且**重复投递不得重复建会话**。
3. `RunOutcome` 只有成功／失败两态；不真实投递的 tick 会假成功或假失败，违反信号链完备
   （`docs/guides/signal-chain-completeness.md`）。

## 2. 决策

1. **契约拆分（`whcode_app::automation`）**：新增 `claim_due(conn, now_ms, idle)`——加载→`tick`→
   **立即持久化推进 `last_slot`**（认领即消费，跨重启不重复）但**不 complete**；与
   `complete_due(conn, task_id, outcome)`——按结果推进 `attempts`（成功清零、失败累计、达上限
   停用）并持久化。保留既有同步 `run_due` 供测试与同步调用方，二者共用底层限界与幂等键。
2. **会话幂等**：会话 id 由任务 id 派生 `automation:<task_id>`；派发前“找或建”（已存在复用、
   否则建一次），同一任务多次投递落在同一会话（满足“重复投递不重复建会话”），建会话走 store
   既有原语并审计。
3. **serve 循环 timer 事件**：在 `serve_loop` 内、`conn` 空闲且 `active_turns < MAX_ACTIVE_TURNS`
   时，按 `AUTOMATION_TICK_INTERVAL`（默认 60 s）节流调用 `claim_due`；`idle` 入参＝
   `active_turns == 0`（`idle_only` 任务仅无活跃 turn 时触发，忙碌不轮询）。
4. **Active Object 派发**：对每个认领槽（提示非空才算动作；空提示认领留痕、不伪造），构造后台
   `TurnRequest` 并 spawn `turn-worker`（复用既有形态但**无 HTTP 回复客户端**），占用与 HTTP
   turn 同一 `active_turns` 上界；worker 只运行 turn 并写事件，事件经既有 `poll_events` 异步广播。
5. **异步完成**：worker 完成后经完成通道把 `RunOutcome` 回送循环，循环在连接空闲时
   `complete_due` 落库；worker panic／通道断开按 `Failed` 收敛（结构化失败，不假成功）。
6. **有界与取消**：唤醒预算 ≤4（既有）、后台 worker ≤ `MAX_ACTIVE_TURNS`、单循环线程不变、
   零常驻线程；`shutdown` 置位即停派发，在途 worker 收敛时 join（`JoinHandle` RAII）；turn
   超时与审批闸门等待均有界，超时→`Failed`。

## 3. 后果

- **正面**：定时任务从“状态机＋只读视图”变为真实调度；信号链闭合（认领→投递→事件→完成→
  落库）；复用既有 Reactor＋Active Object 模型，无新增常驻线程。
- **负面**：serve 循环多一处触库点（每 `AUTOMATION_TICK_INTERVAL` 一次，有界）；自动 turn 会
  消耗模型算力与后台线程（瞬时、受槽位约束）；自动 turn 若触发需审批的工具，将受审批等待
  超时（→`Failed`）约束。
- **承担者**：配置任务并启用的用户；默认无任务即零开销。

## 4. 替代方案

- **在回调里同步跑 turn**：拒绝——阻塞唯一 Reactor，违反文献与 Check 522“空闲不轮询／不阻塞”。
- **独立常驻调度线程**：拒绝——违反 NFR-211“生产路径零新增线程”与 NFR-223“禁止每会话常驻线程”。
- **乐观假成功（不真实投递）**：拒绝——违反信号链完备，制造假信号。

## 5. 已知限制与失效条件

- 自动 turn 的审批策略若频繁阻塞（超时→失败），需复审是否给自动 turn 单列“默认拒绝且不阻塞”
  档位（后续 ADR 修订）。
- 若单循环线程因派发出现可测延迟抬升，复审是否把 dispatch 移出循环（仍不得新增常驻线程）。
- **复审触发**：`cargo test -p whcode-bin automation`、`cargo test -p whcode-app automation`
  或资源测量脚本失败／阈值变化即触发；`AUTOMATION_TICK_INTERVAL` 常量化关闭即回退到“仅只读视图”。

## 6. 批准记录

- 2026-12-05：用户批准 ADR-119 与“完整接线”实施（语义依据 ADR-117 已批准“到期动作＝提示
    turn”）。app 契约拆分 `claim_due`／`complete_due` 已落地并测试；serve 循环接线（Reactor
   timer 事件＋Active Object 后台 turn）随之实施。