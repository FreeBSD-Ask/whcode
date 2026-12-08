# ZCode 4.2 UI 表面对等清单

- **ZCode 基线**：`local/zcode-src` `4.2.0`（`82a618d43999f50b22115cfba5d602ec2c6b9e8b`，
  2026-12-07；无 tag，基线以 commit 固定）。
- **历史基线**：`v4.0.0`（`a4b44451`，2026-11-23）；4.0 结论作为历史保留。
- **证据范围**：`docs/ui/**`、`docs/chat/**`、`docs/desktop/**`、`docs/git/**`、`docs/remote/**`、
  `docs/web-remote-control/**`、`docs/v4-refactor/06-ui.md` 与 `v4-chat-layout-parity.md`、
  `packages/ui/src/v4/**`；4.2 增量以 `docs/ui/chat-summary-panel.md`、`chat-file-attachments.md`、
  `composer-edit-mode.md`、`conversation-turn-navigator.md`、`workspace-header-structure.md` 为首要证据。
- **状态**：已对齐／部分／缺／有意差异／待验证。判定以 WHCode 真实前端锚点为准，
  不以文档声明为准。
- **目标**：给任务书 v6 的 FR-830—FR-849 提供面级清单；面级矩阵以
  `docs/matrices/zcode4-ui-parity.md` 为准。
- **刷新与复审**：2026-12-08 刷新；上游 4.3 出现即复审。

## 1. 工作区外壳

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 三栏布局（侧栏／主区／右栏） | `docs/ui/workspace-layout.md`、`workspace-header-structure.md` | 部分：GUI 侧栏＋主区；Web 首页侧栏＋主区 | FR-814 |
| 侧栏导航与会话分组 | `docs/ui/workspace-sidebar-navigation.md` | 部分：会话列表 | FR-813 |
| 右栏 side pane 与标签 | `docs/ui/side-pane-tabs.md`、`side-pane-full-view.md` | 缺 | FR-814 |
| 终端标签 | `docs/ui/terminal-sessions.md`、`side-pane-terminal-tabs.md` | 缺 | FR-814 |
| 工作区文件树 | `docs/ui/workspace-file-tree.md`、`workspace-file-tree-html-browser.md` | 缺 | FR-814 |
| 可调整宽度与自动折叠 | `docs/ui/workspace-resize-auto-collapse.md` | 缺 | FR-814 |
| 命令面板 Cmd+K | `docs/ui/command-center-cmd-k.md`、`quickpick-command-palette.md` | 部分：GUI 原生面板（21 命令、来源过滤、快捷键覆盖与冲突提示；无 Tasks／Files 搜索） | FR-815 |
| 平台快捷键 | `docs/ui/platform-primary-keyboard-shortcuts.md` | 部分：少量按键＋可配置注册表（`ui.shortcuts`） | FR-815 |
| Windows 标题栏菜单 | `docs/ui/windows-titlebar-menu.md`、`windows-caption-menu-button.md` | 部分：原生窗口 | FR-814 |
| 主题与字号 | `docs/ui/settings-appearance.md`、`ui-font-tokens.md` | 已对齐六套主题；字号／个性化缺 | FR-816 |

## 2. 对话区

### 2.1 布局（4.0 规范原文摘要）

`docs/v4-refactor/v4-chat-layout-parity.md`：

1. 会话态消息区与 composer 共用**同一个纵向滚动视口**；composer 在视口内
   `sticky bottom-0`，滚到最底部时输入框底部可达。
2. composer 的底部 `16px` 留白由 timeline 根容器承担，位于滚动视口之外；
   dock 内层不留底部 padding；消息不渐隐、不能滚入底部留白。
3. 统一主列宽度：会话 `< 864px` 用 `w-full`；`864px ≤ 会话 < 1280px` 用
   `calc(100% - 96px)` 且 `max-w-4xl`；`≥ 1280px` 用 `calc(100% - 384px)` 且
   `max-w-6xl`；草稿 `max-w-2xl`。消息轮次 `px-4`，`@md` 起 `px-6`；dock 水平
   `px-2`。
4. 保留虚拟滚动、row 测高缓存、底部跟随与 `loadOlder`。
5. 草稿态居中布局不变；远控 replayable 与桌面 continuous 数据链路不变。

### 2.2 面清单

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 共享滚动视口＋sticky composer | 上节 | 部分：Web 试点已完成（T440／Check 512）；GUI 的 composer 仍在 scrollable 之外 | FR-811（Web 试点）／FR-812（GUI／TUI） |
| turn 渲染单元与轮头 | `docs/ui/v4-chat-turn-render-units.md`、`docs/chat/conversation-turn-view-model.md` | 部分：有 turn 事件与文本流 | FR-810／812 |
| 虚拟滚动与回到底部 | `docs/ui/chat-virtual-scroll.md`、`chat-scroll-bottom-pinning.md` | 缺 | FR-812 |
| 消息操作（重试／分叉／编辑重跑） | `docs/ui/chat-user-message-retry.md`、`docs/chat/assistant-latest-part-actions.md` | 部分：分叉／回退有后端 | FR-812 |
| 流式 markdown 与代码块 | `docs/chat/assistant-streaming-text-rendering.md` | 部分：GUI 最小集；Web 纯文本 | FR-812 |
| Mermaid／表格滚动 | `docs/chat/mermaid-rendering.md`、`docs/markdown-table-scroll-mode-toggle.md` | 缺 | FR-817 |
| 工具卡与内联 diff | `docs/ui/tool-display-rendering.md`、`tool-inline-diff.md` | 部分：工具卡有，内联 diff 缺 | FR-817 |
| 审批卡与错误横幅 | `docs/ui/confirm-dialog.md`、`docs/chat/error-banner-restore-dismissal.md` | 部分：审批有，错误横幅缺 | FR-813 |
| 待办／计划面板 | `docs/ui/plan-mode-panel.md`、`plan-detail-side-pane.md` | 部分：计划模式有，面板缺 | FR-818 |
| 子代理卡片 | `docs/ui/subagents-built-in-colors.md`、`subagents-tool-badge.md` | 部分：运行视图有 | FR-819 |
| 会话查找 | `docs/ui/chat-find-placement.md`、`task-find-dialog.md` | 缺 | FR-815 |
| 会话分享落地页 | `docs/ui/conversation-share-landing-header-responsive.md` | 部分：导出有，落地页缺 | FR-822 |

## 3. Composer（输入区）

| 能力 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 模型／思考深度／协作模式 | `docs/ui/chat-model-select-menu.md`、`docs/composer-model-thinking.md` | 部分：模型选择有；思考／模式缺 | FR-811 |
| 计划／权限切换 | `docs/ui/yolo-mode-confirmation.md` | 部分：计划开关有 | FR-811／813 |
| 附件（文件／图片／长文本／拖拽） | `docs/ui/chat-file-attachments.md`、`chat-long-paste-text-attachment.md` | 缺 | FR-811 |
| `@` 文件／`$` 技能／`#` 会话 mention | `docs/ui/mention-panel-layout.md`、`mention-node-tokens.md` | 部分：GUI 有 `@` 文件 | FR-811 |
| slash 命令目录 | `docs/ui/slash-command-skill-suggestions.md` | 缺 | FR-811／815 |
| 草稿持久化与 prompt 历史 | `docs/ui/composer-text-draft-persistence.md`、`composer-prompt-history.md` | 缺 | FR-811 |
| 队列与停止／入队双钮 | `docs/ui/chat-message-queue.md`、`chat-composer-action-menu.md` | 部分：FR-808 单条 steer | FR-811／813 |
| 空态问候与建议提示 | `docs/ui/chat-empty-time-greeting.md`、`conversation-draft-suggested-prompts.md` | 部分：GUI 空态有 | FR-812 |

## 4. 任务侧栏

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 任务列表分组／视图切换 | `docs/ui/task-grouped-view.md`、`sidebar-task-view-switcher.md` | 缺 | FR-813 |
| 置顶／归档／未读 | `docs/ui/pinned-task-storage.md`、`task-unread-state.md` | 部分：归档有 | FR-813 |
| 任务时间线分组 | `docs/ui/sidebar-task-timeline-groups.md` | 缺 | FR-813 |
| 任务草稿 | `docs/ui/task-scoped-composer-drafts.md`、`project-task-draft-lifecycle.md` | 缺 | FR-813 |
| 任务文件变更摘要 | `docs/ui/task-file-change-summary.md` | 缺 | FR-813 |
| 通知路由 | `docs/ui/task-notification-routing.md` | 缺 | FR-813 |

## 5. 设置

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 设置外壳／二级导航／搜索 | `docs/ui/settings-sidebar-layout.md`、`settings-secondary-navigation.md`、`settings-search-input.md` | 部分：Web 设置页 | FR-816 |
| 外观／个性化 | `docs/ui/settings-appearance.md`、`settings-personalization.md` | 部分：主题有 | FR-816 |
| 模型供应商两栏 | `docs/ui/settings-model-provider-two-column-layout.md` | 部分：模型目录有 | FR-823 |
| 用量统计 | `docs/ui/settings-usage-stats.md` | 缺 | FR-816 |
| 快捷键 | `docs/desktop/shortcut-settings-spec.md` | 缺 | FR-815 |
| 插件／Hook／MCP 设置 | `docs/ui/settings-community-link-config.md`、`docs/plugin-capabilities-settings.md` | 部分：MCP 状态有 | FR-820 |
| 证书与字体 | 既有 WHCode 设置页 | 已对齐：FR-626／717 | 保持 |

## 6. 预览与文件

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 文件预览与代码查看 | `docs/ui/file-display.md`、`docs/code-viewer-diffs.md` | 缺 | FR-817 |
| Markdown／Mermaid 预览 | `docs/ui/markdown-preview-renderers.md` | 部分：消息内最小集 | FR-817 |
| Office／PDF／PPTX 预览 | `docs/ui/office-file-preview.md`、`pdf-viewer.md`、`pptx-preview.md` | 缺 | FR-817（原生或系统打开，不嵌浏览器） |
| 图片预览与大图 | `docs/ui/shared-image-preview-dialog.md` | 缺 | FR-817 |
| 内嵌浏览器能力 | `docs/ui/web-embedded-browser-capability.md` | 有意差异：桌面禁止 WebView（ADR-026）；Web 端可独立浏览器打开 | 登记不排期 |

## 7. 引导、分享与移动

| 表面 | ZCode 证据 | WHCode 现状 | 目标 |
|---|---|---|---|
| 登录／引导 | `docs/ui/login-page.md`、`onboarding-migration-flow.md` | 有意差异：不强制账户 | 登记不排期 |
| 会话分享 | `docs/conversation-share-v1.md` | 部分：本地脱敏导出 | FR-822 |
| 手机远控 | `docs/mobile-remote-control-android.md` | 缺 | 登记不排期（安全 ADR 前置） |
| 反馈与日志导出 | `docs/ui/feedback-dialog-narrow-window-layout.md`、`sidebar-footer-log-export.md` | 缺 | FR-825 |
| 自动更新与发布说明 | `docs/desktop/auto-update-auto-download-install.md`、`post-update-release-notes.md` | 缺 | FR-825 |

## 8. 验收口径

- **结构断言**：布局容器、滚动视口、sticky dock、宽度类、顺序与嵌套关系可被 SSR／组件测试断言。
- **行为断言**：发送、停止、入队、审批、滚动到底、键盘焦点、空态与错误态。
- **视觉**：主题 token 精确色值由契约测试锁定；不逐像素复制 ZCode 资产。
- **预算**：Web 首屏 JS ≤ 50 KB gzip、CSS ≤ 20 KB gzip、DOM ≤ 2000 节点；GUI 空闲
  RSS ≤ 96 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核。
- **差距**：每个“缺”都必须有目标 FR；每个“有意差异”必须写理由、代价与复审触发。

## 4.2.0 增量表面

下表是研究证据，不是需求承诺；实施与验收以任务书 v6（TB-15—TB-20）和主账本为准。

| 面 | ZCode 4.2 证据 | WHCode 现状 | 状态 |
|---|---|---|---|
| 会话摘要四类胶囊（Goal／Todo／Changes／后台活动） | `docs/ui/chat-summary-panel.md` | 无输入框上方胶囊与详情浮层；GUI 状态栏仅键位提示、窗口尺寸与主题 | 缺 |
| 附件预览落点（草稿与已发送行） | `docs/ui/chat-file-attachments.md` | 无附件卡片、PDF 查看器落点与已发送附件预览 | 缺 |
| 轮次导航 rail | `docs/ui/conversation-turn-navigator.md` | 无左侧 query rail 与完整目录补齐 | 缺 |
| user row 纯文本与 `canEdit` | `docs/ui/user-message-plain-text.md` | GUI user row 有分叉／回退入口；无 `canEdit` 投影裁决与编辑态占位 | 缺 |
| Changes 浮层与独立 Git 区域 | `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md` | 无顶部目录 Git 浮层与 Changes 展开层 Git 区域 | 缺 |
| worktree 任务与设置页按设备管理 | `docs/git/worktree.md`、`docs/remote/data-sync.md` | 无 worktree 创建、任务隔离与按设备配置 | 缺 |
| 远程项目五态图标与自动恢复 | `docs/remote/project-first-remote-navigation-spec.md` | 无远程项目模型与五态图标 | 缺 |
| Think 滑杆与 API Key 输入 | `docs/composer-model-thinking.md`、`docs/settings-model-provider-api-key-input.md` | 思考深度字段有；滑杆补档与 `min-h-9` 输入面缺 | 缺 |
| 浏览器扩展 backend 与本机 HTML 预览 | `docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、`docs/browser-use/local-html-preview.md` | 无设备浏览器 backend；ADR-026 禁内嵌浏览器，ADR-112 默认不含设备控制 | 缺（登记不排期：仅设备浏览器 backend） |
| 自动化主视图顶栏与安全区 | `docs/automations-main-window-drag-region.md` | 调度状态机有；GUI 无自动化主视图与 48px 拖拽顶栏 | 缺 |
| i18n 语言集 | `docs/i18n/ui-locales.md` | 十三套含阿拉伯语与 RTL；ZCode 十套无阿拉伯语 | 部分 |
