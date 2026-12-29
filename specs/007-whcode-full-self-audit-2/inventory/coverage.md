# 007 覆盖口径与残余登记

**日期**：2026-12-29 | **基线 HEAD**：`47482899`（审计期间并行会话提交 `93496db8`，逐项注明）
**台账**：`inventory/file-ledger.tsv`（由 `crates/whcode-dev/examples/audit_ledger.rs` 生成）

## 1. 机器台账（全量）

- **审计基线**（2026-12-29，HEAD `47482899`）：`git ls-files -z` 1394 个跟踪文件；输出 1394 行 ＋ 表头；
  `LEDGER_OK files=1394`。分类：`rs 380`、`rs-test 56`、`rs-build 2`、`rs-example 2`（Rust 合计 440）、
  `md 479`、`toml 30`、`yaml 8`、`json 54`、`sql 31`、`po 16`、`properties 16`、`script 12`、`js 6`、
  `html 3`、`css 1`、`text 136`、`asset 134`、`config 1`、`other 27`；Rust 244,872 行、Markdown 66,114 行。
- **审计基线规则计数**（台账口径的生产区＝首个 `#[cfg(test)]` 之前）：`prod_unsafe 14`（全部为字符串／
  标识符命中，非 `unsafe` 块）、`prod_expect 567`、`prod_print 403`、`prod_eprint 104`、`prod_panic 23`、
  `prod_allow 19`、`prod_box_leak 3`、`prod_todo_marker 25`、`prod_spawn 36`、`prod_thread_spawn 13`。
  SA-002 拆分后独立测试文件被计入生产区，计数失真（F-008），真实生产区站点以
  `docs/guides/production-panic-allowlist.md` 为准。
- **实施后重生成**（SB-006 修正生产区边界，含本轮与并行会话提交 `93496db8`／`6cf55d8f`／`8d63cfdc` 的文件）：
  1491 个跟踪文件；`LEDGER_OK files=1491`；Rust 443 个／245,828 行、Markdown 491 篇／67,150 行；
  `prod_expect 74`、`prod_print 401`、`prod_eprint 104`、`prod_panic 0`、`prod_box_leak 0`、
  `prod_unwrap 5`、`prod_allow 19`、`prod_spawn 33`、`prod_thread_spawn 12`、`prod_todo_marker 23`、
  `prod_unsafe 14`（均为字符串／标识符命中）。
- 覆盖率核验：台账行数 ＝ `git ls-files` 行数；无重复、无缺行。

## 2. 门禁实跑基线（2026-12-29，本机）

| 门禁 | 结果 | 证据 |
|---|---|---|
| `cargo fmt --all --check` | 绿 | `inventory/evidence/*-fmt.txt` |
| `cargo clippy --workspace --all-targets -- -D warnings` | 绿 | `inventory/evidence/*-clippy.txt` |
| `cargo test --locked --workspace --no-fail-fast -- --skip extreme_scale` | 2584 passed／20 ignored／1 failed（并行会话未提交文件导致品牌契约红；HEAD 绿） | `inventory/evidence/*-test.txt` |
| `eol`／`docs-style`／`counts`／`traceability`／`knowing-first`／`arch-check`／`adr-limits`／`standards-baseline`／`workflows`／`check-actions`／`python-inventory`／`toolchain-no-python`／`toolchain-llvm-only`／`frontend-budget`／`i18n-po --check`／`cache report` | 绿 | `inventory/evidence/*.txt` |
| `coherence mid --independent`／`coherence end --strict` | 绿：54 条、satisfied 38、unknown 16、registered 0、unregistered 0 | `inventory/evidence/*coherence*.txt` |
| `ui-matrix check` | 绿：surfaces 149／capabilities 90／licenses 23 | `inventory/evidence/*-ui-matrix_check.txt` |
| `e2e-scenarios --list` | 绿：6 个场景 | `inventory/evidence/*-e2e-scenarios_list.txt` |
| `code-scanning` | 绿：0 条 open | `inventory/evidence/*-code-scanning.txt` |
| `tui-smoke --exe target/debug/whcode.exe` | 绿：3 项 PASS | `inventory/evidence/*-tui-smoke.txt` |
| `coverage`（审计基线） | 红：whcode-app 89.54% < 90.0%（F-015）；whcode-store 90.58% OK | `inventory/evidence/20261229T055635Z-coverage.txt` |
| `coverage`（SB-012 修复后） | 绿：whcode-app 28708/31878 = 90.06%；whcode-store 13669/15090 = 90.58% | `inventory/evidence/20261229T073902Z-coverage.txt` |
| 007 账本门禁 | counts／traceability／coherence pre／knowing-first／docs-style 全绿 | `inventory/evidence/` |
| CI（HEAD `2e8bdad6`） | `platform-verification` 52479854682 success（docs-only 推送，平台矩阵 skipped）；`codeql` 52479854597 success | `gh run view`（2026-12-29） |
| CI（HEAD `1c59a865`） | 红：`platform-verification` 52491324680 failure——品牌契约测试报 greeting.rs:4 与 error_banner.rs:3（F-021／SB-016）；`codeql` 52491324424 success | `gh run view 52491324680`（2026-12-29） |
| CI（HEAD `9190c4ab`） | `platform-verification` 52505452861 success（docs-only，平台矩阵 skipped）；`codeql` 52479854597 同类 success | `gh run view`（2026-12-29） |
| CI（HEAD `ed04115b`，SB-016 修复） | `codeql` 52510267647 success；`platform-verification` 52510267481 全部 job success（`contract-tests`／`platform-windows`／`platform-windows-arm64`／`platform-freebsd`／`platform-openbsd`／`platform-dragonfly`／`measurements`／`supply-chain`），run 结论 cancelled（被后续推送 `0a03c16d` 并发取消） | `gh run view 52510267481`（2026-12-29） |
| CI（HEAD `23832c7d`／`0a03c16d`） | `23832c7d` 的 `platform-verification` 52512857649 被后续推送 `0a03c16d` 取消（concurrency）；`0a03c16d` 为并行会话 docs 提交，CI 另行触发 | `gh run view`（2026-12-29） |
| `package-windows --verify`（SB-003） | 绿：包内含 `THIRD-PARTY-LICENSES.md`（2609 字节）；三条安装验证命令通过，库文件在临时工作区实际生成 | `artifacts/install-verify-windows-amd64.txt`；`local/dist-007/whcode-0.1.1-windows-amd64.zip` |

### 2.2 最终门禁全量复跑（2026-12-29T12:07Z，HEAD `b4379b41`，含全部 SB-013—SB-017 与并行会话提交）

27 项门禁全部 rc=0，证据 `inventory/evidence/20261229T120734Z-sweep-*.txt`：

- `eol`（1491 跟踪文件，CRLF 0／BOM 0）、`docs-style`、`knowing-first`、`arch-check`（17 crate，0 豁免）、
  `adr-limits`、`standards-baseline`、`workflows`、`check-actions`、`python-inventory`、
  `toolchain-no-python`、`toolchain-llvm-only`、`frontend-budget`、`i18n-po --check`、`code-scanning`（0 open）。
- `counts`／`traceability`：001（FR 230／任务 483／Check 555，missing 3）、004（41／missing 1）、005（12）、
  006（12）、007（12／exercised 12）；全部“追溯一致：无断链”。
- `ui-matrix check`：surfaces 149／capabilities 90／licenses 26。
- `coherence --phase pre --spec 007`：total 54／satisfied 31／counterexample 0；`coherence --phase end --strict`：
  total 54／satisfied 38／registered 0／unregistered 0／unknown 16。

### 2.1 覆盖率

- **审计基线**（2026-12-29，HEAD `47482899`／`93496db8`）：`FAIL whcode-app: 28340/31650 行 = 89.54%`；
  `OK whcode-store: 13669/15090 行 = 90.58%`（006 基线 90.22%／90.58%，`whcode-app` 下降 0.68 个百分点）。
  登记为 F-015／SB-012。
- **SB-012 修复后**（新增 9 个测试，见 `implementation-plan.md` §12）：`OK whcode-app: 28708/31878 行 = 90.06%`；
  `OK whcode-store: 13669/15090 行 = 90.58%`；`coverage: OK`（rc=0）。
- 证据：`inventory/evidence/20261229T055635Z-coverage.txt`（基线）、
  `inventory/evidence/20261229T073902Z-coverage.txt`（修复后）。

## 3. 分卷深读（人工核验）

| 卷 | 已全文或逐节读 | 机器解析＋定点核验 |
|---|---|---|
| 源码 | `schema.rs`／`service.rs`／`writer.rs`／`prompt_snapshot.rs`／`build.rs`、`fetch-duckdb`、`clean.rs`、`ledger.rs`、`package_windows.rs` | 440 个 Rust 文件规则扫描；零 `unsafe`；`missing_docs` 12／15 |
| 文档 | `CONTRIBUTING.md`／`SECURITY.md`／`README*`／`CHANGELOG.md` 头部／`standards-baseline.md`／`rust-toolchain-policy.md`／`production-panic-allowlist.md`／guides 索引 | 479 篇：标题、链接、ADR 编号连续（001—146）、guides 索引无遗漏 |
| CI 与发布 | `.cargo/config.toml`／`Cargo.toml`／`deny.toml`／`package_windows.rs` | 6 个工作流、action SHA、LLVM-only、无 Python、Dependabot PR #31 |
| DuckDB／SQL | 0006／0007／0050／0053 迁移、`schema.rs`、动态 SQL 构造点 | 载荷与缓存 SHA256、31 个迁移、`params!` 208 处、VARIANT 规则 |
| 测试与证据 | 契约目标、测试结果汇总、Check 状态分布 | 2584／20／1；契约 13 个目标；6 个 E2E 场景；tui-smoke 3 项 |
| 公理与融洽性 | 反例台账格式、`coherence.rs` 头部 | 54 条、satisfied 38、unknown 16、unregistered 0 |
| 资源 | `production-panic-allowlist.md`、`cache report`、`clean.rs` | NFR-201 余量 2.2%；target 84.06 GiB；vendor 旧版残留 321 MB |
| 安全与隐私 | `SECURITY.md`、`fetch-duckdb` 安全约束 | code-scanning 0 open；无凭据入库；库层诊断走统一通道 |

## 4. 残余（未逐行深读，显式登记）

1. 244,872 行 Rust 中，除 §3“已全文或逐节读”外的实现文件只做机器规则扫描，不逐行语义深读；
   物理上限与 005／006 同（单会话上下文与单轮时长）。
2. 479 篇文档中，历史 ADR 只按结构门禁与交叉引用扫描，未逐篇重读全文。
3. 二进制资产 134 个（PNG／TTF／OTF 等）按来源、许可、SHA-256 与派生脚本审，不逐字节语义审计。
4. DuckDB 引擎内部实现（C++ 引擎本体）只审载荷来源、哈希、版本与接口契约，不审引擎源码；
   `vendor/duckdb/**` 的 2.0.1 载荷与 `.cache` 归档已做 SHA256 核对。
5. CI 未在本机运行：以 GitHub Actions 记录为准（HEAD `47482899` 的 `platform-verification`
   `52445512141` 与 `codeql` `52445512108` 均 success）。

## 5. 并行会话与时间线

- 2026-12-29 04:30Z：审计开始，工作树仅 `artifacts/nfr-budget-report.json` 有未提交改动。
- 04:36Z—04:53Z：`fmt`／`clippy`／`test` 与 xtask 门禁族实跑（工作树含并行会话的未提交 error_banner 改动，
  该改动不编译，导致 `test` 1 failed 与契约测试重跑失败）。
- 04:57Z—05:00Z：`ui-matrix`／`e2e-scenarios`／`code-scanning`／`tui-smoke` 实跑（不依赖工作树编译）。
- 05:56Z：并行会话提交 `93496db8`（z.M.079 错误横幅）；HEAD 由 `47482899` 变为 `93496db8`。
  007 结论与证据绑定 `47482899` 与时间戳，`93496db8` 只作为工作树漂移的登记。
