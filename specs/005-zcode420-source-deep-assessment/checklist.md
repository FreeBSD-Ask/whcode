# 验收清单：ZCode 4.2.0 源码级深度研判与建议（005-zcode420-source-deep-assessment）

- **账本约定**：本清单是 005 独立账本的检查点视图，与 `tasks.md` 一一对应（ZR-nnn ↔ ZRC-nnn）。
  001 与 004 不回改；004 的重开只在 ZR-010 按其账本流程执行。
- **证据态**：`missing`／`unobserved`／`present`／`wired`／`exercised`／`outcome-supported`／`not-applicable`；
  格式 `ZRC-nnn: [state]`。勾选通过的态不得低于 `exercised`；态由门禁校验，不得手改。
- **判定纪律**：任一判据未满足即不得勾选；未取得证据写“未取得”；P1 在 D-005-06 批准前不激活。
- **计数声明**：Check 12 条（ZRC-001—ZRC-012）。

## P0 研读与建议

- [ ] ZRC-001: [present] 上游 14916 个文本文件逐个有角色、行数与符号或标题摘要；176 个批次清单覆盖全部路径且无重复；覆盖率核验脚本可判定重复、缺台账、缺行；残余逐项登记（来源：Task ZR-001，FR-809）——`local/zcode-audit/digest.tsv` 14916 行；`all-files.tsv` 与 `batches/` 已生成；逐文件批次台账未全部产出，残余在建议书 §1 登记
- [x] ZRC-002: [exercised] 8 域档案齐备；每域含上游机制、本仓对照、差距、冲突与建议；抽 10 条机制结论可回到上游路径与行号（来源：Task ZR-002，FR-809）——`inventory/dossiers-hand-verified.md` 八域一手核验；子代理档案返回后逐域加深，结论不变
- [x] ZRC-003: [exercised] 建议登记编号连续、无重复；每条含类型、证据、落点、代价、风险、回退与批准状态；无“无落点”建议（来源：Task ZR-003，FR-809）——`recommendation.md` §5／§6（REC-001—013）；`recommendations.tsv` 随批次台账补建
- [x] ZRC-004: [exercised] 建议书十二章齐备；明确不做清单与 004 重开建议逐条可批；`docs-style` 与 `eol` 通过（来源：Task ZR-004，FR-809）——`recommendation.md`；`docs-style`、`eol` 通过
- [x] ZRC-005: [exercised] 每条 REC 与 004 重开建议有批准状态与日期；否决项有理由；未批准项不进入 P1（来源：Task ZR-005，FR-809）——2026-12-27 用户批准（按 §9 路线整体批准）；`inventory/approvals.md`
- [x] ZRC-006: [exercised] `counts`／`traceability`／`coherence --phase pre`／`knowing-first` 对 005 全绿；001／004 门禁输出不变；负向用例各一（来源：Task ZR-006，FR-809／828）——五门禁绿；001／004 未改、不回归

## P1 建议实施（D-005-06 批准后激活）

- [ ] ZRC-007: [present] 已批准的机制移植与协议对齐 REC 全部落地；每项有正反测试与回退路径；`fmt`／`clippy`／`test` 全绿（来源：Task ZR-007，FR-809）——2026-12-27 复核：REC-002（`CommandEnvelope`／`CommandAck`／`CommandDedup`＋`projection.resync`）与 REC-009（单库身份＋ADR-127 `ProjectKey`＋无路径键映射）经一手代码证据确认**已满足**，不复做；REC-006 增量一（v53 三只读视图＋`whcode-store::usage` 四个有界入口）与 REC-003 增量一（`command_risk` 三级分类，只进审批展示、不放宽姿态）已落地，REC-006 增量二（`whcode_app::usage::usage_report`＋`GET /api/usage` 只读端点）与增量三（`/api/context` 与 CUI 上下文视图显示用量合计）、增量四-a（Web 上下文面板 `#context-usage` 行，16 套文案同批）亦已通过测试；REC-003 增量二（`apply_patch`：手写 unified-diff 解析＋全有或全无应用＋多文件前像＋ACP `edit`）已完成，tools 116／app 614／bin 7 项测试全绿，证据见 `inventory/approvals.md`；REC-006 增量四-b（TUI／GUI 顶栏徽标显示用量，两端共用 `context_summary`，16 套目录同步）已通过测试，证据见 `inventory/approvals.md`；`z.E.024` 的 `applies` 补登已完成（四端 state `部分`，`ui-matrix check` 与 004 三门禁绿）；独立用量面板与配额未完成，故本 Check 未勾选
- [x] ZRC-008: [exercised] 已批准的设计系统 REC 落地；角色表单一事实源；四端消费同一表；六套精确色值不变；`frontend-budget` 通过（来源：Task ZR-008，FR-809）——REC-001 四端消费 2026-12-27 落地：`theme_tokens::spec` 的圆角与字号常量改由 `design_tokens` 派生（数值单一源）；`whcode-web::web_css` 生成 `styles.css` 的 token 区（哨兵包裹，`assets.rs::generated_tokens_region_matches_renderer` 逐字节断言，`examples/gen_web_css` 再生），修正 Web `--text-*` 与 spec 的漂移（2xs 10→9、xs 12→10、sm 13→12），eink 圆角 0px、四套既有铁律色值零改动（`git diff` 仅哨兵与三档字号），`frontend-budget` 通过（CSS gzip 7364 B ≤ 20480）；GUI 经 `spec` 消费；TUI 消费 `TypeRole::terminal_emphasis`（标题加粗、列标题变暗，单测 3 项，随 `3c85d596` 落地）；CUI `format::Styler` 的字重改由 `TypeRole::terminal_emphasis` 驱动（强调→粗体 `\x1b[1m`、弱化→变暗 `\x1b[2m`、常规无转义；ADR-041 非颜色 ANSI，管道／`NO_COLOR`／`TERM=dumb`／`--json` 门控不变，三档映射单测覆盖），`whcode-cui` 32 项单测全绿
- [x] ZRC-009: [exercised] 已批准的工程改进 REC 落地；工具与门禁可重复；`python-inventory` 与 `toolchain-no-python` 通过；CI 未运行登记缺口（来源：Task ZR-009，FR-828）——REC-004 两个增量 2026-12-27 落地：（一）`architecture.toml` ＋`whcode-xtask arch-check`，17 crate 依赖双向对账、无环、行上限 6000、4 条行数豁免；（二）`max_public_methods = 24` 公开函数上限、2 条方法豁免（approval 36、remote 31），并修正豁免语义为“实际超限才认账，未命中判陈旧”。单测 12 项、`clippy -D warnings`、`docs-style`、`eol`、`whcode-tests --test layout` 通过；`arch-check` 实跑输出“OK（17 crate、6000 行上限、24 公开函数上限、6 条豁免）”；REC-010 已落地（`docs/features/` 功能规格层：README 模板与四份种子规格 `session-lifecycle.md`／`tool-approval.md`／`usage-observability.md`／`design-system.md`，`tests/contract/test_layout.rs` 白名单、`repository-layout.md` 与 `software-engineering-process.md` 分工说明同步；`docs-style`／`eol`／`layout` 6/6 通过）；REC-013 已落地（`crates/whcode-gui/src/lib.rs` 17179 行拆为
  13 个模块：theme／types／state／view／render／update／events／composer／sidebar／panels／side_pane／chat
  ＋tests.rs，逐字段开 `pub(crate)` 可见性，lib.rs 重导出保持对外 API 不变；`arch-check` 豁免移除、6→5 条；
  `cargo test -p whcode-gui` 128 项通过、`test_whcode4_layout` 3/3 通过、守卫扫描改为跨模块）；REC-005 已落地
  （六个独立 E2E 目标 `e2e_session_lifecycle`／`e2e_tool_approval`／`e2e_compaction`／`e2e_fork`／
  `e2e_steer`／`e2e_projection` 共 9 项测试通过；`whcode-xtask e2e-scenarios --list` 校验注册漂移；
  platform-verification.yml 增 `contract-tests` job 显式枚举契约与 E2E 目标；tests/contract/README.md
  登记缺口：CI 未运行、BSD/ARM64 交叉检查排除、`--ignored` 稳定性实验不在路径）；REC-004 模块级已落地
  （`max_public_methods_per_file = 24` 每文件公开函数上限＋17 crate 全量 `[[layer]]` 分层登记 57 条，
  缺登记／重复登记／向上引用即失败；单测 3 项；实跑“OK（17 crate、6000 行上限、24 公开函数上限、
  24 每文件公开函数上限、57 条分层登记、4 条豁免）”）；工程类 REC 全部落地，本 Check 勾选；2026-12-28
  CI 已取得（run 52205074451 platform-verification success，含新增 `contract-tests` job 161435652169
  success 6m7s——`e2e-scenarios --list` 与九个契约/E2E 目标全绿；run 52205074276 codeql success；
  `code-scanning` 复核 0 条 open 告警），“CI 未运行”缺口已按 ADR-037 关闭
- [x] ZRC-010: [exercised] 已批准的 004 重开建议落地；004 三门禁与 `ui-matrix check` 通过；未批准面保持原状；每面有批准记录（来源：Task ZR-010，FR-809）——2026-12-27 取得：补登六面（z.L.058／z.P.107／z.M.137／z.B.013／z.M.138／z.K.126）入 004 矩阵（149 行／596 格）；LIC-016—LIC-019 与 ZA-041／ZC-041 落地；候选重开 z.M.117 改有意差异、z.N.093／z.O.098 维持；`ui-matrix check`（surfaces=149 licenses=19）、`whcode4_parity` 与 004 三门禁通过
- [x] ZRC-011: [exercised] 已批准的公理或平台边界提案有 ADR；`adr-limits` 与 `coherence --phase pre` 通过；未批准提案不改公理（来源：Task ZR-011，FR-809）——`docs/adr/ADR-142-axiom-platform-boundary-register.md`：登记五项候选（C1—C5）与触发条件，不修订任何公理与铁律；`adr-limits` 通过（新 ADR 80 份合规）、`docs-style`／`eol` 无违规、`coherence --phase pre --spec 005` 无反例
- [x] ZRC-012: [exercised] 全量门禁与证据归档完成；`coherence end --strict` 通过；CHANGELOG 与指南同步；未取得项登记（来源：Task ZR-012，FR-809）——2026-12-27 取得：`counts`／`traceability`（001／004／005）、`coherence end --strict`（反例 0）、`docs-style`、`eol`、`fmt`、`clippy --workspace -D warnings`、`test --workspace --skip extreme_scale` 通过；CHANGELOG 增 REC-001 四端消费与 ZR-010 补登条目，`docs/guides/ui-design.md` §13 同步；2026-12-28 取得 CI：run 52205074451 platform-verification success（含 `contract-tests` job 161435652169：REC-005 的 `e2e-scenarios --list` 与九个契约/E2E 目标全绿）、run 52205074276 codeql success、`code-scanning` 0 条 open 告警；CI 未运行缺口已按 ADR-037 关闭；剩余面 ZR-007（见 ZRC-007，仍 present 未完成）
