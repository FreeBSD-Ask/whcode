---
description: “006 任务账本：WHCode 全仓自审与建议”
---

# Tasks: WHCode 全仓自审与建议

**Input**: `specs/006-whcode-full-self-audit/`（spec.md、plan.md、checklist.md）

**账本约定**：本文件是 006 的独立账本。001／004／005 不回改；建议的实施须另批。
006 复用 001 的 FR 编号（FR-761／762／763／779／828），不新设 FR。

**编号**：`SAU-nnn` 为本变更任务；`SAC-nnn` 为检查点；两者一一对应（SAU-nnn ↔ SAC-nnn）。

**计数声明**：任务 12 条（SAU-001—SAU-012）；Check 12 条（SAC-001—SAC-012）。

## 全局执行前置：知难行易（任务认知卡）

依据宪法原则 X 与 `docs/guides/knowing-before-doing.md`：

1. 每个未勾选任务块内必须有一行认知卡（方向、目标、判据、非目标）；歧义标 `[须提问]`。
2. 已勾选任务不补写：以来源 FR、Check 与实现记录作为最小“知”证据（NFR-220）。
3. 任务只在对应 SAC 取得 `exercised` 或更高证据后勾选；建议未批准不进入实施。

## P0 台账与基线（SAU-001—SAU-002）

- [x] SAU-001（FR-761）全量文件台账：Rust 工具解析 1274 个跟踪文件（角色、行数、分类、Rust 符号
  或文档标题），产出 `inventory/file-ledger.tsv`；覆盖率核验可判定重复、缺台账、缺行。
  **落点**：`crates/whcode-dev/examples/audit_ledger.rs`、`inventory/file-ledger.tsv`。
  **状态（2026-12-27）**：完成；`LEDGER_OK files=1274`，1275 行（含表头）＝ 1274 ＋ 表头；
  clippy `-p whcode-dev --all-targets -D warnings` 零告警；rustfmt 通过。
  （任务认知卡：方向＝先证明覆盖面再谈结论；目标＝每个文件有角色与去向；判据＝路径集合相等且可核验；非目标＝不逐字节审二进制资产）

- [x] SAU-002（FR-761）门禁基线实跑：`fmt --check`、`clippy -D warnings`、`test`（跳过 `extreme_scale`）
  与 xtask 门禁族逐条执行，输出归档 `specs/006-whcode-full-self-audit/inventory/evidence/`；失败逐条归因，需网络／凭据的登记阻塞。
  **落点**：`specs/006-whcode-full-self-audit/inventory/evidence/`、`inventory/coverage.md`。
  **状态（2026-12-27）**：完成；clippy 绿（46.6 s）、18 项 xtask 门禁绿、code-scanning 0 open、
  coverage 90.22%／90.58%（需 llvm-mingw PATH）、coherence mid／end 绿；test 2484 passed／20 ignored／
  2 failed（品牌契约仍红、004 许可证已由并行会话转绿）；fmt 仅并行会话未提交文件未格式化；
  CI 未运行按 ADR-037 登记缺口。证据见 `inventory/coverage.md` §2。
  （任务认知卡：方向＝先取可复现基线；目标＝每条门禁有实跑证据；判据＝输出可追溯且缺口登记；非目标＝不以本地结果冒充 CI）

## P1 分卷深读（SAU-003—SAU-011）

- [x] SAU-003（FR-828）源码层全量静态审计：对 374 个 Rust 文件规则化扫描 `unsafe`、`unwrap`／
  `expect`／`panic!`、`todo!`／`unimplemented!`、`TODO`／`FIXME`、`#[allow]`、`dbg!`、库内
  `println!`、错误处理形态、有界性证据、句柄释放、日志脱敏与凭据路径。
  **落点**：`inventory/findings.tsv`（F-004—F-006、F-019）。
  **状态（2026-12-27）**：完成；生产区 expect 75／unwrap 5／panic 1／allow 12（均为非安全类）／
  零 unsafe 块；`Box::leak` 3 处在测试模块；库层 eprintln 约 16 处；残余见 `coverage.md` §4。
  （任务认知卡：方向＝用全量规则扫描代替不可行的逐行人工；目标＝风险面清单；判据＝命中可回到行号；非目标＝不以计数代替判断）

- [x] SAU-004（FR-761）17 crate 分层与架构深读：依赖方向、模块职责、公共 API 面、错误类型、
  文档注释、Cargo 特性、`cfg` 边界、`build.rs` 与装配根。
  **落点**：`inventory/dossiers.md`（§1 架构卷）。
  **状态（2026-12-27）**：完成；17 crate 列表、依赖、行数与观察入档；`arch-check` 对账通过；
  豁免 6 条带 reason／review；无 `missing_docs` 门禁（F-004）。
  （任务认知卡：方向＝先看边界再看实现；目标＝分层纪律与职责漂移清单；判据＝每条结论可回溯；非目标＝不重写设计）

- [x] SAU-005（FR-763）文档全量审计：456 篇 Markdown 的结构、交叉引用、链接有效性、标准引用、
  文风、时效、声明与代码事实一致性；ADR 的已知限制／失效条件与复审触发。
  **落点**：`inventory/dossiers.md`（§2 文档卷）、`inventory/findings.tsv`（F-007、F-011—F-014、F-020）。
  **状态（2026-12-27）**：完成；456 篇逐文件进台账（标题／标题数／链接数）；相对链接 9 条失效均在
  历史 artifact；ADR 编号连续；adr-limits 绿；2 处文档矛盾；标准 2 条可补行；guides 索引无遗漏。
  （任务认知卡：方向＝文档是承诺，须与代码对账；目标＝矛盾与悬空引用清单；判据＝可定位到文件与行；非目标＝不做文风改写）

- [x] SAU-006（FR-828）CI／构建／发布／工具链审计：7 个工作流、action 版本与 SHA、缓存键、
  平台矩阵、打包与安装验证、deny／rustfmt／toolchain 配置、LLVM-only 与无 Python 判定。
  **落点**：`inventory/dossiers.md`（§3 CI 与发布卷）、`inventory/findings.tsv`（F-015）。
  **状态（2026-12-27）**：完成；7 工作流 2944 行；action 全 SHA 固定；check-actions／workflows／
  python-inventory／toolchain-no-python／toolchain-llvm-only 均绿；BSD 通道 python3 例外未登记（F-015）。
  （任务认知卡：方向＝交付链是否可复现；目标＝缺口与漂移清单；判据＝配置与文档一致；非目标＝不改 CI）

- [x] SAU-007（FR-762）测试与证据链审计：`tests/` 组织、契约测试、证据态、`checklist` 声明、
  `artifacts/` 归档、覆盖率可复现性、ADR-037 唯一入口纪律。
  **落点**：`inventory/dossiers.md`（§4 测试与证据卷）、`inventory/findings.tsv`（F-009、F-016、F-017）。
  **状态（2026-12-27）**：完成；2484 测试／20 ignored 均带理由；555 Check 中 537 非 missing；
  覆盖率余量薄（F-009）；CI 未运行登记缺口。
  （任务认知卡：方向＝证据是否真的存在；目标＝证据链断点清单；判据＝每个 Check 有证据或缺口；非目标＝不补写测试）

- [x] SAU-008（FR-761）公理与融洽性体系审计：57 条 `COH-`、`axioms.toml`、`symbols.toml`、
  Γ 规则、可判定片段、反例台账、充分性判据与层级声明。
  **落点**：`inventory/dossiers.md`（§5 公理与融洽性卷）、`inventory/findings.tsv`（F-008）。
  **状态（2026-12-27）**：完成；`coherence end --strict` 绿（54 条、registered 3、unregistered 0）；
  3 条 open soft 反例与字段化缺口入档；45 条目录与 `COH-` 命名空间未混用。
  （任务认知卡：方向＝治理体系是否自洽；目标＝未落地公理与判定空洞清单；判据＝可计算；非目标＝不新增公理）

- [x] SAU-009（FR-761）安全与隐私审计：CodeQL 配置与告警、威胁模型、凭据与日志、路径包含、
  SSRF／TLS、权限与审批、沙箱声明、远程与 SSH 面。
  **落点**：`inventory/dossiers.md`（§6 安全与隐私卷）、`inventory/findings.tsv`（F-019）。
  **状态（2026-12-27）**：完成；code-scanning 0 open；无凭据入库；零 unsafe 可复核；
  库层 eprintln 绕过统一通道（低风险，F-019）；`#[expect]` 6 处带原因。
  （任务认知卡：方向＝安全措施须有威胁模型与代价；目标＝声明与实现差距；判据＝可复现；非目标＝不以合规替代分析）

- [x] SAU-010（FR-762）资源与性能审计：NFR 预算、`artifacts/` 测量报告、线程／句柄／RSS、
  并发执行器、有界队列、取消与超时、测量纪律。
  **落点**：`inventory/dossiers.md`（§7 资源与性能卷）、`inventory/findings.tsv`（F-010）。
  **状态（2026-12-27）**：完成；NFR 四条 passed（2026-12-25 复测，工作树未提交）；
  NFR-201 余量 <3%；mpsc 6 处为一次性信号、有界通道 18 处；thread::spawn 生产区 12 处待按
  NFR-223 复核；release 主程序 28.33 MiB。
  （任务认知卡：方向＝资源铁律是否有实测支撑；目标＝预算漂移与缺口清单；判据＝报告可定位；非目标＝不重跑全部基准）

- [x] SAU-011（FR-779）标准对齐联网核验：`standards-baseline.md` 每条登记核验现行版本、
  判定是否成立、停用登记是否准确；缺口与误判逐条列出。
  **落点**：`inventory/standards-check.md`。
  **状态（2026-12-27）**：完成；8 组核验一致（12207:2026、25010:2023、IEEE 1012-2024、29119 系列、
  42010:2022、29148:2018、POSIX.1-2024／9945:2026、15288:2023）；2 条可补行（F-014）。
  （任务认知卡：方向＝版本事实以官方页为准；目标＝登记表准确性；判据＝来源可点开；非目标＝不宣称认证）

## P2 建议书收口（SAU-012）

- [x] SAU-012（FR-763）建议书与四件套收口：SA-001 起逐条建议（问题、证据、标准依据、代价、
  承担者、失效条件、回退、优先级、批准状态）；明确不做清单；`coherence end --strict` 通过。
  **落点**：`recommendation.md`、`inventory/recommendations.tsv`、`inventory/approvals.md`。
  **状态（2026-12-27）**：完成；SA-001—SA-013 共 13 条，全部待批准；明确不做 7 条；
  证据与复算命令见建议书 §7；四件套与账本一致。
  （任务认知卡：方向＝结论必须可逐条批准；目标＝可执行建议集；判据＝每条可回到证据；非目标＝不代替用户决策）
