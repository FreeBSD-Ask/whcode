# ADR-060: Phase 1 首批——执行层契约收口（P1.1—P1.7、P2.1/P2.3、P7.1/P7.5/P7.6）

- **状态**：**已批准（2026-11-07，用户“批准所有不计成本的，最佳建议方案”＋“继续，你接手”）**
  ——批准对象为 [proposal-v3](../../research/synthesis/proposal-v3.md) 的 Phase 1 首批 11 项，
  路线级批准见 ADR-059。
- **日期**：2026-11-07
- **关联**：ADR-059（路线全量采纳）、ADR-044（turn 循环）、ADR-048（工具系统）、ADR-050（流式重试）、
  ADR-051（压缩）、ADR-046（证据态与复审触发）、ADR-025/037（性能与验收入口）、
  `research/dsh-comparison/`（域 A/B/C/E/P 证据）、`research/better-harness/`（证据五态）。
- **范围边界**：只做**执行层契约与判定语义**，不做 UI（审批交互卡属 T256/T257）；不新增 crate；
  不改平台层；不引入运行期插件。

## 问题

1. **审批无类型**：现行 `Capability` 只回答“actor 能否用该命令”，无法表达“这一次动作是否被
   允许”；“没人可问”与“明确拒绝”在二值拒绝里不可区分（域 C）。
2. **压缩无语义**：`fold_messages_for_budget()` 只写“折叠 N 条”，`summary_ref` 是指针，长会话
   丢任务状态（域 E）。
3. **失败不可审计**：模型请求失败只留 `RuntimeTerminated(error)`，失败的流内容与尝试次数不可见
   （域 A）。
4. **工具无预算**：只有跨进程取消，没有“单工具最多 N 秒”；重复调用无提示；输出无结构化契约
   （域 B）。
5. **turn 边界与执行同批提交**：崩溃时边界事件不可见（域 A）。
6. **计量靠启发式**：预算判断用字符估算，供应商 usage 不参与（域 E/K）。
7. **证据语义与门禁语言未对齐**：Check 证据态与 BH 五态是两套说法；ADR 无“已知限制”强制节；
   覆盖率与真 API 冒烟缺门禁（域 P）。

## 决策

### 1. 逐项契约（FR-754—FR-764）

| 项 | 提案 | FR | 契约要点（失败路径必须显式） |
|---|---|---|---|
| A | P1.1 | FR-754 | 封闭四值 `allowed_once/rejected/cancelled/unavailable`；仅 `allowed_once` 放行；无应答者、应答者异常、超时一律 `unavailable`（**不得**降为允许或拒绝）；请求只带 `exec_id`；`approval_asked`/`approval_decided` 成对审计，审计失败阻断执行 |
| B | P1.2 | FR-755 | 超预算先做一次模型摘要（独立 `request_id`、`purpose=compaction`、显式 `max_tokens`）；落 `CompactionStarted/CompactionSummary/CompactionFinished` 三事件（start 先落、end 最后落，崩溃留孤儿锁）；摘要失败回退现行结构折叠且不阻塞 turn；usage/provider/model 入 summary |
| C | P1.3 | FR-756 | 失败尝试落 `assistant_attempt` 事件（不进模型历史）：`failure.code/message`、已收块数、字节数、是否已发出 chunk；事件有容量上限与截断标记 |
| D | P1.4 | FR-757 | 工具声明 `timeout_ms`（可选，缺省无超时）；到期返回结构化结果（`code=tool_timeout`、`retryable=false`、`timed_out=true`）；**不**强杀同进程代码，只停止等待并标记；上限常量 |
| E | P1.5 | FR-758 | 保存最近一次成功请求的 usage（输入/输出 token、provider/model）；预算判断＝锚点＋增量估算；锚点缺失回退字符启发式；只存一条（有界） |
| F | P1.6 | FR-759 | 工具可声明输出 schema 与 `render(args, value) -> String`（模型面）＋展示面分离；schema 校验失败→结构化错误；输出仍受统一截断上限 |
| G | P1.7 | FR-760 | `Turn_started` 在首次模型调用前**单独提交**（不与迭代事件同批）；未闭合的 turn 在下次打开时可见（`interrupted` 语义） |
| H | P2.1 | FR-761 | 五态命名对齐（`present/wired/exercised/outcome-supported`＋`not-applicable`，缺失为 `missing`）；升级判据必须可复现；明确拒绝评分制（假精度） |
| I | P7.1 | FR-762 | `whcode-app`/`whcode-store` 行覆盖 ≥90%（`cargo-llvm-cov`），脚本可复现；CI 先登记非阻断，阈值与豁免清单成文 |
| J | P7.5 | FR-763 | 新 ADR 必须有“已知限制/失效条件”节，脚本校验（存量 ADR 白名单豁免） |
| K | P7.6 | FR-764 | sensenova 单条真 API 冒烟：凭据缺失自跳过（不假绿），结果归档；凭据不入日志/事件 |

### 2. 顺序与冻结

1. 实施序：A（类型与 broker 后端）→ G（边界先落）→ C（失败尝试）→ D（超时）→ E（usage 锚点）
   → F（输出契约）→ B（模型摘要）→ H/I/J/K（治理项）。
2. **A 的接线冻结**：本批只交付类型、判定与审计；`execute_tool_call` 接入审批属 T255/B3b，
   本批不得在 turn 路径强制 `ask`（否则无 UI 时全部工具变 `unavailable`，属功能性回归）。
   A 的验收以“判定函数＋审计对账＋fail-closed 用例”为准。
3. **B 的模型调用**：复用现有 `Provider` 与 `complete` 路径，不新增线程；摘要调用与 turn 共用
   取消令牌；单次失败即回退，不重试（避免与 ADR-050 重试叠加）。
4. **E 的锚点**：只存一条，随请求成功覆盖；不做多供应商矩阵。

### 3. 与宪法/铁律的关系

- 零 unsafe：本批全部纯 Rust，无 FFI。
- 资源铁律：D 的超时不创建线程（用现有取消切片检查＋截止时间比较）；E 只存一条锚点；
  C 的事件有上限常量。**不触碰 NFR-211**（PTY/jobs 不在本批）。
- 安全优先：A 的 `unavailable` 是最小权限表达；K 的凭据只从 `local/sensenova.env` 读取。

## 正负和解

- **正面**：审批第一次有可判定的类型与审计对账；压缩具备语义；失败可审计；工具具备预算与契约；
  证据语言与外部评审体系对齐；覆盖率/ADR 限制/真 API 冒烟让治理闭环。
- **负面**：A 的类型与调用方需处理第四态（迁移面）；B 增加一次模型调用成本与失败回退分支；
  C 增加事件量（需上限与清理口径）；I 拉长 CI；K 需要凭据管理纪律。
- **承担者**：实施批次负责人（逐项验收与预算）；门禁维护者（计数与证据态）；测试负责人
  （失败路径用例）。
- **和解理由**：这些都属“契约缺失”而非“功能缺失”，补的是可判定性；成本集中且可分批，
  与资源/安全铁律不冲突。

## 三重时间

- **过去来源**：DSH 域 A/B/C/E、ZCode 域 K/E、BH 证据五态；proposal-v3 §4 W1/W2/W7。
- **现在证据**：`cargo test --workspace` 绿（2026-11-07 基线）；`check_counts.py` 输出
  FR=131/tasks=263/checks=358。
- **将来失效条件与复审触发**：
  1. T255/B3b 接入审批 UI 时，A 的冻结解除，须重审“默认策略与放行矩阵”；
  2. 真实会话中摘要调用失败率 >20% → B 回退策略复审；
  3. 事件表体积因 C 增长 >30% → C 的采样/上限复审；
  4. 覆盖率试点 6 个月（2027-05-07）→ I 阈值与范围复审；
  5. DSH 0.3.x → A/B/E 的对照结论重读（`research/dsh-comparison/` 域 A/B/E）。

## 实施记录

- 2026-11-07：G1 入账（FR-754—764、T264—275、Check 359—370）；代码按 §2 顺序实施，
  A 先落地。逐项验收后在本节追加“项—提交—证据”。
- **项 D（P1.4／FR-757，T267）—`bb24e51`**：`ToolDescriptor.timeout_ms`＋`effective_deadline`
  （上限 600 s 截断、未声明＝无预算）＋`ErrorCode::ToolTimeout`（`retryable=false`，CUI 退出码
  复用 90）＋glob/grep 扫描循环协作式时钟检查；到期登记终态 `TimedOut`（`timed_out=true`
  的结构化载体），不建线程、不强杀。测试三路径（正常/超时/上限）；Check 362＝exercised；
  CI run 42365370076 全绿。同一提交含检查点浏览的 trait 派发修复（T254：`checkpoints` 移入
  `impl ViewSource`，消除“GUI 恒空”的错误空）。
- **项 E（P1.5／FR-758，T268）**：schema v8 新增 `usage_anchor` 单行表（`scope='last'` 主键＋
  CHECK；导出排除：本地校准值）；store `save_anchor/load_anchor` **只收供应商实测**；turn 预算
  门禁按 provider/model 身份匹配后用实测字符/token 比校准（合理区间 [0.5, 16]），缺失/不匹配/
  读取失败一律回退 4 字符启发式（行为与现行一致），压力事件带 `estimate_basis`／
  `chars_per_token`。测试：store 3＋app 4＋迁移集成 1（v7→v8）。
  **2026-11-08 补账**：净树（`git worktree` 于 `2fd76e6`）复跑 store 3/3、app 校准/折叠 4/4、
  migration 1/1 全绿；T268 与 Check 363 同批勾选／取证；CI 待运行（ADR-037）。
- **项 B（P1.2／FR-755，T265）**：新增 `whcode-app/src/compaction.rs`——`summarize()` 复用现有
  `Provider::execute` 取摘要（独立 `request_id`＝`<turn>-cmp-<iteration>`、`purpose=compaction`、
  显式 `COMPACTION_SUMMARY_MAX_TOKENS=1024`、与 turn 共用取消令牌、单次失败即回退**不重试**）；
  输入转写与输出摘要均有界（48k／8192 字符，超限截断并标 `truncated`；超限只停止累积，
  不取消共享令牌——摘要超限不得终止 turn）。事件面新增
  `CompactionStarted/CompactionSummary/CompactionFinished`（开／关 Critical、摘要 Content）：
  `Started` 在摘要调用前**单独提交**，崩溃留孤儿锁，由
  `whcode_store::turn::orphan_compactions`（上限 64）按 `request_id` 配对检测，下一个 turn
  以 `ContextState(orphan_compactions=N)` 呈现；`Finished` 记 `applied`／`failure_code`／
  `summary_skipped`。摘要成功但装配后仍超预算 → 不采用、回退结构折叠（摘要长度不是构造性
  预算保证），摘要正文仍可查。§2.3 的三条约束（复用 `Provider` 与 complete 路径、不新增线程、
  失败不重试）均满足。测试：compaction 8＋turn 4（成功／失败回退／超预算跳过／孤儿锁可见）
  ＋store 1＋domain 1；既有两项折叠用例改由“摘要不可用”入口驱动（意图不变）。
  Check 360＝exercised；ADR-051 同步修订（v1 的“LLM 摘要显式排除”被取代，并补
  “已知限制与失效条件”节）；CI 待运行（ADR-037）。
- **项 H（P2.1／FR-761，T271）**：`docs/guides/evidence-states.md`——七值与外部五态映射表、
  五条升级判据（证据形态决定态级、失败路径未执行不得升 `exercised`、可比性、降级不删叙事）、
  明确拒绝分数天花板并禁止界面展示分数；与 `check_counts.py` 枚举绑定为复审触发。
- **项 I（P7.1／FR-762，T273）**：`.github/scripts/check-coverage.py`（crate 级行覆盖 ≥90%，
  豁免清单为空且每条须带理由，工具缺失不假绿）；实测 app 90.35%、store 93.56%（首轮 app
  89.70%，补两项契约测试后过线），归档 `artifacts/coverage-phase1-2026-11-08.json`；
  CI `coverage-pilot` 按本 ADR 项 I 的“先登记非阻断”口径只在 schedule／手动触发。
- **项 J（P7.5／FR-763，T274）**：`.github/scripts/check-adr-limits.py`——存量豁免
  `LEGACY_MAX_ADR=62`＋`ADR-DB-BUILD.md`；新 ADR 须有“已知限制／失效条件”承载节且有正文；
  三路径自测（缺失/合规/空节）并接入工作流。
- **项 K（P7.6／FR-764，T275）**：`.github/scripts/smoke-sensenova.py`——三态
  `pass/skip/fail` 写 artifact；无凭据 `skip` 不记通过；实测有凭据路径 HTTP 200、1221 ms、
  usage 130/4，归档 `artifacts/sensenova-smoke-2026-11-08.json`；凭据只从环境变量或
  `local/sensenova.env` 读取，输出与 artifact 不含 key 与响应正文。

## 修订记录

- 2026-11-07（首版）：Phase 1 首批 11 项契约与顺序入库；A 的接线冻结与 B 的回退策略成文。
- 2026-11-16（项 4 余项收口）：§1 第 4 条“工具无预算”的三项缺口至此齐备——单工具超时
  （项 D／FR-757）、输出结构化契约（项 F／FR-759）已在案；“重复调用无提示”由 P1.10
  （FR-790、ADR-044 修订、T355—T356）收口：同工具＋同参数＋同输出到第 3 次注入一次 system
  提醒并落 `ToolCallRepeated` 事件（载荷无参数、`DisplaySnapshot` 级）。建议性提醒不改变
  终止判定，也不引入“单工具调用次数上限”（后者仍属未决预算策略）。

## 已知限制与失效条件

- 已知限制：只做执行层契约与判定语义，不做 UI、不新增 crate、不改平台层、不引入运行期插件；范围为 Phase 1 首批 11 项。
- 失效条件：执行层契约或证据语义修订（ADR-046 等）时复审；后续 Phase 由新 ADR 承接。
