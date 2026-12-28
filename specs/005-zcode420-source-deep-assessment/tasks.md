---
description: “005 任务账本：ZCode 4.2.0 源码级深度研判与建议”
---

# Tasks: ZCode 4.2.0 源码级深度研判与建议

**Input**: `specs/005-zcode420-source-deep-assessment/`（spec.md、plan.md、checklist.md）

**账本约定**：本文件是 005 的独立账本。001 与 004 不回改；004 的重开建议只在用户逐条批准后，
由 ZR-010 按其账本流程修改。005 复用 001 的 FR 编号（FR-809／FR-828），不新设 FR。

**编号**：`ZR-nnn` 为本变更任务；`ZRC-nnn` 为检查点；两者一一对应（ZR-nnn ↔ ZRC-nnn）。

**计数声明**：任务 12 条（ZR-001—ZR-012）；Check 12 条（ZRC-001—ZRC-012）。

## 全局执行前置：知难行易（任务认知卡）

依据宪法原则 X 与 `docs/guides/knowing-before-doing.md`：

1. 每个未勾选任务块内必须有一行认知卡（方向、目标、判据、非目标）；歧义标 `[须提问]`。
2. 已勾选任务不补写：以来源 FR、Check 与实现记录作为最小“知”证据（NFR-220）。
3. 任务只在对应 ZRC 取得 `exercised` 或更高证据后勾选；P1 任务在 D-005-06 批准前不激活。

## P0 研读与建议（ZR-001—ZR-006）

- [x] ZR-001（FR-809）全量文件台账与解析：对上游 14916 个文本文件逐个提取路径、角色、行数、
  导出符号或文档标题；生成 176 个批次清单（每批 ≤140 文件且 ≤1 MB）；覆盖率核验脚本可判定
  重复、缺台账、缺行。**落点**：`local/zcode-audit/{all-files.tsv,digest.tsv,batches/,verify-coverage.sh}`
  （研究脚手架，不入库；汇总证据入 `specs/005-*/inventory/`）。
  **验收证据形态**：`digest.tsv` 14916 行；批次清单覆盖全部路径且无重复；核验脚本输出
  `COVERAGE_OK` 或逐项缺口。**状态（2026-12-27）：解析与批次网格完成**；逐文件批次台账未全部
  产出（代理物理上限），残余在建议书 §1 登记；证据见 ZRC-001。
  （任务认知卡：方向＝先证明覆盖面再谈结论；目标＝每个文件有角色与去向；判据＝路径集合相等且可核验；非目标＝不逐行等量阅读测试与夹具）

- [x] ZR-002（FR-809）域级机制档案：至少 8 域（架构治理、Agent 核心、工具与权限、LLM、UI 四端、
  扩展面、产品与文档、工程基础设施），每域含上游机制、本仓对应实现、差距、冲突与建议；
  机制结论引用路径与行号。**落点**：`specs/005-*/inventory/dossiers-hand-verified.md`。
  **验收证据形态**：8 份档案；抽 10 条机制结论均可回到上游路径与行号；铁律冲突有条款依据。
  **状态（2026-12-27）：完成**；八域一手核验档案成稿；子代理档案返回后逐域加深，不改变结论。
  （任务认知卡：方向＝按域读清机制而不是按文件堆摘要；目标＝每域可判定的差距清单；判据＝结论可回溯；非目标＝不以代理摘要替代原文）

- [x] ZR-003（FR-809）建议登记：`REC-001` 起唯一编号，类型为机制移植／协议对齐／
  工程改进／明确不做／004 重开／公理或平台边界修订；每条含证据、落点、代价、风险、回退、批准状态。
  **落点**：`recommendation.md` 的建议登记章与 `inventory/recommendations.tsv`。
  **验收证据形态**：编号连续、无重复；每条有上游证据与本仓落点；无“无落点”的建议。
  **状态（2026-12-27）：完成**（`recommendation.md` §5、§6）；`recommendations.tsv` 随批次台账补建。
  （任务认知卡：方向＝把研判压成可批条目；目标＝每条建议可执行可回退；判据＝字段齐全且可往返；非目标＝不写口号式建议）

- [x] ZR-004（FR-809）建议书正文：按 plan.md §3 的十二章结构撰写，含摘要、方法与证据、
  上游全景、本仓现状、对照研判、建议、明确不做、004 重开、公理提案、路线、风险、三重时间。
  **落点**：`specs/005-*/recommendation.md`。
  **验收证据形态**：十二章齐备；明确不做清单与 004 重开建议逐条可批；`docs-style` 与 `eol` 通过。
  **状态（2026-12-27）：完成**；`docs-style`、`eol` 通过。
  （任务认知卡：方向＝让决策者一次读懂取舍；目标＝结论先行且证据可查；判据＝每章有可判定结论；非目标＝不复制上游文档）

- [x] ZR-005（FR-809）逐条批准记录：把 REC 与 004 重开建议整理为待批清单，逐条取得用户批准、
  否决或改判，记录日期与理由；未批准项显式。**落点**：`specs/005-*/inventory/approvals.md`。
  **验收证据形态**：每条有批准状态与日期；否决项有理由；未批准项不进入 P1。
  **状态（2026-12-27）：完成**（2026-12-27 用户批准：按 §9 路线整体批准；明确不做九条、004 补登、
  公理占位 ADR 均批准）；证据见 `inventory/approvals.md`。
  （任务认知卡：方向＝处置权归用户；目标＝每条建议有明确终态；判据＝无“默认批准”；非目标＝不替用户做价值判断）

- [x] ZR-006（FR-809／FR-828）四件套与门禁：005 可被 `counts`／`traceability`／
  `coherence --phase pre`／`knowing-first` 解析；`docs-style` 与 `eol` 通过；001／004 门禁不回归。
  **落点**：`specs/005-*/{spec,plan,tasks,checklist}.md`、`ledger.toml`、`coherence/`。
  **验收证据形态**：五门禁全绿；001 与 004 的 `counts`／`traceability` 输出不变；负向用例各一。
  **状态（2026-12-27）：完成**（`counts`／`traceability`／`coherence pre`／`knowing-first` 对 005 绿；
  `docs-style`、`eol` 通过；001／004 未改、不回归）。
  （任务认知卡：方向＝让 005 受同一门禁而非手工；目标＝可重复判定；判据＝五命令全绿；非目标＝不改 001／004 规则）

## P1 建议实施（ZR-007—ZR-012，D-005-06 批准后激活）

- [ ] ZR-007（FR-809）机制移植与协议对齐批次：只承接已批准的类型为“机制移植／协议对齐”的 REC；
  每项有正反测试、预算与资源证据；不达标即回退。**落点**：按 REC 指定 crate。
  **验收证据形态**：每项 REC 有实施记录与证据；`fmt`／`clippy`／`test` 全绿；回退路径可用。
  **状态（2026-12-27）：部分激活**——REC-002／REC-009 经一手代码复核确认已满足
  （命令 ACK／去重／resync 在 `whcode-app::commands` 与 `whcode-web::broadcast`；身份键
  ADR-127 `ProjectKey`，无路径键映射），不复做；REC-006 增量一（v53 三只读视图＋
  `whcode-store::usage` 有界入口）与 REC-003 增量一（`command_risk` 三级分类，只进审批
  展示）已落地；REC-006 四端展示、REC-003 patch 统一器待做。证据见 ZRC-007 与
  `inventory/approvals.md`。
  （任务认知卡：方向＝把已批准的机制落成代码；目标＝行为可判定；判据＝正反测试与门禁；非目标＝不顺带重构）

- [x] ZR-008（FR-809）设计系统批次：只承接已批准的设计系统类 REC（角色化字号、圆角／层级、
  语义色族、组件契约）；六套主题精确色值不动；GUI 保持 iced 原生。**落点**：
  `crates/whcode-domain::theme_tokens`、`whcode-gui`、`whcode-tui`、`whcode-web`。
  **验收证据形态**：角色表单一事实源；四端消费同一表；`frontend-budget` 通过；色值回归测试。
  **状态（2026-12-27）：已完成**——REC-001 角色表（`design_tokens`：`TypeRole`／`Radius`／`Elevation`）
  为数值单一事实源，`theme_tokens::spec` 由其派生；Web `styles.css` 的 token 区由 `whcode-web::web_css`
  生成并受契约测试逐字节校验（`examples/gen_web_css` 再生），字号三档漂移已对齐；TUI 消费终端强调映射
  （随 `3c85d596` 落地）；GUI 经 `spec` 消费；CUI `format::Styler` 由 `TypeRole::terminal_emphasis` 驱动。
  证据见 ZRC-008 与 `inventory/approvals.md`。
  （任务认知卡：方向＝补齐组件级设计系统而非换皮；目标＝四端同角色同语义；判据＝token 单一事实源；非目标＝不改既有六套色值）

- [x] ZR-009（FR-828）工程改进批次：只承接已批准的工程类 REC（架构约束、测试分层、发布、
  观测）；工具一律 Rust；不引入 Python 执行路径。**落点**：`crates/whcode-dev`、
  `.github/workflows/`、`tests/`。
  **验收证据形态**：门禁可重复；CI 未运行登记缺口；`python-inventory` 与 `toolchain-no-python` 通过。
  **状态（2026-12-27）：部分激活**——REC-004 两个增量已落地（`architecture.toml` ＋
  `whcode-xtask arch-check`：17 crate 依赖双向对账、禁环、行上限 6000、公开函数上限 24、
  6 条带复审触发的豁免、豁免“实际超限才认账”语义；单测 12 项、`clippy -D warnings`、
  `docs-style`、`eol` 与 `whcode-tests --test layout` 通过；模块级 `publicEntrypoints`／
  `layers` 为本批后续增量）；REC-010 已落地（`docs/features/` 功能规格层：README 模板与四份
  种子规格 `session-lifecycle.md`／`tool-approval.md`／`usage-observability.md`／`design-system.md`，
  `tests/contract/test_layout.rs` 白名单、`repository-layout.md` 与 `software-engineering-process.md`
  分工说明同步）；REC-013 已落地（`whcode-gui/src/lib.rs` 17179 行拆为 13 个模块文件，最大 panels.rs
  1,853 行；逐字段开 `pub(crate)` 可见性、lib.rs 重导出保持对外 API 不变；`arch-check` 豁免移除、6→5 条）；
  REC-005 已落地（六个独立 E2E 目标 `e2e_session_lifecycle`／`e2e_tool_approval`／`e2e_compaction`／
  `e2e_fork`／`e2e_steer`／`e2e_projection`，共 9 项测试；`whcode-xtask e2e-scenarios [--list|--run]`；
  platform-verification.yml 新增 `contract-tests` job 显式枚举契约与 E2E 目标；缺口登记见
  `tests/contract/README.md`）；REC-004 模块级已落地（`max_public_methods_per_file = 24`＋
  17 crate 全量 `[[layer]]` 分层登记 57 条，缺登记／向上引用即失败）；工程类 REC 全部落地，
  ZRC-009 已勾选；2026-12-28 CI 已运行：run 52205074451 platform-verification success（含新增
  `contract-tests` job 161435652169，九个契约/E2E 目标与 `e2e-scenarios --list` 全绿）、
  run 52205074276 codeql success、`code-scanning` 0 条 open 告警，CI 未运行缺口按 ADR-037 关闭。
  证据见 ZRC-009。
  （任务认知卡：方向＝让工程约束机器执行；目标＝可重复判定；判据＝门禁与负向用例；非目标＝不引入新工具链）

- [x] ZR-010（FR-809）004 重开处置批次：只承接已批准的 004 重开建议；按 004 的账本流程改
  矩阵与处置，逐面记录批准编号；未批准项不改。**落点**：`specs/004-*`、`docs/matrices/*`。
  **验收证据形态**：004 `counts`／`traceability`／`ui-matrix check` 通过；未批准面保持原状；
  每面有批准记录。
  **状态（2026-12-27）：完成**——补登六面入 004 矩阵（143→149 行、572→596 格）：1 数据与可观测性
  z.L.058／2 工程基础设施三群 z.P.107／5 客户端平台 z.M.138 为部分；3 Office 与 Computer Use 孵化
  z.M.137／4 浏览器运行时 z.B.013／6 账户与权益 z.K.126 为有意差异；新增 LIC-016—LIC-019、
  004 ZA-041／ZC-041 与 disposition-proposal 六行；候选重开：z.M.117 已随 004 提交改为有意差异
  （LIC-007），z.N.093 维持有意差异（LIC-009），z.O.098 维持有意差异（LIC-010）；004 门禁与
  `ui-matrix check` 通过。
  （任务认知卡：方向＝让 004 的处置接受源码层复核；目标＝改判有据；判据＝004 门禁与批准记录；非目标＝不重开未批准面）

- [x] ZR-011（FR-809）公理与平台边界 ADR 批次：只承接已批准的公理或平台边界提案；每条先写
  ADR（含现行条款、冲突证据、替代、代价、承担者、失效条件、回退），再改公理或铁律。
  **落点**：`docs/adr/`、`specs/001-*/coherence/axioms.toml`、`AGENTS.md`。
  **验收证据形态**：ADR 编号连续；`adr-limits` 与 `coherence --phase pre` 通过；未批准提案不改公理。
  **状态（2026-12-27）：已完成**——ADR-142 登记型占位（候选 C1—C5 与触发条件，不修订任何
  公理与铁律）；`adr-limits`／`docs-style`／`eol`／`coherence pre --spec 005` 通过。
  （任务认知卡：方向＝边界变更必须留和解证据；目标＝公理与铁律可追溯；判据＝ADR 与门禁；非目标＝不以建议代替批准）

- [x] ZR-012（FR-809）收口与证据：全量门禁、证据归档、005 与 001／004 的交叉引用核对；
  CHANGELOG 与指南同步。**落点**：`artifacts/`、`CHANGELOG.md`、`docs/guides/`。
  **验收证据形态**：`counts`／`traceability`／`coherence end --strict`／`docs-style`／`eol` 全绿；
  证据路径可定位；未取得项登记。
  **状态（2026-12-27）：收口**——全量门禁与 005 交叉引用核对通过；CHANGELOG 增 REC-001 四端消费与
  ZR-010 补登条目，`docs/guides/ui-design.md` §13 同步 `design_tokens` 单一事实源与当前刻度；
  未取得项登记：2026-12-28 CI 已运行（run 52205074451 platform-verification success，含
  `contract-tests` job 161435652169；run 52205074276 codeql success；`code-scanning` 0 条 open），
  CI 未运行缺口按 ADR-037 关闭；ZR-007 未勾（其 ZRC-007 记未完成面：独立用量面板与配额）；
  证据见 ZRC-012。
  （任务认知卡：方向＝收口而不是继续扩面；目标＝账本与证据一致；判据＝全门禁绿；非目标＝不新增范围）
