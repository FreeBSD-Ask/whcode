# ZCode 4.2 × WHCode 对齐研究（research/zcode4-comparison/）

> **状态：现行（2026-12-08 刷新）。** 本目录以 ZCode `4.2.0`（commit `82a618d4`）为一手基线，
> 替代 `research/zcode-comparison/` 的 v3.18.2 快照；`v4.0.0`（`a4b44451`）结论作为历史保留。
> 两者冲突时以本目录 4.2.0 基线为准，且以 `local/zcode-src` 当前 `HEAD` 的可复现事实为准。
> 上游 4.3 出现即复审。

## 1. 基线

| 项 | 取值 | 证据 |
|---|---|---|
| ZCode 版本 | `4.2.0` | `local/zcode-src/package.json` |
| ZCode commit | `82a618d43999f50b22115cfba5d602ec2c6b9e8b`（2026-12-07） | `git -C local/zcode-src log -1` |
| ZCode 标签 | 无（tag 只到 `v4.0.0`；基线以 commit 固定） | `git -C local/zcode-src tag --list` |
| 历史基线 | `v4.0.0`／`a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23） | `git -C local/zcode-src log v4.0.0 -1` |
| 上游仓库 | <https://github.com/zai-org/ZCode> | `git remote -v` |
| 复刻方法论参照 | `storytold/craft-anything` commit `800b447e6cc49ffab6b91ff9f506a448f9ffdb5f`（2026-11-30） | `local/craft-anything` |
| WHCode 账本基线 | FR-830、T460、Check 532（2026-12-08）；任务书 v6 条目 TB-15—TB-20 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability`、`counts` |

4.0.0 到 4.2.0 的上游 delta：1315 个文件、+137 744／−14 719 行；`docs/**` 161 处改动
（13 新增、0 删除）。数字取自 `git -C local/zcode-src diff --stat v4.0.0 82a618d4`。

ZCode 源码克隆在 `local/zcode-src`，**不入库**；本目录只登记路径与 commit，
引用时以仓库内相对路径定位（省略 `local/zcode-src/` 前缀）。上游可能继续演进，
实施前必须重读对应文件；快照过期即触发复审。

## 2. 用途与边界

本目录回答三个问题：

1. ZCode 4.2 的用户可见功能与 UI 面有哪些？证据在哪个文件？
2. WHCode 当前做到哪一步？哪些已对齐、哪些缺失、哪些属于有意差异？
3. 按 craft-anything 的净室复刻方法，下一步怎么研究、构建、比对与收敛？

本目录是**研究证据，不是需求承诺**（ADR-045）。任何一项落地必须先走 G0—G5：
ADR 与 FR／任务／Check 在主账本登记后才改代码。研究结论不得直接当作验收通过。

## 3. 文件索引

| 文件 | 内容 |
|---|---|
| [methodology.md](methodology.md) | craft-anything 复刻方法论提取、十条可执行规则、与 WHCode 门禁的映射 |
| [inventory.md](inventory.md) | 16 域功能清单与 4.2.0 增量清单：ZCode 证据、WHCode 现状、处置 |
| [ui-parity.md](ui-parity.md) | UI 表面清单：工作区、对话、任务侧栏、设置、预览、终端、分享与移动远控，含 4.2.0 增量表面 |
| `../zcode-comparison/` | 2026-10-28 成文的 v3.18.2 历史快照（superseded） |

## 4. 4.0→4.2 增量索引

下列条目是研究证据，不是需求承诺；立项与验收以任务书 v6（TB-15—TB-20）和主账本
FR-830—FR-849／T460—T479／Check 532—551 为准。

| 增量主题 | ZCode 4.2 证据 |
|---|---|
| V4 投影增量：`latestFileChanges`／`completedActivityCount`／`activeInputClientId`／`editUserQuery` `replacementKind` | `docs/v4-refactor/02-projection.md`、`docs/v4-refactor/10-protocol-spec.md`、`docs/v4-refactor/16-timeline-authority-plan.md` |
| 会话摘要四类胶囊（Goal／Todo／Changes／后台活动） | `docs/ui/chat-summary-panel.md` |
| Composer 附件上限 10、PDF 超 10 页引用、附件预览落点、编辑态 rewind | `docs/ui/chat-file-attachments.md`、`docs/ui/composer-edit-mode.md`、`docs/v4-refactor/m5-composer-parity.md` |
| 轮次导航 rail 与 user row 纯文本／`canEdit` | `docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md` |
| 工作区顶栏、Changes 浮层与独立 Git 区域 | `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md` |
| worktree 任务与设置页按设备管理 | `docs/git/worktree.md`、`docs/remote/data-sync.md` |
| 远程项目五态图标与自动恢复 | `docs/remote/project-first-remote-navigation-spec.md` |
| 供应商增量：Gemini 4 与 Google 原生协议、GLM-5.4、MiniMax M4、TokenHub 聚合 | `docs/builtin-provider-maintenance/gemini-4.md`、`docs/builtin-provider-maintenance/glm-5-4.md`、`docs/builtin-provider-maintenance/minimax-m4.md`、`docs/builtin-provider-maintenance/tokenhub-aggregator.md` |
| API Key 输入 `min-h-9`、Think 滑杆与补档 | `docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md` |
| 子代理内置模型覆盖三态、parked／lost 会话目录 | `docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md` |
| 技能实时目录分级诊断、node-repl 裸引用提醒、Hook 未绑定脚本提示 | `docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md`、`docs/specs/workspace-hook-trust.md` |
| 浏览器扩展 backend、分享降级分组、反馈模型上报、桌面与移动、i18n、自动化顶栏 | `docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、`docs/conversation-share-v1.md`、`docs/feedback-simplified-flow.md`、`docs/desktop/open-file-with-zcode.md`、`docs/web-remote-control/mobile-remote-host-update.md`、`docs/i18n/ui-locales.md`、`docs/automations-main-window-drag-region.md` |

## 5. 0 信任与三次复查

- **查证**：结论回到 `local/zcode-src` 源码与 `docs/**` 原文；不以旧报告转述为证据。
- **交叉验证**：每个域至少用两条独立线索（例如 UI 消费侧与协议 schema、文档与代码入口）。
- **判定**：能复现的写“已核验”；无法在克隆内确认的标 `[待验证]`；冲突写“存疑”并给出复现命令。
- 本目录不声称 WHCode 已实现某能力；实现状态以 `specs/001-whcode-harness/tasks.md` 与
  `checklist.md` 为准，登记表以 `whcode-app::surface::SURFACES` 为准。

## 6. 与既有研究的关系

- `research/zcode-comparison/`：v3.18.2（commit `fec9759`）的 16 域深度报告，
  其“WHCode 现状”列已多次失效，只作 ZCode 侧历史证据。
- `research/dsh-comparison/`：另一款 harness 的对照，2026-11-20 复核结论仍是
  WHCode 现状判定的一部分；本目录不重复其判定。
- 本目录新增的是 **4.0 与 4.2 增量及 UI 面**：V4 会话投影、聊天布局对等、composer 能力表、
  多会话分屏、命令面板、任务侧栏权威、Goal 命令、动态工作流、插件市场、移动远控、
  会话摘要胶囊、轮次导航、worktree、远程项目五态与供应商增量等。

## 7. 复审触发

1. `local/zcode-src` 的 `HEAD` 不等于 `82a618d4`，或出现 `v4.3` 及以上标签 ⇒ 复审本目录。
2. 上游 `docs/v4-refactor/**`、`docs/ui/**`、`docs/chat/**` 发生重命名或删除 ⇒ 先修证据路径再判定。
3. WHCode 对等矩阵出现未登记差距，或本目录“现状”列与 `tasks.md` 冲突 ⇒ 以可复现事实为准并同步。