# docs/guides

使用者与贡献者指南（tasks.md T007、T119）。

## 已建立

| 文件 | 内容 |
|---|---|
| `project-status.md` | 带日期的项目状态快照（里程碑、未完成项、能力与门禁、CI 工作流）；权威账本仍是 tasks.md／checklist.md |
| `philosophy.md` | 核心哲学与工程方法论（形式审查、正负和解、三重时间、0 信任） |
| `design-principles.md`、`module-design.md` | 设计原则与 17 个 crate 的职责/依赖/失败模式 |
| `software-engineering-process.md` | G0—G5 阶段门禁、角色合并、产物映射 |
| `release-checklist.md` | G5 发布检查表（判据、命令、已知限制、发布后监控；v0.1.0 起） |
| `requirements-engineering.md` | FR 模板、需求质量判据、三方追溯抽查方法、变更控制 |
| `repository-layout.md` | 目录分类原则（由 `tests/contract/test_layout.rs` 强制） |
| `pr-checklist.md` | 每 PR 必过的 §15 七项清单（含宪法与 spec 的补充约束） |
| `cui-manual.md` | CUI 命令树、退出码表与 `--json` 契约（T119） |
| `tui.md` | TUI 启动/键位/六视图/主题与**未实现项**清单（T119，2026-10-23） |
| `web-deployment-security.md` | Web 监听边界、令牌与 Origin、端点清单、有界性、已知缺口（T119，2026-10-23） |
| `disaster-recovery.md` | 备份导出、文件级还原、compact 语义、清理保护、未接线能力（T119，2026-10-23） |
| `tui-manual-smoke.md` | TUI 人工冒烟协议（resize/Ctrl-C） |
| `ui-design.md` | 主题精确色值、墨水屏约束、i18n/RTL、前端预算 |
| `gui-suspend.md` | 窗口最小化/不可见时的挂起与恢复规则 |
| `resource-budget.md` | 内存/CPU/GPU/线程/句柄预算与回归门禁 |
| `production-panic-allowlist.md` | 生产区 panic 允许清单（expect／unwrap／panic／eprintln 站点与复审触发） |
| `performance-and-concurrency.md` | 并发设计档案、一手文献门槛、测量→复测流程、并发优先全局要求 |
| `zcode4-alignment.md` | ZCode 4.2.0 功能与 UI 全量对齐：五态矩阵与处置、净室流程、有意差异与验收判据 |
| `coherence-audit.md` | 融洽性审计：Γ 规则体系与 M 仓库模型的满足关系、三阶段计算与反例台账 |
| `standards-baseline.md` | 标准基线单一事实源：引用哪个标准、什么版本、作何判定、停用对象登记 |
| `claude-security-zcode.md` | ZCode 安全面参考：权限、审批与沙箱的对照记录 |
| `mcp-workspace-trust.md` | MCP 工作区信任边界与默认拒绝语义 |
| `rust-toolchain-policy.md` | 全仓 Rust-only 工具链：Python 禁令、迁移批次、等价性与防复活门禁 |
| `build-cache-policy.md` | 构建体积、`target/` 与缓存策略、清理阈值与证据 |
| `signal-chain-completeness.md` | 信号链完备原则（T116 复盘） |
| `test-model-sensenova.md` | 测试模型接入、图像输入与已知限制 |
| `bsd-interface.md` | BSD 平台接口契约（FreeBSD 硬门禁证据通道，其余 BSD 延后；不作验收结论） |
| `doctrine-application.md` | 工程准则应用记录（审计/改动/缺口） |
| `yike-philosophy.md` | 一刻哲学源流与工程翻译 |
| `knowing-before-doing.md` | 知难行易（宪法原则 X）：任务认知卡、门禁落点、反例与复审触发 |
| `evidence-states.md` | Check 证据五态命名与升级判据（ADR-046 项 H；T271） |
| `axiom-system.md` | 公理体系与充分性审计：45 条公理、推理规则、判定程序索引与待办充分性计算方法 |
| `review-protocol.md` | 评审协议：三证据域独立、调和纪律、质量门与硬上限（T272） |
| `milestone-review.md` | 里程碑评审协议（Agent Work Loop 评审层） |
| `long-line-plan.md` | 长线计划：阶段 A—C 工作序列与门禁的权威索引（非验收结论） |
| `parallel-session-protocol.md` | 双会话并行协作协议：共享索引与账本争用纪律 |
| `tool-catalogue.md` | 工具目录（受校验产物，`whcode-tools::catalogue` 生成，禁止手工编辑；T281/FR-768） |
| `preview-evaluation.md` | 预览机制（CDP＋Playwright）评估结论：产品侧不做、测试侧验收工具边界与复审触发（T262/FR-753） |
| `third-party-licenses.md` | 第三方许可与声明（DuckDB MIT、内置字体 OFL、内置根证书 MPL-2.0；发布包随附 `THIRD-PARTY-LICENSES.md`；SB-003，2026-12-29） |

## T119 交付记录（2026-10-23）

四份指南齐备：`cui-manual.md`（命令面与退出码）、`tui.md`（键位与未实现项）、
`web-deployment-security.md`（监听边界、令牌/Origin、端点、有界性）、
`disaster-recovery.md`（导出/还原/compact/清理保护）。

一致性口径：三份新指南逐条引用实现位置（`文件:行号`），并把**未实现/未接线**项单列
（如 TUI 无命令面板与翻页键、Web 无安全响应头/限速、无 restore 子命令），
不以设计意图替代当前行为。文档与实现出现分歧时，以实现为准并同步修订本文。

## 2026-10-25 更新（ADR-040）

`serve --web` 已默认启用入站 TLS（`--tls builtin|external|off`），工作区证书库
`<workspace>/.whcode/certs/` 与设置页 `/settings/certs` 见 `web-deployment-security.md`。
上文 T119 交付记录中的“Web 无 TLS”一项已随本次变更移除；安全响应头、限速、CSRF、
Host 头校验与令牌轮换仍是真实缺口。
