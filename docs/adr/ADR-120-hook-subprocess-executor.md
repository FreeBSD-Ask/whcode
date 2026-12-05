# ADR-120：Hook 真实子进程执行器（受限执行＋事件审计）

- **状态**：已批准（2026-12-05，用户批准 ADR-120 与实现；语义依据 ADR-114 信任门、ADR-070 命令处置）
- **关联**：ADR-070（shell 工具与执行威胁模型）、ADR-114（Hook 生命周期与信任：默认拒绝、显式信任、立即撤销）、
  ADR-058（turn 执行模型与并发）、ADR-104／105（T449 技能、Hook 与外部导入）、FR-820；
  `docs/hooks-runtime-contract.md`
- **上游依据**：`whcode_app::hooks::HookRegistry::run_ready`（已只把“已信任且匹配”的 Hook 交给注入执行器
  `F: FnMut(&HookDefinition) -> Result<(), String>`，未信任永不执行、失败隔离、注册序）；本 ADR 是把该
  执行器落地为**真实受限子进程**的设计与威胁模型

## 1. 问题

T449 的 Hook 面已落地：配置加载、信任门（默认拒绝＋显式信任＋指纹持久化）、`run_ready` 执行入口（只跑
已信任且匹配的 Hook、失败隔离）、CUI `hook trust/revoke`、GUI 信任审批面板。唯一缺口是 **真实子进程执行器
接线与审计**——`run_ready` 的 `F` 当前无生产实现，到期/触发的 Hook 命令不会真正作为子进程运行，也不产生
执行审计。

这与既有 shell 工具（ADR-070，模型可执行命令）同属“任意命令执行”威胁面，但 Hook 的新特征是**自动化执行**
（事件触发，无逐次人工确认），需独立威胁模型。

## 2. 威胁模型

- **资产**：本地工作区文件、用户凭据与环境、模型与工具调用的完整性、审计可追溯性。
- **对手与场景**：
  1. *克隆仓库携带恶意 `.whcode/hooks.json`*：被 ADR-114 信任门化解——配置加载即未信任，必须显式信任（看命令）
     才进入 `ready`；`run_ready` 只跑 `ready`，未信任永不执行。
  2. *已信任 Hook 的命令本身恶意或越权*：属用户显式信任决策（信任面板展示命令）；执行面沿用 ADR-070 的命令
     处置（工作目录限定、输出/时长受限），不放大为用户未做的授权。
  3. *自动执行放大*：Hook 在每次事件自动触发，无逐次确认。缓解：仅对**已信任** Hook 自动执行；执行受限
     （超时、输出上限、环境脱敏）；每次执行落审计（`hook:<id>` run），可事后追溯与撤销信任。
  4. *凭据泄漏*：Hook 子进程环境不得继承含密钥的变量；输出（可能含敏感）只进结构化报告并限长，不写日志/
     事件正文（追踪 `redacted`）。
  5. *资源耗尽*：每个 Hook 执行有超时与输出上限；并发执行数受全局有界执行器约束（ADR-106／NFR-223），不在
     事件循环里同步阻塞（ADR-058 的 Active Object 形态）。
- **失效条件（不夸大）**：用户显式信任一个恶意命令即绕过对手 1/2（属用户授权，非工具缺陷）；不在本 ADR 承诺
  沙箱级隔离（沿用 ADR-070 既定边界）。

## 3. 决策

1. **新增 `whcode_app::hooks::SubprocessHookExecutor`**（或等价的受限执行器）：实现 `run_ready` 的 `F` 契约，
   把 `HookDefinition.command` 作为受限子进程运行——
   - **工作目录**：限定为工作区根（不逃逸，沿用 ADR-070 路径纪律）；
   - **环境**：最小白名单（PATH 等），**剔除**含密钥的环境变量（凭据不落子进程）；
   - **超时与输出**：有超时（默认与 shell 工具同口径）、stdout/stderr 捕获并限长，超限截断并记；
   - **退出码**：非零退出＝`Failed`（进 `HookRunReport.failed`，失败隔离、不中断后续 Hook）；
   - **并发**：执行交全局有界执行器，不在事件循环/turn 线程同步阻塞。
2. **执行审计**：每次执行写 `hook:<id>` 审计（事件类型、退出码类别、截断标志、时长——**不记命令正文与输出
   正文**，沿用 ADR-114 指纹/脱敏口径），与信任审计（`permission_change`）同表可溯。
3. **接线点**：装配根在 serve/turn 的事件分派处，把 `SubprocessHookExecutor` 注入 `run_ready`；未注入执行器
   时 `run_ready` 的 `ran` 为空（不伪造执行）。
4. **不改变信任语义**：执行面只读 `ready` 集合，默认拒绝、显式信任、立即撤销（ADR-114）不变；撤销后下一次
   `run_ready` 不再包含该 Hook。

## 4. 后果

- **正面**：Hook 从“只信任不执行”变为“受信任即真实受限执行＋审计”，闭合 T449 最后缺口；信号链完整
  （触发→信任判定→受限执行→审计→报告）。
- **负面**：引入自动命令执行面（承担者＝显式信任 Hook 的用户）；每次执行有子进程与资源成本（受超时/上限/并发
  约束）；审计面增大（仅元数据，不含正文）。
- **不承担**：沙箱级隔离、跨用户/跨机安全（沿用 ADR-070 边界）。

## 5. 替代方案

- **永久不执行（仅信任登记）**：拒绝——T449 明确要“执行面默认拒绝、显式信任、可撤销”，不执行则信任无意义。
- **在事件循环内同步执行**：拒绝——阻塞唯一循环，违反 ADR-058/§1.1.7。
- **继承完整环境＋无超时**：拒绝——违反凭据不泄漏（§1.2）与资源有界（NFR-215）。

## 6. 已知限制与失效条件

- 命令注入面集中在 `command` 字符串解析：与 ADR-070 同口径（shell 词法），不在此新造解析器。
- 自动执行的审批体验（是否给自动 Hook 一个“默认拒绝且不阻塞”档位）列为 ADR-119 失效条件复审项，若实现后
  频繁阻塞即另立 ADR 修订。
- **复审触发（绑定命令）**：`cargo test -p whcode-app hooks`、`cargo test -p whcode-bin`（Hook 执行用例）、
  `code-scanning`（命令执行面告警）；命令或威胁模型失效即触发复审。

## 7. 实现进度与剩余接线（2026-12-05）

- **已实现**：`run_hook_subprocess`（受限子进程＋审计）、`run_hooks_for_event`（加载→恢复信任→
  `run_ready` 只跑已信任且匹配→执行）、CUI `whcode hook run <event>`（surface `hook.run`）；app 2 用例、
  bin 1 用例，clippy／layering／docs-style 全绿。**`pre_tool`／`post_tool` 自动分派**已接入
  `turn.rs::run_turn_inner`（每次工具调用前后；有界子进程、失败不中断 turn；无配置即空操作；
  turn 在 Active Object 上不阻塞 Reactor）。
- **已实现**：`run_hook_subprocess`（受限子进程＋审计）、`run_hooks_for_event`（加载→恢复信任→
  `run_ready` 只跑已信任且匹配→执行）、CUI `whcode hook run <event>`（surface `hook.run`）；app 2 用例、
  bin 1 用例，clippy／layering／docs-style 全绿。**`pre_tool`／`post_tool` 自动分派**已接入
  `turn.rs::run_turn_inner`（每次工具调用前后；有界子进程、失败不中断 turn；无配置即空操作；
  turn 在 Active Object 上不阻塞 Reactor）。
- **已实现（事件生命周期自动分派，2026-12-05）**：`session_start`／`session_end` 自动分派。
  - **触发点＝会话创建/归档路由**：所有前端（Web `whcode-web`、CUI `cui_dispatch`）的会话创建与归档
    都经同一应用门面 `execute_command(SessionNew|SessionArchive)`；在其**调用点成功后**调用新增的
    `whcode_app::hooks::dispatch_session_lifecycle(workspace, conn, actor, event)`。`/api/sessions/new`
    成功→`session_start`；`/api/sessions/archive`（`archived=true`）成功→`session_end`（取消归档
    `archived=false` 不触发）。**“每会话一次”天然满足**：路由是创建/归档的唯一入口，命中一次即一次，
    无需额外幂等标记。
  - **workspace 来源**：`workspace_root` 由装配根在各调用点注入（Web 经 `handle_request_with_llm` 参数、
    CUI 经 `open_db(workspace, …)`）；`None` 即跳过（不伪造执行，与 turn 级同口径）。
  - **失败隔离**：`dispatch_session_lifecycle` 不返回 `Result`——配置/信任/执行错误一律降级为限长
    非敏感日志（`eprintln`，事件名静态、不含命令正文/输出/凭据/会话标识），**不**中断或回滚会话
    创建/归档。无配置即空操作。
  - **Reactor 占用（有界、已记录取舍）**：会话创建/归档在 serve 同步路径（Reactor 线程）处理，
    `dispatch_session_lifecycle` 在其上同步运行受限子进程，最长 `HOOK_RUN_TIMEOUT_SECS`（15 s）。该
    窗口内 Reactor 对触库请求回 `503 busy`（静态资产照常），与 turn 持锁回 503 的既有容忍一致；
    会话创建/归档是离散低频用户操作。真正异步（io_gate worker 派发，不占 Reactor）登记为复用项，
    若多客户端下会话生命周期期间的响应度实测不达标即启用（设计点 2 保留）。
  - **能力**：`run_hooks_for_event` 需 `HookTrustRead`；接线用携带该能力的 actor。缺能力即失败隔离
    降级（不伪造执行）。
  - **测试**：app 1（`dispatch_session_lifecycle` 失败隔离＋无配置空操作）、CUI 2（创建→`session_start`
    执行审计；归档→`session_end` 执行审计、取消归档不触发）、serve 1（Web 创建路由→`session_start`
    执行审计）、bin `store_source` 1（GUI／TUI 共用的 `TuiCommandExecutor` 创建→`session_start`
    执行审计）。审计以 `id LIKE 'A-hook-run-%'` 与信任审计（`A-hook-trust-*`）区分。app 411、web 98、
    bin 186，clippy／layering／layout／docs-style／adr-limits／counts／eol 全绿。
  - **GUI／TUI 接线（2026-12-05 续）**：GUI（iced）与 TUI 的会话创建/归档都经装配根注入的
    `TuiCommandExecutor::execute`（持 `Arc<Mutex<Connection>>` 与注入的 `workspace`），在其
    `execute_command(SessionNew|SessionArchive)` **实际执行成功（`CommandOutcome::Session`，非预览）后**
    调 `dispatch_session_lifecycle`，与 Web／CUI 同口径（失败隔离、不中断命令结果）。至此四个前端
    （Web／CUI／TUI／GUI）的会话生命周期 Hook 分派齐备。
- **剩余（登记不排期）**：
  1. **异步派发（不占调用线程/Reactor）**：现会话创建/归档的生命周期 Hook 在调用线程同步运行受限
     子进程（最长 15 s）——Web/CUI 在 Reactor 线程（触库回 503，与 turn 同口径），GUI/TUI 在命令线程
     （即 UI 线程，会话创建/归档为离散低频用户操作）。真正异步（io_gate worker 派发、不占调用线程）
     为复用项：多客户端 Reactor 响应度或 GUI 会话生命周期期间的 UI 流畅度实测不达标时启用。