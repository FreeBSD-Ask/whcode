# 验收清单：WHCode 全仓自审与建议（007-whcode-full-self-audit-2）

- **账本约定**：本清单是 007 独立账本的检查点视图，与 `tasks.md` 一一对应（SBU-nnn ↔ SBC-nnn）。
  001／004／005／006 不回改；建议的实施在批准后记录于 `inventory/approvals.md`。
- **证据态**：`missing`／`unobserved`／`present`／`wired`／`exercised`／`outcome-supported`／`not-applicable`；
  格式 `SBC-nnn: [state]`。勾选通过的态不得低于 `exercised`；态由门禁校验，不得手改。
- **判定纪律**：任一判据未满足即不得勾选；未取得证据写“未取得”。
- **计数声明**：Check 12 条（SBC-001—SBC-012）。

## P0 台账与基线

- [x] SBC-001: [exercised] 台账行数与 `git ls-files` 相等；每个文件有角色、行数与分类；覆盖率核验可判定重复、缺台账、缺行（来源：Task SBU-001，FR-761）——`inventory/file-ledger.tsv` 1394 行＋表头，`LEDGER_OK files=1394`；Rust 440／244,872 行、Markdown 479／66,114 行、SQL 31
- [x] SBC-002: [exercised] 门禁族逐条实跑并归档；每条有命令、时间戳、退出码；需网络／凭据者登记阻塞（来源：Task SBU-002，FR-761）——`inventory/evidence/` 门禁输出；fmt／clippy 绿、test 2584／20／1（工作树红归因并行会话）、coherence mid／end 绿、code-scanning 0 open、ui-matrix 149／90／23、tui-smoke 3 项 PASS

## P1 分卷深读

- [x] SBC-003: [exercised] 440 个 Rust 文件完成规则扫描；命中逐条带路径与行号；零 `unsafe` 结论可复核（来源：Task SBU-003，FR-828）——`inventory/findings.tsv` F-007、F-008、F-010；`dossiers.md` §1；`prod_unsafe` 14 处均为字符串／标识符命中
- [x] SBC-004: [exercised] 479 篇文档有结论或残余标记；悬空引用与矛盾逐条列出；ADR 失效条件节合规（来源：Task SBU-004，FR-763）——`dossiers.md` §2；失效链接 9 条均在历史 artifact；ADR 编号 001—146 连续；`adr-limits` 绿（84＋63）；矛盾 4 处（F-001—F-004）
- [x] SBC-005: [exercised] 6 个工作流与构建／发布配置逐条对账；action 版本与 SHA 合规；LLVM-only 与无 Python 判定成立（来源：Task SBU-005，FR-828）——`dossiers.md` §3；`check-actions`／`workflows`／`toolchain-*` 绿；许可缺口 F-005；Dependabot PR F-011
- [x] SBC-006: [exercised] DuckDB 载荷与 SQL 逐项核验；哈希可复核；参数绑定与 VARIANT 规则有证据（来源：Task SBU-006，FR-828）——`dossiers.md` §4；载荷与缓存归档 SHA256 与 PROVENANCE／常量一致；`params!` 208 处；迁移 31 个、0028—0049 预留有说明
- [x] SBC-007: [exercised] 测试目标与契约测试清单齐备；Check 证据链断点逐条登记；覆盖率可复现性或缺口说明（来源：Task SBU-007，FR-762）——`dossiers.md` §5；2584 测试、20 ignored 带理由；555 Check 中 3 条 missing、004 1 条 missing（到期日 2027-06-30）
- [x] SBC-008: [exercised] 54 条公理逐条有判定程序或登记为不可判定；反例台账六字段合规；融洽性三阶段可计算（来源：Task SBU-008，FR-761）——`dossiers.md` §6；`coherence end --strict`：satisfied 38、unknown 16、registered 0、unregistered 0
- [x] SBC-009: [exercised] NFR 预算与实测对照表齐备；过期报告与缺口登记；并发有界性有证据（来源：Task SBU-009，FR-762）——`dossiers.md` §7；NFR-201 余量 2.2%；target 84.06 GiB 超阈值；vendor 旧版残留 321 MB
- [x] SBC-010: [exercised] 标准基线每条核验现行版本与判定；官方来源与取读日期可点开；无法核验标 `[待验证]`（来源：Task SBU-010，FR-779）——`inventory/standards-check.md` 9 组一致；F-012 头注日期滞后
- [x] SBC-011: [exercised] 安全与隐私风险逐条有威胁模型与证据；阻塞项（网络）登记（来源：Task SBU-011，FR-761）——`dossiers.md` §8；code-scanning 0 open；无凭据入库；库层诊断走统一通道

## P2 建议书收口

- [x] SBC-012: [exercised] 建议编号连续、无无落点条目；每条含证据、代价、失效条件与回退；`coherence end --strict` 通过；四件套一致（来源：Task SBU-012，FR-763）——`recommendation.md` SB-001—SB-012；`inventory/recommendations.tsv`；coherence end 绿；明确不做 5 条
