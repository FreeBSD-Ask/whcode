# WHCode 技术任务书 v6：ZCode 4.2.0 功能与 UI 1:1 对齐

**状态**：合并修订（2026-12-10 用户指令）：任务书 v4（ZCode 4.0 对齐）的遗留范围并入本文件，
本文件成为 ZCode 对齐的单一执行任务书；TB-15 已实施，其余批次按 §11.4 执行序推进

**基线**：
- `specs/001-whcode-harness/source-whcode-taskbook-v3.md`（《WHCode 技术任务书 v3.0》，2026-10-20，只读）；
- `specs/001-whcode-harness/source-whcode-taskbook-v3-rev-2026-11-30.md`（v3.1，TB-01—TB-05，DuckDB 2.0.1、
  数据库工具链零 Python、CodeQL Rust、零 unsafe）；
- `specs/001-whcode-harness/source-whcode-taskbook-v4-zcode40-alignment.md`（v4，TB-06—TB-13，ZCode
  `v4.0.0`／`a4b44451`）；
- `specs/001-whcode-harness/source-whcode-taskbook-v5-003-execution.md`（003 执行任务书 v5；
  **未入档**：2026-12-10 核验该路径不存在，相关条款不参与判定，登记为缺口）；
- 本文件（v6）只覆盖 TB-15—TB-20 直接涉及的条款，并在 §11 并入 v4 的遗留范围；未覆盖范围仍以
  v3／v3.1／v4 与 `spec.md` 为准。冲突时，就本文件覆盖范围以本文件为准。

**依据**：用户 2026-12-08 指令（把 zcode 源代码更新到最新，刷新 zcode 对齐任务书，撰写新的
zcode 4.2.0 对齐任务书）；ADR-105—ADR-108、ADR-110；ADR-123；`local/zcode-src` commit
`82a618d4`。

## 0. 摘要

| 条目 | 主题 | 目标 | 对应 FR／任务／Check |
|---|---|---|---|
| TB-15 | 基线 4.2.0 与四态重判 | 基线改 4.2.0 commit；已对齐面按增量降为部分；补差距登记 | FR-830／T460／Check 532 |
| TB-16 | V4 投影与摘要状态栏增量 | 批次计数、最近修改轮次、摘要四类胶囊 | FR-831—832／T461—462／Check 533—534 |
| TB-17 | Composer／会话区增量 | 附件上限 10、编辑态、轮次导航、工作区与 Git 区域、worktree 与设备管理、远程项目五态 | FR-833—837／T463—467／Check 535—539 |
| TB-18 | 供应商与模型选择增量 | Gemini 4、GLM-5.4、MiniMax M4、TokenHub、API Key 输入、思考档位、子代理模型覆盖 | FR-838—840／T468—470／Check 540—542 |
| TB-19 | 能力面增量与边界 | 技能诊断、Hook 提示、浏览器扩展与预览边界、分享、反馈脱敏、桌面能力、远控、i18n、自动化主视图 | FR-841—849／T471—479／Check 543—551 |
| TB-20 | 横向要求沿用 | 并发优先、Rust-only、零 unsafe、复核重写、证据纪律 | 无新 FR／无新任务／无新 Check |

> 说明：TB-15—TB-19 是对齐立项；TB-20 不新增编号，要求全部后续实施批次继续满足既有的
> 横向约束，以任务书 v4 §6—§8 与 AGENTS.md 为准。

## 1. 事实基线（0 信任核验，2026-12-08）

| 事实 | 取值 | 证据 | 状态 |
|---|---|---|---|
| ZCode 版本 | `4.2.0`（取自 `package.json`） | `grep '"version"' local/zcode-src/package.json` | 已核验 |
| ZCode 提交 | `82a618d43999f50b22115cfba5d602ec2c6b9e8b`（2026-12-07 19:13:48 +0800，`chore: sync ZCode source v4.2.0`） | `git -C local/zcode-src log -1 --format=%H%n%ad%n%s` | 已核验 |
| ZCode 标签 | 无 4.2.0 标签；本地克隆 tag 只到 `v4.0.0` | `git -C local/zcode-src tag --list 'v4*'` | 已核验 |
| 上游 delta | `a4b44451..82a618d4`：1315 个文件、+137744／−14719 行 | `git -C local/zcode-src diff --shortstat a4b4445141eb7d3b3e99eada9292775383bfc44e..82a618d43999f50b22115cfba5d602ec2c6b9e8b` | 已核验 |
| docs 目录 | 161 个文件变动（13 新增、148 修改、0 删除） | `git -C local/zcode-src diff --name-status a4b44451..82a618d4 -- docs/` | 已核验 |
| 包目录变动文件数 | `packages/ui` 254、`packages/desktop` 319、`packages/services` 70、`packages/shared` 59、`packages/zcode-server-cli` 7、`packages/web` 6 | `git -C local/zcode-src diff --name-only a4b44451..82a618d4 -- packages/<pkg> \| wc -l` | 已核验 |
| 桌面更新签名 | `scripts/windows-runtime-host/update-signature.cpp` 新增 235 行 | `git -C local/zcode-src diff --numstat a4b44451..82a618d4 -- scripts/windows-runtime-host/update-signature.cpp` | 已核验 |
| 本地克隆状态 | 已 fetch 并 `merge --ff-only` 到 `82a618d4`；旧基线 `a4b44451` 为 v4.2.0 提交的父提交 | `git -C local/zcode-src merge-base --is-ancestor a4b4445141eb7d3b3e99eada9292775383bfc44e 82a618d43999f50b22115cfba5d602ec2c6b9e8b` | 已核验 |
| WHCode 账本 | 207 条 FR、459 条任务、531 项 Check | `specs/001-whcode-harness/checklist.md` 缺口说明、`tasks.md` | 已核验 |
| 旧基线 | ZCode `v4.0.0`／`a4b44451`（ADR-105、任务书 v4） | `git -C local/zcode-src rev-list -n1 v4.0.0` | 已核验 |
| 4.2.0 增量证据文档 | `docs/v4-refactor/02-projection.md`、`10-protocol-spec.md`、`14-sessions-index.md`、`16-timeline-authority-plan.md`、`m5-composer-parity.md`；`docs/ui/**` 10 篇；`docs/git/worktree.md`、`docs/remote/**`、`docs/builtin-provider-maintenance/**`、`docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md`、`docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md`、`docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md`、`docs/specs/workspace-hook-trust.md`、`docs/workspace-hook-trust-user-guide.md`、`docs/browser-use/**`、`docs/conversation-share-v1.md`、`docs/feedback-simplified-flow.md`、`docs/desktop/**`、`docs/web-remote-control/**`、`docs/i18n/ui-locales.md`、`docs/automations-main-window-drag-region.md` | 逐文件 `test -f local/zcode-src/<path>` | 已核验 |

**未取得**：

- ZCode 4.2.0 无 git tag，基线只能以 commit 固定；版本号取自 `package.json`，两者的一致性
  无上游发布记录佐证，标 `[待验证]`；
- 无 4.2.0 的原生运行截图与性能数据（本机未安装 4.2.0 原生运行对照），UI 增量只按文档与源码
  结构证据判定，标 `[待验证]`；
- WHCode 对 4.2 增量面的面级矩阵（待 FR-830 产出）与逐面对账未做；
- `docs/desktop/open-file-with-zcode.md` 写附件上限 8，与 `docs/v4-refactor/m5-composer-parity.md`
  的 10 存在口径差，标 `[待验证]`；
- 4.2.0 部分面依赖其云服务、账户或 Coding Plan，WHCode 无服务端兼容证据，相关能力按可选、
  默认关闭、可撤销登记。

以上在取得前标 `[待验证]` 或写“未取得”，不得写成已交付（AGENTS.md §5）。

## 2. TB-15：基线 4.2.0 与四态重判

### 2.1 规范性要求

1. **基线改判**：ZCode 4.2.0 对齐以 `82a618d4` 为唯一源码基线；无 tag 时基线以 commit 固定，
   版本号取自 `package.json`。旧基线 `a4b44451`（v4.0.0）降为历史证据。
2. **四态重判规则**：ADR-105 矩阵中登记为 `已对齐` 的面，凡落在 4.2.0 增量内（增量证据见 §3—§8
   所列路径），必须降为 `部分` 并在目标列给出 FR；不得沿用旧结论。落在增量外且行为不变的
   面维持原状态。`缺` 行必须有目标 FR；`有意差异` 行必须写理由、代价、承担者、复审触发。
3. **增量清单**：以 §1 事实基线的 delta 命令输出与下列文档为增量依据：`docs/v4-refactor/02-projection.md`
   （`latestFileChanges`、`completedActivityCount`、`activityAvatarDismissed`）、
   `10-protocol-spec.md`（`control.activeWorks` 的 `sourceCommandId`／`clientId`；`editUserQuery`
   新增 `replacementKind`）、`14-sessions-index.md`（`SessionSummary.activeInputClientId`）、
   `16-timeline-authority-plan.md`（旧恢复规则收窄为 R-17）、`m5-composer-parity.md`（附件上限
   8→10）。
4. **矩阵产物**：面级矩阵基线头写入 `82a618d4` 与 `package.json` 版本号；矩阵契约测试校验基线与
   状态列；未落地前按域级判定，不宣称全量完成。
5. **版本漂移**：上游 `HEAD` 不等于 `82a618d4` 即复审；不自动跟随 4.3。
6. **证据**：每条“已对齐”必须在 `tasks.md`／`checklist.md` 有任务与 Check；找不到即降为“部分”。

### 2.2 验收判据

- [ ] 矩阵头写明基线 commit `82a618d4`、版本 `4.2.0`、无 tag 事实与核验命令。
- [ ] 每个落在增量内的原“已对齐”面均已降为“部分”并带目标 FR；无沿用旧结论的行。
- [ ] 增量面与目标 FR 一一对应；`traceability`／`counts`／`coherence --phase pre` 通过。
- [ ] 未登记差距为零；`缺` 行均有 FR；`有意差异` 行均有理由与复审触发。

### 2.3 正负和解

- **正面**：目标与判据明确；旧结论不冒充新结论；研究、实现、验收共用同一套编号。
- **负面**：重判工作量大；维护成本高；上游每版都要复审。承担者是研究工作包与前端工作包。
- **和解**：增量面先行、逐面关闭；矩阵头内置复核命令，漂移即触发，不追求一次性全量。

### 2.4 三重时间

- **过去来源**：ADR-105 的 4.0 基线与四态矩阵；任务书 v4 TB-06。
- **现在证据**：`local/zcode-src` 的 `82a618d4`、`package.json`、delta 命令输出、§1 全部核验行。
- **将来失效条件**：上游出现 `v4.3` 标签或 `HEAD` 前移；WHCode 前端架构变化；矩阵契约测试
  要求变化。

### 2.5 复审触发（绑定命令）

1. `git -C local/zcode-src log -1 --format=%H` 不等于 `82a618d43999f50b22115cfba5d602ec2c6b9e8b` ⇒ 复审。
2. `git -C local/zcode-src diff --name-status a4b44451..82a618d4 -- docs/` 输出的 docs 变动数
   与基线记录不符 ⇒ 复核增量清单。
3. 矩阵出现未登记差距或沿用旧“已对齐”结论 ⇒ 该批不得勾 Check。

## 3. TB-16：V4 投影与摘要状态栏增量

### 3.1 规范性要求

1. **Activity 当前批次计数**：`completedActivityCount` 为当前批次独立 child／Workflow 成功数，
   复用 `activityAvatarDismissed` 排除历史；空轮保留，首次新活动开始才切换；第 101 个结束
   child 的状态更新即使未改变最近 100 条预览也发布计数；候选拒绝或抛错时索引与计数同事务回滚
   （`docs/v4-refactor/02-projection.md`）。WHCode 投影层以事件表为事实源实现同一语义，UI 合并
   本批 Bash 成功与失败显示已结束数，停止只在详情。
2. **最近有修改轮次**：`latestFileChanges` 为 additive、可缺席的 snapshot/state patch 字段，值为
   最近有文件修改轮次（`docs/v4-refactor/02-projection.md`）；WHCode 摘要 Changes 只读该轮次，
   不得回退到全量文件列表推导。
3. **时间线恢复收窄**：`timeline/model_change` 旧恢复规则在普通会话已由 R-17 收窄：以各轮提交
   快照为准，缺快照才消费旧 part；配置记录不能推翻已知的轮次模型
   （`docs/v4-refactor/16-timeline-authority-plan.md`）。
4. **工作来源身份**：`control.activeWorks` 带 `sourceCommandId`（启动该工作的输入 commandId，
   queue／runtime／transcript 全程不换）与 `clientId`（仅 primaryTurn 写入，供 sessions-index
   派生 `activeInputClientId`）（`docs/v4-refactor/10-protocol-spec.md`）。WHCode 摘要判等纳入
   该字段，执行结束后缺席。
5. **摘要四类胶囊**：摘要面板固定顺序 Goal → Todo → Changes → 后台活动（`docs/ui/chat-summary-panel.md`，
   ST01—ST12 场景表）；Changes 只读最近有修改轮次，Git 区域独立。
6. **编辑回填**：`editUserQuery` 新增 `replacementKind`（`docs/v4-refactor/10-protocol-spec.md`），
   编辑态恢复按该字段裁决回填范围。

### 3.2 验收判据

- [ ] Activity 计数：100→101 边界发布、回滚同事务、空轮不切换、dismissed 排除历史有契约测试。
- [ ] `latestFileChanges` 缺席时 Changes 区行为有明确空态；不推导全量文件列表。
- [ ] R-17：有轮次快照时以快照为准，缺快照才消费旧 part，配置记录不推翻轮次模型，有测试。
- [ ] `activeInputClientId` 参与摘要判等；执行中在场、结束后缺席有测试。
- [ ] 摘要四类胶囊顺序与 ST01—ST12 场景一致；Web 结构断言与 GUI 收口状态如实登记。
- [ ] `editUserQuery.replacementKind` 各取值的回填行为有测试。

### 3.3 正负和解

- **正面**：状态来源单一，计数与轮次语义可判定；摘要面板信息结构稳定。
- **负面**：投影层转换增加复杂度；GUI 与 Web 的摘要形态需分别实现；计数回滚语义要求高。
  承担者是前端与 store 工作包。
- **和解**：先按文档逐字段实现并登记测试；未完成端按“部分”登记，不单端领先。

### 3.4 三重时间

- **过去来源**：任务书 v4 TB-07 的 V4 投影试点（T440）；`docs/v4-refactor/01-topology.md`—`06-ui.md`。
- **现在证据**：`docs/v4-refactor/02-projection.md`、`10-protocol-spec.md`、`14-sessions-index.md`、
  `16-timeline-authority-plan.md`、`docs/ui/chat-summary-panel.md`。
- **将来失效条件**：上游改变 Activity 计数或 R-17 语义；WHCode 事件 schema 迁移。

### 3.5 复审触发

1. `docs/v4-refactor/02-projection.md`、`16-timeline-authority-plan.md`、`10-protocol-spec.md` 变更 ⇒ 复审。
2. Activity 计数或摘要契约测试失败 ⇒ 阻断合入。
3. 摘要面板出现未登记形态 ⇒ 该批不得勾 Check。

## 4. TB-17：Composer 与会话区增量

### 4.1 规范性要求

1. **附件上限 10**：`MAX_CHAT_ATTACHMENTS` 由 8 升为 10（`docs/v4-refactor/m5-composer-parity.md`）；
   上传并发上限 2，进度单调，commit 前最高 99%，成功后显示 100% 约 300ms（`docs/ui/chat-file-attachments.md`）。
2. **附件落点与读取**：预览落右侧面板 tab／手机弹窗（`docs/ui/chat-file-attachments.md`）；PDF 超过
   10 页转引用文字分页读取；`.ts`／`.mts`／`.cts` 的 MIME 归一；历史附件请求前重新 artifact 化，
   源文件失效时保留明确不可用的 source 文本，禁止按 UTF-8 解码。
3. **编辑态**：编辑状态条齐备；`workspaceMode=rewind` 同时重置文件；冲突时不改文件、不改对话
   （`docs/ui/composer-edit-mode.md`）。
4. **轮次导航**：轮次导航 rail，800px 阈值，`prefers-reduced-motion` 下降级
   （`docs/ui/conversation-turn-navigator.md`）。
5. **纯文本用户消息**：V4 user row 纯文本／附件；`actions.canEdit` 由 CLI 投影裁决
   （`docs/ui/user-message-plain-text.md`）。
6. **预览读取来源**：`PreviewPaneReadSource` 注入；文本文件 512KB 上限，超过只显示前部分并在顶栏
   给警告横条；UI 常量与 service 上限一致（`docs/ui/preview-pane.md`）。
7. **工作区与 Git 区域**：Changes 浮层与独立 Git 区域分离
   （`docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md`）。
8. **worktree 与设备管理**：worktree 只是会话 cwd；设置页按设备管理（查看／打开／异步删除）；
   远程项目行为相同（`docs/git/worktree.md`）。
9. **远程项目五态**：项目行五态图标与自动恢复次数展示（`docs/remote/project-first-remote-navigation-spec.md`）。
10. **数据同步互斥**：`builtInModelInheritParent` 与具体模型覆盖互斥，随条目推送
    （`docs/remote/data-sync.md`）。

### 4.2 验收判据

- [ ] 附件上限 10、上传并发 2、进度单调与 oversized 内联图拒发保留草稿有测试。
- [ ] PDF 超 10 页转引用文字；`.ts`／`.mts`／`.cts` MIME 归一；失效源保留不可用提示，无 UTF-8 解码。
- [ ] 编辑态状态条、`workspaceMode=rewind` 文件重置、冲突不改文件不改对话有测试。
- [ ] 轮次导航 800px 阈值与 reduced-motion 降级有结构断言或人工四项显式登记。
- [ ] `canEdit` 裁决不在 UI 层自行推导；预览 512KB 边界与警告横条有测试。
- [ ] 设置页设备管理与 worktree 为 cwd 的行为一致；远程项目五态图标与恢复次数展示登记。

### 4.3 正负和解

- **正面**：Composer 行为与 4.2 同构；附件读取边界明确；冲突处理可预期。
- **负面**：附件与预览路径的面变大；原生端对弹窗落点与 rail 需等价实现；冲突语义需与事件
  模型对齐。承担者是前端与 store 工作包。
- **和解**：逐条按文档实现并登记；冲突与失败路径显式测试；未完成端如实登记“部分”。

### 4.4 三重时间

- **过去来源**：任务书 v4 TB-08 的 Composer 与预览面；ADR-027 的预算约束。
- **现在证据**：`docs/v4-refactor/m5-composer-parity.md`、`docs/ui/chat-file-attachments.md`、
  `composer-edit-mode.md`、`conversation-turn-navigator.md`、`user-message-plain-text.md`、
  `preview-pane.md`、`workspace-header-structure.md`、`task-file-change-summary.md`、`docs/git/worktree.md`、
  `docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md`。
- **将来失效条件**：上游改变附件协议或导航阈值；WHCode 前端预算或事件 schema 变化。

### 4.5 复审触发

1. 上述文档任一变更 ⇒ 复审对应实现。
2. 附件上限、预览上限或导航阈值的常量与文档不符 ⇒ 阻断。
3. Web 预算或 GUI 探针失败 ⇒ 复审布局实现。

## 5. TB-18：供应商与模型选择增量

### 5.1 规范性要求

1. **Gemini 4**：新增 `google-interactions`／`google-generative-ai` 两种 `api.type`，内置只放
   Gemini 4（`docs/builtin-provider-maintenance/gemini-4.md`）。
2. **GLM-5.4**：revision 49 起上下文 500000（`docs/builtin-provider-maintenance/glm-5-4.md`）。
3. **MiniMax M4**：revision 52（`docs/builtin-provider-maintenance/minimax-m4.md`）。
4. **TokenHub**：作为聚合入口（中国站／国际站）（`docs/builtin-provider-maintenance/tokenhub-aggregator.md`）。
5. **API Key 输入**：`min-h-9` 而非固定高度，Windows 125% 缩放下下划线可见
   （`docs/settings-model-provider-api-key-input.md`）。
6. **思考档位**：Think 离散滑杆、空档位提示、新建任务补档（`docs/composer-model-thinking.md`）。
7. **子代理内置模型覆盖**：内置 general-purpose／Explore 三态（默认／跟随主模型／具体模型）；
   Coding Plan 下 GLM-5.4／5.3 默认切 GLM-5.3-Flash（`docs/subagents-built-in-model-overrides.md`）。
8. **子代理运行态**：`parked` 复用 `running` 加可选字段；`lost` 有判据；上一代 runtime 遗留
   不算 running（`docs/subagent-session-directory.md`）。
9. **覆盖互斥**：`builtInModelInheritParent` 与具体模型覆盖互斥，随条目推送
   （`docs/remote/data-sync.md`）。

### 5.2 验收判据

- [ ] 四种供应商条目、revision 与上下文参数有契约测试；内置目录只放批准项。
- [ ] API Key 输入在 125% 缩放下可见（结构断言或人工四项显式登记）；思考档位离散取值与空档提示有测试。
- [ ] 子代理三态、Coding Plan 默认切换、`parked`／`lost` 判据有测试。
- [ ] 内置模型继承与覆盖互斥、推送同步有测试；凭据不入库、不进日志与事件。

### 5.3 正负和解

- **正面**：模型与供应商面覆盖 4.2 内置目录；凭据边界清晰。
- **负面**：内置目录随上游 revision 变动；三态模型覆盖增加配置复杂度；资源与安全审查面扩大。
  承担者是模型服务工作包与安全工作包。
- **和解**：目录数据以文档为单一事实源并登记 revision；覆盖互斥由契约强制；冲突项登记不排期。

### 5.4 三重时间

- **过去来源**：任务书 v4 TB-09 的供应商与子代理面（FR-823—825）。
- **现在证据**：`docs/builtin-provider-maintenance/**`、`docs/settings-model-provider-api-key-input.md`、
  `docs/composer-model-thinking.md`、`docs/subagents-built-in-model-overrides.md`、
  `docs/subagent-session-directory.md`、`docs/remote/data-sync.md`。
- **将来失效条件**：上游新增供应商或 revision 再次变动；Coding Plan 语义变化；凭据策略变化。

### 5.5 复审触发

1. `docs/builtin-provider-maintenance/**` 变更 ⇒ 复审内置目录与 revision。
2. 子代理运行态或覆盖互斥测试失败 ⇒ 阻断。
3. 凭据出现在日志或事件 ⇒ 按 AGENTS.md §5.2 处置并复审。

## 6. TB-19：能力面增量与边界

### 6.1 规范性要求

1. **技能实时目录分级诊断**：扫描失败分级（根级／条目级）、`skill_scan_failed`、chokidar 补丁
   （`docs/skills-live-catalog.md`）。
2. **Hook 未绑定脚本提示**：`workspaceHook.scriptUnbound` 只说明不改信任状态
   （`docs/specs/workspace-hook-trust.md`、`docs/workspace-hook-trust-user-guide.md`）。
3. **浏览器扩展后端**：Chrome／Edge 扩展 `backend type: "extension"`，回环
   `ws://127.0.0.1:4782x/zcode-browser-bridge/v1`（`docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`）。
4. **本机 HTML 预览边界**：`file://` HTML 转 `zcode-html://`；UNC 与网络共享拒绝；非 HTML 本机
   文件转文件预览（`docs/browser-use/local-html-preview.md`）。
5. **会话分享降级**：非阻断 warning 两类分组、最多 5 条、二次确认与附件签名 URL 过期告知
   （`docs/conversation-share-v1.md`）。
6. **反馈脱敏**：反馈带当前会话模型；拿不到写“未上报”与原因；token 计数白名单
   `isTokenCountKeyName`，任意 `*_tokens` 不得白名单
   （`docs/feedback-simplified-flow.md`、`docs/desktop/log-export-retention.md`、
   `docs/feedback-log-export-alignment.md`）。
7. **桌面能力**：系统文件关联只登记备选程序，附件进最近聚焦主窗口输入框，上限 8（4.2 文档仍写 8，
   与附件上限 10 存在口径差，标 `[待验证]`，`docs/desktop/open-file-with-zcode.md`）；迁移中断
   契约、启动路径为唯一切换提交点、坏库移开需确认
   （`docs/desktop/configurable-data-directory.md`）；Windows 更新签名校验（新增
   `scripts/windows-runtime-host/update-signature.cpp` 与 `docs/desktop/windows-update-install-handoff.md`）。
8. **移动远控**：`remote-projects.updateHost` 契约与 `canUpdateServer`；ZBot 派发的执行不推送，
   消费 `activeInputClientId`（`docs/web-remote-control/mobile-remote-host-update.md`、
   `docs/web-remote-control/mobile-event-push.md`）。
9. **i18n 语言集收敛**：10 个语言（zh-CN／en-US／ja-JP／ko-KR／es-ES／pt-BR／ru-RU／id-ID／hi-IN／
   tr-TR），阿拉伯语暂不提供（`docs/i18n/ui-locales.md`）。
10. **自动化主视图**：48px 顶栏、自绘窗控、侧栏收起安全区（`docs/automations-main-window-drag-region.md`）。
11. **Coding Plan 边界**：海外 Coding Plan 加油包首期边界与地区开关
    （`docs/coding-plan/overseas-credits-pack-prototype.md`）。
12. **处置规则**：与铁律冲突的登记“有意差异”或“登记不排期”；其余在原有基础上新增，不另起产品
    （任务书 v4 §5.1 规则延续）。

### 6.2 验收判据

- [ ] 技能扫描分级、`skill_scan_failed`、chokidar 等价行为有测试或显式登记缺口。
- [ ] Hook 未绑定提示不改变信任状态，有测试。
- [ ] 扩展 backend 仅回环监听；UNC／网络共享拒绝；非 HTML 转文件预览，有测试。
- [ ] 分享 warning 分组上限 5、二次确认、签名 URL 过期告知有测试。
- [ ] 反馈拿不到模型时写“未上报”与原因；`*_tokens` 白名单零命中，有测试。
- [ ] 文件关联上限口径差标 `[待验证]`；迁移中断契约与坏库确认有测试；更新签名校验有测试。
- [ ] 远控 `canUpdateServer`、ZBot 执行不推送有测试；十套语言目录同步、阿拉伯语不伪装已提供。
- [ ] 自动化主视图顶栏与自绘窗控、安全区有结构断言或人工四项显式登记。

### 6.3 正负和解

- **正面**：能力与边界与 4.2 文档同构；安全面与脱敏规则可执行。
- **负面**：能力面宽、审查成本高；远控与更新签名涉及系统级权限；口径差需持续跟踪。承担者
  是各能力工作包与安全工作包。
- **和解**：默认关闭、可选、可撤销；冲突项登记不排期；口径差标 `[待验证]` 并绑定复核命令。

### 6.4 三重时间

- **过去来源**：任务书 v4 TB-09（FR-818—825）；ADR-112／113／114 的设备、反馈、Hook 面。
- **现在证据**：本节所列 `docs/**` 路径；AGENTS.md 的凭据与脱敏规则。
- **将来失效条件**：上游改变能力语义或安全模型；WHCode 资源或安全预算修订；远控需求变化。

### 6.5 复审触发

1. 本节任一文档变更 ⇒ 复审对应能力与边界。
2. 脱敏白名单出现 `*_tokens` 命中或凭据进入日志 ⇒ 按 AGENTS.md §5.2 处置并阻断。
3. 远控或文件关联涉及非回环监听或非备选程序登记 ⇒ 先复审 ADR-105 有意差异表。

## 7. TB-20：横向要求沿用

1. **并发优先**：独立工作默认并行，受全局有界执行器约束；CPU 线程池默认
   `min(可用核数, 8)`，I/O 并发上限显式；禁止无界 `spawn`、每会话常驻线程与无界队列（ADR-106／
   NFR-223）。详见任务书 v4 §6 与 `docs/guides/performance-and-concurrency.md`。
2. **工具链 Rust-only**：构建、测试、门禁、诊断、清理、打包、发布、审计工具一律 Rust；仓库内
   不得有被执行的 Python（ADR-107／NFR-225）。详见任务书 v4 §8 与
   `docs/guides/rust-toolchain-policy.md`。
3. **零 unsafe**：自有 crate 的普通 Rust 禁止 `unsafe`（含 build.rs、测试与示例），
   `workspace.lints.rust.unsafe_code = "forbid"`；汇编仅按 ADR-015 例外（NFR-215）。
4. **既有复核与重写**：17 个成员 crate＋`tests` 全量复核，四级结论与回退路径按 ADR-108。
5. **证据纪律**：CI 未实际运行即登记缺口，不以本地绿冒充通过（ADR-037）；4.2.0 无 tag 时
   以 commit 为基线；未取得的事实写“未取得”或标 `[待验证]`。
6. **知难行易与标准研读**：开工前任务认知卡与相关标准化文献研读落盘（AGENTS.md §10）。

本批不新增编号，实施批次以 v4 §6—§8 与上述条款为验收依据。

## 8. 交付映射

| FR | 任务 | Check | 主题 |
|---|---|---|---|
| FR-830 | T460 | 532 | 基线 4.2.0 与四态重判 |
| FR-831 | T461 | 533 | V4 投影与摘要状态栏增量 |
| FR-832 | T462 | 534 | 会话摘要四类胶囊 |
| FR-833 | T463 | 535 | Composer 附件与编辑态 |
| FR-834 | T464 | 536 | 轮次导航与用户消息纯文本／编辑 |
| FR-835 | T465 | 537 | 工作区顶栏、Changes 浮层与 Git 区域 |
| FR-836 | T466 | 538 | worktree 任务与设置页按设备管理 |
| FR-837 | T467 | 539 | 远程项目导航五态与自动恢复 |
| FR-838 | T468 | 540 | 供应商扩展（Gemini 4、GLM-5.4、MiniMax M4、TokenHub） |
| FR-839 | T469 | 541 | API Key 输入与思考档位 UI |
| FR-840 | T470 | 542 | 子代理内置模型覆盖与运行态 |
| FR-841 | T471 | 543 | 技能实时目录分级诊断与裸引用提醒 |
| FR-842 | T472 | 544 | Hook 未绑定脚本提示 |
| FR-843 | T473 | 545 | 浏览器扩展后端与本机 HTML 预览边界 |
| FR-844 | T474 | 546 | 会话分享降级分组与二次确认 |
| FR-845 | T475 | 547 | 反馈当前模型上报与日志脱敏计数白名单 |
| FR-846 | T476 | 548 | 桌面文件关联、数据目录迁移、更新签名 |
| FR-847 | T477 | 549 | 移动远控一键更新与事件推送 |
| FR-848 | T478 | 550 | i18n 语言集收敛 |
| FR-849 | T479 | 551 | 自动化主视图顶栏与安全区 |

TB-20 无新 FR／无新任务／无新 Check，沿用既有编号与约束。

## 9. 完成定义

本任务书覆盖的立项完成，需同时满足：

1. 对应 FR 在 `spec.md` 在档，任务在 `tasks.md` 可勾选，Check 在 `checklist.md` 可判定；
2. 4.2 增量面必须有行为与结构证据（契约测试、结构断言或人工四项显式登记）；文档只作证据不作
   结论；
3. 基线以 commit `82a618d4` 固定，版本号取自 `package.json`；无 tag 事实写入矩阵头；
4. 矩阵无未登记差距；原“已对齐”面在增量处已降为“部分”并带目标 FR；`traceability`／
   `counts`／`coherence --phase pre` 通过；
5. fmt／clippy／test 全绿；新增行为有正向与失败路径测试；零 unsafe、有界性与资源释放测试；
6. 前端批次有预算审计；并发批次有设计档案与测量；工具链批次有等价性证据；
7. CI 证据回填；未取得项标缺口，不以本地绿冒充通过（ADR-037）；
8. 4.2.0 无 tag、无原生运行截图与性能数据、面级矩阵未做等事实保持“未取得／`[待验证]`”标注，
   不得写成已交付；
9. CHANGELOG、AGENTS、README、quickstart 受影响者同步；
10. ADR-105—108、ADR-110、ADR-123 的已知限制与复审触发未被违反；
11. 知难行易任务认知卡与标准研读记录在批次开工前落盘（AGENTS.md §10）。

## 10. 非目标

- 不复制 ZCode 的 TypeScript／Electron 实现、品牌资产与文案；
- 不引入浏览器套壳 GUI（WebView／WebView2、CEF、Tauri／wry、Electron／NW.js，ADR-026）；
- 不强制账户、联网或云服务（NFR-218）；远控与分享只做可选、默认关闭、可撤销的等价能力；
- 不改变 Windows 11 amd64 验收目标与平台范围（ADR-013）；
- 不以“对齐”为由放宽资源、安全、零 unsafe 与分层约束；
- 不承诺 4.3 及以上版本或未登记的上游能力；
- 不承诺 ZCode 服务端行为兼容。

## 11. 合并修订（2026-12-10）：v4 遗留范围并入

### 11.1 合并规则

1. **单一执行本**：v4 与 v6 面向同一目标（ZCode 功能与 UI 1:1 对齐），v6 以 4.2.0 为基线并已继承
   v4 的横向要求。自本修订起，v4 只作历史与证据引用，其未收口范围并入本文件执行；两本不再并行
   排期。
2. **编号沿用**：v4 遗留项沿用既有编号（FR-816／FR-817／FR-828、T445／T446／T457、
   Check 517／518／529），不为合并重复建号。确需新增时从 FR-850／T481／Check 553 起编，并按
   台账四声明（FR／任务／Check／计数）同步；未同步不得提交。
3. **状态口径**：`tasks.md` 勾选与 `checklist.md` 的 Check 分开计分，不以任务勾选代替 Check 取证；
   `[missing]` 只有两种出口——实施后取证，或按 ADR-105 登记“有意差异／登记不排期”（写理由、代价、
   承担者、复审触发）。两种都不做而保持 `missing`，该批不得勾选、不得宣称完成。
4. **证据纪律**：CI 未实际运行即登记缺口（ADR-037）；本地绿只作复现证据。

### 11.2 账面状态（2026-12-10 核验）

| 任务书 | 基线 | 任务 | Check | 剩余 |
|---|---|---|---|---|
| v4（ZCode 4.0） | `v4.0.0`／`a4b44451` | 20／20（T438—T457） | 17／20 | Check 517、518、529 |
| v6（ZCode 4.2.0） | commit `82a618d4`，版本 4.2.0（无 tag） | 3／20（T460、T472、T475） | 3／20（Check 532、544、547） | 17 任务、17 Check |

v6 已部分实现但未勾选：T461、T462、T463、T464、T465、T466、T467、T470。
v6 未开工：T468、T469、T471、T473、T474、T476、T477、T478、T479。

### 11.3 v4 遗留项与关闭路径

| Check | 范围 | 剩余工作 | 关闭路径 |
|---|---|---|---|
| 517（FR-816／T445） | 设置与个性化 | 配额面板无供应商数据源；上下文窗口徽标缺模型档案字段；插件市场未排期；双端设置页同语义 | 有数据源的三项按缺口登记“未取得”；插件市场与双端差异转入矩阵“有意差异”行并写复审触发；其余设置项已有取证 |
| 518（FR-817／T446） | 预览、文件与 diff | mermaid 图形语法未实现（不引入渲染库）；应用内图片渲染改为系统打开 | mermaid 登记“有意差异”（供应链面与预算理由）；其余预览、折叠、脱敏已取证 |
| 529（FR-828／T457） | 工具链 Rust-only | 仍有 Python 脚本与工作流安装／调用；`toolchain-no-python` 有登记缺口 | 逐批迁移到 `whcode-xtask`，每批留旧／新输出与退出码对照；迁移完成且契约无缺口后取证 |

### 11.4 合并后执行序

1. **P0 在途收口**：T468 供应商扩展（Gemini 思考签名已实现，补目录、默认策略与验收）。
2. **P1 v4 遗留**：Check 529（Rust-only 收尾）→ Check 517／518（实施或转有意差异登记）。
3. **P2 TB-16**：T461（投影与会话摘要字段）→ T462（摘要四类胶囊）。
4. **P3 TB-17**：T463 → T464 → T465 → T466 → T467。
5. **P4 TB-18**：T469 → T470（T468 已在 P0）。
6. **P5 TB-19**：T471 → T473 → T474 → T476 → T477 → T478 → T479；T472／T475 已勾选，
   后续批次保持回归。

顺序理由：在途批次先收口，避免半成品跨批次漂移；v4 遗留含仓库级硬约束（Rust-only），先于
新能力面；TB-16 的字段是 TB-17 与摘要面的输入，先字段后界面；TB-19 多项依赖桌面与远控能力，
放在最后。

### 11.5 批次边界与回退

- 每批独立提交，可单独回退；提交信息写“为什么”，正文列出取证命令与缺口。
- 每批收口跑 fmt／clippy／test 与相关门禁（`counts`、`traceability`、`coherence --phase pre`、
  前台批次加 `frontend-budget`）；新增行为必须有正向与失败路径测试。
- 未与 `tasks.md`／`checklist.md` 同步的代码不得勾 Check；未取得证据写“未取得／阻塞”。

### 11.6 复核命令

```text
git -C local/zcode-src log -1 --format=%H
grep -n "^- \[[ x]\] T4" specs/001-whcode-harness/tasks.md
grep -n "^- \[[ x]\] Check 5" specs/001-whcode-harness/checklist.md
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre
```
