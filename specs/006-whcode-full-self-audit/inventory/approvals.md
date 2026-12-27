# 006 批准记录

**建立**：2026-12-27 | **状态**：建议书草案，SA-001—SA-013 全部待批准

## 立项裁定（2026-12-27，AskUserQuestion）

- **账本**：新建 `specs/006-whcode-full-self-audit/`，建议书编号 006。
- **建议编号**：`SA-001` 起（self-audit 独立序列）。
- **范围**：只排除 DuckDB 引擎载荷与 SQL 实现细节（`vendor/duckdb/**`、schema／migration 逐列、
  `whcode.duckdb*`）；`whcode-store` 的边界、RAII、错误、并发与测试结构仍审。
- **方法**：全量机器台账＋门禁实跑＋分层深读＋标准联网核验；残余逐项登记。

## 建议批准状态

| 编号 | 状态 | 日期 | 备注 |
|---|---|---|---|
| SA-001 | 已批准 | 2026-12-27 | 品牌契约两处字面量（P0） |
| SA-002 | 已批准 | 2026-12-27 | 大文件拆分与豁免只减不增 |
| SA-003 | 已批准 | 2026-12-27 | 覆盖率余量与工具链前置提示 |
| SA-004 | 已批准 | 2026-12-27 | NFR-201 余量规则或优化 |
| SA-005 | 已批准 | 2026-12-27 | 融洽性字段化补齐 |
| SA-006 | 已批准 | 2026-12-27 | 63 份存量 ADR 已知限制节 |
| SA-007 | 已批准 | 2026-12-27 | 文档治理四项 |
| SA-008 | 已批准 | 2026-12-27 | 生产 panic 纪律与库层诊断通道 |
| SA-009 | 已批准 | 2026-12-27 | 标准基线补两行 |
| SA-010 | 已批准 | 2026-12-27 | CI 工作流拆分与 BSD python3 例外登记 |
| SA-011 | 已批准 | 2026-12-27 | `missing_docs` 先 warn |
| SA-012 | 已批准 | 2026-12-27 | 并行会话提交前五门禁 |
| SA-013 | 已批准 | 2026-12-27 | 未完成 Check 收敛 |

## 实施记录

- **SA-001（2026-12-27）**：已由并行会话提交 `d0966d82` 关闭——`design_tokens.rs:4` 与
  `web_css.rs:203` 改为“上游基线／上游 zai-”，`cargo test -p whcode-tests --test source_no_legacy_brand`
  复跑 3 passed。
- **SA-009（2026-12-27）**：`docs/guides/standards-baseline.md` 增两行——ISO/IEC/IEEE 9945:2026
  （POSIX.1-2024 的 ISO 采纳）与 ISO/IEC/IEEE DIS 29148（第 3 版，草案，不适用）；
  `whcode-xtask standards-baseline` 复跑通过。
- **SA-012（2026-12-27）**：`docs/guides/parallel-session-protocol.md` §3 增“提交前五门禁”，
  §5 记修订；依据 F-002。
- **SA-003（2026-12-27）**：`crates/whcode-dev/src/bin/xtask/coverage.rs` 模块文档改写
  （llvm-tools 已在 gnullvm 工具链，复核 2026-12-27；真缺口是 llvm-mingw 链接器 PATH），
  失败分支新增 `linker_missing_hint`（命中 `x86_64-w64-mingw32-clang`／`linker`／
  `program not found` 时给出 `setup-windows-llvm --print-env` 提示）；新增单测
  `linker_missing_hint_detects_known_markers`；`cargo clippy -p whcode-dev --all-targets -D warnings`
  零告警、whcode-dev 单测 171 passed。
- **SA-004（2026-12-27）**：`docs/guides/resource-budget.md` 新增 §4 余量规则（余量 ＝ 1 −
  实测中位数 ÷ 预算，<10% 判贴线须复审；2026-12-25 快照 NFR-201 余量 2.2% 贴线；
  复审触发绑定 `measure-nfr-budgets` 输出）。
- **SA-007（2026-12-27）**：`CHANGELOG.md` 版本标记约定按发布事实改写；`artifacts/progress-review-2026-10-23.md`
  首段标注历史文档与失效绝对链接；`docs/guides/repository-layout.md` 新增 §5 文档生命周期
  （活跃／历史／归档与 guides 索引规则）。
- **SA-013（部分，2026-12-27）**：`specs/001-whcode-harness/checklist.md` 的 12 条迁移占位
  （533／534／538—543／545／548／549／551，原文均带“冻结：迁移至 004-ZC-xxx”）由 `[missing]`
  改为 `[not-applicable]`，保留迁移目标文字；`counts` 的 missing 18→6、not-applicable 12，
  `traceability` 无断链、`coherence end --strict` 0 未登记反例。剩余 6 条（517／518／529／553／554／555）
  中 529／553／554 已有本地取证、只缺 CI 运行号；517／518／555 与 004 的 9 条（ZC-017—025）
  待各自批次。清单见 `local/audit-006/sa013-missing-checks.md`（不入库）。
- **SA-002／005／006／008／010／011**：已批准，待各自实施批次（涉及代码拆分、
  账本回填、CI 重构与门禁 lint，须按 AGENTS §5 走 G0—G5 与正反测试）。
