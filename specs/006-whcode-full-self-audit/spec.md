# Feature Specification: WHCode 全仓自审与建议（006）

**Feature Branch**: `006-whcode-full-self-audit`

**Created**: 2026-12-27

**Status**: Draft（审计进行中；建议书 SA-001 起逐条待批准）

**Input**: 用户 2026-12-27 指令：“全量，逐个，精读审计项目，除旺数据库外的一切内容。确保项目全方位符合各种规范，标准，是最佳实践，符合学术规范，标准。项目的一致性，完备性全量复核计算。不计成本。形成建议书（编号多少？）以上，不考虑 ai 披露等政策规范，略过。”

同轮四项裁定（AskUserQuestion，2026-12-27）：

1. **账本**：新建 `specs/006-whcode-full-self-audit/` 四件套（spec／plan／tasks／checklist）＋ `recommendation.md` 建议书。
2. **建议编号**：新前缀 `SA-001` 起（self-audit），与 005 的 `REC-001—013` 分属两套命名空间。
3. **范围**：只排除 DuckDB 引擎载荷与 SQL 实现细节（见 §1.2）；store 的接口、边界、RAII、错误处理、并发与测试结构仍审。
4. **方法**：全量机器台账＋门禁实跑＋分层深读＋标准联网核验；残余逐项登记，不以抽样冒充全量。

**基线**（2026-12-27，HEAD `3c85d596`）：

- 跟踪文件 1274 个；Rust 374 个／232,242 行；Markdown 456 篇／63,378 行；SQL 31 个；CI 工作流 7 个；
  ADR 144 份；公理 `COH-` 57 条；17 个 crate；schema v53。
- 既有账本：001（主账本）、004（ZCode 4.2.0 面级对齐，`ZA-`）、005（源码级研判，`ZR-`／`REC-`）。
- 既有门禁族：`whcode-xtask` 的 eol／docs-style／counts／traceability／coherence／knowing-first／
  arch-check／adr-limits／standards-baseline／workflows／check-actions／python-inventory／
  toolchain-no-python／toolchain-llvm-only／frontend-budget／coverage／code-scanning 等。

## 0. 任务认知卡（知难行易，宪法原则 X）

| 项 | 内容 |
|---|---|
| 方向 | 从“对外对齐”（004／005 看 ZCode）转为“对内自审”：本仓自身是否一致、完备、符合所登记的标准与工程规范，缺口在哪，代价与回退如何。 |
| 目标 | 产出建议书（`recommendation.md`）与 006 四件套；每条建议有证据路径、标准依据、代价、承担者、失效条件与批准状态；全量覆盖可机器核验。 |
| 用户意图复述 | 不计成本地把仓库（除 DuckDB 引擎与 SQL 细节）逐面读清，找出不符合规范、标准、学术与工程要求之处，形成可逐条批准的建议书。 |
| 判据 | ① 1274 个跟踪文件全部进入台账（角色、行数、结论或残余标记）；② 门禁族实跑结果归档；③ 建议编号连续、无无落点条目；④ 006 门禁（counts／traceability／coherence pre／knowing-first）通过；⑤ 未取得项显式登记。 |
| 非目标 | 不实施建议（实施须另批）；不改产品代码；不复制第三方代码与文案；不扩大平台范围（Windows 11 amd64 gnullvm 验收）；不引入 GNU 工具链、浏览器套壳 GUI、Python 执行路径；不审 AI 披露与政策合规（用户明示略过）。 |
| 现有证据 | 既有 004／005 账本与档案；`artifacts/` 的 NFR 报告与安装验证；`local/zcode-audit` 的解析脚手架（仅作方法参照，不作本仓证据）。 |
| 待验证 | CI 实跑状态（本地无 runner）；`code-scanning` 需凭据与网络；覆盖率门禁在 gnullvm 通道缺 `llvm-tools-preview`（待确认 msvc 通道可用性）；上游标准版本以联网核验为准。 |
| 手段（后置） | 先用机器台账把覆盖面钉死，再按域分卷深读，最后逐条登记建议；工具优先 Rust（禁止 `unsafe`），门禁优先既有 `whcode-xtask`。 |

## 1. 范围决定

### 1.1 全量对象

1. 17 个 crate 的全部 Rust 源码、`build.rs`、`tests/`、`benches/`、`examples/`；
2. `docs/`（ADR 144、guides 40、matrices、analysis、i18n、ui、desktop、remote 等）、`specs/` 001—006、
   `research/`、`engineering-doctrine/`；
3. 根文件（`Cargo.toml`、`rust-toolchain.toml`、`rustfmt.toml`、`deny.toml`、`architecture.toml`、
   `README*`、`CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`CODE_OF_CONDUCT.md`、`LICENSE`、
   `AGENTS.md`）；
4. `.github/`（7 个工作流、脚本、`action-versions.json`）、`.cargo/`、`.config/`；
5. 资产与数据（字体、品牌、i18n PO／properties、UI 矩阵、验收产物 `artifacts/`）。

### 1.2 排除项（用户裁定，只排除 DuckDB 引擎载荷与 SQL 实现细节）

- `vendor/duckdb/**` 二进制载荷与其校验清单；
- `crates/whcode-store` 的 SQL 语句、schema／migration 的逐列实现细节、DuckDB 扩展装载细节；
- 仓库根 `whcode.duckdb*` 数据文件与 `local/` 下的数据库副本。

**不排除**：`whcode-store` 的模块边界、连接线程预算、写者服务、RAII 与释放测试、错误映射、
并发与有界队列、schema 版本策略的**治理面**（只审“是否被文档与门禁约束”，不逐列审 SQL）。

### 1.3 证据口径

- **机器层（全量）**：Rust 台账工具对 1274 个跟踪文件逐个解析（角色、行数、符号或标题、分类），
  产出 `inventory/file-ledger.tsv`；覆盖率核验可判定重复、缺台账、缺行。
- **门禁层（实跑）**：`fmt`／`clippy -D warnings`／`test`（跳过 `extreme_scale`，ADR-082）与
  `whcode-xtask` 门禁族逐条实跑，输出归档到 `specs/006-whcode-full-self-audit/inventory/evidence/`。
- **深读层（分卷）**：按 17 crate、456 篇文档、CI 与构建、测试与证据、公理与融洽性分卷深读；
  每卷在 `inventory/coverage.md` 登记“已全文精读／机器解析＋定点核验”，不混用。
- **残余**：无法取得或未逐行深读的文件逐项登记原因；不以“已抽样”表述为“已全量”。

### 1.4 建议而非实施

本 spec 的交付是建议书与账本。任何 SA 建议的实施须另立批次或复用 001 任务，并按 AGENTS.md §5
走 G0—G5；未批准的建议不得改动产品代码、公理、ADR 与门禁。

## 2. User Scenarios & Testing

### User Story 1 - 覆盖面可核验（Priority: P1）

打开 `inventory/file-ledger.tsv`，能看到每个跟踪文件的角色、行数、所属域与结论或残余标记；
不存在静默跳过的文件。

**Independent Test**: `counts --spec 006` 通过；抽取任意 50 个路径，均可在台账与 `coverage.md` 中定位。

### User Story 2 - 一致性可计算（Priority: P1）

文档、代码、门禁、公理四层之间的引用与声明可机器对账：FR↔任务↔Check、ADR↔条款、
公理↔门禁、标准↔判定；矛盾与悬空引用逐条列出。

**Independent Test**: `traceability --spec 006`、`coherence --phase pre --spec 006`、
`standards-baseline`、`arch-check` 均通过或给出已登记反例；交叉引用扫描输出为空或逐条登记。

### User Story 3 - 建议可逐条批准（Priority: P1）

建议书每条 SA 含问题、证据、标准依据、代价、承担者、失效条件、回退与批准状态；
无“无落点”建议；明确不做清单逐条可批。

**Independent Test**: `recommendation.md` 建议表编号连续；抽查 10 条可回到证据路径与行号。

### Edge Cases

- 门禁需要网络或凭据（`code-scanning`、`check-actions --online`）时：登记阻塞，不伪造通过。
- 覆盖率工具链不可用（gnullvm 无 `llvm-tools-preview`）时：登记缺口并给出 msvc 通道复现命令。
- 二进制资产（PNG／TTF／OTF）不作逐字节语义审计，按来源、许可、SHA-256 与派生脚本审计。

## 3. FR 承接与追溯

006 不新设 FR，复用 001 的 FR 编号（与 004／005 同口径）。承接子集：

| FR | 承接理由 | 主要任务 |
|---|---|---|
| FR-761 | Check 证据五态与证据链自审 | SAU-001／002／004／008／009 |
| FR-762 | 覆盖率试点与测量可复现 | SAU-007／010 |
| FR-763 | ADR 已知限制／失效条件 | SAU-005／012 |
| FR-779 | 标准基线单一事实源 | SAU-011 |
| FR-828 | Rust-only 工具链与门禁 | SAU-003／006 |

## 4. 非目标与明确不做

1. 不重做 004／005 已结论的对齐研判；本 spec 只审“本仓自身”。
2. 不把审计结论直接写成产品需求；转化须经用户批准并落 001 任务。
3. 不引入新依赖、新 crate、新平台、新工具链通道。
4. 不审 DuckDB 引擎与 SQL 实现细节（§1.2）。
5. 不审 AI 披露、伦理披露与政策合规（用户明示略过）。
6. 不以“行业惯例／最佳实践”替代本仓证据与威胁模型（AGENTS.md §1.3）。

## 5. 完成定义

1. `inventory/file-ledger.tsv` 覆盖 1274 个跟踪文件且可核验；
2. `specs/006-whcode-full-self-audit/inventory/evidence/` 含门禁族实跑输出与时间戳；
3. `recommendation.md` 含 SA-001 起的建议登记、明确不做清单、批准状态；
4. `counts --spec 006`、`traceability --spec 006`、`coherence --phase pre --spec 006`、
   `knowing-first`、`docs-style`、`eol` 通过；
5. 未取得项（CI 实跑、Code Scanning、覆盖率通道）逐条登记；
6. 每条建议有证据、代价、失效条件与回退；无反例未登记。

## 6. 风险与回退

| 风险 | 概率 | 代价 | 缓解 | 回退 |
|---|---|---|---|---|
| 单会话无法逐行深读 23 万行 | 高 | 结论粒度不均 | 机器台账＋分卷深读＋残余登记 | 残余项转为后续批次任务 |
| 门禁实跑耗时长或失败 | 中 | 基线不完整 | 后台构建、失败逐条归因 | 登记阻塞，不以本地代替 CI |
| 覆盖率通道不可用 | 中 | FR-762 无法复核 | 先试 gnullvm，再试 msvc 通道 | 登记缺口并给复现命令 |
| 建议与既有 ADR 冲突 | 中 | 返工 | 先查 ADR 再写建议 | 建议降级为“复审触发”条目 |
