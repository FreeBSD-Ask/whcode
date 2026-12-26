# 面级规格卡（K—P）

- 依据：`docs/matrices/ui-surface-registry.toml`（2026-12-22 盘点时的 123 面）、`docs/matrices/zcode4-ui-parity.md`、ZCode `82a618d4`。
- 卡片由登记表机械展开（123 面盘点快照）；处置建议按 D-004-01／D-004-04 与逐面批准规则给出，未批准前不得实施。
- 2026-12-26 补入的 20 个上游独立 UI 面以 `inventory/disposition-proposal.md` 的补入行为准，规格卡随 P2 实施补；
  四端状态与处置以登记表与矩阵为唯一事实源，本卡片不回填。
- 四端顺序：CUI／TUI／GUI／Web。上游证据已逐条核验；标 `[待验证路径]` 者在 4.2.0 克隆中未找到。

| 面 ID | 面 | 上游证据 | 四端 | 状态 | 缺什么 | 建议处置 | 目标 FR／批次 | 风险与待验证 |
|---|---|---|---|---|---|---|---|---|
| `z.M.010` | 文件与代码预览 | `docs/ui/file-display.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-817／T446／Check 518；ZA-023 | 端状态待登记 |
| `z.K.047` | 多协议与流式 | `packages/provider/*` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-201—208；ZA-021 | 端状态待登记 |
| `z.K.048` | 重试与空闲超时 | `docs/model-request-output-tokens.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-754 批次；ZA-021 | 端状态待登记 |
| `z.K.049` | 模型目录与徽标 | `docs/model-provider-catalog-metadata.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | 既有 FR-773；增量 FR-838／T468／Check 540；ZA-021 | 端状态待登记 |
| `z.K.050` | 模型解析链 | `docs/chat/model-resolution-chain-audit.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-823／T452／Check 524；ZA-021 | 端状态待登记 |
| `z.K.051` | Coding Plan 与配额 | `docs/coding-plan/*` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-823／T452（可选、默认关闭，不排期）；ZA-021 | 缺批次 |
| `z.K.052` | Composer 思考深度与模式 | `docs/composer-model-thinking.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-823／T452；增量 FR-839／T469／Check 541；ZA-021 | 端状态待登记 |
| `z.L.053` | 事件溯源与幂等 | `docs/chat/conversation-transcript-storage.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-201—208；ZA-022 | 端状态待登记 |
| `z.L.054` | V4 投影与恢复 | `docs/v4-refactor/04-sync-and-recovery.md` | 不适用／不适用／不适用／已对齐 | 已对齐 | 无（已对齐，仅回归） | 保持并回归 | FR-810／T439；ZA-022 | 缺批次 |
| `z.L.055` | schema 迁移与备份 | `docs/desktop/database-migration-startup-gate-plan.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-767；ZA-022 | 端状态待登记 |
| `z.L.056` | sessions-index 活性摘要 | `docs/v4-refactor/14-sessions-index.md` | 不适用／不适用／已对齐／不适用 | 已对齐 | 无（已对齐，仅回归） | 保持并回归 | FR-813／T442／Check 514；ZA-022 | 缺批次 |
| `z.L.057` | tasks 组织态 | `docs/v4-refactor/06-ui.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-813／T442；ZA-022 | 缺批次 |
| `z.M.058` | 三栏工作区 | `docs/ui/workspace-layout.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443／Check 515；增量 FR-835／T465／Check 537；ZA-023 | 端状态待登记 |
| `z.M.059` | 多会话分屏 | `docs/v4-refactor/06-ui.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443；ZA-023 | 端状态待登记 |
| `z.M.060` | 命令面板 Cmd+K | `docs/ui/command-center-cmd-k.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-815／T444／Check 516；ZA-023 | 端状态待登记 |
| `z.M.061` | 任务侧栏分组／置顶／未读 | `docs/ui/sidebar-task-view-switcher.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-813／T442；ZA-023 | 端状态待登记 |
| `z.M.062` | 终端标签 | `docs/ui/terminal-sessions.md` | 不适用／未登记／不适用／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443／Check 515；ZA-023 | 端状态待登记 |
| `z.M.063` | 工作区文件树 | `docs/ui/workspace-file-tree.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443；ZA-023 | 端状态待登记 |
| `z.M.064` | 工作区文件索引并行 | ADR-106／T455 | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-826／T455／Check 527；ZA-023 | 端状态待登记 |
| `z.M.065` | 设置页全量 | `docs/ui/settings-*.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-816／T445／Check 517；增量 FR-839／T469／Check 541；ZA-023 | 端状态待登记 |
| `z.M.066` | 六套主题与字号 | `docs/ui/zai-themes.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | FR-816／T445；ZA-023 | 端状态待登记 |
| `z.M.067` | Web 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | 不适用／未登记／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-811／T440（GUI／TUI 归 FR-812）；ZA-023 | 端状态待登记 |
| `z.M.068` | GUI／TUI 会话区布局 | `docs/v4-refactor/v4-chat-layout-parity.md` | 不适用／未登记／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.069` | 内嵌浏览器预览 | `docs/ui/web-embedded-browser-capability.md` | 不适用／不适用／不适用／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：ADR-026 禁 WebView；代替方案：文本直显、二进制委托系统默认应用打开；代价：无内嵌 PDF／Office 查看器；承担者：桌面用户；复审触发：ADR-026 修订；ZA-023 | 缺批次 |
| `z.M.070` | 双端设置语义 | `docs/ui/settings-*.md` | 不适用／不适用／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：Web 无桌面外观与字体，GUI 不写证书库；代价：两端设置项不完全重合；承担者：双端用户；复审触发：设置面合并 ADR 批准；ZA-023 | 缺批次 |
| `z.M.071` | 登录与引导 | `docs/ui/login-page.md` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：NFR-218 不强制账户；代价：无云端同步；承担者：用户；复审触发：云能力批准；ZA-023 | 缺批次 |
| `z.M.072` | 可调整宽度与自动折叠 | `docs/ui/workspace-resize-auto-collapse.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443／Check 515；ZA-023 | 端状态待登记 |
| `z.M.073` | 平台快捷键 | `docs/ui/platform-primary-keyboard-shortcuts.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-815／T444／Check 516；ZA-023 | 端状态待登记 |
| `z.M.074` | Windows 标题栏菜单 | `docs/ui/windows-titlebar-menu.md`、`docs/ui/windows-caption-menu-button.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-814／T443／Check 515；ZA-023 | 缺批次 |
| `z.M.075` | 虚拟滚动与回到底部 | `docs/ui/chat-virtual-scroll.md`、`docs/ui/chat-scroll-bottom-pinning.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.076` | 消息操作（重试／分叉／编辑重跑） | `docs/ui/chat-user-message-retry.md`、`docs/chat/assistant-latest-part-actions.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.077` | 流式 markdown 与代码块 | `docs/chat/assistant-streaming-text-rendering.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.078` | Mermaid 与表格滚动 | `docs/chat/mermaid-rendering.md`、`docs/markdown-table-scroll-mode-toggle.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-817／T446／Check 518；ZA-023 | 缺批次 |
| `z.M.079` | 错误横幅 | `docs/chat/error-banner-restore-dismissal.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.080` | 会话查找 | `docs/ui/chat-find-placement.md`、`docs/ui/task-find-dialog.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-815／T444／Check 516；ZA-023 | 端状态待登记 |
| `z.M.081` | Composer 附件 | `docs/ui/chat-file-attachments.md`、`docs/ui/chat-long-paste-text-attachment.md` | 已对齐／已对齐／已对齐／已对齐 | 已对齐 | 无（已对齐，仅回归） | 保持并回归 | FR-811／T440／Check 512；FR-833／T463／Check 535；ZA-023 | 缺批次 |
| `z.M.082` | Composer mention（@ 文件／# 会话） | `docs/ui/mention-panel-layout.md`、`docs/ui/mention-node-tokens.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-811／T440／Check 512；ZA-023 | 端状态待登记 |
| `z.M.083` | slash 命令目录 | `docs/ui/slash-command-skill-suggestions.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-815／T444／Check 516；ZA-023 | 端状态待登记 |
| `z.M.084` | 草稿持久化与 prompt 历史 | `docs/ui/composer-text-draft-persistence.md`、`docs/ui/composer-prompt-history.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-811／T440／Check 512；ZA-023 | 端状态待登记 |
| `z.M.085` | 空态问候与建议提示 | `docs/ui/chat-empty-time-greeting.md`、`docs/ui/conversation-draft-suggested-prompts.md` | 不适用／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-812／T441／Check 513；ZA-023 | 端状态待登记 |
| `z.M.086` | 任务时间线分组 | `docs/ui/sidebar-task-timeline-groups.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-813／T442／Check 514；ZA-023 | 端状态待登记 |
| `z.M.087` | Markdown／Mermaid 预览 | `docs/ui/markdown-preview-renderers.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-817／T446／Check 518；ZA-023 | 端状态待登记 |
| `z.M.088` | 设置外壳、二级导航与搜索 | `docs/ui/settings-sidebar-layout.md`、`docs/ui/settings-secondary-navigation.md`、`docs/ui/settings-search-input.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-816／T445／Check 517；ZA-023 | 端状态待登记 |
| `z.M.089` | 模型供应商两栏 | `docs/ui/settings-model-provider-two-column-layout.md` | 不适用／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-816／FR-823／T445；ZA-023 | 端状态待登记 |
| `z.M.090` | 日志导出 | `docs/ui/sidebar-footer-log-export.md` | 未登记／不适用／不适用／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-825／T454／Check 526；ZA-023 | 端状态待登记 |
| `z.M.091` | 自动更新与发布说明 | `docs/desktop/auto-update-auto-download-install.md`、`docs/desktop/post-update-release-notes.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-825／T454／Check 526；ZA-023 | 端状态待登记 |
| `z.N.092` | 鉴权与 Origin 校验 | `docs/architecture/*` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-606；ZA-024 | 端状态待登记 |
| `z.N.093` | 凭据静态加密 | `docs/desktop/*` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：ADR-040 结论为不落库；代价：无本地密文库；承担者：用户；复审触发：凭据存储 ADR 修订；ZA-024 | 缺批次 |
| `z.N.094` | 日志与追踪脱敏 | `docs/monitoring/*` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-203；ZA-024 | 端状态待登记 |
| `z.N.095` | 路径与命令注入防护 | `docs/security/*`[待验证] | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-729；ZA-024 | 上游证据待验证；端状态待登记 |
| `z.N.096` | 反馈包脱敏 | `docs/ui/feedback-*.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-825／T454／Check 526；增量 FR-845／T475／Check 547；ZA-024 | 端状态待登记 |
| `z.O.097` | SSH 远程开发 | `docs/ui/ssh-config-alias.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-611；ZA-025 | 端状态待登记 |
| `z.O.098` | Docker／WSL 后端 | `docs/remote/*` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：平台范围不含 Docker／WSL；代价：无该通道；承担者：用户；复审触发：平台范围 ADR 修订；ZA-025 | 缺批次 |
| `z.O.099` | 会话分享 | `docs/conversation-share-v1.md` | 未登记／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-822／T451／Check 523；FR-844／T474／Check 546；ZA-025 | 端状态待登记 |
| `z.O.100` | 手机远控与 Bot | `docs/mobile-remote-control-android.md` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：需配对与最小权限 ADR；代价：无移动远控；承担者：用户；复审触发：远程安全 ADR 批准；ZA-025 | 缺批次 |
| `z.O.101` | 自动化与定时任务 | `docs/automation-*.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-821／T450／Check 522；ZA-025 | 端状态待登记 |
| `z.P.102` | 文件级架构约束 | `architecture-policy.yaml` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 NFR-214／215；ZA-026 | 端状态待登记 |
| `z.P.103` | 净室复刻方法 | craft-anything `AGENTS.md` 规则 23—25 | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-809／T438；ZA-026 | 端状态待登记 |
| `z.P.104` | 黄金测试映射 | `docs/v4-refactor/13-golden-test-mapping.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-809／T438；ZA-026 | 端状态待登记 |
| `z.P.105` | 工具链 Rust-only | craft-anything `AGENTS.md` 规则 11 | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-828／T457／Check 529；ZA-026 | 端状态待登记 |
| `z.P.106` | 构建体积、缓存与清理 | Cargo Book《Profiles》《Build cache》 | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-829／T458／Check 530；ZA-026 | 端状态待登记 |
| `z.M.107` | 会话摘要四类胶囊（Goal／Todo／Changes／后台活动） | `docs/ui/chat-summary-panel.md`、`docs/v4-refactor/02-projection.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-832／T462／Check 534；ZA-023 | 端状态待登记 |
| `z.M.108` | 附件预览落点（草稿与已发送行） | `docs/ui/chat-file-attachments.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-833／T463／Check 535；ZA-023 | 缺批次 |
| `z.M.109` | 轮次导航 rail 与 user row 纯文本 | `docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-834／T464／Check 536；ZA-023 | 端状态待登记 |
| `z.M.110` | Changes 浮层与独立 Git 区域 | `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-835／T465／Check 537；ZA-023 | 端状态待登记 |
| `z.O.112` | 远程项目五态导航 | `docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md` | 未登记／不适用／不适用／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-837／T467／Check 539；ZA-025 | 端状态待登记 |
| `z.K.113` | Google 原生协议与新增模型 | `docs/builtin-provider-maintenance/gemini-4.md`、`docs/builtin-provider-maintenance/glm-5-4.md`、`docs/builtin-provider-maintenance/minimax-m4.md`、`docs/builtin-provider-maintenance/tokenhub-aggregator.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-838／T468／Check 540；ZA-021 | 端状态待登记 |
| `z.K.114` | API Key 输入与 Think 滑杆 | `docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md` | 未登记／不适用／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-839／T469／Check 541；ZA-021 | 端状态待登记 |
| `z.M.117` | 浏览器扩展 backend 与本地 HTML 预览 | `docs/browser-use/local-html-preview.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-843／T473／Check 545（登记不排期：仅设备浏览器 backend）；ZA-023 | 缺批次 |
| `z.N.118` | 反馈模型上报与脱敏计数白名单 | `docs/feedback-simplified-flow.md`、`docs/desktop/log-export-retention.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-845／T475／Check 547；ZA-024 | 端状态待登记 |
| `z.O.119` | 移动远控一键更新与事件推送 | `docs/web-remote-control/mobile-remote-host-update.md`、`docs/web-remote-control/mobile-event-push.md` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | FR-847／T477／Check 549（登记不排期）；差异：需配对、最小权限与推送凭据，移动远控登记不排期；代价：无手机一键更新与离线通知；承担者：移动远控需求方；复审触发：远程安全 ADR 批准；ZA-025 | 缺批次 |
| `z.M.120` | i18n 语言集 | `docs/i18n/ui-locales.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | FR-848／T478／Check 550；ZA-023 | 端状态待登记 |
| `z.M.121` | 桌面文件关联、数据目录迁移与更新签名 | `docs/desktop/open-file-with-zcode.md`、`docs/desktop/configurable-data-directory.md`、`docs/desktop/log-export-retention.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-846／T476／Check 548；ZA-023 | 端状态待登记 |
| `z.M.122` | 自动化主视图顶栏与安全区 | `docs/automations-main-window-drag-region.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-849／T479／Check 551；ZA-023 | 端状态待登记 |
