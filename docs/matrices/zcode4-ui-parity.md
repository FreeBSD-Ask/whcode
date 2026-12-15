# ZCode 4.2 功能与 UI 对等矩阵（受校验产物）

- **基线**：ZCode `4.2.0`，commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`（2026-12-07；
  该 commit 无 tag，基线以 commit 固定）
- **旧基线**：`v4.0.0`，commit `a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23）；
  4.0 结论作为历史保留
- **依据**：ADR-105、ADR-123；`docs/guides/zcode4-alignment.md`；`research/zcode4-comparison/`；
  任务书 v6（`specs/001-whcode-harness/source-whcode-taskbook-v6-zcode420-alignment.md`，TB-15—TB-20）
- **状态枚举**：`已对齐`／`部分`／`缺`／`有意差异`。`缺` 必须有目标 FR；`有意差异` 必须写
  差异、代价与复审触发；“登记不排期”写在差异列，仍属 `缺`。
- **校验**：`cargo test -p whcode-tests --test whcode4_parity`；行序、状态枚举、缺口 FR 与
  有意差异理由缺失即失败。
- **更新规则**：每批对齐只改与本批相关的行；新增面先登记再实施；上游基线变化先复审。
- **最后更新**：2026-12-09（权限模式的 Web 路由与 GUI 风险确认、后台任务列表接口回填；基线 4.2.0 行不变）。：上游增量触及的既有面由 `已对齐` 降为 `部分` 并补
  FR-831—849／T461—479／Check 533—551；新增 16 行；统计见 §3）。

## 1. 域级矩阵

| 域 | 面 | ZCode 4.2 证据 | WHCode 锚点 | 状态 | 目标 FR／任务／Check | 复审触发 |
|---|---|---|---|---|---|---|
| A 核心循环 | turn 循环与多轮工具编排 | `docs/architecture/message-flow.md` | ADR-044／T204—T212 | 已对齐 | 既有 FR-718—724 | 上游 turn 协议变化 |
| A 核心循环 | turn 头与投影行 | `docs/v4-refactor/02-projection.md` | `whcode-app::projection`（行身份／delta／epoch／seq／resync 裁决／订阅端 reducer）；`/api/chat/projection` 与 `resync`；Web 前端 `projection.js` 消费 snapshot／resume／delta 并渲染投影行；Chrome 无头视觉冒烟＋CI（platform-verification 47004209406、CodeQL 47004209404）通过；`latest_file_changes` 已落（T461／Check 533：只认成功完成的 write_file／edit_file、按轮次开始序取最近、迟到旧轮不抢占、规范路径去重且 ≤32）；`completed_activity_count` 已落（只认最近一个有活动的轮次、空轮不切换、失败／拒绝／停止不计、不受预览条数限制；schema v3，`projection.js` 常量同步为 3），`activeInputClientId`／`replacementKind` 未落 | 部分 | 既有 FR-810／T439／Check 511；增量 FR-831／T461／Check 533 | 协议 schema 变化 |
| A 核心循环 | 中途投喂（steer） | `docs/ui/chat-message-queue.md` | FR-808 单条 steer；无 UI 队列 | 部分 | FR-811／T440；增量 FR-833／T463 | 队列语义变化 |
| A 核心循环 | Goal 命令与继续 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | `/goal`／`/target`／`replace`／`resume` 经应用门面；GUI 输入拦截＋运行中有界 FIFO（8）保序；Web `GET/POST /api/goal`；CUI `session goal`（含 `--verify-command`／`--verify`）；TUI 未接命令面（经 GUI 目标输入） | 部分 | FR-818／T447／Check 519 | Goal 协议变化 |
| A 核心循环 | 压缩摘要 | `docs/chat/chat-summary-panel.md` | FR-755 | 已对齐 | 既有 FR-755 | 摘要策略变化 |
| A 核心循环 | Prompt Snapshot 与上下文组成 | `apps/zcode-cli/docs/design/v2/loop/prompt-snapshot.md` | FR-806 部分 | 缺 | FR-810／T439 | 上下文协议变化 |
| B 工具系统 | 内建工具全家桶 | `docs/tools/*.md` | ADR-048／T213—T219 | 已对齐 | 既有 FR-725—729 | 工具目录变化 |
| B 工具系统 | 工具调用卡 | `docs/ui/tool-display-rendering.md` | FR-743／T256—T257 | 已对齐 | 既有 FR-743 | 卡片状态机变化 |
| B 工具系统 | 后台 Bash 与输出详情 | `docs/background-bash-output-details.md` | `shell` 的 `run_in_background`（立即返回任务 id）＋`task_output`（8 KiB 有界尾读）／`task_stop`（幂等）／`task_list`（前端任务视图，不经模型工具暴露）；进程内共享任务表（在途上限 4、终态保留 16、满额 Backpressure、8 MiB／任务有界输出、Drop 全量回收，`GitBashShellExecutor`）；真实进程测试与单次资源测量（线程 10／句柄 164／RSS 10.7 MB）。缺：bash 输出的 side pane 标签页与暂停跟随等 UI、超时自动转后台、Job Object 级进程树收口 | 部分 | FR-814／T443／Check 515；增量 FR-832／T462／Check 534；设计档案 `docs/analysis/background-shell-tasks-design-2026-12-08.md` | 后台任务语义变化 |
| B 工具系统 | 内联 diff 与 patch | `docs/ui/tool-inline-diff.md` | `view.diff` 默认折叠长上下文（变更行与前后 3 行保留、可展开）并对行文本二次脱敏（Bearer／`sk-`／`token=` 等）；工具卡输出中的 unified diff 同样识别、折叠／展开并复用同一脱敏口径（120 行上限） | 部分 | FR-817／T446／Check 518 | diff 形态变化 |
| M 前端 | 文件与代码预览 | `docs/ui/file-display.md` | GUI／Web 同一 `whcode_app::preview` 口径（文本扩展名白名单、根内校验、256 KiB 上限、NUL／非 UTF-8 拒绝）；Office／PDF／PPTX 与图片委托系统默认应用打开（无内嵌查看器）；Web `GET /api/preview` 已接线 | 部分 | FR-817／T446／Check 518 | 预览协议变化 |
| B 工具系统 | 输出预算与截断 | `docs/mcp-tool-output-budget.md` | 64 KiB 截断 | 已对齐 | 既有 FR-757 | 预算修订 |
| B 工具系统 | deferred tool schema 与工具可达性 | `apps/zcode-cli/docs/design/v2/tools/tool-reachability.md`[待验证路径] | 工具注册表在装配期全量声明参数与输出 schema（`whcode-tools::registry`）；无按需加载、分级披露或工具可达性过滤，MCP 工具同样全量注入 | 缺 | FR-810／T439 | 工具目录或上下文预算策略变化 |
| C 权限审批 | 四态审批 broker | `packages/interaction/user-approval/src/index.ts` | FR-754／ADR-064 | 已对齐 | 既有 FR-754 | 审批语义变化 |
| C 权限审批 | 工具级权限规则 | `docs/permission-project-approval.md` | FR-803 | 已对齐 | 既有 FR-803 | 规则存储变化 |
| C 权限审批 | 审批卡与记住规则 | `docs/ui/confirm-dialog.md` | GUI 审批卡四态按钮（含记住规则）、Web `web.approval.remember`／`reject_remember`；`whcode-app::approval_rules::remember_rule` 落库并审计、可列出撤销（`approval_rules`）；TUI／CUI 无交互审批卡（走策略与确认） | 部分 | FR-745／T256 | 审批语义或规则存储变化 |
| C 权限审批 | 权限模式（ask／plan／yolo） | `docs/ui/yolo-mode-confirmation.md` | 计划模式有（独立维度）；yolo：会话级 `PermissionModeChanged`（只许用户切换、可撤销）、审批闸门自动批准 ask 规则并成对审计（deny 与 fail-closed 不变）、CUI `session permission-mode`、TUI `K`、GUI 操作面板（切 yolo 前有风险确认行，可取消）与 Web `GET/POST /api/permission-mode`。缺：Composer 菜单化、勾选式风险确认、Web／GUI 的前端控件与当前模式展示 | 部分 | FR-813／T442／Check 514 | 模式语义变化 |
| C 权限审批 | 工作区信任 | `docs/mcp-*`、`docs/plugin-*` | MCP 信任 ADR-104；skills／hooks 未覆盖 | 部分 | FR-820／T449 | 新执行面出现 |
| C 权限审批 | 图片输入与浏览器／CUA 设备面 | `docs/browser-use/*`、`docs/cua/*` | 图片闭集（png／jpeg／webp 魔数）、5 MiB 单件／20 MiB 总量／10 张（ADR-112 §7 修订）、工作区词法路径、6 个稳定错误码；设备三能力默认拒绝／显式授权／立即撤销；默认安装不含设备控制（ADR-112）；上传与执行后端未接线 | 部分 | FR-824／T453／Check 525 | 设备执行或上传接线 |
| D 分叉回滚 | 会话分叉 | `docs/v4-refactor/06-ui.md` | FR-769 | 已对齐 | 既有 FR-769 | 分叉边界变化 |
| D 分叉回滚 | 对话剪枝／回退 | `docs/file-summary-safe-rewind.md` | FR-775 | 部分 | 既有 FR-775；增量 FR-833／T463 | 回退语义变化 |
| D 分叉回滚 | 文件前像回滚 | `docs/chat/changes-tool-call-grouping.md` | FR-776 | 已对齐 | 既有 FR-776 | 前像策略变化 |
| D 分叉回滚 | Goal 分叉状态 | `docs/chat/goal-session-fork-state.md` | 分叉按事件前缀复制：子会话继承分叉点前的目标与已封闭验证，空分叉不继承，父会话之后的变更不进入子会话（`fork_inherits_goal_and_closed_verifications_but_not_later_parent_changes`）；目标以整值事件＋验证事件表达，activity 计时器等运行字段本就不持久化 | 已对齐 | FR-818／T447 | Goal 协议变化 |
| E 上下文 | 上下文窗口徽标与缓存命中 | `docs/ui/model-provider-context-window-badge.md` | 无 | 缺 | FR-816／T445／Check 517 | 用量协议变化 |
| E 上下文 | 用量与配额面板 | `docs/coding-plan-context-usage.md` | 原生 GUI `panels` 用量区读 `usage_anchor`（实测 token ／字符比，无锚点显空）；配额面板无供应商数据源，登记缺口（未取得，不伪造数值） | 部分 | FR-816／T445 | 供应商用量变化 |
| F 子代理 | 子代理派生 | `docs/agent-background-subagent-join.md` | ADR-052 | 已对齐 | 既有 FR-749 | 子代理协议变化 |
| F 子代理 | 后台子代理与 join | `docs/agent-background-subagent-join.md` | `whcode_app::subagents` 状态机与 ADR-111（join 保序、看门狗、取消、结构化失败、上限 2／16／深度 1）＋`workflow` 声明式依赖调度（无环、就绪批次 ≤2、失败只跳过传递依赖）；serve 循环派发真实子 turn（子会话 `subagent:<parent>:<id>`）、模型经 `spawn_subagent`（仅 serve 装配暴露）；事件镜像与 UI 徽标未取 | 部分 | FR-819／T448／Check 520 | 后台语义变化 |
| F 子代理 | 子代理 UI 徽标 | `docs/ui/subagents-*.md` | 运行视图有；颜色／模型／工具徽标未取 | 部分 | FR-819／T448 | UI 规范变化 |
| F 子代理 | 并发上限与编排 | `docs/dynamic-workflow/concurrency.md` | 编排状态机硬上限（在途 2、累计 16、深度 1）与 ADR-111；全局有界执行器 `whcode-runtime::executor`（CPU `min(核,8)`／I/O 4）复用 `run_bounded`（顶层分片）；子代理派发占 `active_turns` 槽位、join 后归还 | 部分 | FR-826／T455／Check 527 | 并发模型变化 |
| G 计划与 Goal | 计划模式软引导 | `docs/plan-mode-independent-state.md` | FR-774 | 已对齐 | 既有 FR-774 | 计划语义变化 |
| G 计划与 Goal | 计划审批边界 | `docs/plan-mode-approval-boundary.md` | 有确认；GUI 退出计划模式需人工确认（进入无需）、运行中拒绝；无边界卡 | 部分 | FR-818／T447 | 审批语义变化 |
| G 计划与 Goal | Goal 设置／替换／恢复 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | 设置／替换／恢复与只读视图已落；GUI 运行中入队保序、Web `/api/goal`；CUI `session goal` 已接（含验证命令与立即验证）；TUI 未接命令面 | 部分 | FR-818／T447 | Goal 协议变化 |
| G 计划与 Goal | Goal 验证分界与 todo 摘要 | `docs/chat/goal-verification-divider.md` | `whcode-app::goal_verification` 时间线模型：行身份 `goal:<target>:iteration:<n>`、迭代只在 start 推进、failed_closed／畸形失败开放、取消不完成、上限 32；用户触发（`/goal verify`／CUI `--verify`／Web `action: verify`）与模型触发（`verify_goal` 工具）均落事件；TUI 对话顶栏显示 Goal＋待办计数＋验证徽标（13 套本地化）；todo 摘要分组未取 | 部分 | FR-818／T447 | 投影行变化 |
| H 技能 | SKILL.md 与 frontmatter | `docs/skills/*` | ADR-053 | 已对齐 | 既有 FR-791 | 技能格式变化 |
| H 技能 | 技能目录、slash 与 `$` mention | `docs/ui/conversation-skill-catalog-lifecycle.md` | 浏览有；GUI `/skills` 只读列出（前 8 项、空目录说明）；`$` mention 候选行按前缀过滤（≤8）并插入 `$name `，不扫描正文／不发模型 | 部分 | FR-820／T449／Check 521；增量 FR-841／T471／Check 543 | 目录协议变化 |
| H 技能 | 技能锁与分发 | `skills-lock.json` | 无 | 缺 | FR-820／T449（登记不排期，供应链风险） | 供应链策略变化 |
| I MCP | stdio 与 HTTP 传输 | `docs/mcp-platform-boundary.md` | ADR-054／055 | 已对齐 | 既有 FR-736—738 | 传输协议变化 |
| I MCP | 多服务器握手并行 | `docs/v4-refactor/05-transport-and-backpressure.md`[待验证握手并行证据] | `run_bounded`＋MCP 接入共用进程级 `io_gate()`（4）；结果按配置索引；批次不可取消（启动步骤） | 部分 | FR-826／T455／Check 527 | 并发上限或测量变化 |
| I MCP | resources 与 instructions | `docs/mcp-apps-resource-mime-spec.md` | FR-785 | 已对齐 | 既有 FR-785 | MCP 规范变化 |
| I MCP | OAuth | `docs/mcp-oauth-client-auth.md` | 无 | 缺 | FR-820／T449（安全审批） | OAuth 规范变化 |
| I MCP | 双时代版本协商 | `docs/mcp-dual-era-version-negotiation.md` | 未核对 | 部分 | FR-820／T449 | 协议版本变化 |
| I MCP | 工具目录异步缓存 | `docs/mcp-async-tool-catalog-cache.md` | 无 | 缺 | FR-820／T449 | 目录协议变化 |
| J Hook 与插件 | Hook 生命周期与 matcher | `docs/hooks-runtime-contract.md` | `whcode-app::hooks` 四事件闭集与 matcher（`None` 全匹配；竖线分隔的精确名或 `*`，≤8 模式，shell 元字符拒绝）；工作区 `.whcode/hooks.json` 加载（≤64 KiB、未知字段忽略、非法整体拒绝、加载即未信任，与 ZCode `.zcode/config.json` 有意不同）；执行后端未接线 | 部分 | FR-820／T449 | Hook 协议变化 |
| J Hook 与插件 | Hook 信任审批 | `docs/hook-trust-handled-label-diagnosis.md`、`docs/specs/workspace-hook-trust.md` | 默认拒绝、显式信任、立即撤销；就绪与待审批分列；`run_ready` 只把已信任 Hook 交给注入执行器（未信任永不调用、失败隔离）；信任持久化绑定定义指纹（`hook_trust`，schema v25，行数 ≤64，写清单并审计，配置改动即回到未信任）（ADR-114 §2.8）；CUI `hook list/trust/revoke` 与受限子进程执行（ADR-120）；GUI 设置只读 Hook 节含信任／撤销与未绑定入口脚本提示（`script_unbound`，FR-842）；未绑定提示只说明“只信任命令文本”并给相对路径建议，不改 Admission、不新增按钮（T472／Check 544）；GUI 侧异步执行接线未取 | 部分 | FR-820／T449／Check 521；FR-842／T472／Check 544 | 信任模型变化 |
| J Hook 与插件 | 插件市场与运行期加载 | `docs/plugin-marketplace-ui-ux.md` | 无 | 有意差异 | 差异：静态分层与零 unsafe 不允许运行期加载；代价：无市场；承担者：插件需求方；复审触发：插件沙箱 ADR 批准 | 插件沙箱 ADR |
| J Hook 与插件 | 插件能力设置 | `docs/plugin-capabilities-settings.md` | 无 | 缺 | FR-820／T449（登记不排期，运行期插件加载受静态分层约束） | 插件沙箱 ADR 批准 |
| J Hook 与插件 | 外部 agent 配置只读导入 | `docs/external-agent-skills-import.md` | `skills::scan_external` 只读扫描工作区级六来源（claude／codex／opencode／trae／qwen／roo），坏文件警告跳过、总数 ≤64、不复制不建链；`import_external_skill` 复制模式导入（不覆盖、≤256 文件／32 MiB、跳过符号链接）；软链、用户级来源与导入 UI 未接 | 部分 | FR-820／T449／Check 521 | 外部格式变化 |
| K 供应商 | 多协议与流式 | `packages/provider/*` | 五协议 WireProtocol | 已对齐 | 既有 FR-201—208 | 协议变化 |
| K 供应商 | 重试与空闲超时 | `docs/model-request-output-tokens.md` | ADR-050 | 已对齐 | 既有 FR-754 批次 | 重试策略变化 |
| K 供应商 | 模型目录与徽标 | `docs/model-provider-catalog-metadata.md` | FR-773／ADR-031 修订；能力闭集随 `ModelOption` 进 `llm.models` 摘要与 Web `/api/llm/models`，Web `chat.js` 下拉／badge 与 GUI `format_catalogue_model` 均消费（未声明即空，不猜测） | 部分 | 既有 FR-773；增量 FR-838／T468／Check 540 | 目录协议变化 |
| K 供应商 | 模型解析链 | `docs/chat/model-resolution-chain-audit.md` | 三路径（发送／切换／恢复）收敛 `ProviderRegistry::find`／`profiles()`；目录缺失回退自由输入；审计落 `docs/analysis/supplier-resolution-2026-12-02.md` | 部分 | FR-823／T452／Check 524 | 发送／切换／恢复路径变化 |
| K 供应商 | Coding Plan 与配额 | `docs/coding-plan/*` | 按剖面承载（无剖面即关闭、凭据来自环境变量不落库、删剖面即撤销）；开关 UI 面缺 | 缺 | FR-823／T452（可选、默认关闭，不排期） | 云能力批准 |
| K 供应商 | Composer 思考深度与模式 | `docs/composer-model-thinking.md` | 协议有；Web 徽标消费，GUI 思考深度／模式徽标缺 | 部分 | FR-823／T452；增量 FR-839／T469／Check 541 | 模型参数变化 |
| L 持久化 | 事件溯源与幂等 | `docs/conversation-transcript-storage.md` | ADR-001／036 | 已对齐 | 既有 FR-201—208 | 存储协议变化 |
| L 持久化 | V4 投影与恢复 | `docs/v4-refactor/04-sync-and-recovery.md` | 投影 epoch／seq／delta／resync＋WS 实时 delta＋写请求 commandId 幂等已接；Web 前端 `projection.js` 消费投影行；Chrome 无头视觉冒烟＋CI（47004209406／47004209404）通过 | 已对齐 | FR-810／T439 | 同步协议变化 |
| L 持久化 | schema 迁移与备份 | `docs/desktop/database-migration-startup-gate-plan.md` | FR-767 | 已对齐 | 既有 FR-767 | 迁移策略变化 |
| L 持久化 | sessions-index 活性摘要 | `docs/v4-refactor/14-sessions-index.md` | GUI 会话视图与侧栏原生 `●` 标记运行中；置顶（v19）与未读（v20）持久、可撤销；草稿（v21）与文件变更摘要／通知路由已接线 | 已对齐 | FR-813／T442／Check 514 | 索引协议变化 |
| L 持久化 | tasks 组织态 | `docs/v4-refactor/06-ui.md` | tasks 表有；组织态缺 | 缺 | FR-813／T442 | 组织态语义变化 |
| M 前端 | 三栏工作区 | `docs/ui/workspace-layout.md` | GUI 侧栏＋主区＋可开关右栏（side pane：Files／Tasks／Diff／Terminal）；右栏切换与内容有界 | 部分 | FR-814／T443／Check 515；增量 FR-835／T465／Check 537 | 布局规范变化 |
| M 前端 | 多会话分屏 | `docs/v4-refactor/06-ui.md` | GUI 1—4 窗格、焦点路由、布局持久化（v22）、关闭不停止会话；窗格标题原生 `pick_list` 可在窗格内切换会话（不移动焦点）；side pane 含 Files（懒加载文件树）／Tasks／Diff／Terminal 四标签（终端为管道式，ADR-115） | 部分 | FR-814／T443 | 分屏语义变化 |
| M 前端 | 命令面板 Cmd+K | `docs/ui/command-center-cmd-k.md` | GUI 原生命令面板：21 命令、名称／别名／来源过滤、来源 tabs、快捷键注册与冲突检测、`ui.shortcuts` 覆盖；`#` 任务／`@` 文件范围搜索已接（前缀式：任务跳转、文件插入 mention，动态结果有界） | 部分 | FR-815／T444／Check 516 | 命令注册表变化 |
| M 前端 | 任务侧栏分组／置顶／未读 | `docs/ui/sidebar-task-view-switcher.md` | GUI Tasks 分组；会话置顶（v19）、未读（v20）、会话草稿（v21）、通知路由、侧栏分页、会话×任务字段级 join 与草稿 pane 首发晋升；Web 会话列表同源渲染置顶／未读／任务进度、仅未读筛选、置顶分区与分页（T442）；GUI 与 Web 均有置顶独立分区 | 部分 | FR-813／T442 | 侧栏语义变化 |
| M 前端 | 终端标签 | `docs/ui/terminal-sessions.md` | side pane Terminal 标签：管道式 shell（标准进程管道，无 PTY；单会话、行输入、500 行／64 KiB 有界输出，stderr 各一读线程；交互式 TUI 与 ANSI 屏幕明确不支持，ADR-115）；SSH 终端仍是远程面 | 部分 | FR-814／T443／Check 515 | 终端模型变化 |
| M 前端 | 工作区文件树 | `docs/ui/workspace-file-tree.md` | side pane Files 标签：按需目录懒加载、200 条／目录上限、只读预览；Git 状态／搜索／拖拽未实现 | 部分 | FR-814／T443 | 文件树协议变化 |
| M 前端 | 工作区文件索引并行 | ADR-106／T455 | 顶层目录分片＋`run_bounded` 共用 `io_gate()`（4）；合并无重复、按索引与短路径优先排序；同夹具 48 目录×100 文件 3 轮累加 `serial=37ms bounded=16ms`（本地单次，分位数未取得） | 部分 | FR-826／T455／Check 527 | 索引策略变化 |
| M 前端 | 设置页全量 | `docs/ui/settings-*.md` | 外观（六主题＋恢复默认）、供应商目录入口、字体状态、用量、快捷键、证书、MCP／技能／子代理读面与 Hook 只读信任面；偏好落工作区 `ui.json`（可撤销、可持久化）；字号 80—160 可设可存并经文本汇聚点全局缩放；配额面板（无供应商数据源）与上下文窗口徽标（无输入窗口上限）缺，插件市场不排期 | 部分 | FR-816／T445／Check 517；增量 FR-839／T469／Check 541 | 设置项变化 |
| M 前端 | 六套主题与字号 | `docs/ui/zai-themes.md` | FR-739／740 已对齐（六主题 token 精确色值）；字号设置 80—160 可持久化、重启恢复，且经 `rich_line`／`colored_line`／`md_elements` 汇聚点全局缩放 | 已对齐 | FR-816／T445 | 主题 token 变化 |
| M 前端 | Web 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | T440／Check 512 已完成 | 部分 | FR-811／T440（GUI／TUI 归 FR-812） | 布局规范变化 |
| M 前端 | GUI／TUI 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | GUI 以 stack 覆盖 dock；TUI 转写区＋composer 行；按键注入未取 | 部分 | FR-812／T441／Check 513 | 布局规范变化 |
| M 前端 | 内嵌浏览器预览 | `docs/ui/web-embedded-browser-capability.md` | 无 | 有意差异 | 差异：ADR-026 禁 WebView；代替方案：文本直显、二进制委托系统默认应用打开；代价：无内嵌 PDF／Office 查看器；承担者：桌面用户；复审触发：ADR-026 修订 | ADR-026 复审 |
| M 前端 | 双端设置语义 | `docs/ui/settings-*.md` | GUI 为桌面本地设置（外观／字体／供应商／快捷键／用量）；Web 为证书库设置（ADR-040）；仅证书读写同源 | 有意差异 | 差异：Web 无桌面外观与字体，GUI 不写证书库；代价：两端设置项不完全重合；承担者：双端用户；复审触发：设置面合并 ADR 批准 | 设置面合并 ADR |
| M 前端 | 登录与引导 | `docs/ui/login-page.md` | 无强制登录 | 有意差异 | 差异：NFR-218 不强制账户；代价：无云端同步；承担者：用户；复审触发：云能力批准 | 云能力批准 |
| M 前端 | 可调整宽度与自动折叠 | `docs/ui/workspace-resize-auto-collapse.md` | GUI side pane 变窄自动收起已落（`apply_window_size`：只在变窄时、对话区 <480 px 收起容器且保留标签与内容、不自动恢复）。缺：拖拽调整宽度（侧栏与 side pane 仍固定）、sidebar 的 360 px 收起规则（GUI 无侧栏开合状态） | 部分 | FR-814／T443／Check 515 | 布局规范变化 |
| M 前端 | 平台快捷键 | `docs/ui/platform-primary-keyboard-shortcuts.md` | GUI `palette` 平台主修饰键、可配置绑定（`ui.shortcuts`）、冲突检测与设置页清单；TUI 固定键位；Web 无快捷键注册表 | 部分 | FR-815／T444／Check 516 | 快捷键规范变化 |
| M 前端 | Windows 标题栏菜单 | `docs/ui/windows-titlebar-menu.md`、`windows-caption-menu-button.md` | 原生窗口默认装饰（`window::Settings::default`）；无应用内标题栏菜单 | 缺 | FR-814／T443／Check 515 | 窗口外壳规范变化 |
| M 前端 | 虚拟滚动与回到底部 | `docs/ui/chat-virtual-scroll.md`、`chat-scroll-bottom-pinning.md` | TUI 自尾部滚动窗口（`scroll_from_end`，转写有界）；Web `isNearBottom` 吸底跟随；GUI 原生滚动；无虚拟化行测高缓存与 `loadOlder` | 部分 | FR-812／T441／Check 513 | 滚动模型变化 |
| M 前端 | 消息操作（重试／分叉／编辑重跑） | `docs/ui/chat-user-message-retry.md`、`docs/chat/assistant-latest-part-actions.md` | 分叉与回退有（FR-769／775／776）；无消息级重试、编辑重跑与助手分段操作 | 部分 | FR-812／T441／Check 513 | 消息动作语义变化 |
| M 前端 | 流式 markdown 与代码块 | `docs/chat/assistant-streaming-text-rendering.md` | GUI `md_project` 与 Web `markdown.js` 同一最小集（标题／列表／代码围栏／行内码）；TUI 纯文本转写 | 部分 | FR-812／T441／Check 513 | 渲染规范变化 |
| M 前端 | Mermaid 与表格滚动 | `docs/chat/mermaid-rendering.md`、`docs/markdown-table-scroll-mode-toggle.md` | 无；`markdown.js` 明确登记 mermaid 不在最小集 | 缺 | FR-817／T446／Check 518 | 渲染规范变化 |
| M 前端 | 错误横幅 | `docs/chat/error-banner-restore-dismissal.md` | GUI `chat_last`／`op_feedback`、Web 状态行、TUI 状态行；无横幅恢复与关闭语义 | 部分 | FR-812／T441／Check 513 | 错误呈现规范变化 |
| M 前端 | 会话查找 | `docs/ui/chat-find-placement.md`、`task-find-dialog.md` | GUI 内容检索面板（`whcode_app::search`，FR-780）与侧栏过滤；Web 仅会话列表过滤；TUI 无检索 | 部分 | FR-815／T444／Check 516 | 检索范围变化 |
| M 前端 | Composer 附件 | `docs/ui/chat-file-attachments.md`、`chat-long-paste-text-attachment.md` | `whcode-app::media` 校验与判定（魔数闭集、5 MiB／20 MiB／10 张、工作区路径）、分类（魔数优先、扩展名／MIME 兜底）、预览落点（图片对话框／右侧面板 tab／移动弹窗／不可预览）与 `.ts` 系列 MIME 归一；GUI 选择面板与拖拽；`whcode_app::attachments` 五协议图片编码（OpenAI／Cohere `image_url`、Anthropic `image` 块、Gemini `inline_data`、Ollama 裸 base64）与 PDF 页数分支（`lopdf`，>10 页转引用文字、失败不猜页数）；四端发送入口（GUI 路径、TUI `/attach`、CUI `--attach`、Web 暂存＋`attachment_ids`）；PDF 与文本正文不进入请求为有意差异（ADR-128 §2.6） | 已对齐 | FR-811／T440／Check 512；FR-833／T463／Check 535 | 附件协议变化 |
| M 前端 | Composer mention（@ 文件／# 会话） | `docs/ui/mention-panel-layout.md`、`mention-node-tokens.md` | GUI `@` 文件候选面板插入提示词；`$` 技能 mention 见 H 域行；`#` 会话 mention 无；Web／TUI 无 mention 面 | 部分 | FR-811／T440／Check 512 | mention 协议变化 |
| M 前端 | slash 命令目录 | `docs/ui/slash-command-skill-suggestions.md` | GUI 本地斜杠命令最小集（new／rename／archive／models／skill／theme／help／goal）；无候选目录与描述；Web／TUI 无 | 部分 | FR-815／T444／Check 516 | 命令目录变化 |
| M 前端 | 草稿持久化与 prompt 历史 | `docs/ui/composer-text-draft-persistence.md`、`composer-prompt-history.md` | GUI 会话草稿经 `session_drafts`（schema v21）保存／恢复／清空；无输入历史上下翻；Web 有草稿 API 但前端未接；TUI 无草稿持久化 | 部分 | FR-811／T440／Check 512 | 草稿或历史语义变化 |
| M 前端 | 空态问候与建议提示 | `docs/ui/chat-empty-time-greeting.md`、`conversation-draft-suggested-prompts.md` | GUI 空态欢迎块与选会话入口；建议提示词缺；Web／TUI 仅空数据文案 | 部分 | FR-812／T441／Check 513 | 空态规范变化 |
| M 前端 | 任务时间线分组 | `docs/ui/sidebar-task-timeline-groups.md` | 任务按状态分组（`grouped_task_indexes`）＋GUI 可逆的“按状态／按时间线”切换；时间线按近 24 小时／近 7 天／更早分桶（`timeline_task_indexes`，组内保留原索引，边界含在最近组）。缺：上游的今天／昨天／2—3 天前／本周／上周／本月／上月九级阶梯与按 UI 语言的自然周起点（需本地时区与 locale 周规则） | 部分 | FR-813／T442／Check 514 | 侧栏语义变化 |
| M 前端 | Markdown／Mermaid 预览 | `docs/ui/markdown-preview-renderers.md` | GUI／Web 最小 markdown 渲染；无 mermaid、表格与预览专用渲染器 | 部分 | FR-817／T446／Check 518 | 渲染规范变化 |
| M 前端 | 设置外壳、二级导航与搜索 | `docs/ui/settings-sidebar-layout.md`、`settings-secondary-navigation.md`、`settings-search-input.md` | GUI `panels_panel` 单页分节与 Web 证书设置页；无二级导航与设置搜索 | 部分 | FR-816／T445／Check 517 | 设置结构变化 |
| M 前端 | 模型供应商两栏 | `docs/ui/settings-model-provider-two-column-layout.md` | GUI 供应商剖面选择与模型目录列表，Web 设置页无供应商面；无两栏布局 | 部分 | FR-816／FR-823／T445 | 供应商设置变化 |
| M 前端 | 日志导出 | `docs/ui/sidebar-footer-log-export.md` | 事件导出有（CUI `events export`、Web `/api/events/export`，脱敏与分页）；日志文件导出无 | 部分 | FR-825／T454／Check 526 | 导出格式变化 |
| M 前端 | 自动更新与发布说明 | `docs/desktop/auto-update-auto-download-install.md`、`post-update-release-notes.md` | `whcode-app::feedback::UpdatePreference` 默认关闭、显式同意；无更新检查 UI、下载安装与发布说明 | 部分 | FR-825／T454／Check 526 | 更新策略变化 |
| N 安全 | 鉴权与 Origin 校验 | `docs/architecture/*` | ADR-023／040 | 已对齐 | 既有 FR-606 | 安全模型变化 |
| N 安全 | 凭据静态加密 | `docs/desktop/*` | 不落库 | 有意差异 | 差异：ADR-040 结论为不落库；代价：无本地密文库；承担者：用户；复审触发：凭据存储 ADR 修订 | 凭据策略修订 |
| N 安全 | 日志与追踪脱敏 | `docs/monitoring/*` | 四级脱敏 | 已对齐 | 既有 FR-203 | 脱敏规则变化 |
| N 安全 | 路径与命令注入防护 | `docs/security/*`[待验证] | `whcode-app::preview::resolve_within` 拒绝绝对路径与 `..` 并做 canonicalize 前缀校验；`media::validate_workspace_path` 词法边界；`whcode-platform::process` 的进程终止参数经 argv 直传；shell 工具命令受审批闸门与白名单治理；SSH 入口白名单与显式 shell 授权 | 已对齐 | 既有 FR-729 | 威胁模型变化 |
| N 安全 | 反馈包脱敏 | `docs/ui/feedback-*.md` | `whcode-app::feedback` 诊断包（只含清单与事实行、逐行脱敏、200 行／200 字符／64 KiB 上限、预览与显式不覆盖导出）；更新默认关闭＋显式同意（ADR-113）；上传／崩溃捕获／更新后端未接线 | 部分 | FR-825／T454／Check 526；增量 FR-845／T475／Check 547 | 反馈格式变化 |
| O 远程协作 | SSH 远程开发 | `docs/ui/ssh-config-alias.md` | ADR-013 | 已对齐 | 既有 FR-611 | 平台范围变化 |
| O 远程协作 | Docker／WSL 后端 | `docs/remote/*` | 无 | 有意差异 | 差异：平台范围不含 Docker／WSL；代价：无该通道；承担者：用户；复审触发：平台范围 ADR 修订 | 平台范围修订 |
| O 远程协作 | 会话分享 | `docs/conversation-share-v1.md` | 本地脱敏导出包（自校验 sha256、事件／字节上限、不覆盖、嵌套凭据脱敏）；可选落地页未排期；降级摘要（T474／Check 546）：两类分组（未上传文件／简化显示）、文件类在前、全局最多 5 条并计 omitted，导出结果带 degraded 计数；CUI 两段式二次确认已接（缺省只预检材料并给令牌，带令牌才写盘，令牌不符即拒绝、无残留），GUI 两段式确认已接（顶栏分享入口、材料／降级展示、取消不生成包、导出到工作区内相对路径且不覆盖），Web 确认 UI 未接 | 部分 | FR-822／T451／Check 523；FR-844／T474／Check 546 | 分享格式变化 |
| O 远程协作 | 手机远控与 Bot | `docs/mobile-remote-control-android.md` | 无 | 有意差异 | 差异：需配对与最小权限 ADR；代价：无移动远控；承担者：用户；复审触发：远程安全 ADR 批准 | 远程安全 ADR |
| O 远程协作 | 自动化与定时任务 | `docs/automation-*.md` | `whcode_app::automation` 调度状态机（幂等槽、唤醒预算 4、空闲门控、重试上限、启停撤销）＋迁移 v23 持久化（启用位／`last_slot`／`attempts`、整体替换、随导出）＋`run_due` 驱动函数（同槽跨重载不重复、失败停用落库）＋v24 `prompt` 列与提示 turn 动作语义（ADR-117，空串＝尚无动作、回调送达执行侧）；周期调用方、提示投递与建会话去重未接 | 部分 | FR-821／T450／Check 522 | 调度协议或动作语义变化 |
| P 工程过程 | 文件级架构约束 | `architecture-policy.yaml` | 分层／布局／clippy | 已对齐 | 既有 NFR-214／215 | 门禁变化 |
| P 工程过程 | 净室复刻方法 | craft-anything `AGENTS.md` 规则 23—25 | ADR-105／指南已立 | 部分 | FR-809／T438 | 方法修订 |
| P 工程过程 | 黄金测试映射 | `docs/v4-refactor/13-golden-test-mapping.md` | `whcode-xtask traceability` 做 FR、任务与 Check 三方追溯；无上游黄金测试逐条映射 | 部分 | FR-809／T438 | 映射方法变化 |
| P 工程过程 | 工具链 Rust-only | craft-anything `AGENTS.md` 规则 11 | `whcode-xtask` 已迁 eol／docs-style／counts／coverage／i18n-po／check-actions（离线）／adr-limits／knowing-first／standards-baseline／traceability／workflows／code-scanning／inventory；`docs-gates` 除 coherence 外全走 Rust；`toolchain-no-python` 防复活门禁（4 个工作流登记缺口）已落；其余 22 脚本仍 Python | 部分 | FR-828／T457／Check 529 | 迁移完成 |
| P 工程过程 | 构建体积、缓存与清理 | Cargo Book《Profiles》《Build cache》 | profile 设置＋`cache report/prune`＋清理证据已立；CI 缓存键待回填 | 部分 | FR-829／T458／Check 530 | 体积或缓存策略变化 |
| M 前端 | 会话摘要四类胶囊（Goal／Todo／Changes／后台活动） | `docs/ui/chat-summary-panel.md`、`docs/v4-refactor/02-projection.md` | `whcode-app::projection` 有投影行；GUI 已落有序胶囊行（Goal → Todo → Changes → Activity，空类别不占位）：Todo 独立胶囊读最近一次整表快照（`FrontendCommand::Todos`，无快照为正确空），文案 `待办 {done}/{total}`，展开详情 ≤8 行＋总数；Activity 按当前批次运行／成功／失败计数、停止只在详情（≤8 行＋总数），Changes 打开既有浮层；7＋7＋1＋8 键 ×13 套文案；批次收起边界已落（提交即清空工具卡，历史活动不混入当前计数），历史目录与手机同源对照未接（手机端登记不排期） | 部分 | FR-832／T462／Check 534 | 摘要面板规范变化 |
| M 前端 | 附件预览落点（草稿与已发送行） | `docs/ui/chat-file-attachments.md` | `whcode-app::media` 仅图片魔数与路径校验；无附件卡片、PDF 查看器落点与已发送附件预览 | 缺 | FR-833／T463／Check 535 | 附件预览规范变化 |
| M 前端 | 轮次导航 rail 与 user row 纯文本 | `docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md` | GUI 左侧 query rail：≥2 个 query 且宽度 ≥800px 才显示，低于阈值完全隐藏不预留占位；条宽基准 8px、悬停峰值 24px、相邻 20.4／15px；点击按相对偏移滚动到对应 query（`snap_to`＋滚动区 ID）。历史按角色分渲染：user 纯文本＋复制按钮，assistant／tool 走 markdown。`whcode-app::edit::plan_edit` 给出编辑计划（有效区、用户角色、前一 TurnFinished 边界或 0、草稿、有界扫描）；`apply_edit` 支持“同时重置文件”（先写回被回退轮次前像再回退，失败不产生回退）；GUI 编辑态、回退后重发与重置文件开关已接；`canEdit` 由 `edit::can_edit_user_message` 单一裁决（最后一条用户消息且无进行中回合），GUI 已接，投影用户输入行已带 `can_edit`（schema v4）；Web／CUI 编辑入口已接（T464 续：`edit::chat_edit_plan` 先按投影裁决再给回退计划，Web `POST /api/chat/edit`＋发送前 `POST /api/rewind`，CUI `session edit --session --message`；两者只给计划、不写状态）；TUI 无对话视图（差异）；跨端编辑并发的游标漂移 e2e 未取得 | 部分 | FR-834／T464／Check 536 | 导航或 user row 规范变化 |
| M 前端 | Changes 浮层与独立 Git 区域 | `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md` | GUI 顶栏已落路径／分支／变更计数行（`WorkspaceStatus`：`git status --porcelain=v2 --branch` 经受控子进程、应用层有界解析，显式刷新与启动读取，非 Git 与未接线显式空态）；Changes 浮层已落（Composer 行开关＋Agent 文件区 ≤8 行＋总数，每行可系统打开与复制路径引用，打开经装配根 `FilePreviewer`、不内嵌浏览器；独立 Git 区 `side_diff` ≤12 行）；顶部目录 Git 浮层已落（工作区顶栏 Git 按钮，列 porcelain 变更条目 ≤12＋其余计数，非仓库／未取得显式）；暂存／提交写面四端已落（T465 续：GUI 逐条暂存＋说明→确认两段式；Web `GET /api/workspace/status` 与 `POST /api/workspace/git/stage／commit`、Diff 视图 Git 区；TUI `g`／`G` 路径、`c` 说明 `y` 确认；CUI `session git-stage／git-commit`，提交 `--yes` 执行；面 `workspace.git.stage`／`workspace.git.commit` 四端已实现）；仍无任务／项目二级顶栏 | 部分 | FR-835／T465／Check 537 | 工作区顶栏或 Git 浮层规范变化 |
| D 分叉回滚 | worktree 任务 | `docs/git/worktree.md` | `whcode-app::worktree` 已有离线模型（porcelain 解析、主检出／受管／遗留／外部四类、受管根内创建计划、拒绝删主检出／锁定／根外条目）；CUI 执行面已接（`session worktrees` 列清单并分类，面 `worktree.list`；`session worktree-add` 预览确认＋审计先行＋`workspace.manage`，面 `worktree.add`；`session worktree-remove` 受管根内非主条目、锁定拒绝，面 `worktree.remove`）；无会话 cwd 切换、按设备分组与设置页；`whcode-tools` 仍只按工作区根执行 | 部分 | FR-836／T466／Check 538 | worktree 规范变化 |
| O 远程协作 | 远程项目五态导航 | `docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md` | `whcode-app::remote` 已有五态状态机（connected／disconnected／reconnecting／failed／unknown）、断连保留游标与可见位置、自动恢复计数与耗尽摘要、手动重试清零；项目／设备注册表已落（ADR-127：身份键＝通道＋主机指纹＋路径、展示名不参与判等、有界去重、顺序稳定、五态不落库），注册表存用户级 `remote-projects.json`（缺失＝空、损坏显式、原子写），CUI `remote projects` 只读列举；SSH 仍只作开发通道（ADR-013），五态图标、项目行与设置页未接 | 部分 | FR-837／T467／Check 539 | 远程项目导航规范变化 |
| K 供应商 | Google 原生协议与新增模型 | `docs/builtin-provider-maintenance/gemini-4.md`、`docs/builtin-provider-maintenance/glm-5-4.md`、`docs/builtin-provider-maintenance/minimax-m4.md`、`docs/builtin-provider-maintenance/tokenhub-aggregator.md` | 五协议 WireProtocol 有 OpenAI 兼容；Gemini 思考签名已往返（`LlmToolCall.thought_signature` 随 `tool_calls_json` 落库，请求侧 `functionCall.thoughtSignature` 原样回传，旧数据缺字段为 `None`）；无 `google-interactions`／`google-generative-ai` 两个 `api.type` 入口与别名，无内置目录（Gemini 4／GLM-5.4／MiniMax M4／TokenHub）与 revision／上下文参数；供应商目录只来自用户级剖面，四份差异登记文档已落（`docs/builtin-provider-maintenance/`），TokenHub／加油包默认关闭且凭据只经环境变量 | 部分 | FR-838／T468／Check 540 | 供应商目录或协议变化 |
| K 供应商 | API Key 输入与 Think 滑杆 | `docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md` | 思考档位规则已落：剖面按模型声明 `thought_levels`（顺序即选择顺序、有界、去重）与默认档位（须为成员），目录视图与 `GET /api/llm/models` 透传，`resolve_thought_level` 对失效值留空不补；选项地图 DSL 已落（受限 CEL 子集把档位值求值为 JSON 对象补丁，剖面加载期按每个声明档位校验，Qwen `enable_thinking` 与 Kimi `thinking.type` 形状有测试；OpenAI 兼容请求体按模型默认档位应用补丁，失效默认不补）；显式档位选择已贯通 `LlmRequest`／`TurnRequest`／CUI `--thinking-level`／Web 字段；GUI 对话面已有模型级选择与按声明档位的按钮组（自动＋各档，换模型未声明档位失效留空，提交透传）；Web 对话面已有档位下拉（声明顺序、自动为空值、默认档位预选，提交写 `thinking_level`）；无 `min-h-9` API Key 输入面（明文切换按 FR-839 收窄为脱敏形态） | 部分 | FR-839／T469／Check 541 | 供应商设置或思考档位规范变化 |
| F 子代理 | 内置模型覆盖三态 | `docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md` | `whcode-app::subagents` 有状态机与 join；`subagent_model` 已有三态互斥设置与裁决（默认／跟随主模型／指定，Coding Plan 下 GLM-5.4／5.3 切 GLM-5.3-Flash 并补最高档，Flash 缺失回退继承，显式覆盖缺模型／档位结构化报错）；运行态已有 `parked`（running 加布尔字段，不改变在途计数）与 `lost`（父运行时登记表缺失即终态并释放槽位）；设置持久化已落（用户级配置目录，工作区之外；`PersistedBuiltinModels` 往返与校验、原子写入、损坏显式、CUI `subagent models [--reset]`、GUI 设置面板三态只读＋恢复默认＋每行三按钮即时切换与指定模型表单）；事件镜像与会话目录未接 | 部分 | FR-840／T470／Check 542 | 子代理模型覆盖或会话目录变化 |
| H 技能 | 实时目录分级诊断 | `docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md` | GUI `/skills` 只读列出前 8 项；无文件监听；扫描失败分级已落（`scan_skills`：根级失败一条且结果为空、条目级失败只跳过该条目、ENOENT／ENOTDIR 不记诊断、诊断去重保序且 ≤32 条）；无 node-repl 面，裸引用提醒缺 | 部分 | FR-841／T471／Check 543 | 技能目录或 node-repl 规范变化 |
| M 前端 | 浏览器扩展 backend 与本地 HTML 预览 | `docs/browser-use/local-html-preview.md` | 无设备浏览器 backend（登记不排期：需设备浏览器 ADR；ADR-112 默认不含设备控制）；本机 HTML 预览按文本源码返回（路径规范化＋工作区前缀校验、白名单、≤256 KiB、NUL／非 UTF-8 拒绝），不渲染、不内嵌浏览器壳 | 缺 | FR-843／T473／Check 545（登记不排期：仅设备浏览器 backend） | 设备浏览器 ADR 批准或 ADR-026 修订 |
| N 安全 | 反馈模型上报与脱敏计数白名单 | `docs/feedback-simplified-flow.md`、`docs/desktop/log-export-retention.md` | `whcode-app::feedback` 诊断包逐行脱敏、上限与显式导出（T475／Check 547）：`FeedbackModel`＋清单 `model.status`（reported／unreported＋原因）；`is_token_count_key_name` 计数白名单（`cache_read_input_tokens` 等保留，`refresh_tokens`／未登记 `*_tokens` 仍脱敏）；生产反馈入口无调用方、CodeQL 重新分析未取 | 部分 | FR-845／T475／Check 547 | 反馈字段或脱敏白名单变化 |
| O 远程协作 | 移动远控一键更新与事件推送 | `docs/web-remote-control/mobile-remote-host-update.md`、`docs/web-remote-control/mobile-event-push.md` | 无移动远控（登记不排期）；无远端主机更新命令与事件推送通道 | 有意差异 | FR-847／T477／Check 549（登记不排期）；差异：需配对、最小权限与推送凭据，移动远控登记不排期；代价：无手机一键更新与离线通知；承担者：移动远控需求方；复审触发：远程安全 ADR 批准 | 远程安全 ADR |
| M 前端 | i18n 语言集 | `docs/i18n/ui-locales.md` | `whcode-domain::i18n::BUILTIN_LOCALES` 十六套（zh-CN／zh-TW／en／ja／ko／ru／fr／es／de／ar／hi／ur／bn／pt-BR／id-ID／tr-TR），含阿拉伯语与 RTL，覆盖 ZCode 4.2 的十套并为超集；`normalize_locale` 已落 `pt-BR` 命中、`pt-PT` 等归 en、`id*` 归 id-ID、`tr*` 归 tr-TR | 已对齐 | FR-848／T478／Check 550 | 语言集或 RTL 规范变化 |
| M 前端 | 桌面文件关联、数据目录迁移与更新签名 | `docs/desktop/open-file-with-zcode.md`、`docs/desktop/configurable-data-directory.md`、`docs/desktop/log-export-retention.md` | `whcode-platform::file_association` 已有纯模型（24 个登记类型及类别、启动参数分类、附件上限 10 与超出计数、最近聚焦主窗口选择）；安装包无系统注册；数据目录固定为装配根路径，迁移仅有纯计划（路径互斥、版本校验、备份与回滚步骤，3 项测试），无迁移向导与真实回滚证据；更新无签名校验链 | 部分 | FR-846／T476／Check 548 | 安装或数据目录规范变化 |
| M 前端 | 自动化主视图顶栏与安全区 | `docs/automations-main-window-drag-region.md` | `whcode-app::automation` 有调度状态机；GUI 已有自动化与插件市场两个主视图骨架、共用 48px 主视图顶栏（面包屑左／按钮区右，按钮区不参与拖动）、帮助提示与按侧栏状态的左侧安全区（收起 120／展开 0），平台窗控风格由 `whcode-platform` 注入；侧栏可由顶栏收起且安全区随状态生效；主窗口保留系统装饰故未启用自绘窗控，插件市场数据源未取得 | 部分 | FR-849／T479／Check 551 | 自动化主视图规范变化 |

## 2. UI 七组表面

| 组 | 代表面 | 状态 | 目标 FR |
|---|---|---|---|
| 工作区外壳 | 三栏、侧栏、右栏、标题栏 | 部分 | FR-814／FR-835 |
| 对话区 | turn 渲染、虚拟滚动、工具卡、审批、错误横幅 | 部分 | FR-811／FR-812／FR-831／FR-832 |
| Composer | 模型／思考／模式、附件、mention、slash、队列 | 部分 | FR-811／FR-823／FR-833／FR-839 |
| 任务侧栏 | 分组、置顶、未读、时间线、草稿 | 部分 | FR-813／FR-834 |
| 设置 | 外观、个性化、供应商、用量、快捷键、插件／Hook | 部分 | FR-816／FR-839／FR-846 |
| 预览 | 文件、代码、diff、markdown、Office／PDF／PPTX、图片 | 部分 | FR-817／FR-833 |
| 引导／分享／移动 | 登录、分享、反馈、更新、移动远控 | 部分 | FR-822／FR-825／FR-844／FR-847 |

## 3. 统计

- 域级数据行共 123 行（2026-12-16 复核）：已对齐 28、部分 71、缺 16、
  有意差异 8。契约测试只校验枚举与必填项，不校验数量声明，故数量以复核命令为准：
  `awk -F'|' '/^\| [A-P] /{n++} END{print n}' docs/matrices/zcode4-ui-parity.md`。
- `缺` 行均指向 FR-810—FR-849；基线 4.2.0 重判后新增缺口全部指向 FR-830—849。`有意差异` 行均写明
  差异、代价、承担者与复审触发。
- 本矩阵不替代 `docs/matrices/feature-parity.md`：后者登记四端能力，本表登记 ZCode 对齐面。

## 4. 补遗记录（合并覆盖）

2026-12-08 逐面核对 `research/zcode4-comparison/ui-parity.md` 七组与 `inventory.md` 16 域。下列面未单独立行，由既有宽行明确覆盖；行名与理由如下，判定仍以 §1 为准。

| 面 | 覆盖行 | 理由与锚点 |
|---|---|---|
| 上下文组成分解 | A Prompt Snapshot 与上下文组成 | 行名即含该面；`whcode-app::context::load_context`／`fold_messages_for_budget` 与 FR-806 分解同源。 |
| 缓存命中率 | E 上下文窗口徽标与缓存命中 | 行名即含缓存命中；`whcode-llm::metering::Usage` 无缓存命中字段，缺口已在该行登记为缺。 |
| Goal 只读查询 | G Goal 设置／替换／恢复 | 行内写明只读视图已落；`whcode-app::goal` 与应用门面覆盖。 |
| Bot Channel | O 手机远控与 Bot | 行名即含 Bot；与手机远控同为需远程安全 ADR 的有意差异。 |
| Office／PDF／PPTX 预览 | M 文件与代码预览 | 行内写明委托系统默认应用打开，无内嵌查看器。 |
| 图片预览与大图 | M 文件与代码预览 | 行内写明图片委托系统默认应用打开；`PreviewKind::Image` 与 `open_workspace_file` 为锚点。 |
| 任务草稿 | L sessions-index 活性摘要／M 任务侧栏分组／置顶／未读 | 两行均写明草稿（schema v21）已接线；`session_drafts` 与 `save_draft`／`restore_draft` 为锚点。 |
| 任务文件变更摘要 | L sessions-index 活性摘要 | 行内写明文件变更摘要已接线；`whcode-store::preimage::file_changes` 有界聚合。 |
| 通知路由 | L sessions-index 活性摘要 | 行内写明通知路由已接线；GUI 通知队列有界并抑制焦点会话。 |
| 侧栏导航与会话分组 | M 任务侧栏分组／置顶／未读 | 会话置顶／未读／归档分组与 Web 分区同源；GUI 侧栏另按会话／项目／设置分节。 |
| 右栏 side pane 与标签 | M 三栏工作区／多会话分屏 | 两行均写明 side pane 四标签与开关。 |
| 共享滚动视口与 sticky composer | M Web 会话区布局／GUI／TUI 会话区布局 | FR-811 的视口、sticky dock 与断点由两行分别承载。 |
| 待办／计划面板 | G 计划审批边界／Goal 验证分界与 todo 摘要 | 计划确认与 todo 摘要已有行；边界卡与 todo 分组缺口在行内写明。 |
| 子代理卡片 | F 子代理 UI 徽标 | 行内写明运行视图有、颜色／模型／工具徽标未取。 |
| 会话分享落地页 | O 会话分享 | 行内写明可选落地页未排期。 |
| 模型／思考／协作模式 | K Composer 思考深度与模式／C 权限模式 | 模型参数行与权限模式行分别覆盖；Web 徽标、GUI 徽标缺口已登记。 |
| 计划／权限切换 | C 权限模式（ask／plan／yolo）／G 计划模式软引导 | 计划开关与模式语义由两行承载；yolo 已落（C 行），前端开关缺口在 C 行写明。 |
| 队列与停止／入队双钮 | A 中途投喂（steer） | 行内写明 FR-808 单条 steer、无 UI 队列。 |
| 外观／个性化 | M 六套主题与字号／设置页全量 | 主题、字号与外观设置已由两行覆盖；个性化无独立面。 |
| 用量统计 | E 用量与配额面板 | 行内写明 `usage_anchor` 用量区与配额缺口。 |
| 插件／Hook／MCP 设置 | J Hook 生命周期／Hook 信任审批／插件市场／MCP 行／M 设置页全量 | 设置页只读面与各域行分别覆盖；插件能力设置另立新行。 |
| 证书与字体 | M 设置页全量／N 鉴权与 Origin 校验 | 证书读写（Web，ADR-040）与字体状态在设置行；凭据不落库在 N 行。 |
| 设置快捷键 | M 平台快捷键（新行） | 该面已单独立行，设置页清单为其锚点之一。 |
