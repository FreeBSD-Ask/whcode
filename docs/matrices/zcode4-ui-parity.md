# ZCode 4.0 功能与 UI 对等矩阵（受校验产物）

- **基线**：ZCode `v4.0.0`，commit `a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23）
- **依据**：ADR-105；`docs/guides/zcode4-alignment.md`；`research/zcode4-comparison/`
- **状态枚举**：`已对齐`／`部分`／`缺`／`有意差异`。`缺` 必须有目标 FR；`有意差异` 必须写
  差异、代价与复审触发；“登记不排期”写在差异列，仍属 `缺`。
- **校验**：`cargo test -p whcode-tests --test zcode4_parity`；行序、状态枚举、缺口 FR 与
  有意差异理由缺失即失败。
- **更新规则**：每批对齐只改与本批相关的行；新增面先登记再实施；上游基线变化先复审。
- **最后更新**：2026-12-08（全量复核：修正统计行数与 UI 七组表“任务侧栏”状态；不影响 §1 各面判定）。

## 1. 域级矩阵

| 域 | 面 | ZCode 4.0 证据 | WHCode 锚点 | 状态 | 目标 FR／任务／Check | 复审触发 |
|---|---|---|---|---|---|---|
| A 核心循环 | turn 循环与多轮工具编排 | `docs/architecture/message-flow.md` | ADR-044／T204—T212 | 已对齐 | 既有 FR-718—724 | 上游 turn 协议变化 |
| A 核心循环 | turn 头与投影行 | `docs/v4-refactor/02-projection.md` | `whcode-app::projection`（行身份／delta／epoch／seq／resync 裁决／订阅端 reducer）；`/api/chat/projection` 与 `resync`；Web 前端 `projection.js` 消费 snapshot／resume／delta 并渲染投影行；Chrome 无头视觉冒烟＋CI（platform-verification 47004209406、CodeQL 47004209404）通过 | 已对齐 | FR-810／T439／Check 511 | 协议 schema 变化 |
| A 核心循环 | 中途投喂（steer） | `docs/ui/chat-message-queue.md` | FR-808 单条 steer；无 UI 队列 | 部分 | FR-811／T440 | 队列语义变化 |
| A 核心循环 | Goal 命令与继续 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | `/goal`／`/target`／`replace`／`resume` 经应用门面；GUI 输入拦截＋运行中有界 FIFO（8）保序；Web `GET/POST /api/goal`；CUI `session goal`（含 `--verify-command`／`--verify`）；TUI 未接命令面（经 GUI 目标输入） | 部分 | FR-818／T447／Check 519 | Goal 协议变化 |
| A 核心循环 | 压缩摘要 | `docs/chat/chat-summary-panel.md` | FR-755 | 已对齐 | 既有 FR-755 | 摘要策略变化 |
| A 核心循环 | Prompt Snapshot 与上下文组成 | `apps/zcode-cli/docs/design/v2/loop/prompt-snapshot.md` | FR-806 部分 | 缺 | FR-810／T439 | 上下文协议变化 |
| B 工具系统 | 内建工具全家桶 | `docs/tools/*.md` | ADR-048／T213—T219 | 已对齐 | 既有 FR-725—729 | 工具目录变化 |
| B 工具系统 | 工具调用卡 | `docs/ui/tool-display-rendering.md` | FR-743／T256—T257 | 已对齐 | 既有 FR-743 | 卡片状态机变化 |
| B 工具系统 | 后台 Bash 与输出详情 | `docs/background-bash-output-details.md` | 无 | 缺 | FR-814／T443／Check 515 | 后台任务语义变化 |
| B 工具系统 | 内联 diff 与 patch | `docs/ui/tool-inline-diff.md` | `view.diff` 默认折叠长上下文（变更行与前后 3 行保留、可展开）并对行文本二次脱敏（Bearer／`sk-`／`token=` 等）；工具卡输出中的 unified diff 同样识别、折叠／展开并复用同一脱敏口径（120 行上限） | 部分 | FR-817／T446／Check 518 | diff 形态变化 |
| M 前端 | 文件与代码预览 | `docs/ui/file-display.md` | GUI／Web 同一 `whcode_app::preview` 口径（文本扩展名白名单、根内校验、256 KiB 上限、NUL／非 UTF-8 拒绝）；Office／PDF／PPTX 与图片委托系统默认应用打开（无内嵌查看器）；Web `GET /api/preview` 已接线 | 部分 | FR-817／T446／Check 518 | 预览协议变化 |
| B 工具系统 | 输出预算与截断 | `docs/mcp-tool-output-budget.md` | 64 KiB 截断 | 已对齐 | 既有 FR-757 | 预算修订 |
| C 权限审批 | 四态审批 broker | `packages/interaction/user-approval/src/index.ts` | FR-754／ADR-064 | 已对齐 | 既有 FR-754 | 审批语义变化 |
| C 权限审批 | 工具级权限规则 | `docs/permission-project-approval.md` | FR-803 | 已对齐 | 既有 FR-803 | 规则存储变化 |
| C 权限审批 | 权限模式（ask／plan／yolo） | `docs/ui/yolo-mode-confirmation.md` | 计划模式有；yolo 缺 | 缺 | FR-813／T442／Check 514 | 模式语义变化 |
| C 权限审批 | 工作区信任 | `docs/mcp-*`、`docs/plugin-*` | MCP 信任 ADR-104；skills／hooks 未覆盖 | 部分 | FR-820／T449 | 新执行面出现 |
| C 权限审批 | 图片输入与浏览器／CUA 设备面 | `docs/browser-use/*`、`docs/cua/*` | 图片闭集（png／jpeg／webp 魔数）、5 MiB 单件／20 MiB 总量／8 张、工作区词法路径、6 个稳定错误码；设备三能力默认拒绝／显式授权／立即撤销；默认安装不含设备控制（ADR-112）；上传与执行后端未接线 | 部分 | FR-824／T453／Check 525 | 设备执行或上传接线 |
| D 分叉回滚 | 会话分叉 | `docs/v4-refactor/06-ui.md` | FR-769 | 已对齐 | 既有 FR-769 | 分叉边界变化 |
| D 分叉回滚 | 对话剪枝／回退 | `docs/file-summary-safe-rewind.md` | FR-775 | 已对齐 | 既有 FR-775 | 回退语义变化 |
| D 分叉回滚 | 文件前像回滚 | `docs/chat/changes-tool-call-grouping.md` | FR-776 | 已对齐 | 既有 FR-776 | 前像策略变化 |
| D 分叉回滚 | Goal 分叉状态 | `docs/chat/goal-session-fork-state.md` | 无 | 缺 | FR-818／T447 | Goal 协议变化 |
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
| H 技能 | 技能目录、slash 与 `$` mention | `docs/ui/conversation-skill-catalog-lifecycle.md` | 浏览有；GUI `/skills` 只读列出（前 8 项、空目录说明）；`$` mention 候选行按前缀过滤（≤8）并插入 `$name `，不扫描正文／不发模型 | 部分 | FR-820／T449／Check 521 | 目录协议变化 |
| H 技能 | 技能锁与分发 | `skills-lock.json` | 无 | 缺 | FR-820／T449（登记不排期，供应链风险） | 供应链策略变化 |
| I MCP | stdio 与 HTTP 传输 | `docs/mcp-platform-boundary.md` | ADR-054／055 | 已对齐 | 既有 FR-736—738 | 传输协议变化 |
| I MCP | 多服务器握手并行 | `docs/v4-refactor/05-transport-and-backpressure.md`[待验证握手并行证据] | `run_bounded`＋MCP 接入共用进程级 `io_gate()`（4）；结果按配置索引；批次不可取消（启动步骤） | 部分 | FR-826／T455／Check 527 | 并发上限或测量变化 |
| I MCP | resources 与 instructions | `docs/mcp-apps-resource-mime-spec.md` | FR-785 | 已对齐 | 既有 FR-785 | MCP 规范变化 |
| I MCP | OAuth | `docs/mcp-oauth-client-auth.md` | 无 | 缺 | FR-820／T449（安全审批） | OAuth 规范变化 |
| I MCP | 双时代版本协商 | `docs/mcp-dual-era-version-negotiation.md` | 未核对 | 部分 | FR-820／T449 | 协议版本变化 |
| I MCP | 工具目录异步缓存 | `docs/mcp-async-tool-catalog-cache.md` | 无 | 缺 | FR-820／T449 | 目录协议变化 |
| J Hook 与插件 | Hook 生命周期与 matcher | `docs/hooks-runtime-contract.md` | `whcode-app::hooks` 四事件闭集与 matcher（`None` 全匹配；竖线分隔的精确名或 `*`，≤8 模式，shell 元字符拒绝）；工作区 `.whcode/hooks.json` 加载（≤64 KiB、未知字段忽略、非法整体拒绝、加载即未信任，与 ZCode `.zcode/config.json` 有意不同）；执行后端未接线 | 部分 | FR-820／T449 | Hook 协议变化 |
| J Hook 与插件 | Hook 信任审批 | `docs/hook-trust-handled-label-diagnosis.md` | 默认拒绝、显式信任、立即撤销；就绪与待审批分列；`run_ready` 只把已信任 Hook 交给注入执行器（未信任永不调用、失败隔离）；信任持久化绑定定义指纹（`hook_trust`，schema v25，行数 ≤64，写清单并审计，配置改动即回到未信任）（ADR-114 §2.8）；CUI `hook list/trust/revoke` 接入（四端仅 CUI）；真实子进程执行器与 GUI 面板未接 | 部分 | FR-820／T449／Check 521 | 信任模型变化 |
| J Hook 与插件 | 插件市场与运行期加载 | `docs/plugin-marketplace-ui-ux.md` | 无 | 有意差异 | 差异：静态分层与零 unsafe 不允许运行期加载；代价：无市场；承担者：插件需求方；复审触发：插件沙箱 ADR 批准 | 插件沙箱 ADR |
| J Hook 与插件 | 外部 agent 配置只读导入 | `docs/external-agent-skills-import.md` | `skills::scan_external` 只读扫描工作区级六来源（claude／codex／opencode／trae／qwen／roo），坏文件警告跳过、总数 ≤64、不复制不建链；`import_external_skill` 复制模式导入（不覆盖、≤256 文件／32 MiB、跳过符号链接）；软链、用户级来源与导入 UI 未接 | 部分 | FR-820／T449／Check 521 | 外部格式变化 |
| K 供应商 | 多协议与流式 | `packages/provider/*` | 五协议 WireProtocol | 已对齐 | 既有 FR-201—208 | 协议变化 |
| K 供应商 | 重试与空闲超时 | `docs/model-request-output-tokens.md` | ADR-050 | 已对齐 | 既有 FR-754 批次 | 重试策略变化 |
| K 供应商 | 模型目录与徽标 | `docs/model-provider-catalog-metadata.md` | FR-773／ADR-031 修订；能力闭集随 `ModelOption` 进 `llm.models` 摘要与 Web `/api/llm/models`，Web `chat.js` 下拉／badge 与 GUI `format_catalogue_model` 均消费（未声明即空，不猜测） | 已对齐 | 既有 FR-773 | 目录协议变化 |
| K 供应商 | 模型解析链 | `docs/chat/model-resolution-chain-audit.md` | 三路径（发送／切换／恢复）收敛 `ProviderRegistry::find`／`profiles()`；目录缺失回退自由输入；审计落 `docs/analysis/supplier-resolution-2026-12-02.md` | 部分 | FR-823／T452／Check 524 | 发送／切换／恢复路径变化 |
| K 供应商 | Coding Plan 与配额 | `docs/coding-plan/*` | 按剖面承载（无剖面即关闭、凭据来自环境变量不落库、删剖面即撤销）；开关 UI 面缺 | 缺 | FR-823／T452（可选、默认关闭，不排期） | 云能力批准 |
| K 供应商 | Composer 思考深度与模式 | `docs/composer-model-thinking.md` | 协议有；Web 徽标消费，GUI 思考深度／模式徽标缺 | 部分 | FR-823／T452 | 模型参数变化 |
| L 持久化 | 事件溯源与幂等 | `docs/conversation-transcript-storage.md` | ADR-001／036 | 已对齐 | 既有 FR-201—208 | 存储协议变化 |
| L 持久化 | V4 投影与恢复 | `docs/v4-refactor/04-sync-and-recovery.md` | 投影 epoch／seq／delta／resync＋WS 实时 delta＋写请求 commandId 幂等已接；Web 前端 `projection.js` 消费投影行；Chrome 无头视觉冒烟＋CI（47004209406／47004209404）通过 | 已对齐 | FR-810／T439 | 同步协议变化 |
| L 持久化 | schema 迁移与备份 | `docs/desktop/database-migration-startup-gate-plan.md` | FR-767 | 已对齐 | 既有 FR-767 | 迁移策略变化 |
| L 持久化 | sessions-index 活性摘要 | `docs/v4-refactor/14-sessions-index.md` | GUI 会话视图与侧栏原生 `●` 标记运行中；置顶（v19）与未读（v20）持久、可撤销；草稿（v21）与文件变更摘要／通知路由已接线 | 已对齐 | FR-813／T442／Check 514 | 索引协议变化 |
| L 持久化 | tasks 组织态 | `docs/v4-refactor/06-ui.md` | tasks 表有；组织态缺 | 缺 | FR-813／T442 | 组织态语义变化 |
| M 前端 | 三栏工作区 | `docs/ui/workspace-layout.md` | GUI 侧栏＋主区＋可开关右栏（side pane：Files／Tasks／Diff／Terminal）；右栏切换与内容有界 | 部分 | FR-814／T443／Check 515 | 布局规范变化 |
| M 前端 | 多会话分屏 | `docs/v4-refactor/06-ui.md` | GUI 1—4 窗格、焦点路由、布局持久化（v22）、关闭不停止会话；窗格标题原生 `pick_list` 可在窗格内切换会话（不移动焦点）；side pane 含 Files（懒加载文件树）／Tasks／Diff／Terminal 四标签（终端为管道式，ADR-115） | 部分 | FR-814／T443 | 分屏语义变化 |
| M 前端 | 命令面板 Cmd+K | `docs/ui/command-center-cmd-k.md` | GUI 原生命令面板：21 命令、名称／别名／来源过滤、来源 tabs、快捷键注册与冲突检测、`ui.shortcuts` 覆盖；无 Tasks／Files 范围搜索 | 部分 | FR-815／T444／Check 516 | 命令注册表变化 |
| M 前端 | 任务侧栏分组／置顶／未读 | `docs/ui/sidebar-task-view-switcher.md` | GUI Tasks 分组；会话置顶（v19）、未读（v20）、会话草稿（v21）、通知路由、侧栏分页、会话×任务字段级 join 与草稿 pane 首发晋升；Web 会话列表同源渲染置顶／未读／任务进度、仅未读筛选、置顶分区与分页（T442）；GUI 与 Web 均有置顶独立分区 | 部分 | FR-813／T442 | 侧栏语义变化 |
| M 前端 | 终端标签 | `docs/ui/terminal-sessions.md` | side pane Terminal 标签：管道式 shell（标准进程管道，无 PTY；单会话、行输入、500 行／64 KiB 有界输出，stderr 各一读线程；交互式 TUI 与 ANSI 屏幕明确不支持，ADR-115）；SSH 终端仍是远程面 | 部分 | FR-814／T443／Check 515 | 终端模型变化 |
| M 前端 | 工作区文件树 | `docs/ui/workspace-file-tree.md` | side pane Files 标签：按需目录懒加载、200 条／目录上限、只读预览；Git 状态／搜索／拖拽未实现 | 部分 | FR-814／T443 | 文件树协议变化 |
| M 前端 | 工作区文件索引并行 | ADR-106／T455 | 顶层目录分片＋`run_bounded` 共用 `io_gate()`（4）；合并无重复、按索引与短路径优先排序；同夹具 48 目录×100 文件 3 轮累加 `serial=37ms bounded=16ms`（本地单次，分位数未取得） | 部分 | FR-826／T455／Check 527 | 索引策略变化 |
| M 前端 | 设置页全量 | `docs/ui/settings-*.md` | 外观（六主题＋恢复默认）、供应商目录入口、字体状态、用量、快捷键、证书、MCP／技能／子代理读面与 Hook 只读信任面；偏好落工作区 `ui.json`（可撤销、可持久化）；字号 80—160 可设可存并经文本汇聚点全局缩放；配额面板（无供应商数据源）与上下文窗口徽标（无输入窗口上限）缺，插件市场不排期 | 部分 | FR-816／T445／Check 517 | 设置项变化 |
| M 前端 | 六套主题与字号 | `docs/ui/zai-themes.md` | FR-739／740 已对齐（六主题 token 精确色值）；字号设置 80—160 可持久化、重启恢复，且经 `rich_line`／`colored_line`／`md_elements` 汇聚点全局缩放 | 已对齐 | FR-816／T445 | 主题 token 变化 |
| M 前端 | Web 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | T440／Check 512 已完成 | 部分 | FR-811／T440（GUI／TUI 归 FR-812） | 布局规范变化 |
| M 前端 | GUI／TUI 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | GUI 以 stack 覆盖 dock；TUI 转写区＋composer 行；按键注入未取 | 部分 | FR-812／T441／Check 513 | 布局规范变化 |
| M 前端 | 内嵌浏览器预览 | `docs/ui/web-embedded-browser-capability.md` | 无 | 有意差异 | 差异：ADR-026 禁 WebView；代替方案：文本直显、二进制委托系统默认应用打开；代价：无内嵌 PDF／Office 查看器；承担者：桌面用户；复审触发：ADR-026 修订 | ADR-026 复审 |
| M 前端 | 双端设置语义 | `docs/ui/settings-*.md` | GUI 为桌面本地设置（外观／字体／供应商／快捷键／用量）；Web 为证书库设置（ADR-040）；仅证书读写同源 | 有意差异 | 差异：Web 无桌面外观与字体，GUI 不写证书库；代价：两端设置项不完全重合；承担者：双端用户；复审触发：设置面合并 ADR 批准 | 设置面合并 ADR |
| M 前端 | 登录与引导 | `docs/ui/login-page.md` | 无强制登录 | 有意差异 | 差异：NFR-218 不强制账户；代价：无云端同步；承担者：用户；复审触发：云能力批准 | 云能力批准 |
| N 安全 | 鉴权与 Origin 校验 | `docs/architecture/*` | ADR-023／040 | 已对齐 | 既有 FR-606 | 安全模型变化 |
| N 安全 | 凭据静态加密 | `docs/desktop/*` | 不落库 | 有意差异 | 差异：ADR-040 结论为不落库；代价：无本地密文库；承担者：用户；复审触发：凭据存储 ADR 修订 | 凭据策略修订 |
| N 安全 | 日志与追踪脱敏 | `docs/monitoring/*` | 四级脱敏 | 已对齐 | 既有 FR-203 | 脱敏规则变化 |
| N 安全 | 反馈包脱敏 | `docs/ui/feedback-*.md` | `whcode-app::feedback` 诊断包（只含清单与事实行、逐行脱敏、200 行／200 字符／64 KiB 上限、预览与显式不覆盖导出）；更新默认关闭＋显式同意（ADR-113）；上传／崩溃捕获／更新后端未接线 | 部分 | FR-825／T454／Check 526 | 反馈格式变化 |
| O 远程协作 | SSH 远程开发 | `docs/ui/ssh-config-alias.md` | ADR-013 | 已对齐 | 既有 FR-611 | 平台范围变化 |
| O 远程协作 | Docker／WSL 后端 | `docs/remote/*` | 无 | 有意差异 | 差异：平台范围不含 Docker／WSL；代价：无该通道；承担者：用户；复审触发：平台范围 ADR 修订 | 平台范围修订 |
| O 远程协作 | 会话分享 | `docs/conversation-share-v1.md` | 本地脱敏导出包（自校验 sha256、事件／字节上限、不覆盖、嵌套凭据脱敏）；可选落地页未排期 | 已对齐 | FR-822／T451／Check 523 | 分享格式变化 |
| O 远程协作 | 手机远控与 Bot | `docs/mobile-remote-control-android.md` | 无 | 有意差异 | 差异：需配对与最小权限 ADR；代价：无移动远控；承担者：用户；复审触发：远程安全 ADR 批准 | 远程安全 ADR |
| O 远程协作 | 自动化与定时任务 | `docs/automation-*.md` | `whcode_app::automation` 调度状态机（幂等槽、唤醒预算 4、空闲门控、重试上限、启停撤销）＋迁移 v23 持久化（启用位／`last_slot`／`attempts`、整体替换、随导出）＋`run_due` 驱动函数（同槽跨重载不重复、失败停用落库）＋v24 `prompt` 列与提示 turn 动作语义（ADR-117，空串＝尚无动作、回调送达执行侧）；周期调用方、提示投递与建会话去重未接 | 部分 | FR-821／T450／Check 522 | 调度协议或动作语义变化 |
| P 工程过程 | 文件级架构约束 | `architecture-policy.yaml` | 分层／布局／clippy | 已对齐 | 既有 NFR-214／215 | 门禁变化 |
| P 工程过程 | 净室复刻方法 | craft-anything `AGENTS.md` 规则 23—25 | ADR-105／指南已立 | 部分 | FR-809／T438 | 方法修订 |
| P 工程过程 | 工具链 Rust-only | craft-anything `AGENTS.md` 规则 11 | `whcode-xtask` 已迁 eol／docs-style／counts／coverage／i18n-po／check-actions（离线）／adr-limits／knowing-first／standards-baseline／traceability／workflows／code-scanning／inventory；`docs-gates` 除 coherence 外全走 Rust；`toolchain-no-python` 防复活门禁（4 个工作流登记缺口）已落；其余 22 脚本仍 Python | 部分 | FR-828／T457／Check 529 | 迁移完成 |
| P 工程过程 | 构建体积、缓存与清理 | Cargo Book《Profiles》《Build cache》 | profile 设置＋`cache report/prune`＋清理证据已立；CI 缓存键待回填 | 部分 | FR-829／T458／Check 530 | 体积或缓存策略变化 |

## 2. UI 七组表面

| 组 | 代表面 | 状态 | 目标 FR |
|---|---|---|---|
| 工作区外壳 | 三栏、侧栏、右栏、标题栏 | 部分 | FR-814 |
| 对话区 | turn 渲染、虚拟滚动、工具卡、审批、错误横幅 | 部分 | FR-811／FR-812 |
| Composer | 模型／思考／模式、附件、mention、slash、队列 | 部分 | FR-811／FR-823 |
| 任务侧栏 | 分组、置顶、未读、时间线、草稿 | 部分 | FR-813 |
| 设置 | 外观、个性化、供应商、用量、快捷键、插件／Hook | 部分 | FR-816 |
| 预览 | 文件、代码、diff、markdown、Office／PDF／PPTX、图片 | 部分 | FR-817 |
| 引导／分享／移动 | 登录、分享、反馈、更新、移动远控 | 部分 | FR-822／FR-825 |

## 3. 统计

- 域级数据行共 82 行（2026-12-08 复核实测；此前“77 行”为陈旧声明）：已对齐 29、部分 36、
  缺 10、有意差异 7。契约测试只校验枚举与必填项，不校验数量声明，故数量以复核命令为准：
  `awk -F'|' '/^\| [A-P] /{n++} END{print n}' docs/matrices/zcode4-ui-parity.md`。
- `缺` 行均指向 FR-810—FR-828；`有意差异` 行均写明差异、代价、承担者与复审触发。
- 本矩阵不替代 `docs/matrices/feature-parity.md`：后者登记四端能力，本表登记 ZCode 对齐面。
