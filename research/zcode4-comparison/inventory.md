# ZCode 4.2 功能清单与 WHCode 处置

- **ZCode 基线**：`local/zcode-src` `4.2.0`，commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`
  （2026-12-07；该 commit 无 tag，基线以 commit 固定）。
- **历史基线**：`v4.0.0`，commit `a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23）；
  4.0.0 结论作为历史保留。
- **WHCode 基线**：`specs/001-whcode-harness/spec.md`（FR-830）、`tasks.md`（T460）、
  `checklist.md`（Check 532），2026-12-08；任务书 v6 条目 TB-15—TB-20。
- **判定口径**：已对齐＝行为与 UI 都有 WHCode 锚点；部分＝有后端或单端，缺另一维；
  缺＝无可运行锚点；有意差异＝与 WHCode 铁律冲突且已批准；待验证＝克隆内证据不足。
- **处置**：保持／新增／重写／登记不排期。所有“新增／重写”须在任务书 v6 与主账本立项后实施。
- **刷新与复审**：2026-12-08 刷新；上游 4.3 出现即复审。

## 0. 4.0 的结构性变化

| 变化 | ZCode 证据 | 对 WHCode 的含义 |
|---|---|---|
| V4 会话投影成为唯一 UI 事实源 | `docs/v4-refactor/02-projection.md`、`10-protocol-spec.md`、`packages/ui/src/v4/conversationProjectionStore.ts` | WHCode 已有事件溯源；需补“事件→投影行”的只读适配层，UI 不自行推导 turn／endedness |
| 快照／增量／seq／epoch／恢复 | `docs/v4-refactor/04-sync-and-recovery.md` | WHCode 的 WS 广播与事件游标要补 snapshot 原子替换、gap 触发重同步 |
| commandId 幂等＋baseRevision | `docs/v4-refactor/03-commands.md` | 现有写命令确认与审计可复用，需补 UI 命令身份 |
| 多会话分屏与 workbench 恢复 | `docs/v4-refactor/06-ui.md` | WHCode 单会话视图；新增分屏、pane 布局持久化与焦点路由 |
| 会话区布局统一滚动视口 | `docs/v4-refactor/v4-chat-layout-parity.md` | Web 先试点；GUI／TUI 分批收敛 |
| Goal 命令与队列语义 | `docs/v4-refactor/v4-goal-command-parity-plan.md`、`docs/chat/goal-query-readonly.md` | WHCode 无 Goal；新增会话目标、继续、校验分界与只读查询 |
| Composer 能力表 | `docs/v4-refactor/m5-composer-parity.md` | 现有 composer 只有模型／计划开关；附件、mention、slash、队列、草稿、历史缺 |
| 任务侧栏权威分离 | `docs/v4-refactor/06-ui.md`、`docs/ui/sidebar-task-view-switcher.md` | WHCode 会话列表简单；需 pin／archive／group／unread 与 sessions／tasks 字段级 join |

## 1. 域 A：Agent 核心循环

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| turn 循环与多轮工具编排 | `docs/architecture/message-flow.md` | 已对齐：ADR-044／T204—T212 | 保持 |
| turn 头权威（origin／state／activeMs／fileChanges） | `packages/shared/src/zcode-protocol-v4/rows.ts` | 部分：有 turn 事件，无统一 header 投影 | 新增（FR-810） |
| turn 中途投喂（steer） | `docs/ui/chat-message-queue.md` | 部分：FR-808 有单条 steer，无 UI 队列 | 新增 UI（FR-811／813） |
| Goal 命令与继续 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | 缺 | 新增（FR-818） |
| 压缩摘要 | `docs/chat/chat-summary-panel.md` | 已对齐：FR-755 | 保持 |
| Prompt Snapshot | `apps/zcode-cli/docs/design/v2/loop/prompt-snapshot.md` | 缺 | 新增（FR-810） |
| 上下文组成分解 | `apps/zcode-cli/docs/design/v2/model/context-composition.md` | 部分：FR-806 有 breakdown | 重写扩展（FR-810） |
| 工具可达性与分级披露 | `apps/zcode-cli/docs/design/v2/tools/tool-reachability.md`[待验证路径] | 缺 | 新增（FR-810） |

## 2. 域 B：工具系统

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 内建工具全家桶 | `docs/tools/*.md`、`packages/ui/src/components/tool/*` | 已对齐：ADR-048／T213—T219 | 保持并复核 |
| 工具卡状态机 | `docs/ui/tool-display-rendering.md` | 已对齐：FR-743／T256—T257 | 保持 |
| 后台 Bash 与输出详情 | `docs/background-bash-output-details.md`、`docs/bash-background-parity.md` | 缺 | 新增（FR-814） |
| diff／patch 呈现 | `docs/ui/tool-inline-diff.md`、`docs/ui/diff-viewer.md` | 部分：`view.diff` 有，内联 diff 缺 | 新增（FR-817） |
| 工具输出预算 | `docs/mcp-tool-output-budget.md` | 已对齐：64 KiB 截断 | 保持 |
| deferred tool schema | `apps/zcode-cli/docs/design/v2/tools/*`[待验证] | 缺 | 新增（FR-810） |

## 3. 域 C：权限与审批

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 四态审批 broker | `packages/interaction/user-approval/src/index.ts` | 已对齐：FR-754／ADR-064 | 保持 |
| 工具级权限规则 | `docs/permission-project-approval.md` | 已对齐：FR-803 | 保持 |
| 权限模式（ask／plan／yolo） | `docs/ui/yolo-mode-confirmation.md`、`docs/plan-mode-approval-boundary.md` | 部分：计划模式有，yolo 缺 | 新增（FR-813） |
| 审批卡与记住规则 | `docs/ui/confirm-dialog.md` | 已对齐：FR-745／T256 | 保持 |
| 工作区信任 | `docs/mcp-*`、`docs/plugin-*` | 部分：MCP 信任 ADR-104；skills／hooks 未覆盖 | 扩展（FR-820） |

## 4. 域 D：会话分叉与回滚

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 会话分叉 | `docs/v4-refactor/06-ui.md`、`docs/chat/goal-session-fork-state.md` | 已对齐：FR-769 | 保持 |
| 对话剪枝／回退 | `docs/file-summary-safe-rewind.md` | 已对齐：FR-775 | 保持 |
| 文件前像回滚 | `docs/chat/changes-tool-call-grouping.md` | 已对齐：FR-776 | 保持 |
| Goal 分叉状态 | `docs/chat/goal-session-fork-state.md` | 缺 | 新增（FR-818） |

## 5. 域 E：上下文与用量

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 压缩摘要与折叠 | `docs/chat/chat-summary-panel.md` | 已对齐：FR-755 | 保持 |
| 上下文窗口徽标 | `docs/ui/model-provider-context-window-badge.md` | 缺 | 新增（FR-816） |
| 缓存命中率 | `docs/context-cache-hit-rate.md` | 缺 | 新增（FR-816） |
| 用量与配额面板 | `docs/coding-plan-context-usage.md` | 部分：FR-758 有锚点，无面板 | 新增（FR-816） |

## 6. 域 F：子代理与多智能体

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 子代理派生 | `docs/agent-background-subagent-join.md` | 已对齐：ADR-052 | 保持 |
| 后台子代理与 join | 同上 | 缺 | 新增（FR-819） |
| 子代理 UI（颜色／模型徽标／工具徽标） | `docs/ui/subagents-*.md` | 部分：运行视图 FR-749 | 扩展（FR-819） |
| 并发上限与编排 | `docs/dynamic-workflow/concurrency.md` | 缺 | 新增（FR-819／FR-826） |

## 7. 域 G：计划模式与 Goal

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 计划模式软引导 | `docs/plan-mode-independent-state.md` | 已对齐：FR-774 | 保持 |
| 计划审批边界 | `docs/plan-mode-approval-boundary.md` | 部分：有确认，无审批边界卡 | 新增（FR-818） |
| Goal 设置／替换／恢复 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | 缺 | 新增（FR-818） |
| Goal 验证分界与 todo 摘要 | `docs/chat/goal-verification-divider.md`、`docs/chat/goal-todo-summary-restore.md` | 缺 | 新增（FR-818） |
| Goal 只读查询 | `docs/chat/goal-query-readonly.md` | 缺 | 新增（FR-818） |

## 8. 域 H：技能

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| SKILL.md 与 frontmatter | `docs/skills/*`[待验证] | 已对齐：ADR-053 | 保持 |
| 技能目录生命周期 | `docs/ui/conversation-skill-catalog-lifecycle.md` | 部分：FR-750 有浏览 | 扩展（FR-820） |
| slash 技能建议与 `$` mention | `docs/ui/slash-command-skill-suggestions.md` | 缺 | 新增（FR-811／820） |
| 技能锁与分发 | `skills-lock.json` | 缺 | 登记不排期（供应链风险） |

## 9. 域 I：MCP

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| stdio／HTTP | `docs/mcp-platform-boundary.md` | 已对齐：ADR-054／055 | 保持 |
| resources／instructions | `docs/mcp-apps-resource-mime-spec.md` | 已对齐：FR-785 | 保持 |
| OAuth | `docs/mcp-oauth-client-auth.md` | 缺 | 新增（FR-820，安全审批） |
| 双时代版本协商 | `docs/mcp-dual-era-version-negotiation.md` | 部分：需核对协议版本 | 重写（FR-820） |
| 工具目录异步缓存 | `docs/mcp-async-tool-catalog-cache.md` | 缺 | 新增（FR-820） |

## 10. 域 J：Hooks 与插件

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| Hook 生命周期与 matcher | `docs/hooks-runtime-contract.md` | 缺（现有 webhook 是出站投递） | 新增（FR-820） |
| Hook 信任审批 | `docs/hook-trust-handled-label-diagnosis.md` | 缺 | 新增（FR-820） |
| 插件市场与安装生命周期 | `docs/plugin-marketplace-ui-ux.md` | 缺 | 登记不排期（运行期加载与零 unsafe／静态分层冲突） |
| 插件能力设置 | `docs/plugin-capabilities-settings.md` | 缺 | 登记不排期 |
| 外部 agent 配置导入 | `docs/external-agent-skills-import.md` | 缺 | 新增（FR-820，只读导入） |

## 11. 域 K：LLM 供应商

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 多协议与流式 | `packages/provider/*` | 已对齐：五协议 WireProtocol | 保持 |
| 重试与空闲超时 | `docs/model-request-output-tokens.md` | 已对齐：ADR-050 | 保持 |
| 模型目录与徽标 | `docs/model-provider-catalog-metadata.md` | 已对齐：FR-773／ADR-031 修订 | 保持 |
| 模型解析链 | `docs/chat/model-resolution-chain-audit.md` | 部分：需核对发送／切换／恢复三路径 | 重写（FR-823） |
| Coding Plan 与配额 | `docs/coding-plan/*` | 缺（产品化云服务） | 新增可选（FR-823，默认关闭） |
| 思考深度控制 | `docs/composer-model-thinking.md` | 部分：协议有 thinking，UI 缺 | 新增（FR-811） |

## 12. 域 L：持久化与事件

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 事件溯源与幂等 | `docs/conversation-transcript-storage.md` | 已对齐：ADR-001／036 | 保持 |
| V4 投影与恢复 | `docs/v4-refactor/04-sync-and-recovery.md` | 缺 | 新增（FR-810） |
| schema 迁移与备份 | `docs/desktop/database-migration-startup-gate-plan.md` | 已对齐：FR-767 | 保持 |
| 会话索引（sessions-index） | `docs/v4-refactor/14-sessions-index.md` | 部分：会话列表有，无活性摘要 | 新增（FR-813） |
| 任务索引（tasks-index） | `docs/v4-refactor/06-ui.md` | 部分：tasks 表有，无组织态 | 新增（FR-813） |

## 13. 域 M：前端形态

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 桌面三栏工作区 | `docs/ui/workspace-layout.md` | 部分：GUI 有侧栏＋主区，无右栏 | 重写（FR-814） |
| 多会话分屏 | `docs/v4-refactor/06-ui.md` | 缺 | 新增（FR-814） |
| 命令面板 Cmd+K | `docs/ui/command-center-cmd-k.md` | 缺 | 新增（FR-815） |
| 任务侧栏分组／置顶／未读 | `docs/ui/sidebar-task-view-switcher.md` | 缺 | 新增（FR-813） |
| 终端会话与侧栏标签 | `docs/ui/terminal-sessions.md` | 缺（SSH 终端是远程开发面） | 新增（FR-814） |
| 文件树与预览 | `docs/ui/workspace-file-tree.md` | 缺 | 新增（FR-814／817） |
| 设置页全量 | `docs/ui/settings-*.md` | 部分：证书／高级面板有 | 新增（FR-816） |
| 主题与字号 | `docs/ui/zai-themes.md` | 已对齐六套主题：FR-739／740 | 保持；补字号／个性化 |
| 移动远控 | `docs/mobile-remote-control-android.md` | 缺 | 登记不排期（需配对与安全 ADR） |

## 14. 域 N：安全

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 鉴权与 Origin 校验 | `docs/architecture/*`[待验证] | 已对齐且更强：ADR-023／040 | 保持 |
| 凭据静态加密 | `docs/desktop/*`[待验证] | 有意差异：不落库（ADR-040 结论） | 保持 |
| 日志与追踪脱敏 | `docs/monitoring/*` | 已对齐：四级脱敏 | 保持 |
| 路径与命令注入防护 | `docs/security/*`[待验证] | 已对齐：CodeQL 0 open、路径校验 | 保持并复核 |
| 反馈包脱敏 | `docs/ui/feedback-*.md` | 缺 | 新增（FR-825，默认排除凭据） |

## 15. 域 O：远程与协作

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| SSH 远程开发 | `docs/ui/ssh-config-alias.md` | 已对齐：ADR-013／SSH 客户端 | 保持 |
| Docker／WSL 后端 | `docs/remote/*` | 缺 | 登记不排期（平台范围） |
| 会话分享 | `docs/conversation-share-v1.md` | 部分：FR-752 本地脱敏导出 | 扩展（FR-822） |
| 手机远控 | `docs/mobile-remote-control-android.md` | 缺 | 登记不排期 |
| Bot Channel | `docs/bots.md` | 缺 | 登记不排期（强制联网冲突） |
| 定时任务／automations | `docs/automation-*.md` | 缺 | 新增（FR-821，有界唤醒） |

## 16. 域 P：工程过程

| 能力 | ZCode 证据 | WHCode 现状 | 处置 |
|---|---|---|---|
| 文件级架构约束 | `architecture-policy.yaml`、`knip.json` | 已对齐且更强：分层／布局／clippy | 保持 |
| 黄金测试映射 | `docs/v4-refactor/13-golden-test-mapping.md` | 部分：有 Check 追溯 | 扩展（FR-809） |
| 净室复刻方法 | craft-anything `AGENTS.md` 规则 23—25 | 缺 | 新增（ADR-105／指南） |
| 全 Rust 工具链 | craft-anything `AGENTS.md` 规则 11 | 部分：产品 Rust，门禁仍 Python | 重写（FR-828） |

## 17. 统计与复审

- 本清单是**域级**清单；面级明细见 [ui-parity.md](ui-parity.md)。面级对等矩阵已是受校验产物
  （`docs/matrices/zcode4-ui-parity.md`，FR-809），判定以矩阵为准。
- 任何“已对齐”判定必须能在 `tasks.md`／`checklist.md` 找到任务与 Check；找不到即降为“部分”。
- 复审触发：ZCode 基线变化；WHCode 账本新增相关任务；本表与源码证据冲突。

## 4.2.0 增量清单

按 FR-830—FR-849 逐条列；处置只取“新增／对齐／有意差异／登记不排期”。全部条目**未实施**，
立项见任务书 v6（TB-15—TB-20），验收见主账本 T460—T479 与 Check 532—551。

| FR | 能力 | ZCode 4.2 证据 | WHCode 现状 | 处置 |
|---|---|---|---|---|
| FR-830 | 基线与四态重判 | `docs/v4-refactor/02-projection.md`、上游 `82a618d4` | 矩阵与指南已按 4.2.0 重判；研究与账本同步 | 对齐（未实施：仅管理与研究面） |
| FR-831 | V4 投影增量：`latestFileChanges`／`completedActivityCount`／`activeInputClientId`／`replacementKind` | `docs/v4-refactor/02-projection.md`、`docs/v4-refactor/10-protocol-spec.md`、`docs/v4-refactor/16-timeline-authority-plan.md` | `whcode-app::projection` 有行身份与 delta；四个增量字段缺 | 新增（未实施） |
| FR-832 | 会话摘要四类胶囊（Goal／Todo／Changes／后台活动） | `docs/ui/chat-summary-panel.md` | 无输入框上方胶囊与详情浮层 | 新增（未实施） |
| FR-833 | Composer：附件上限 10、PDF 超 10 页引用、附件预览落点、编辑态 rewind | `docs/ui/chat-file-attachments.md`、`docs/ui/composer-edit-mode.md`、`docs/v4-refactor/m5-composer-parity.md` | 图片魔数与路径校验有；附件卡片、PDF 引用、预览落点与 rewind 缺 | 新增（未实施） |
| FR-834 | 轮次导航 rail、user row 纯文本与 `canEdit` | `docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md` | 无 rail；user row 无 `canEdit` 投影裁决 | 新增（未实施） |
| FR-835 | 工作区顶栏、Changes 浮层、独立 Git 区域 | `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md` | 无任务／项目二级顶栏与 Git 浮层 | 新增（未实施） |
| FR-836 | worktree 任务与设置页按设备管理 | `docs/git/worktree.md`、`docs/remote/data-sync.md` | 无 worktree 创建与按设备配置 | 新增（未实施） |
| FR-837 | 远程项目五态图标与自动恢复 | `docs/remote/project-first-remote-navigation-spec.md` | 无远程项目模型；SSH 仅作开发通道 | 新增（未实施） |
| FR-838 | Gemini 4 Google 原生协议、GLM-5.4、MiniMax M4、TokenHub 聚合 | `docs/builtin-provider-maintenance/gemini-4.md`、`docs/builtin-provider-maintenance/glm-5-4.md`、`docs/builtin-provider-maintenance/minimax-m4.md`、`docs/builtin-provider-maintenance/tokenhub-aggregator.md` | 五协议 WireProtocol 有；无 Google 原生协议、聚合入口与新模型 | 新增（未实施） |
| FR-839 | API Key 输入 `min-h-9`、Think 滑杆与补档 | `docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md` | 思考深度字段有；API Key 输入面与滑杆补档缺；FR-839 把明文切换收窄为脱敏形态 | 新增（未实施） |
| FR-840 | 子代理内置模型覆盖三态、parked／lost | `docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md` | 状态机与 join 有；三态覆盖与会话目录缺 | 新增（未实施） |
| FR-841 | 技能实时目录分级诊断、node-repl 裸引用提醒 | `docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md` | `/skills` 只读列出前 8 项 | 新增（未实施） |
| FR-842 | Hook 未绑定脚本提示 | `docs/specs/workspace-hook-trust.md` | 信任与撤销有；未绑定脚本提示缺 | 新增（未实施） |
| FR-843 | Chrome 扩展 backend、本机 HTML 预览边界 | `docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、`docs/browser-use/local-html-preview.md` | 无设备浏览器 backend；本机 HTML 预览边界未落；ADR-026 与 ADR-112 约束 | 登记不排期（仅设备浏览器 backend）；本机 HTML 预览边界按新增（未实施） |
| FR-844 | 分享降级分组与二次确认 | `docs/conversation-share-v1.md` | 本地脱敏导出有；降级分组与二次确认缺 | 对齐（未实施） |
| FR-845 | 反馈当前模型上报、日志脱敏计数白名单 | `docs/feedback-simplified-flow.md`、`docs/desktop/log-export-retention.md` | 诊断包有；模型字段与计数键白名单缺 | 对齐（未实施） |
| FR-846 | 桌面文件关联、数据目录迁移、更新签名 | `docs/desktop/open-file-with-zcode.md`、`docs/desktop/configurable-data-directory.md` | 无系统文件关联、目录迁移与签名校验链 | 新增（未实施） |
| FR-847 | 移动远控一键更新、事件推送 | `docs/web-remote-control/mobile-remote-host-update.md`、`docs/web-remote-control/mobile-event-push.md` | 无移动远控 | 登记不排期（未实施） |
| FR-848 | i18n 语言集（10 语言，无阿拉伯语） | `docs/i18n/ui-locales.md` | 十三套含阿拉伯语与 RTL；ZCode 十套无阿拉伯语 | 对齐（未实施） |
| FR-849 | 自动化主视图顶栏与安全区 | `docs/automations-main-window-drag-region.md` | 调度状态机有；GUI 无自动化主视图 | 新增（未实施） |
