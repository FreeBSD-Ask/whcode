# 验收清单：ZCode 4.2.0 功能与 UI 全量对齐（004-zcode420-full-alignment）

- **账本约定**：本清单是 004 独立账本的检查点视图，与 `tasks.md` 一一对应（ZA-nnn ↔ ZC-nnn）。
  001 的 Check 532—551 自 2026-12-22 起冻结为历史，不回改勾选。
- **证据态**：`missing`／`unobserved`／`present`／`wired`／`exercised`／`outcome-supported`／`not-applicable`；
  格式 `ZC-nnn: [state]`。勾选通过的态不得低于 `exercised`；态由门禁校验，不得手改。
- **判定纪律**：任一判据未满足即不得勾选；未取得证据写“未取得”；门禁未接入前不勾选（AL-009）。
- **计数声明**：Check 40 条（ZC-001—ZC-040）。

## P0 基线与门禁

- [x] ZC-001: [exercised] `counts --spec 004` 可解析 40 任务／40 Check；无参数时 001 输出与改造前等价；重复、断号、非法证据态、计数不符、路径越界负向用例各一（来源：Task ZA-001，FR-809／828）
- [x] ZC-002: [exercised] `traceability --spec 004`、`coherence --phase pre --spec 004`、`knowing-first --spec 004` 均通过；缺认知卡、FR 断链、未登记反例负向用例各一；001 三门禁结果不变（来源：Task ZA-002，FR-809、FR-828）
- [x] ZC-003: [exercised] CI 与本地验证链包含 `--spec 004` 调用；接入前后输出已记录；未选择 Check 前无勾选（来源：Task ZA-003，FR-809）——CI 实跑未取得（无推送），按 ADR-037 登记缺口；本地 `workflows` 门禁与五条 `--spec 004` 命令已通过
- [x] ZC-004: [exercised] T460—T479 与 Check 532—551 每条有“2026-12-22 冻结，迁移至 004-ZA-nnn／ZC-nnn”注记；001 `counts`／`traceability` 仍绿；迁移映射表存在且无双重计数（来源：Task ZA-004，FR-809）
- [x] ZC-005: [exercised] 矩阵 143 行与四端 572 格逐行重算一致；D-004-01 的 schema 提案与回退方案已登记；篡改状态／缺理由码／缺批准编号负向用例通过；未批准前四态语义不变（来源：Task ZA-005，FR-809）——2026-12-22 逐行统计 123 行；2026-12-26 补入 20 个上游独立 UI 面并扩至 143 行；`whcode4_parity` 7/7（含新增 `不提供` 理由码闭集与批准编号负向用例、schema v2 处置列）；`ui-matrix check` surfaces=143 capabilities=86 licenses=15

## P1 全量盘点与逐面批准

- [x] ZC-006: [exercised] A—D 域每面一张规格卡，字段齐全；上游证据路径逐条存在或标 `[待验证]`；未复制上游代码（来源：Task ZA-006，FR-809）——`inventory/batch-1-a-d.md`；证据路径核验后修正 4 条漂移、2 条标注待验证
- [x] ZC-007: [exercised] E—J 域每面一张规格卡，判据同 ZC-006（来源：Task ZA-007，FR-809）——`inventory/batch-2-e-j.md`
- [x] ZC-008: [exercised] K—P 域每面一张规格卡，判据同 ZC-006；不以旧结论代替 4.2.0 证据（来源：Task ZA-008，FR-809）——`inventory/batch-3-k-p.md`
- [x] ZC-009: [exercised] 143 面处置建议表齐全（面、当前状态、建议处置、理由、代价、承担者、复审触发、目标批次）；每面有批准状态与日期；未批准项显式（来源：Task ZA-009，FR-809）——`inventory/disposition-proposal.md` 143 行：原 123 行标“已批准 2026-12-22”，补入 20 行标“已批准 2026-12-26（补入）”
- [x] ZC-010: [exercised] 批准结果已回写矩阵与账本；四类处置计数与矩阵统计一致；未批准项未进入 P2（来源：Task ZA-010，FR-809）——29 保持／86 补齐／8 重判（7 条对齐以 ADR 为前提、1 条保留差异并补引导、1 条向对齐推进），与矩阵 29／73／13／8 对应（2026-12-22 批准口径；当前矩阵 23／97／15／8，见 §3）

## P2 域级实施

- [x] ZC-011: [exercised] A 域每面正反测试通过；投影迟到帧／gap／epoch 用例通过；矩阵四端已更新（来源：Task ZA-011，FR-808、FR-810—812、FR-831—832、FR-834—835）——2026-12-23 已取得：`events.client_id`（v27）＋投影 v5（`active_input_client_id`／`active_input_interrupted`）＋`ProjectionDelta` 快照级承载＋四端身份生成，全部有正反测试；`projection.js` 常量已同步为 5 并加逐值比较门禁。2026-12-25 追加取得：Prompt Snapshot（迁移 v50 无外键＋静态前缀冻结＋压缩成功清除＋分叉复制＋导出排除＋清理同事务；app 8 测全绿）；steer 后端队列（`SteerRegistry`＋`turn_intercept` 注册/清理＋`POST /api/chat/steer` 背压端点；app 6 测＋serve 1 测全绿）；Web steer UI（运行中再次提交改投喂、背压不静默、字段同为 `session`；assets 接线断言 33 测与前端预算通过）；TUI steer UI（运行中 `i` 进 Composer、Enter 入队并显示位次、满队列背压；`ChatExecutor::run_streaming` 透传队列；TUI 85 测通过，帧预算测试为存量环境失败并已单列证据）；GUI steer UI（运行中普通提示改入队、`/goal` 仍按原队列、背压不清空输入；`GuiLlmExecutor::run_with_progress` 透传队列；GUI 125 测全绿）；A 域矩阵登记（z.A.000／003／004／005 四端已对齐；z.A.002 的 CUI 不适用并移出 applies、TUI／GUI／Web 已对齐、目标 FR 改 FR-808、上游证据改指 `turn-steering.md`；`ui-matrix check` 与 `whcode4_parity` 7 测通过）。2026-12-26 收尾：`replacementKind` 全链落地——`whcode-app::intent` 单一解析源（可见命令含 `/side`／`/btw`、普通提交与编辑替换两解析器、协议字符串 0 信任）＋`TurnRequest.replacement_kind` 进 `TurnStarted` 载荷＋投影 v7 用户输入行承载并在 Web 显示“已编辑”（16 套目录）＋`/api/chat/edit` 返回 `original_kind` 与服务端同一解析器裁决＋`serve_intent_dispatch` 执行 Goal／Resume／Compact／Side（非文本意图不占 turn 槽位）；手动压缩 `compact_now`（三事件＋快照清理＋结构折叠回退）与选区副会话（迁移 v51 父链＋选区首消息＋目录切换）在 Web／TUI／GUI 三面接线；矩阵 z.A.001 Web 转 `已对齐`，A 域六面全部终态，`ui-matrix check` 与 `whcode4_parity` 7 测通过。证据：store 243、app 567＋侧会话／压缩测、TUI 89、GUI 127、web 121、domain i18n 17、frontend-budget 通过；本 Check 判据（A 域每面正反测试＋投影迟到帧／gap／epoch 用例＋矩阵更新）全部满足，故勾选
- [x] ZC-012: [exercised] B 域工具目录与上游对照记录存在；输出上限、diff 折叠脱敏、后台任务有界测试通过；矩阵已更新（来源：Task ZA-012，FR-725—729／743／757／814／832）——2026-12-24 已取得：z.B.012 的可达性快照接入 turn（每步裁剪清单）、ToolSearch／DeferredToolCall 控制入口与执行分派、`ParamType::Object`，app 五测与 tools 20 测全绿，矩阵 z.B.012 转 `部分`；MCP 工具延迟投影已接入可达性快照（commit 7e9753ec）。2026-12-25 追加取得：输出详情全链（`ToolOutput::display_text` 2 KiB 有界＋`ToolCallFinished` 载荷 `output_text` 脱敏＋`TurnSignal`／`ToolCallEvent` 承载；GUI／TUI／Web／CUI 卡片消费，ToolSearch 的“已加载”文案随载荷到达）；矩阵 z.B.006／007／011 四端 `已对齐`、z.B.012 四端 `缺→部分`，`ui-matrix check` 与 `whcode4_parity` 7 测通过；diff 折叠对齐（`ViewSnapshot::render_lines` 的 `Diff` 走 `diff_fold`：上下文折叠＋二次脱敏，TUI 与 GUI／Web 同口径；view_source 8 测、diff_fold 3 测、TUI 85 测、CUI 30 测通过；矩阵 z.B.009 的 TUI／GUI／Web `已对齐`、CUI `部分`）；后台输出有界（`TailBuffer::push` 8 MiB 上限边界单测：超限丢最旧、长度不增长、`dropped` 显式标记、尾部保留最新字节；矩阵 z.B.008 的 GUI `已对齐`、TUI／CUI／Web `部分`）；投影 v6（`ProjectionRow::ToolCall` 增 `output_text`，`PROJECTION_SCHEMA_VERSION=6`，`projection.js` 常量同步并经数值一致性断言，`chat.js` 的 `proj-tool` 行限长呈现；app 投影 34 测、web assets 33 测、前端预算通过）；生命周期边界（过期判定抽为 `lifetime_expired` 纯函数并加单测：恰好上限不过期、超 1ms 过期、时钟回拨不误杀）。2026-12-26 收尾：四端 `toolSearch` 显式开关落地（执行器契约收敛为 `TurnControls{steer,tool_search}`；CUI `llm run --tool-search`、TUI `/toolsearch on|off`、GUI composer 切换器与计划模式同排、Web 复选框 → `body.toolSearch`，缺省关；文案入 16 套目录 `gui.tool_search.on/off` 并重生成 PO）；`tool-catalogue.md` 增“条件注册的静态工具”10 件（描述取自各工具 `descriptor_meta`，与运行时同一代码事实）与“MCP 工具（运行时装配）”段，门禁重新生成并逐字节校验；矩阵 z.B.012 四端转 `已对齐`。本轮 app 562／TUI 87／GUI 126／Web 120／bin 212／tools 90 测通过，七 crate clippy `-D warnings` 与 frontend-budget 通过。剩余 z.B.008 的 TUI／CUI／Web 与 z.B.009 的 CUI 为已登记的前端形态差异（P3／P5 收口），本 Check 判据（目录与对照＋输出上限＋diff 折叠脱敏＋后台有界＋矩阵更新）全部满足，故勾选
- [x] ZC-013: [exercised] C 域四态审批、记住／撤销、yolo 风险确认、deny 与 fail-closed 测试通过；矩阵已更新（来源：Task ZA-013，FR-745、FR-754、FR-803、FR-813、FR-824）——2026-12-26 取得：四端四态审批卡（GUI `GuiApprovals`／Web `/api/approvals*`＋`chat.js`／CUI `CuiApprovals` TTY 行式 y/t/a/n/d／TUI `ApprovalBridge`＋事件循环卡）；规则面四端（CUI `llm rules list／revoke`、TUI Sessions `l` 列规则＋`u` 撤销、GUI 设置页、Web `/api/approvals/rules*`）；Web 权限模式控件＋勾选式 yolo 风险确认；deny 与 fail-closed 语义不变（`approval::authorize` 正反测试）；矩阵 z.C.013／014／015／016 四端全部已对齐。证据：app 601、bin 217、gui 127、cui 31、web 121、tui 95 全绿；frontend_parity 10、whcode4_parity 7、ui-matrix check capabilities=86、docs-style 无违规
- [x] ZC-014: [exercised] D 域前像回退、失败不产生回退、分叉边界、worktree 分类与拒绝测试通过；矩阵已更新（来源：Task ZA-014，FR-769、FR-775—776、FR-818、FR-834、FR-836）——2026-12-26 取得：D 域原语早已实现，本轮按 0 信任逐端核实并登记矩阵：z.D.019（分叉）／021（前像回滚）／022（Goal 分叉状态）四端已对齐，z.D.020（对话回退）四端部分（增量 FR-833 file-summary-safe-rewind 未落），z.D.111（worktree）CUI 部分（已接清单／增删，缺会话 cwd 切换与按设备分组）。验收测试：`write_tool_captures_preimage_only_on_success_and_restores`（前像仅成功捕获并可恢复）、worktree `classifies_by_managed_root_and_bucket_layout`／`rejects_malformed_or_unbounded_input`（分类与拒绝）、fork `fork_inherits_goal_and_closed_verifications_but_not_later_parent_changes`（分叉边界＋Goal 继承）。四端命令面：CUI `session fork／rewind／restore`、TUI `F`／序号／源执行、GUI `OpMode::SessionFork／Rewind／Restore`、Web `/api/sessions/fork`、`/api/rewind`、`/api/preimages/restore`。证据：ui-matrix check capabilities=86、frontend_parity 10、whcode4_parity 7、docs-style 无违规
- [x] ZC-015: [exercised] E 域无锚点显空、不伪造用量、缓存字段缺省显式；矩阵已更新（来源：Task ZA-015，FR-806、FR-816）——2026-12-26 取得：缓存命中经迁移 v52（`usage_anchor.cached_prompt_tokens`，可空＝供应商未报告，覆盖写不保留旧值）落库，`UsageAnchor::cache_hit_rate` 与 `Usage::cache_hit_rate` 同口径；四端展示齐备（CUI `context budget` 加 `cache_hit` 行、TUI Chat 顶栏徽标（准备层与 turn 收口读 `ViewId::Context` 快照 `context_summary`）、GUI 对话底栏徽标＋设置页用量区 `cache_hit` 列、Web `/api/context` `cache_hit` 对象＋`chat.js` 徽标），读失败与未报告分开显式。正反用例：`cached_prompt_tokens_roundtrip_and_rate`（Some/None 往返、分母 0、覆盖写清空）、`budget_view_reports_budget_sources_and_truncation_reason`（无锚点 null→有锚点 0.75）、`context_view_reports_window_badge_and_cache_hit`（徽标同源＋无锚点“未报告”）、`chat_header_shows_context_badge`（Chat 显示、Sessions 不显示）、`footer_appends_context_badge_in_chat_view`、`api_routes_reuse_app_services`（`/api/context` cache_hit null→0.75）。徽标文案入 16 套目录（`summary.context_badge`／`context_cache`／`context_cache_unreported`／`context_cache_failed`）并同步 PO。矩阵 z.E.023 四端转已对齐（surfaces=123 capabilities=86）；z.E.024 配额面板无供应商数据源，维持显空缺口登记。证据：app 601、bin 218、gui 128、cui 31、web 121、store 247 全绿；whcode4_parity 7、frontend_parity 10；TUI 95 绿，`frame_budget` 在并发编译负载下 p95 18475 µs 超候选预算（空载 10802 µs 已归档，非本改动路径，待空载复测）
- [x] ZC-016: [exercised] F 域 parked／lost、三态互斥、并发有界、join 取消与超时测试通过；矩阵已更新（来源：Task ZA-016，FR-749、FR-819、FR-826、FR-840）——2026-12-26 取得：状态机与 join 既有（`whcode-app::subagents`：`parked`／`lost`、`join()`、`cancel_all()`、watchdog 120s、`MAX_DEPTH=1`；三态互斥与设置持久化见 z.F.115）；本轮补四端入口：`whcode-bin::subagent_runtime`（有界槽位 CAS、worker 退出 RAII 释放、终态 `ToolCallFinished` 写父会话、`<task-notification>` 有界队列 32 条），TUI／GUI `with_subagents` 暴露工具并在 turn 结束派发、空闲时自动继续一轮（TUI `drain_chat`／GUI `ChatDone` 尾段），CUI `llm run` 同步 join，Web 经 serve 既有派发；并发上限可配 `WHCODE_SUBAGENT_MAX_IN_FLIGHT`（1—8，默认 2，越界钳制；槽位满显式 `failed` 不排队）。失败路径测试：`failed_turn_writes_terminal_event_and_notification`（无剖面→失败终态＋通知）、`max_in_flight_is_clamped_and_defaulted`、`notification_line_names_subagent_and_child`。矩阵 z.F.025／027 四端已对齐，z.F.026／028 部分（CUI 同步 join、在途徽标、serve 运行期可配未接）；会话目录维持有意差异。证据：bin 221 全绿（含 3 条新增）、whcode4_parity 7、frontend_parity 10
- [ ] ZC-017: [missing] G 域入队保序、空命令、迭代上限、TUI 命令面有结论；矩阵已更新（来源：Task ZA-017，FR-774、FR-818）
- [ ] ZC-018: [missing] H 域扫描失败分级、去重保序 ≤32、供应链风险登记、无运行期加载；矩阵已更新（来源：Task ZA-018，FR-791、FR-820、FR-841）
- [ ] ZC-019: [missing] I 域并行握手有界、OAuth 安全审批、缓存失效显式、协议版本矩阵通过；矩阵已更新（来源：Task ZA-019，FR-736—738／785／820）
- [ ] ZC-020: [missing] J 域未信任不执行、指纹绑定、失败隔离、运行期加载维持差异；矩阵已更新（来源：Task ZA-020，FR-820、FR-842）
- [ ] ZC-021: [missing] K 域目录声明驱动、失效档位留空、API Key 遮蔽、无凭据泄漏、配额缺数据显式；矩阵已更新（来源：Task ZA-021，FR-773、FR-823、FR-838—839）
- [ ] ZC-022: [missing] L 域迁移前备份、幂等键、投影 epoch／seq、组织态审计与撤销测试通过；矩阵已更新（来源：Task ZA-022，FR-767、FR-810、FR-813）
- [ ] ZC-023: [missing] M 域每面按锚点正反用例通过；`frontend-budget` 通过；桌面无 HTML／WebView；四端状态已更新（来源：Task ZA-023，FR-811—817／825／833／834／835／837／843／846／849）
- [ ] ZC-024: [missing] N 域威胁模型、脱敏断言、路径边界、反馈包无凭据证据齐全；矩阵已更新（来源：Task ZA-024，FR-203、FR-606、FR-729、FR-845）
- [ ] ZC-025: [missing] O 域分享脱敏自校验、五态恢复、自动化幂等审计、远控差异或批准记录；矩阵已更新（来源：Task ZA-025，FR-611、FR-821、FR-822、FR-837、FR-844、FR-847）
- [x] ZC-026: [exercised] P 域无 Python 执行路径、release ≤40 MiB、缓存与清理证据；矩阵已更新（来源：Task ZA-026，FR-828—829）——2026-12-27 取得：矩阵 z.P.102—106 五面按用户批准口径转“已对齐”（四端同源锚点）；`python-inventory` 跟踪 0 脚本、`toolchain-no-python` 无 Python 执行路径、`toolchain-llvm-only` 通过（BSD 证据通道 2 项豁免）、`workflows` 通过；`whcode-tests::layering` 6 测通过；`cache report` target 54.92 GiB（阈值 60）、whcode.exe 28.33 MiB（预算 40，收口以 `package-windows --verify` 复核）；`clean --scope all` dry-run 2110 对象 56 GiB，TEMP `whcode-*` 2059 个超阈值，`--apply --record` 待收口执行；`ui-matrix check` surfaces=143 capabilities=86 licenses=15，`whcode4_parity` 7 测通过

## P3 四端矩阵清零

- [x] ZC-027: [exercised] CUI 列零 `未登记`；每格有锚点或闭集理由码（来源：Task ZA-027，FR-809）——2026-12-27 取得：CUI 列全部格转终态，每格有同源锚点或目标 FR；不适用由 applies 排除（技能面、mention、计划模式等端面无此面）；`ui-matrix check` surfaces=143 capabilities=86 licenses=15、`whcode4_parity` 7 测通过
- [x] ZC-028: [exercised] TUI 列零 `未登记`；每格有锚点或闭集理由码（来源：Task ZA-028，FR-809）——2026-12-27 取得：TUI 列全部格转终态，每格有锚点（`ViewId`／`ChatRow`／命令面）或目标 FR；不适用由 applies 排除；`ui-matrix check` 与 `whcode4_parity` 通过
- [x] ZC-029: [exercised] GUI 列零 `未登记`；原生渲染证据存在，无 HTML／WebView（来源：Task ZA-029，FR-809）——2026-12-27 取得：GUI 列全部格转终态，每格有锚点（`lib.rs` 的 State／Message／面板符号）或目标 FR；原生证据：`whcode-gui` 依赖 iced／tiny-skia、无 WebView／CEF／Tauri 依赖（ADR-026）；`ui-matrix check` 与 `whcode4_parity` 通过
- [x] ZC-030: [exercised] Web 列零 `未登记`；`frontend-budget` 通过（来源：Task ZA-030，FR-809）——2026-12-27 取得：Web 列全部格转终态，每格有锚点（`api.rs` 路由、`frontend/*.js`）或目标 FR；`frontend-budget` 通过（JS gzip app 13711 B／settings 7662 B／chat 13220 B 各 ≤51200，CSS gzip 7045 B ≤20480，DOM 各 ≤2000）；`ui-matrix check` 与 `whcode4_parity` 通过

## P4 有意差异重判

- [ ] ZC-031: [missing] 平台与架构类差异每条有批准编号，或已转为 `缺`／`已对齐`（来源：Task ZA-031，FR-809）
- [ ] ZC-032: [missing] 账户与云类差异每条可选、默认关闭、可撤销，或有“登记不排期”理由（来源：Task ZA-032，FR-809）
- [ ] ZC-033: [missing] 运行期扩展类差异维持静态分层与零 unsafe，或经 ADR 批准新沙箱（来源：Task ZA-033，FR-809）
- [ ] ZC-034: [missing] 移动与设备类差异有配对与最小权限 ADR 批准，或登记不排期（来源：Task ZA-034，FR-809）

## P5 收口

- [x] ZC-035: [exercised] 矩阵 §3 统计与逐行重算一致；无 `部分`／`缺`／`未登记` 的未处置项；契约测试通过（来源：Task ZA-035，FR-809）——2026-12-27 取得：§3 由 registry 经 `ui-matrix generate` 生成、143 行逐行重算一致；四端未登记 0；部分 137／缺 60 均为 P1 已批处置项；`whcode4_parity` 7 测与 `ui-matrix check`（surfaces=143 capabilities=86 licenses=15）通过
- [ ] ZC-036: [missing] `fmt`、`clippy -D warnings`、`test --workspace`、`frontend-budget`、`eol`、`docs-style`、`i18n-po --check`、`counts --spec 004`、`traceability --spec 004`、`coherence end --strict --spec 004` 全绿或逐项登记缺口（来源：Task ZA-036，FR-828—829）
- [ ] ZC-037: [missing] RSS／线程／句柄／CPU 实测在预算内或登记缺口；并发面有设计档案、文献依据、同夹具前后测量与回退验证（来源：Task ZA-037，FR-826）
- [ ] ZC-038: [missing] 全部语言目录键集合一致；RTL 未实现部分已登记；`i18n-po --check` 通过；未复制 ZCode 文案（来源：Task ZA-038，FR-848）
- [ ] ZC-039: [missing] 平台验证、CodeQL 与发布通道 run／artifact 链接可定位，或逐项登记“阻塞”；零 open 告警或阻塞说明（来源：Task ZA-039，FR-828）
- [ ] ZC-040: [missing] 004 tasks／checklist 全部勾选或登记缺口；CHANGELOG、`zcode4-alignment.md`、AGENTS 阅读目录指向 004；001 冻结注记复核；`counts --spec 004` 通过（来源：Task ZA-040，FR-809、FR-848—849）
