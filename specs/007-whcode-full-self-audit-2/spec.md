# Feature Specification: WHCode 全仓自审与建议（007，扩审 DuckDB／SQL）

**Feature Branch**：`007-whcode-full-self-audit-2`

**Created**：2026-12-29

**Status**：Implemented（审计完成；SB-001—SB-018 全部批准并实施，2026-12-29 收口）

**Input**：用户 2026-12-29 指令（与 006 输入同文）：“全量，逐个，精读审计项目，除旺数据库外的一切内容。
确保项目全方位符合各种规范，标准，是最佳实践，符合学术规范，标准。项目的一致性，完备性全量复核计算。
不计成本。形成建议书（编号多少？）以上，不考虑 ai 披露等政策规范，略过。”

同轮四项裁定（AskUserQuestion，2026-12-29）：

1. **账本**：新建 `specs/007-whcode-full-self-audit-2/` 四件套＋`recommendation.md`；006 不回改，只引用其收口状态。
2. **建议编号**：新前缀 `SB-001` 起（第二轮 self-audit），任务 `SBU-`、Check `SBC-`，与 006 的 `SA-` 分属两套命名空间。
3. **范围扩大**：连 DuckDB 引擎载荷与 SQL 实现细节一并审（推翻 006 §1.2 的排除口径）；唯一保留的略过项是
   AI 披露与政策合规（用户明示略过）。
4. **输出边界**：建议书＋立即实施批准项（批准后在同轮实施并提交，记录见 `inventory/approvals.md` 与
   `inventory/implementation-plan.md`）。

**基线**（2026-12-29，HEAD `47482899`；审计期间并行会话提交 `93496db8`（z.M.079 错误横幅），
审计结论与证据绑定 `47482899` 与各自时间戳，见 `inventory/coverage.md` §5）：

- 跟踪文件 1394 个；Rust 440 个／244,872 行；Markdown 479 篇／66,114 行；SQL 31 个；CI 工作流 6 个；
  ADR 147 份（146 份编号 ADR-001—146 连续＋ADR-DB-BUILD）；`COH-` 公理 54 条；17 个 crate＋tests 包；
  schema v53（27 表＋3 只读视图，迁移 31 个）。
- 既有账本：001（主账本）、004（ZCode 4.2.0 面级对齐，`ZA-`／`ZC-`）、005（源码级研判，`ZR-`／`REC-`）、
  006（第一轮自审，`SAU-`／`SAC-`／`SA-`，已收口）。
- 既有门禁族：`whcode-xtask` 的 eol／docs-style／counts／traceability／coherence／knowing-first／
  arch-check／adr-limits／standards-baseline／workflows／check-actions／python-inventory／
  toolchain-no-python／toolchain-llvm-only／frontend-budget／coverage／code-scanning／ui-matrix／
  tui-smoke／e2e-scenarios 等。
- 本基线 CI：HEAD `47482899` 的 `platform-verification` 运行 `52445512141` success、`codeql` 运行
  `52445512108` success（2026-12-29T04:01Z）。

## 0. 任务认知卡（知难行易，宪法原则 X）

| 项 | 内容 |
|---|---|
| 方向 | 在 006 收口后的新基线上重做一轮全量自审，并把 DuckDB 引擎载荷与 SQL 实现细节纳入范围。 |
| 目标 | 产出 007 四件套、建议书（`SB-001` 起）与扩审卷；每条建议有证据路径、标准依据、代价、承担者、失效条件与批准状态；全量覆盖可机器核验。 |
| 用户意图复述 | 不计成本地把 1394 个跟踪文件与 DuckDB／SQL 逐面读清，找出不符合规范、标准、学术与工程要求之处，形成可逐条批准的建议书，并在批准后当场实施。 |
| 判据 | ① 1394 个跟踪文件全部进入台账；② 门禁族实跑结果归档；③ 建议编号连续、有落点；④ 007 账本门禁（counts／traceability／coherence pre／knowing-first／docs-style／eol）通过；⑤ 未取得项显式登记。 |
| 非目标 | 不复制第三方代码与文案；不扩大平台范围（Windows 11 amd64 gnullvm 验收）；不引入 GNU 工具链、浏览器套壳 GUI、Python 执行路径；不审 AI 披露与政策合规（用户明示略过）。 |
| 现有证据 | 006 账本与实施记录；`artifacts/coherence/` 报告；GitHub Actions 运行记录；联网标准核验。 |
| 待验证 | 覆盖率门禁在 gnullvm 通道的实跑结果（本机 PATH 已含 llvm-mingw）；CI 未在本机运行（以 GitHub Actions 记录为准，ADR-037）。 |
| 手段（后置） | 先用机器台账钉死覆盖面，再按域分卷深读，最后逐条登记建议；工具优先 Rust（禁止 `unsafe`），门禁优先既有 `whcode-xtask`。 |

## 1. 范围决定

### 1.1 全量对象

1. 17 个 crate 的全部 Rust 源码、`build.rs`、`tests/`、`benches/`、`examples/`；
2. `docs/`（ADR 147 份、guides 41 份、matrices、analysis、i18n、ui、desktop、remote 等）、`specs/` 001—007、
   `research/`、`engineering-doctrine/`；
3. 根文件（`Cargo.toml`、`rust-toolchain.toml`、`rustfmt.toml`、`deny.toml`、`architecture.toml`、
   `README*`、`CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`CODE_OF_CONDUCT.md`、`LICENSE`、`AGENTS.md`）；
4. `.github/`（6 个工作流、脚本、`action-versions.json`）、`.cargo/`、`.config/`；
5. 资产与数据（字体、品牌、i18n PO／properties、UI 矩阵、验收产物 `artifacts/`）；
6. **DuckDB 引擎载荷与 SQL 实现细节**（扩审）：`vendor/duckdb/**` 载荷与校验清单、`crates/whcode-store`
   的 SQL 语句、31 个迁移的逐列实现、schema 版本策略、DuckDB 扩展装载细节、`bsd-duckdb.sh`、
   `whcode-dev` 的 `fetch-duckdb` 与版本单一事实源。

### 1.2 排除项

- AI 披露、伦理披露与政策合规（用户明示略过）。
- 仓库根 `whcode.duckdb*` 运行时数据文件与 `local/` 下的数据库副本（属运行态数据，不是源码或配置）。

## 2. 证据口径

- **机器层（全量）**：台账工具对 1394 个跟踪文件逐个解析（角色、行数、分类、Rust 符号或文档标题），
  产出 `inventory/file-ledger.tsv`；覆盖率核验可判定重复、缺台账、缺行。
- **门禁层（实跑）**：`fmt`／`clippy -D warnings`／`test`（跳过 `extreme_scale`，ADR-082）与
  `whcode-xtask` 门禁族逐条实跑，输出归档到 `specs/007-whcode-full-self-audit-2/inventory/evidence/`。
- **深读层（分卷）**：按 17 crate、479 篇文档、CI 与构建、测试与证据、公理与融洽性、DuckDB／SQL 分卷深读；
  每卷在 `inventory/coverage.md` 登记“已全文精读／机器解析＋定点核验”，不混用。
- **残余**：无法取得或未逐行深读的文件逐项登记原因；不以“已抽样”表述为“已全量”。

## 3. User Scenarios & Testing

### User Story 1 - 覆盖面可核验（Priority: P1）

打开 `inventory/file-ledger.tsv`，能看到每个跟踪文件的角色、行数、所属域与规则命中；
不存在静默跳过的文件。

**Independent Test**：`counts --spec 007` 通过；抽取任意 50 个路径，均可在台账与 `coverage.md` 中定位。

### User Story 2 - 一致性可计算（Priority: P1）

文档、代码、门禁、公理四层之间的引用与声明可机器对账：FR↔任务↔Check、ADR↔条款、
公理↔门禁、标准↔判定；矛盾与悬空引用逐条列出。

**Independent Test**：`traceability --spec 007`、`coherence --phase pre --spec 007`、
`standards-baseline`、`arch-check` 均通过或给出已登记反例；交叉引用扫描输出为空或逐条登记。

### User Story 3 - 建议可逐条批准（Priority: P1）

建议书每条 SB 含问题、证据、标准依据、代价、承担者、失效条件、回退与批准状态；
无“无落点”建议；明确不做清单逐条可批。

**Independent Test**：`recommendation.md` 建议表编号连续；抽查 10 条可回到证据路径与行号。

### Edge Cases

- 门禁需要网络或凭据（`code-scanning`、`check-actions --online`）时：登记阻塞，不伪造通过。
- 并行会话在工作树写入未提交改动时：审计结论绑定 HEAD 与时间戳；工作树红灯单列，不并入提交树结论。
- 二进制资产（PNG／TTF／OTF）不作逐字节语义审计，按来源、许可、SHA-256 与派生脚本审计。

## 4. FR 承接与追溯

007 不新设 FR，复用 001 的 FR 编号（与 004／005／006 同口径）。承接子集：

| FR | 承接理由 | 主要任务 |
|---|---|---|
| FR-761 | Check 证据五态与证据链自审 | SBU-001／002／004／008／009 |
| FR-762 | 覆盖率试点与测量可复现 | SBU-007／009 |
| FR-763 | ADR 已知限制／失效条件 | SBU-004／012 |
| FR-779 | 标准基线单一事实源 | SBU-010 |
| FR-828 | Rust-only 工具链与门禁 | SBU-003／005／006 |

## 5. 非目标与明确不做

1. 不重做 004／005 已结论的对齐研判；本 spec 只审“本仓自身”。
2. 不把审计结论直接写成产品需求；转化须经用户批准并落 001 任务。
3. 不引入新依赖、新 crate、新平台、新工具链通道。
4. 不审 AI 披露、伦理披露与政策合规（用户明示略过）。

## 6. 完成定义

1. `inventory/file-ledger.tsv` 覆盖 1394 个跟踪文件且可核验；
2. `specs/007-whcode-full-self-audit-2/inventory/evidence/` 含门禁族实跑输出与时间戳；
3. `recommendation.md` 含 SB-001 起的建议登记、明确不做清单、批准状态；
4. `counts --spec 007`、`traceability --spec 007`、`coherence --phase pre --spec 007`、
   `knowing-first`、`docs-style`、`eol` 通过；
5. 未取得项（覆盖率通道、网络门禁）逐条登记；
6. 每条建议有证据、代价、失效条件与回退；无反例未登记。

## 7. 风险与回退

| 风险 | 概率 | 代价 | 缓解 | 回退 |
|---|---|---|---|---|
| 单会话无法逐行深读 24 万行 | 高 | 结论粒度不均 | 机器台账＋分卷深读＋残余登记 | 残余项转为后续批次任务 |
| 门禁实跑耗时长或失败 | 中 | 基线不完整 | 后台构建、失败逐条归因 | 登记阻塞，不以本地代替 CI |
| 并行会话改动工作树 | 中 | 工作树与提交树漂移 | 结论绑定 HEAD 与时间戳，工作树红灯单列 | 以 HEAD 的 CI 记录复核 |
| 建议与既有 ADR 冲突 | 中 | 返工 | 先查 ADR 再写建议 | 建议降级为“复审触发”条目 |
