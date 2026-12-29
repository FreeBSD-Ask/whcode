# 007 批准项实施计划与进度（2026-12-29）

**说明**：SB-001—SB-012 已于 2026-12-29 逐条批准（SB-004 清理范围选“连 target 一并清理”）。
本文件记录实施设计与证据；证据路径与命令可复算。

## 1. SB-001 文档事实一致性三处

- `CONTRIBUTING.md` §1：删去“Python 3 仅用于 CI 门禁脚本”旧句，改为“仓库工具链一律 Rust，不依赖
  Python 或 Node.js（`whcode-xtask python-inventory` 为 0、`toolchain-no-python` 门禁；ADR-107／NFR-225）；
  数据库工具链只允许 DuckDB CLI 与 Rust”。
- `SECURITY.md` 头部：“影响版本”改为 0.1.x 已正式发布（v0.1.0 2026-11-16、v0.1.1 2026-11-22），
  当前开发线为 `[Unreleased]`。
- `README.md`／`README.en.md`：“当前状态”改为 0.1.1 已正式发布（GitHub Release v0.1.1）。
- **验收**：`whcode-xtask docs-style`、`eol` 通过。

## 2. SB-002 CHANGELOG 补齐

- `CHANGELOG.md` `[Unreleased]` 顶部新增“004 四端对齐续批（2026-12-28—29，SB-002 补记）”条目，
  覆盖 `c3f60346..HEAD` 的 38 个提交（GUI／TUI／CUI／Web／MCP／平台／契约）。
- `AGENTS.md` §9 第 4 条补“可观察变更须同批更新 `CHANGELOG.md` 的 `[Unreleased]`（提交即记录）”。
- **验收**：`docs-style` 通过；后续提交按约定记录。

## 3. SB-003 DuckDB MIT 许可随包

- 新增 `docs/guides/third-party-licenses.md`：登记 DuckDB 2.0.1 的 MIT 许可原文与版权声明、
  内置字体 OFL、内置根证书 MPL-2.0 的来源与随包位置。
- `crates/whcode-dev/src/bin/xtask/package_windows.rs` 的 `DOC_FILES` 由 5 项改为 6 项，新增
  `("docs/guides/third-party-licenses.md", "THIRD-PARTY-LICENSES.md")`。
- `README.md` 许可节链接该文件；`docs/guides/README.md` 索引补一行。
- **验收**：`whcode-xtask package-windows --verify --out local/dist-007 --record artifacts/install-verify-windows-amd64.txt`
  通过——包内 `THIRD-PARTY-LICENSES.md` 2609 字节，三条安装验证命令通过，库文件实际生成；
  release 构建 50m30s（`cargo build --release --locked -p whcode-bin`）。

## 4. SB-004 清理 target 与旧版 DuckDB 载荷缓存

- 删除 `vendor/duckdb/2.0.0/`（旧版载荷 229 MB）与 `vendor/duckdb/.cache/` 中 2.0.0 的归档
  （`duckdb-shared-libs-windows-*.tar.gz` 以外的旧版 fts 归档；保留 2.0.1 归档以便复用校验缓存）。
- 运行 `whcode-xtask clean --scope target --apply --record` 清理 `target/`（88.37 GiB）；执行前确认无活跃
  cargo／rustc 进程，`--record` 落 `artifacts/clean-run-*.json`。第一次尝试（`080719.json`）删 83.07 GiB
  后因运行中的 `whcode-xtask.exe` 占用失败；把工具复制到 `local/` 外再跑（`081201.json`）删除剩余
  5.30 GiB，`failures` 0，`target/` 清空。
- **验收**：`target/` 已不存在；旧版载荷与缓存残留已删除（vendor 529 MB→274 MB）。

## 5. SB-005 missing_docs 补齐三 crate

- 实测 `cargo rustc --locked -p <crate> --lib -- -W missing_docs`：`whcode-mcp`、`whcode-store`、
  `whcode-tools` 均为 0 告警。
- 三个 `lib.rs` 补 `#![warn(missing_docs)]`（累计 15／15）；`cargo clippy --all-targets -D warnings` 复核。
- `specs/006-whcode-full-self-audit/inventory/implementation-plan.md` 补“更正（2026-12-29）”段，
  记录复核时为 12／15 与补齐事实。
- **验收**：`grep -l missing_docs crates/*/src/lib.rs | wc -l` 为 15。

## 6. SB-006 台账工具生产区边界修正

- `crates/whcode-dev/examples/audit_ledger.rs`：新增 `is_test_file(path)`（`tests/` 下、`/tests/` 子目录、
  `tests.rs`／`tests_support.rs`／`test_util.rs` 结尾），此类文件整文件计为测试区（`test_cut=0`），
  detail 增 `test_file=1`。
- 重新生成 `specs/007-whcode-full-self-audit-2/inventory/file-ledger.tsv`。
- **验收**：`cargo run --locked -p whcode-dev --example audit_ledger` 输出 `LEDGER_OK`；prod 计数不再包含
  独立测试文件。

## 7. SB-007 并行会话工作树纪律

- `docs/guides/parallel-session-protocol.md` §3 增“工作树红与提交树红分列（SB-007，2026-12-29）”，
  §5 修订记录追加；依据 007 F-009。
- **验收**：`docs-style` 通过。

## 8. SB-008 prompt_snapshot 措辞

- `crates/whcode-store/src/prompt_snapshot.rs` 模块文档与字段文档改为“列为 VARIANT，读取时显式转
  JSON 文本”。
- **验收**：`whcode-store` 测试与 `clippy` 通过。

## 9. SB-009 合并 Dependabot PR #31

- `gh pr merge 31 --squash --delete-branch` → main `6cf55d8f`（tar 0.4.46→0.4.47、xcap 0.10.1→0.10.2）；
  本地 `git pull --ff-only` 同步。
- **验收**：`Cargo.lock` 已更新；`cargo build`／`clippy`／`test` 复核。

## 10. SB-010 标准基线头注核验日期

- `docs/guides/standards-baseline.md` 表头改为“2026-11-14 核验；2026-12-29 全表复核”。
- **验收**：`whcode-xtask standards-baseline` 通过。

## 11. SB-011 验证链统一 --skip extreme_scale

- `AGENTS.md`、`README.md`、`README.en.md`、`CONTRIBUTING.md` 的 `cargo test --locked --workspace`
  改为 `cargo test --locked --workspace -- --skip extreme_scale`（与 ADR-082 一致）。
- **验收**：`docs-style` 通过。

## 12. SB-012 whcode-app 覆盖率拉回 ≥90%

- 新增测试（2026-12-29）：
  - `crates/whcode-app/src/llm.rs`：`registry_accessors_expose_declared_profiles`、
    `registry_rejects_invalid_json_oversized_count_and_empty_name`、`load_missing_profile_file_is_actionable`、
    `credential_paths_must_be_absolute_outside_workspace_without_parent_dir`；
  - `crates/whcode-app/src/commands.rs`：`default_executor_methods_fail_closed_without_assembly`；
  - `crates/whcode-app/src/preimage.rs`：`list_requires_existing_session_and_returns_rows`；
  - `crates/whcode-app/src/panels.rs`：`mcp_panel_without_workspace_is_default_and_status_codes_are_stable`。
- 复跑 `whcode-xtask coverage` 验证（结果见 `inventory/evidence/*-coverage.txt`）：
  审计基线 28340/31650 = 89.54%（FAIL）→ 新增测试后 28708/31878 = 90.06%（OK）；
  `whcode-store` 13669/15090 = 90.58%（OK）；`coverage: OK`（rc=0）。
  证据：`inventory/evidence/20261229T073902Z-coverage.txt`。
- **验收**：`whcode-app` 行覆盖 ≥90.0%（已满足，余量 0.06 个百分点）。

## 13. 收口

- 重新生成 007 台账（含本轮新增与改动文件），更新 `inventory/coverage.md`；
- `counts --spec 007`、`traceability --spec 007`、`coherence --phase pre --spec 007`、
  `coherence --phase end --strict`、`knowing-first`、`docs-style`、`eol`、`arch-check`、`adr-limits`、
  `standards-baseline` 复跑；
- 以 `git commit --only -F <msg> -- <本批路径>` 提交，不带上并行会话的在途改动。

## 14. SB-013 发布事实矛盾第二批（2026-12-29）

- `docs/guides/release-checklist.md`：适用版本与 §6.1 标题由“发布候选”改为“已发布”；证据状态改为
  v0.1.1 已发布、CI 以最新 run 为准。
- `specs/002-add-real-llm-provider/spec.md:14`：`0.1.1` 发布候选 → 已发布。
- `docs/matrices/compatibility.md`：头部版本 0.1.0 未发布 → 0.1.1 已发布（2026-12-29 复核）；ARM64 行改
  ADR-141 原生宿主口径；已知限制第 5 条改用现行 Check 计数；七视图 → 六视图（两处）；发布包构成
  “MSVC 构建” → gnullvm、许可证补 `THIRD-PARTY-LICENSES.md`；“不发正式版本”改为 v0.1.0／v0.1.1 已发布。
- `crates/whcode-app/src/greeting.rs:1`：z.M.096 → z.M.085。
- **验收**：`docs-style`、`eol` 通过；`ui-matrix check`、`whcode4_parity` 不受影响（仅注释与文档）。

## 15. SB-014／SB-015 用户文档命令面与视图口径（2026-12-29）

- **SB-014**：`docs/guides/tui.md` 视图表改为六视图（1 会话／2 任务／3 上下文／4 事件／5 diff 预览／
  6 对话），删去 `Spec 状态` 行与多处“七视图”表述；`docs/guides/tui-manual-smoke.md` 头部注记补
  2026-12-29 复核、步骤 2 视图名列表改为现行六视图。依据 `crates/whcode-app/src/view_source.rs`
  的 `VIEW_COUNT = 6` 与 `ViewId::ALL`。
- **SB-015**：`docs/guides/cui-manual.md` §4 改为“命令面已退役”（`whcode spec` 与顶层 `status`
  2026-12-19 删除，门禁逻辑仍在 `whcode-app::gates`），§5 删除 `runtime` 命令示例并注明 2026-12-18
  退役，§9 已接线清单删去 status／runtime／spec 子命令并补“已退役”注记。依据
  `whcode --cli --help` 实际命令树与 `crates/whcode-cui/src/cli.rs` 的 `Command` 枚举。
- **验收**：`docs-style`、`eol` 通过。

## 16. SB-016 品牌契约红灯修复（2026-12-29）

- 根因：`1c59a865` 的 `platform-verification`（run 52491324680）失败于 `contract-tests`／
  `platform-windows`／`platform-freebsd`／`platform-windows-arm64`，错误为
  `source_has_no_upstream_brand_literal` 报 `crates/whcode-app/src/greeting.rs:4` 与
  `error_banner.rs:3` 含“（ZCode `82a618d4`）”（并行会话提交 `93496db8`／`8d63cfdc` 引入，
  当时 CI 平台矩阵被跳过或取消）。
- 修复：两处改为“（上游 `82a618d4`）”（同 006 SA-001 口径）。
- 验证：`cargo test --locked -p whcode-tests --test source_no_legacy_brand` 通过（本机工具链损坏期间
  以 `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnullvm` 复跑，同为 1.101.0）；`code-scanning`
  0 open；提交推送后 CI 复核。

## 17. SB-017 矩阵索引与运行时清单（2026-12-29）

- `docs/matrices/README.md`：状态表把 `feature-parity.md` 与 `runtime-inventory.md` 由“未产出”改为
  已产出，补列 `compatibility.md`／`ui-difference-licenses.md`／`zcode4-ui-parity.md`／
  `ui-surface-registry.toml`／`perf-baseline-pr.json`。
- `docs/matrices/runtime-inventory.md`：头部版本改 0.1.1（2026-12-29 复核）；CUI `runtime list` 与
  Web `/api/runtimes` 引用改为 2026-12-18 退役说明（ADR-131）；许可证表 arrow 60.0.0→60.2.0
  （Cargo.lock 实测）。
- **验收**：`docs-style`、`eol` 通过。

## 18. SB-018 并行会话协议补“CHANGELOG 同批更新”（2026-12-29）

- `docs/guides/parallel-session-protocol.md` §3 增“CHANGELOG 同批更新（SB-018）”：可观察变更须同批
  更新 `CHANGELOG.md` `[Unreleased]`（SB-002 约定），并行会话提交同样适用；§5 修订记录追加。
- CHANGELOG 已补记 `z.M.122`／`z.M.123`／`z.M.124—126`／`z.M.127`／`z.M.129`（`eee78e0e`）。
- **验收**：`docs-style`、`eol` 通过。
