# 面级规格卡（E—J）

- 依据：`docs/matrices/ui-surface-registry.toml`（2026-12-22 盘点时的 123 面）、`docs/matrices/zcode4-ui-parity.md`、ZCode `82a618d4`。
- 卡片由登记表机械展开（123 面盘点快照）；处置建议按 D-004-01／D-004-04 与逐面批准规则给出，未批准前不得实施。
- 2026-12-26 补入的 20 个上游独立 UI 面以 `inventory/disposition-proposal.md` 的补入行为准，规格卡随 P2 实施补；
  四端状态与处置以登记表与矩阵为唯一事实源，本卡片不回填。
- 四端顺序：CUI／TUI／GUI／Web。上游证据已逐条核验；标 `[待验证路径]` 者在 4.2.0 克隆中未找到。

| 面 ID | 面 | 上游证据 | 四端 | 状态 | 缺什么 | 建议处置 | 目标 FR／批次 | 风险与待验证 |
|---|---|---|---|---|---|---|---|---|
| `z.E.023` | 上下文窗口徽标与缓存命中 | `docs/ui/model-provider-context-window-badge.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-816／T445／Check 517；ZA-015 | 缺批次 |
| `z.E.024` | 用量与配额面板 | `docs/coding-plan-context-usage.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-816／T445；ZA-015 | 端状态待登记 |
| `z.F.025` | 子代理派生 | `docs/agent-background-subagent-join.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-749；ZA-016 | 端状态待登记 |
| `z.F.026` | 后台子代理与 join | `docs/agent-background-subagent-join.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-819／T448／Check 520；ZA-016 | 端状态待登记 |
| `z.F.027` | 子代理 UI 徽标 | `docs/ui/subagents-*.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-819／T448；ZA-016 | 端状态待登记 |
| `z.F.028` | 并发上限与编排 | `docs/dynamic-workflow/concurrency.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-826／T455／Check 527；ZA-016 | 端状态待登记 |
| `z.G.029` | 计划模式软引导 | `docs/plan-mode-independent-state.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-774；ZA-017 | 端状态待登记 |
| `z.G.030` | 计划审批边界 | `docs/plan-mode-approval-boundary.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-818／T447；ZA-017 | 端状态待登记 |
| `z.G.031` | Goal 设置／替换／恢复 | `docs/v4-refactor/v4-goal-command-parity-plan.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-818／T447；ZA-017 | 端状态待登记 |
| `z.G.032` | Goal 验证分界与 todo 摘要 | `docs/chat/goal-verification-divider.md` | 未登记／未登记／不适用／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-818／T447；ZA-017 | 端状态待登记 |
| `z.H.033` | SKILL.md 与 frontmatter | `apps/zcode-cli/docs/usage/08-skills.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-791；ZA-018 | 端状态待登记 |
| `z.H.034` | 技能目录、slash 与 `$` mention | `docs/ui/conversation-skill-catalog-lifecycle.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449／Check 521；增量 FR-841／T471／Check 543；ZA-018 | 端状态待登记 |
| `z.H.035` | 技能锁与分发 | `skills-lock.json` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-820／T449（登记不排期，供应链风险）；ZA-018 | 缺批次 |
| `z.I.036` | stdio 与 HTTP 传输 | `docs/mcp-platform-boundary.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-736—738；ZA-019 | 端状态待登记 |
| `z.I.037` | 多服务器握手并行 | `docs/v4-refactor/05-transport-and-backpressure.md`[待验证握手并行证据] | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-826／T455／Check 527；ZA-019 | 上游证据待验证；端状态待登记 |
| `z.I.038` | resources 与 instructions | `docs/mcp-apps-resource-mime-spec.md` | 未登记／未登记／未登记／未登记 | 已对齐 | 端未登记 | 保持并回归 | 既有 FR-785；ZA-019 | 端状态待登记 |
| `z.I.039` | OAuth | `docs/mcp-oauth-client-auth.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-820／T449（安全审批）；ZA-019 | 缺批次 |
| `z.I.040` | 双时代版本协商 | `docs/mcp-dual-era-version-negotiation.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449；ZA-019 | 端状态待登记 |
| `z.I.041` | 工具目录异步缓存 | `docs/mcp-async-tool-catalog-cache.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-820／T449；ZA-019 | 缺批次 |
| `z.J.042` | Hook 生命周期与 matcher | `docs/hooks-runtime-contract.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449；ZA-020 | 端状态待登记 |
| `z.J.043` | Hook 信任审批 | `docs/hook-trust-handled-label-diagnosis.md`、`docs/specs/workspace-hook-trust.md` | 未登记／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449／Check 521；FR-842／T472／Check 544；ZA-020 | 端状态待登记 |
| `z.J.044` | 插件市场与运行期加载 | `docs/plugin-marketplace-ui-ux.md` | 有意差异／有意差异／有意差异／有意差异 | 有意差异 | 无（已对齐，仅回归） | 重判：保留差异需批准 | 差异：静态分层与零 unsafe 不允许运行期加载；代价：无市场；承担者：插件需求方；复审触发：插件沙箱 ADR 批准；ZA-020 | 缺批次 |
| `z.J.045` | 插件能力设置 | `docs/plugin-capabilities-settings.md` | 缺／缺／缺／缺 | 缺 | 端缺 | 补齐（对齐）；铁律限制则转底层或差异 | FR-820／T449（登记不排期，运行期插件加载受静态分层约束）；ZA-020 | 缺批次 |
| `z.J.046` | 外部 agent 配置只读导入 | `docs/external-agent-skills-import.md` | 未登记／未登记／未登记／未登记 | 部分 | 端未登记 | 补齐（对齐） | FR-820／T449／Check 521；ZA-020 | 端状态待登记 |
| `z.F.115` | 内置模型覆盖三态 | `docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md` | 未登记／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-840／T470／Check 542；ZA-016 | 端状态待登记 |
| `z.H.116` | 实时目录分级诊断 | `docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md` | 不适用／不适用／未登记／不适用 | 部分 | 端未登记 | 补齐（对齐） | FR-841／T471／Check 543；ZA-018 | 端状态待登记 |
