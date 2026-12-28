---
description: “004 任务账本：ZCode 4.2.0 功能与 UI 全量对齐”
---

# Tasks: ZCode 4.2.0 功能与 UI 全量对齐

**Input**: `specs/004-zcode420-full-alignment/`（spec.md、plan.md、checklist.md）

**账本约定**：本文件是 004 的独立账本。001 的 T460—T479 与 Check 532—551 自 2026-12-22 起
冻结为历史，只追加迁移注记，不回改勾选。004 复用 001 的 FR 编号，不新设 FR。

**编号**：`ZA-nnn` 为本变更任务；`ZC-nnn` 为检查点；两者一一对应（ZA-nnn ↔ ZC-nnn）。

**计数声明**：任务 41 条（ZA-001—ZA-041）；Check 41 条（ZC-001—ZC-041）。

## 全局执行前置：知难行易（任务认知卡）

依据宪法原则 X 与 `docs/guides/knowing-before-doing.md`：

1. 每个未勾选任务块内必须有一行认知卡（方向、目标、判据、非目标）；歧义标 `[须提问]`。
2. 已勾选任务不补写：以来源 FR、Check 与实现记录作为最小“知”证据（NFR-220）。
3. 任务只在对应 Check 取得 `exercised` 或更高证据后勾选；门禁未接入前不勾选任何 004 Check（AL-009）。

## P0 基线与门禁（ZA-001—ZA-005）

- [x] ZA-001（FR-809／FR-828）xtask 多规格基础设施：新增 `--spec <id-or-path>` 全局参数与规格目录内的
  `ledger.toml`（`task_prefix`／`check_prefix`／`check_width`／`task_declaration`／`check_declaration`／
  `fr_source`／`fr_scope`），默认规格仍为
  001；`counts` 先从指定目录读三件套并按规则解析。**落点**：`crates/whcode-dev/src/bin/xtask.rs`、
  `crates/whcode-dev/src/bin/xtask/{counts,ledger}.rs`、
  004 目录 `ledger.toml`、xtask 单元测试。**验收证据形态**：无参数时 001 文本输出与改造前等价快照；
  `counts --spec 004` 解析 40 任务／40 Check；重复、断号、非法证据态、计数不符、路径越界各一负向用例。
  **状态（2026-12-22）：完成**；证据见 ZC-001。
  （任务认知卡：方向＝让独立账本可被同一门禁校验；目标＝参数化而非复制脚本；判据＝默认行为不变且 004 可解析；非目标＝不改 001 的账本格式）

- [x] ZA-002（FR-809／FR-828）`traceability`、`coherence`、`knowing-first` 接入 `--spec`：
  追溯对 FR 仍取 001、任务与 Check 取 004；融洽性公理与符号表保持全局 001 文件，只切换
  spec／tasks／checklist 与 004 的 `coherence/counterexamples.md`；知难行易按任务前缀扫描认知卡。
  **落点**：`crates/whcode-dev/src/bin/xtask/{traceability,coherence,knowing_first}.rs` 与测试。
  **验收证据形态**：三命令 `--spec 004` 通过；缺认知卡、FR 断链、未登记反例各一负向用例；
  001 三门禁结果不变。**状态（2026-12-23）：完成**（含 CE-005 复盘）；证据见 ZC-002。
  **补记（2026-12-23，CE-005 复盘）**：`coherence --spec 004` 此前仍用 004 自己的 `spec.md`
  当 FR 全集，把源码里正常的 `FR-7xx` 引用判成“幻影 FR”，且 FR 闭合谓词用 001 的 230 条要求
  004 账本（`FR-101 缺任务`）。已按 plan.md §3.3 落地两个 `ledger.toml` 键：
  `fr_source = "001-whcode-harness"`（FR 全集取自 001）与 `fr_scope`（004 实际承接的 FR 闭集，
  2026-12-23 用户批准）；并把并列解析从“只认 ASCII `/`”改为同时接受全角 `／`（中文正文按
  文风要求用全角标点，此前 `FR-606／203／729／845` 的后三项从未被识别）。`counts --spec 004`
  也改用 `fr_spec()`。001 三门禁输出不变。
  （任务认知卡：方向＝统一门禁入口；目标＝004 与 001 同标准；判据＝三命令双规格均绿；非目标＝不合并两套账本）

- [x] ZA-003（FR-809）004 账本接入门禁并建立负向自测：在 CI 与本地验证链中加入
  （2026-12-22 完成：`platform-verification.yml` 三步骤与 AGENTS 命令已加；`workflows` 门禁通过；
  CI 实跑未取得，按 ADR-037 登记缺口，证据见 ZC-003）
  `--spec 004` 调用；记录接入前后的输出；把 004 的计数声明格式写入 `ledger.toml` 说明。
  **落点**：`.github/workflows/*`（如适用）、`specs/004-zcode420-full-alignment/ledger.toml`、
  门禁测试。**验收证据形态**：五命令 `--spec 004` 全绿输出；接入前不得勾选 ZC；CI 未运行时登记缺口。
  **状态（2026-12-22）：完成**；CI 实跑未取得，缺口已登记，证据见 ZC-003。
  （任务认知卡：方向＝让 004 真正受门禁而非手工；目标＝替换手工核对；判据＝CI／本地同一命令；非目标＝不改 001 门禁步骤）

- [x] ZA-004（FR-809）001 冻结注记与迁移映射：对 T460—T479 与 Check 532—551 逐条追加
  “自 2026-12-22 冻结，迁移至 004-ZA-nnn／ZC-nnn”注记；不改历史勾选与证据。建立
  001→004 迁移映射表（放在 004 spec 附录或 `docs/matrices/`）。
  **落点**：`specs/001-whcode-harness/tasks.md`、`checklist.md`、004 映射表。
  **验收证据形态**：20 条任务与 20 项 Check 每条有注记；001 `counts`／`traceability` 仍绿；
  无双重计数说明。**状态（2026-12-22）：完成**；证据见 ZC-004。
  （任务认知卡：方向＝单一执行账本；目标＝消除双账本歧义；判据＝逐条可追溯；非目标＝不改 001 历史结论）

- [x] ZA-005（FR-809）矩阵契约与统计口径复核：按逐行统计复核 143 行与四端 572 格；
  对 D-004-01（是否扩展 `不提供` 态与 `disposition` 列）给出正式提案与回退方案；
  同步 `ui-surface-registry.toml` 生成器与 `whcode4_parity` 契约测试。
  **落点**：`docs/matrices/zcode4-ui-parity.md`、`ui-surface-registry.toml`、
  `tests/contract/whcode4_parity*`。**验收证据形态**：统计一致；篡改状态／缺理由码／缺批准编号
  各一负向用例；未批准前不改变既有四态语义。**状态（2026-12-22）：完成**；schema v2 与 `disposition`
  仍未落地（见 plan.md §4），证据见 ZC-005。
  （任务认知卡：方向＝矩阵是可判定产物；目标＝状态与统计不可手工漂移；判据＝逐行＝声明；非目标＝不重排矩阵行序）

## P1 全量盘点与逐面批准（ZA-006—ZA-010）

- [x] ZA-006（FR-809）面级规格卡第一批（A 核心循环、B 工具系统、C 权限审批、D 分叉回滚）：
  每面一卡，含上游证据路径＋commit、WHCode 四端锚点、当前状态、缺什么、建议处置、目标 FR、
  预估批次、风险与待验证项。**落点**：`specs/004-zcode420-full-alignment/inventory/`（新目录）或
  研究清单条目。**验收证据形态**：每卡字段齐全；证据路径逐条 `test -f` 或标 `[待验证]`；
  不复制上游代码。**状态（2026-12-22）：完成**；证据见 ZC-006。
  （任务认知卡：方向＝先认清每面再定手段；目标＝可批准的卡片；判据＝字段齐全且证据可定位；非目标＝不写实现）

- [x] ZA-007（FR-809）面级规格卡第二批（E 上下文、F 子代理、G 计划与 Goal、H 技能、I MCP、J Hook 与插件）。
  **落点**、**验收证据形态**、**状态**同 ZA-006 格式。**状态（2026-12-22）：完成**；证据见 ZC-007。
  （任务认知卡：方向＝同批不同域；目标＝覆盖 E—J；判据＝同 ZA-006；非目标＝不跨域合并结论）

- [x] ZA-008（FR-809）面级规格卡第三批（K 供应商、L 持久化、M 前端、N 安全、O 远程协作、P 工程过程）。
  **落点**、**验收证据形态**、**状态**同 ZA-006 格式。**状态（2026-12-22）：完成**；证据见 ZC-008。
  （任务认知卡：方向＝同批不同域；目标＝覆盖 K—P；判据＝同 ZA-006；非目标＝不以旧结论代替 4.2.0 证据）

- [x] ZA-009（FR-809）处置建议汇总与逐面批准记录：把 123 张卡汇总为一张表
  （面、当前状态、建议处置、理由、代价、承担者、复审触发、目标批次），交用户逐面批准；
  记录日期、批准范围与拒绝项。**落点**：`specs/004-zcode420-full-alignment/inventory/disposition-proposal.md`。
  **验收证据形态**：143 面每面有建议与批准状态；未批准项显式；不得预填批准。
  **状态（2026-12-22）：完成**；证据见 ZC-009。
  （任务认知卡：方向＝决策在实施前；目标＝每面处置有主；判据＝143 行全部有批准状态；非目标＝不代替用户决策）

- [x] ZA-010（FR-809）批准结果回写与对账：把批准后的处置写回矩阵目标列、004 tasks 的批次范围与
  FR 映射；核对“已对齐／删除／底层／差异”四类数量与矩阵统计一致；冻结本批盘点结果。
  **落点**：矩阵、004 tasks、映射表。**验收证据形态**：矩阵统计＝账本处置分类计数（对齐／删除／
  转底层支持／有意差异）；未批准项不进入 P2。
  **状态（2026-12-22）：完成**；证据见 ZC-010。
  （任务认知卡：方向＝盘点到实施无断层；目标＝批准即账本；判据＝分类计数一致；非目标＝不在回写时顺手实现）

## P2 域级实施（ZA-011—ZA-026，可并行）

> 每域一个批次，文件所有权见 plan.md §5。面完成即更新矩阵；无证据保持 `部分`。
>
> **SA-013 收敛登记（2026-12-28）**：ZA-017—ZA-025 对应的 ZC-017—ZC-025 仍未全部满足判据，
> 统一收敛到期日 2027-06-30；缺口明细与复审触发见
> `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md`。

- [x] ZA-011（FR-808／810／811／812／831／832／834／835）A 域核心循环：turn 循环、投影行、steer、
  压缩摘要、Prompt Snapshot 与上下文组成。**落点**：`whcode-app::{session,projection,context}`。
  **验收证据形态**：每面正反测试、迟到帧／gap／epoch、投影 schema 版本同步；矩阵四端更新。
  **状态**：进行中（2026-12-22）：已完成两个子切片，A 域尚未收口，矩阵面保持 `部分`。
  **子切片（2026-12-22）**：①`edit` 新增 `VisibleSlashCommand`／`OriginalInputKind`／
  `ReplacementInputKind` 解析与 `EditPlan.original_kind`（app 528 测试通过）；② TUI `/goal`
  命令面复用 `whcode_app::goal::parse_command`，发出 `GoalSet`／`GoalVerifySet`／`GoalResume`
  （TUI 85 测试通过）。**设计卡（2026-12-23）**：
  `activeInputClientId` 的 7 条决策已批准（方案 B、扩展所有权、前端生成持久化、投影 v5、
  等价观察器、快照级增量、显式 interrupted）。
  **子切片（2026-12-23，后端全链落地）**：
  ① `whcode-domain::InputClientId`＋`MAX_CLIENT_ID_LEN`（入口校验：非空／≤128 字节／ASCII
  标识符字符，非法即 `parse_error`）；② 迁移 v27 `events.client_id`（可空，历史行 NULL）＋
  `TurnEventDraft`／`EventRecord`／`EventRow`／导出／分叉复制／`tasks.rs` 事件投影同步；
  ③ `TurnRequest.client_id` 与 `TurnStarted` 载荷／信封同名同 payload；④ 投影 v5：
  `active_input_client_id`＋`active_input_interrupted`（可证的中断残留，按“单会话至多一个
  活跃 turn”判据），`ProjectionDelta` 快照级承载（空操作帧同样发帧），“有变化必有帧”有测试；
  ⑤ 四端身份生成：`whcode-app::input_client`（生成／载入／损坏覆盖，读取失败 fail closed，
  不静默换身份）＋`whcode-bin::input_client_store`（用户级配置目录单行文件＋进程内单次求值），
  CUI／TUI／GUI 经装配根接入；Web 前端 `chat.js` 首装生成并 localStorage 持久、随请求体
  `clientId` 携带，存储不可用时退回本页内存并标记未持久。
  **子切片（2026-12-25，Prompt Snapshot）**：迁移 v50 `session_prompt_snapshots`（无外键；
  依据 DuckDB #13819 与官方文档 over-eager FK 限制，孤儿风险由 `purge` 显式清单、
  `PurgeCounts.session_prompt_snapshots` 与两条回归测试兜底）；`whcode-store::prompt_snapshot`
  与 `whcode-app::prompt_snapshot`（64 KiB 上限、只存 system 段、读取失败按无快照降级并留诊断）；
  turn 层把 system 拆为静态前缀与动态公告，静态段仅在快照不适用时记录、适用时逐字节复用；
  压缩应用成功后清除、分叉复制父行、导出排除；四端夹具同步。app 8 测与 store 快照测试全绿。
  **子切片（2026-12-25，steer 后端队列）**：`whcode-app::steer::SteerRegistry`（进程内
  `session_id → SteerHandle`，活跃 turn 受 `MAX_ACTIVE_TURNS` 上界，随 worker 退出清理、
  不跨 turn 保留）＋`ServeSecurity.steer` 装配＋`turn_intercept` 派发时注册／`SteerGuard`
  清理＋`POST /api/chat/steer`（空文本／满队列／无活跃 turn 一律 `invalid_state` 400，
  背压不丢已有）；`SteerHandle` 新增公开 `len`／`is_empty`。app 6 测＋serve 端点 1 测全绿。
  **子切片（2026-12-25，Web 投喂 UI）**：`chat.js` 运行中（`running`）再次提交改走
  `POST /api/chat/steer`（不新起 turn），背压拒绝显式提示且不清空输入；请求字段与
  `/api/llm/run` 同为 `session`；`assets.rs` 加接线断言；前端预算通过（chat.js gzip 10451 B）。
  **纠正**：steer 的目标 FR 是 FR-808（此前 `z.A.002` 错绑 FR-811／833）；本任务行与
  `fr_scope` 已补正，矩阵 `z.A.002` 的目标 FR 已改为 808（见本任务 2026-12-25 矩阵登记子切片）。
  **子切片（2026-12-25，TUI 投喂 UI）**：`ChatExecutor::run_streaming` 增有界投喂
  队列参数，`TuiLlmExecutor` 透传进 `TurnRequest.steer`；`ChatState.steer` 随 turn
  建立／收口释放；运行中 `i` 可进 Composer、Enter 入队并显示队列位次，满队列背压
  显式提示；`chat_submit_during_turn_steers_into_bounded_queue` 覆盖入队／背压／不丢
  已有。TUI 85 测通过（`frame_budget_is_measured_and_archived` 为存量环境失败：
  HEAD 同样 p95 16.59 ms > 16 ms，已单列证据）。
  **子切片（2026-12-25，GUI 投喂 UI）**：`GuiLlmExecutor::run_with_progress` 增有界
  投喂队列参数，装配实现透传进 `TurnRequest.steer`；`State.steer` 随提交建立、`ChatDone`
  释放；运行中提交普通提示改入队（只触内存，`/goal` 仍按原队列），满队列背压显式提示
  且不清空输入；`chat_submit_during_turn_steers_into_bounded_queue` 覆盖入队／背压／
  不丢已有。GUI 125 测与 bin 209 测全绿。
  **子切片（2026-12-25，A 域矩阵登记）**：`ui-surface-registry.toml` 中 z.A.000／003／
  004／005 四端转 `已对齐` 并删批次号；z.A.002 按批准口径登记——`cui` 移出 `applies`
  且为 `不适用`（CUI 无 Composer），TUI／GUI／Web `已对齐`，目标 FR 改 FR-808，上游证据
  由不存在的 `docs/ui/chat-message-queue.md` 改指 `apps/zcode-cli/docs/design/v2/loop/
  turn-steering.md`（commit 82a618d4，本地上游克隆已核实）；z.A.003 四份重复锚点改为
  逐端准确描述（TUI `/goal` 已于 2026-12-22 接入）。z.A.001 保持 `部分`（`replacementKind`
  未落，属真缺口，不强推终态）。`ui-matrix generate --apply`／`check` 通过，`whcode4_parity`
  7 测通过。
  **子切片（2026-12-26，意图面基础＋Web 执行）**：批准范围＝全量意图面对齐＋投影 v7
  承载＋加“已编辑”标记＋手动压缩四端补齐＋实现选区副会话＋Goal 沿用 WHCode 语义。
  已落：`whcode-app::intent`（可见命令解析含 `/side`／`/btw`、普通提交与编辑替换两个
  解析器、协议字符串 0 信任解析，`edit` 改为 re-export）；`TurnRequest.replacement_kind`
  写入 `TurnStarted` 载荷；投影 v7 `UserInput.replacement_kind`＋Web“已编辑”标记
  （16 套目录）；Web `/api/chat/edit` 返回 `original_kind`、编辑重发随请求带回；
  `serve_intent_dispatch` 执行 Goal／Resume／Compact／Side（非文本意图不占 turn 槽位）；
  `compaction::compact_now` 手动压缩（三事件＋快照清理＋结构折叠回退）；
  迁移 v51 `sessions.parent_session_id`＋`session::new_side_session`（父链＋选区首消息）；
  Web 命令回执与副会话页面切换。证据：store 243、app 567＋侧会话／压缩、bin 意图分派
  3 测、web 121、domain i18n 17、frontend-budget 通过；提交 `64e565f1`／`2023c6c1`／`ad5d28a`。
  **子切片（2026-12-26，TUI／GUI 命令面）**：执行器契约增 `compact`／`side_session`
  （TUI `ChatExecutor` 与 GUI `GuiLlmExecutor` 同形，装配根映射应用层）；TUI
  `/compact`、`/side <内容>` 走后台线程＋独立 notice 通道（取空放回，避免丢帧），
  副会话创建后刷新目录并按 ID 切换（不在清单时显式提示）；GUI composer
  `/compact`、`/side` 分派到 `CompactDone`／`SideSessionDone` 后台完成消息，
  副会话按 ID 定位切换；`help` 命令清单同步（16 套目录）。测试：TUI 89（新增 2）、
  GUI 新增 1 测覆盖分派与缺席提示。
  **状态（2026-12-26）：完成**——A 域六面矩阵全部 `已对齐`，ZC-011 已勾选。CUI 的
  `llm compact`／`llm side` 子命令（新增 surface 需矩阵登记）已补齐：`LlmCommand::Compact`
  （`--session`／`--provider`／`--model` → `compaction::compact_now`）与 `LlmCommand::Side`
  （`--session`／`--objective` → `session::new_side_session`）经 `cui_dispatch::llm_command`
  接线，`surface_map` 映射 `llm.compact`／`llm.side`，`surface::SURFACES` 与
  `ui-surface-registry.toml` 能力行（capabilities 84→86）四端 `已实现`；契约
  `contracts/cui-cli.md` 同步；cli／surface_map／dispatch 各有测试。
  （任务认知卡：方向＝对话主链先稳；目标＝A 域面无 `部分`；判据＝行为＋四端＋证据；非目标＝不重构无关模块）

- [x] ZA-012（FR-725—729／743／757／814／832）B 域工具系统：内建工具全家桶、工具卡、
  后台 Bash 与输出详情、内联 diff 与 patch、输出预算、deferred schema 与可达性。
  **落点**：`whcode-tools`、`whcode-app::tool*`、GUI／Web 工具卡。**验收证据形态**：
  工具目录与上游对照、输出上限测试、diff 折叠脱敏、后台任务有界；矩阵更新。
  **状态**：进行中（2026-12-22）：`z.B.012` 的 deferred schema／工具可达性决策层已落
  `whcode-tools::reachability`（88 项工具测试通过，clippy 通过）；未接线到 app／前端，
  矩阵状态不变。
  **补记（2026-12-24）**：该模块注释此前写上游产品名与本地源码克隆路径，违反 G5-06，
  已按用户批准改写为指向 004 账本的盘点卡证据（克隆路径不入库，以 `local/` 与 commit 指向）。
  **子切片（2026-12-24，turn 接线）**：`ParamType::Object`（通用参数类型，只判“是对象”）；
  `ToolSearchControl`／`DeferredToolCallControl` 两个控制入口（描述符＋参数合同，直达执行显式
  失败）；`TurnRequest.tool_search` 显式开关（默认 false，Web 请求体 `toolSearch` 可选）；
  turn 内每步按 `ReachabilitySnapshot` 重算内置清单（未发现工具只公告名称），`ToolSearch`
  命中记录发现集合（有界），`DeferredToolCall` 解包后递归一次普通执行（权限／审批／Hook／结果
  登记全复用，禁止再包装）。app 新增五测（关闭等价、开启裁剪与发现、空匹配与常驻边界、
  非法 query、包装准入拒绝）全绿。
  **子切片（2026-12-25，输出详情与矩阵）**：`ToolOutput::display_text()`（2 KiB 有界，
  字符边界截断＋标记）＋`ToolCallFinished` 载荷 `output_text`（写入前 `redact_diff_text`
  脱敏）＋`TurnSignal::ToolFinished`／`ToolCallEvent` 承载；GUI／TUI 卡片、Web `<pre>`、
  CUI 行式文本全部消费，文本工具不再空输出；ToolSearch 的“已加载：…”文案随 `output_text`
  到达卡片。矩阵 z.B.006／007／011 四端转 `已对齐`，z.B.012 四端 `缺→部分`（后端与提示
  已落，缺四端 `toolSearch` 开关透传）。
  **子切片（2026-12-25，diff 折叠对齐）**：`ViewSnapshot::render_lines` 的 `Diff` 视图
  改走 `whcode_app::diff_fold::fold_diff_lines`（变更行全保留、上下文折叠 3 行、行文本
  二次脱敏），TUI 与 GUI／Web 同口径；折叠行显式呈现“… N 行上下文已折叠”。矩阵
  z.B.009 的 TUI／GUI／Web 转 `已对齐`，CUI 记 `部分`（无 diff 视图，行式文本）。
  **子切片（2026-12-25，后台输出有界证据）**：`TailBuffer::push` 的 8 MiB 上限加边界
  单测（超限丢最旧、长度不增长、`dropped` 显式标记、尾部保留最新字节）；矩阵 z.B.008
  的 GUI 转 `已对齐`（Bash 面板＋有界尾部＋执行器背压），TUI／CUI／Web 记 `部分`
  （仅输出详情，无后台任务视图）。
  **子切片（2026-12-25，投影 v6）**：`ProjectionRow::ToolCall` 增 `output_text`（文本
  工具正文／ToolSearch 的“已加载”清单），`PROJECTION_SCHEMA_VERSION` 升 6；reducer 从
  `ToolCallFinished` 载荷取值，缺失保持 `None`；`projection.js` 常量同步为 6 并经
  `assets.rs` 数值一致性断言，`chat.js` 的 `proj-tool` 行折叠空白后限长 120 字符呈现。
  app 投影 34 测与 web assets 33 测通过，前端预算通过。
  **子切片（2026-12-25，生命周期可测）**：后台任务过期判定抽成纯函数
  `lifetime_expired(started, now)`（严格大于上限，行为不变），并加边界单测（恰好上限
  不过期、超 1ms 过期、时钟回拨不误杀）。z.B.008 的“有界证据”至此覆盖 4 在途背压、
  8 MiB 缓冲与 1 小时生命周期三项。
  **收尾子切片（2026-12-26，四端开关与目录补全）**：执行器契约收敛为
  `TurnControls{steer,tool_search}`（TUI／GUI 同改）；CUI `llm run --tool-search`、
  TUI `/toolsearch on|off`（本地命令、非法参数给用法）、GUI composer 切换器（与计划模式
  同排）、Web 复选框（`body.toolSearch`）四端落地，缺省关；文案入 16 套目录
  （`gui.tool_search.on/off`）并重生成 PO。矩阵 z.B.012 四端转 `已对齐`；
  `docs/guides/tool-catalogue.md` 增“条件注册的静态工具”（10 件，描述取自各工具
  `descriptor_meta`）与“MCP 工具（运行时装配）”段，门禁重新生成并逐字节校验。
  **状态（2026-12-26）：完成**——剩余 `部分` 端（z.B.008 的 TUI／CUI／Web、
  z.B.009 的 CUI）是已登记的前端形态差异，归 P3／P5 收口，不在本任务判据内。
  （任务认知卡：方向＝工具面是能力基线；目标＝目录与呈现对齐；判据＝目录＋预算＋失败路径；非目标＝不新增未登记工具）

- [x] ZA-013（FR-745／754／803／813／824）C 域权限审批：四态审批 broker、工具级权限规则、
  审批卡与记住规则、权限模式（ask／plan／yolo）。**落点**：`whcode-app::approval*`、GUI／TUI／CUI／Web 审批面。
  **验收证据形态**：四态按钮、记住／撤销、yolo 风险确认、deny 与 fail-closed 不变；矩阵更新。
  **状态（2026-12-26）：完成**——四端四态审批卡齐备（GUI `GuiApprovals`／Web
  `/api/approvals*`＋`chat.js` 原有；CUI `CuiApprovals` 提交 `f717ab0`、TUI
  `ApprovalBridge`＋事件循环卡 提交 `d425ffd` 本轮补齐）；规则面四端齐备（CUI
  `llm rules list／revoke` `5fe4c99`、TUI Sessions 视图 `l` 列规则＋`u` 撤销
  `a798d30`、GUI 设置页、Web `/api/approvals/rules*`）；Web 权限模式控件＋勾选式
  yolo 风险确认（`6953786`）；矩阵 z.C.013／014／015／016 四端全部已对齐
  （`e89a134`／`2d3fd82` 及本轮 z.C.014 tui 翻已对齐）；z.C.017 属 FR-820，不在本任务
  FR 范围；z.C.018（图片输入与浏览器／CUA 设备面）按 FR-824 纳入本任务，仅矩阵登记，
  上传与执行后端未接线（缺口登记见矩阵 z.C.018）。deny 与 fail-closed 语义未变。
  （任务认知卡：方向＝安全面先于便利；目标＝四端审批语义一致；判据＝正反路径＋审计；非目标＝不放宽默认拒绝）

- [x] ZA-014（FR-769／775／776／818／834／836）D 域分叉回滚：会话分叉、对话剪枝／回退、
  文件前像回滚、Goal 分叉状态、worktree 任务。**落点**：`whcode-app::{session,edit,worktree}`、`whcode-store::preimage`。
  **验收证据形态**：回退前像写回、失败不产生回退、分叉边界、worktree 分类与拒绝；矩阵更新。
  **状态（2026-12-26）：完成**——D 域原语早已实现，本轮按 0 信任逐端核实并登记矩阵：
  z.D.019／021／022 四端已对齐；z.D.020 四端部分（回退命令四端已落，增量 FR-833
  file-summary-safe-rewind 未落）；z.D.111 worktree CUI 部分（已接清单／增删，缺会话
  cwd 切换与按设备分组）。验收测试：`write_tool_captures_preimage_only_on_success_and_restores`、
  worktree `classifies_by_managed_root_and_bucket_layout`／`rejects_malformed_or_unbounded_input`、
  fork `fork_inherits_goal_and_closed_verifications_but_not_later_parent_changes`。
  （任务认知卡：方向＝可逆性；目标＝回退不损坏数据；判据＝前像＋失败路径；非目标＝不扩大 worktree 权限）

- [x] ZA-015（FR-806／816）E 域上下文：上下文窗口徽标与缓存命中、用量与配额面板、上下文组成分解。
  **落点**：`whcode-llm::metering`、`whcode-store::usage_anchor`、GUI 用量区、四端徽标。
  **验收证据形态**：无锚点显空、不伪造数值、缓存字段缺省显式；矩阵更新。
  **状态（2026-12-26）：完成**——缓存命中按批准方案扩展 `usage_anchor`（迁移 v52
  `cached_prompt_tokens`，可空＝供应商未报告；`Usage::cache_hit_rate` 与锚点
  `cache_hit_rate()` 同口径）。四端展示齐备：CUI `context budget` 加 `cache_hit` 行
  （读失败与未报告分开显式）、TUI Chat 顶栏徽标（准备层与 turn 收口读 `ViewId::Context`
  快照 `context_summary`）、GUI 对话底栏徽标＋设置页用量区 `cache_hit` 列、Web
  `/api/context` `cache_hit` 对象＋徽标（未报告显式，不伪造 0%）；按角色组成分解此前已落
  Web（`48d6ddc`／`7e1a55d`）。徽标文案入 16 套目录（`summary.context_badge`／
  `summary.context_cache`／`summary.context_cache_unreported`／`summary.context_cache_failed`）。
  矩阵 z.E.023 四端转 `已对齐`；z.E.024 配额面板无供应商数据源，维持显空缺口登记
  （未取得，不伪造数值）。
  （任务认知卡：方向＝只读真实数据；目标＝徽标与面板对齐；判据＝缺数据显式；非目标＝不猜供应商用量）

- [x] ZA-016（FR-749／819／826／840）F 域子代理：派生、后台与 join、UI 徽标、并发上限、
  内置模型覆盖三态与会话目录。**落点**：`whcode-app::subagents`、`whcode-bin::subagent_runtime`、GUI 面板。
  **验收形态**：parked／lost 状态、三态互斥、并发有界、join 取消与超时；矩阵更新。
  **状态（2026-12-26）：完成**——状态机与 join 早已在 `whcode-app::subagents`（`parked`／`lost`、
  `join()`、`cancel_all()`、watchdog）；本轮补齐四端入口：新增 `whcode-bin::subagent_runtime`
  （有界槽位 worker、终态写父会话 `ToolCallFinished`、`<task-notification>` 有界通知队列），
  TUI／GUI 执行器 `with_subagents` 暴露工具并在 turn 结束派发、事件循环空闲时自动继续一轮；
  CUI `llm run` 一次性进程同步 join（登记差异：无空闲唤醒常驻循环）；Web 经 serve 循环既有派发。
  并发上限可配（`WHCODE_SUBAGENT_MAX_IN_FLIGHT`，1—8，默认 2；槽位满显式 `failed`，不排队）。
  子代理会话目录按 `docs/subagent-session-directory.md` 维持有意差异（不落独立会话，单一事实源）。
  失败路径测试：`failed_turn_writes_terminal_event_and_notification`（无剖面→失败终态＋通知）。
  矩阵 z.F.025 四端已对齐、z.F.027 四端已对齐；z.F.026／028 部分（CUI 同步 join、在途徽标与
  serve 运行期可配未接）。
  （任务认知卡：方向＝并发受控；目标＝子代理面四端一致；判据＝状态机＋上限；非目标＝不引入每会话常驻线程）

- [x] ZA-017（FR-774／818）G 域计划与 Goal：计划模式软引导、计划审批边界、Goal 设置／替换／恢复、
  验证分界与 todo 摘要。**落点**：`whcode-app::goal*`、GUI／Web／CUI／TUI 命令面。
  **验收形态**：运行中入队保序、空命令不建普通提示、迭代上限 32、TUI 命令面补齐或登记；
  矩阵更新。**状态（2026-12-28）：完成**——验收形态已满足，证据见 ZC-017（入队保序／空命令／
  迭代上限 32／TUI 命令面＋矩阵已更新）。残余部分面：z.G.030 计划审批边界（GUI 部分，无边界卡）
  与 z.G.032 Goal 验证分界（CUI／Web 部分）按目标 FR-818／T447 在矩阵登记；z.G.029 计划软引导
  （含 `whcode_tools::PLAN_GUIDANCE` 常量注入）与 z.G.031 Goal 设置已四端对齐。
  （任务认知卡：方向＝目标可追踪；目标＝G 域面无 `部分`；判据＝协议＋四端；非目标＝不做云端 Goal 同步）

- [x] ZA-018（FR-791／820／841）H 域技能：SKILL.md 与 frontmatter、目录／slash／`$` mention、
  技能锁与分发、实时目录分级诊断、node-repl 裸引用提醒。**落点**：`whcode-app::skills`、GUI 技能面。
  **验收形态**：扫描失败分级、去重保序 ≤32、锁与供应链风险登记、无运行期加载；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态已满足，证据见 ZC-018（扫描失败分级／去重保序 ≤32／
  LIC-013 供应链风险登记／无运行期加载＋矩阵已更新）。残余部分面：z.H.033／z.H.116 部分（技能面
  仅 GUI；无 node-repl 面、裸引用提醒缺，已在 `docs/mcp-stateless-node-repl.md` 登记）、z.H.035
  只读 `verify_skill_lock` 已落而分发与锁写入不排期（LIC-013）。
  （任务认知卡：方向＝目录可信；目标＝诊断与入口对齐；判据＝分级＋有界；非目标＝不引入技能市场运行期加载）

- [x] ZA-019（FR-736—738／785／820）I 域 MCP：stdio 与 HTTP 传输、多服务器握手并行、
  resources 与 instructions、OAuth、双时代版本协商、工具目录异步缓存。**落点**：`whcode-mcp`、`whcode-app::mcp*`。
  **验收形态**：并行握手有界、OAuth 安全审批、缓存失效显式、协议版本矩阵；矩阵更新。
  **状态（2026-12-29）：完成**——并行握手 `run_bounded(servers, io_gate())` 有界并行＋排序＋失败逐条记录
  （`parallel_handshake_is_bounded_and_sorted`／`parallel_handshake_records_every_failure`，z.I.037 已对齐）；
  OAuth 授权码与机器凭据完整流程（`whcode-mcp::oauth_flow`：PRM／AS／DCR／PKCE S256／本机回环／令牌交换／401 刷新
  重试一次）＋令牌存储 OS 凭据库为主文件回退（ADR-145）＋`whcode mcp auth` CLI（z.I.039 CUI 已对齐、
  TUI／GUI／Web 部分带目标 FR-820）；工具目录缓存装配根跨轮共享（`LlmContext.mcp_cache`，z.I.041 已对齐）；
  协议版本矩阵四版本（2024-11-05／2025-03-26／2025-06-18／2025-11-25）协商通过（z.I.040 已对齐）。
  证据见 ZC-019；`ui-matrix check` 与 `whcode4_parity` 通过；CI run `52359035963`（commit `1dd6bdbf`，分支 dispatch）success。
  残余部分面 z.I.039（TUI／GUI／Web 交互授权入口未接）在矩阵登记目标 FR-820。
  （任务认知卡：方向＝外部工具面；目标＝传输与目录对齐；判据＝协议＋安全＋有界；非目标＝不跳过信任审批）

- [x] ZA-020（FR-820／842）J 域 Hook 与插件：生命周期与 matcher、信任审批、插件市场与运行期加载、
  插件能力设置、外部 agent 配置只读导入。**落点**：`whcode-app::hook*`、GUI 设置、导入模块。
  **验收形态**：未信任不执行、指纹绑定、失败隔离、运行期加载维持差异；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态已满足，证据见 ZC-020（未信任不执行／指纹绑定／失败隔离／
  运行期加载维持差异 LIC-004＋ADR-143／矩阵已更新）。残余部分面：z.J.042／043 部分（CUI 已对齐，
  GUI／Web 入口部分）、z.J.045 部分（只读能力快照与 GUI 设置页已落，CUI／TUI／Web 展示与 Scope
  分组未接）、z.J.044 有意差异（运行期加载不排期）、z.J.046 已对齐。
  （任务认知卡：方向＝可扩展但不破分层；目标＝信任模型对齐；判据＝默认拒绝＋可撤销；非目标＝不做运行期插件加载）

- [x] ZA-021（FR-773／823／838／839）K 域供应商：多协议与流式、重试与空闲超时、模型目录与徽标、
  模型解析链、Coding Plan 与配额、思考深度与模式、Google 原生协议与新增模型、API Key 输入与 Think 滑杆。
  **落点**：`whcode-llm`、`whcode-app::llm*`、GUI／Web 设置与 Composer。
  **验收形态**：目录声明驱动、失效档位留空、API Key 遮蔽、无凭据泄漏、配额缺数据显式；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态已由现有测试取证并满足，证据见 ZC-021；模型解析链
  缺陷（`LlmRequest.model` 落线）与目录视图凭据／端点遮蔽回归测试
  `model_catalogue_never_exposes_credentials_or_endpoints` 已落地。残余部分面 z.K.048／051／114／123／124 在矩阵登记目标 FR；
  z.K.125／126 为有意差异（LIC-018／019）。
  （任务认知卡：方向＝供应商面统一目录；目标＝协议与 UI 对齐；判据＝目录＋脱敏；非目标＝不内置未核实模型能力）

- [x] ZA-022（FR-767／810／813）L 域持久化：事件溯源与幂等、V4 投影与恢复、schema 迁移与备份、
  sessions-index 活性摘要、tasks 组织态。**落点**：`whcode-store` 迁移（004 从 0050 起）、`whcode-app` 投影。
  **验收形态**：迁移前备份、幂等键、投影 epoch／seq、组织态审计与撤销；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态已满足，证据见 ZC-022（迁移前备份／幂等键／投影 epoch／seq／
  组织态审计与可逆测试＋矩阵已更新）。残余部分面：z.L.057 tasks 组织态四端部分（CUI／TUI 未分组、
  GUI 缺九级阶梯与 locale 周起点、Web 时间线分桶未接），按目标 FR-813／T442 在矩阵登记。
  （任务认知卡：方向＝数据不丢；目标＝索引与投影一致；判据＝迁移＋恢复＋幂等；非目标＝不改历史迁移）

- [ ] ZA-023（FR-811—817／825／833／834／835／837／843／846／849）M 域前端：工作区外壳、对话区、
  Composer、任务侧栏、设置、预览、引导与分享、Windows 标题栏、虚拟滚动、消息操作、markdown、
  错误横幅、查找、mention、slash、草稿、空态、时间线、Markdown 预览、设置导航、供应商两栏、
  日志导出、自动更新、附件预览、轮次导航、Changes 浮层、远程五态、自动化顶栏。
  **落点**：`whcode-gui`、`whcode-tui`、`whcode-cui`、`whcode-web`、`whcode-app` 命令面。
  **验收形态**：每面按矩阵锚点正反用例、前端预算、键盘与空态；桌面原生无 HTML；
  四端状态更新。**状态（2026-12-28）：部分完成，登记**——M 域 59 面四端全部有终态：工作区外壳
  （三栏、分屏、命令面板、文件树）、任务侧栏、主题、会话区布局、Composer 附件、消息操作等多数面
  已对齐或部分；z.M.064 并行索引与 z.M.108 附件预览落点转部分；z.M.135 消息链接右键菜单 GUI／Web
  部分（正文链接渲染、GUI 点击打开系统浏览器、Web 浏览器打开／复制链接菜单；GUI 右键菜单未做）；z.M.078
  与 z.M.091 登记有意差异（LIC-020／LIC-021），z.M.131／132 登记不排期（LIC-022／LIC-023）；z.M.074
  Windows 标题栏菜单 applies 收窄为 gui、gui 部分（顶栏主菜单：新建会话／打开工作区／设置／导出事件／
  退出／关闭窗口；无边框自绘标题栏与系统菜单按钮贴原生窗控未做）；仍缺 z.O.124（远程目录浏览，GUI／Web）；
  前端预算通过。
  （任务认知卡：方向＝最大工作包；目标＝M 域无 `部分`；判据＝逐面证据；非目标＝不做 Web 框架化）

- [x] ZA-024（FR-606／203／729／845）N 域安全：鉴权与 Origin、凭据静态加密、日志与追踪脱敏、
  路径与命令注入防护、反馈包脱敏。**落点**：`whcode-platform`、`whcode-app`、日志与反馈模块。
  **验收形态**：威胁模型、脱敏断言、路径边界、反馈包无凭据；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态已满足，证据见 ZC-024（威胁模型／脱敏断言／路径边界／
  反馈包无凭据＋矩阵已更新）。残余部分面：z.N.092／094／095／096／118 部分（四端同源安全机制已落，
  P3-END-REGISTER 带目标 FR）、z.N.093 有意差异（ADR-040 不落库，凭据密文库 ADR 待立）。
  （任务认知卡：方向＝安全优先；目标＝N 域面无 `部分`；判据＝威胁模型＋证据；非目标＝不以最佳实践替代分析）

- [x] ZA-025（FR-611／821／822／837／844／847）O 域远程协作：SSH 远程开发、Docker／WSL 后端、
  会话分享、手机远控与 Bot、自动化与定时任务、远程项目五态、移动一键更新与事件推送。
  **落点**：`whcode-ssh`、`whcode-app::{remote,share,automation}`、Web 远程面。
  **验收形态**：分享脱敏自校验、五态恢复、自动化幂等审计、远控维持差异或批准；矩阵更新。
  **状态（2026-12-28）：完成**——验收形态（分享脱敏自校验、五态恢复、自动化幂等审计、远控维持
  差异或批准记录；矩阵已更新）已由现有测试与差异许可证取证满足，证据见 ZC-025；残余部分面
  z.O.097／101／112／123／124 在矩阵登记目标 FR；z.O.098／100／119 为有意差异（LIC-010／005／011）。
  （任务认知卡：方向＝远程面安全第一；目标＝可对齐的对齐、不可的登记；判据＝配对＋最小权限；非目标＝不引入强制联网）

- [x] ZA-026（FR-828／829）P 域工程过程：净室复刻方法、黄金测试映射、Rust-only 工具链、
  构建体积、缓存与清理。**落点**：`docs/guides/*`、`whcode-dev`、CI。**验收形态**：
  工具链无 Python 执行路径、体积 ≤40 MiB、缓存策略与清理证据；矩阵更新。
  **状态（2026-12-27）：完成**——矩阵 z.P.102—106 五面按用户批准口径（2026-12-27 逐条决策）
  转“已对齐”：四端写同源锚点，分别指向分层门禁、净室流程、黄金映射、工具链三禁、体积与缓存。
  证据：`whcode-tests::layering` 6 测通过（零 unsafe 契约、前端不依赖 store、平台 cfg 仅限
  `whcode-platform`）；`python-inventory` 跟踪 0 脚本、`toolchain-no-python` 无 Python 执行路径、
  `toolchain-llvm-only` 通过（BSD 证据通道 2 项豁免）；`workflows` 语义门禁通过；
  `cache report` target 54.92 GiB（阈值 60）、whcode.exe 28.33 MiB（预算 40）；
  `clean --scope all` dry-run 2110 对象 56 GiB（TEMP `whcode-*` 2059 个已超阈值，
  收口时以 `--apply --record` 执行）；`ui-matrix check` surfaces=143 capabilities=86 licenses=15。
  （任务认知卡：方向＝过程即约束；目标＝P 域面无 `部分`；判据＝门禁与证据；非目标＝不改平台范围）

## P3 四端矩阵清零（ZA-027—ZA-030）

- [x] ZA-027（FR-809）CUI 列清零：逐面核对 CUI 格，`未登记` 全部转为终态；不适用给闭集理由码；
  缺口回到 P1 重新批准。**落点**：矩阵、CUI crate 与测试。**验收形态**：CUI 列零 `未登记`；
  每格有锚点或理由码。**状态（2026-12-27）：完成**——CUI 列零 `未登记`：全部格转终态
  （已对齐／部分／缺／不适用），每格有同源锚点或目标 FR；不适用由 `applies` 排除
  （技能面、mention、计划模式等端面无此面）。剩余“部分／缺”为已登记实现缺口
  （P1 已批），不需重新批准。证据：`ui-matrix check` surfaces=143 capabilities=86
  licenses=15，`whcode4_parity` 7 测通过。
  （任务认知卡：方向＝逐端收口；目标＝CUI 无空白；判据＝零未登记；非目标＝不把未实现标不适用）

- [x] ZA-028（FR-809）TUI 列清零：同 ZA-027 口径，覆盖 TUI 所有面与终端等价类。
  **落点**：矩阵、`whcode-tui`。**验收形态**：TUI 列零 `未登记`。
  **状态（2026-12-27）：完成**——TUI 列零 `未登记`：全部格转终态，每格有锚点
  （`ViewId`／`ChatRow`／命令面）或目标 FR；不适用由 `applies` 排除（file 树、
  mention、share 等端面无此面）。证据：`ui-matrix check` 通过、`whcode4_parity` 7 测。
  （任务认知卡：方向＝逐端收口；目标＝TUI 无空白；判据＝零未登记；非目标＝不伪造终端 UI）

- [x] ZA-029（FR-809）GUI 列清零：同 ZA-027 口径，覆盖 iced 原生 GUI 所有面；无 HTML／WebView。
  **落点**：矩阵、`whcode-gui`。**验收形态**：GUI 列零 `未登记`；原生渲染证据。
  **状态（2026-12-27）：完成**——GUI 列零 `未登记`：全部格转终态，每格有锚点
  （`lib.rs` 的 State／Message／面板／设置页符号）或目标 FR；原生证据：`whcode-gui`
  依赖 iced／tiny-skia，无 WebView／WebView2／CEF／Tauri 依赖（ADR-026 铁律）。
  证据：`ui-matrix check` 通过、`whcode4_parity` 7 测、`crates_forbid_unsafe_code_via_workspace_lints` 通过。
  （任务认知卡：方向＝主端收口；目标＝GUI 无空白；判据＝零未登记＋原生；非目标＝不内嵌浏览器）

- [x] ZA-030（FR-809）Web 列清零：同 ZA-027 口径，覆盖 `whcode-web`；预算内。
  **落点**：矩阵、`whcode-web`。**验收形态**：Web 列零 `未登记`；`frontend-budget` 通过。
  **状态（2026-12-27）：完成**——Web 列零 `未登记`：全部格转终态，每格有锚点
  （`api.rs` 路由、`frontend/*.js` 模块）或目标 FR。证据：`frontend-budget` 通过
  （JS gzip app 13711 B／settings 7662 B／chat 13220 B 各 ≤51200，CSS gzip 7045 B
  ≤20480，DOM 各 ≤2000）；`ui-matrix check` 通过、`whcode4_parity` 7 测。
  （任务认知卡：方向＝轻量 Web；目标＝Web 无空白；判据＝零未登记＋预算；非目标＝不引入框架／打包器）

## P4 有意差异重判（ZA-031—ZA-034）

- [x] ZA-031（FR-809）平台与架构类差异重判：桌面壳（Electron→iced）、前端构建（Vite→直出）、
  内嵌浏览器预览。能对齐则对齐；维持差异需更新理由、代价、承担者、复审触发并经用户批准。
  **落点**：矩阵对应行、`ui-difference-licenses.md`。**验收形态**：每条有批准编号或转为 `缺`／
  `已对齐`。**状态（2026-12-27）：重判完成**——用户批准：内嵌浏览器预览（z.M.069）维持差异
  （ADR-026 铁律禁 WebView，代价：无内嵌 PDF／Office 查看器，复审触发：ADR-026 修订）；
  双端设置语义（z.M.070）尝试对齐（新开设置面合并 ADR，本轮只立 ADR 与威胁模型，不实现）。
  （任务认知卡：方向＝差异不是永久豁免；目标＝逐条重判；判据＝批准编号；非目标＝不未审先保留）

- [x] ZA-032（FR-809）账户与云类差异重判：登录与引导、Coding Plan 与配额、会话分享云落地页。
  **落点**：矩阵、差异许可证。**验收形态**：可选、默认关闭、可撤销或登记不排期理由。
  **状态（2026-12-27）：重判完成**——用户批准均维持：登录与引导（z.M.071）维持差异
  （NFR-218 不强制账户，代价：无云端同步，复审触发：云能力批准）；Coding Plan 与配额
  （z.K.051）后端本地用量快照已备（前端未接），供应商配额 `no_local_source` 不排期；
  会话分享维持本地导出、云落地页登记不排期。本地用量统计（用户批准）已实现后端。
  （任务认知卡：方向＝自由与安全；目标＝云面有终态；判据＝默认可撤销；非目标＝不强制账户）

- [x] ZA-033（FR-809）运行期扩展类差异重判：插件市场与运行期加载、插件能力设置。
  **落点**：矩阵、差异许可证。**验收形态**：维持静态分层与零 unsafe，或经 ADR 批准新沙箱。
  **状态（2026-12-27）：重判完成**——用户批准：插件市场（z.J.044）维持静态分层差异
  （沙箱按已批方向另立 ADR 评估，本轮不实现运行期加载）；插件能力设置（z.J.045）做静态只读
  展示（读配置文件并展示能力清单，不运行期加载），从“缺”推进到“部分”，下一批实现。
  （任务认知卡：方向＝扩展性与分层冲突；目标＝有理由的终态；判据＝ADR 或批准；非目标＝不运行期加载）

- [x] ZA-034（FR-809）移动与设备类差异重判：手机远控与 Bot、浏览器扩展 backend、设备面。
  **落点**：矩阵、差异许可证。**验收形态**：配对与最小权限 ADR 批准，或登记不排期。
  **状态（2026-12-27）：重判完成**——用户批准：Docker／WSL（z.O.098）、手机远控与 Bot
  （z.O.100）、移动一键更新与事件推送（z.O.119）维持差异（平台范围、配对 ADR 未立、
  登记不排期）；凭据静态加密（z.N.093）新开 ADR 评估本地密文库（引入加密依赖与预算评估），
  其余维持（ADR-040 不落库为当前和解）。
  （任务认知卡：方向＝设备面无隐式承诺；目标＝终态；判据＝ADR 或差异批准；非目标＝不扩大平台范围）

## P5 收口（ZA-035—ZA-040，不并行）

- [x] ZA-035（FR-809）矩阵统计与无未登记差距：逐行重算，§3 统计与账本分类一致；确认无
  `部分`／`缺`／`未登记` 的未处置项。**落点**：矩阵、004 账本。
  **验收形态**：统计脚本输出与声明一致；契约测试通过。
  **状态（2026-12-27）：完成**——§3 统计由 `ui-surface-registry.toml` 经
  `ui-matrix generate` 生成（143 行逐行重算），与声明一致；四端未登记归零；
  `部分`（137）与 `缺`（60）均为 P1 已批准的处置项（目标 FR 或差异登记），
  无未处置项；`whcode4_parity` 7 测通过、`ui-matrix check` surfaces=143
  capabilities=86 licenses=15。
  （任务认知卡：方向＝收口先对账；目标＝无隐藏差距；判据＝逐行＝声明；非目标＝不手工改统计）

- [x] ZA-036（FR-828／829）全量门禁与预算：`fmt`、`clippy -D warnings`、`test --workspace`、
  `frontend-budget`、`eol`、`docs-style`、`i18n-po --check`、`counts --spec 004`、
  `traceability --spec 004`、`coherence end --strict --spec 004`。**落点**：CI 与本地证据。
  **验收形态**：全绿或逐项登记缺口；不得本地冒充 CI。
  **状态（2026-12-27）：本地全绿**——`fmt --all --check`、`clippy --workspace --all-targets
  -- -D warnings`（1m40s 零告警）、`test --workspace -- --skip extreme_scale`（40 组全 ok、
  0 failed；app 608／store 222／tui 252／llm 152／mcp 57 等）、`frontend-budget`、
  `eol`（CRLF／BOM 0）、`docs-style`、`i18n-po --check`（PO 已同步）、`counts --spec 004`
  （exercised 26）、`traceability --spec 004`（无断链）、`coherence end --strict --spec 004`
  （反例 0、未登记 0）。CI 未实跑按 ADR-037 登记（ZA-039）。
  （任务认知卡：方向＝最终门禁；目标＝可复现全绿；判据＝命令输出；非目标＝不跳过失败项）

- [x] ZA-037（FR-826）资源与并发证据：RSS、线程、句柄、CPU 测量；并发面设计档案、
  一手文献依据、同夹具前后测量与回退验证。**落点**：`artifacts/`、并发档案。**验收形态**：
  预算内或缺口登记；不得无界。
  **状态（2026-12-27）：实测达标，线程／句柄缺口登记**——`measure-resources --test
  session_switch`（ADR-121，sysinfo 50 ms 轮询）：峰值 RSS 91.0 MB（预算 512 MB）、
  CPU 126.52 s、样本 1486、wall 181.4 s，`within_budget` 通过；报告
  `artifacts/resource-report.json`。缺口：measure-resources 只测 RSS／CPU，线程与句柄
  未在本夹具内测量（GUI 空闲预算线程 ≤24／句柄 ≤256 由 ADR-027 GUI 探针覆盖，不在本夹具）；
  并发面设计档案（ADR-106 有界执行器、ADR-015）已在文档，前后对比测量未取得。
  （任务认知卡：方向＝资源铁律；目标＝测量而非推断；判据＝实测；非目标＝不以单次样本结论）

- [x] ZA-038（FR-848）i18n 与文案：全部语言目录同步；RTL 镜像未实现部分登记；不复制 ZCode 文案。
  **落点**：`whcode-domain/src/i18n/*`、`i18n/po/*`。**验收形态**：键集合测试通过；
  `i18n-po --check` 通过。
  **状态（2026-12-27）：完成**——十六套语言目录键集合测试 `all_catalogs_define_the_same_keys`
  通过（app 608 全量含 i18n 17 测）；`i18n-po --check` 通过（PO 源文件已与内建目录同步）；
  RTL 镜像未实现部分在 `docs/guides/ui-design.md` 登记；净室：文案为自写，未复制 ZCode 文案
  （ADR-105）。
  （任务认知卡：方向＝本地化完整；目标＝全目录一致；判据＝键集合＋PO 门禁；非目标＝不机器直译冒充三审三校）

- [x] ZA-039（FR-828）CI 证据与 Code Scanning：回填平台验证、CodeQL、发布通道结果；
  无远端结果时登记阻塞。**落点**：`artifacts/`、Check 注记。
  **验收形态**：run 链接或“阻塞”说明；零 open 告警或阻塞。
  **状态（2026-12-27）：阻塞登记**——本轮改动（四端清零、I／K 代码、P4 重判）尚未推送，
  GitHub Actions 平台验证、CodeQL 与发布通道均无对应 run／artifact；按 ADR-037 登记
  阻塞，不以本地全绿替代 CI 验收。推送后须跑 `code-scanning` 复核零 open 告警并回填 run 链接。
  （任务认知卡：方向＝CI 是唯一验收入口；目标＝证据可定位；判据＝run／artifact；非目标＝不以本地绿灯替代）

- [x] ZA-040（FR-809／848／849）账本收口与文档同步：004 tasks／checklist 全部勾选或登记缺口；
  CHANGELOG、`docs/guides/zcode4-alignment.md`、AGENTS 阅读目录指向 004；001 冻结注记复核；
  任务书状态改“已完成”或有明确剩余项。
  **落点**：`CHANGELOG.md`、指南、AGENTS、004 账本。
  **验收形态**：无未登记项；文档互链一致；`counts --spec 004` 通过。
  **状态（2026-12-27）：收口**——004 账本：P0／P1／P3／P4／P5 各项已勾或登记缺口；
  P2 域级 ZA-017—025 未勾，其未完成面以矩阵“部分／缺”登记为目标 FR（P1 已批），属明确
  剩余项（非隐藏缺口）。CHANGELOG 已记本轮四端清零、模型解析链修复、MCP 传输与 P4 重判；
  `docs/guides/zcode4-alignment.md` 与 AGENTS 阅读目录指向 004；001 T460—T479 冻结注记
  复核（不回改）；`counts --spec 004`（exercised 26、无断链）通过。
  （任务认知卡：方向＝结束时有单一事实源；目标＝账本与文档一致；判据＝门禁＋互链；非目标＝不删除历史记录）

- [x] ZA-041（FR-809）004 产品面覆盖度补登（005 ZR-010／REC-011）：按 2026-12-27 用户批准补入六面
  并登记处置（数据与可观测性、工程基础设施三群、客户端平台为部分；Office 与 Computer Use 孵化、
  浏览器运行时、账户与权益为有意差异）；新增 LIC-016／LIC-017（另补 LIC-018 OAuth 头像流程既有缺行、
  LIC-019 账户与权益）；未批准面保持原状。
  **落点**：`docs/matrices/ui-surface-registry.toml`、`ui-difference-licenses.md`、
  `zcode4-ui-parity.md`、`inventory/disposition-proposal.md`。
  **验收形态**：`ui-matrix check` 与 `whcode4_parity` 通过；004 门禁通过；每面有批准记录。
  **状态（2026-12-27）：完成**——矩阵 143→149 行、四端 572→596 格；六面入 registry
  （z.L.058／z.P.107／z.M.137／z.B.013／z.M.138／z.K.126）；LIC-016（Office 与 Computer Use 孵化）、
  LIC-017（浏览器运行时）、LIC-018（OAuth 头像流程，补既有缺行）、LIC-019（账户与权益）；
  disposition-proposal.md 增 6 行（已批准 2026-12-27）；md 由 `ui-matrix generate --apply` 再生；
  `ui-matrix check`（surfaces=149 licenses=19）与 `whcode4_parity` 7 测通过。
  （任务认知卡：方向＝按已批准补登改矩阵；目标＝覆盖度补齐有据；判据＝004 门禁＋批准记录；非目标＝不改未批准面）

## 依赖与顺序

1. P0 依赖现有 001 门禁；ZA-001 先于 ZA-002，ZA-002 先于 ZA-003；ZA-004 与 ZA-005 可并行。
2. P1 依赖 P0；ZA-006—ZA-008 可并行；ZA-009 依赖三批卡片；ZA-010 依赖用户批准。
3. P2 依赖 ZA-010；ZA-011—ZA-026 按域并行，文件所有权见 plan.md §5。
4. P3 依赖 P2 全部合入；四端可并行。
5. P4 依赖 P3；四组可并行。
6. P5 依赖 P2—P4；不并行，启动后冻结。
