# 验收清单：WHCode 全仓自审与建议（006-whcode-full-self-audit）

- **账本约定**：本清单是 006 独立账本的检查点视图，与 `tasks.md` 一一对应（SAU-nnn ↔ SAC-nnn）。
  001／004／005 不回改；建议实施须另批。
- **证据态**：`missing`／`unobserved`／`present`／`wired`／`exercised`／`outcome-supported`／`not-applicable`；
  格式 `SAC-nnn: [state]`。勾选通过的态不得低于 `exercised`；态由门禁校验，不得手改。
- **判定纪律**：任一判据未满足即不得勾选；未取得证据写“未取得”。
- **计数声明**：Check 12 条（SAC-001—SAC-012）。

## P0 台账与基线

- [x] SAC-001: [exercised] 台账行数与 `git ls-files` 相等；每个文件有角色、行数与分类；覆盖率核验可判定重复、缺台账、缺行（来源：Task SAU-001，FR-761）——`inventory/file-ledger.tsv` 1274 行＋表头，`LEDGER_OK files=1274`；工具 `crates/whcode-dev/examples/audit_ledger.rs` clippy 零告警
- [x] SAC-002: [exercised] 门禁族逐条实跑并归档；每条有命令、时间戳、退出码；需网络／凭据者登记阻塞（来源：Task SAU-002，FR-761）——`specs/006-whcode-full-self-audit/inventory/evidence/` 18 项输出；clippy 绿、coverage 绿（需 PATH）、code-scanning 0 open、coherence end 绿；test 2484／20／2；CI 未运行登记缺口

## P1 分卷深读

- [x] SAC-003: [exercised] 374 个 Rust 文件完成规则扫描；命中逐条带路径与行号；零 `unsafe` 结论可复核（来源：Task SAU-003，FR-828）——`inventory/findings.tsv` F-004—F-006、F-019；生产区 expect 75、unwrap 5、panic 1、allow 12、unsafe 块 0
- [x] SAC-004: [exercised] 17 个 crate 各一节档案；分层与职责结论可回溯；与 `architecture.toml` 对账（来源：Task SAU-004，FR-761）——`inventory/dossiers.md` §1；`arch-check` OK；豁免 6 条带 reason／review
- [x] SAC-005: [exercised] 456 篇文档有结论或残余标记；悬空引用与矛盾逐条列出；ADR 失效条件节合规（来源：Task SAU-005，FR-763）——`dossiers.md` §2；失效链接 9 条均在历史 artifact；矛盾 2 处（F-011、F-012）；`adr-limits` 绿（81＋63）
- [x] SAC-006: [exercised] 7 个工作流与构建／发布配置逐条对账；action 版本与 SHA 合规；LLVM-only 与无 Python 判定成立（来源：Task SAU-006，FR-828）——`dossiers.md` §3；`check-actions`／`workflows`／`toolchain-*` 绿；BSD python3 例外未登记（F-015）
- [x] SAC-007: [exercised] 测试目标与契约测试清单齐备；Check 证据链断点逐条登记；覆盖率可复现性或缺口说明（来源：Task SAU-007，FR-762）——`dossiers.md` §4；2484 测试、20 ignored 带理由；555 Check 中 537 非 missing；coverage 90.22%／90.58%（F-009）
- [x] SAC-008: [exercised] 57 条公理逐条有判定程序或登记为不可判定；反例台账六字段合规；融洽性三阶段可计算（来源：Task SAU-008，FR-761）——`dossiers.md` §5；54 条 `COH-`、end satisfied 35、registered 3、unregistered 0；3 条 open soft 反例（F-008）
- [x] SAC-009: [exercised] 安全与隐私风险逐条有威胁模型与证据；阻塞项（CodeQL／网络）登记（来源：Task SAU-009，FR-761）——`dossiers.md` §6；code-scanning 0 open；无凭据入库；库层 eprintln 16 处（F-019）
- [x] SAC-010: [exercised] NFR 预算与实测对照表齐备；过期报告与缺口登记；并发有界性有证据（来源：Task SAU-010，FR-762）——`dossiers.md` §7；NFR 四条 passed、NFR-201 余量 <3%（F-010）；有界通道 18 处、mpsc 6 处为一次性信号
- [x] SAC-011: [exercised] 标准基线每条核验现行版本与判定；官方来源与取读日期可点开；无法核验标 `[待验证]`（来源：Task SAU-011，FR-779）——`inventory/standards-check.md` 8 组一致、2 条可补行（F-014）

## P2 建议书收口

- [x] SAC-012: [exercised] 建议编号连续、无无落点条目；每条含证据、代价、失效条件与回退；`coherence end --strict` 通过；四件套一致（来源：Task SAU-012，FR-763）——`recommendation.md` SA-001—SA-013；`inventory/recommendations.tsv`；coherence end 绿；明确不做 7 条
