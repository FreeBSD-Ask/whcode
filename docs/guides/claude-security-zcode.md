# Claude Security 的 ZCode 适配

**日期**：2026-11-28 | **性质**：机器本地适配说明（全局工作流与用户技能，不属于仓库功能承诺）
| **上游**：`anthropics/claude-plugins-official` 的 `plugins/claude-security` 0.13.1

## 结论

Anthropic 的 Claude Security 插件只支持 Claude Code：它的 `workflows/scan.js` 使用
Claude Code 的 Workflow 门面（`export`、`parallel`、`setTimeout`），ZCode 的动态工作流
编译器不接受这些语法；官方 job 说明书也要求在 Workflow 工具缺失时停止，不得手工替代。

本机因此提供一个 **ZCode 原生移植**，语义取自上游 0.13.1 的
`scan-inventory`／`scan-researcher`／`scan-verifier` 角色规则：

- 全局工作流：`~/.zcode/workflows/claude-security-zcode.dwf.ts`（名称 `claude-security-zcode`）
- 用户技能：`~/.zcode/skills/claude-security-zcode/SKILL.md`
- 运行入口：`CreateWorkflow` 的 `saved: { name: "claude-security-zcode" }`，参数
  `scanRoot`（必填）、`effort`（`low`／`medium`／`high`，默认 `medium`）、
  `scope`（可选，逗号分隔目录）。上游 0.13.1 已撤销 `max`，传入未知档位会被工作流拒绝，不会静默降级。

## 与官方管道的差别

| 维度 | 官方 Claude Security（Claude Code） | ZCode 适配 |
|---|---|---|
| 运行门面 | Claude Code Workflow `claude-security:scan` | ZCode `CreateWorkflow` 全局工作流 |
| 投票记录 | 官方脚本计算并盖 `verification.status` | 脚本内三票 2-of-3，报告标注 `claude-security-zcode`，**不冒充官方章** |
| 报告产物 | `CLAUDE-SECURITY-<ts>/`（md／jsonl／sarif／revision stamp） | 由技能按同形目录写 md／jsonl；无官方 revision stamp |
| 补丁生成 | 官方 patch-generator／patch-verifier | 不包含；需要时另行实现 |
| 并发 | 由 Claude Code 运行时决定 | 脚本内每批最多 2 个 ask；运行时 `max_concurrency: 2` |
| 覆盖账本 | inventory 逐顶层目录记账，遗漏即退回 | 脚本按 `git ls-files` 分区，报告输出 `coverage.scanned／skipped／unaccounted` |
| 路径与凭据 | `scan-path-checker`、`scan-redactor` | 脚本校验路径（相对、无 `..`、在跟踪清单）并擦除凭据形态 |
| 联网／执行 | 扫描本身不联网、不执行目标代码 | 同；只读文件与只读 git |

## 运行约束

1. 运行前用户必须明确接受“可能耗时并消耗大量 token”；未接受则先问一次。
2. `CreateWorkflow` 必须带 `max_concurrency: 2`（用户要求最多 2 个子代理）；脚本本身也按
   每批 2 个 ask 分批，任一层都不会超过 2 个并发。
3. 运行期间不要切分支、不要提交；扫描是只读的。
4. 用户说停止时用 `TaskStop`，不恢复、不 amend。
5. 适配结果不是官方 verified，不得用于“项目安全”结论；静态分析与调用图缺口照常披露。

## 上游依据

- `workflows/scan.js` 的编译失败：`export` 不允许；`parallel`／`setTimeout` 不存在。
- 角色规则：`agents/scan-researcher.md`（source→sink 完整路径、最具体 CWE、可信度分级）、
  `agents/scan-verifier.md`（默认 FALSE_POSITIVE、三镜头、2-of-3）。
- 报告形状：`skills/claude-security/specs/report-spec.md`（本适配只取 md／jsonl 的字段语义）。

## 复现

```bash
# 上游（只读）；本机克隆在 ~/.zcode/temp/cpo-upstream
git clone --depth 1 --filter=blob:none --sparse \
  https://github.com/anthropics/claude-plugins-official.git <dir>
git -C <dir> sparse-checkout set plugins/claude-security

# ZCode 侧
# CreateWorkflow({ saved: { name: "claude-security-zcode",
#   args: { scanRoot: "<repo>", effort: "medium", scope: "" } },
#   max_concurrency: 2, name: "Claude Security 扫描（ZCode 适配）" })
```
