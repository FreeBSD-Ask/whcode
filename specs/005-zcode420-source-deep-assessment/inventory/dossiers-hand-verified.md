# 域级档案（一手核验，ZR-002 证据）

**说明**：本文件汇总主会话直接阅读上游源码得到的一手档案，作为 ZR-002 的证据基础。
子代理域档案若返回，将逐域加深并另存 `dossier-<域>.md`；结论以路径与行号可回溯为准。

## D1 架构与工程治理

- **模块 registry**：`architecture-policy.yaml` 139 个 managed 模块，每项声明 roots、requires、
  publicEntrypoints、layers、owner；`global` 约束 `maxFileLines: 800`、`maxContractLines: 300`、
  `maxPublicMethods: 12`、`forbidCycles: true`、`forbidDeepImports: true`、`managedOnly: true`；
  `exceptions` 为未受管新文件登记（带 reason，111 条）。
- **依赖方向**：shared ← rpc ← services ← client ← ui；desktop/web 装配；apps/zcode-cli 为 V4 权威。
- **开发纪律**：`AGENTS.md` 先改 spec 再实现、`pnpm architecture:check --changed` 先于改模块；
  App 业务单测退役，E2E／浏览器验收／工程门禁优先。
- **对照本仓**：17 crate 单向依赖＋`test_layering`＋xtask 门禁族；缺模块级 publicEntrypoints 与文件行数上限
  → REC-004。
- **本仓优势**：零 unsafe、LLVM-only、Code Scanning、公理层（COH-）为上游所无。

## D2 Agent 核心与 turn 状态机

- **状态机**：`apps/zcode-cli/packages/core/src/agent/turn-state.ts`（266 行）＋
  `turn-machine.ts`（344 行）。10 阶段迁移表 `canTransitionTo`；非法迁移抛 recoverable
  `CoreErrorType.InvalidTurnPhase`；`startModelRequest` 只在 ProcessingInput／AggregatingResults 合法。
- **工具调度**：`ToolScheduleState { items, parallelGroups, executionOrder }`，含 dependencies；
  工具状态六态（scheduled／waiting_permission／permission_denied／running／completed／failed）。
- **权限决策**：`allow／deny/escalate/modify`（`PermissionDecision`）。
- **结果类型**：`success／cancelled（用户中断复用 TurnComplete）／error_max_turns／
  error_max_budget／error_during_execution／error_max_tool_calls`。
- **steer**：`pendingInputs` 有界队列，`acceptsPendingInput` 标志；`queuePendingInput`／
  `drainPendingInputs`。
- **对照本仓**：`whcode-domain` 24 类事件，`TurnStarted`／`TurnFinished` 成对提交、缺失即 interrupted；
  缺显式迁移表与命令级 ACK／去重 → REC-002。

## D3 工具运行时与安全

- **注册与延迟**：`core/src/tool/registry.ts`、`deferred-call.ts`（延迟暴露工具 schema）。
- **执行器**：`executor/{impl,call-runner,batch-runner,permission-flow,permission-request,
  permission-responder-race,background-tasks,background-task-registry,validation}.ts`。
- **bash 只读策略**：约 40 个 `bash-*policy*.ts`（argv／argv-flags／argv-git／argv-io／argv-process／
  argv-text／argv-direct／git-subcommands-core/history/multiword-gh 等细分）。
- **patch**：`patch-parser.ts`、`patch-apply.ts`、`apply-patch.ts`（统一 diff）。
- **其他**：`input-normalization.ts`、`input-validation-model-content.ts`、`json-schema.ts`、
  `levenshtein.ts`、`edit-matchers.ts`、`path-policy.ts`、`path-normalization.ts`、
  `result-persistence-format.ts`、`tool-visibility.ts`、`provider-visible-order.ts`、
  `bash-command-rule-evaluator.ts`、`bash-semantics.ts`、`bash-cwd-policy.ts`。
- **对照本仓**：`whcode-tools`（builtins、catalogue、plan、present、reachability、shell、skill、
  subagent、todo、verify、lsp、registry、paths）；有 deferred 测试与 patch；缺 argv 级白名单
  → REC-003。

## D4 LLM 供应商层

- **provider 包**：`packages/provider/src`（26 文件）：account-provider-resolution／service／state、
  registry、registry-service、resolver、config-overlay、effective-model-selection、sources、
  config/、auth/、browser/、commands/、config/、context/、device/、exec/、fs/、http/、image/
  、logging/、mailbox/、mcp/、memory-diagnostics/、model/、network/、pdf/、plugins/、provider/
  、skills/、storage/、tools/、watch/、workflow/。
- **模型类型**：`shared/src/model-config.ts`（completeModelPropertiesDataSchema、contextWindow、
  maxOutputTokens、modality、reasoning、toolCall、structuredOutput）、`model-execution.ts`、
  `model-selection.ts`、`model-option-map/`。
- **协议适配**：Anthropic messages、OpenAI chat、OpenAI Responses（`openai-responses-tool-continuation-
  boundary.md`）、OpenRouter reasoning、Google 原生。
- **用量**：`model_usage`／`turn_usage`／`tool_usage` 三表，`usage/stats` 协议，`APP_USAGE_RANGES`。
- **对照本仓**：`whcode-llm`（provider、stream、retry、metering、correlation、trace、transport_events、
  http）；测试模型 SenseNova 6.8 Flash Lite。三表用量与本地仪表盘缺失 → REC-006。

## D5 UI 设计系统与四端

- **DESIGN.md**（677 行）：`text-ui-*` 七级角色化字号（xl 18／lg 16／base 14／caption 13／sm 12／
  xs 10／2xs 9；`--ui-font-size` 默认 14px；禁止改 html 字号）；圆角层级（布局区不计层，首个圆角
  rounded-xl，逐级 lg→md→sm；basic controls 按最近父级降一级；dialog 2xl、菜单 lg、预览 xl、
  pill 专属 rounded-full）；语义色族（brand／icon／accent／surface 系／card 系／popover／menu／input 系／
  text 三级／border 系／feedback 系）＋git status／mention 专用色；elevation 四档；motion 克制；
  extension slots 契约（壳层渲染全部样式、白名单图标）。
- **组件库**：`packages/ui/src/components/ui/`（button、input、card、menu、tabs 等 primitive）；
  v4 目录 177 文件（ConversationComposer、ConversationHeader、V4ChatPane、workbench*、workflow*、
  bot*、SubagentDrilldown 等）。
- **四端**：desktop（Electron）、web（React，71 文件）、mobile（远控）、cli（TUI 字符网格）。
- **对照本仓**：六套精确色值（冻结）、间距刻度 4/8/12/16/24/32、字号刻度、RTL 四端镜像、Web 预算；
  GUI `lib.rs` 17176 行单体。缺角色化字号／圆角层级／elevation／语义色族；GUI 组件化缺失
  → REC-001、REC-013。

## D6 扩展面

- **扩展宿主**：`docs/plugins/extension-host.md`（1741 行）：全 App 唯一扩展进程（utilityProcess，
  照抄 cron scheduler 进程管理）；扩展＝插件清单 `extension` 键声明组件；插槽只提供数据；
  能力表闭集（`extension-host/capabilities.ts` 的 `EXTENSION_CAPABILITIES`、`CapabilityDef`、
  call/subscribe）；扩展视图为侧栏标签页；阶段 P1—P5、宿主能力 H1—H12（H13 不做）。
- **明确不做**：不按插件隔离进程、不支持多窗口、CLI 与 Renderer 不直连扩展进程、不支持远程工作区
  运行扩展代码、Web／手机远控无插槽、插槽不接受 HTML／SVG／样式。
- **MCP Apps 预算**：`MCP_APPS_*_MAX_BYTES`、`TIMEOUT_MS`、`CONTENT_MAX_BYTES` 等严格常量。
- **对照本仓**：`whcode-mcp`（config、manager、protocol、session、trust）、`hook_trust` 表；有 skills；
  无扩展进程与能力表 → REC-008（Rust 版骨架）。

## D7 子代理、动态工作流与自动化

- **子代理**：`docs/subagent-*.md`（约 11 篇）：compatibility、respond-to-coordinator、
  timeout-policy、built-in model overrides、session directory、side-tabs、listing attachment、
  runtime refresh、background-subagent-join、cli-background-subagent-wake-plan。
- **动态工作流**：`docs/dynamic-workflow/`（launch.md 等）、表 `dwf_actor`／`dwf_event`／`dwf_node`／
  `dwf_run`、`DYNAMIC_WORKFLOW_MODES`。
- **自动化**：`docs/automation-*.md`（create-limit、edit-status、hourly-interval）、
  `automations`／`automation_runs` 表、`off-peak-tasks`。
- **Bot**：`docs/bots*.md`（约 8 篇，飞书群协作、流式卡、私聊同步、过期回调）。
- **对照本仓**：`whcode-app::subagents`（parked／lost、join、cancel_all、watchdog 120s、
  MAX_DEPTH=1、有界槽位）、`automation_tasks` 表、`whcode-ssh`；机制基本对齐，缺 dwf 级 actor/event
  模型与 off-peak → 建议按需登记，不强制。

## D8 产品与文档体系

- **能力地图**：`docs/product-capability-map.md` 27 群＋三层运行边界＋状态所有权表；套餐、App Usage
  与可观测性边界；Office 与 Computer Use 孵化；2026-08 当前事实补充。
- **文档规模**：`docs/` 约 250 篇主题式文档＋约 50 子目录；`docs/adr/` 仅 4 篇。
- **周边**：插件商店与发布、移动远控、远程（SSH／WSL／Docker）、Office 预览（只读）、Computer Use
  （macOS beta、fail closed）、反馈、用量图表、资源管理器、周末横幅、rewards。
- **对照本仓**：141 篇 ADR＋20 篇指南＋specs 四件套；文档治理密度更高；建议补功能规格层 → REC-010；
  004 覆盖度补登 → REC-011。
