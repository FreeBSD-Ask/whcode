# 建议书：WHCode 全仓自审与建议（006）

**日期**：2026-12-27 | **状态**：草案，待逐条批准 | **账本**：`specs/006-whcode-full-self-audit/`
**建议编号**：`SA-001`—`SA-013`（self-audit 独立序列，与 005 的 `REC-` 不互换）

## 0. 摘要

一句话结论：仓库的“门禁—账本—公理—标准”四层治理骨架在本地全量复跑中基本成立
（clippy 绿、18 项 xtask 门禁绿、coherence end 绿、Code Scanning 0 告警、标准基线核验一致），
主要问题集中在**提交树上的两处红灯与两类“慢性债”**：品牌契约字面量（P0 直接修）、
大文件豁免、覆盖率与资源预算的余量过薄、融洽性字段化债务、63 份存量 ADR 缺失效条件节。

三条最高优先级：

1. **SA-001（P0）品牌契约红灯**：`crates/whcode-domain/src/design_tokens.rs:4` 的注释与
   `crates/whcode-web/src/web_css.rs:203` 的生成 CSS 注释含上游产品名字面量，
   `source_no_legacy_brand` 失败；后者还会随 Web 产物分发。改动极小，但属于“门禁红即阻断”。
   （审计末期并行会话已在工作树修改这两处，未提交；以提交树为准仍红。）
2. **SA-002（P1）大文件拆分与豁免只减不增**：`whcode-gui/src/lib.rs` 17,179 行（上限 6,000 的
   2.86 倍）、`bin/serve.rs` 8,108、`web/api.rs` 6,619、`app/turn.rs` 6,584 均走 `arch-check` 豁免；
   豁免本身是设计债，建议分三批拆分并把“豁免数不增”设为门禁。**状态（2026-12-27）：部分落地**——
   `whcode-gui/src/lib.rs` 已由 005 REC-013 拆为 12 个视图／组件模块（最大 panels.rs 1,853 行）＋
   测试文件，豁免移除（arch-check 豁免 6→5 条）；剩 serve.rs／web/api.rs／app/turn.rs 待拆。
   **状态（2026-12-28）：已落地**——三文件经六批拆分全部回到 6,000 行上限内（豁免 6→0），
   第六批按面拆至每文件 ≤3,000 行（根文件 turn.rs 222／api.rs 318／serve.rs 265 行，最大
   `api/tests.rs` 2,900 行），公开 API 路径不变，明细见 `approvals.md`。
3. **SA-003（P1）覆盖率余量与工具链前置提示**：`whcode-app` 90.22%、`whcode-store` 90.58%，
   距 90% 阈值只差 0.22／0.58 个百分点；且 PATH 缺 `llvm-mingw` 时门禁报的是 rustc 链接错误，
   不提示需先 `setup-windows-llvm`。

建议书给出 13 条建议（SA-001—SA-013），已于 2026-12-27 逐条批准（全部批准）；另列明确不做 7 条。

## 1. 方法与证据

### 1.1 基线

- 账本：001（主账本）、004（ZCode 4.2.0 面级对齐）、005（源码级研判）、006（本 spec）。
- 仓库：1274 个跟踪文件；文本 396,095 行；Rust 374 个文件／232,466 行；Markdown 456 篇／63,378 行；
  SQL 31 个；CI 工作流 7 个；ADR 144 份（编号 001—143 连续）；`COH-` 公理 54 条（45 条目录）；
  17 个 crate；schema v53。
- 审计期间 HEAD 从 `3c85d596` 推进到 `513f368d`（并行会话提交 `c6bcffc4`、`a6ea83b2`、`513f368d`）；
  本建议书结论绑定 2026-12-27 的实跑证据与 `specs/006-whcode-full-self-audit/inventory/evidence/`。

### 1.2 覆盖口径

- **机器层（全量）**：`crates/whcode-dev/examples/audit_ledger.rs` 对 `git ls-files` 的 1274 个文件
  逐个解析角色、分类、行数、字节数与规则命中，产出 `inventory/file-ledger.tsv`（`LEDGER_OK files=1274`）。
- **门禁层（实跑）**：fmt／clippy／test（跳过 `extreme_scale`，ADR-082）与 18 项 xtask 门禁逐条执行，
  输出归档 `specs/006-whcode-full-self-audit/inventory/evidence/`；coherence 报告在 `artifacts/coherence/`。
- **深读层（分卷）**：公理全文、标准基线、文档结构、CI 结构、测试统计、资源报告与抽样源码；
  每卷的“已读／机器解析”在 `inventory/coverage.md` 登记。
- **残余**：23 万行 Rust 与 456 篇文档未逐行人工重读，逐项登记（`coverage.md` §4）。
- **排除**：`vendor/duckdb/**`、SQL／schema 逐列实现、`whcode.duckdb*`（用户裁定）。

### 1.3 门禁实跑（2026-12-27）

| 类别 | 结果 |
|---|---|
| 绿 | clippy（46.6 s）、eol、docs-style、counts、traceability、arch-check、adr-limits、knowing-first、standards-baseline、workflows、python-inventory、toolchain-no-python、toolchain-llvm-only、frontend-budget、i18n-po --check、check-actions、cache report、coherence mid／end --strict、code-scanning（0 open）、coverage（90.22%／90.58%） |
| 红 | `source_no_legacy_brand`（F-001，仍红）；审计期间另见 `whcode4_parity` 许可证红与 docs-style 直角引号红，均由并行会话在数十分钟内修复（F-002） |
| 条件绿 | fmt：仅并行会话未提交的 `whcode-tools/src/builtins.rs` 未格式化；本批新增 `audit_ledger.rs` 已格式化 |
| 测试 | 2484 passed／20 ignored／2 failed（其一已转绿）；20 条 ignored 全部带驱动方式说明 |

### 1.4 联网核验

对标准基线 8 组关键行核验官方来源（ISO／IEEE SA／Open Group／IEC），结论全部与登记一致；
另发现两条可补行（DIS 29148 修订在研、ISO/IEC/IEEE 9945:2026 发布）。详见
`inventory/standards-check.md`。

### 1.5 未取得项

- CI 未在本机运行（无 runner）；本地结果按 ADR-037 只作复现与排障，不作验收结论。
- 未联网核验的标准行维持 2026-11-14 复核记录（45 天内），逐条标 `[待验证]` 不适用。
- 二进制资产 134 个按来源／许可／SHA-256 审，不逐字节语义审计。

## 2. 总体判断

| 维度 | 判断 | 依据 |
|---|---|---|
| 门禁机械层 | 强 | 18 项 xtask 门禁绿；coherence end 54 条无未登记反例；clippy 零告警 |
| 零 unsafe 与内存纪律 | 强 | workspace `unsafe_code = "forbid"`；规则扫描 14 处“unsafe”均为标识符／字符串；仅测试 3 处 `Box::leak` |
| 架构边界 | 中 | 17 crate 依赖与 `architecture.toml` 对账通过；但 4 个文件超限豁免，`gui/lib.rs` 17,179 行 |
| 测试与覆盖率 | 中 | 2484 个测试；覆盖率刚过阈值（90.22%／90.58%），余量薄 |
| 证据与账本 | 中 | 555 条 Check 中 537 非 missing；001／004／005 尚有 18／9／1 条 missing；融洽性 3 条 open soft 反例 |
| 文档 | 中 | 链接 9 条失效均在历史 artifact；CHANGELOG 约定与发布事实矛盾；过期快照仍在 guides |
| 公理体系 | 强（但债未清） | 45 条目录＋54 条可执行条目，两套命名空间显式分离；字段化建议（index／scope）未落 |
| 安全与隐私 | 强 | Code Scanning 0 open；无凭据入库；`ca-bundle.pem` 为 CA 包；库层 eprintln 绕过统一通道（低） |
| 资源 | 中 | NFR-202／205／206 余量充足；NFR-201 中位数 97.8% 预算，余量 <3% |
| 标准对齐 | 强 | 8 组联网核验一致；2 条可补行 |
| CI 与发布 | 中 | action 全 SHA 固定；发布标签与版本一致；平台工作流 2,053 行、BSD 通道依赖 python3 未登记为例外 |

## 3. 分域结果

### 3.1 门禁与测试（F-001、F-002、F-009、F-016、F-017）

- **品牌契约红**：`design_tokens.rs:4` 与 `web_css.rs:203` 两处字面量；来自 REC-001 批次。
- **并行漂移**：审计 4 小时内 HEAD 前进 3 次，两次“提交树红→工作树修复”，提示提交前门禁仍有窗口。
- **覆盖率**：两 crate 仅高于阈值 0.22／0.58 个百分点；门禁依赖 PATH 上的 llvm-mingw 且失败提示不明确。
- **账本**：001 18 条 missing、004 9 条、005 1 条；20 条 ignored 全部有理由。

### 3.2 架构与源码（F-003、F-004、F-005、F-006、F-019）

- 最大文件：`gui/lib.rs` 17,179、`bin/serve.rs` 8,108、`web/api.rs` 6,619、`app/turn.rs` 6,584、
  `bin/cui_dispatch.rs` 5,400、`tui/lib.rs` 5,251；`arch-check` 有 4 条行数豁免与 2 条方法豁免，
  `max_public_methods = 24`（豁免 approval 36、remote 31）。
- 生产区 `expect( 75`、`unwrap( 5`、`panic! 1`；抽样点为不变式断言（“至少含 EOF”“已存错误”
  “行内至少两段”），无统一允许清单。
- 测试代码 3 处 `Box::leak`（`turn.rs:6025—6027`）。
- 库层直接 `eprintln!` 约 16 处（app 9、ssh 4、web 1、lsp 1、platform 1），绕过统一日志与脱敏通道。
- 无 `missing_docs` lint；`#[allow]` 生产区 12 处均为非安全类（too_many_arguments、dead_code、
  duplicate_mod、large_enum_variant、match_same_arms），且带说明。

### 3.3 文档与账本（F-007、F-011、F-012、F-013、F-020）

- ADR 144 份，编号连续无缺号；`adr-limits` 81 份新 ADR 合规、63 份存量豁免（无到期日）。
- 456 篇 md 中相对链接 9 条失效，全部在 `artifacts/progress-review-2026-10-23.md`（`file:///d:/...`）。
- `CHANGELOG.md` 头部“0.1.0 不是发布版本”与 `[0.1.0]` 正式发布节、`v0.1.0` 标签（2026-11-17）矛盾。
- `docs/guides/project-status.md` 自标过期（2026-11-21 快照）仍在 guides 目录。
- 标准基线 8 组核验一致；2 条可补行。

### 3.4 公理与融洽性（F-008）

- 54 条 `COH-`：end 阶段 satisfied 35、registered 3、unknown 16、unregistered 0。
- 3 条 open soft 反例：A1-05（5 条已勾 Check 无取证）、A1-06（67 条缺 index）、A1-07（92 条缺 scope）。
- `axiom-system.md` §5 的字段化方案（`index=`／`scope=`／`polarity=`）未落地；45 条目录与
  `COH-` 两套命名空间的分离在文中显式声明，未发现混用。

### 3.5 安全与隐私

- `code-scanning` 实跑：0 条 open（FreeBSD-Ask/whcode）；威胁模型 remote 收窄在 AGENTS §5.2 有登记。
- 跟踪文件中无凭据串（`sk-`／`AKIA` 模式 0 命中）；`.gitignore` 未纳入 `local/sensenova.env`。
- `#[expect]` 标注的 TLS 装配点（cert.rs 4、llm/http/client.rs 2）带原因；`ca-bundle.pem` 为 CA 包。
- 低风险项：库层 eprintln 绕过统一脱敏通道（F-019）；BSD 通道调用系统 python3（F-015）。

### 3.6 资源与性能

- `artifacts/nfr-budget-report.json`（2026-12-25 复测，工作树未提交）：NFR-201 39.12/40 MB（97.8%）、
  NFR-202 40.62/80、NFR-205 0.156/0.5%、NFR-206 0.337/8%，四条 passed。
- 通道：`mpsc::channel()` 6 处均为一次性 done 信号（不是队列）；有界 `sync_channel` 18 处；
  `thread::spawn` 生产区 12 处（含 GUI 3、ssh 1、llm client 1、lsp 1、dev 工具 4 等），需按 NFR-223 复核有界。
- 构建体积：release 主程序 28.33 MiB（≤ 40 MiB，`cache report`）。

### 3.7 CI 与发布

- 7 个工作流：a2-diagnosis、build-release、codeql、long-run、platform-verification（2,053 行）、
  codeql 之外另有 code-scanning job；action 全部 `@SHA # vX.Y.Z`，`check-actions` 离线绿（清单 2026-12-26）。
- `build-release` 三 job：package、package-freebsd、release；`rust-toolchain.toml` 锁 1.101.0。
- BSD 通道安装 python3（DuckDB 源码构建／版本探测），未在 `rust-toolchain-policy.md` 逐项登记例外。
- 本地 `coverage` 需 llvm-mingw PATH；CI coverage-pilot job 存在。

### 3.8 标准对齐

联网核验 8 组（12207:2026、25010:2023、IEEE 1012-2024、29119 系列、42010:2022、29148:2018、
POSIX.1-2024／9945:2026、15288:2023）全部与登记一致；建议补 DIS 29148 与 ISO/IEC/IEEE 9945:2026 两行。

### 3.9 ZCode 对齐账本（004）

- 004 清单 41 条中 9 条 missing；`whcode4_parity` 在审计开始时因 LIC-018／019 缺失而红，
  并行会话补登后转绿；ZL／ZK 域相关行与许可证表一致。
- 004 依赖 001 的 FR 全集，`fr_scope` 维护规则（新增引用须同步）仍靠人工，属已登记纪律。

## 4. 建议登记（SA-001—SA-013）

| 编号 | 优先级 | 标题 | 证据 | 代价／承担者 | 失效条件 | 回退 |
|---|---|---|---|---|---|---|
| SA-001 | P0 | 修复品牌契约两处字面量 | F-001 | 维护者改 2 处注释／字符串并重生成 CSS | 品牌契约再红 | revert 单提交 |
| SA-002 | P1 | 大文件拆分＋豁免只减不增 | F-003、F-018 | 架构负责人，三批 | 新豁免获批或回落 | 保留旧文件 |
| SA-003 | P1 | 覆盖率余量规则＋工具链前置提示 | F-009 | 测试负责人 | 阈值调整或连降 | 仅留报告 |
| SA-004 | P1 | NFR-201 余量规则或优化 | F-010 | 性能负责人 | 预算重定或连续超限 | 登记风险 |
| SA-005 | P1 | 融洽性字段化补齐 | F-008 | 账本维护者回填 667 条 | 三条转 satisfied | 回退字段 |
| SA-006 | P2 | 63 份存量 ADR 补齐或到期 | F-007 | ADR 维护者 | 豁免到期或补齐 | 恢复豁免 |
| SA-007 | P2 | 文档治理四项 | F-011、F-012、F-013、F-020 | 文档维护者 | 文档再增长无标记 | 回退索引 |
| SA-008 | P2 | 生产 panic 纪律与库层诊断通道 | F-005、F-006、F-019 | 各 crate 维护者 | expect 显著增长 | 保留清单 |
| SA-009 | P2 | 标准基线补两行与在研注记 | F-014 | 标准维护者 | 29148 新版发布 | 删行 |
| SA-010 | P2 | CI 工作流拆分与 BSD python3 例外登记 | F-015 | CI 维护者 | 工作流再增或例外移除 | 留原文件 |
| SA-011 | P3 | `missing_docs` 先 warn | F-004 | 各 crate 维护者 | warn 清零升 deny | 移除配置 |
| SA-012 | P3 | 并行会话提交前五门禁 | F-002 | 所有会话 | 再出现红树提交 | 无 |
| SA-013 | P3 | 未完成 Check 收敛 | F-016 | 账本维护者 | missing 归零或带到期日 | 维持现状 |

每条建议的详细说明与复算命令见各条展开（批准后另立任务实施）。

## 5. 明确不做

1. 不把 DuckDB 引擎载荷、SQL／schema 逐列实现、`whcode.duckdb*` 数据文件纳入审计。
2. 不在本 spec 内实施任何 SA 建议；实施须另批并走 G0—G5。
3. 不新增 crate、依赖、平台或工具链通道；不引入 GNU 工具或 Python 执行路径。
4. 不重做 001／004／005 的验收结论；只登记缺口与建议。
5. 不以“最佳实践／行业惯例／合规”替代威胁模型与可复现证据。
6. 不重写文档文风；不批量改写历史 artifact（含旧链接）。
7. 不审 AI 披露与政策合规（用户明示略过）。

## 6. 批准状态

| 编号 | 状态 | 日期 | 备注 |
|---|---|---|---|
| SA-001—SA-013 | 已批准 | 2026-12-27 | 逐条批准（AskUserQuestion，全部批准）；实施进度见 `inventory/approvals.md` |

## 7. 复算命令与证据

```powershell
# 台账（全量 1274 文件）
cargo run --locked -p whcode-dev --example audit_ledger -- specs/006-whcode-full-self-audit/inventory/file-ledger.tsv
# 门禁基线
target/debug/whcode-xtask.exe counts --spec 006
target/debug/whcode-xtask.exe traceability --spec 006
target/debug/whcode-xtask.exe coherence --phase end --strict
cargo test --locked -p whcode-tests --test source_no_legacy_brand
cargo test --locked -p whcode-tests --test whcode4_parity
# 覆盖率（需 llvm-mingw 在 PATH）
target/debug/whcode-xtask.exe setup-windows-llvm --print-env
target/debug/whcode-xtask.exe coverage
```

证据目录：`specs/006-whcode-full-self-audit/inventory/evidence/`（门禁输出与 fmt／clippy／test 日志）、
`specs/006-whcode-full-self-audit/inventory/`（台账、覆盖、发现、建议、标准核验）。

## 8. 正负和解

| 项 | 内容 |
|---|---|
| 正面 | 1274 个文件全部可核验；18 项门禁有实跑；缺陷与债务逐条编号；标准核验有官方来源 |
| 负面 | 未逐行重读 23 万行与 456 篇文档；结论粒度到域与文件；部分证据为本地实跑而非 CI |
| 承担者 | 维护者按 SA-001／002／003 先修；用户承担逐条批准与后续批次等待 |
| 失效条件 | HEAD 变动、门禁改写、预算重定后，本建议书的数字与结论须重跑复算命令 |
