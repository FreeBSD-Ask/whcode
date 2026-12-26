# 执行计划：ZCode 4.2.0 功能与 UI 全量对齐（004-zcode420-full-alignment）

- **依据**：`spec.md`、`docs/guides/zcode4-alignment.md`、ADR-026／014／032／105／106／107／123／131、
  `docs/matrices/zcode4-ui-parity.md`、`docs/guides/knowing-before-doing.md`。
- **账本**：本变更为独立账本（`tasks.md` 的 ZA 条目、`checklist.md` 的 ZC 检查点）。
  001 的 T460—T479／Check 532—551 自 2026-12-22 起冻结为历史，不回改勾选，只追加迁移注记。
- **平台与预算**：验收目标不变（Windows 11 amd64 gnullvm）；内存、线程、句柄、CPU 预算按
  ADR-025／ADR-027／NFR-201—226；Web 前端预算按 FR-618。

## 1. 基线与现状

| 事实 | 取值 | 来源 |
|---|---|---|
| 上游基线 | ZCode `4.2.0`，commit `82a618d4`（无 tag） | `local/zcode-src`、任务书 v6 §1 |
| 矩阵面数 | 143 行：已对齐 23、部分 97、缺 15、有意差异 8 | `docs/matrices/zcode4-ui-parity.md` §3（2026-12-26） |
| 四端单元 | 572 格：已对齐 89、部分 45、缺 50、有意差异 27、未登记 225、不适用 136 | 同上 |
| 001 对齐条目 | FR-809—849、T460—479、Check 532—551 | `specs/001-whcode-harness/` |
| 已有门禁 | counts／traceability／coherence／knowing-first 已参数化 `--spec`（ZA-001／ZA-002 完成），默认 001 | `crates/whcode-dev/src/bin/xtask/` |

**结论**：主要工作量不是“缺的面”，而是 97 个“部分”面和 225 个“未登记”端格；删除与否必须逐面批准。

## 2. 阶段划分

```text
P0 基线与门禁 ──> P1 全量盘点与逐面批准 ──> P2 域级实施（可并行）
                                              ├─> P3 四端清零
                                              ├─> P4 差异重判
                                              └─> P5 收口（不并行）
```

### P0 基线与门禁（ZA-001—ZA-005）

1. 扩展 xtask 多规格支持，默认行为保持 001 不变；
2. 004 账本接入门禁并全绿；
3. 001 冻结注记；
4. 矩阵契约与统计口径复核；
5. 研究清单与基线刷新（含联网核验与 `[待验证]` 标注）。

### P1 全量盘点与逐面批准（ZA-006—ZA-010）

按域 A—P 分三批产出 123 份面级规格卡：每份含上游证据路径＋commit、四端锚点、当前状态、缺什么、
建议处置（对齐／删除／底层／差异）、目标 FR、预估批次、风险。汇总为一份处置建议清单，用户逐面
批准后写入 `tasks.md` 的批准记录。**未批准的面不得进入 P2。**

### P2 域级实施（ZA-011—ZA-026）

按域并行，每域一个批次，拥有独立提交与门禁。域内面共享文件时只追加，不重排。每面完成即更新矩阵
对应行的四端状态与锚点；没有证据的面保持 `部分`，不得提前改 `已对齐`。

### P3 四端矩阵清零（ZA-027—ZA-030）

按端（CUI／TUI／GUI／Web）逐列核对 572 格：`未登记` 必须变为终态；`不适用` 必须有闭集理由码；
端级缺口要么补齐，要么回到 P1 重新批准。四端 1:1 是用户 2026-12-22 的明确要求。

### P4 有意差异重判（ZA-031—ZA-034）

对 8 条有意差异逐条重判：能对齐则对齐；与铁律冲突则保留差异并更新理由、代价、承担者与复审触发；
不再成立的差异删除或改为底层支持。分四组：平台与架构、账户与云、运行期扩展、移动与设备。

### P5 收口（ZA-035—ZA-040）

矩阵统计对账、全量门禁、资源与并发证据、i18n、CI 证据、账本与文档收口。P5 在 P2—P4 合入后启动，
启动后进入冻结。

## 3. xtask 多规格设计（ZA-001）

### 3.1 接口

- 全局参数 `--spec <id-or-path>`，默认 `001-whcode-harness`；单值，需要校验多个规格时分别调用。
- 规格目录解析：`<三位编号>-<slug>`，必须含 `spec.md`、`tasks.md`、`checklist.md`；
  `coherence` 另需 `coherence/counterexamples.md`。
- 输出与退出码与现行为兼容：默认调用（无 `--spec`）的文本与 JSON 结构不变。

### 3.2 解析规则

| 规格 | FR | 任务 | Check |
|---|---|---|---|
| 001 | `FR-\d{3}` | `T\d{3}` | `Check \d+` |
| 004 | `FR-\d{3}`（复用 001） | `ZA-\d{3}` | `ZC-\d{3}` |

规则按规格目录内的 `ledger.toml`（可选项）配置；无该文件时用 001 的默认规则。
`ledger.toml` 实际字段为 `task_prefix`／`check_prefix`／`check_width`／`task_declaration`／
`check_declaration`／`fr_source`（FR 全集来源）／`fr_scope`（承接 FR 闭集）；
不得在 Rust 代码里为每个规格写分支表。

### 3.3 各门禁

- `counts`：从指定规格目录读三件套；校验 FR／任务／Check 编号连续、无重复、证据态合法、
  计数声明与实际一致。004 的计数声明格式为
  `- **计数声明**：任务 40 条（ZA-001—ZA-040）；Check 40 条（ZC-001—ZC-040）。`
- `traceability`：FR 来自 001（004 复用），任务与 Check 来自 004；每个 ZA 任务至少一个 ZC Check，
  每个 FR 引用必须存在。
- `coherence`：公理与符号表仍是全局 001 文件（公理跨规格）；`--spec 004` 只切换 spec／tasks／checklist
  与反例台账到 004 目录。
- `knowing-first`：扫描 004 tasks.md 中的任务认知卡，规则与 001 相同。

### 3.4 测试

- 默认无参数：001 输出与改造前逐字节等价（文本快照）；
- `--spec 004`：解析 40 任务／40 Check；
- 负向：重复编号、断号、非法证据态、计数声明不符、缺认知卡各一例；
- 路径越界：`--spec` 只接受 `specs/` 下的既存目录，拒绝 `..` 与绝对路径。

## 4. 矩阵 schema 演进（ZA-005，D-004-01 已批准 2026-12-22）

- 落地（2026-12-26）：`ui-surface-registry.toml` 升 `schema_version = 2`，`Surface` 增
  `disposition`／`not_provided_reason`／`approval`；`ui-matrix` 校验器覆盖 `不提供`
  分支（处置必须为“删除／转底层支持”，理由码闭集、批准编号必填）；生成器输出“处置”列；
  契约测试同步（`whcode4_parity` 7/7 绿）。
- 已批准方案（2026-12-22）：升 `schema_version = 2`，增加面级处置列 `disposition`（`对齐`／`删除`／`转底层支持`／
  `有意差异`），并为 `不提供` 维护闭集理由码（`native-gui-only`、`security-boundary`、
  `platform-scope`、`supply-chain`、`cloud-required`、`superseded`）、批准编号与复审触发。
- 回退：若用户不再推进 schema v2，则维持 v1，删除与底层支持一律记入 `有意差异` 的差异列，
  并保留 `disposition` 在 004 账本中，不修改矩阵 schema。
- 契约测试必须同步：篡改状态、缺理由码、缺批准编号均报红，并有负向自测。

## 5. 并行模型与文件所有权

| 批次 | 主责路径 | 只读 |
|---|---|---|
| P0 | `crates/whcode-dev/src/bin/xtask/*`、`specs/004-*` | `crates/whcode-app`、前端 |
| P1 | `specs/004-*`、`research/zcode4-comparison/*` | 实现代码 |
| P2 A／D／G | `crates/whcode-app/src/{session,projection,goal,edit}*` | 前端 |
| P2 B／I／J | `crates/whcode-tools`、`whcode-mcp`、`whcode-app::hook*` | 前端 |
| P2 C／N | `crates/whcode-app::approval*`、`whcode-platform`、安全路径 | 前端 |
| P2 E／F／K／L | `whcode-llm`、`whcode-app::subagents`、`whcode-store` 迁移分段 | 前端 |
| P2 H／O | `whcode-app::skills`、`whcode-ssh`、远程模块 | 前端 |
| P2 M | `whcode-gui`、`whcode-tui`、`whcode-cui`、`whcode-web` | 后端 |
| P3 | 各端前端 crate 与矩阵 | 后端 |
| P4 | `docs/matrices/*`、ADR 差异登记 | 实现 |
| P5 | 门禁、账本、CHANGELOG、指南 | 全部只读 |

- 并行批次之间共享文件只追加；迁移号分段继续沿用 003 的 0020／0030／0040 规则，004 新增面从
  0050 起，每域一段。
- i18n 键按域前缀区隔（`gui.workspace.*`、`gui.settings.*`、`gui.capability.*` 等），新增键必须
  同批补齐全部语言目录。

## 6. 门禁与证据

每批最低门禁：

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts --spec 004
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability --spec 004
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre --spec 004
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol
```

涉及前端加 `frontend-budget` 与 GUI 探针；涉及资源加 `measure-resources`；涉及并发附设计档案与
同夹具前后测量；涉及迁移加 store 门禁与备份测试；涉及 i18n 加 `i18n-po --check`。

**证据纪律**：CI 未实际运行时按 ADR-037 登记缺口，本地结果只作复现；每个 Check 的证据落
`artifacts/` 或提交记录，矩阵与 Check 引用同一路径。

## 7. 风险与回退

| 风险 | 触发 | 缓解 | 回退 |
|---|---|---|---|
| 范围过大长期不收敛 | 143 面全量 | 面级终态；分批合并；每批独立可交付 | 按域暂停，已合入批次保留 |
| 删除面引发功能倒退 | 用户批准删除 | 默认转底层支持；保留命令面与数据 | 恢复前端入口，底层未删 |
| 上游 4.2.0 变化 | `git -C local/zcode-src log -1` 不等于 `82a618d4` | 基线固定；复审清单与矩阵 | 停批重判，不自动跟随 |
| 矩阵与账本漂移 | 手工改动 | 契约测试＋`counts`／`traceability` | 以矩阵文件为真相重生成索引 |
| 资源预算超限 | 新 UI／并发面 | 每批测量；有界执行器 | 缩减面或回退到管道式实现 |
| Web 预算破裂 | 新增 JS／CSS | 原生 ESM、无框架；预算门禁 | 移除该 Web 面，登记端级理由 |
| 云依赖面无法验证 | 无服务端证据 | 可选、默认关闭、可撤销；标 `[待验证]` | 登记底层支持或差异 |
| 门禁扩展破坏 001 | `--spec` 改造 | 默认路径字节等价快照测试 | 保留旧入口，新入口加参数 |

## 8. 正负和解

- **正面**：所有面有终态，未登记差距不再隐藏；四端口径统一；删除与差异有批准与复审触发；
  桌面保持原生，Web 保持轻量。
- **负面**：全量盘点与四端核对成本高；部分面会被删除或降级；依赖云的面只能登记而不能真正对齐；
  矩阵与账本维护成本上升。
- **承担者**：前端与后端工作包、矩阵维护者、逐面批准的用户。
- **和解理由**：继续按增量立项会让“部分”长期堆积；以终态收口能在不伪造证据的前提下结束悬置，
  同时保留底层能力，删除可逆。

## 9. 三重时间

- **过去来源**：ADR-105 的四态方法、ADR-123 的 4.2.0 基线、v4／v6／v7 任务书、001 的 T460 四态重判。
- **现在证据**：矩阵 143 行统计、四端 572 格统计、v7 §1 的 0 信任事实表、xtask 门禁的 `--spec` 参数化。
- **将来失效条件**：ZCode 上游 commit 变化；ADR-026／ADR-131 修订；前端预算或内存预算修订；
  用户重新定义“对齐”或“四端”范围；DuckDB／Rust 工具链升级。上述任一发生即触发本计划复审。
