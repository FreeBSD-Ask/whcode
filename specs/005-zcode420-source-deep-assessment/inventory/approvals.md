# 005 批准记录（2026-12-27）

依据：`recommendation.md`、`spec.md` D-005 系列；用户 2026-12-27 批准。

## 决策

- **D-005-06**：P1 实施批次（ZR-007—012）在本 spec 内激活。**已批准 2026-12-27**。
- **D-005-07**：按建议书 §9 路线整体批准。**已批准 2026-12-27**。
- **REC-001—013**：按 §9 路线整体批准（P0 完成，P1 按 REC-007—012 分批实施）。
  依赖顺序：REC-004（架构约束）先行；REC-007 依赖 REC-013；REC-002 依赖 REC-009。
  每条实施仍须通过各自批次门（正反测试、`fmt`/`clippy`/`test`、资源预算、i18n、并发档案）。
- **§6 明确不做清单**：九条全部批准，维持不做；复审触发见 recommendation.md §6。
- **§7 004 补登与候选重开**：批准补登（数据与可观测性、工程基础设施三群、Office 与
  Computer Use 孵化、浏览器运行时、客户端平台、账户与权益维持差异）；候选重开（z.M.117、
  z.N.093）须逐面源码证据后由 ZR-010 执行，z.O.098 维持差异。
- **§8 公理占位 ADR**：批准登记占位 ADR，不主动放宽任何铁律。

## 实施记录

### REC-004 架构约束（ZR-009，2026-12-27）

- **落点**：根文件 `architecture.toml`（新增，已登记 `test_layout` 根白名单与
  `docs/guides/repository-layout.md`）、`crates/whcode-dev/src/bin/xtask/arch_check.rs`（新增）、
  `crates/whcode-dev/src/bin/xtask.rs`（注册 `arch-check` 子命令）、`AGENTS.md`（命令清单）。
- **判定内容**：17 个 crate 的 `requires` 声明与对应 `Cargo.toml` `[dependencies]` 双向对账；
  依赖图禁环（规范化去重）；`src/**/*.rs` 与 `build.rs` 文件行数上限 6000；`managed_only`；
  4 条豁免必须带 `reason` 与 `review` 且须命中当前超限文件（否则判“陈旧”）。
- **证据（2026-12-27 本机实跑）**：`arch-check` 输出
  `arch-check: OK（17 crate、6000 文件上限、4 条豁免）`；`--verbose` 逐 crate 给出文件数与最大行数
  （gui 17176、bin/serve 8108、app/turn 6516、web/api 6445 均由豁免覆盖）；
  单测 9 项通过（含解析、环去重、清单对账、仓库实跑、未登记 crate 负向）；
  `cargo clippy --locked -p whcode-dev --bin whcode-xtask -- -D warnings` 零告警；
  `docs-style`、`eol` 无违规；`cargo test --locked -p whcode-tests --test layout` 6/6 通过；
  根文件白名单与布局指南已登记 `architecture.toml`。
- **未达成**：模块级 `publicEntrypoints`／`layers` 判定为后续增量；CI 未实跑（按 ADR-037 登记缺口）。
- **回退**：删除 `architecture.toml`、`arch_check.rs` 与 xtask 注册即可恢复；豁免与上限均可调。

#### 增量二：公开函数上限与豁免语义修正（2026-12-27）

- **落点**：同增量一的三个文件；`architecture.toml` 新增 `[global] max_public_methods = 24`
  与 2 条方法豁免（`crates/whcode-app/src/approval.rs` 36 个、`crates/whcode-app/src/remote.rs`
  31 个）。
- **分布实测**（`grep -cE '^\s*pub (async )?fn '`）：301 文件 ≤12、22 文件 13—24、4 文件
  25—40、0 文件 >40；`cert.rs` 与 `web/api.rs` 各恰为 24，不超限（`cert.rs` 原登记豁免因此删除）。
- **语义修正**：原实现先匹配豁免再判限额，导致任何被豁免文件都被视为“命中”，陈旧检测失效；
  改为先判超限、命中豁免才记 use，未命中的豁免判“陈旧”失败（负向测试 `gate_flags_stale_exception`）。
- **证据（2026-12-27 本机实跑）**：单测 12 项通过（新增公开函数超限负向、豁免命中、陈旧豁免）；
  `cargo clippy --locked -p whcode-dev --bin whcode-xtask -- -D warnings` 零告警；
  `arch-check` 实跑输出 `arch-check: OK（17 crate、6000 行上限、24 公开函数上限、6 条豁免）`。
- **未达成**：模块级 `publicEntrypoints`／`layers` 仍为后续增量；CI 未实跑（ADR-037 登记缺口）。
- **回退**：删除 `max_public_methods` 键即关闭该判定；删除方法豁免须同时把对应文件降回 ≤24。

#### 增量三：每文件公开函数上限与模块分层（2026-12-28）

- **批准**：2026-12-28 用户指令（“REC-004 模块级增量”）；判定语义＝每文件公开函数上限＋`[[layer]]`
  模块分层、登记范围＝全仓 17 crate。
- **落点**：`architecture.toml`（`[global] max_public_methods_per_file = 24`＋57 条 `[[layer]]` 登记）、
  `crates/whcode-dev/src/bin/xtask/arch_check.rs`（解析与判定）、`AGENTS.md`（命令说明）。
- **判定内容**：
  - 每文件 `pub fn`／`pub async fn` 上限 24（与 crate 级上限同口径，按文件粒度）；
  - `[[layer]]` 按根文件（`src/lib.rs`、`src/main.rs`、`src/bin/*.rs`）声明的顶层模块全量登记，
    模块间 `crate::<mod>` 引用只允许同层或更低层；缺登记／重复登记／未知模块／未覆盖根文件／向上引用
    即失败；`#[cfg(test)]` 块不计入分层边；
  - 登记由本地分析器按“模块依赖图 → SCC 凝聚（4 组环内同层：app 5 模块、bin 3、mcp 2、tools 2）
    → 拓扑最长路”生成，当前登记零违规；未来跨层向上引用须显式改 `architecture.toml` 层序。
- **证据（2026-12-28 本机实跑）**：`cargo test --locked -p whcode-dev --bin whcode-xtask` 176 项通过
  （新增解析、每文件超限负向、分层正向／负向 3 项）；`cargo fmt -p whcode-dev` 通过；
  `arch-check` 实跑输出 `arch-check: OK（17 crate、6000 行上限、24 公开函数上限、24 每文件公开函数上限、
  57 条分层登记、4 条豁免）`；`docs-style`／`eol` 无违规。
- **未达成**：CI 未实跑（ADR-037 登记缺口）；`publicEntrypoints` 逐名登记未采用（用户批准改为
  “每文件公开函数上限＋分层”语义）。
- **回退**：删除 `max_public_methods_per_file` 键与全部 `[[layer]]` 段即关闭模块级判定；
  `arch_check.rs` 的模块级函数可独立回退而不影响既有五项检查。

### REC-010 功能规格文档层（ZR-009，2026-12-27）

- **批准**：2026-12-27 用户指令（“ZR-009 / REC-010 或 REC-013”），按 REC-010 原提案落地。
- **落点**：新目录 `docs/features/`——`README.md`（分层分工、模板、索引、门禁）、四份种子规格
  `session-lifecycle.md`／`tool-approval.md`／`usage-observability.md`／`design-system.md`；
  `tests/contract/test_layout.rs`（`docs/` 白名单加 `features`）；`docs/guides/repository-layout.md`
  （docs 行与放置清单）；`docs/guides/software-engineering-process.md` §1.3（文档分层说明）。
- **判定内容**：ADR 只记重大决策，`docs/features/` 记“现在怎样、验收看什么”，`docs/guides/` 记方法论；
  功能规格不新增承诺（承诺仍在 `specs/` 的 FR／NFR 与 Check）；每条验收场景对应代码、测试或门禁命令。
- **证据（2026-12-27 本机实跑）**：`whcode-xtask docs-style` 无违规；`eol` 无 CRLF／BOM 违规；
  `cargo test -p whcode-tests --test layout` 6/6 通过（含 `docs_dir_uses_registered_kinds`）。
- **未达成**：CI 未实跑（ADR-037 登记缺口）；其余 005 剩余面见 ZRC-007／ZRC-009（REC-005 待启动）。
- **回退**：文档层只增不删；删除 `docs/features/` 并把 `test_layout` 白名单与两处指南的 `features` 条目移除即可恢复。

### REC-013 GUI 组件化（ZR-009，2026-12-28）

- **批准**：2026-12-28 用户指令（“REC-013 GUI 组件化”）；拆分粒度＝按视图／组件 13 模块、可见性＝逐字段
  精确开 `pub(crate)`、同步范围＝全量（文档锚点、守卫测试、架构豁免、账本）。
- **落点**：`crates/whcode-gui/src/` 由单一 `lib.rs`（17,179 行）拆为 12 个组件模块＋`tests.rs`＋根
  `lib.rs`（60 行，仅模块声明与重导出）：`theme.rs`（201）、`types.rs`（1,228）、`state.rs`（2,004）、
  `view.rs`（640）、`render.rs`（519）、`update.rs`（1,918）、`events.rs`（645）、`composer.rs`（564）、
  `sidebar.rs`（484）、`panels.rs`（1,853）、`side_pane.rs`（379）、`chat.rs`（1,688）、`tests.rs`（5,164）。
- **判定内容**：拆分不改行为——代码按原样搬迁，`lib.rs` 用 `pub use`／`pub(crate) use` 重导出，对外路径
  `whcode_gui::*` 与测试 `super::*` 不变；跨模块项与字段经编译器报告逐个开 `pub(crate)`（未报告者保持私有）；
  守卫测试改为扫描全部生产模块文件；布局契约测试改为拼接 `src/**/*.rs` 查找锚点。
- **同步**：`architecture.toml` 移除 gui 行数豁免（`arch-check` 豁免 6→5 条）；`docs/ui` 与
  `docs/v4-refactor` 9 处复审触发命令改为 `crates/whcode-gui/src`；`specs/001`、`specs/003`、
  `ADR-057` 路径引用同步；`specs/006` 台账（`file-ledger.tsv` 14 行、`findings.tsv` F-003、
  `recommendation.md` SA-002）同步为拆分后事实。
- **证据（2026-12-28 本机实跑）**：`cargo test -p whcode-gui` 128 项通过；`cargo clippy -p whcode-gui
  --all-targets -- -D warnings` 零告警；`cargo fmt --all --check` 通过；`whcode-xtask arch-check` 输出
  “OK（17 crate、6000 行上限、24 公开函数上限、5 条豁免）”；`whcode-tests --test layout` 6/6、
  `--test whcode4_layout` 3/3 通过；`docs-style`／`eol` 无违规。
- **未达成**：CI 未实跑（ADR-037 登记缺口）；005 剩余面见 ZRC-007／ZRC-009（REC-005 待启动）。
- **回退**：备份 `local/gui-lib.rs.orig`（不入库）为拆分前原文；按模块文件回退对应改动，或还原 `lib.rs`
  与 `architecture.toml` 豁免即可回到拆分前。

### REC-005 测试分层与 E2E（ZR-009，2026-12-28）

- **批准**：2026-12-28 用户指令（“REC-005 测试分层与 E2E”）；场景组织＝六个独立文件、CI 接入＝
  新建独立 `contract-tests` job、场景生成＝新增 xtask 子命令。
- **落点**：`tests/integration/` 新增共享夹具 `e2e_support.rs` 与六个场景文件
  `test_e2e_session_lifecycle.rs`／`test_e2e_tool_approval.rs`／`test_e2e_compaction.rs`／
  `test_e2e_fork.rs`／`test_e2e_steer.rs`／`test_e2e_projection.rs`（`tests/Cargo.toml` 注册六个
  `[[test]]` 目标）；`crates/whcode-dev/src/bin/xtask/e2e_scenarios.rs`（新增子命令 `e2e-scenarios
  [--list|--run] [--scenario <名称或目标>]`，注册于 `xtask.rs`）；`.github/workflows/platform-verification.yml`
  新增 `contract-tests` job（显式枚举全部契约目标与六个 E2E 目标，`e2e-scenarios --list` 先校验注册）；
  `AGENTS.md` 命令清单、`tests/integration/README.md`、`tests/contract/README.md`（CI 接入与缺口登记）。
- **判定内容**：六个场景各自覆盖“命令门面／turn 落库到读路径回显”的端到端链路（会话创建与恢复、
  工具执行与审批（`InteractiveApprovals` 四态）、上下文压缩（成功与失败路径）、分叉（边界校验与前缀
  同构）、steer 背压（有界队列与每步消费）、投影迟到帧（真实快照下帧语义））；每条路径含失败／边界
  断言；单元保留，不做上游式单测退役。
- **证据（2026-12-28 本机实跑）**：六个 E2E 目标 9 项测试通过；`whcode-xtask e2e-scenarios --list`
  输出 6 个已注册场景；`cargo test -p whcode-dev --bin whcode-xtask` 173 项通过（含清单注册与未知
  场景负向）；`cargo clippy -p whcode-tests -p whcode-dev --all-targets -- -D warnings` 零告警；
  `cargo fmt --all --check` 通过；`whcode-tests --test layout` 6/6 通过；`docs-style`／`eol`／`workflows`
  ／`check-actions`／`arch-check`（17 crate、4 条豁免）／`knowing-first` 通过；`counts --spec 005` 与
  `traceability --spec 005` 一致；`coherence pre --spec 005` 反例 0。
- **未达成**：CI 未实跑（ADR-037 登记缺口）；`tests/crash` 未新增场景（沿用既有崩溃注入测试）；
  `contract-tests` job 依赖 Windows 工具链，BSD/ARM64 通道仍按 platform job 交叉检查；REC-004 模块级
  `publicEntrypoints`／`layers` 未落地，故 ZR-009 未勾选。
- **回退**：删除六个 E2E 文件与 `e2e_scenarios.rs`、还原 `tests/Cargo.toml`／`xtask.rs`／
  `platform-verification.yml` 即可回到本批之前；场景分级允许环境不足时登记缺口而非伪造通过。

### ZR-007 现状复核（2026-12-27）

按“先核现状、再定增量”的纪律，对 ZR-007 批次的四个 REC 逐条对盘复验（建议书成文于
004 并行推进期，部分“缺口”已被 004 对齐工作补上）：

- **REC-002（命令 ACK 与投影收敛）已满足**：`crates/whcode-app/src/commands.rs` 已有
  `CommandEnvelope`（`commandId` 幂等＋`baseRevision` 乐观并发）、`CommandAckStatus`
  （accepted／duplicate／stale）、有界 `CommandDedup`（同 ID 异命令判协议冲突）与
  `execute_envelope`；Web 侧 `broadcast.rs` 有 `projection.resync`＋迟到帧丢弃＋gap 触发
  重同步（`api.rs` `/api/chat/projection/resync`，含 epoch／seq 判定与专项测试）。
  不复做；建议书 §5 的“缺命令级 ACK”表述失准，状态段已注明。
- **REC-009（工作区身份）结构性满足**：单工作区单库（`<workspace>/whcode.duckdb`）使
  身份与路径一对一；远程项目身份键 `ProjectKey{kind, host_fingerprint, path}`（ADR-127）
  以指纹参与判等、`trim()` 归一，去重走 `key()`；无任何按路径为键的缓存／队列
  （全仓检索无 `HashMap<PathBuf`）；UI 以稳定条目 `id` 识别远程项目。无增量。
- **REC-003（工具安全矩阵）缺口确认**：`ShellGovernance::whitelist_allows` 已有单命令
  首词白名单＋反“借参数启动子程序”收窄（ADR-070 决策 4），但缺 argv／flags／git
  子命令级只读分级与风险标记；增量待做（不改变默认审批姿态）。
- **REC-006（用量事实）缺口确认并落地增量一**，见下。

### REC-006 用量事实视图（增量一，2026-12-27）

- **落点**：`crates/whcode-store/migrations/0053_usage_facts.sql`（三个只读视图）、
  `crates/whcode-store/src/usage.rs`（四个有界读取入口）、`schema.rs`（v53）、
  `lib.rs`（模块与再导出）、6 处前端／契约夹具同步（cui、ssh×2、web×2、契约测试×3）、
  `data-model.md`、`module-design.md`、`AGENTS.md` §7.1。
- **口径偏离**：原案“三事实表”改为“三只读视图”。理由：事实源唯一（`events`），
  无写通点即无第二事实源；可重放由定义保证；导出／清理／兼容面零改动。代价：每次读
  现算（有界查询、会话级过滤）。升级为可重建物化表的触发条件写在迁移头注释。
- **证据（2026-12-27 本机实跑）**：`cargo test -p whcode-store --lib` 252 项全绿
  （用量 5 项覆盖完整 turn、失败／未闭合请求、error 状态、空会话零值、行数钳制与倒序）；
  `fixture_migrations` 3/3、`migration` 13/13、`json_envelope` 4/4、`tui_cui_parity` 4/4、
  `web_security_defaults` 5/5；`clippy --all-targets -D warnings`（store、tests）零告警；
  `cargo check --workspace --all-targets` 通过。
- **未达成**：四端用量展示（增量二）；`cost_estimate`／`reasoning_tokens` 等上游列
  待事件补齐；CI 未实跑（ADR-037 登记缺口）。
- **回退**：删除迁移条目与视图（`DROP VIEW`）即恢复；视图不承载数据，无迁移回滚风险。

### ZR-011 公理与平台边界占位 ADR（2026-12-27）

- **落点**：`docs/adr/ADR-142-axiom-platform-boundary-register.md`（登记型 ADR，不修订任何
  公理与铁律）；候选五项 C1—C5（平台扩容、扩展进程、用量视图升物化、成本估算列、
  004 重开改判）各带触发条件；流程约束 R3 要求候选落地须再走 ADR。
- **证据**：`adr-limits` 通过（新 ADR 80 份合规）；`docs-style`、`eol` 无违规；
  `coherence --phase pre --spec 005` 无反例（见收口批次）。
- **未达成**：候选转实际修订均未发生（按设计）。

### REC-003 命令只读分级（增量一，2026-12-27）

- **落点**：`crates/whcode-tools/src/command_risk.rs`（新模块，`CommandRisk` 三级＋`classify`
  ＋`describe`）、`crates/whcode-tools/src/lib.rs`（模块与再导出）、
  `crates/whcode-app/src/approval.rs`（`authorize_impl` 增 `display_hint`；
  `authorize_shell_with_conn` 增参数；提示只拼进 `display_reason`）、
  `crates/whcode-app/src/turn.rs`（解析一次 arguments，分类结果作展示提示传入）。
- **口径**：分类是情报不是授权——不授予、不跳过任何审批，ADR-070 姿态不变；放宽审批须
  用户批准 + ADR（ADR-142 候选框架）。`describe` 返回静态文案，不回显脚本，避免把用户
  输入带进审计文本。
- **证据（2026-12-27 本机实跑）**：`command_risk` 7 项单测通过；`whcode-app` 606 项单测
  全绿（新增 `shell_display_hint_reaches_approval_request_without_changing_rule`：审计
  `approval_asked.display_reason` 含分级文案，拒绝应答不被提示改变）；
  `clippy --all-targets -D warnings`（tools、app）零告警。
- **未达成**：统一 patch 解析／应用器（增量二）；`WorkspaceWrite` 之外的系统级写入
  （如 `date -s`）目前归工作区写，语义偏宽，后续可细分；CI 未实跑（ADR-037 登记缺口）。
- **回退**：删除 `display_hint` 参数与 turn.rs 传入即恢复（分类模块可保留为纯函数）。

### REC-006 增量二：Web 只读用量 API（2026-12-27）

- **落点**：`crates/whcode-app/src/usage.rs`（新模块：`UsageReport`／`UsageTurnView`／
  `usage_report`，四端消费同一映射，SQL 只在 store）、`crates/whcode-app/src/lib.rs`（注册）、
  `crates/whcode-web/src/api.rs`（`GET /api/usage?session=&limit=`：合计＋最近 turn；
  `limit` 非负整数、缺省 `DEFAULT_USAGE_TURNS`、store 侧钳制 200；缺 `session` 显式报错，
  会话不存在返回零报告）。
- **证据（2026-12-27 本机实跑）**：`whcode-app` 用量 7 项单测（映射、未知会话零报告）；
  web `usage_endpoint_returns_totals_and_turns`（200 与字段核对、缺参报错）；
  `clippy --all-targets -D warnings`（app、web）零告警。
- **未达成**：Web 面板渲染、GUI／TUI／CUI 三端展示（增量三）；CI 未实跑（ADR-037 登记缺口）。
- **回退**：删除路由分支与 app 模块即恢复；无 schema 变化。

### REC-006 增量三（CUI 与 Web 上下文视图显示用量合计，2026-12-27）

- **落点**：`whcode_app::usage::totals`（只读合计）；`GET /api/context` 与 CUI
  `context_cmd::budget_view` 各增 `usage`／`usage_error` 两字段——读取失败与“无用量”
  分开，无事件时是零合计而非 null（错误的空不静默）。
- **证据**：app 用量 7 项单测（含 totals 未知名会话）；CUI `budget_view` 测试断言零合计与
  无错误；Web `/api/context` 测试通过；app／cui／web `clippy -D warnings` 零告警。
- **未达成**：独立用量面板与图表（GUI／TUI 专属视图、Web 面板）、i18n 文案；CI 未实跑。
- **004 登记缺口（登记，不改）**：`ui-surface-registry.toml` 的 `z.E.024`（用量与配额面板）
  仍为 `applies = ["gui"]`，`/api/usage` 与上下文视图 `usage` 字段已构成 Web／CUI 的用量
  可观察面，但改动 `applies` 会改动 004 账本格数与统计，须由 ZR-010 按其账本流程补登并
  同步 counts；本批不越权改 004 账本。
- **回退**：删除两处 `usage`／`usage_error` 键与 app `totals` 即恢复。
- **安全复核（2026-12-27，自查补正）**：`totals`／`usage_report` 初版没有权限判定，
  与 `load_context` 的 `Capability::SessionRead` 口径不一致；已补 `require(...)` 并加负向
  测试（弱 actor 读取即拒绝），Web／CUI 调用点同步传 `policy`＋`actor`。

### 回归基线（2026-12-27，ZR-012 收口前取证）

- **命令**：`cargo test --locked -q -p whcode-store -p whcode-tools -p whcode-cui -p whcode-web
  -p whcode-app --lib`
- **结果**：五个受影响 crate 全绿，合计 1110 项（608／31／252／97／122，按 cargo 输出顺序）；
  0 失败、0 忽略。配合各批次 clippy `-D warnings` 与 fmt 检查，构成 P1 增量的回归基线。
- **口径**：本地运行只作复现（ADR-037）；CI 未实跑，验收结论仍以 CI 为准。

### REC-006 增量四-a：Web 上下文面板用量行（2026-12-27）

- **落点**：`crates/whcode-web/frontend/index.html`（`#context-usage` 行，初始文案
  `data-i18n=web.context.usage_unavailable`，无占位符以免闪出 `{turns}`）、
  `crates/whcode-web/frontend/app.js`（`loadContext` 消费 `usage` 六字段与 `usage_error`，
  与既有 `t(key, template, args)` 模式一致）、16 个 `.properties`（两键）、
  16 个 PO（`i18n-po` 同步）、`assets.rs` 单测。
- **口径**：读取失败显式“未读取”，无用量零合计；缺省不当零（信号链完备）。
- **证据（2026-12-27 主会话独立复核）**：`whcode-web --lib assets` 36/36、
  `whcode-domain --lib i18n` 17/17、`i18n-po --check`、`frontend-budget`
  （chat JS gzip 13220 B ≤ 51200、DOM chat 57 ≤ 2000）、`clippy -D warnings`（web）、
  `eol`、`docs-style` 全绿；`t()` 签名（`t(key, fallback, args)`）已核对与新用法一致。
- **未达成**：GUI／TUI 专属用量视图；004 `z.E.024` 的 `applies` 补登（留 ZR-010）。
- **下一轮落点（已查明，勿重复调研）**：TUI 与 GUI 顶栏徽标共用同一字符串
  `snapshot.context_summary`，在 `crates/whcode-bin/src/store_source.rs:288` 由
  `texts.resolve_fmt` 生成；扩展用量只需改这一处生成逻辑＋一个 i18n 键（16 目录）＋
  该文件 970／989 两处断言，TUI（`refresh_context_badge`）与 GUI（`context_summary`
  读取）渲染代码不动。

### REC-003 增量二：apply_patch 工具（2026-12-27，用户批准新增工具形态）

- **落点**：`crates/whcode-tools/src/patch.rs`（新，解析＋应用＋19 项测试）、`lib.rs`、
  `builtins.rs`（默认注册表 10 件）、`catalogue.rs` 与 `docs/guides/tool-catalogue.md`
  （受校验产物重生成）、`snapshot.rs`／`turn.rs` 计数与延迟集合同步、`app/turn.rs`
  前像目标抽取 `preimage_targets_for`（apply_patch 多文件写补前像，单测）、
  `bin/acp.rs` `tool_kind` 归 `edit`（含断言）。
- **口径**：严格裸 unified diff（`---`／`+++`／`@@`，git 扩展头拒绝）；同一文件重复段拒绝；
  `/dev/null`、路径逃逸、非 UTF-8、超 256 KiB 一律拒绝；全有或全无（任一 hunk 不匹配即
  不写盘）；换行风格按原文件保留；漂移查找 ±100 行。`apply_patch` 为延迟工具（非常驻）。
- **证据（2026-12-27 主会话复核）**：`whcode-tools --lib` 116／`patch` 19、
  `whcode-app --lib` 614（含 `preimage_targets_cover_apply_patch_files`）、
  `whcode-bin --bins acp` 7 全绿；三 crate `clippy -D warnings` 零告警；`eol`、`docs-style`；
  代理两次停滞（29 分钟零输出、无 cargo 进程）后由主会话接管收尾。
- **未达成与登记**：投影 `FILE_WRITE_TOOLS` 未统计多路径（待多路径口径）；`module-design.md`
  等历史“九件”文案未改（归 ZR-012 文档扫尾）；004 不需新增登记行（登记表只登记工具搜索
  面，工具清单由 001 `tool-catalogue.md` 承载）；CI 未实跑。

### REC-006 增量四-b：TUI／GUI 顶栏徽标显示用量（2026-12-27）

- **落点**：`crates/whcode-bin/src/store_source.rs`（`context_summary` 追加
  `summary.context_usage` 段；StoreViewSource 已持 `policy`／`actor`，先过
  `SessionRead` 判定，读取失败不追加）；16 个 `.properties` 与 16 个 PO（`i18n-po` 同步）；
  该文件两处断言同步。
- **口径**：TUI（`refresh_context_badge`）与 GUI（`context_summary`）共用同一字符串，
  只需改生成点一处；读取失败不伪造数值。
- **证据（2026-12-27 主会话复核）**：`whcode-bin --bins context` 3 项通过；
  `whcode-domain --lib i18n` 17 项、`i18n-po --check` 同步；`clippy -D warnings`（bin）；
  `eol`、`docs-style` 通过。
- **未达成**：独立用量面板（非徽标）未做。
- **004 补登（2026-12-27）**：`z.E.024` 的 `applies` 由 `["gui"]` 扩为四端，各端 state
  `部分`，锚点写各端证据（CUI `usage` 合计、TUI／GUI 徽标 `summary.context_usage` 段、
  Web 面板 `#context-usage`＋`GET /api/usage`）；`ui-matrix check`（143／86／15）通过并
  `generate --apply` 重出矩阵；004 `counts`（40／40）、`traceability`、`coherence pre`
  均绿。独立用量面板与配额仍未做，故 state 保持 `部分`。

### ZR-010 候选重开取证（2026-12-27）

- **z.M.117（浏览器扩展 backend 与本地 HTML 预览）**：005 取证结论为“维持缺”；随后 004 提交
  `8c66485b` 按 LIC-007 改判 `有意差异`（LIC-007 早已定义该面：不做设备浏览器 backend、本机 HTML
  只返回源码不渲染，矩阵此前标“缺”与许可证登记矛盾；四端锚点指向 `whcode_app::preview` 文本直显
  与系统应用委托）。终态：`有意差异`（LIC-007）。
- **z.N.093（凭据静态加密，现判 `有意差异`，LIC-009）**：上游仓库检索 `keytar`／
  `keychain`／`DPAPI`／`credentialStore` 只见 `packages/desktop/src/main/chromeCredentialManager.ts`
  ——读的是 **Chrome cookie 导入**的系统凭据，不是自身 API 凭据静态加密；“上游 SQLite
  加密方案”仍 `[待验证]`，重开依据不足，**维持 `有意差异`**；复审触发仍为“凭据存储 ADR
  修订”（ADR-040）。
- **z.O.098（Docker／WSL 后端）**：与平台范围铁律冲突，**维持 `有意差异`**（LIC-010）。

### ZR-010 补登六面（2026-12-27，用户逐面批准）

- **范围**：005 §7／REC-011 补登六面入 004 矩阵（143→149 行、四端 572→596 格）。
- **六面**：1 数据与可观测性 `z.L.058`（部分）；2 工程基础设施三群 `z.P.107`（部分）；
  3 Office 与 Computer Use 孵化 `z.M.137`（有意差异）；4 浏览器运行时 `z.B.013`（有意差异）；
  5 客户端平台 `z.M.138`（部分）；6 账户与权益 `z.K.126`（有意差异，LIC-003）。
- **许可证**：新增 LIC-016（Office 与 Computer Use 孵化）、LIC-017（浏览器运行时）；
  并补 LIC-018（OAuth 头像流程，既有缺行修复）与 LIC-019（账户与权益）。
- **004 账本**：新增 ZA-041／ZC-041（41 任务／41 Check），更新 disposition-proposal 六行
  （已批准 2026-12-27）、`ui-surface-registry.toml`、`zcode4-ui-parity.md`（再生）、
  `ui-difference-licenses.md` 与 004 spec／plan 现行行数口径。
- **门禁**：`ui-matrix check`（surfaces=149 capabilities=86 licenses=19）、`whcode4_parity`、
  `counts --spec 004`、`traceability --spec 004`、`coherence --phase pre --spec 004` 通过。

### REC-001 增量一：排版角色表（2026-12-27）

- **落点**：`crates/whcode-domain/src/design_tokens.rs`（新模块；`TypeRole` 九角色＋
  `DEFAULT_UI_FONT_SIZE_PX` 14＋`key`／`delta_px`／`px`／`default_px`）与 `lib.rs` 注册。
- **上游证据**：`local/zcode-src/DESIGN.md`（commit 82a618d4）Typography 节 `text-ui-*`
  表（xl +4／lg +2／base +0／caption −1／sm −2／xs −4／2xs −5；settings-title +10／
  settings-title-lg +16）。
- **口径**：角色先于数值；2xs 为上游明文受限例外；基础字号可配（默认 14px），下界钳制
  1px；与 `theme_tokens` 色值表互不依赖，六套精确色值不受影响。
- **证据**：`design_tokens` 4 项单测（默认表 18/16/14/13/12/10/9/24/30、随基础字号平移、
  键唯一、钳制）；`clippy -D warnings`（domain）零告警。
- **增量二（2026-12-27）**：`Radius` 六级（sm 4／md 6／lg 8／xl 12／2xl 16／full 9999，按
  Tailwind v4 默认标度落值并标 `[待验证]`）＋`control_for` 嵌套表（无父或 xl 以上→lg、
  lg→md、md／sm→sm；Full 非容器层级按 lg 保守）；新增 2 项单测（共 6 项）。
- **增量三（2026-12-27）**：`Elevation` 四级（base／surface→`none`、overlay→`shadow-md`、
  attention→`shadow-lg`，上游 Elevation and Depth 节）＋`STATUS_PANEL_SHADOW_VAR`；
  新增 1 项单测（共 7 项）。
- **语义色族评估（2026-12-27）**：上游 `DESIGN.md` Color Palette 用到的语义色族在本仓
  `theme_tokens` 已覆盖——`ThemeTokens` 有 background／foreground／card／border／hover／
  surface 族，`UiPalette`（ADR-102）已有 `popover`／`input`／`menu`／`tooltip`／`toast`／
  `success` 族／`destructive` 族／`foreground_subtle`／`foreground_subtlest`／
  `foreground_inverse` 等对位字段。结论：**不另造映射表**（再造一层只会复制已冻结的值），
  REC-001 的实质剩余是“四端消费同一表 + Web CSS 受校验产物”（整批 UI 工作）。
- **未达成**：无（四端均已消费同一表；CUI 经 `format::Styler` 接入 `design_tokens::terminal_emphasis`）。

### REC-001 四端消费（2026-12-27，用户批准三项决策）

- **决策**：① `design_tokens` 为数值单一源，`theme_tokens::spec` 的圆角／字号常量改为由其派生；
  ② Web `styles.css` 的 token 区由 token 生成并保持受校验产物；③ TUI／CUI 终端派生强调映射。
- **落地**：
  - 域层：`theme_tokens::spec::{RADIUS_*,UI_FONT_*}` 改为 `Radius::*`／`TypeRole::*` 派生（数值不变）；
    `design_tokens` 新增 `Emphasis` 与 `TypeRole::terminal_emphasis`／`Elevation::terminal_border`，单测 2 项。
  - Web：`crates/whcode-web/src/web_css.rs` 渲染 `:root` 与六套 `[data-theme]` 变量区（WHCODE 取
    `ThemeTokens`／`UiPalette`／终端调色板，既有四套按 bg/fg 回退；eink 圆角 0px）；`styles.css` 以
    哨兵包裹生成区；`examples/gen_web_css.rs` 幂等再生；`assets.rs::generated_tokens_region_matches_renderer`
    逐字节断言；修正 `--text-*` 漂移（2xs 10→9、xs 12→10、sm 13→12）。`whcode-web` 128 项单测全绿，
    `frontend-budget` 通过（CSS gzip 7364 B ≤ 20480）。
  - TUI：`emphasis_modifier` 将 `Emphasis` 映射为 `Modifier`（Strong→BOLD、Muted→DIM、Normal→空），
    接入顶栏标题、列标题、主区块标题；新增 3 项单测；`whcode-tui` 99 项单测全绿、`clippy -D warnings` 零告警。
    改动曾与并行会话的 z.M.080 接线并存于共享文件，已随 `3c85d596` 一并落地（HEAD 含全部强调代码与测试）。
  - GUI：经 `theme_tokens::spec`（现派生自 `design_tokens`）消费同一源，既有
    `font_sizes_come_only_from_spec_scale` 继续强制无字面量字号；无需改代码。
  - CUI：`format::Styler` 原有非颜色 ANSI 强调（ADR-041）改由 `design_tokens::TypeRole::terminal_emphasis`
    驱动：`styled_emphasis` 将 Strong→`\x1b[1m`（粗体）、Muted→`\x1b[2m`（变暗）、Normal→原样，管道／
    `NO_COLOR`／`TERM=dumb`／`--json` 门控不变；标题与表头用 `TypeRole::Xl`；新增三档映射单测；
    `whcode-cui` 32 项单测全绿、`clippy -D warnings` 零告警。无新增依赖、无颜色输出、不改 JSON 信封。
- **门禁**：域层 109 项单测全绿；`frontend-budget`／`eol`／`counts`／`traceability`（含 `--spec 005`）／
  `coherence --phase pre`（counterexample=0）通过。

## 未批准项

- 无。P1 各批次在具体实施前仍须满足各自验收证据形态（见 `checklist.md` ZRC-007—012）。

## 批准不等于已交付

批准只授权启动 P1 批次；每条 REC 的交付以对应 ZRC 的 `exercised` 证据为准，未达标即回退。

## CI 证据回填（2026-12-28，关闭 ADR-037“CI 未运行”缺口）

- **触发**：用户批准“推送并等待 CI 证据”；本地 HEAD `47db6ca6` 与 `origin/main` 一致，全部 REC 提交
  （`cb9d3e6e`／`d71733c2`／`57a0b46f`／`2d67a2b1`）均在祖先链中。
- **platform-verification**：run `52205074451` success（`headSha=47db6ca6`）。其中新增
  `contract-tests` job `161435652169` success（6m7s）：步骤“端到端场景清单校验（`e2e-scenarios --list`）”
  与“契约与 E2E 测试（显式目标枚举）”全绿，日志确认九个契约/E2E 目标全通过（含六个 E2E 场景目标
  `e2e_session_lifecycle`／`e2e_tool_approval`／`e2e_compaction`／`e2e_fork`／`e2e_steer`／
  `e2e_projection`），无 ignored 目标。其余 platform 通道（windows／windows-arm64／freebsd／openbsd／
  dragonfly）、supply-chain、measurements 亦全绿。
- **codeql**：run `52205074276` success（`headSha=47db6ca6`）。
- **code-scanning 复核**：`whcode-xtask code-scanning` 输出“Code Scanning：0 条 open 告警
  （FreeBSD-Ask/whcode）”。
- **结论**：ADR-037 的“CI 未运行”缺口关闭，ZRC-009／ZRC-012 的证据以 CI 为准；005 剩余唯一未勾任务
  为 ZR-007（独立用量面板与配额，ZRC-007 记 present）。
