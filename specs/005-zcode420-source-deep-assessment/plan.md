# 执行计划：ZCode 4.2.0 源码级深度研判与建议（005）

- **依据**：`spec.md`、`docs/guides/zcode4-alignment.md`、`docs/guides/knowing-before-doing.md`、
  `docs/guides/standards-baseline.md`、ADR-086（公理层级）、ADR-105（对齐总纲）、ADR-123（4.2.0 基线）。
- **账本**：本变更为独立账本（`tasks.md` 的 `ZR-` 条目、`checklist.md` 的 `ZRC-` 检查点）。
  001 与 004 不回改；005 只新增自己的账本，必要时在建议书中提出对 004 的逐面重开建议。
- **平台与预算**：验收目标不变（Windows 11 amd64 gnullvm）；不因本变更放宽任何铁律。

## 1. 基线与现状

| 事实 | 取值 | 来源 |
|---|---|---|
| 上游基线 | ZCode `4.2.0`，commit `82a618d4`（无 tag） | `local/zcode-src`、004 spec |
| 上游文本文件 | 14916 个，约 152.3 MB | `local/zcode-audit/all-files.tsv` |
| 上游角色分布 | 源码 6453（1 506 044 行）、测试 3369（852 970 行）、文档 2867（660 259 行）、JSON 夹具 1376、shell 239 | `local/zcode-audit/digest.tsv` |
| 本仓规模 | 17 crate、约 22 万行 Rust | `crates/*/` |
| 本仓持久化 | DuckDB schema v52、24 类事件、约 30 张表／视图 | `crates/whcode-store/migrations/`、`crates/whcode-domain/src/event.rs` |
| 既有对齐账本 | 004：143 面、572 格；ZA-001—040 | `specs/004-zcode420-full-alignment/` |

**结论**：上游体量约为本仓的 7 倍（按行数），且大量是测试、夹具与文档；研读的重点不是“逐行等量”，
而是把每个文件的角色与机制定位清楚，把机制结论压到可判定的建议上。

## 2. 研读方法

### 2.1 五层证据

1. **全量解析层**：单趟 awk 对 14916 个文本文件逐个提取角色、行数、导出符号（代码）或标题（文档），
   产出 `digest.tsv`；每个文件恰好属于一个批次（176 批）。
2. **批次台账层**：批次网格 `batches/bNNN.files` 与 `batches/bNNN.md`；覆盖率由脚本核验
   （`COVERAGE_OK` 或逐项登记）。
3. **域级档案层**：8 域档案，每域含上游机制、本仓对照、差距、冲突与建议；结论引用路径与行号。
4. **人工一手层**：对 turn 状态机、协议分层、能力地图、设计系统、架构策略等核心文件，
   由主会话直接阅读原文，不依赖代理摘要。
5. **建议层**：`REC-nnn` 登记，逐条给出证据、落点、代价、风险、回退与批准状态。

### 2.2 物理约束与校准（D-005-04）

子代理实测：单轮工具调用 12—27 分钟、约 4.5 万 token（读 30 行与写一个文件各测一次）。
按此速率，14916 个文件逐行交给代理需数千小时。因此：

- 全量覆盖由脚本完成，逐文件可核验；
- 语义深读优先核心机制文件与域级档案；
- 未被语义深读的文件在台账中标“结构化”，不冒充“已读全文”；
- 建议书中所有结论必须能回到已读原文或可复现命令，不以代理摘要作唯一证据。

### 2.3 批次网格

- `local/zcode-audit/all-files.tsv`：路径与字节数，14916 行；
- `local/zcode-audit/batches/bNNN.files`：176 个批次清单，每批 ≤140 文件且 ≤1 MB；
- `local/zcode-audit/batches/bNNN.md`：批次台账（代理产出，逐文件一行）；
- `local/zcode-audit/verify-coverage.sh`：覆盖率核验（重复、缺台账、缺行）。

## 3. 建议书结构

`recommendation.md` 固定章节：

0. 摘要（结论先行）；
1. 方法与证据（覆盖口径、证据层级、未取得项）；
2. 上游全景（产品能力地图、架构治理、Agent 核心、工具与权限、LLM、协议、UI、扩展、文档）；
3. 本仓现状（17 crate、事件与表、门禁、UI、i18n、资源）；
4. 对照研判（结构性优势、结构性风险、004 覆盖度判定）；
5. 建议登记（REC-001 起，六类）；
6. 明确不做清单；
7. 004 重开建议（逐面）；
8. 公理与平台边界提案（如有）；
9. 实施路线（批次、依赖、成本）；
10. 风险与回退；
11. 三重时间；
12. 待批决策清单。

## 4. 阶段划分

```text
P0 研读与建议（ZR-001—ZR-006）
  ├─ 全量解析与批次网格
  ├─ 域级档案
  ├─ 建议登记
  ├─ 建议书正文
  ├─ 逐条批准
  └─ 四件套与门禁
P1 建议实施（ZR-007—ZR-012，批准后激活）
  ├─ 机制移植与协议对齐
  ├─ 设计系统
  ├─ 工程改进
  ├─ 004 重开处置
  ├─ 公理与平台边界 ADR
  └─ 收口与证据
```

- **P0 先于 P1**：未取得批准的建议不得进入 P1；P1 各批次只承接已批准的 REC 条目。
- **004 不回改**：004 的重开只由 ZR-010 按其自身账本流程修改；005 只提供建议与证据。
- **不并行写同一文件**：P1 批次按 crate／文档分区，共享文件只追加。

## 5. 文件所有权

| 批次 | 主责路径 | 只读 |
|---|---|---|
| P0 | `specs/005-*`、`local/zcode-audit/*`、`docs/guides/zcode4-alignment.md` | 产品代码 |
| P1 机制 | `crates/whcode-app`、`whcode-runtime`、`whcode-domain`、`whcode-tools` | 前端 |
| P1 设计系统 | `crates/whcode-domain::theme_tokens`、`whcode-gui`、`whcode-tui`、`whcode-web` | store |
| P1 工程 | `crates/whcode-dev`、`.github/workflows/`、`tests/` | 产品代码 |
| P1 重开 | `specs/004-*`、`docs/matrices/*` | 实现 |
| P1 收口 | 门禁、账本、CHANGELOG | 全部只读 |

## 6. 门禁与证据

每批最低门禁：

```powershell
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts --spec 005
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability --spec 005
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre --spec 005
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first --spec 005
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol
```

涉及产品代码时追加 `fmt`／`clippy`／`test`；涉及前端追加 `frontend-budget`；涉及资源追加
`measure-resources`；涉及并发附设计档案与同夹具测量；涉及 i18n 追加 `i18n-po --check`。

**证据纪律**：CI 未实际运行时按 ADR-037 登记缺口；本地结果只作复现；每个 ZRC 的证据落
`artifacts/` 或 `specs/005-*/inventory/`，并在 `checklist.md` 引用同一路径。

## 7. 风险与回退

| 风险 | 触发 | 缓解 | 回退 |
|---|---|---|---|
| 覆盖口径被误读为逐行全量 | 建议书表述不精确 | §1 明示脚本层与语义层；台账标“结构化” | 补读指定文件并更新台账 |
| 代理档案质量不稳 | 生成慢、摘要浅 | 人工一手核验核心文件；结论必须有路径与行号 | 丢弃不可回溯的条目 |
| 建议越权 | 未批准即实施 | D-005 逐条批准；P1 只承接已批准 REC | 回退未批准改动 |
| 004 账本被误改 | 重开建议越过批准 | ZR-010 独立批次；未批准不改 004 | 以 004 原文件为准恢复 |
| 公理提案破坏层级 | 绕过 ADR | 先提案后 ADR；公理条目登记 | 撤销提案，维持现行公理 |
| 云依赖面无法验证 | 无服务端证据 | 标 `[待验证]`；默认关闭、可撤销 | 登记为有意差异或不提供 |

## 8. 正负和解

- **正面**：从“面级清单”升级为“机制级判断”；建议逐条可批、可回退；004 的处置获得源码层复核。
- **负面**：全量解析与人工核验成本高；部分结论受限于无云端证据；建议书篇幅大，维护成本上升。
- **承担者**：主会话（研读与撰写）、域代理（档案）、用户（逐条批准）。
- **和解理由**：继续只做面级对齐会让“为什么这样对齐、哪些不该对齐”长期悬置；源码级研判能在不伪造证据的前提下给出方向与取舍。

## 9. 三重时间

- **过去来源**：ADR-105 的四态方法、ADR-123 的 4.2.0 基线、004 的 143 面矩阵、research 的两轮对比。
- **现在证据**：14916 文件解析、176 批网格、8 域档案、人工一手阅读、005 门禁。
- **将来失效条件**：上游 commit 变化；ADR-026／131 修订；平台范围或铁律修订；005 建议被否决或替代；
  工具链或 DuckDB 升级。任一发生即触发本计划复审。
