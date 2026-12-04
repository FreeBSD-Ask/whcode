# ADR-117：定时任务动作＝提示 turn（空串即无动作、上限显式、不伪造）

- **状态**：已批准（2026-12-04，用户指令“继续 G4”，并在 T450 动作语义问询中选择“执行提示
  turn”）
- **关联**：ADR-018（SQL 只在 store）、ADR-106（并发优先与全局有界执行器）、ADR-110（G4
  能力面分组）；FR-821／T450／Check 522；`data-model.md` schema v24；任务书
  `specs/003-alignment-execution/taskbook.md`
- **上游依据**：Rust 标准库 `std::time::SystemTime` 与 `Instant`（单调时钟用于间隔计时，
  墙上时钟仅用于展示与首次到期）；RFC 3339／ISO 8601（时间戳口径，登记于
  `standards-baseline.md`）；DuckDB 2.0.1 `TEXT` 列语义

## 1. 问题

T450 要求定时任务在到期后执行一个真实动作。当前调度状态机（`whcode-app::automation`）已能
判定到期、按幂等键去重、按失败重试并自动停用，但**动作语义尚未落定**：调度器只产出
`DueSlot`（何时该跑），并不知道“跑了要做什么”。若凭空让调度器去调模型或起子进程，会把
“调度”与“执行”耦死，且引入不可控的副作用面（凭据、网络、子进程）。

真实需求是“到点让 agent 按既定提示干一件事”，不是“到点由框架自动执行任意工具调用”。
本 ADR 把动作语义定为**提示 turn**：任务携带一条用户预先登记好的提示，到期后由调用方
（serve 循环／前端刷新）以该提示驱动一次 agent turn。

## 2. 决策

1. **动作＝提示 turn**：`AutomationTaskSpec` 增 `prompt: String`（≤ `MAX_PROMPT_CHARS` =
   4000 字符）。到期时 `run_due` 把槽位与该任务的完整定义（含 `prompt`）一并交给调用方
   注入的执行回调 `F: FnMut(&DueSlot, &AutomationTaskSpec) -> RunOutcome`；**调度器本身不
   起 turn、不碰模型、不写事件**，只负责“何时产出、产出什么”。
2. **空串＝尚无动作**：`prompt` 为空表示该任务尚无登记动作（旧行迁移后保持空串可用）。
   执行侧据空串按“仅记录”处理，**不伪造提示、不静默驱动空 turn**；调度器对空提示任务仍
   照常幂等去重与计数（去重是调度职责，与是否有提示无关）。
3. **上限显式、写入前校验**：`prompt` 在 `whcode-app::automation`（`add`／`restore`）与
   `whcode-store::automation`（`replace_all`）双向校验 ≤ 4000 字符，超限显式拒绝、不留半
   更新；调度器恢复（`restore`）同样校验，损坏行不静默接受。
4. **持久化随恢复状态同行**：schema 由 v23 升 v24（`automation_tasks` 增
   `prompt TEXT NOT NULL DEFAULT ''`）；提示与启用位、`last_slot`、`attempts` 在同一事务写入，
   重启后提示与恢复状态一致。
5. **执行侧注入、单写者串行**：提示 turn 的实际执行由装配根经回调注入，复用既有单写者
   与全局有界执行器（ADR-106），不为定时任务新增常驻线程或后台轮询。

## 3. 并发设计档案（ADR-015 §2.3）

| 字段 | 内容 |
|---|---|
| 问题与边界 | `run_due` 在调用线程内串行加载→判定→回调→持久化；提示字符串的所有权只在回调栈帧内，不跨线程共享。 |
| 不变量 | 任务数 ≤ `MAX_TASKS`（16）；`prompt` ≤ 4000 字符；单批唤醒 ≤ `wakeup budget`（4）；每槽幂等键 `<task>:<slot>` 一次产出。 |
| 线性化点 | DuckDB 单写者事务（`replace_all`／`persist` 的 commit）为持久化线性化点；`last_slot` 与提示同写，重启后同槽不重复产出。 |
| 内存序 | 无自定义同步原语；调度状态机只在单线程内传递 `AutomationScheduler`，不跨线程借用。 |
| 进展保证 | 回调按 `due` 顺序串行执行（单写者语义）；`persist` 仅在 `due` 非空时触发，避免无谓写库。 |
| 数据所有权 | 提示字符串由任务定义持有，经 `&AutomationTaskSpec` 借用传给回调；回调不得持有该引用越过本次执行。 |
| 失败模式 | 提示超长、调度状态损坏、DB 写入失败。对策：长度与状态校验显式报错；写事务失败整体回滚。 |
| 验证计划 | app：幂等槽、失败重试与停用、提示送达回调、往返保真、上限拒绝；store：提示列往返、超长拒绝、损坏值显式报错。 |
| 回退方案 | 删除 `prompt` 列与字段、`run_due` 回调退回 `FnMut(&DueSlot)` 即回到 v23；提示为新增可空语义列，不破坏既有行。 |
| 文献依据 | Rust `std::time` 文档；DuckDB `TEXT` 语义；ADR-018／ADR-106。 |
| 复审触发 | 见第 6 节。 |

## 4. 正负和解

- **正面**：动作语义明确且可判定；调度与执行解耦；提示有界、可往返恢复；不新增线程、
  依赖或 `unsafe`；空提示不伪造行为。
- **负面**：调度器不自带 turn 执行，需调用方注入回调；同一任务多动作、条件分支、任务间
  依赖不在本批（本批为单提示）；提示 turn 的实际投递仍依赖 serve 循环周期驱动。
- **承担者**：whcode-app（调度与提示定义）、whcode-store（提示持久化）、装配根（回调注入
  与 turn 执行）、whcode-bin／serve（周期调用 `run_due`）。
- **和解理由**：以“注入回调、调度不越界”换取可判定与最小副作用面；把“执行什么”留给
  装配根，把“何时执行”留给调度器，二者职责单一。

## 5. 已知限制与失效条件

- 调度器只产出 `DueSlot` 与提示，**不保证 turn 已被投递**：serve 循环的周期调用方、跨
  会话去重与 GUI／Web 消费为登记缺口，待接线补齐。
- 单提示动作，不含多步骤、条件、任务间依赖；这些由声明式工作流（T448）另行承载。
- 空提示任务的执行侧语义为“仅记录”，不驱动空 turn；若未来要求空提示也报错或跳过，
  需修订本 ADR。
- `prompt` 为纯文本提示，不含附件引用、工具白名单或权限配置；这些若需要，另立 ADR。

## 6. 复审触发

1. `cargo test -p whcode-app --lib automation` 与 `cargo test -p whcode-store --lib
   automation` 随批执行；任一失败即复审。
2. 任何上限（`MAX_PROMPT_CHARS`=4000、`MAX_TASKS`=16、唤醒预算 4、重试上限 3）被修改 ⇒
   修订第 2 节并补负向测试。
3. 调度器开始直接驱动 turn／起子进程／写事件，或 serve 循环接入周期 `run_due` 调用 ⇒ 先
   修订本 ADR 并补投递证据。
4. schema 再次变更 `automation_tasks` ⇒ 复核 `data-model.md` 与迁移链。

## 7. 实施摘要

- `whcode-store`：迁移 `0024_automation_prompt.sql`；`AutomationRow.prompt`、`MAX_PROMPT_CHARS`
  =4000；`list`／`replace_all` 读写并校验提示；测试覆盖往返、超长拒绝、损坏值显式报错。
- `whcode-app`：`AutomationTaskSpec.prompt`；`add`／`restore` 校验；`load`／`persist` 映射；
  `run_due` 回调改签为 `(&DueSlot, &AutomationTaskSpec)`；新增提示送达与往返保真测试。
- `data-model.md`：`automation_tasks` 记 v24 的 `prompt` 列。
- 不改会话库事件、投影与 Web 路由冻结面；提示 turn 的实际执行经装配根注入。
