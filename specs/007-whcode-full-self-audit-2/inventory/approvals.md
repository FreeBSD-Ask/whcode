# 007 建议批准与实施记录

**建立**：2026-12-29 | **状态**：SB-001—SB-018 全部批准（2026-12-29），全部实施

## 1. 批准总表

| 编号 | 状态 | 批准日期 | 摘要 |
|---|---|---|---|
| SB-001 | 已批准 | 2026-12-29 | 文档事实一致性三处（CONTRIBUTING／SECURITY／README） |
| SB-002 | 已批准 | 2026-12-29 | CHANGELOG 补齐未记录提交并立“提交即记录”约定 |
| SB-003 | 已批准 | 2026-12-29 | DuckDB MIT 许可随发布包与仓库分发 |
| SB-004 | 已批准 | 2026-12-29 | 清理 target 与旧版 DuckDB 载荷缓存（范围：连 target 一并清理） |
| SB-005 | 已批准 | 2026-12-29 | missing_docs 补齐 mcp／store／tools 并修正 006 记录 |
| SB-006 | 已批准 | 2026-12-29 | 台账工具生产区边界修正 |
| SB-007 | 已批准 | 2026-12-29 | 并行会话工作树纪律写入协议 |
| SB-008 | 已批准 | 2026-12-29 | prompt_snapshot 措辞与 VARIANT 对齐 |
| SB-009 | 已批准 | 2026-12-29 | 合并 Dependabot PR #31 |
| SB-010 | 已批准 | 2026-12-29 | 标准基线头注核验日期同步 |
| SB-011 | 已批准 | 2026-12-29 | 验证链统一 `--skip extreme_scale` |
| SB-012 | 已批准 | 2026-12-29 | 补测试把 whcode-app 覆盖率拉回 ≥90% |
| SB-013 | 已批准 | 2026-12-29 | 修复发布事实矛盾第二批（release-checklist／002 spec／compatibility.md／greeting 注释） |
| SB-014 | 已批准 | 2026-12-29 | TUI 指南与人工冒烟协议改为六视图 |
| SB-015 | 已批准 | 2026-12-29 | CUI 手册删除已退役的 spec 与 runtime 命令 |
| SB-016 | 已批准 | 2026-12-29 | 修复两处上游产品名字面量（greeting.rs／error_banner.rs） |
| SB-017 | 已批准 | 2026-12-29 | 修正矩阵索引与运行时清单（README／runtime-inventory） |
| SB-018 | 已批准 | 2026-12-29 | 并行会话协议补“CHANGELOG 同批更新” |

批准方式：AskUserQuestion 逐条多选（2026-12-29）；SB-004 的清理范围选“连 target 一并清理”；
SB-012 为审计后期新增建议，同轮单独批准；SB-013 为“继续”轮新增建议，单独批准。

## 2. 实施记录

- **SB-001（2026-12-29）**：`CONTRIBUTING.md` §1 删去 Python 3 旧句、改为 Rust-only 口径；
  `SECURITY.md` 影响版本改为已发布口径；`README.md`／`README.en.md` 0.1.1 状态改为正式发布。
  `whcode-xtask docs-style`、`eol` 通过。
- **SB-002（2026-12-29）**：`CHANGELOG.md` `[Unreleased]` 新增“007 全仓自审”与“004 四端对齐续批
  （2026-12-28—29，SB-002 补记）”两条；`AGENTS.md` §9 第 4 条补“提交即记录”。
- **SB-003（2026-12-29）**：新增 `docs/guides/third-party-licenses.md`（DuckDB MIT 原文＋字体 OFL＋
  根证书 MPL-2.0）；`package_windows.rs` 的 `DOC_FILES` 5→6（`THIRD-PARTY-LICENSES.md`）；
  `README.md` 许可节与 `docs/guides/README.md` 索引同步。**打包验收**：`whcode-xtask package-windows
  --verify --out local/dist-007 --record artifacts/install-verify-windows-amd64.txt` 通过——包内
  `THIRD-PARTY-LICENSES.md` 2609 字节，`--version`／`doctor --json`／`db stats --json` 三条命令均通过，
  库文件在临时工作区实际生成（release 构建 50m30s）。
- **SB-004（2026-12-29）**：删除 `vendor/duckdb/2.0.0/`（229 MB）与 `.cache` 旧归档
  `fts-windows_amd64-2.0.0.duckdb_extension.gz`、`libduckdb-windows-amd64.zip`（vendor 529 MB→274 MB）；
  `target/` 清理：第一次 `whcode-xtask clean --scope target --apply --record` 删除 88.37 GiB 中
  83.07 GiB 后因运行中的 `whcode-xtask.exe` 占用失败（`artifacts/clean-run-20261229-080719.json`，
  记录 `bytes_freed=0`、`failures` 1 条）；将工具复制到 `local/` 外再跑第二次，删除剩余 5.30 GiB
  （`artifacts/clean-run-20261229-081201.json`，`bytes_freed=5695086569`、`failures` 0）；
  `target/` 现已清空。
- **SB-005（2026-12-29）**：`whcode-mcp`／`whcode-store`／`whcode-tools` 的 `lib.rs` 补
  `#![warn(missing_docs)]`（实测三 crate `-W missing_docs` 为 0）；006 实施记录补“更正（2026-12-29）”。
- **SB-006（2026-12-29）**：`audit_ledger.rs` 新增 `is_test_file`（含 `_tests.rs`），重新生成台账
  （1473 行；`prod_expect 74`、`prod_panic 0`、`prod_box_leak 0`）。
- **SB-007（2026-12-29）**：`docs/guides/parallel-session-protocol.md` §3 增“工作树红与提交树红分列”，
  §5 修订记录追加。
- **SB-008（2026-12-29）**：`crates/whcode-store/src/prompt_snapshot.rs` 模块与字段文档改为 VARIANT 口径。
- **SB-009（2026-12-29）**：`gh pr merge 31 --squash --delete-branch` → main `6cf55d8f`
  （tar 0.4.47、xcap 0.10.2）。
- **SB-010（2026-12-29）**：`docs/guides/standards-baseline.md` 表头改为“2026-11-14 核验；2026-12-29 全表复核”。
- **SB-011（2026-12-29）**：`AGENTS.md`／`README.md`／`README.en.md`／`CONTRIBUTING.md` 的
  `cargo test --locked --workspace` 统一补 `-- --skip extreme_scale`。
- **SB-012（2026-12-29）**：新增 9 个测试（`llm.rs` 4 个、`commands.rs` 1 个、`preimage.rs` 3 个、
  `panels.rs` 1 个），`coverage` 复跑 `OK whcode-app 28708/31878 = 90.06%`、
  `OK whcode-store 13669/15090 = 90.58%`。
- **SB-013（2026-12-29）**：`docs/guides/release-checklist.md`、`specs/002-add-real-llm-provider/spec.md`、
  `docs/matrices/compatibility.md`、`crates/whcode-app/src/greeting.rs` 四处按发布事实修正
  （详见 `implementation-plan.md` §14）；`docs-style`、`eol`、`ui-matrix check`、`standards-baseline` 通过。
- **SB-014（2026-12-29）**：`docs/guides/tui.md`（视图表与“七视图”表述改为六视图，删 Spec 状态行）与
  `docs/guides/tui-manual-smoke.md`（步骤 2 视图名列表与七视图表述）修正。
- **SB-015（2026-12-29）**：`docs/guides/cui-manual.md` §4 改为“命令面已退役”，§5 删除 runtime 命令示例，
  §9 已接线清单删去 status／runtime／spec 子命令并补“已退役”注记。
- **SB-016（2026-12-29）**：`crates/whcode-app/src/greeting.rs:4` 与 `error_banner.rs:3` 的
  “（ZCode `82a618d4`）”改为“（上游 `82a618d4`）”；`source_no_legacy_brand` 复跑通过，
  `code-scanning` 0 open；提交并推送后确认 CI 转绿（见 §5 时间线）。
- **SB-017（2026-12-29）**：`docs/matrices/README.md` 矩阵状态表改为现行并补列目录下全部矩阵文件；
  `docs/matrices/runtime-inventory.md` 头部改 0.1.1（2026-12-29 复核）、删除 CUI `runtime list` 与
  Web `/api/runtimes` 引用并注明 2026-12-18 退役、arrow 60.0.0→60.2.0。
- **SB-018（2026-12-29）**：`docs/guides/parallel-session-protocol.md` §3 增“CHANGELOG 同批更新
  （SB-018）”，§5 修订记录追加；CHANGELOG 已补记六个并行提交（`eee78e0e`）。
- 并行会话记录：审计与实施期间另一会话提交了 `93496db8`（z.M.079）、`8d63cfdc`（z.M.085）并合并了
  PR #31；本批以 `git commit --only` 只提交 007 相关路径，未带入他人改动。
