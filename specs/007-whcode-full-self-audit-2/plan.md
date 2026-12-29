# 007 计划：WHCode 全仓自审（第二轮，扩审 DuckDB／SQL）

**账本**：`specs/007-whcode-full-self-audit-2/` | **日期**：2026-12-29 | **状态**：已收口（2026-12-29）

## 1. 阶段与产物

| 阶段 | 内容 | 产物 | 门禁 |
|---|---|---|---|
| P0 骨架 | spec／ledger／plan／tasks／checklist／反例台账 | 本目录 | counts／traceability／coherence pre／knowing-first |
| P1 台账 | Rust 台账工具解析 1394 个跟踪文件 | `inventory/file-ledger.tsv`、`inventory/coverage.md` | 覆盖率核验（重复／缺台账／缺行） |
| P2 门禁基线 | 构建＋fmt／clippy／test＋xtask 门禁族实跑 | `specs/007-whcode-full-self-audit-2/inventory/evidence/*.txt` | 逐条绿或登记阻塞 |
| P3 分卷深读 | 源码、文档、CI、测试、公理、资源、标准、DuckDB／SQL | `inventory/dossiers.md`、`inventory/findings.tsv` | 每卷覆盖登记 |
| P4 建议书 | SB-001 起逐条登记；明确不做；批准状态 | `recommendation.md`、`inventory/recommendations.tsv` | 编号连续、有落点 |
| P5 收口 | 四件套勾选、证据归档、残余登记、批准项实施 | 本目录＋`inventory/approvals.md`、`inventory/implementation-plan.md` | `coherence end --strict` |

## 2. 工具

- **台账工具**：`crates/whcode-dev/examples/audit_ledger.rs`（Rust，`std` 优先，禁止 `unsafe`），
  以 `git ls-files` 为输入，逐文件输出角色、行数、分类、Rust 符号计数与文档标题。
  运行：`cargo run --locked -p whcode-dev --example audit_ledger -- <输出路径>`。
- **门禁**：优先既有 `whcode-xtask` 子命令；缺失的判定用台账工具或 `git grep` 规则化补足，
  新增判定若需长期存在则另立建议，不在本 spec 内改门禁。
- **联网核验**：标准版本以 ISO／IEEE／Open Group／NIST 官方页为准，写入 `inventory/standards-check.md`。

## 3. 证据纪律

1. 所有实跑输出带时间戳与命令原文，落 `specs/007-whcode-full-self-audit-2/inventory/evidence/`。
2. 本地全绿不等于 CI 通过（ADR-037）；CI 以 GitHub Actions 记录为准（HEAD `47482899` 的
   `platform-verification` 运行 `52445512141` 与 `codeql` 运行 `52445512108` 均 success）。
3. 机器台账与人工深读分开标注；未逐行深读的文件在 `coverage.md` 标“机器解析＋定点核验”。
4. 并行会话改动工作树时，审计结论绑定 HEAD 与时间戳，工作树红灯单列。
5. 二进制资产按来源／许可／SHA-256／派生脚本审，不逐字节语义审计。

## 4. 并发与资源

- 门禁实跑串行（共享 `target/`）；文档与源码扫描可并行读，但写台账单线程，避免竞争。
- `cargo test --workspace` 跳过 `extreme_scale`（ADR-082），避免 1M 事件用例锁死构建。
- 不使用无界 `spawn`；子代理在本环境吞吐不可靠，分析类任务由主会话直接完成。

## 5. 风险与回退

| 风险 | 缓解 | 回退 |
|---|---|---|
| 构建耗时长 | 后台运行、分步归档 | 先跑轻门禁，重门禁登记阻塞 |
| 覆盖率工具缺失 | 确认 llvm-mingw 在 PATH | 登记缺口，给出复现命令 |
| 并行会话改红工作树 | 结论绑定 HEAD 与时间戳 | 以 HEAD 的 CI 记录复核 |
| 建议过多失焦 | 按严重度分级、给出优先级与最小集 | 建议书分“必须／应当／可以”三档 |
