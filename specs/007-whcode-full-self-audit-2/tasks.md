---
description: “007 任务账本：WHCode 全仓自审（第二轮，扩审 DuckDB／SQL）”
---

# Tasks: WHCode 全仓自审与建议（007）

**Input**：`specs/007-whcode-full-self-audit-2/`（spec.md、plan.md、checklist.md）

**账本约定**：本文件是 007 的独立账本。001／004／005／006 不回改；建议的实施在批准后记录于
`inventory/approvals.md` 与 `inventory/implementation-plan.md`。
007 复用 001 的 FR 编号（FR-761／762／763／779／828），不新设 FR。

**编号**：`SBU-nnn` 为本变更任务；`SBC-nnn` 为检查点；两者一一对应（SBU-nnn ↔ SBC-nnn）。

**计数声明**：任务 12 条（SBU-001—SBU-012）；Check 12 条（SBC-001—SBC-012）。

## 全局执行前置：知难行易（任务认知卡）

依据宪法原则 X 与 `docs/guides/knowing-before-doing.md`：

1. 每个未勾选任务块内必须有一行认知卡（方向、目标、判据、非目标）；歧义标 `[须提问]`。
2. 已勾选任务以来源 FR、Check 与实现记录作为最小“知”证据（NFR-220）。
3. 任务只在对应 SBC 取得 `exercised` 或更高证据后勾选；建议未批准不进入实施。

## P0 台账与基线（SBU-001—SBU-002）

- [x] SBU-001（FR-761）全量文件台账：Rust 工具解析 1394 个跟踪文件（角色、行数、分类、Rust 符号
  或文档标题），产出 `inventory/file-ledger.tsv`；覆盖率核验可判定重复、缺台账、缺行。
  **落点**：`inventory/file-ledger.tsv`。
  **状态（2026-12-29）**：完成；1394 行数据＋表头＝`git ls-files` 1394；Rust 440 个／244,872 行、
  Markdown 479 篇／66,114 行、SQL 31 个。
  （任务认知卡：方向＝先证明覆盖面再谈结论；目标＝每个文件有角色与去向；判据＝路径集合相等且可核验；非目标＝不逐字节审二进制资产）

- [x] SBU-002（FR-761）门禁基线实跑：`fmt --check`、`clippy -D warnings`、`test`（跳过 `extreme_scale`）
  与 xtask 门禁族逐条执行，输出归档 `inventory/evidence/`；失败逐条归因，需网络／凭据的登记阻塞。
  **落点**：`inventory/evidence/`、`inventory/coverage.md`。
  **状态（2026-12-29）**：完成；fmt／clippy 绿；test 2584 passed／20 ignored／1 failed（并行会话未提交
  文件导致品牌契约红，HEAD 绿）；xtask 门禁族 20 项绿（含 coherence mid／end、ui-matrix、e2e-scenarios、
  code-scanning 0 open、tui-smoke 3 项 PASS）；覆盖率见 `inventory/coverage.md` §2。
  （任务认知卡：方向＝先取可复现基线；目标＝每条门禁有实跑证据；判据＝输出可追溯且缺口登记；非目标＝不以本地结果冒充 CI）

## P1 分卷深读（SBU-003—SBU-011）

- [x] SBU-003（FR-828）源码层全量静态审计：对 440 个 Rust 文件规则化扫描 `unsafe`、`unwrap`／
  `expect`／`panic!`、`todo!`／`unimplemented!`、`TODO`／`FIXME`、`#[allow]`、`dbg!`、库内
  `println!`、错误处理形态、有界性证据、句柄释放、日志脱敏与凭据路径。
  **落点**：`inventory/findings.tsv`（F-007、F-008、F-010）、`inventory/dossiers.md`（§1）。
  **状态（2026-12-29）**：完成；零 `unsafe` 块（`prod_unsafe` 14 处均为字符串／标识符命中）；
  库层 `eprintln` 已清零（SA-008）；`missing_docs` 实测 12／15（F-007）；台账生产区边界失真（F-008）。
  （任务认知卡：方向＝用全量规则扫描代替不可行的逐行人工；目标＝风险面清单；判据＝命中可回到行号；非目标＝不以计数代替判断）

- [x] SBU-004（FR-763）文档全量审计：479 篇 Markdown 的结构、交叉引用、链接有效性、标准引用、
  文风、时效、声明与代码事实一致性；ADR 的已知限制／失效条件与复审触发。
  **落点**：`inventory/findings.tsv`（F-001—F-004、F-012）、`inventory/dossiers.md`（§2）。
  **状态（2026-12-29）**：完成；相对链接 9 条失效均在历史 artifact；ADR 编号连续（001—146）；
  guides 索引无遗漏；CONTRIBUTING／SECURITY／README 三处事实陈述与发布事实矛盾；CHANGELOG 未覆盖
  2026-12-28 之后提交。
  （任务认知卡：方向＝文档是承诺，须与代码对账；目标＝矛盾与悬空引用清单；判据＝可定位到文件与行；非目标＝不做文风改写）

- [x] SBU-005（FR-828）CI／构建／发布／工具链审计：6 个工作流、action 版本与 SHA、缓存键、
  平台矩阵、打包与安装验证、deny／rustfmt／toolchain 配置、LLVM-only 与无 Python 判定、
  依赖与许可合规。
  **落点**：`inventory/findings.tsv`（F-005、F-011）、`inventory/dossiers.md`（§3）。
  **状态（2026-12-29）**：完成；check-actions／workflows／python-inventory／toolchain-no-python／
  toolchain-llvm-only 均绿；Dependabot PR #31 未合并（F-011）；发布包未随附 DuckDB MIT 许可（F-005）。
  （任务认知卡：方向＝交付链是否可复现；目标＝缺口与漂移清单；判据＝配置与文档一致；非目标＝不改 CI）

- [x] SBU-006（FR-828）DuckDB 引擎载荷与 SQL 实现扩审：`vendor/duckdb/**` 载荷与 SHA256、
  `fetch-duckdb` 校验与安全解包、版本单一事实源、`whcode-store` 的 SQL 参数绑定、31 个迁移的
  VARIANT 规则与编号策略、schema 校验和、连接与写者服务治理。
  **落点**：`inventory/findings.tsv`（F-006、F-014）、`inventory/dossiers.md`（§4）。
  **状态（2026-12-29）**：完成；载荷与缓存归档 SHA256 与 PROVENANCE／常量一致；参数绑定 208 处、
  动态 SQL 仅常量标识符与 `quote_identifier`；0028—0049 预留有文档说明；旧版载荷与缓存残留（F-006）。
  （任务认知卡：方向＝扩审第三方引擎与 SQL 边界；目标＝许可、校验、注入与迁移规则清单；判据＝哈希与行号可复核；非目标＝不重写 SQL）

- [x] SBU-007（FR-762）测试与证据链审计：`tests/` 组织、契约测试、证据态、`checklist` 声明、
  `artifacts/` 归档、覆盖率可复现性、ADR-037 唯一入口纪律。
  **落点**：`inventory/findings.tsv`（F-009）、`inventory/dossiers.md`（§5）。
  **状态（2026-12-29）**：完成；2584 测试／20 ignored 均带理由；555 Check 中 3 条 missing（001 517／518／555）、
  004 1 条 missing（ZC-023，到期日 2027-06-30）；工作树红灯归因并行会话（F-009）；HEAD CI 绿。
  （任务认知卡：方向＝证据是否真的存在；目标＝证据链断点清单；判据＝每个 Check 有证据或缺口；非目标＝不补写测试）

- [x] SBU-008（FR-761）公理与融洽性体系审计：54 条 `COH-`、`axioms.toml`、`symbols.toml`、
  Γ 规则、可判定片段、反例台账、充分性判据与层级声明。
  **落点**：`inventory/dossiers.md`（§6）、`inventory/findings.tsv`。
  **状态（2026-12-29）**：完成；`coherence end --strict` 绿（54 条、satisfied 38、unknown 16、registered 0、
  unregistered 0）；004／005／006 的 pre 均绿。
  （任务认知卡：方向＝治理体系是否自洽；目标＝未落地公理与判定空洞清单；判据＝可计算；非目标＝不新增公理）

- [x] SBU-009（FR-762）资源与缓存审计：NFR 预算、`artifacts/` 测量报告、线程／句柄／RSS、
  并发执行器、有界队列、取消与超时、测量纪律、`target/` 与缓存清理触发。
  **落点**：`inventory/findings.tsv`（F-006）、`inventory/dossiers.md`（§7）。
  **状态（2026-12-29）**：完成；NFR-201 余量 2.2%（规则见 resource-budget §4）；target 84.06 GiB
  超 §7.2 阈值；vendor 旧版载荷与缓存残留 321 MB；release 主程序 28.33 MiB。
  （任务认知卡：方向＝资源铁律是否有实测支撑；目标＝预算漂移与缺口清单；判据＝报告可定位；非目标＝不重跑全部基准）

- [x] SBU-010（FR-779）标准对齐联网核验：`standards-baseline.md` 每条登记核验现行版本、
  判定是否成立、停用登记是否准确；缺口与误判逐条列出。
  **落点**：`inventory/standards-check.md`。
  **状态（2026-12-29）**：完成；9 组核验一致（12207:2026、25010:2023、29148:2018／DIS 40.60、
  42010:2022、9945:2026、DuckDB 2.0.1、Rust 1.101.0、LSP 3.18、MCP 2025-11-25、SPDX 3.0.1）；
  头注核验日期滞后（F-012）。
  （任务认知卡：方向＝版本事实以官方页为准；目标＝登记表准确性；判据＝来源可点开；非目标＝不宣称认证）

- [x] SBU-011（FR-761）安全与隐私审计：CodeQL 配置与告警、威胁模型、凭据与日志、路径包含、
  SSRF／TLS、权限与审批、沙箱声明、远程与 SSH 面。
  **落点**：`inventory/dossiers.md`（§8）。
  **状态（2026-12-29）**：完成；code-scanning 0 open；无凭据入库；零 `unsafe` 可复核；
  库层诊断走统一通道；`#[expect]` 带原因。
  （任务认知卡：方向＝安全措施须有威胁模型与代价；目标＝声明与实现差距；判据＝可复现；非目标＝不以合规替代分析）

## P2 建议书收口（SBU-012）

- [x] SBU-012（FR-763）建议书与四件套收口：SB-001 起逐条建议（问题、证据、标准依据、代价、
  承担者、失效条件、回退、优先级、批准状态）；明确不做清单；`coherence end --strict` 通过。
  **落点**：`recommendation.md`、`inventory/recommendations.tsv`、`inventory/approvals.md`。
  **状态（2026-12-29）**：完成；SB-001—SB-016 共 16 条，已逐条批准（全部批准）；明确不做 5 条；
  证据与复算命令见建议书 §7；四件套与账本一致。
  （任务认知卡：方向＝结论必须可逐条批准；目标＝可执行建议集；判据＝每条可回到证据；非目标＝不代替用户决策）
