# 建议书：ZCode 4.2.0 源码级深度研判与建议（005）

**日期**：2026-12-27 | **状态**：草案，待逐条批准 | **账本**：`specs/005-zcode420-source-deep-assessment/`

## 0. 摘要

一句话结论：上游 ZCode 4.2.0 在（协议分层、状态所有权、扩展模型、工程约束）四个层面有成熟做法，
本仓在（事件溯源审计、零 unsafe、四端原生、资源预算、门禁族）层面更强；本仓最大的短板是
**组件级设计系统、桌面外壳能力、工具安全矩阵、用量事实层、架构约束机器执行**，以及 **GUI 单文件过大**。
建议书给出 13 条建议（REC-001—013），全部待逐条批准；不含任何未登记差距。

五条最高优先级：

1. **REC-004 架构约束机器执行**：上游用 139 个模块的 registry（入口／依赖／layers／owner／文件行数上限）+
   `forbidCycles`／`forbidDeepImports`／`managedOnly` 做机器门禁；本仓只有分层测试与 xtask 门禁，
   缺模块级入口与文件行数上限。这是本仓工程纪律最值得补齐的一块，且成本低。
2. **REC-002 命令 ACK 与投影收敛**：上游把（命令接纳（ACK））与（投影状态）显式分离，topic 带 seq／
   revision，断线按 seq 恢复、gap 触发 resync；本仓已有事件溯源与投影，但缺命令级 ACK 与去重语义。
3. **REC-001 组件级设计系统**：上游 DESIGN.md 有角色化字号（text-ui-*）、圆角层级（xl→sm）、
   语义色族与组件契约；本仓有六套精确色值、间距与字号刻度、RTL 镜像（这些不弱），但缺角色层与
   圆角／层级／elevation 体系，GUI 与 Web 各自为政。
4. **REC-003 工具安全矩阵**：上游 bash 有 argv／flags／git 子命令级只读策略（数十个文件）、统一 patch
   解析；本仓已有 deferred 工具、plan、present、verify，但缺 argv 级命令白名单与统一 patch 应用器。
5. **REC-008 扩展进程与能力表（Rust 版）**：上游扩展宿主是全 App 唯一进程＋闭集能力表＋数据插槽，
   且明确（插槽不接受 HTML／SVG／样式）。本仓可用 Rust 进程＋能力枚举复刻该骨架，无需运行期 JS 沙箱，
   与 Rust-only 铁律兼容。

明确不做：运行期 JS 插件市场、Electron 桌面外壳、强制账户与云同步、外部遥测上报、音频输入、多窗口、
远程工作区运行扩展代码（理由与替代见 §6）。

## 1. 方法与证据

### 1.1 基线

上游 ZCode `4.2.0`，commit `82a618d4`（无 tag，取自 `package.json`，与 commit 一致性 `[待验证]`）；
本地只读副本 `local/zcode-src`。本仓为 17 个 Rust crate、DuckDB schema v52、24 类事件、约 22 万行。

### 1.2 覆盖口径（校准）

- **脚本层（全量）**：对 14916 个文本文件逐个解析出角色、行数、导出符号（代码）或标题（文档），
  产出 `local/zcode-audit/digest.tsv`；176 个批次清单覆盖全部路径且无重复；覆盖率核验脚本
  （`local/zcode-audit/verify-coverage.sh`）可判定重复、缺台账、缺行。
- **语义层（核心深读）**：域级档案深读核心机制文件；主会话对 turn 状态机、协议分层、产品能力地图、
  DESIGN.md、architecture-policy.yaml、扩展宿主等直接阅读原文，结论均有路径与行号。
- **残余**：未被语义深读的文件（测试、夹具、i18n 数据、生成物）在台账中标（结构化）；逐文件语义深读
  交子代理物理上限（单轮 12—27 分钟），已按 D-005-04 校准并在 §9 说明。

### 1.3 证据层级

代码／commit／测试 > 官方文档 > 复盘／博客 > 二手／AI。关键结论回到一手来源；无法核验标 `[待验证]`。
代理档案只作线索，不单独作结论依据。

### 1.4 未取得项

- 上游 CI 与测试未在本机运行（无上游凭据与 runner）；
- 上游云服务、账户、Coding／Team／Start Plan 行为无服务端证据；
- Electron 桌面外壳能力按代码与文档判定，未在本机运行桌面端验证；
- 本仓 Windows 11 amd64 目标的资源实测以 `artifacts/` 既有报告为准（`nfr-budget-report.json`）。

## 2. 上游全景

### 2.1 产品能力地图（三层运行边界）

`docs/product-capability-map.md` 把系统分为 Renderer／Host／CLI 三层，并给出**状态所有权表**：
Renderer 只拥有草稿、选择态、筛选、图表 range 与 UI 投影缓存；Host 拥有窗口级服务、凭证、远程连接、
进程监督、附件路由与平台 IO，**不拥有 conversation 正文**；CLI（runtime）拥有 Agent／Turn／CommandInbox／
ProductProjection／会话事件 journal／usage 权威事实。共享 UI、字段名或选项来源不代表共享草稿与提交副作用。

### 2.2 架构治理（机器执行）

`architecture-policy.yaml`（2739 行）：139 个 managed 模块，每个声明 roots、requires（依赖边）、
publicEntrypoints、layers（contract／domain／app／adapters）、owner；`global` 约束 `maxFileLines: 800`、
`maxContractLines: 300`、`maxPublicMethods: 12`、`forbidCycles: true`、`forbidDeepImports: true`、
`managedOnly: true`；`exceptions` 为未受管新文件登记带 reason（111 条）。`AGENTS.md` 规定先改 spec 再
实现、架构检查通过才改目标模块、App 业务单测退役、E2E／浏览器验收／工程门禁优先。

### 2.3 Agent 核心与 turn 状态机

`apps/zcode-cli/packages/core/src/agent/turn-state.ts`（266 行）与 `turn-machine.ts`（344 行）：
10 阶段状态机（Idle→ProcessingInput→AwaitingModelResponse→Streaming→SchedulingTools→ExecutingTools→
AggregatingResults→AwaitingPermission→Completing→Error），`canTransitionTo` 显式迁移表，非法迁移抛
`recoverable` 错误；工具调度含 parallelGroups／dependencies；权限决策四态
（allow／deny／escalate／modify）；结果类型含 cancelled、`error_max_turns`、`error_max_budget`、
`error_during_execution`、`error_max_tool_calls`；`pendingInputs` 为 steer 有界队列。

### 2.4 工具运行时与安全

`core/src/tool/`：registry、deferred-call（延迟暴露工具 schema）、scheduler、executor（permission-flow、
batch-runner、background-tasks、call-runner）、bash 只读策略拆分为 argv／flags／git 子命令／多词命令
系列（约 40 个文件）、patch-parser／patch-apply（统一 diff）、levenshtein、path-policy、
input-normalization、result-persistence-format。`maxFileLines` 与 deferred schema 呼应 004 的
z.B.012／z.B.011 面。

### 2.5 LLM 供应商层

`packages/provider`（26 文件）：account-provider-resolution／service／state、registry、registry-service、
resolver、config-overlay、effective-model-selection、sources；`shared/src/model-config.ts`、
`model-execution.ts`、`model-selection.ts` 定义模型目录、模态、reasoning、tool call 与上下文／输出预算；
协议含 Anthropic、OpenAI chat、OpenAI Responses（`tool_continuation`）、OpenRouter reasoning、
Google。usage 由 `model_usage`／`turn_usage`／`tool_usage` 三表承载，经 `usage/stats` 协议给 Host 与 Renderer，
**不是计费账本**。

### 2.6 通信协议（三层）

`docs/architecture/communication-protocol-layers.md`：第 1 层通道（MessagePort／stdio／WebSocket／Electron IPC／
UtilityProcess postMessage），第 2 层信封（@zcode/rpc 的 call／response／listen、NDJSON JSON envelope、Typed IPC），
第 3 层内容（V4 对话协议、Service API、Host 控制消息）。`message-flow.md` 明确：UI 只经
`agentConversationTransport`→Host→workspaceKey 对应的 zcode-cli；CLI 的 command inbox 裁决（validate／CAS）→
ACK→core 执行→events→ProductProjection 更新→snapshot／delta→UI；**ACK 与 projection 两条语义，UI 以后者收敛**。
桌面 `desktop-continuous` 与手机 `web-remote-replayable` 消费同一 CLI 投影但恢复语义不能互相扩散。

### 2.7 UI 设计系统与四端

`DESIGN.md`（677 行）：`text-ui-*` 七级角色化字号（xl 18／lg 16／base 14／caption 13／sm 12／xs 10／2xs 9，
默认 14px，随 `--ui-font-size` 缩放，禁止改 html 字号）；圆角层级（布局区不计层，首个圆角容器 rounded-xl，
逐级 lg→md→sm，basic controls 按最近父级降一级，dialog 2xl、菜单 lg、预览 xl、pill 专属 rounded-full）；
语义色族（brand／icon／accent／surface 系／card 系／popover／menu／input／text 三级／border 系／feedback 系）＋
git status／mention 专门色；elevation 四档（base 无阴影、surface 边框、overlay shadow-md、composer status
`--shadow-status-panel`）；motion 克制；extension slots 契约（扩展只提供数据，壳层渲染全部样式，白名单图标）。
四端：desktop（Electron）、web（React）、mobile（远控）、cli（TUI 字符网格）。组件库在 `packages/ui/src/components/ui/`。

### 2.8 扩展面

`docs/plugins/extension-host.md`（1741 行）：全 App 唯一扩展进程（utilityProcess，照抄 cron scheduler 进程
管理）；扩展＝插件清单 `extension` 键声明的组件；插槽只提供数据；能力表为闭集（表里没有就不存在）；
扩展视图为侧栏标签页；阶段 P1—P5、宿主能力 H1—H12（H13 不做）。**明确不做什么**：不按插件隔离进程、不支持多窗口、
CLI 与 Renderer 不直连扩展进程、不支持远程工作区运行扩展代码、Web／手机远控无插槽、插槽不接受 HTML／SVG／样式。
MCP Apps 有严格字节与时限（`MCP_APPS_*_MAX_BYTES`、`TIMEOUT_MS`）。

### 2.9 产品与周边

`docs/` 约 250 篇主题式文档＋约 50 子目录；`docs/adr/` 仅 4 篇（商店化相关）。周边含：插件商店与发布、Bot／飞书流、
手机远控、远程（SSH／WSL／Docker）、Office 预览（PDF／DOCX／XLSX 只读）、Computer Use（macOS beta、
显式 opt-in、fail closed）、反馈、用量图表、资源管理器、周末横幅、rewards。`CONTEXT.md` 为插件商店领域词汇
唯一裁决；`AGENTS.md` 与 `DESIGN.md` 为开工必读。

## 3. 本仓现状

- **架构**：17 个 crate，`whcode-domain`←`whcode-platform`←`whcode-app`←`whcode-store`／前端；前端不触库；
  `whcode-bin` 为装配根；`whcode-dev` 为构建前置与门禁工具（不依赖内部 crate、不链 DuckDB）。
- **持久化**：DuckDB 单文件，schema v52，约 30 张表／视图；事件溯源（24 类 `EventKind`）＋投影视图
  （`events_v`／`tasks_v`／`session_overview_v`）；`TurnStarted`／`TurnFinished` 成对提交，缺失即按
  interrupted 判定；`approval_rules`、`hook_trust`、`checkpoints`、`file_preimages`、`usage_anchor`、
  `context_windows`、`automation_tasks`、`webhook_deliveries`。
- **LLM**：`whcode-llm`（provider、stream、retry、metering、correlation、trace、transport_events）；
  测试模型 SenseNova 6.8 Flash Lite。
- **MCP**：`whcode-mcp`（config、manager、protocol、session、trust）。
- **UI**：GUI `whcode-gui`（iced 原生；`lib.rs` 17176 行、`palette.rs` 936、`main_window.rs` 240、
  `surface_map.rs` 290）；TUI `whcode-tui`（7611 行）；Web `whcode-web`（10419 行，服务端直出＋原生 ESM）；
  CUI `whcode-cui`；i18n 16 套语言＋PO 派生；六套主题精确色值。
- **门禁**：`whcode-xtask` 子命令族（counts／traceability／coherence／knowing-first／docs-style／eol／
  i18n-po／frontend-budget／workflows／check-actions／code-scanning／toolchain-llvm-only／measure-resources
  等）；tests 五套（contract 13、integration 15、stability 6、crash 1＋crate 内单测）。
- **资源**：ADR-027 GUI 预算（空闲 1200×800：RSS≤96MB、线程≤24、句柄≤256、CPU≤0.2% 单核）；Web 预算
  JS≤50KB／CSS≤20KB（gzip）／DOM≤2000。
- **对齐账本**：004 143 面矩阵（A—P 域）；ZA-001—015 已收口，ZA-016—040 待实施；处置建议 123 面已批准、
  20 面补入已批准。

## 4. 对照研判

### 4.1 本仓结构性优势（证据）

1. **事件溯源＋成对提交**：24 类事件＋`TurnStarted`/`TurnFinished` 配对，缺失即 interrupted，审计粒度优于
   上游规范化关系表（session/message/part）。
2. **零 unsafe**：workspace lints `unsafe_code = "forbid"`，含 build.rs 与测试；上游为 TypeScript 无此约束。
3. **四端原生与预算**：iced GUI＋服务端直出 Web＋TUI＋CUI，前端预算与资源预算是机器门禁；上游 Electron 外壳
   无同等资源预算约束。
4. **i18n 与 RTL**：16 套语言＋RTL 四端镜像（CUI／TUI／GUI／Web）有逻辑属性与真浏览器验收；上游以英文为主。
5. **门禁族**：公理（COH-）、融洽性（M⊨γ）、知难行易、追溯、文风、EOL、i18n 同步、Code Scanning、
   LLVM-only 工具链判定；上游架构检查较粗（模块 registry＋knip）。
6. **平台纪律**：Windows 11 amd64 gnullvm 唯一验收＋FreeBSD 证据＋ARM64 构建；上游三平台但无同等验收收敛。

### 4.2 本仓结构性风险（证据）

1. **GUI 单文件过大**：`whcode-gui/src/lib.rs` 17176 行，维护与测试成本高；`main_window.rs` 仅 240 行，
   说明大量逻辑未在模块边界内。
2. **缺组件级设计系统**：有精确色值、间距／字号刻度、RTL，但无角色化字号表、圆角层级、elevation 与
   语义色族；GUI 与 Web 各自硬编码，主题 token 只在 domain 冻结色值。
3. **命令 ACK 与去缺语义**：投影模型已强，但命令级 ACK（接纳／拒绝／过期／重复）与幂等去重未在事件层
   显式建模；上游有 `session_creation_commands` 类似面。
4. **工具安全矩阵**：缺 argv／flags／git 子命令级只读白名单；patch 应用分散于 edit-file（本仓
   `whcode-tools` 有 patch 但需与上游统一语义）。
5. **用量事实层**：有 `usage_anchor`、`context_windows`，但缺 model／turn／tool 三表分离与本地用量仪表盘；
   上游三表 30 天保留＋聚合。
6. **架构约束粒度**：分层测试覆盖 crate 依赖方向，但无模块级 publicEntrypoints、owner、文件行数上限；
   上游有 139 模块 registry。
7. **E2E 分层**：tests 以单元／契约为主，缺会话／工具／审批／恢复的端到端可重放场景（上游以 E2E 为验收主体）。
8. **004 产品面覆盖度**：见 §7 补登建议。

### 4.3 004 覆盖度判定

004 的 143 面以 `docs/ui` 与功能域（A—P）为纲；对照上游 27 个能力群，004 **未单列**的产品面：
数据与可观测性（App Usage／telemetry／ARMS／资源监控）、工程基础设施三群（构建发布／测试平台／质量治理）、
Office 与 Computer Use 孵化、浏览器运行时、客户端平台（更新／反馈包／诊断）、账户与权益（已在 004 登记为
有意差异）。这些在 §7 给出补登或重开建议，未批准前不改 004。

## 5. 建议登记（REC-001—013）

> 每条字段：类型／优先级／处置／上游证据／本仓落点／代价／风险／回退／批准。类型：DS 设计系统、PRO 协议对齐、
> TO 工具与安全、ENG 工程改进、EXT 扩展、NOT 明确不做、RE 004 重开、AX 公理或平台边界。

### REC-001（DS，P1）组件级设计系统
- **处置**：在 `whcode_domain::theme_tokens` 之上新增角色层：角色化字号表（xl／lg／base／caption／sm／xs）、
  圆角层级（xl→sm 及 dialog／menu／preview 例外）、elevation 四档、语义色族映射；GUI（iced）、TUI、
  Web 共用同一角色表，Web CSS 由 token 生成（保持受校验产物）。六套精确色值不动。
- **上游证据**：`DESIGN.md` §Highest-priority UI constraint、§Typography、§Radius、§Elevation、§Color Palette。
- **本仓落点**：`crates/whcode-domain/src/theme_tokens`、`whcode-gui`、`whcode-tui`、`whcode-web/assets`。
- **代价**：中（三端接入＋回归）；**风险**：色值回归破坏既有冻结值；**回退**：新增层独立，可整体关闭。
- **状态（2026-12-27）**：增量一落地——`whcode_domain::design_tokens` 排版角色表
  （`TypeRole` 九项：xl／lg／base／caption／sm／xs／2xs／settings-title／settings-title-lg，
  以 `--ui-font-size` 默认 14px 为基、`px(base)` 平移、下界钳制 1px），键名与上游
  `text-ui-*` 同名，4 项单测（默认表、随基础字号平移、键唯一、钳制）。圆角层级、elevation、
  语义色族与四端消费为后续增量。
  增量二（2026-12-27）：`Radius` 六级（sm／md／lg／xl／2xl／full，Tailwind v4 默认标度
  `[待验证]`）＋`control_for` 基本控件嵌套表（无父或 xl 以上→lg、lg→md、md／sm→sm）；
  6 项单测。
  增量三（2026-12-27）：`Elevation` 四级（base／surface→`none`、overlay→`shadow-md`、
  attention→`shadow-lg`）＋`STATUS_PANEL_SHADOW_VAR`（`--shadow-status-panel`）；
  7 项单测。
  语义色族评估（2026-12-27）：既有 `ThemeTokens`＋`UiPalette` 已覆盖上游用到的语义色族
  （success／destructive 族、popover／input／menu／tooltip、foreground_subtle/subtlest 等），
  不另造映射表。
  四端消费（2026-12-27，用户批准三项决策：design_tokens 为数值单一源／Web CSS 由 token 生成／
  终端派生强调映射）：`theme_tokens::spec` 的圆角与字号常量改由 `design_tokens` 派生（数值一源，
  GUI 消费的 `spec` 值不变）；`whcode-web::web_css` 渲染 `styles.css` 的 token 生成区（`:root` 与
  六套 `[data-theme]` 块，哨兵包裹，`assets.rs` 契约测试逐字节断言，`examples/gen_web_css` 再生），
  并修正 Web `--text-*` 与 spec／GUI 的漂移（2xs 10→9、xs 12→10、sm 13→12，对齐 `TypeRole`）；
  eink 两个墨水屏主题圆角保持 0px、四套既有铁律色值零改动；TUI 消费 `TypeRole::terminal_emphasis`
  终端强调档（标题加粗、列标题变暗，`Modifier` 映射有单测，随 `3c85d596` 落地）；CUI `format::Styler`
  的字重改由 `TypeRole::terminal_emphasis` 驱动（强调→粗体、弱化→变暗，ADR-041 非颜色 ANSI，管道／
  `NO_COLOR`／`TERM=dumb`／`--json` 门控不变），四端均已消费同一表；`Elevation::terminal_border`
  保留域层 API，TUI 无自然落点不强行改布局。
- **批准**：按 §9 路线整体批准（2026-12-27）。

### REC-002（PRO，P1）命令 ACK 与投影收敛
- **处置**：事件层新增命令级语义：命令提交返回 ACK（accepted／rejected／expired／duplicate），topic 带
  seq／revision，迟到帧丢弃、gap 触发 resync；`session_creation_commands` 式去重表；UI 只以后端投影收敛。
- **上游证据**：`docs/architecture/message-flow.md`、`communication-protocol-layers.md`、
  `packages/shared/src/zcode-protocol-v4/snapshot.ts`。
- **本仓落点**：`crates/whcode-domain/src/event.rs`、`whcode-app`、`whcode-web`、`whcode-gui`。
- **代价**：中（协议版本迁移）；**风险**：投影版本升级影响恢复；**回退**：保留旧投影 vN 双读。
- **批准**：待批。

### REC-003（TO，P1）工具安全矩阵与统一 patch
- **处置**：bash 只读策略按 argv／flags／git 子命令／多词命令分级（白名单＋风险标记）；统一 diff 解析与
  应用器（parse→apply→validate），与 edit-file 共用；输出预算沿用 z.B.011 既有。
- **上游证据**：`core/src/tool/bash-*policy*.ts`（约 40 文件）、`patch-parser.ts`、`patch-apply.ts`、
  `tool/handlers/apply-patch.ts`。
- **本仓落点**：`crates/whcode-tools`（shell、patch 相关）。
- **代价**：中；**风险**：误拒合法只读命令；**回退**：策略表外置为白名单文件，可回退。
- **状态（2026-12-27）**：增量一落地——`whcode-tools::command_risk` 三级分类
  （`ReadOnly`／`WorkspaceWrite`／`Unknown`）：控制结构一律 `Unknown`；`git` 按子命令与
  借旗标启动他者的选项细分；`find -delete/-exec`、`sort -o`、`date -s`、`rg --pre` 判写；
  其它程序按只读／写表分级，拿不准即 `Unknown`。分类**只进审批 `display_reason`**
  （`authorize_shell_with_conn` 新增 `display_hint` 参数），不改变 ADR-070 的审批姿态——
  放宽审批须用户批准 + ADR（ADR-142 候选框架）。
  证据：`command_risk` 7 项单测（只读、写、git 读写分离、借旗标启动、控制结构、未知程序、
  静态文案不回显）；`whcode-app` 606 项单测全绿（含新测试：展示提示进入 `approval_asked`
  审计且不改变应答结果）；两 crate `clippy -D warnings` 零告警。
  待办：四端审批卡已渲染 `display_reason`，无需前端改动。
  增量二（2026-12-27，用户批准形态“新增 `apply_patch` 工具”）：`whcode-tools::patch`
  手写 unified-diff 解析器与全有或全无应用器（多文件、漂移查找 100 行、换行保真、
  拒绝 `/dev/null`／路径逃逸／重复文件段／非 UTF-8／超 256 KiB），`apply_patch` 注册为
  默认延迟工具（副作用面工作区写）；`turn.rs` 为多文件写补前像登记（沿用 FR-776 口径，
  解析失败零目标）；ACP `tool_kind` 归 `edit`。tools 116 项、app 614 项、bin 7 项测试全绿。
- **批准**：按 §9 路线整体批准（2026-12-27）。

### REC-004（ENG，P1）架构约束机器执行
- **处置**：新增 `architecture.toml`：crate→模块→publicEntrypoints→requires→layers→owner→maxFileLines；
  `whcode-xtask arch-check` 校验禁环、禁深导入、文件行数上限、未登记新文件；先对 `whcode-app`／`whcode-store`
  试点，再推广；`exceptions` 带 reason 与复审触发。
- **上游证据**：`architecture-policy.yaml`（139 模块、global 约束）、`AGENTS.md`（先 spec 后实现、
  架构检查先于改模块）。
- **本仓落点**：`crates/whcode-dev`、`crates/*/src/**`、新 `architecture.toml`。
- **代价**：中（一次性登记存量模块）；**风险**：误报阻断开发；**回退**：先 warn 后 deny。
- **状态（2026-12-27）**：两个增量已落地并通过。增量一：`architecture.toml` ＋
  `whcode-xtask arch-check`，17 crate 依赖双向对账／禁环／6000 行上限／4 条行数豁免。
  增量二：`max_public_methods = 24` 公开函数上限（本仓分布：301 文件 ≤12、22 文件 13—24、
  4 文件 25—40、0 文件 >40），2 条方法豁免（approval 36、remote 31）；同时修正豁免语义——
  豁免只在文件**实际超限**时认账，未命中即判陈旧（原实现先匹配后判限，陈旧检测失效）。
  证据：单测 12 项（含公开函数超限负向、豁免命中、陈旧豁免）、`clippy -D warnings`、
  `docs-style`、`eol`、`layout` 通过；实跑 `OK（17 crate、6000 行上限、24 公开函数上限、6 条豁免）`。
  **增量三（2026-12-28，模块级）**：`max_public_methods_per_file = 24` 每文件公开函数上限＋`[[layer]]`
  模块分层（17 crate 全量登记 57 条：每个根文件 `src/lib.rs`／`src/main.rs`／`src/bin/*.rs` 的顶层
  模块按 SCC 凝聚后的拓扑层级登记，只允许引用同层或更低层；`#[cfg(test)]` 块不计；缺登记／重复登记／
  向上引用即失败）；新增单测 3 项（解析、每文件超限负向、分层正向／负向）；实跑
  `OK（17 crate、6000 行上限、24 公开函数上限、24 每文件公开函数上限、57 条分层登记、4 条豁免）`；
  证据见 `inventory/approvals.md`。
- **批准**：按 §9 路线整体批准（2026-12-27）。

### REC-005（ENG，P2）测试分层与 E2E
- **处置**：新增端到端场景：会话创建与恢复、工具执行与审批、压缩、分叉、steer 背压、投影迟到帧；
  契约测试接入 CI 并登记缺口；单元保留，不做上游式（单测退役）。
- **上游证据**：`docs/testing/*`（E2E 覆盖矩阵、对话会话用例目录）、`AGENTS.md`（App 业务单测退役）。
- **本仓落点**：`tests/integration`、`tests/crash`、`crates/whcode-dev` 生成场景、`.github/workflows`。
- **代价**：中；**风险**：E2E 环境不稳；**回退**：场景分级，环境不足登记缺口。
- **批准**：已批准（2026-12-28，用户指令“REC-005 测试分层与 E2E”）；已落地（六独立目标＋`whcode-xtask e2e-scenarios`＋`contract-tests` job），见 `inventory/approvals.md`。

### REC-006（PRO，P2）用量事实三表与本地仪表盘
- **处置**：DuckDB 增 `usage_model`／`usage_turn`／`usage_tool` 三事实表（与事件同源、可重放），
  产品埋点与外部遥测分离；四端只读展示；不引入外部上报。
- **上游证据**：`schema.baseline.sql`（model_usage／turn_usage／tool_usage）、
  `docs/product-capability-map.md`（App Usage 是本地统计、非计费账本）、`usage-*.md`。
- **本仓落点**：`crates/whcode-store`（迁移新号）、`whcode-app`、`whcode-web`、`whcode-gui`。
- **代价**：中；**风险**：与 `usage_anchor` 重复造数；**回退**：三表可选迁移，保留 anchor。
- **状态（2026-12-27）**：增量一落地——迁移 v53 建三个**只读视图** `model_usage`／
  `tool_usage`／`turn_usage`（命名对齐上游），事实源是 `events`，不物化、无写通点，
  天然可重放；`whcode-store::usage` 提供四个有界读取入口（turns／models／tools／totals）。
  偏离原案（“增三事实表”）：视图是“与事件同源”的最强形式，避免第二事实源与写通漂移；
  升级为可重建物化表的条件与路径写在迁移头注释与 data-model.md。
  证据：store 252 项单测全绿（含用量 5 项：完整 turn、失败／未闭合、error、空会话、
  钳制与倒序）；fixture 迁移门禁、`migration`、`json_envelope`、`tui_cui_parity`、
  `web_security_defaults` 通过；`clippy -D warnings`（store 与 tests）零告警。
  待办：Web 面板与 GUI／TUI／CUI 展示（增量三）；成本估算列待事件补齐后再投影。
  增量二（2026-12-27）：`whcode_app::usage::usage_report` ＋ `GET /api/usage` 只读端点
  （合计＋最近 turn，有界，缺参显式报错，会话不存在零报告）；app 7 项与 web 1 项测试通过。
  增量三（2026-12-27）：`GET /api/context` 与 CUI `budget_view` 各增 `usage`／`usage_error`
  （无事件零合计、读取失败显式分开）。
  增量四-a（2026-12-27）：Web 上下文面板 `#context-usage` 行渲染六字段合计，读取失败显式
  “未读取”；16 套目录同批加键（`web.context.usage`／`web.context.usage_unavailable`）并同步
  PO；GUI／TUI 专属视图与 `z.E.024` 的 `applies` 补登未做。
  安全补正（2026-12-27）：`totals`／`usage_report` 补 `Capability::SessionRead` 判定
  （与 `load_context` 同口径），负向测试覆盖，Web／CUI 调用点同传 `policy`＋`actor`。
  增量四-b（2026-12-27）：TUI／GUI 顶栏徽标（`store_source.rs` 的 `context_summary`）
  追加 `summary.context_usage` 段，16 套目录与 PO 同步；两端共用同一字符串，渲染不动。
  004 补登（2026-12-27）：`z.E.024` 的 `applies` 扩为四端（各端 state `部分`）、
  `ui-matrix check` 与矩阵重生成、004 三门禁通过；独立用量面板与配额仍未做。
- **批准**：按 §9 路线整体批准（2026-12-27）。

### REC-007（TO，P1）桌面外壳能力净室复刻
- **处置**：只复刻**能力**、不采用**技术**：窗口标题栏菜单（Windows 定制）、tray、文件关联、数据目录
  迁移、更新签名校验、Windows Job Object 进程回收、资源监控；桌面保持 iced 原生，禁 WebView／Electron。
- **上游证据**：`packages/desktop/src/main`（host、tray、文件关联、更新）、`docs/windows-tray.md`、
  `docs/windows-agent-process-cleanup-state-machine.md`、`docs/desktop-ci-cd.md`。
- **本仓落点**：`crates/whcode-gui`、`crates/whcode-platform`。
- **代价**：中；**风险**：Windows 平台差异（任务栏、DPI）；**回退**：能力逐项独立实现。
- **批准**：待批。

### REC-008（EXT，P2）扩展进程与能力表（Rust 版）
- **处置**：复刻扩展骨架：全 App 唯一扩展进程、闭集能力枚举（call／subscribe）、数据插槽（壳层渲染全部样式、
  无 HTML／SVG）、扩展视图入口；运行期代码执行保持（MCP server 由配置启动）的受控模式，不做 JS 插件沙箱。
- **上游证据**：`docs/plugins/extension-host.md`（1741 行，含（不做什么））、
  `packages/shared/src/extension-host/{contract,capabilities,slots}.ts`、`packages/plugin-api`。
- **本仓落点**：新模块 `crates/whcode-app::extension` 或新 crate（需 ADR）、`whcode-platform` 进程。
- **代价**：大；**风险**：与 Rust-only 铁律、运行期加载限制冲突（需逐条判定）；**回退**：先只做能力枚举与
  插槽声明，进程延后。
- **批准**：待批。

### REC-009（PRO，P2）工作区身份与远程会话隔离
- **处置**：核对并补齐 `workspaceIdentity`（`trim()||path`）概念：身份隔离用于去重／绑定／缓存／队列／持久化，
  路径用于文件与命令；远程工作区身份贯穿 `remoteSessionId`；UI 不按 path 识别远程。
- **上游证据**：`AGENTS.md`（Workspace Identity）、`message-flow.md`（attachment／registry）。
- **本仓落点**：`crates/whcode-domain`、`whcode-app`、`whcode-store`（`workspace_meta`）。
- **代价**：中；**风险**：迁移既有会话身份；**回退**：保留 path 兼容 fallback。
- **批准**：待批。

### REC-010（ENG，P2）面向功能的规格文档层
- **处置**：补（功能规格）文档层（`docs/features/<topic>.md`）：目标、状态机、验收场景、回退；ADR 保留重大决策，
  指南保留方法论，避免 ADR 过载（本仓 141 篇 ADR 密度高于上游 4 篇）。
- **上游证据**：`docs/` 250 篇主题式文档（如 `docs/session-idle-deactivation.md`）。
- **本仓落点**：`docs/features/`（新目录）、`docs/guides/` 分工说明。
- **代价**：低；**风险**：与 ADR 职责重叠；**回退**：文档层只增不删。
- **批准**：已批准（2026-12-27，用户指令“ZR-009 / REC-010 或 REC-013”）；落地见 `inventory/approvals.md`。

### REC-011（RE，P2）004 产品面覆盖度补登
- **处置**：对 §4.3 未单列的面，按 004 流程补登为（补齐）或（有意差异）：数据与可观测性、工程基础设施、
  Office 与 Computer Use 孵化（只保留预览委托系统应用，不做原生编辑）、浏览器运行时、客户端平台、
  账户与权益（维持有意差异并补本地引导）。逐面批准，未批准不改 004。
- **上游证据**：`docs/product-capability-map.md`（27 能力群）、`docs/office-*`、`docs/computer-use`、
  `docs/mobile-remote-control-android.md`、`docs/bots*.md`。
- **本仓落点**：`specs/004-*`（矩阵与处置）、`docs/matrices/*`。
- **代价**：中；**风险**：范围膨胀；**回退**：按面独立，可逐面否决。
- **批准**：按 §9 路线整体批准（2026-12-27）；补登六面与许可证新增经 ZR-010 逐面批准（2026-12-27）。
- **状态（2026-12-27）**：由 ZR-010 落地——六面入 `ui-surface-registry.toml`（143→149 行）：
  1 数据与可观测性 z.L.058、2 工程基础设施三群 z.P.107、5 客户端平台 z.M.138 记部分；
  3 Office 与 Computer Use 孵化 z.M.137、4 浏览器运行时 z.B.013、6 账户与权益 z.K.126 记有意差异；
  新增 LIC-016—LIC-019；004 新增 ZA-041／ZC-041（41 任务／41 Check）并更新现行行数口径；
  `ui-matrix check`（surfaces=149 licenses=19）与 004 三门禁通过。

### REC-012（NOT，P1）明确不做清单
- 见 §6。**批准**：待批。

### REC-013（ENG，P1）GUI 组件化
- **处置**：`whcode-gui/src/lib.rs` 17179 行按视图／组件拆分（会话区、侧栏、Composer、审批卡、设置、主题）；
  主题角色与状态表集中在 `theme_tokens`；拆分不改行为，逐文件 diff 评审。
- **上游证据**：`packages/ui/src/v4` 177 文件（按功能组织）、`components/ui/` 组件库。
- **本仓落点**：`crates/whcode-gui/src/**`。
- **代价**：中；**风险**：拆分引入回归；**回退**：按目录独立提交，可回退单目录。
- **批准**：已批准（2026-12-28，用户指令“ZR-009 / REC-010 或 REC-013”）；已落地，见 `inventory/approvals.md`。

## 6. 明确不做清单（REC-012）

| # | 不做 | 理由（依据） | 替代 | 复审触发 |
|---|---|---|---|---|
| 1 | 运行期 JS 插件市场 | 与 Rust-only 铁律、零 unsafe、禁 Python 执行路径冲突（ADR-107、NFR-225） | 静态声明扩展：MCP server、skills、hooks 配置＋REC-008 能力表 | 铁律修订或 ADR 批准新沙箱 |
| 2 | Electron／CEF／Tauri 桌面外壳 | 与 ADR-026 原生 GUI 铁律冲突 | iced 原生＋REC-007 外壳能力净室复刻 | ADR-026 修订 |
| 3 | 强制账户、云同步、排行榜、行为操纵 | 与自由与安全铁律、退出权冲突 | 本地配额与用量（REC-006） | 用户重定义产品定位 |
| 4 | 外部遥测上报（ARMS／RUM） | 本地优先、凭据不落日志与事件 | 本地用量事实＋反馈包脱敏（004 z.N.118） | 安全 ADR 批准受控上报 |
| 5 | 音频输入运行时 | 上游模型目录声明 audio 但音频输入未交付 | 不做；文档标（未交付） | 供应商能力落地 |
| 6 | 多窗口支持 | 上游自身以（单窗口）为产品决策 | 单窗口会话 | 产品需求变更 |
| 7 | 远程工作区运行扩展代码 | 上游明确（不支持） | 本机扩展进程＋远程只读数据 | 安全 ADR 批准 |
| 8 | 浏览器套壳式文件预览 | 与 ADR-026 冲突 | 委托系统默认应用（004 z.M.124 已批） | 纯 Rust 渲染器核验通过 |
| 9 | 复制上游代码、品牌资产、文案 | NFR-224 净室 | 只采机制与结构证据 | 无 |

## 7. 004 重开建议（REC-011，逐面）

- **补登（新增面）**：数据与可观测性、工程基础设施三群、Office 与 Computer Use 孵化、浏览器运行时、
  客户端平台、账户与权益。建议处置：前四组（补齐）或（有意差异），账户与权益维持有意差异。
- **候选重开（需逐面源码证据）**：
  - `z.M.117` 浏览器扩展 backend：上游有 BrowserView／WebContentsView＋CDP 与 32-tab 上限；
    本仓是否有等价面待核验（`[待验证]`）；
  - `z.N.093` 凭据静态加密：上游 SQLite 加密方案待核验（`[待验证]`），本仓维持明文＋脱敏或修订 ADR-040；
  - `z.O.098` Docker／WSL 后端：与平台范围铁律冲突，建议维持有意差异，不重开。
- **纪律**：未批准前 004 台账与矩阵不变（AL-007）；每条重开有面 ID、现处置、建议处置、证据、代价、批准编号。

## 8. 公理与平台边界提案

当前无必须修订公理的建议。平台范围（ADR-141／073）维持（Windows 11 amd64 gnullvm 验收＋FreeBSD 证据＋
ARM64 构建）。若后续采纳 REC-008 扩展进程或 REC-006 用量仪表盘，需在 ADR 中说明：扩展进程与用量的
数据面不新增平台，不引入 GNU 工具链，不新增运行期解释器。此为待批 ADR 草案占位，不主动放宽任何铁律。

## 9. 实施路线与批次

```text
P0（本文件）
  ZR-001 全量解析与批次网格（完成）
  ZR-002 域级档案（进行中）
  ZR-003 建议登记（本文件 §5）
  ZR-004 建议书正文（本文件）
  ZR-005 逐条批准（待用户）
  ZR-006 四件套与门禁（五门禁已绿）
P1（D-005-06 批准后激活，按 REC 类别分批）
  ZR-007 机制移植与协议对齐（REC-002／003／006／009）
  ZR-008 设计系统（REC-001）
  ZR-009 工程改进（REC-004／005／010／013）
  ZR-010 004 重开处置（REC-011）
  ZR-011 公理与平台边界 ADR（占位）
  ZR-012 收口与证据
```

依赖：REC-002 依赖 REC-009（身份）；REC-007 依赖 REC-013（GUI 结构）；REC-004 先行于 REC-013（先立约束再拆）。

## 10. 风险与回退

| 风险 | 触发 | 缓解 | 回退 |
|---|---|---|---|
| 建议越权实施 | 未批准即动代码 | D-005 逐条批准；P1 只承接已批准 REC | 回退未批准改动 |
| 004 台账被误改 | 重开建议越过批准 | ZR-010 独立批次、逐面批准 | 以 004 原文件恢复 |
| 覆盖口径被误读 | 建议书表述不精确 | §1.2 明示脚本层与语义层 | 补读指定文件并更新台账 |
| 域档案质量不稳 | 生成慢、摘要浅 | 人工一手核验；结论回溯路径 | 丢弃不可回溯条目 |
| 公理提案越权 | 绕过 ADR | 先提案后 ADR | 撤销提案 |

## 11. 三重时间

- **过去来源**：ADR-105 四态方法、ADR-123 4.2.0 基线、004 143 面矩阵、research 两轮对比（2026-10-28、
  2026-12-08）、本仓 141 篇 ADR 的治理历史。
- **现在证据**：14916 文件解析与 176 批网格、8 域档案、一手阅读（turn 状态机、协议分层、能力地图、
  DESIGN.md、architecture-policy.yaml、extension-host.md）、005 五门禁绿。
- **将来失效条件**：上游 commit 偏离 `82a618d4`；ADR-026／131／141 修订；平台范围或铁律变更；REC 被否决；
  DuckDB 或工具链升级。任一发生即触发复审。

## 12. 待批决策清单

1. **D-005-07**：P1 批次（ZR-007—012）是否在本 spec 内激活。**已批准 2026-12-27：本 spec 内激活**。
2. **REC-001—013** 逐条批准／否决／改判。**已批准 2026-12-27：按 §9 路线整体批准**；
   依赖顺序 REC-004 先行、REC-007 依赖 REC-013、REC-002 依赖 REC-009；每条实施仍须通过批次门。
3. **§7** 的 004 补登与候选重开逐面批准。**已批准 2026-12-27**（补登六面；候选重开须逐面源码证据，
   由 ZR-010 执行；z.O.098 维持差异）。见 `inventory/approvals.md`。
4. **§8** 平台边界占位 ADR 是否登记（不主动放宽）。**已批准 2026-12-27：登记占位 ADR**。
5. **§1.2** 覆盖残余的补读范围。**已批准 2026-12-27：继续逐批代理补读 176 批**；残余台账登记见 ZRC-001。
