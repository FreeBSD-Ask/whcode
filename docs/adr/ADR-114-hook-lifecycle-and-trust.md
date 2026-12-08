# ADR-114：Hook 生命周期、matcher 与信任审批（默认拒绝）

- **状态**：已批准（2026-12-03，用户指令“继续 G4”；在任务书 v4 TB-09 的 FR-820 范围内）
- **关联**：ADR-104（MCP 信任审批，同一“默认拒绝＋显式信任”口径）、ADR-026（GUI 原生）、
  ADR-106（并发优先）、ADR-008（外部脚本在受控子进程执行）；FR-820／T449／Check 521；
  `docs/matrices/zcode4-ui-parity.md`、`docs/guides/module-design.md`
- **上游依据**：ZCode `v4.0.0`（`a4b44451`）的 `docs/hooks-runtime-contract.md` 与
  `docs/hook-trust-handled-label-diagnosis.md`（本地净室研究副本）；ADR-104 的信任状态机
  先例；ADR-008 的子进程边界

## 1. 问题

FR-820 要求 Hook 有生命周期、matcher 与信任审批，且“未信任不执行、可撤销”。Hook 是
**外部命令**：一旦在工具调用前后自动执行，就具备读写工作区与泄露环境的能力。若默认执行
或把“已注册”当作“已授权”，等于把外部命令的同意权交给配置文件。因此先冻结选择与信任
语义，执行后端另批接线。

## 2. 决策

1. **生命周期闭集**（`whcode-app::hooks`）：`session_start`／`pre_tool`／`post_tool`／
   `session_end` 四个事件；未知事件不在闭集内，不提供扩展点。
2. **matcher 有界**：`None` 匹配该事件的全部工具；`Some` 为 `|` 分隔的模式，`*` 匹配全部，
   其余仅允许字母数字与 `_-.`，最多 8 个模式；空格、路径分隔符、shell 元字符一律拒绝。
3. **默认拒绝**：注册的 Hook 初始**未信任**；`ready` 把“已信任且匹配”与“匹配但未信任”
   分列返回，前者可执行、后者只用于展示审批提示，绝不静默执行。
4. **显式信任、立即撤销**：`trust(id)` 是用户动作，不隐含其他 Hook；`revoke(id)` 立即生效，
   重复撤销返回 `false`。信任位为进程内状态，重启回到拒绝（与 ADR-112 同口径）。
5. **有界**：Hook 数 ≤ **16**，单条命令 ≤ **2000** 字符；超限显式拒绝，不截断、不丢弃。
6. **不执行、不建线程、不触库**：本批只做选择；命令执行必须走 ADR-008 的受控子进程并
   另行取证；外部 agent 配置只读导入未接线。
7. **工作区配置（2026-12-04 修订）**：`<workspace>/.whcode/hooks.json` 为工作区 Hook 的
   唯一来源；文件 ≤64 KiB（解析前拒绝）、Hook ≤16、未知字段忽略、`enabled: false` 不注册、
   JSON／事件名／定义非法即整体拒绝（不静默丢弃单条）。加载出的 Hook **一律未信任**，
   配置本身不构成授权。本项目采用自有文件（`.whcode/hooks.json`），与 ZCode 的
   `.zcode/config.json` `hooks` 段**有意不同**——代价是配置迁移需人工；复审触发：ZCode
   配置格式稳定且用户提出兼容需求时。
8. **信任持久化与审计（2026-12-04 修订记录）**：信任绑定**定义指纹**（id＋event＋matcher＋
   command 的 SHA-256 十六进制），存于工作区库 `hook_trust`（schema v25，行数 ≤64）；
   `whcode-app::hooks` 的 `trust_persisted`／`revoke_persisted` 在能力 `hook.trust.write`
   下写清单并审计（`permission_change`，target `hook:<id>`，detail 只记指纹不记命令正文）；
   `apply_persisted_trust` 在 `hook.trust.read` 下恢复，指纹失配、ID 不在注册表或重复行一律
   忽略（保持未信任）。本修订取代第 4 条的“重启回到拒绝”：**重启后同定义仍信任，定义改动
   即回到未信任**；撤销立即生效并删行。第 6 条的“不触库”仅约束选择路径，持久函数是唯一
   例外。清单随工作区导出（旧导出缺表按无信任导入）。

## 3. 正负和解

- **正面**：外部命令的同意权留在用户手里；事件与 matcher 是闭集，选择结果可判定；
  “未信任”有独立清单，前端可据此提示；状态机纯内存测试，证据可复现。
- **负面**：首批没有真实 Hook 执行，功能只是“选择与门”；信任持久化绑定定义指纹，改动
  定义（命令／事件／matcher）需重新确认；只支持精确工具名与 `*`，不支持正则（表达力受限）。
- **承担者**：whcode-app 维护者（执行接线与上限）、用户（改动定义后重新信任、复杂匹配需拆多条）。
- **和解理由**：以默认拒绝与有界 matcher 先行，避免“注册即执行”造成的不可逆外部命令
  执行；正则与脚本沙箱在威胁模型与测量齐备前不引入。

## 4. 已知限制与失效条件

- 本 ADR 不改变验收平台、FreeBSD 硬门禁与 NetBSD 周证据口径。
- 首批不交付：Hook 执行后端、Hook 输出回注投影、外部 agent 配置只读导入、GUI 信任审批
  面板；`Check 521` 只对已取得的选择与信任门（含持久化与审计）取证。（2026-12-08 状态：
  执行后端、GUI 只读面板与未绑定入口脚本提示已交付，见 §7；输出回注与外部导入仍未交付）
- matcher 只支持精确名与 `*`；需要正则或参数级匹配时先修订第 2.2 条并补负极性测试。
- 信任持久化按定义指纹绑定（第 2.8 条）；若未来改为按路径／命令白名单或加密签名，须新
  ADR 或修订本节，“定义改动即回到未信任”的条款随之失效。

## 5. 复审触发

1. `cargo test -p whcode-app hooks` 随批执行；失败即复审。
2. 新增生命周期事件、放宽 matcher 语法或调整上限 ⇒ 修订第 2 节并补测试。
3. Hook 执行后端接线前，必须以 `HookRegistry::ready` 的 `ready` 清单为唯一入口，并补
   “未信任不执行／撤销后不执行”的端到端测试；绕过该入口视为门禁失败。
4. 真实样本出现未信任执行或 matcher 绕过（如大小写、空白变体）⇒ 立即复盘并扩展拒绝规则。

## 6. 实施摘要

- 新增 `crates/whcode-app/src/hooks.rs`：四事件闭集、matcher 校验与匹配、默认拒绝的
  信任状态机、就绪／未信任分列、工作区配置加载与上限；`HookDefinition::fingerprint`、
  `apply_trust`、`trust_persisted`／`revoke_persisted`（能力 `hook.trust.read/write`，写
  清单并审计）；测试 12 项。
- 新增 `crates/whcode-store/src/hook_trust.rs` 与迁移 `0025_hook_trust.sql`（schema v25，
  行数 ≤64，整体替换与 upsert，指纹 64 位十六进制校验）；导出含该表（可选表）；3 项测试。
- 不改 `FrontendCommand`、投影与 Web 路由冻结面；执行接线只新增字段／变体与路由。

## 7. 修订记录

- **2026-12-08（FR-842／T472／Check 544）**：新增未绑定入口脚本提示。`script_entry` 只识别
  “命令首词为相对脚本路径且扩展名为 ps1／sh／cmd／bat／py”的写法；解释器优先、绝对路径、
  盘符、引号与操作符前缀一律视为未绑定。`HookDefinition::script_unbound` 派生只读标志，
  CUI `hook list` 与 GUI 设置只读节各显示一行说明与相对路径建议；不新增按钮、Trust 字段或
  审核流程，Admission 与执行集合不变。文案 2 键 ×13 套目录并同步 PO。测试：app 1 项、
  bin 1 项、gui 1 项；`hook run` 与信任持久化用例保持通过。
- **2026-12-05（ADR-120）**：受限子进程执行器与 `hook run <event>` 交付，§4“首批不交付”中
  的执行后端项随之收口；执行仍只从 `HookRegistry::ready` 取已信任集合。