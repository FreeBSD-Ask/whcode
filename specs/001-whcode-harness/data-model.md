# Phase 1 Data Model: WHCode — Rust 原生 LLM 编码 Harness

**Feature**: [spec.md](./spec.md) | **Date**: 2026-10-20

**来源**：任务书 §3（术语与状态模型）、§7（数据模型与持久化）。字段为逻辑模型，具体类型/DDL 在实现期确定；每张表都必须有 schema 版本与迁移脚本（FR-501、NFR-103）。

## 1. 核心实体（27 张表；v53 另有三个只读视图）

### workspace_meta
- 字段：`schema_version, workspace_id, created_at`
- 约束：工作区与 schema 版本的唯一事实源；一行
- 校验：`schema_version` 必须与 `schema_migrations` 最大已应用版本一致

### sessions
- 字段：`id, title, created_at, last_active_at, model, archived, status, stage, pinned`
- 约束：会话元数据，不含完整历史（G-04、FR-102）；`pinned` 为可逆组织态（T442／FR-813），
  排序时置顶优先，写入留 `session_pin` 审计
- 校验：`id` 工作区内唯一；`archived` 会话不参与活跃尾部；`pinned` 可空由读取层兜底为 FALSE

### tasks
- 字段：`id, session_id, title, stage, status, parent_id, acceptance_json, retry_count, updated_at`
- 约束：状态、依赖和验收条件可查询；`parent_id` 支持子任务层级（FR-406）
- 校验：`status` ∈ 任务状态枚举（§2.1）；`acceptance_json` 每条含可执行断言或人工检查清单说明（§4.3.3）
- 存储（schema v7 起）：`acceptance_json` 为 `VARIANT`（ADR-036）；写入走 `CAST(? AS JSON)::VARIANT`，
  读取用 `CAST(CAST(acceptance_json AS JSON) AS VARCHAR)`；顶层 JSON `null` 与非法 JSON 入库前拒绝

### stage_artifacts
- 字段：`id, session_id, task_id, stage, artifact_type, content, refs_json, parser_version, validated, version, created_at`
- 约束：内容、规范化引用和版本可追溯（FR-303/305）
- 校验：`refs_json` 引用的需求/任务 ID 必须存在（FR-306 检查无效引用）；`validated` 与门禁结果一致
- 存储（schema v7 起）：`refs_json` 为 `VARIANT`（ADR-036）；`content` 仍是 `TEXT`（任意文本，不转 VARIANT）

### events
- 字段：`seq, id, session_id, task_id, request_id, tool_call_id, client_id, kind, payload_json, ts, persistence_level`
- 约束：`seq` 在工作区内唯一且单调递增（§7.1）
- 校验：`kind` ∈ 事件类型枚举（contracts/event-schema.md）；`persistence_level` ∈ `full/metadata/redacted/omitted_by_policy`；payload 尺寸有上限，大正文走引用（R-05 风险对策）
- 存储（schema v6 起）：`payload_json` 为 `VARIANT`（ADR-034）。写入必须走“JSON 文本 → JSON → VARIANT”
  的显式链路（`CAST(? AS JSON)::VARIANT`，直接 `CAST(TEXT AS VARIANT)` 会得到 VARCHAR 变体）；
  读取、导出与 redacted 路径统一用 `CAST(CAST(payload_json AS JSON) AS VARCHAR)` 取回 JSON 文本；
  事件线格式仍是 JSON，契约不变。
- `client_id`（schema v27 起，z.A.001／FR-810）：客户端**安装**身份，可空。语义是“启动该
  work 的输入所携带的 command envelope clientId”，跨连接持久、与连接身份分离、不参与路由
  与鉴权。只在输入确实携带时写入；未携带与历史行一律 NULL（**不是**空串，也**不**由服务端按
  连接地址、User-Agent 或连接级 `ClientId` 代填）。形态由 `whcode_domain::InputClientId`
  在入口与写入路径各校验一次（≤128 字节、ASCII 字母数字与 `._:-`），非法即拒绝、不静默截断。
  投影据此派生 `activeInputClientId`（快照 schema v5）。该列**不**进入日志与错误消息。

### messages
- 字段：`id, session_id, role, content_ref, token_count, ts, parent_id`
- 约束：超大正文使用内容表或分块存储；查询必须有界（§7.1）
- 校验：游标键 `(session_id, ts, id)` 或等价稳定全序（§7.2）

### context_windows
- 字段：`id, session_id, window_start_seq, window_end_seq, total_tokens, summary_ref, created_at`
- 约束：记录摘要与原文范围关系（FR-107）
- 校验：`window_start_seq ≤ window_end_seq`；压缩后原始历史仍可查（FR-107）
- 口径登记（2026-11-12，ADR-066 决策 7）：现行写入路径把窗口边界写成**压缩发生时本 turn
  的事件区间**（`turn.rs`：`base_seq + 1 .. end_seq`），不是被折叠原文的消息区间。因此
  “哪些消息被遮蔽”**不得**由本表推断；事件三态分类改由同源派生（ADR-066），本字段语义修正
  须另立事项并单独取证。

### session_overview
- 字段：`session_id, by_stage_json, total, done, blocked, refreshed_at`
- 约束：可重建的预聚合数据，不作为唯一事实源（FR-506、§7.1）
- 校验：明确“强一致字段”与“最终一致概览字段”；提供重建逻辑（§7.3-8）
- 实现（T037）：`session_id` 为强一致键；`by_stage_json`、`total`、`done`、`blocked`、
  `refreshed_at` 为最终一致字段，可由 `tasks` 重建（`overview.rs`）；schema v6 起刷新用
  `MERGE INTO`（ADR-034），多源匹配同一目标行按 DuckDB 2.0 行为报错，不静默覆盖
- 存储（schema v7 起）：`by_stage_json` 为 `VARIANT`（ADR-036），可用 `variant_keys`／
  `variant_extract` 在引擎侧读取阶段键与计数

### checkpoints
- 字段：`id, task_id, step, delta_json, message_cursor, artifact_refs_json, ts`
- 约束：增量差分与引用，避免每步复制完整历史（FR-402）
- 校验：与对应状态变化在同一事务提交（FR-403、ADR-007）
- 存储（schema v7 起）：`delta_json` 与 `artifact_refs_json` 均为 `VARIANT`（ADR-036）；
  `delta_json` 的 64 KiB 上限与 `artifact_refs_json` 条目上限仍在 JSON 文本层校验

### tool_executions
- 字段：`id, tool_call_id, state, input_hash, started_at, finished_at, output_ref, side_effect_ref`
- 约束：支持恢复与不确定操作核对（FR-410、ADR-007）
- 校验：`state` ∈ `prepared/running/completed/failed/timed_out/interrupted/unknown`；副作用发生后未登记结果的记录必须可被恢复流程识别为 `unknown`

### audit
- 字段：`id, actor, action, target, detail_json, ts`
- 约束：强制放行、权限敏感操作和清理必须记录（§10.3）
- 校验：不随普通会话 TTL 自动清除，除非管理员显式设置审计保留策略；`action` 取
  `AuditAction` 稳定名，会话归档／取消归档为 `session_archive`（ADR-038），不得复用
  `db_purge`（归档不删行，混用会让清理审计失真）
- 存储（schema v7 起）：`detail_json` 为 `VARIANT`（ADR-036）；读取与展示走
  `CAST(CAST(detail_json AS JSON) AS VARCHAR)`，不改变审计保留策略

### runtime_state
- 字段：`name, enabled, backend, version, installed_at, payload_path`
- 约束：明确功能、后端和安装状态（§7.1）
- 校验：`enabled=false` 的运行时不得被工具注册表加载（FR-704）

### runtime_executions
- 字段：`id, task_id, runtime, script_hash, input_hash, runtime_fingerprint, state, exit_code, duration_ms, peak_mb, stdout_ref, stderr_ref, ts`
- 约束：执行追踪；内容按大小上限保存（§7.1）
- 校验：重复执行缓存仅用于纯函数或显式启用缓存的任务（FR-707）；stdout/stderr 引用遵守输出上限（FR-705）

### usage_anchor
- 字段：`scope, provider, model, prompt_tokens, completion_tokens, prompt_chars, ts`
- 约束：**只存一条**（主键固定 `scope='last'`，每次成功请求覆盖）；记录最近一次**供应商实测**
  usage 与该次请求字符数，供预算判断校准字符/token 比（FR-758／T268，ADR-060 项 E）
- 校验：`prompt_chars > 0`（否则无法导出比例）；本地估算 usage 不得写入（估算不是观测值）；
  供应商/模型不匹配或比例越出合理区间时调用方回退 4 字符启发式（FR-207）
- 导出：不在 `EXPORT_TABLES`（本地校准值，一次成功请求即可重建，不属工作区数据）

### approval_rules
- 字段：`tool, rule, created_at_ms, updated_at_ms`
- 约束：工具级审批规则的**本地**存储（T256／T257／FR-745；schema v9）：一条工具一行，
  规则变更 UPSERT，撤销即删除；只存 `allow`／`deny`——`ask` 是缺省询问行为，不持久化
  （表级 `CHECK (rule IN ('allow','deny'))`）
- 校验：条数上限 256（超限拒绝写入，不静默淘汰用户规则）；工具名非空且不超过 96 字符；
  设置页撤销要求 `approval.rule.write`，变更写 `permission_change` 审计（只带工具名与规则）
- 导出：不在 `EXPORT_TABLES`（本地偏好，跨工作区不随导出迁移）

### file_preimages
- 字段：`id, session_id, exec_id, path, size_bytes, content, skipped_reason, created_at`
- 约束：每个**成功**被写的文件一条——`write_file`／`edit_file` 每次调用一条，
  `apply_patch` 按 patch 内每个文件各一条（T289／FR-776／ADR-068；schema v11）；
  `content` 与 `skipped_reason` 恰有一个非空；每会话 ≤50 条、内容合计 ≤8 MiB，插入后按创建
  顺序裁剪最旧（资源铁律：不是工作区镜像）
- 校验：`path` 为工作区内相对路径；`content` ≤256 KiB；跳过原因取 `too_large`／`not_utf8`／
  `absent`（新建文件）；恢复必须预览→确认→审计（`preimage_restore`），审计失败即不执行
- 导出：在 `EXPORT_TABLES`（有界的会话派生数据，导出后仍可恢复）

### findings

评审发现台账（P2.2／FR-786／ADR-080，schema v12）。四要件 `gap`／`impact`／`owner_fix`／
`verification` 均 NOT NULL 且应用层校验非空与长度；`status ∈ {open,fixing,fixed,dismissed}`；
`severity ∈ {low,medium,high}`；`version` 为修复乐观锁（迁移必须带期望版本，冲突不覆盖）；
`fixed_at` 仅在 `fixed` 时落值；`session_id` 可空（跨会话发现无归属）。schema v14 起另增
`pattern`（模式归类，≤200 字符）、`recurrence_count`（显式复发登记计数，默认 0）、
`dismiss_reason`（`dismissed` 迁移必须带封闭原因码，ADR-084 决策 3）。`id` 形如 `FND-<n>`
（序列 `whcode_finding_id_seq`）。索引 `(status, created_at, id)`。随工作区导出
（`EXPORT_TABLES` 13 张之一）。

### interventions

学习捕获干预台账（P2.4／FR-794／ADR-084，schema v14）。四要件 `pattern`（≤200 字符）／
`action`／`expected_effect`／`verification`（各 ≤2000 字符）均 NOT NULL，应用层校验非空与
长度；`status ∈ {active,concluded}`；`outcome ∈ {effective,not_effective}`（仅 `concluded`
有值，由 store 按复发计数自动判定，人工不得指定）；`recurrences_before` 为登记时该模式复发
计数总和、`recurrences_after` 为结论时复算值；`version` 为乐观锁；`session_id` 可空；
`target_finding_id` 可空（关联首发发现）。`id` 形如 `INT-<n>`（序列
`whcode_intervention_id_seq`）。索引 `(status, created_at, id)` 与 `(pattern, status, id)`。
随工作区导出（`EXPORT_TABLES` 之一）。

### webhook_deliveries

出站 webhook 的幂等投递（P6.4／FR-788／ADR-079，schema v13）。

- 字段：`idempotency_key, endpoint, event_id, event_seq, status, attempts,
  last_status_code, last_error, created_at, updated_at`
- 约束：`idempotency_key` 主键，取值 `<endpoint>:<event_id>`（认领用
  `INSERT ... ON CONFLICT DO NOTHING`，影响 0 行即“已认领过”，不重复投递）；
  `status ∈ {claimed,delivered,failed}`（未知值读取即报错，不默认为 `failed`）；
  `attempts` 达到配置 `max_attempts`（1—5）即终态；永久失败（其余 4xx）由应用层把
  `attempts` 直接置为上限
- 校验：`last_error` ≤512 字符、`endpoint` ≤64、`event_id` ≤64；`last_status_code` 只在
  拿到响应时落值
- 索引：`(status, updated_at, idempotency_key)`
- 导出：**不在** `EXPORT_TABLES`，登记于 `EXCLUDED_TABLES`（机器本地投递状态，重建即可）

### fts_index_meta

FTS 索引时效（ADR-099／FR-807，schema v17；v18 增 tokenizer 刷新迁移）。

- 字段：`id, indexed_max_ts_us, indexed_rows, updated_at`
- 约束：单行表，`id` 主键且 `CHECK (id = 1)`；`indexed_max_ts_us` 为建索引时的
  `epoch_us(max(messages.ts))`，`indexed_rows` 为当时 `count(*)`
- 校验：检索前比对当前 `(max_ts_us, rows)`——相等即跳过重建（零成本），否则执行
  `PRAGMA create_fts_index('messages','id','content_ref', overwrite=1,
  tokenizer='opensearch_standard')` 并更新本行（tokenizer 见 ADR-099 T422 复审）
- 迁移 0018（schema v18）：删除本表单行，强制旧库以新 tokenizer 重建索引；
  表结构不变，`TABLE_COUNT` 仍为 22
- 导出：**不在** `EXPORT_TABLES`，登记于 `EXCLUDED_TABLES`（索引不随导出迁移，
  导入后按需重建）

### schema_migrations
- 字段：`version, applied_at, checksum`
- 约束：迁移可审计且不可重复误执行（§7.1）
- 校验：迁移失败时数据库不得被标记为新版本（§7.4）；从上两个受支持 schema 版本可迁移（NFR-103）

### 组织态、分屏、自动化与信任（v19—v25，T442／T443／T449／T450）
- `sessions.pinned BOOLEAN`（v19）：可逆置顶标记，读取层 `COALESCE(pinned, FALSE)`；
  `session_pin` 审计与更新同事务。
- `sessions.last_read_seq BIGINT`（v20）：最近标记已读的事件 seq；未读＝该会话内
  `seq > 游标` 的事件数，读取层兜底 0。`session_read_mark` 审计记游标值，撤销即回到 0。
- `session_drafts(session_id TEXT PRIMARY KEY, body TEXT, updated_at TIMESTAMP)`（v21）：
  每会话至多一行；正文上限 `MAX_DRAFT_BYTES = 16384`，超出显式拒绝。`session_draft`
  审计只记字节数与清空标记，不记正文；随会话删除与前像一同清理，随工作区导出
  （旧导出缺表按可选表处理）。
- `ui_layout(scope TEXT PRIMARY KEY CHECK scope='gui', pane_count, focus_index,
  sessions_json VARIANT, widths_json VARIANT, updated_at)`（v22）：单行 GUI 分屏布局；
  窗格 1—4、焦点唯一、会话引用在读取时不校验存在性（前端过滤已删除会话）。布局是
  界面偏好，不写审计、不进事件与投影。
- `automation_tasks(id TEXT PRIMARY KEY, interval_ms BIGINT > 0, first_run_ms BIGINT,
  idle_only BOOLEAN, max_retries INTEGER 1—3, prompt TEXT NOT NULL DEFAULT '',
  enabled BOOLEAN, last_slot BIGINT NULL, attempts INTEGER, updated_at TIMESTAMP)`（v23
  起 T450／FR-821；v24 增 `prompt` 列，T450／ADR-117）：自动化与定时任务配置与恢复
  状态；行数上限 16（应用层与 store 双重校验），`replace_all` 事务整体替换；`prompt`
  为到期后执行的提示 turn 内容，≤ 4000 字符，空串＝尚无动作（不伪造），调度器只
  产出槽位与提示、不自行驱动 turn（执行侧经装配根注入回调）。任务配置属工作区数据，
  随导出（旧导出缺表按可选表处理）。调度语义（到期判定、幂等键、唤醒预算）在
  `whcode-app::automation`，本表不承担。
- `hook_trust(hook_id TEXT PRIMARY KEY CHECK (length(hook_id) > 0), fingerprint TEXT NOT NULL
  CHECK (length(fingerprint) = 64), trusted_at TIMESTAMP)`（v25，T449／FR-820／ADR-114
  修订）：Hook 信任清单，行数上限 64；`fingerprint` 为定义（id＋event＋matcher＋command）
  的 SHA-256 十六进制，配置改动后指纹失配即回到未信任（配置不构成授权）。信任／撤销经
  `whcode-app::hooks` 的持久函数写入并审计（`permission_change`，target `hook:<id>`，
  detail 只记指纹不记命令正文）；工作区级安全配置，随导出（旧导出缺表按无信任导入）。

### 会话级 Prompt Snapshot（v50，z.A.005／FR-810）
- `session_prompt_snapshots(session_id TEXT PRIMARY KEY, provider TEXT, model TEXT,
  system_json VARIANT, updated_at TIMESTAMP)`：
  每会话至多一行，记录冻结的**静态**领先 system 消息与适用模型；无行＝无快照。
  正文上限 `MAX_SNAPSHOT_BYTES = 64 KiB`（`whcode-store::prompt_snapshot`），超出显式拒绝、
  不截断（半截 system 会改变协议语义）。
- 冻结口径（依据上游 `apps/zcode-cli/docs/design/v2/loop/prompt-snapshot.md`，commit
  `82a618d4`）：只冻结静态段（技能目录等）；MCP 连接失败公告、MCP instructions、
  计划模式引导与读取失败告示属**动态公告**，每轮重新构建并追加在快照之后。
- 适用性：`provider` 与 `model` 均匹配才适用（思考档位不参与比较）。子代理 turn
  （`depth ≥ 1`）不记录。
- 生命周期：压缩**应用成功**后删除该行（下一轮重新记录）；压缩未应用（`applied = "none"`）
  保留；分叉把父会话当前行复制给子会话。
- 不设外键（与库内其余表一致）：清理必须在单个事务内完成“逐表删除 + 审计同事务提交”，
  而 DuckDB 的外键检查不认本事务已删的子行；删除顺序由 `purge` 的显式清单保证，
  孤儿行风险由 `PurgeCounts.session_prompt_snapshots` 上报行数与回归测试覆盖。
- 不随工作区导出（`EXCLUDED_TABLES`）：缓存提示而非用户数据，目标库下一轮自行记录。

### 用量事实视图（v53，REC-006／005）
- 三个**只读视图**（`crates/whcode-store/migrations/0053_usage_facts.sql`），事实源是
  `events`，不物化、无写通点，因此不存在“事件与用量不一致”的状态：
  - `model_usage(request_id, iteration, session_id, turn_id, provider, model, protocol,
    status, prompt_tokens, completion_tokens, cached_prompt_tokens, latency_ms,
    finish_reason, started_at, completed_at)`：每次模型请求一行；`status` 为
    `completed`／`failed`／`started`（只有 `RequestStarted` 即 `started`，未闭合可见）；
  - `tool_usage(tool_call_id, session_id, turn_id, request_id, iteration, tool_name,
    state, side_effect, duration_ms, started_at, finished_at)`：每次工具调用一行；
  - `turn_usage(session_id, turn_id, status, termination_reason, iterations,
    model_request_count, tool_call_count, input_tokens, output_tokens,
    cached_prompt_tokens, started_at, completed_at)`：每个 turn 一行；无 `TurnFinished`
    即 `interrupted`，`termination_reason = "error"` 即 `error`，其余 `completed`。
- 投影只取事件里已记录的字段；上游有而本仓事件未记录的列（`cost_estimate`、
  `reasoning_tokens` 等）不出现——缺失显式，不伪造。token 缺省 0 表示“未上报”，
  不表示“用量为零”。
- 不计数 `TABLE_COUNT`（视图非表）、不随导出迁移、不进入 `purge` 清单：会话删除时
  事件被删，视图即时为空，无需清理。读取入口 `whcode-store::usage`（`load_turn_usage`／
  `load_model_usage`／`load_tool_usage`／`load_usage_totals`），列表行数有界
  （`MAX_USAGE_ROWS = 200`）。
- 升级路径：若测量证明视图读取不可接受，按 `session_overview` 模式升级为可重建物化表
  （ADR 先行）；在此之前不引入第二事实源。

## 2. 状态机（§3.1 状态常量）

| 状态机 | 状态集 | 约束 |
|---|---|---|
| 任务 Task | `pending, ready, running, blocked, completed, failed, aborted, interrupted, unknown` | 每次转换记录来源阶段、目标阶段、执行者、校验结果与时间戳；失败或未测试的验收条件不得使任务静默变为 completed（FR-311） |
| LLM 请求 | `queued, started, streaming, completed, failed, interrupted` | 流式期间可合并展示更新，但状态转换不得丢失（FR-206） |
| 运行时执行 | `prepared, running, completed, failed, timed_out, interrupted, unknown` | 超时/终止时记录原因、退出状态、stderr 尾部（FR-409）；副作用不确定 → `unknown`（FR-410） |
| SDD 阶段 | Constitution → Specify → Plan → Tasks → Implement → Converge（含 Clarify/Analyze/Checklist 门禁） | 应用层状态机；转换由工作流配置驱动并经应用服务校验（FR-302/308） |

状态名在代码、数据库、CUI JSON Schema 和 Web 协议中使用同一套枚举定义（§3.1）；枚举以 `whcode-domain` 为唯一出处。

## 3. 索引与游标（§7.2）

- `events`：至少 `(session_id, seq)`、`request_id`、`task_id`
- `messages`：`(session_id, ts, id)` 或等价稳定游标键
- `tasks`：`(session_id, status)`、`stage`、依赖引用
- 游标必须包含能形成稳定全序的键；向前/向后翻页使用不同明确的比较方向；不得仅以时间戳分页
- 索引与查询计划通过真实基准验证；不规定“所有全表扫描都失败”（小表或完整聚合的扫描可能是正确计划）

## 4. 事务与写入队列（§7.3）

1. 写者服务接收结构化命令，命令携带 `idempotency_key` 与期望的状态版本（适用时）
2. 队列有界；超容量时关键命令返回明确背压/失败，禁止无限堆积
3. 普通写入合并为事务：达到 500 行或 50 ms 任一阈值即提交（FR-503，M0/M1 基准校准）
4. 关键事件与危险操作意图提供显式 flush/提交确认
5. 数据库事务成功后才返回持久化确认；失败返回错误并保留可重试信息
6. 同一幂等键重复到达返回既有结果或确定冲突（V-106）
7. 查询结果流式迭代或有界批次，禁止长历史路径调用等价 `fetch_all` 的无界收集
8. 预聚合表可异步更新，但须区分强一致/最终一致并提供重建逻辑

## 5. 备份、导出与迁移（§7.4）

- 导出格式含版本、工作区元数据、产物、事件和内容清单；大对象使用可校验分块格式
- 导入前检查 schema 兼容性、文件路径、重复 ID、哈希和剩余磁盘空间
- 迁移前生成可恢复备份或确认已有备份；失败时数据库不得被误标记为新版本
- 压缩/重建需独占维护锁 → 先验证副本 → 再原子切换文件；Windows 文件替换与 BSD 文件锁语义分别测试（R-09）

## 6. ZCode 4.0 对齐计划实体（未冻结，2026-11-30）

本节只登记任务书 v4 需要评估的实体与字段方向，**不是已实现的 schema**；具体表名、列名、
迁移编号与索引在对应 FR 的批次落地时写入 §1—§5 并附迁移与回退证据。

| 实体／字段 | 用途 | 来源 FR | 约束 |
|---|---|---|---|
| 任务组织态（置顶／归档／分组／未读） | 任务侧栏分组、置顶、未读与时间线 | FR-813 | 持久、可撤销、写入审计；sessions 只读摘要，tasks 拥有组织态 |
| 会话活性摘要（sessions-index） | 列表活性、phase／attention | FR-813 | 不作为事实源；可由事件重建；有界 |
| Goal 目标（目标文本、状态、创建／替换时间、分叉继承） | `/goal` 设置／替换／恢复／只读查询 | FR-818 | 会话运行时拥有；经投影暴露；不写进普通消息 |
| 自动化任务（计划、幂等键、重试、唤醒预算） | 定时与空闲任务 | FR-821 | 默认关闭；幂等；重试上限；不常驻轮询 |
| Hook 信任（路径＋配置哈希＋版本） | Hook 生命周期执行前的显式信任 | FR-820 | 默认拒绝；配置变化失效；可撤销 |
| 分享导出清单（条目、脱敏级别、哈希） | 本地脱敏导出包 | FR-822 | 默认排除凭据与正文之外材料；可预览 |
| 用量与上下文摘要（只读投影） | 上下文窗口徽标、缓存命中、用量 | FR-816 | 只读、有界、不含正文 |

**冻结条件**：对应 FR 进入实施批次、迁移设计通过 G2、回退路径与备份验证完成后，才把
实体写入 §1 并升级 schema；在此之前任何“已建表”表述都属不实。
