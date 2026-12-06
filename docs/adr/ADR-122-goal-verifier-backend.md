# ADR-122：T447 计划模式 Goal 验证器后端（命令验证、事件溯源时间线与投影）

- **状态**：已批准（2026-12-06 用户“继续”授权批 1）；**批 1 已落码**（后端核心＋V4 投影），
  批 2（触发接线／TUI 徽标）登记不排期
- **关联**：FR-818／TB-09／ADR-105（ZCode 4.0 对齐）、ADR-070（安全敏感执行路径先威胁模型后代码）、
  ADR-048（工具治理）、ADR-018（SQL 只在 store）、ADR-058（turn 流）、`crates/whcode-app/src/goal_verification.rs`
  （已落地纯内存时间线模型）、`crates/whcode-app/src/goal.rs`、`crates/whcode-tools/src/shell.rs`
  （已落地治理化 shell 执行器）、`docs/v4-refactor/v4-goal-command-parity-plan.md`（FR-818 引用，仓库缺失，本 ADR 补其验证语义）
- **上游依据**：一刻哲学「证明优先」（`docs/guides/yike-philosophy.md`：不用宏大叙事替代证据，目标达成须有可归因证据）；
  ISO/IEC/IEEE 29148:2018（可验证需求 verification，FR-818 引据）；结构化并发与命令治理复用 ADR-048／ADR-106

## 1. 问题

`crates/whcode-app/src/goal_verification.rs` 已落地 `VerificationTimeline` 纯内存模型（`start`／`complete`／
`failed_closed`／`cancel`／`malformed`／`goal_complete`，迭代上限 32，5 项测试），FR-818 要求「验证分界」。
但该模型当前**完全悬空**：无后端驱动它、无持久化、无投影读取、无触发点——是不可达代码。FR-818 的「验证分界」
缺一个真实后端：**目标达成须由证据判定，而非模型自述**。

「证明优先」要求：Goal 的完成应能被一条**可归因的验证命令**佐证（测试通过、构建成功、脚本退出 0），
而不是模型声明「我做完了」。当前 `/goal` 只设文本，完成与否无证据链。

## 2. 决策

### 2.1 验证命令来源：用户显式给定（不自动合成）

目标携带**可选**的 `verify` 命令，由用户在设目标时显式给出：`/goal <目标文本> --verify "<命令>"`，
或 `/goal verify "<命令>"` 单独设/改验证命令。**模型不得合成验证命令**——这是 0 信任与威胁模型的关键
（见 §2.4 T4）。无 `verify` 命令的目标不设验证门：`goal_complete` 不因缺命令而自动判定完成
（既不伪造通过，也不阻塞无验证的目标）。

### 2.2 运行时机：迭代边界，双触发，不自动风暴

一次验证 = 一次迭代（iteration）。触发仅两处，**不在 serve 循环每 turn 自动跑**（资源纪律，ADR-106：
禁止无界命令执行）：

1. **用户驱动**：`/goal verify` 立即用所附命令跑一次验证。
2. **模型驱动**：模型在完成判断时调用 `verify_goal` 工具；**每 turn 至多一次**（防命令风暴）。

迭代只在 `start` 推进；同一迭代的 `started` 与终态共用一行（既有模型口径）。

### 2.3 命令执行与治理：复用治理化 shell 执行器

验证命令经 `whcode-tools/src/shell.rs` 的治理化执行器运行——**与 shell 工具同一治理面**：

- 白名单：`ShellGovernance.allowed_commands` 的首词白名单（`whitelist_allows`），不在白名单的命令拒绝。
- argv 形态、无 shell 插值（无命令注入面）。
- 有界：超时 `≤ MAX_TOOL_TIMEOUT_MS`、输出 `≤ MAX_TOOL_OUTPUT_BYTES`、脚本体 `≤ SHELL_MAX_SCRIPT_BYTES`（64 KiB）。

验证后端**不另开权限面**：验证命令的可达爆炸半径与 shell 工具等同，不升级权限。

### 2.4 威胁模型（ADR-070）

- **资产**：用户工作区文件、进程完整性、事件日志完整性。
- **威胁与缓解**：
  - **T1 命令注入**：验证命令若以不可信数据插值则可被注入。**缓解**：`verify` 命令是**用户在设目标时
    给定的静态串**（落 `GoalChanged` 事件，可审计），运行时**不以会话数据插值**；shell 执行器 argv 形态、
    无 shell 解释，无插值注入面。
  - **T2 破坏性命令**（如 `rm -rf`）：**缓解**：经首词白名单（与 shell 同治理）＋用户显式信任（命令由用户亲写、
    落事件）。验证器**不引入超过 shell 工具的新攻击面**——这是既有受信面的复用，非扩张。
  - **T3 资源耗尽**（长跑／巨输出）：**缓解**：复用 shell 的超时＋输出＋脚本体上限。
  - **T4 不可信命令合成**（模型自动生成验证命令并执行）：**缓解**：**显式禁止**——验证命令仅用户给定；
    模型只能**触发**验证（`verify_goal`），不能**撰写**命令。此条是验证器区别于「让模型写并跑脚本」的
    核心安全边界。
- **失效模式**：白名单为空或命令不在白名单 → 验证无法执行 → `failed_closed`（§2.5，验证门未满足），
  **不**把目标误判为完成（验证面 fail-closed，安全）。

### 2.5 时间线映射与失败开放/关闭口径

| 执行结果 | 时间线调用 | 落库终态 | `passed` | 口径 |
|---|---|---|---|---|
| 命令退出码 0 | `complete(passed=true)` | `completed` | true | 验证通过，目标达成有据 |
| 命令退出码非 0 | `complete(passed=false)` | `completed` | false | 验证失败，目标未达成 |
| 无法执行（白名单拒绝／spawn 失败／超时终止） | `failed_closed(passed=false)` | `failed_closed` | false | 验证门未满足（fail-closed，不伪造完成） |
| 结果无法解析（拿到结果但载荷畸形） | `malformed(reason)` | `completed` | true | 失败开放：不因基础设施解析 glitch 阻塞达成 |
| 用户取消 | `cancel(reason)` | `cancelled` | false | 结构化取消 |

> 与既有模型差异：`failed_closed` 在模型中允许 `passed=true`（失败开放），但**验证器后端默认
> `failed_closed → passed=false`**（验证没跑成就不算达成）；`passed=true` 的失败开放仅供用户显式覆盖。
> `goal_complete()` 口径不变：存在终态行、末行 `passed=true`、无进行中行。

### 2.6 持久化：事件溯源（验证生命周期可重放）

验证生命周期落两条事件（`persistence_level = critical`，可重放，与 `GoalChanged` 同纪律）：

- `GoalVerificationStarted`：载荷 `{target_id, iteration, anchor_turn_id}`，行身份 `goal:<target>:iteration:<n>`。
- `GoalVerificationFinished`：载荷 `{target_id, iteration, state, passed, reason, exit_code?}`。

内存 `VerificationTimeline` 退化为**归约器**：从事务日志重放本会话验证事件重建时间线（与 `GoalChanged`
最新值口径一致）。事件是事实源，内存是物化视图。

### 2.7 投影接线

Goal 投影行（`whcode-app::panels`，`panels::goal` 面）扩展显示：目标文本＋最近验证状态（迭代序号／
`passed`／`running`）＋`goal_complete` 标志。既有 TUI `goal_summary`（目标截 60 字符＋待办完成/总数）
追加验证徽标；读失败或无目标按空处理（不伪造）。

### 2.8 有界性（NFR-215／ADR-106）

- 每目标验证迭代 ≤ `MAX_VERIFICATIONS`（32，既有；超限拒绝、不推进、不回绕）。
- 单次验证受 shell 的超时／输出／脚本体上限约束。
- `verify_goal` 工具每 turn 至多一次（防命令风暴）。
- 验证后端不新增常驻线程、不新增无界缓冲；命令执行同步经既有 shell 执行器。

## 3. 正负和解

- **正面**：目标达成有可归因证据（「证明优先」落地）；验证命令用户显式给定并可审计（落事件）；
  复用治理化 shell，不扩张攻击面；验证生命周期可重放、可投影；有界与失败口径明确。
- **负面**：用户须自写验证命令（摩擦，且要求命令在 shell 白名单内）；验证是资源消耗（命令执行），
  故限频限次；命令在受信面内仍有与 shell 同等的爆炸半径（已声明、非新增）。
- **承担者**：whcode-app 维护者（后端与投影）、用户（撰写并信任验证命令、承担 token 与等待）。
- **和解理由**：以「用户显式命令 + 既有 shell 治理 + 事件溯源」换「有据的目标达成」，把「证明优先」
  落到可执行证据而非模型自述；明确禁止模型合成命令，守住 0 信任与最小权限。

## 4. 已知限制与失效条件

- 验证命令与 shell 工具共用治理面：若 shell 白名单被放宽，验证命令的可达集合随之放宽（与本 ADR
  同步，不单独放宽）。
- 不做模型合成验证命令、不做每 turn 自动验证、不验证非目标工作（非目标，§6 批 2 外）。
- 本 ADR 不改变验收平台、FreeBSD 硬门禁与 NetBSD 周证据口径。
- 失效条件：若 store 多写者设计取代单写者（须新 ADR），§2.6 的事件落点与连接锁纪律同步修订；
  若真实任务显示用户命令来源摩擦过高，复审 §2.1 是否补「项目级默认验证命令」（仍不开放模型合成）。

## 5. 复审触发

1. `cargo test -p whcode-app goal` 与 `w` 批次测试随批执行；失败即复审。
2. 验证命令来源出现模型合成需求（真实任务统计）⇒ 复审 §2.1 与威胁模型 §2.4 T4。
3. `failed_closed`／`malformed` 的失败开放/关闭口径在真实会话中误判（把未验证当达成，或反之）⇒ 复审 §2.5。
4. shell 治理（白名单／上限）变化 ⇒ 同步修订 §2.3／§2.8。
5. 看门狗／迭代上限（32）在真实任务下过紧或浪费 ⇒ 复审 §2.8。

## 6. 实施摘要（2026-12-06 批 1 已落码；批 2 登记不排期）

- **批 1（后端核心，已落码）**：
  - `store/goal.rs`：`record_goal` 增可选 `verify`（落 `GoalChanged` 载荷）；`current_goal` 读出 4 元组
    `CurrentGoal (seq, text, status, verify)`；新增 `record_goal_verification_started`／`_finished`
    （`GoalVerificationStarted`／`Finished` 事件，`critical` 可重放）与 `goal_verification_rows` 查询。
  - `app/goal.rs`：`GoalView` 增 `verify: Option<String>`；`set` 换目标清验证门、`resume` 保留验证命令；
    新增 `set_verify_command`（设/改验证命令，`MAX_GOAL_VERIFY_CHARS` 上限，目标须先设）。
  - `app/goal_verification.rs`：新增 `from_events`（按 seq 回放重建时间线）与 `run_verification` 后端
    （载目标验证命令 → 白名单校验 → 经治理化 shell 执行 → 退出码映射 completed/failed_closed →
    落 Started/Finished 事件 → 返回 `VerificationOutcome`）；`VerificationOutcome { iteration, passed,
    goal_complete, status }`。
  - `app/projection.rs`：V4 投影 `ProjectionRow::Goal` 增 `verify_state`（running/passed/failed）与
    `goal_complete`，据 `GoalVerification*` 事件派生（结构化投影，无需 i18n）。
  - 测试：`from_events_reconstructs_timeline_in_order`（两迭代 + 事件重建）、`command_not_in_whitelist_fails_closed`
    （T2 fail-closed）、`timeout_and_missing_command_are_handled`、`goal_row_surfaces_verification_status`
    （投影徽标）。app 415、bin 188、clippy `-D warnings`、fmt、layering 全绿。
  - **差异说明**：原拟「`panels.rs`（TUI `goal_summary`）追加验证徽标」未在批 1 落地——TUI 摘要徽标需
    13 套语言键同步（i18n 门禁），成本高于核心后端；验证状态已由 V4 投影（结构化、事件驱动）暴露，
    TUI 徽标转批 2 随触发接线一并做。`--verify` 命令解析与 `/goal verify` 命令面同属触发接线（批 2），
    批 1 经 `set_verify_command` 直接落验证命令（测试直接调用，非死码）。
- **批 2（触发接线）**：
  - **`verify_goal` 工具（2026-12-06 已落码）**：`whcode-tools::VerifyGoal`（无参、不接受命令——
    模型只触发不撰写，§2.4 T4）随 shell 治理一并注册（无 shell 则不暴露，验证不可用）；`whcode-app::turn`
    `handle_verify_goal` 拦截分支：每 turn 至多一次（§2.8）、需 shell 治理与工作区、调 `run_verification`
    落事件、回填 role:tool 与工具卡事件。turn 级用例 `verify_goal_turn_runs_verification_and_reports`
    取证（模型触发→验证→回填通过 + GoalVerification 事件落库）。app 416、tools 59、clippy/fmt/layering
    全绿。**关键修正**：`spawn_subagent` 未注册进工具清单（默认九件无此项，且无系统提示引导），模型实际
    看不到、不可触发——T448 存在同类「特殊工具未暴露」缺口，另案登记；`verify_goal` 已正确注册故可达。
  - **命令面与 TUI 徽标（2026-12-07 已落码）**：`/goal <目标> --verify "<命令>"`、`/goal verify "<命令>"`
    与 `/goal verify` 解析落地（`ParsedGoal::Set { verify }`／`SetVerify`／`Verify`；引号剥离、空命令与
    超限显式拒绝）；应用门面 `GoalSet { verify }`／`GoalVerifySet`；CUI `session goal --verify-command`／
    `--verify`（经装配根 shell 治理，无治理显式拒绝）、Web `POST /api/goal` 的 `verify` 字段与
    `action: verify-command|verify`（立即验证需 `llm.shell` 与 `workspace_root`）；GUI `/goal verify` 经
    `CommandExecutor::verify_goal`（装配根执行器持连接与工作区）落库并回显结果；TUI `goal_summary` 追加
    验证徽标（13 套 `tui.goal.verify_*` 键）。测试：app 解析与 `set_with_verify`、Web 路由扩展、CUI 设命令
    与无治理拒绝、bin TUI 徽标。**仍登记**：todo 按迭代归属的分组视图；`spawn_subagent` 未注册缺口
    （T448 另案）。

## 7. 0 信任校验

- 回到一手：shell 治理（`shell.rs`）、既有时间线模型（`goal_verification.rs`）、Goal 事件口径
  （`store/goal.rs`）均读源码确认；FR-818 验证语义源文档（`v4-goal-command-parity-plan.md`）仓库缺失，
  已在 §1 标注并由本 ADR 补齐，不以缺失文档的设计为证据。
- 可逆性：批 1 为追加式（新增事件类型、投影字段），不改既有 Goal 设置/恢复语义，可回退；
  验证门默认 fail-closed，误判方向偏保守（不伪造达成）。
