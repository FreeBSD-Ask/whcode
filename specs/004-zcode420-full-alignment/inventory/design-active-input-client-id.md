# 设计卡：activeInputClientId（z.A.001）

- 状态：设计待批准，未实现
- 日期：2026-12-22
- 上游基线：ZCode 4.2.0，commit `82a618d4`
- 关联：004 `z.A.001`（turn 头与投影行）、ZA-011、FR-810、Check 511
- 判定：WHCode 当前不存在可用的客户端身份来源。按任务规则第 3 条，本卡登记方案后停止，
  不写代码、不硬编码、不伪造。

## 1. 上游语义

- `ActiveWorkSummary.clientId` 可选，注释写明“启动该工作的输入的命令信封 clientId；
  仅 primaryTurn 写入，供 sessions-index 派生 activeInputClientId”
  （`local/zcode-src/docs/v4-refactor/10-protocol-spec.md` 第 510 行）。
- `SessionSummary.activeInputClientId` 是可选字符串，取自 `control.activeWorks` 中 primaryTurn
  的 `clientId`。只有执行中且该输入带 clientId 时才出现；执行结束后缺席；参与摘要判等；
  唯一消费方是 Host 的手机推送观察器，侧栏与 UI 不读取它
  （`local/zcode-src/docs/v4-refactor/14-sessions-index.md` 第 44 行起）。
- `clientId` 由客户端首装生成并存于 localStorage，跨连接持久，与 `connectionId` 分离，
  不参与路由（同文件第 24、25 行）。

## 2. WHCode 现状核查

| 候选来源 | 证据 | 判定 |
|---|---|---|
| 事件类型与事件记录 | `crates/whcode-domain/src/event.rs`：`EventKind` 共 23 种，无客户端身份；`EventRecord` 字段为 `schema_version`／`seq`／`id`／`kind`／`session_id`／`task_id`／`request_id`／`tool_call_id`／`payload`／`ts_ms`／`persistence_level` | 无来源 |
| `events` 表与读取行 | `crates/whcode-store/src/turn.rs` 的 `append_turn` 写入列同上；`crates/whcode-store/src/query.rs` 的 `EventRow` 同样无客户端列 | 无来源 |
| `TurnStarted` 载荷 | `crates/whcode-app/src/turn.rs` 第 833 行起：`kind`、`turn_id`、`depth`、`attachments`、`attachment_bytes` | 无来源 |
| `TurnRequest` | 同文件第 153 行起：会话、剖面、提示词、模型、迭代、预算、工作区、深度、steer、附件；无客户端身份 | 无来源 |
| `FrontendCommand`／`CommandEnvelope` | `crates/whcode-app/src/commands.rs` 第 744 行起：信封只有 `command_id`（幂等身份）与 `base_revision`（乐观并发），命令本身无客户端身份 | 无来源；`command_id` 是单条命令的幂等 ID，不是稳定的客户端身份 |
| `Actor` | `crates/whcode-app/src/authz.rs` 第 97 行起：调用者 ID 用于权限与审计，不写入 turn 事件；它是用户／调用方身份，不是上游口径的客户端安装身份 | 语义不等价 |
| Web 广播 `ClientId` | `crates/whcode-web/src/broadcast.rs` 第 64 行：`ClientId(u64)` 由 `BroadcastState::register` 按连接分配，仅用于订阅队列与推送；不落库，不进入 `run_turn`。上游明确区分 `clientId` 与 `connectionId`（R-08），此值属后者 | 语义不等价，且 `whcode-web` 不在本任务所有权内 |
| 投影输入 | `crates/whcode-app/src/projection.rs` 只读 `conversation_tail` 与 `query::events_page`；快照字段为 `schema_version`／`session_id`／`epoch`／`seq`／`rows`／`truncated`／`latest_file_changes`／`completed_activity_count` | 无客户端身份可读 |

补充事实：WHCode 目前没有与上游手机推送观察器等价的消费方（Webhook 只投递事件负载，
不存在会话摘要订阅）。因此该字段即使实现，当前也只能是观察型字段，缺少真实消费者。

## 3. 需要新增的事件字段

### 3.1 推荐方案 A：`TurnStarted` 载荷可选键

- 在 `TurnStarted` 载荷新增可选 `client_id`（字符串）。只在启动该 turn 的输入确实携带客户端
  身份时写入；不携带时省略该键，而不是写空串。
- 取值约束与 `CommandId` 同口径：非空、至多 128 字节、只允许可打印 ASCII 标识符字符
  （字母数字与 `.`／`_`／`:`／`-`）。超长或不合法在入口拒绝（`parse_error`），不静默截断。
- 不新增 `EventKind`，不改表结构：`payload_json` 是 `VARIANT`，加键不需要数据库迁移。
- 投影派生：取最新一个未闭合 turn（`TurnStarted` 无对应 `TurnFinished`）的 `client_id`；
  turn 结束后缺席；多个未闭合 turn 时只取最新（primaryTurn 口径）；不读取子代理会话。

### 3.2 备选方案 B：`events.client_id` 列

- 新增迁移 v27（`ALTER TABLE events ADD COLUMN client_id TEXT`），
  `TurnEventDraft`／`EventRecord`／`EventRow`／导出与分叉复制同步。
- 代价：data-model、导出格式、分叉与保留策略全部要跟进；投影仍要回扫事件。
- 结论：不推荐。方案 A 已能表达同一事实，方案 B 增加一处长期 schema 负担，收益只是 SQL 可直接过滤，
  而当前并无按客户端过滤的需求。

## 4. 协议版本与兼容策略

| 层 | 变更 | 兼容策略 |
|---|---|---|
| 事件 JSON | `TurnStarted.payload.client_id` 可选键 | 纯增量；旧读者忽略未知键。`EventRecord.schema_version` 维持 1（信封结构未变），在 `contracts/event-schema.md` 登记该键 |
| 命令信封 | `CommandEnvelope` 新增可选 `client_id` | 匿名／旧入口不携带时为 `None`，行为与现状一致 |
| Web 命令帧 | 客户端可在命令帧带 `clientId` | 旧客户端不发送即缺席；不得由服务端代填 |
| 投影快照 | `PROJECTION_SCHEMA_VERSION` 4 → 5，新增可选 `active_input_client_id` | `ProjectionStore::apply_snapshot` 对版本不等一律 `SchemaMismatch`，因此旧前端会显式拒绝并重同步，而不是误读。需要四端同步升级，或决定保持 v4 以“缺字段即能力缺席”处理（见第 8 节决策 4） |
| 增量帧 | 新字段若为快照级，`ProjectionDelta` 不承载它 | 需扩展 `apply` 入参或在 `TurnHeader` 行内承载；否则仅改字段不发帧，违反“有变化必有帧”的既有判据（见决策 6） |

## 5. 迁移与数据影响

- 方案 A 无数据库迁移。历史事件没有 `client_id`，投影返回 `None`，这是正确的缺席，不是错误的空。
- 导出、导入、分叉按载荷原样复制，不需要改 SQL；保留与清理不受影响，前提是 `client_id` 有长度上限。
- 隐私：`clientId` 是跨连接持久的客户端标识，属可关联数据。必须不进入日志与错误消息；
  是否进入事件持久层与导出需要显式批准（上游把它放在会话摘要而非事件日志，且只用于推送判定）。
- 安全：不得用于鉴权或路由（上游明确不参与路由）；不得由服务端根据连接地址、User-Agent
  或 `ClientId(u64)` 代填，否则就是伪造。

## 6. 实施落点与文件所有权

本任务只允许改 `crates/whcode-app/src/projection.rs`、`crates/whcode-domain/src/event.rs`、
`crates/whcode-store/**` 与本卡。完整实现至少还需要：

- `crates/whcode-app/src/commands.rs`（信封字段）；
- `crates/whcode-app/src/turn.rs`（`TurnRequest` 与 `TurnStarted` 载荷）；
- `crates/whcode-bin/src/serve.rs`、`crates/whcode-web/**`（入口透传）；
- 四端客户端（CUI／TUI／GUI／Web）的身份生成与持久化；
- `specs/001-whcode-harness/contracts/`（事件与 Web 协议）、`data-model.md`（若走方案 B）。

因此即使方案获批，也需要先扩大文件所有权，不能在当前范围内落地。

## 7. 测试计划

投影单元测试（`projection.rs`）：

1. 正例：未闭合 turn 的 `TurnStarted` 带 `client_id`，投影为 `Some`。
2. 反例：同一 turn 写入 `TurnFinished` 后投影缺席。
3. 反例：未闭合 turn 但 `TurnStarted` 无 `client_id`，投影缺席。
4. 反例：无任何 turn 事件（旧会话），投影缺席。
5. 多 turn：旧 turn 带 client A、最新未闭合 turn 带 client B，只取 B；旧 turn 完成后不得把 A 带回来。
6. 迟到／乱序：`TurnFinished` 先于对应 `TurnStarted` 到达时按现有 span 配对规则处理，不得张冠李戴。
7. 有界：超过 128 字节或含非法字符的 `client_id` 在入口被拒绝，投影永远看不到非法值。
8. 版本：v5 快照往返；v4 客户端收到 v5 返回 `SchemaMismatch` 且不清空既有行（复用现有用例）。

入口与应用层测试（需扩大所有权）：

9. `TurnRequest` 带客户端身份时 `TurnStarted` 载荷含该值；不带时载荷无该键（不得写默认值）。
10. Web 命令帧的 `clientId` 原样进入信封；连接级 `ClientId` 不得冒充。

端到端／证据：

11. 执行中出现、结束后缺席的完整序列（快照＋增量＋重同步）。
12. 四端状态登记与上游证据路径回填；未取得前保持 `部分`。

## 8. 决策（2026-12-22 用户逐条批准）

以下结果覆盖第 3 节的建议：

1. **采用方案 B**：`events.client_id` 列＋迁移 v27；`TurnEventDraft`／`EventRecord`／`EventRow`／导出与分叉复制同步更新；data-model 同步。第 3.1 节方案 A 保留为历史建议。
2. **批准扩大文件所有权**：`commands.rs`、`turn.rs`、`whcode-web`、`whcode-bin` 与四端客户端；契约文档与 data-model 同步。
3. **前端生成并持久化** `clientId`，随命令信封传递；**允许**进入事件持久层与导出（不得进入日志与错误消息）。Web 用 localStorage 等价物，CUI／TUI／GUI 用各自本地配置目录；不得由服务端代填。
4. **投影升 v5 并强制四端同步**；旧前端收到 v5 必须 `SchemaMismatch` 并重同步，不得静默缺席。
5. **建等价观察器**：手机推送观察器属于远程面，依赖已批准的远程安全与推送 ADR（见 ZA-034）；本批只落字段与四端显示，观察器在对应 ADR 批准后实施。
6. **增量帧用 `ProjectionDelta` 快照级承载**；扩展 `apply` 入参，并有“有变化必有帧”的测试。
7. **崩溃残留显式 `interrupted`**：未闭合 turn 不显示为仍在运行；client id 保留但标注中断，恢复后按新 turn 重判。

## 9. 非目标与停止点

- 不以 `ClientId(u64)`、`Actor.id`、`command_id`、User-Agent、连接地址冒充 `clientId`。
- 不在无来源时硬编码常量或写默认值。
- 本卡只登记设计，不实施；待上述决策批准并扩大所有权后再排期。
