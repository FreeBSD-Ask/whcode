# 007 分卷深读档案（2026-12-29，HEAD `47482899`）

**口径**：每卷分“已全文精读”与“机器解析＋定点核验”两栏；结论逐条可回到文件与行号。
基线数字见 `file-ledger.tsv` 与 `coverage.md`。

## 1. 源码卷（440 个 Rust 文件／244,872 行）

- **已全文精读**：`whcode-store/src/schema.rs`、`service.rs`、`writer.rs`、`prompt_snapshot.rs`、
  `build.rs`；`whcode-dev/src/main.rs`（fetch-duckdb）、`xtask/clean.rs`、`ledger.rs`、`knowing_first.rs`、
  `coherence.rs` 头部、`package_windows.rs` 打包清单段。
- **机器解析＋定点核验**：台账工具全量扫描；生产区规则命中 `prod_unsafe` 14 处（均为字符串／标识符
  命中，零 `unsafe` 块）、`prod_eprint` 104 处（库层已清零，余为装配根／工具／测试文件）、
  `prod_box_leak` 3 处（`turn/subagent_tests.rs`，测试模块）、`prod_todo_marker` 25 处（`todo.rs` 业务模块
  命名与测试标记）。
- **结论**：17 crate 分层与 `architecture.toml` 对账通过（`arch-check` OK，0 豁免）；`#![forbid(unsafe_code)]`
  与 `mem_forget = deny` 生效；`missing_docs` 启用 12／15（F-007）；台账生产区边界失真（F-008）；
  `prompt_snapshot` 注释措辞（F-010）。

## 2. 文档卷（479 篇 Markdown／66,114 行）

- **已全文精读**：`CONTRIBUTING.md`、`SECURITY.md`、`README.md`（前 70 行）、`README.en.md` 关键段、
  `CHANGELOG.md` 头部与 `[Unreleased]`、`docs/guides/standards-baseline.md`、`docs/guides/rust-toolchain-policy.md`、
  `docs/guides/production-panic-allowlist.md`、`docs/guides/README.md`、`docs/guides/project-status.md` 头部、
  `docs/adr/ADR-DB-BUILD.md` 许可段、`docs/guides/release-checklist.md` 许可检索。
- **机器解析＋定点核验**：ADR 编号连续（001—146，另有 ADR-DB-BUILD）；相对链接 9 条失效均在
  `artifacts/progress-review-2026-10-23.md`（历史快照的 `file:///d:/WHCode/...`）；guides 索引与实际
  文件无遗漏、无幽灵项；`docs-style` 绿；`adr-limits` 绿（新 ADR 84 份合规、存量豁免 63 份）。
- **结论**：文档与发布事实矛盾 3 处（F-001—F-003）；CHANGELOG 未覆盖 2026-12-28 之后提交（F-004）；
  标准基线头注日期滞后（F-012）；验证链命令未带 `--skip extreme_scale`（F-013）。

## 3. CI 与发布卷（6 个工作流、action 清单、打包）

- **已全文精读**：`.cargo/config.toml`、`Cargo.toml` 工作区段、`deny.toml` 前 40 行、`rustfmt.toml`、
  `package_windows.rs` 的 `DOC_FILES`／`FONT_FILES`／`find_duckdb_dll` 段、`fetch-duckdb` 下载与校验段。
- **机器解析＋定点核验**：`check-actions` 绿（清单复核日期 2026-12-26）；`workflows` 绿（job 级 if 未用
  matrix，均声明顶层 permissions）；`python-inventory` 0/0；`toolchain-no-python` 绿；
  `toolchain-llvm-only` 绿（BSD 证据通道 2 项豁免）；`frontend-budget` 绿；`i18n-po --check` 绿。
- **结论**：发布包未附 DuckDB MIT 许可（F-005）；Dependabot PR #31 未合并（F-011）；HEAD 的
  `platform-verification` 与 `codeql` 均 success。

## 4. DuckDB 与 SQL 扩审卷（31 个迁移、store 治理面）

- **已全文精读**：`crates/whcode-store/migrations/0006_events_variant.sql`、`0007_json_variant.sql`（前 60 行）、
  `0050_session_prompt_snapshot.sql`、`0053_usage_facts.sql`（前 40 行）；`schema.rs` 全文；
  `lib.rs` 模块清单；`writer.rs`／`service.rs` 头部；`export.rs`／`directory.rs`／`interventions.rs`／
  `purge.rs`／`monitor.rs` 的动态 SQL 构造点。
- **机器解析＋定点核验**：`vendor/duckdb/2.0.1` 载荷与 `.cache` 归档 SHA256 与 `PROVENANCE.txt`、
  `whcode-dev` 常量一致；`vendor/duckdb/2.0.0` 与旧版缓存残留（F-006）；`duckdb_version_single_source`
  契约测试通过；`params!` 208 处、`prepare(`／`execute_batch` 97 处；动态 SQL 仅常量列名、`usize` 限值、
  `quote_identifier` 转义标识符；`schema_migrations` 复验校验和；单写者服务有界通道与背压。
- **结论**：扩审未发现注入、哈希或迁移规则缺陷（F-014）；旧版载荷与缓存残留（F-006）。

## 5. 测试与证据卷（tests 包、契约目标、Check 状态）

- **已全文精读**：`tests/contract/test_duckdb_version_single_source.rs`；测试结果按目标汇总。
- **机器解析＋定点核验**：`cargo test --workspace --no-fail-fast -- --skip extreme_scale`：2584 passed／
  20 ignored／1 failed（工作树并行会话导致品牌契约红）；契约目标 13 个逐个实跑（layout／layering／
  source_no_legacy_brand／duckdb_version_single_source／fixture_migrations／whcode4_parity／whcode4_layout／
  frontend_parity／db_toolchain_no_python／json_envelope／no_network_by_default／tui_cui_parity／
  web_security_defaults）；`e2e-scenarios --list` 6 个场景；`tui-smoke` 3 项 PASS；`ui-matrix check` 149／90／23。
- **结论**：工作树红灯归因并行会话（F-009）；001 missing 3 条（517／518／555）、004 missing 1 条
  （ZC-023，到期日 2027-06-30）；20 条 ignored 均带理由。

## 6. 公理与融洽性卷

- **已全文精读**：`specs/006-whcode-full-self-audit/coherence/counterexamples.md`（台账格式）、
  `coherence.rs` 头部与阶段语义。
- **机器解析＋定点核验**：`coherence --phase mid --independent`：total 54、satisfied 37、unknown 6、
  skipped 11、disagreements 0；`coherence --phase end --strict`：total 54、satisfied 38、unknown 16、
  registered 0、unregistered 0；004／005／006 的 pre 均绿。
- **结论**：融洽性三阶段可计算，无未登记反例；007 反例台账暂无登记。

## 7. 资源与缓存卷

- **已全文精读**：`docs/guides/production-panic-allowlist.md`；`cache report` 输出；`clean.rs` 的
  `EXEMPT_DIRS`／`SCRIPT_KEEP_ALWAYS`／`DOWNLOAD_KEEP_ALWAYS` 段。
- **机器解析＋定点核验**：NFR 预算报告（`artifacts/nfr-budget-report.json`，2026-12-25 复测：NFR-201
  median 39.12 MB／budget 40 MB，余量 2.2%，规则见 `resource-budget.md` §4）；release 主程序 28.33 MiB；
  `target/` 84.06 GiB；`vendor/duckdb` 2.0.0 229 MB、`.cache` 92 MB。
- **结论**：target 超 60 GiB 触发线；旧版载荷与缓存残留（F-006）。

## 8. 安全与隐私卷

- **已全文精读**：`SECURITY.md`、`package_windows.rs` 许可与安装验证段、`fetch-duckdb` 安全约束段。
- **机器解析＋定点核验**：`code-scanning` 0 open；零 `unsafe` 可复核；库层 `eprintln` 已清零（SA-008）；
  `#[expect]` 带原因；无凭据入库（`python-inventory`／`git grep` 未发现 `.env` 或密钥）；发布包解包上限与
  命令超时常量在位。
- **结论**：未发现新的高危安全缺口；许可合规缺口见 F-005。
