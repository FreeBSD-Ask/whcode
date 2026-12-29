# 建议书：WHCode 全仓自审与建议（007，第二轮，扩审 DuckDB／SQL）

**日期**：2026-12-29 | **状态**：已批准并实施（2026-12-29；见 `inventory/approvals.md`） | **账本**：`specs/007-whcode-full-self-audit-2/`
**建议编号**：`SB-001`—`SB-018`（第二轮 self-audit 独立序列，与 006 的 `SA-` 不互换）

## 0. 摘要

一句话结论：006 收口后的新基线上，代码、门禁、公理与标准四层仍然成立（fmt／clippy 绿、20 项
xtask 门禁绿、coherence end 绿、Code Scanning 0 告警、HEAD 的 CI 双工作流 success、DuckDB 载荷与
SQL 扩审未发现注入或哈希缺陷）；本轮问题集中在**文档与发布事实漂移**、**DuckDB 许可随包缺口**与
**若干治理记录的“声称与实际不符”**，均可在低成本内收口。

五条最高优先级：

1. **SB-001（P1）文档事实一致性三处**：`CONTRIBUTING.md` 仍称 Python 3 用于 CI 门禁脚本、
   `SECURITY.md` 仍写“0.1.x 尚未发布正式版本”、`README*` 仍称 0.1.1 为“发布候选；CI 证据待回填”；
   三处均与 Rust-only 政策、v0.1.1 已作为 Latest 发布、CHANGELOG 头部约定矛盾。
2. **SB-002（P1）CHANGELOG 补齐**：`[Unreleased]` 最后一次更新在 `c3f60346`（2026-12-28），其后约
   20 个功能提交（计划审批边界卡、消息链接右键菜单、设置页供应商两栏、无边框自绘标题栏等）未入账。
3. **SB-003（P1）DuckDB MIT 许可随包**：Windows 发布包随包分发 `duckdb.dll`（MIT，Stichting DuckDB
   Foundation），但 `package-windows` 的 `DOC_FILES` 未附其版权声明与许可原文。
4. **SB-004（P2）缓存与旧版载荷**：`target/` 84.06 GiB 超 §7.2 阈值；`vendor/duckdb/2.0.0` 与
   `.cache` 旧版归档残留 321 MB，`clean` 不覆盖。
5. **SB-005（P2）missing_docs 记录修正**：006 实施记录称 15／15 启用，实测 12／15；`whcode-mcp`、
   `whcode-store`、`whcode-tools` 未启用。

建议书给出 18 条建议（SB-001—SB-018），已于 2026-12-29 逐条批准（全部批准）并全部实施（见
`inventory/approvals.md` 与 `inventory/implementation-plan.md`）；另列明确不做 5 条。

## 1. 方法与证据

### 1.1 基线

- 账本：001（主账本）、004（ZCode 4.2.0 面级对齐）、005（源码级研判）、006（第一轮自审）、007（本 spec）。
- 仓库：1394 个跟踪文件；Rust 440 个／244,872 行；Markdown 479 篇／66,114 行；SQL 31 个；CI 工作流 6 个；
  ADR 147 份（编号 001—146 连续）；`COH-` 公理 54 条；17 个 crate＋tests 包；schema v53。
- 机器台账：`inventory/file-ledger.tsv`（1394 行＋表头，由 `crates/whcode-dev/examples/audit_ledger.rs` 生成）。
- 门禁实跑：`inventory/evidence/`（`fmt`／`clippy`／`test`／xtask 门禁族／契约测试／`coverage`）。
- 深读卷：`inventory/dossiers.md`（8 卷）；标准核验：`inventory/standards-check.md`。

### 1.2 门禁实跑结果（2026-12-29，本机）

| 门禁 | 结果 | 证据 |
|---|---|---|
| `cargo fmt --all --check` | 绿 | `inventory/evidence/*-fmt.txt` |
| `cargo clippy --workspace --all-targets -- -D warnings` | 绿 | `inventory/evidence/*-clippy.txt` |
| `cargo test --locked --workspace --no-fail-fast -- --skip extreme_scale` | 2584 passed／20 ignored／1 failed（并行会话未提交文件导致品牌契约红；HEAD 绿） | `inventory/evidence/*-test.txt` |
| `eol`／`docs-style`／`counts`／`traceability`／`knowing-first`／`arch-check`／`adr-limits`／`standards-baseline`／`workflows`／`check-actions`／`python-inventory`／`toolchain-no-python`／`toolchain-llvm-only`／`frontend-budget`／`i18n-po --check`／`cache report` | 绿 | `inventory/evidence/*.txt` |
| `coherence --phase mid --independent`／`coherence --phase end --strict` | 绿：54 条、satisfied 38、unknown 16、registered 0、unregistered 0 | `inventory/evidence/*coherence*.txt` |
| `ui-matrix check` | 绿：surfaces 149／capabilities 90／licenses 23 | `inventory/evidence/*-ui-matrix_check.txt` |
| `e2e-scenarios --list` | 绿：6 个场景 | `inventory/evidence/*-e2e-scenarios_list.txt` |
| `code-scanning` | 绿：0 条 open（FreeBSD-Ask/whcode） | `inventory/evidence/*-code-scanning.txt` |
| `tui-smoke --exe target/debug/whcode.exe` | 绿：3 项 PASS | `inventory/evidence/*-tui-smoke.txt` |
| `coverage` | 见 `inventory/coverage.md` §2 | `inventory/evidence/*-coverage.txt` |
| GitHub Actions（HEAD `47482899`） | `platform-verification` 运行 `52445512141` success；`codeql` 运行 `52445512108` success | `gh run list` |

### 1.3 扩审（DuckDB 与 SQL）

- `vendor/duckdb/2.0.1` 的载荷与 `.cache` 归档 SHA256 与 `PROVENANCE.txt`、`whcode-dev` 常量一致；
  `fetch-duckdb` 只接受 HTTPS、有字节上限、拒绝绝对路径与 `..`、哈希不匹配即中止。
- 31 个迁移中 0028—0049 为有意预留（`schema.rs` 与迁移注释说明）；JSON 语义列为 VARIANT
  （0006／0007／0050），`m0_events.payload_json` 与 `stage_artifacts.content` 按 ADR-036 边界保持 TEXT；
  `params!` 208 处，动态 SQL 只拼接常量标识符与 `quote_identifier`；`schema_migrations` 复验校验和 fail closed。
- 未发现注入、哈希或迁移规则缺陷（F-014，正面结论）。

## 2. 建议条目

每条含问题、证据、标准依据、代价与承担者、失效条件、回退、优先级、批准状态。

### SB-001（P1，文档）修复文档事实一致性三处

- **问题**：`CONTRIBUTING.md:13` 仍写“Python 3：仅用于不触库的 CI 门禁脚本”；`SECURITY.md:3` 仍写
  “0.1.x（M0 阶段，尚未发布正式版本）”；`README.md:24` 与 `README.en.md:27` 仍写“0.1.1（2026-11-22
  发布候选；CI 证据待回填）”。三处分别与 Rust-only 政策、v0.1.0／v0.1.1 已发布（GitHub Release
  v0.1.1 为 Latest）、CHANGELOG 头部约定矛盾。
- **证据**：F-001、F-002、F-003；`CONTRIBUTING.md:13`、`SECURITY.md:3`、`README.md:24`、
  `README.en.md:27`、`CHANGELOG.md:8—12`、`gh release list`。
- **标准依据**：ISO/IEC/IEEE 15289（信息项内容与准确性）、ISO/IEC/IEEE 26514（用户文档）、
  GB/T 1.1-2020（文件自反与可判定条款）。
- **代价与承担者**：文档维护者改三份文件的若干行；成本低。
- **失效条件**：文档再次与发布事实矛盾时复审。
- **回退**：`git revert` 该提交。
- **状态**：已批准（2026-12-29）。

### SB-002（P1，文档）CHANGELOG 补齐未记录提交并立“提交即记录”约定

- **问题**：`CHANGELOG.md` 最后一次更新在 `c3f60346`（2026-12-28），其后约 20 个功能提交未进入
  `[Unreleased]`，包括 z.G.030（计划审批边界卡）、z.M.135（消息链接右键菜单）、z.M.089（设置页
  供应商两栏）、z.M.074（无边框自绘标题栏）、z.B.009（session diff 折叠）、z.J.043（生命周期 Hook
  异步派发）、z.M.107（活动历史目录）、z.M.108（Web 附件预览）。
- **证据**：F-004；`git log --since=2026-12-28T12:00`；`git log -1 -- CHANGELOG.md`。
- **标准依据**：ISO/IEC/IEEE 14764（维护变更可追溯）、Keep a Changelog 1.1.0、AGENTS.md §9。
- **代价与承担者**：文档维护者补 `[Unreleased]` 条目；成本低。
- **失效条件**：连续两个提交缺 CHANGELOG 记录时升级为门禁。
- **回退**：回退该节。
- **状态**：已批准（2026-12-29）。

### SB-003（P1，合规）DuckDB MIT 许可随发布包与仓库分发

- **问题**：Windows 发布包随包分发 `duckdb.dll`（DuckDB 2.0.1，MIT，Copyright 2018-2026 Stichting
  DuckDB Foundation），但 `package-windows` 的 `DOC_FILES` 仅含 README／LICENSE（BSD-2-Clause）／
  CHANGELOG／compatibility／platform-matrix 与字体许可，未附 DuckDB 的版权声明与许可原文；仓库
  `LICENSE` 也只有 BSD-2-Clause。
- **证据**：F-005；`crates/whcode-dev/src/bin/xtask/package_windows.rs:67—72`；
  `vendor/duckdb/2.0.1/x86_64-pc-windows-msvc/PROVENANCE.txt`；
  `github.com/duckdb/duckdb/blob/v2.0.1/LICENSE`。
- **标准依据**：DuckDB MIT License（“The above copyright notice and this permission notice shall be
  included in all copies or substantial portions of the Software”）、SPDX 3.0.1（许可标识与合规表达）。
- **代价与承担者**：发布维护者新增许可文件并纳入打包清单；成本低。
- **失效条件**：DuckDB 换许可或发布包结构变化时复审。
- **回退**：移除新增文件与清单项。
- **状态**：已批准（2026-12-29）。

### SB-004（P2，资源）清理 target 与旧版 DuckDB 载荷缓存

- **问题**：缓存报告 `target/` 84.06 GiB 超过 §7.2 的 60 GiB 触发线；`vendor/duckdb/2.0.0`（229 MB）
  与 `.cache` 中 2.0.0 归档（92 MB）在升级到 2.0.1 后未清理；`clean` 的 `EXEMPT_DIRS` 含 `vendor`。
- **证据**：F-006；`inventory/evidence/*cache_report.txt`；`du -sh vendor/duckdb/*`；`clean.rs`。
- **标准依据**：AGENTS.md §7.2（清理触发条件）、ADR-109／NFR-226（构建体积与缓存）。
- **代价与承担者**：构建维护者执行清理；可回收约 84 GiB（target）与 321 MB（vendor）。
- **失效条件**：target 或缓存再次超阈值时复审。
- **回退**：载荷可重新拉取，构建产物可重建。
- **状态**：已批准（2026-12-29）。

### SB-005（P2，治理）missing_docs 补齐 mcp／store／tools 并修正 006 记录

- **问题**：006 实施记录写“15／15 个 lib crate 全部启用”，实测 12 个 `lib.rs` 含
  `#![warn(missing_docs)]`；`whcode-mcp`、`whcode-store`、`whcode-tools` 无该 lint。
- **证据**：F-007；`specs/006-whcode-full-self-audit/inventory/implementation-plan.md:145`；
  `grep missing_docs crates/*/src/lib.rs`。
- **标准依据**：ISO/IEC/IEEE 26514、Rust API Guidelines（文档覆盖）。
- **代价与承担者**：三个 crate 的维护者补公开项文档并加 lint；中等。
- **失效条件**：三 crate 公开项缺文档不再被拦截时复审。
- **回退**：移除 lint 行。
- **状态**：已批准（2026-12-29）。

### SB-006（P2，工具）台账工具生产区边界修正

- **问题**：台账工具以首个 `#[cfg(test)]` 划分生产区；SA-002 拆分后的独立测试文件（`turn/tests.rs`、
  `api/tests.rs`、`tests_support.rs` 等）被计入生产区，`prod_expect 567`／`prod_print 403` 等计数失真。
- **证据**：F-008；`crates/whcode-dev/examples/audit_ledger.rs`；`inventory/file-ledger.tsv` 汇总。
- **标准依据**：ISO/IEC/IEEE 15939（测量口径可复现）、本仓测量纪律（AGENTS.md §4.1）。
- **代价与承担者**：审计工具维护者按路径识别测试文件；成本低。
- **失效条件**：台账工具再次拆分或改名时复审。
- **回退**：回退工具改动。
- **状态**：已批准（2026-12-29）。

### SB-007（P2，治理）并行会话工作树纪律写入协议

- **问题**：审计期间另一会话在工作树写入未提交的 error_banner 改动，工作树不编译、品牌契约测试红，
  而 HEAD 的 CI 为绿；与 006 F-002 同类。
- **证据**：F-009；`git status`；`inventory/evidence/*test.txt`；`gh run list`。
- **标准依据**：AGENTS.md §4.2（证据层级与时间绑定）、`docs/guides/parallel-session-protocol.md`。
- **代价与承担者**：协议维护者补一条纪律；成本低。
- **失效条件**：再次出现提交树绿、工作树红结论混用时复审。
- **回退**：回退协议条款。
- **状态**：已批准（2026-12-29）。

### SB-008（P3，文档）prompt_snapshot 措辞与 VARIANT 对齐

- **问题**：模块文档称 `system_json` 为“JSON 文本”，实际列为 VARIANT；读写路径正确。
- **证据**：F-010；`crates/whcode-store/src/prompt_snapshot.rs:47`；
  `crates/whcode-store/migrations/0050_session_prompt_snapshot.sql`。
- **标准依据**：ADR-036（JSON 语义列 VARIANT 口径）。
- **代价与承担者**：crate 维护者改一行注释；成本极低。
- **失效条件**：列类型或读写路径变化时复审。
- **回退**：`git revert` 该提交。
- **状态**：已批准（2026-12-29）。

### SB-009（P2，依赖）合并 Dependabot PR #31

- **问题**：PR #31（2026-12-28）把 `tar` 升到 0.4.47（含 PAX 全局头与长路径 `..` 拒绝等硬化修复）
  与 `xcap` 升到 0.10.2（Windows WGC 设备重建修复），分支 CI 已绿但未合并。
- **证据**：F-011；`gh pr list`；`gh pr view 31`。
- **标准依据**：ISO/IEC/IEEE 12207 维护过程；AGENTS.md §5.1（依赖升级须走 PR 并更新兼容矩阵）。
- **代价与承担者**：维护者审阅并合并；成本低。
- **失效条件**：tar／xcap 再出新版本时复审。
- **回退**：回退 `Cargo.lock`。
- **状态**：已批准（2026-12-29）。

### SB-010（P3，标准）标准基线头注核验日期同步

- **问题**：表头写“现行版本（2026-11-14 核验）”，表内 OAuth／MCP 行已按 2026-12-28 核验更新。
- **证据**：F-012；`docs/guides/standards-baseline.md:3`。
- **标准依据**：本仓标准基线口径（版本事实以官方页为准，每年至少复核一次）。
- **代价与承担者**：标准基线维护者改头注；成本极低。
- **失效条件**：下次核验后再次更新。
- **回退**：`git revert` 该提交。
- **状态**：已批准（2026-12-29）。

### SB-011（P3，文档）验证链统一 --skip extreme_scale

- **问题**：`AGENTS.md:98` 与 `README.md:61` 的标准验证链写 `cargo test --locked --workspace`，未带
  `--skip extreme_scale`，本机执行会触发 1M 事件用例（约 8.8 分钟并锁死构建）。
- **证据**：F-013；`AGENTS.md:98`；`README.md:61`；ADR-082。
- **标准依据**：ADR-082（extreme_scale 移出推送路径、由每周专项覆盖）。
- **代价与承担者**：文档维护者改命令示例；成本极低。
- **失效条件**：ADR-082 撤销或 extreme_scale 回推送路径时复审。
- **回退**：`git revert` 该提交。
- **状态**：已批准（2026-12-29）。

### SB-012（P1，测试）补测试把 whcode-app 覆盖率拉回 ≥90%

- **问题**：2026-12-29 实跑 `coverage` 门禁失败：`whcode-app` 行覆盖 28340/31650 = 89.54%，低于
  90.0% 阈值（006 基线 90.22%，下降 0.68 个百分点，与 2026-12-28／29 新增的 error_banner 等代码
  未配足测试相符）；`whcode-store` 90.58% 通过。
- **证据**：F-015；`inventory/evidence/20261229T055635Z-coverage.txt`。
- **标准依据**：FR-762（覆盖率试点，app/store 行覆盖 ≥90%）、ISO/IEC/IEEE 29119（测试充分性）。
- **代价与承担者**：`whcode-app` 维护者补测试并重跑 `coverage`；工作量中等。
- **失效条件**：覆盖率再次低于 90% 时复审。
- **回退**：回退新增测试。
- **状态**：已实施（2026-12-29；coverage 28708/31878 = 90.06%，见 `inventory/implementation-plan.md` §12）。

### SB-013（P1，文档）修复发布事实矛盾第二批

- **问题**：`docs/guides/release-checklist.md` 与 `specs/002-add-real-llm-provider/spec.md` 仍称 0.1.1 为
  “发布候选”（F-016）；随发布包分发的 `docs/matrices/compatibility.md` 头部写 0.1.0（M9 工程侧基线，
  未发布）、ARM64 行仍写“交叉构建（主机 aarch64-msvc）”、发布包构成写“MSVC 构建”“不发正式版本”，
  与 ADR-141 及 v0.1.0／v0.1.1 已发布矛盾（F-017）；`crates/whcode-app/src/greeting.rs:1` 写
  z.M.096 而矩阵为 z.M.085（F-018）。
- **证据**：F-016、F-017、F-018。
- **标准依据**：ISO/IEC/IEEE 15289、ISO/IEC/IEEE 26514、GB/T 1.1-2020。
- **代价与承担者**：文档维护者改四份文件的若干行；成本低。
- **失效条件**：随包文档再次与发布事实矛盾时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29，见 `inventory/implementation-plan.md` §14）。

### SB-014（P1，文档）TUI 指南与人工冒烟协议改为六视图

- **问题**：`docs/guides/tui.md` 仍按七视图描述（`5 Spec 状态`、`6 diff 预览`、`7 对话`，并多处写
  “七视图”），`docs/guides/tui-manual-smoke.md` 步骤 2 仍列 Spec 状态；而 2026-12-19 Spec 视图退役后
  `ViewId::ALL` 为六视图（1 会话／2 任务／3 上下文／4 事件／5 diff／6 对话）。
- **证据**：F-019；`crates/whcode-app/src/view_source.rs:20—48`；`docs/guides/tui.md`。
- **标准依据**：ISO/IEC/IEEE 26514（用户文档）、ISO/IEC/IEEE 15289。
- **代价与承担者**：文档维护者改两份文件；成本低。
- **失效条件**：视图集合再次变化时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29）。

### SB-015（P1，文档）CUI 手册删除已退役的 spec 与 runtime 命令

- **问题**：`docs/guides/cui-manual.md` §4／§5／§9 仍列出 `whcode spec ...`、`whcode runtime ...` 与
  顶层 `status`；实际 `whcode --cli --help` 已无这些命令（ADR-131 于 2026-12-18／12-19 退役）。
- **证据**：F-020；`whcode --cli --help`；`crates/whcode-cui/src/cli.rs:40—155`。
- **标准依据**：ISO/IEC/IEEE 26514（用户文档）、ISO/IEC/IEEE 15289。
- **代价与承担者**：文档维护者改 `cui-manual.md` 三节；成本低。
- **失效条件**：命令面再次变化时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29）。

### SB-016（P0，缺陷修复）修复两处上游产品名字面量

- **问题**：CI 红灯——`1c59a865` 的 `platform-verification` 失败（`contract-tests`／`platform-windows`／
  `platform-freebsd`／`platform-windows-arm64`），根因是 `source_has_no_upstream_brand_literal` 报
  `crates/whcode-app/src/greeting.rs:4` 与 `crates/whcode-app/src/error_banner.rs:3` 含
  “（ZCode `82a618d4`）”；来自并行会话提交 `93496db8`／`8d63cfdc`，其 CI 平台矩阵当时被跳过或取消。
- **证据**：F-021；`gh run view 52491324680`；`tests/contract/test_source_no_legacy_brand.rs:168`。
- **标准依据**：AGENTS.md §8（净室实现，不复制上游品牌）、006 SA-001 口径（改为“上游”）。
- **代价与承担者**：`whcode-app` 维护者改两行注释；成本极低。
- **失效条件**：品牌契约测试再次变红时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29）。

### SB-017（P1，文档）修正矩阵索引与运行时清单

- **问题**：`docs/matrices/README.md` 把 `feature-parity.md` 与 `runtime-inventory.md` 标为“未产出”
  （两者均已产出，且目录下还有 `compatibility.md`／`ui-difference-licenses.md`／`zcode4-ui-parity.md`／
  `ui-surface-registry.toml`／`perf-baseline-pr.json` 未列）；`runtime-inventory.md` 头部仍为 0.1.0
  （2026-10-24），仍写 CUI `runtime list` 与 Web `/api/runtimes`（2026-12-18 退役），许可证表
  arrow 写 60.0.0 而 `Cargo.lock` 为 60.2.0。
- **证据**：F-022；`docs/matrices/README.md:11—12`；`docs/matrices/runtime-inventory.md:3、17—20、38`。
- **标准依据**：ISO/IEC/IEEE 15289、ISO/IEC/IEEE 26514。
- **代价与承担者**：文档维护者改两份文档；成本低。
- **失效条件**：矩阵文件增删或命令面变化时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29）。

### SB-018（P1，治理）并行会话协议补“CHANGELOG 同批更新”

- **问题**：并行会话的六个提交（`z.M.122`／`z.M.123`／`z.M.124—126`／`z.M.127`／`z.M.129`）均未记入
  `CHANGELOG.md` `[Unreleased]`，违反已批准的 SB-002 约定；`parallel-session-protocol.md` §3 的
  “提交前五门禁”未列 CHANGELOG 同批更新。
- **证据**：F-023；`CHANGELOG.md` `[Unreleased]`（2026-12-29 12:25Z 检查）；提交 `0a03c16d`、`a24b62d3`、
  `b4379b41`、`97c1b3b1`、`925eece6`、`c52d1974`。
- **标准依据**：ISO/IEC/IEEE 14764、Keep a Changelog 1.1.0、AGENTS.md §9。
- **代价与承担者**：协议维护者改 `parallel-session-protocol.md`；成本低。
- **失效条件**：协议再次修订时复审。
- **回退**：`git revert` 该提交。
- **状态**：已实施（2026-12-29）。

## 3. 明确不做

1. 不重做 004／005 的对齐研判。
2. 不把审计结论直接写成产品需求；转化须另批并落 001 任务。
3. 不引入新依赖、新 crate、新平台、新工具链通道。
4. 不审 AI 披露、伦理披露与政策合规（用户明示略过）。
5. 不逐字节审二进制资产；不把机器台账计数当作语义结论。

## 4. 复算命令

```powershell
# 台账
cargo run --locked -p whcode-dev --example audit_ledger -- specs/007-whcode-full-self-audit-2/inventory/file-ledger.tsv
# 账本门禁
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts --spec 007
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability --spec 007
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre --spec 007
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase end --strict
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol
# 门禁族与扩审
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast -- --skip extreme_scale
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- code-scanning
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- ui-matrix check
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- tui-smoke --exe target/debug/whcode.exe
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coverage
```
