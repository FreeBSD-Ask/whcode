# ADR-111：后台子代理与工作流编排 v2（有界后台、join 与看门狗）

- **状态**：已批准（2026-12-03，用户指令“继续 G4”；在 ADR-106 并发优先与任务书 v4
  TB-09 的 FR-819 范围内，修订 ADR-052 的同步 v1 语义）
- **关联**：ADR-052（子代理编排 v1，同步嵌套）、ADR-106（并发优先）、ADR-015（并发设计
  先行）、ADR-001／018（单写者）、ADR-042（连接线程预算）；FR-819／T448／Check 520；
  `docs/guides/performance-and-concurrency.md`、`docs/analysis/subagent-orchestration-2026-12-03.md`
- **上游依据**：结构化并发（Carpenter 等）；Rust `std::thread::scope` 与
  `std::sync::atomic` 官方文档；Herlihy & Shavit《The Art of Multiprocessor Programming》；
  ADR-106 的“共享有界执行器＋按任务批次并行”与“串行须给出理由”

## 1. 问题

ADR-052 v1 的子代理是**同步嵌套 turn**：父 turn 在调用点阻塞到子 turn 结束。与 ZCode 4.0
对齐需要“后台可 join、超时终止、取消与失败传播、声明式步骤与并发上限”（FR-819）。直接
把子 turn 放进线程池会触碰两条既有硬约束：

1. **单写者**（ADR-001／018）：DuckDB 写只经 store 写者服务；多线程各自写事件会破坏
   事件序与幂等；
2. **每会话不得新增常驻线程**（NFR-211）：不能为每个会话或每个子代理常驻线程。

因此不能把 v1 的 `run_turn` 原样搬到后台线程；需要先定义可判定的编排状态机与有界调度
语义，再分批接线。

## 2. 决策

1. **编排状态机**（`whcode-app::subagents`）：任务阶段为
   `queued → running → completed／failed／timed_out／cancelled`，终态不可回退。
   `spawn` 立即返回，父 turn 在边界调用 `join` 取已终结结果；结果按**提交顺序**返回，
   完成顺序不影响输出顺序。
2. **有界上限**：每会话在途任务 ≤ **2**（ADR-052 既有硬上限）；累计任务 ≤ **16**；
   递归深度 1（子代理不得再 spawn）；全局并发仍受 ADR-106 有界执行器约束，不新建
   常驻线程。满载返回 `backpressure`，不丢弃、不静默扩容。
3. **单写者保持（2026-12-05 修订·子会话落表策略）**：子代理步骤不向**父会话**直接写库（避免与父
   turn 交错破坏事件序）。子 turn 落在**独立子会话** `subagent:<parent>:<id>`（派生 id，
   父侧据 parent＋子代理 id 找回产出，不另存列）——单写者经连接锁保持（复用 ADR-119 自动化
   派发的 turn-worker 形态：`Arc<Mutex<Connection>>`，在途受 ADR-106 有界执行器约束）。子 turn
   的**结果与事件**由该独立会话承载；父 turn 在 join 点据完成结果落 orchestrator 终态（按提交序，
   与 ADR-052 “父会话落表、request_id 关联”一致）。需要并行执行的只允许**无共享写者的纯计算／
   纯网络读取**，经 `run_bounded` 提交。
   > 修订说明：§2.3 原文“子 turn 的结果与事件由父 turn 在 join 点落表”有两种实现——(a) 同会话
   > 镜像：子 turn 不写库、父 turn join 时把子事件镜像进父会话，需为 `run_turn` 引入事件汇
   > （sink）抽象（含 seq 顺序，不可逆面，大改）；(b) 子会话：子 turn 写独立子会话（本修订采
   > 择）。两者都满足“有界／join／失败传播／单写者”核心；(b) 复用已批准的 ADR-119 派发基础设施，
   > 不改核心 turn 循环的事件/seq 路径，最快交付真实后台子代理，故选择 (b)。失效条件：若真实
   > 任务统计显示父会话需在同一时间线内联展示子代理产出，回到 (a) 并补事件汇设计。
4. **看门狗**：每个 `running` 任务持有绝对截止时间（默认 120 000 ms，可配置且有上限）；
   `tick(now)` 将到期任务置 `timed_out` 并发出取消标记；父 turn 不因超时中断。
5. **取消**：共享 `AtomicBool` 取消标记，任务在步骤边界检查；`cancel_all` 将未终结任务
   置 `cancelled`；取消与超时都是结构化结果，不吞错。
6. **失败传播**：子代理失败为 `SubagentFailure { code, message }` 结构化结果，父 turn
   收到失败结果后继续（与 v1 同口径）；不无限重试。
7. **声明式工作流**：工作流步骤先以数据描述（id／依赖／深度／超时），编排器按依赖顺序
   调度；无依赖且无共享写者的步骤可并行，有依赖或写库的步骤串行。首批只交付状态机、
   调度与测试；turn 循环接线、事件镜像与 UI 徽标另批完成并单独取证。
8. **默认可见**：编排状态经既有 `SubagentState` 面板读取；新增阶段先映射到
   `running／ok／failed` 之外时须扩展稳定码，不静默改名。

## 3. 正负和解

- **正面**：后台语义与 join 使父 turn 不必阻塞在子任务上；看门狗与取消有确定边界；
  单写者与无每会话线程的约束不被破坏；状态机可纯内存测试，证据可复现。
- **负面**：首批交付不含真实后台 turn 接线，功能仍为“可编排的骨架”；并行面受限，
  写库相关步骤仍串行；超时值是启发式（需按真实任务分布复审）。
- **承担者**：whcode-app 维护者（接线与上限）、用户（token 成本与等待时间）。
- **和解理由**：以状态机先冻结语义，避免“先开线程再补语义”造成不可逆的事件序问题；
  ADR-106 允许对共享写者面给出串行理由，本 ADR 将理由固化为“子会话承载子 turn、父 turn
  join 点据结果落 orchestrator 终态”。
- **2026-12-05 落地（子会话派发原语）**：`dispatch_subagent_turn`／`ensure_subagent_session`／
  `subagent_result_from_outcome`（复用 ADR-119 自动化 turn-worker，子 turn 写独立子会话
  `subagent:<parent>:<id>`，单写者经连接锁保持）+ e2e `subagent_turn_dispatches_in_subsession_and_completes`
  （stub LLM 完成整轮→槽位归还→`complete`→`join` 取终态→子会话承载 turn 事件），app 5／bin 187
  全绿。**剩余（登记不排期）**：serve-loop 编排驱动（orchestrator 状态接入循环）、父 turn 经工具
  触发 `spawn`、事件镜像与 UI 颜色／模型徽标；派发原语标记 `#[allow(dead_code)]` 待接入。
- **2026-12-06 落地（serve-loop 编排驱动＋父 turn 工具触发，ADR-111 §2.2/§2.3）**：把 ADR-052 v1
  同步嵌套 `handle_spawn_subagent` 替换为后台＋子会话——父 turn 遇 `spawn_subagent` 不再内联跑子
  turn，只登记 `SubagentSpawn` 派发意图（写 `ToolCallStarted`，面板“运行中”）写入
  `TurnOutcome::subagent_spawns`；`drain_turn_pending` 经通道把意图送 serve 循环，循环占
  `active_turns` 槽位派发到子会话（**连接锁安全**：建子会话与跑子 turn 都在工作线程内经锁完成，
  调用方不触库、不与循环 `conn_guard` 死锁），join 已结束 worker 后经 `finalize_subagent_completion`
  把父会话 spawn 标记升级为 `ToolCallFinished`（state=completed/failed，join 点落表，面板按
  `tool_call_id` 配对）。`dispatch_subagent_turn` 去掉 `#[allow(dead_code)]`，新增 e2e
  `subagent_turn_dispatches_in_subsession_and_completes`（异步 worker 派发→子会话承载 turn 事件）+
  `finalize_subagent_completion_writes_paired_terminal_to_parent`（终态落父会话、面板映射 Ok）。
  app 411／bin 188、clippy `-D warnings`、fmt、layering 全绿。T448 父 turn 后台子代理接线收口；
  **剩余（登记不排期）**：事件镜像（子代理产出内联回父会话时间线，ADR-111 §2.3 (a) 方案）、
  UI 颜色／模型徽标；模型经工具触发 `spawn` 现为真实后台链路。
- **2026-12-07 修正（工具暴露）**：上条“模型经工具触发 `spawn` 现为真实后台链路”不成立——
  `spawn_subagent` 当时未进入任何注册表（默认九件无此项），模型看不到、不可触发（ADR-122 复核
  指出）。现补 `whcode-tools::SpawnSubagent` 描述符与 `registry_with_turn_tools(..., subagents)`
  开关：只有会消费 `TurnOutcome::subagent_spawns` 的 serve 装配置 `true`（`ServeLlm::with_subagents`），
  Web 同步 turn、CUI／GUI／TUI 保持 `false`（不暴露，避免无人派发的悬空卡片）。Web 在
  `handle_request_with_llm` 内显式把上下文降为 `subagents: false`（其同步 turn 不经过 serve 派发）。
  测试：tools 注册表开关（10／9 件）、workspace 全绿。

## 4. 已知限制与失效条件

- 本 ADR 不改变验收平台、FreeBSD 硬门禁与 NetBSD 周证据口径。
- 子会话派发原语（`dispatch_subagent_turn` 等）与 e2e 已落地取证；serve-loop 编排驱动、父 turn
  经工具触发 `spawn`、事件镜像与 UI 颜色／模型徽标仍待接入。`Check 520` 在 serve-loop 驱动与
  实测前保持部分 `wired`，不得以状态机单测＋派发原语冒充完整端到端。
- **2026-12-06 更新**：serve-loop 编排驱动与父 turn 经工具触发 `spawn` 已落地（见 §3 落地）；
  `Check 520` 的“serve-loop 驱动与父 turn 触发”部分转为 `wired`（真实后台派发＋子会话单写者＋
  join 点终态落父会话，e2e 取证）。**仍待接入**：事件镜像（子代理产出内联回父会话时间线）与
  UI 颜色／模型徽标——这两项未落地前 `Check 520` 不得整体勾 `wired`。
- 看门狗默认 120 s 为当前和解；若真实任务 p95 超过 90 s 或大量误杀，触发复审。
- 单写者约束若被后续 store 多写者设计取代（须新 ADR），本 ADR 的 join 点落表条款失效。

## 5. 复审触发

1. `cargo test -p whcode-app subagents` 与 `w` 批次测试随批执行；失败即复审。
2. 真实会话统计连续两个批次零调用或子代理失败率 > 50%（ADR-052 退出条件）⇒ 裁剪评估。
3. 看门狗超时率 > 10%（真实任务样本）⇒ 复审默认值与取消语义。
4. 任务书或 ADR-106 的并发上限变化 ⇒ 同步修订本 ADR 的 2／16／深度与执行器条款。

## 6. 实施摘要

- 新增 `crates/whcode-app/src/subagents.rs`：状态机、上限、看门狗、取消与 join 顺序；
  并发档案见 `docs/analysis/subagent-orchestration-2026-12-03.md`。
- 不改 `FrontendCommand` 与投影冻结面；后续接线只新增字段／变体。