# 面级规格卡（A—D）

- 依据：`docs/matrices/ui-surface-registry.toml`（2026-12-22 盘点时的 123 面）、`docs/matrices/zcode4-ui-parity.md`、ZCode `82a618d4`。
- 卡片由登记表机械展开（123 面盘点快照）；处置建议按 D-004-01／D-004-04 与逐面批准规则给出，未批准前不得实施。
- 2026-12-26 补入的 20 个上游独立 UI 面以 `inventory/disposition-proposal.md` 的补入行为准，规格卡随 P2 实施补；
  四端状态与处置以登记表与矩阵为唯一事实源，本卡片不回填。
- 四端顺序：CUI／TUI／GUI／Web。上游证据已逐条核验；标 `[待验证路径]` 者在 4.2.0 克隆中未找到。

| 面 ID | 面 | 上游证据 | 四端 | 状态 | 缺什么 | 建议处置 | 目标 FR／批次 | 风险与待验证 |
|---|---|---|---|---|---|---|---|---|
| `z.A.000` | turn 循环与多轮工具编排 | `docs/architecture/message-flow.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-718—724；ZA-011 | 端状态待登记 |
| `z.A.001` | turn 头与投影行 | `docs/v4-refactor/02-projection.md` | 不适用／不适用／不适用／未登记 | 部分 | 端未登记 | 补齐（对齐） | 既有 FR-810／T439／Check 511；增量 FR-831／T461／Check 533；ZA-011 | 端状态待登记 |
| `z.A.002` | 中途投喂（steer） | `docs/ui/chat-message-queue.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-811／T440；增量 FR-833／T463；ZA-011 | 端状态待登记 |
| `z.A.003` | Goal 命令与继续 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-818／T447／Check 519；ZA-011 | 端状态待登记 |
| `z.A.004` | 压缩摘要 | `docs/ui/chat-summary-panel.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-755；ZA-011 | 端状态待登记 |
| `z.A.005` | Prompt Snapshot 与上下文组成 | `apps/zcode-cli/docs/design/v2/loop/prompt-snapshot.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-810／T439；ZA-011 | 缺批次 |
| `z.B.006` | 内建工具全家桶 | `apps/zcode-cli/docs/usage/04-tools.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-725—729；ZA-012 | 端状态待登记 |
| `z.B.007` | 工具调用卡 | `docs/ui/tool-display-rendering.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-743；ZA-012 | 端状态待登记 |
| `z.B.008` | 后台 Bash 与输出详情 | `docs/background-bash-output-details.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-814／T443／Check 515；增量 FR-832／T462／Check 534；设计档案 `docs/analysis/background-shell-tasks-design-2026-12-08.md`；ZA-012 | 端状态待登记 |
| `z.B.009` | 内联 diff 与 patch | `docs/ui/tool-inline-diff.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-817／T446／Check 518；ZA-012 | 端状态待登记 |
| `z.B.011` | 输出预算与截断 | `docs/mcp-tool-output-budget.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-757；ZA-012 | 端状态待登记 |
| `z.B.012` | deferred tool schema 与工具可达性 | `apps/zcode-cli/docs/design/v2/tools/tool-reachability.md`[待验证路径] | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-810／T439；ZA-012 | 上游证据待验证；缺批次 |
| `z.C.013` | 四态审批 broker | `packages/interaction/user-approval/src/index.ts`[待验证路径] | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-754；ZA-013 | 上游证据待验证；端状态待登记 |
| `z.C.014` | 工具级权限规则 | `docs/permission-project-approval.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-803；ZA-013 | 端状态待登记 |
| `z.C.015` | 审批卡与记住规则 | `docs/ui/confirm-dialog.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-745／T256；ZA-013 | 端状态待登记 |
| `z.C.016` | 权限模式（ask／plan／yolo） | `docs/ui/yolo-mode-confirmation.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-813／T442／Check 514；ZA-013 | 端状态待登记 |
| `z.C.017` | 工作区信任 | `docs/mcp-*`、`docs/plugin-*` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449；ZA-013 | 端状态待登记 |
| `z.C.018` | 图片输入与浏览器／CUA 设备面 | `docs/browser-use/*`、`docs/cua/*` | 不适用／不适用／不适用／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-824／T453／Check 525；ZA-013 | 端状态待登记 |
| `z.D.019` | 会话分叉 | `docs/v4-refactor/06-ui.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-769；ZA-014 | 端状态待登记 |
| `z.D.020` | 对话剪枝／回退 | `docs/file-summary-safe-rewind.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | 既有 FR-775；增量 FR-833／T463；ZA-014 | 端状态待登记 |
| `z.D.021` | 文件前像回滚 | `docs/chat/changes-tool-call-grouping.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-776；ZA-014 | 端状态待登记 |
| `z.D.022` | Goal 分叉状态 | `docs/chat/goal-session-fork-state.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | FR-818／T447；ZA-014 | 端状态待登记 |
| `z.D.111` | worktree 任务 | `docs/git/worktree.md` | 未登记／不适用／不适用／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-836／T466／Check 538；ZA-014 | 端状态待登记 |
