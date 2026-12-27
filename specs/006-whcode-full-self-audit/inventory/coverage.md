# 006 覆盖口径与残余登记

**日期**：2026-12-27 | **基线 HEAD**：`513f368d`（审计期间另有并行会话提交，逐项注明）
**台账**：`inventory/file-ledger.tsv`（由 `crates/whcode-dev/examples/audit_ledger.rs` 生成）

## 1. 机器台账（全量）

- 输入：`git ls-files -z`（1274 个跟踪文件）；输出 1274 行 ＋ 表头；`LEDGER_OK files=1274`。
- 分类：`rs 327`、`rs-test 44`、`rs-build 2`、`rs-example 1`（Rust 合计 374）、`md 456`、
  `toml 29`、`yaml 7`、`json 54`、`sql 31`、`po 16`、`properties 16`、`script 12`、`js 6`、
  `html 3`、`css 1`、`text 110`、`asset 134`、`config 1`、`other 24`；文本总行数 396,095。
- 规则计数（生产区＝首个 `#[cfg(test)]` 之前）：`prod_print 380`、`prod_eprint 101`、
  `prod_expect 75`、`prod_spawn 28`、`prod_todo_marker 23`、`prod_unwrap_used_marker 18`、
  `prod_unsafe 14`（全部为标识符／字符串／注释命中，非 `unsafe` 块）、`prod_thread_spawn 12`、
  `prod_allow 12`、`prod_unwrap 5`、`prod_panic 1`、`prod_box_leak 0`。
- 覆盖率核验：1274 ＝ `git ls-files` 行数；无重复、无缺行；台账文件本身不在 `git ls-files` 中（未跟踪）。

## 2. 门禁实跑基线（2026-12-27，本机）

| 门禁 | 结果 | 证据 |
|---|---|---|
| `cargo fmt --all --check` | 红：2 个文件（`audit_ledger.rs` 已由本次修正；`whcode-tools/src/builtins.rs` 为并行会话未提交改动） | `specs/006-whcode-full-self-audit/inventory/evidence/*-fmt.txt` |
| `cargo clippy --workspace --all-targets -- -D warnings` | 绿（46.6 s） | `specs/006-whcode-full-self-audit/inventory/evidence/*-clippy.txt` |
| `cargo test --workspace --no-fail-fast -- --skip extreme_scale` | 2484 passed／20 ignored／2 failed（品牌契约、004 许可证） | `specs/006-whcode-full-self-audit/inventory/evidence/*-test-nff.txt` |
| 品牌契约 `source_no_legacy_brand` | 红：`design_tokens.rs:4`、`web_css.rs:203` | 复跑确认 |
| 004 许可证 `every_registered_difference_has_a_license` | 红→绿（并行会话在审计期间补登 LIC-018／019） | 复跑确认 |
| `eol`／`docs-style`／`counts`／`traceability`／`arch-check`／`adr-limits`／`knowing-first`／`standards-baseline`／`workflows`／`python-inventory`／`toolchain-no-python`／`toolchain-llvm-only`／`frontend-budget`／`i18n-po --check`／`check-actions`／`cache report`／`coherence mid`／`coherence end --strict` | 绿 | `specs/006-whcode-full-self-audit/inventory/evidence/*.txt` |
| `code-scanning` | 绿：0 条 open（FreeBSD-Ask/whcode） | `specs/006-whcode-full-self-audit/inventory/evidence/*-code-scanning.txt` |
| `coverage` | 绿（需 llvm-mingw 在 PATH）：app 90.22%、store 90.58% | `specs/006-whcode-full-self-audit/inventory/evidence/*-coverage.txt` |
| `coherence end --strict` | 绿：54 条、satisfied 35、registered 3（A1-05／06／07 soft）、unknown 16、unregistered 0 | `artifacts/coherence/run-end-20261227T131601Z.json` |

## 3. 分卷深读（人工核验）

| 卷 | 已全文或逐节读 | 机器解析＋定点核验 |
|---|---|---|
| 公理与融洽性 | `axiom-system.md` 全文、`axioms.toml` 结构、001 反例台账 | 54 条 `COH-` 的求值结果、45 条目录与 23／45 可判定率复算 |
| 文档 | `project-status.md`、`standards-baseline.md`、`axiom-system.md`、`CHANGELOG.md` 头部与版本节、`module-design.md` 结构 | 456 篇：标题、标题层级、链接（9 条失效均为历史 artifacts）、ADR 编号连续（001—143 无缺号重复） |
| 源码 | `design_tokens.rs`、`web_css.rs` 片段、`turn.rs` 测试段、`option_map.rs`／`retry.rs`／`rowbackend.rs`／`web_css.rs`／`export.rs` 的 `expect` 点、`allow` 属性清单、`mpsc::channel` 6 处 | 全量规则扫描（见 §1） |
| CI 与构建 | 7 个工作流 job 结构、`action-versions.json`、`.github/scripts` 文件类型 | action SHA 与清单一致（`check-actions` 绿） |
| 测试与证据 | 测试统计（2484／20／2）、ignored 20 条原因、004／001／005 checklist missing 分布 | `tests/` 49 文件、555 条 Check 中 537 条非 missing（exercised 482、outcome-supported 55） |
| 资源 | `artifacts/nfr-budget-report.json` 四条预算结果 | 2026-12-25 复测报告（工作树未提交） |
| 标准 | — | `standards-baseline.md` 逐行；联网核验 6 组标准（见 `standards-check.md`） |

## 4. 残余（未逐行深读，显式登记）

1. 232,466 行 Rust 中，除上表“已读”外的实现文件只做机器规则扫描，不逐行语义深读；
   物理上限与 005 同（单会话上下文与单轮时长）。
2. 456 篇文档中，历史 ADR（144 份）只按结构门禁与交叉引用扫描，未逐篇重读全文。
3. 二进制资产 134 个（PNG／TTF／OTF 等）按来源、许可、SHA-256 与派生脚本审，不逐字节语义审计。
4. DuckDB 引擎载荷与 SQL 实现细节按用户裁定排除（`vendor/duckdb/**`、schema／migration 逐列、
   `whcode.duckdb*` 数据文件）；`whcode-store` 的边界、RAII、错误、并发、测试结构仍审。
5. CI 未实际运行：本地无 runner；按 ADR-037 只作复现与排障，不作验收结论。
