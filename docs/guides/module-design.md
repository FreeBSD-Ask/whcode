# 模块功能设计（crate 级）

**日期**： 2026-10-21 | **依据**： IEEE 1016-2009（设计描述；该标准已停用，视图集思想仍用，架构描述锚点见 `standards-baseline.md`）、SWEBOK（架构与设计） | **配套**： `plan.md`、`data-model.md`、`contracts/`

每个模块写明：**职责 / 不负责什么 / 关键类型 / 依赖 / 失败模式 / 测试位置**。
新增模块必须补齐这六项，否则过不了 G2（设计基线）。

## 1. 依赖方向（单向，`test_layering` 强制）

```text
whcode-domain        （叶子：无内部依赖）
   ↑
whcode-platform      （唯一允许 cfg(target_os) 的 crate）
   ↑
whcode-app           （命令、权限、快照；不依赖前端；SQL 只在 store——ADR-018）
   ↑
whcode-store / whcode-llm / whcode-speckit / whcode-tools / whcode-runtime / whcode-mcp / whcode-lsp
   ↑
whcode-tui / whcode-cui / whcode-web / whcode-ssh / whcode-gui   （只经 app 访问状态，禁止触库）
   ↑
whcode-bin           （装配根：配置、日志、feature）
whcode-dev           （构建前置：DuckDB 载荷下载/校验/解包；不链接 DuckDB）
```

TLS 的依赖落点是这条边界的特例（ADR-031／ADR-040）：**出站**信任装配在 `whcode-llm` 的
`http` feature 内（`rustls` + `rustls-native-certs`），**入站**握手在装配根 `whcode-bin`
（`rustls`）；`whcode-web` 只持配置类型、路由与状态投影，**不引入 `rustls`**。

## 2. 逐 crate 设计

### whcode-domain

- **职责**：状态枚举（任务/LLM 请求/运行时执行/SDD 阶段）、事件类型与可靠性分级、结构化错误与
  信封、门禁结果与阶段转换、审计记录、追踪级别、时间戳 ISO-8601 换算。
- **不负责**：I/O、数据库、UI、网络、平台分支。
- **关键类型**：`TaskStatus`、`EventKind`、`EventRecord`、`WhError`、`GateResult`、`AuditRecord`、`TraceLevel`。
- **依赖**：仅 `serde`/`serde_json`/`thiserror`。
- **失败模式**：枚举取值与 data-model 不一致（由测试断言）；时间戳解析失败返回 `None`（禁转 0）。
- **测试**：`#[cfg(test)]` 内联（状态/事件/错误/门禁/审计/追踪共 24 例）。

### whcode-platform

- **职责**：进程终止策略（Windows 子进程树 / BSD 进程组）、路径约定、资源探测、终端尺寸与
  stdin 交互性判定、用户级字体注册材料（reg.exe 子进程读写 HKCU Fonts 键、用户字体目录
  与 Windows Terminal settings.json 候选路径探测，FR-717）。
- **不负责**：业务语义、重试策略；字体安装的编排与报告（属 whcode-app::fonts，
  注册表 trait 由装配根注入本模块实现）。
- **关键类型**：`TerminationPolicy`、`ResourceLimits`；`fonts::reg_query_value`/
  `reg_set_value`/`reg_delete_value`、`user_fonts_dir`、`windows_terminal_settings_paths`。
- **失败模式**：探测不到终端返回 `None`（调用方不得当作固定尺寸）；核数探测为 0 时 panic（启动期错误）；
  非 Windows 平台字体注册显式返回 `RuntimeUnavailable`（不伪装成功）；WT settings
  全部未命中由调用方表述为“未检测到”（不视为错误）。
- **测试**：内联 12 例（含终端探测稳定性、线程预算边界、字体键名与路径布局）。

### whcode-app

- **职责**：命令编排与权限（会话/任务/总览/快照）、有界队列语义（关键背压 / 快照可淘汰）。
  存储访问一律经 whcode-store 公共 API（ADR-018）；SQL 与连接管理不进本 crate。
- **不负责**：SQL、渲染、协议编解码、SDD 门禁判定（M4 起接入）。
- **关键类型**：`Capability`/`Actor`/`Policy`/`require`、`NewSession`/`SessionView`、
  `switch_session`、`TaskOverview`/`task_overview`、`TaskDetail`/`retry_task`/`abort_task`、
  `StateSnapshot`/`build_snapshot`、`ContextWindow`/`load_context`/`compress_context`、
  `EventsExport`/`events_export`、`ReplayPage`/`replay_since`、
  `TransitionContext`/`request_transition`/`force_advance`/`ForceAdvance`、`StageRole`、
  `BoundedQueue`、字体本机命令的 `fonts::BUILTIN_FONTS`/`FontRegistry`/`FontEnv`/
  `install`/`status`/`uninstall`（FR-717：本机资源命令，不触库、不经会话授权；
  注册表副作用经 trait 注入，应用层零平台分支）、四端能力登记表
  `surface::SurfaceEntry`/`SURFACES`/`validate`/`find`（FR-619 SSOT：58 条命令/视图
  × CUI/TUI/GUI/Web 四态，理由码见 ADR-032）与写命令门面
  `commands::FrontendCommand`/`CommandOutcome`/`CommandExecutor`/`execute_command`
  （FR-623：CUI/TUI/Web 七条写命令唯一执行入口，破坏性命令预览/确认语义单点化）。
- **失败模式**：权限拒绝统一 `permission_denied`（不可重试，FR-604）；切换只加载元数据 +
  预聚合概览 + 50 条尾部 + 游标（有界，V-101）；删除复用 purge 全链（预览/确认/审计/
  活跃保护，FR-509）；retry 仅 failed/aborted/interrupted 可用、abort 拒绝终态与
  `unknown`（FR-410）；快照缺失字段显式 `None`/空（M3/M4/M8 未实现，不伪造）；
  队列饱和返回 `backpressure`（可重试）；登记为预留/排除的能力被调用返回
  `not_supported`（退出码 55/Web 501，FR-620），未知路由仍为 404。
- **测试**：内联 44+ 例（会话生命周期与权限、切换有界、删除确认与保护、总览双范围、
  任务详情五类信息、retry/abort 状态机、快照与库内一致、上下文契约四元组与截断原因、
  压缩指针不删原文、事件导出脱敏与增量、补拉游标与完成性、SDD 门禁（V-202/V-203）
  与 force-advance 审计（V-206）、阶段角色确定性、字体来源三级布局解析、
  安装/卸载循环（dry-run 无副作用、文件占用不中断、终端配置两种形状解析））。
- **M2 决策记录**：命令事件发射延后至 M3（事件流交付时接线）；会话 `stage` 字段
  M4 前为 `None`；`context`/`llm`/`runtimes` 快照字段 M3/M8 前为占位。

### whcode-store

- **职责**：唯一 DuckDB 链接点；版本化 schema 与迁移（v4 增会话 ID 序列）；单写者服务；
  稳定全序游标分页；索引注册表与完整性检查；会话概览预聚合与重建；数据库监控与查询
  计划分析；会话归档、按时间清理与 TTL 及按 ID 删除（预览/确认/审计/活跃保护）；
  工作区导出/导入；compact（复制—校验—原子切换）与空间统计；WAL 阈值策略与
  checkpoint 触发；会话目录与任务投影存储原语（ADR-018）；评审发现台账（schema v12 引入，当前 schema 版本 v53，
  四要件＋修复乐观锁，P2.2／FR-786／ADR-080）；用量事实只读视图
  `model_usage`／`tool_usage`／`turn_usage`（schema v53，REC-006／005；事实源 `events`）；
  数据库冒烟。
- **不负责**：业务规则、权限判定（属 app）。
- **关键类型**：`WriterService`、`EventWriter`、`WriterConfig`、`WriteOutcome`、`Direction`、
  `EventCursor`/`MessageCursor`、`EventPage`/`MessagePage`、`REQUIRED_INDEXES`、
  `verify_indexes`、`SessionOverview`、`rebuild_overview`、`MonitorReport`、`plan_query`、
  `WriterStats`、`SmokeReport`、`PurgeCriteria`（before/ttl/sessions）、`PurgeProtection`、
  `PurgePreview`、`PurgeResult`、`preview_purge`/`execute_purge`/`set_archived`、`ExportFile`、
  `ExportReport`/`ImportReport`、`export_workspace`/`import_workspace`、`SpaceReport`、
  `CompactReport`、`compact_database`、`WalPolicy`、`apply_wal_policy`、`run_checkpoint`、
  `SessionRow`/`create_session`/`list_sessions`、`TaskRow`/`get_task`/`stage_distribution`、
  `latest_seq`。
- **失败模式**：提交失败保留待写批次（可重试）；超限载荷拒绝而非截断；空幂等键拒绝；
  迁移失败回滚且不登记版本；分页 `limit` 越界拒绝，不使用 `OFFSET`；索引缺失报
  `invalid_state` 并列出清单；概览重建对未知会话返回 `not_found`，失败不留半更新行；
  查询计划分析拒绝写语句（`permission_denied`）；写者队列深度仅供诊断，panic 后可能滞后；
  清理未显式确认即拒绝（`invalid_state`），执行时点复检活跃保护并报告跳过集，
  删除与 `db_purge` 审计同一事务（审计失败整体回滚），`audit` 行永不随会话 TTL 清除；
  归档对缺失会话返回 `not_found` 且不做部分更新；导出/导入拒绝未迁移库、格式或
  schema 不兼容、分块校验和漂移与主键/唯一键冲突（不做部分导入），导出只含业务表
  （`audit`/`runtime_state`/`schema_migrations` 不出库）；compact 副本校验失败不切换
  且原库可写，切换失败恢复备份；compact 与 `CHECKPOINT` 不承诺缩小文件，空间统计
  如实记录四项；WAL 设置值经白名单校验（拒绝引号/分号），高负载路径无强制 checkpoint。
- **测试**：内联 111 例（冒烟四步、迁移 v0→v7/v1→v7/v2→v7/v5→v7/v6→v7 与两类中断回滚、写者服务不变量、
  游标双向翻页与破平局、索引完整性、概览重建与滞后检测、监控四类信息与只读计划分析、
  清理预览—执行一致、确认拒绝、Abort 策略、TTL 边界与活跃窗口交互、归档全有或全无、
  导出导入往返（含时间戳无损）、格式/schema/校验和/冲突拒绝、compact 切换与校验拒绝、
  WAL 策略生效与非法值拒绝）；集成测试 `tests/integration/`：进程终止重启一致性
  （`durability`，子进程 abort 模式）、重复幂等键跨重启（`idempotency`）、清理/压缩
  四项空间统计与 VACUUM 不承诺（`space_report`）。

### whcode-llm

- **职责**（M3，已交付 T056—T064/T132）：Provider 抽象（能力探测/取消/流式/计量来源/
  超时/错误归一化 + 桩实现）、双队列事件路由（关键不丢弃/展示可合并并留可查询标记）、
  chunk 流编排（进度事件不含正文）、四级追踪与双层脱敏（字段名 + 值模式）与完整性标记、
  链路关联 ID 与断链检出、计量来源两级（供应商/本地估算，估算标记）、传输层进度事件
  （连接/断开/重连/字节计数/RTT/断连原因码）。
- **不负责**：持久化（事件由调用方落库）、UI 状态、真实 HTTP Provider。
- **关键类型**：`Provider`/`StubProvider`/`CancelToken`/`ChunkStream`、`EventRouter`/
  `pump_stream`/`PumpOutcome`、`IntegrityFlags`/`sanitize`、`Correlation`/`link`/
  `chain_breaks`、`Usage`/`estimate_tokens`、`TransportTracker`。
- **依赖**：`whcode-domain`；`http` feature 内 `ureq`（网络）、`rustls`（`ring` 提供者）与
  `rustls-native-certs`／`rustls-pki-types`（出站信任两档 + 追加根，ADR-040 决策 2）。
  默认构建不含网络依赖；不得引入第二加密提供者（`aws-lc-rs` 只作 `russh` 传递依赖存在）。
- **失败模式**：供应商错误归一化为 `WhError`（原文进 details）；关键队列饱和返回
  `backpressure`（可重试，不静默丢弃）；展示饱和丢弃最旧并累计合并标记；取消在
  下一轮迭代前与每个 chunk 前生效（跨进程经 `.cancel` 标记，真实 HTTP 流取消见
  `whcode-llm::http::client`；FR-723）；估算计量必须标记 `cost_is_estimate`（FR-207）；
  断链（相关事件缺 request_id）可检出（FR-204）。
- **测试**：内联 18 例（桩流式/取消/超时归一化、关键背压与展示合并标记、
  编排不携带正文、四级脱敏与完整性标记、关联与断链、传输事件有界）。

### whcode-speckit

- **职责**（M4，已交付 T068—T077）：版本化工作流配置与阶段定义（应用层状态机，
  FR-302）；Markdown 解析器（未解析段落/重复 ID/未识别字段报告 + 纠偏重试 ≤2 次后
  blocked 并保留原文，FR-303/309）；Constitution 创建/导入/变更审计（FR-301）；
  稳定 ID 与引用校验（FR-304）；双向追溯与断链检出（FR-305）；Analyze 五类缺陷检出
  （FR-306）；Converge 验收条件四态判定与差异报告（FR-310/311）。
- **不负责**：阶段转换执行（属 app/gates）、权限判定、运行时执行（M8）。
- **关键类型**：`SddStage`/`WorkflowConfig`、`ParsedTask`/`ParseReport`/
  `ParseBlocked`/`parse_with_retry`、`Constitution`、`IdRegistry`、`Traceability`、
  `AnalyzeReport`/`analyze`、`ConvergeReport`/`converge`。
- **失败模式**：解析失败保留原文并标记 blocked（不静默丢弃）；未知段落行进
  `unparsed_sections`（原文保留）；空产物视为解析失败；重复 ID 与未知字段显式报告；
  循环依赖 DFS 检出；`not_applicable`/`pass` 无证据即差异（FR-310）。
- **测试**：内联 21 例（工作流转换与四要素、三段解析与标注、异常报告、纠偏与阻塞、
  ID 归一化与引用、双向追溯、五类检出、四态判定与差异）。

### whcode-tools

- **职责**（M8 前最小）：工具注册、权限策略、执行意图与结果登记（ADR-007）。内置十件
  （读写/编辑/统一 patch/列目录/glob/grep/待办/交付物/计划模式）；可选两族经装配根注入——
  `shell`（`ShellExecutor`，ADR-070）与 LSP 四工具 `lsp_definition`／`lsp_references`／
  `lsp_hover`／`lsp_diagnostics`（`LspQueryExecutor`，P5.3b／FR-783／ADR-078）。LSP 四工具
  只读、位置参数对外 1 基（进执行器转 0 基）、空结果给可操作说明；本 crate 不依赖
  `whcode-lsp`（注入模式，分层不变）。
- **失败模式**：不确定副作用标 `unknown`；LSP 未配置扩展名／缺能力／超时／进程退出为结构化错误。

### whcode-runtime

- **职责**（M8）：Runtime Provider、payload 校验、子进程 worker、能力等级。
- **失败模式**：能力不足返回结构化错误（`runtime_unavailable`），不静默跳过。

### whcode-mcp

- **职责**（FR-736/737/738、ADR-054/055）：MCP 客户端最小集——传输抽象 `trait Transport`
  六原语解耦协议层与 I/O（stdio：`StdioTransport` 子进程会话——spawn 环境净化 /
  initialize 握手 / newline JSON-RPC 2.0 请求配对 / 超时看门狗 / shutdown 零残留；
  http：`HttpTransport` Streamable HTTP 请求-响应——每请求 POST + 会话头往返 +
  DELETE 关闭 + ureq 请求超时 + 取消前置检查）、`tools/list` 投影
  （`mcp__<server>__<tool>` 命名空间、三重上限）与 `tools/call` 调用；P6.2 起另含
  `resources`（`resources/list` 跟随 cursor、`resources/read` 128 KiB 上限、blob 只计数；
  投影为 `mcp__<server>__list_resources`／`__read_resource` 两个合成工具）与
  `instructions`（4 KiB/服务器、8 KiB 合计，注入时标注“外部内容”）。
- **不负责**：OAuth/SSE（ADR-055 §5 复审触发；无首手使用证据，留待真实矛盾）；工具登记
  与回填（turn 层 `execute_tool_call` 与 store 三步登记，本 crate 只产出结果）；空闲连接池；
  `resources/subscribe` 与 `resources/templates/list`（P6.2 显式不做）。
- **关键类型**：`McpConfig`、`McpSession`、`McpManager`、`McpManifest`、`CancelFlag`、
  `Transport`、`StdioTransport`、`HttpTransport`、`EofKind`。
- **依赖**：`whcode-domain`、`whcode-platform`（进程树终止/进程组）、`whcode-runtime`
  （worker 最小环境注入——服务层内横向依赖，ADR-054 §2.2 声明）、`serde_json`、
  `ureq`（Streamable HTTP，rustls；与 whcode-llm 同版本同口径，ADR-055 §2.10）。
- **失败模式**：单服务器连接失败记录不中断（正确的空与错误的空强制区分）；会话
  IO/协议失败标记 `broken` 后快速失败；超时看门狗杀树归因超时、取消归因取消
  （http：ureq 请求超时归因超时、取消前置检查归因取消）。
- **测试**：`#[cfg(test)]` 内联（协议/配置/投影/有界行读取）+ `tests/mcp_session.rs`
  （stdio fixture 服务器生命周期正反路径、零残留）+ `tests/mcp_http_session.rs`
  （http fixture `http-test-server` 握手往返/超时/取消/404/401/shutdown）。

### whcode-lsp

- **职责**（FR-782、ADR-078）：LSP 四查询客户端（封闭集）——基础协议帧编解码
  （`Content-Length` 必填、UTF-8、单条 1 MiB）、`.whcode/lsp.json` 显式 opt-in 配置、
  进程生命周期（reader 线程＋有界响应/通知通道＋Drop 时 shutdown→kill→join）、
  initialize 握手、查询前 didOpen，以及 definition／references／hover／诊断（拉取优先、
  推送缓存回退）。
- **不负责**：模型工具面（`lsp_*` 四工具与注册＝P5.3b）；不内置任何语言服务器
  （与运行时 payload 同口径，离线优先）；completion／rename／formatting／workspace symbol；
  客户端复用（每查询期一个客户端）。
- **关键类型**：`LspClient`、`Bounded<T>`、`LspLocation`、`DiagnosticSummary`、
  `ServerConfig`、`file_uri`。
- **依赖**：`whcode-domain`（错误码）、`whcode-runtime`（`apply_minimal_env`／
  `strip_credentials` 的单一实现，同 `whcode-mcp` 口径）、`serde`／`serde_json`。
- **失败模式**：服务器未声明能力 → `not_supported`；超时 → `tool_timeout` 并终止服务器；
  进程退出 → `io_error`；帧损坏或缺 `Content-Length` → `parse_error`；拉取诊断与推送缓存
  皆无 → `not_supported`（不返回空列表冒充“没有诊断”）。
- **测试**：`transport`／`config`／`client` 三段内联测试——含 `std::io::pipe` 协议级替身
  （握手＋四查询往返、服务器→客户端请求回 -32601、缺能力、超时），不启动外部进程。

### whcode-tui

- **职责**：六视图闭环（会话/任务/上下文/事件/Spec/diff，FR-601）+ 渲染纪律（只读快照、
  脏标记重绘、空闲零重绘、帧行数上界，§5.3/T083/T129）；事件循环接线最小化探测
  （T135/ADR-021）与主题精确色值（FR-612）；进入/恢复守卫。
- **不负责**：业务命令（经 app）；不在帧路径反序列化 JSON；**视图数据准备**——数据由
  装配根经 `ViewSource` 注入（当前为 `StoreViewSource`：`whcode-bin` 打开工作区库并经
  `whcode-app` 只读命令生成快照；打开失败时回退 `EmptyViewSource` 并显式告警）。
- **关键类型**：`UiEvent`、`TuiState`、`ViewId`/`ViewSnapshot`、`ViewSource`、
  `Renderer`、`RunOptions`、`ScriptStep`/`ScriptReport`、`TerminalSession`/`TerminalGuard`、
  `Theme`。
- **失败模式**：stdin 非交互时**不得**进入事件循环（Check 226）；Drop 中恢复失败不 panic；
  最小化探测失败按“未知”处理（不伪装最小化状态，见 ADR-021 修订）。
- **测试**：内联 41 例（含六视图固定尺寸帧、帧预算归档、脚本化门控/零重绘证据——
  `run_scripted_steps` 与真实循环共用 `LoopCore`）+ 真实控制台取证（一次性本机探针，
  已随 local 清理移除；六视图帧落盘 artifacts/）。

### whcode-cui

- **职责**（M3 已交付 T062/T065；M5 继续）：预算视图（当前预算/装入来源/截断原因，
  FR-108）；事件 JSON/JSONL 查询与导出（脱敏策略随导出注明，FR-205）。
  均为应用服务的展示包装（前端禁止触库，ADR-003/005）。
- **职责**（M4 已交付 T078；M5 继续）：`force-advance` 视图（reason 必填 + 审计，
  FR-312）。M5：clap 命令树、`--json` 信封、稳定退出码、dry-run。
- **失败模式**：错误输出四字段齐全；`redacted` 下秘密不出现在导出（V-110）；
  破坏性命令必须预览/确认。

### whcode-web

- **职责**（M6）：HTTP/WebSocket 适配器、默认回环绑定、认证与 Origin 校验（ADR-022）；
  极简前端（ADR-014）；`assets` 静态资产在**编译期嵌入**二进制（固定白名单路由，
  无目录遍历面）。
- **进程入口**：`whcode-bin` 的 `serve --web` 装配（contracts/cui-cli.md §1）：
  工作区库 → 回环监听 → 顺序服务循环（单线程；DuckDB `Connection` 为 `Send` 非
  `Sync`，ADR-002）；WS 为 RFC 6455 握手 + 事件广播；turn 期间增量以 `llm.chunk`／
  `llm.loss` 帧推送（ADR-058）。
- **公开面**（ADR-058 M10）：`api::{parse_request, error_response, json_body, body_str,
  optional_body_str, turn_request_from_body}` 供装配根复用——`turn_request_from_body` 是
  `/api/llm/run` 与 serve 工作线程拦截的**唯一** `TurnRequest` 构造器（防两处漂移）；
  `error_response` 的 `Backpressure → 503` 是 turn 繁忙的统一语义。
- **依赖**：`whcode-app`／`whcode-domain`／`serde_json`／`duckdb`（仅透传 `Connection` 类型）；
  **不引入 `rustls`**——入站握手状态机在装配根 `whcode-bin`，本 crate 只持入站 TLS 配置类型、
  状态投影与证书路由（ADR-040 决策 3）。
- **失败模式**：无认证时对外监听拒绝启动（V-110）；非回环 Origin 拒绝（ADR-022）；
  请求体有界（`MAX_MESSAGE_BYTES`）。

### whcode-ssh

- **职责**：内置 SSH 客户端（known_hosts 风格 TOFU 信任校验，ADR-005/030；默认命令策略只放行
  首 token 为 `whcode`／`whcode.exe` 的远端命令，任意系统 Shell 需显式 `allow_shell` 并留审计）；
  M7 服务端（公钥认证、会话隔离、受限入口、单写者执行器，ADR-030）。四平台现场验收按 ADR-013 延后。
- **依赖**：`whcode-app`（应用服务与权限判定）、`whcode-domain`、`russh 0.64`、`tokio`；
  `duckdb` 仅用于**透传**装配根注入的 `Connection` 类型（同 `whcode-web` 先例），
  本 crate 不自行打开数据库（`Connection::open` 只出现在测试）。
- **关键类型**：`SshTarget`、`ExecReport`、`ExecRegistry`（客户端）；
  `SshServer`、`SshPolicy`、`CommandExecutor`、`KnownHosts`、`HostKey`（服务端）。
- **失败模式**：无退出状态判 `unknown`；输出尾部有界并标记截断；认证失败结构化拒绝并审计；
  命令队列满背压（容量 64）、执行超时 30 s；主机密钥不匹配拒绝且不改写信任文件；
  客户端默认拒绝非 `whcode` 命令（`PermissionDenied`，需显式 `allow_shell` 并留审计）。

### whcode-gui

- **职责**：原生桌面 GUI（FR-711—FR-715、ADR-027；**交互对等见 ADR-056**——对话视图
  与会话/任务/清理写命令，turn 经后台线程执行不冻结界面）；iced + `tiny-skia` 软件光栅，
  默认不创建 GPU 上下文。
- **依赖**：`whcode-app`（只读快照 `view_source` + 写命令 `commands` 门面 + turn）与
  `whcode-domain`（i18n）；不直接触库——连接由装配根注入（执行器走门面，ADR-003）。
- **关键类型**：`RunOptions`（含 `command_executor`／`llm_executor` 注入）、`GuiTheme`
  （四套精确色值，`t` 键循环切换、不重启；`terminal-green` 为纯黑底 OLED 兼容 + 荧光绿
  `#00FF00`）、`State`（快照 + 选择位置 + 对话/操作状态）、`GuiLlmExecutor`
  （Send+Sync，后台线程 `run_with_progress` 逐块进度回调）。
- **失败模式**：窗口/渲染后端初始化失败返回 `iced::Error`；字体来自仓库内置的
  OFL 子集（FR-716／ADR-028），四类文本按字符显式分段：比例文本拉丁 Inter／CJK
  Noto Sans CJK SC，等宽文本拉丁 JetBrains Mono／CJK Sarasa Mono SC；子集缺字由
  系统字体栈回退，界面降级但不 panic。
- **资源预算**：空闲 1200×800 下 RSS ≤ 96 MB、私有 ≤ 80 MB、线程 ≤ 24、句柄 ≤ 256、
  CPU ≤ 0.2% 单核（实测见 `artifacts/gui-run-2026-10-23/summary.json`）。

### whcode-bin

- **职责**：装配根（配置、日志、`doctor`、`bench`、TUI 启动、feature 组合）；入站 TLS 握手与
  非阻塞连接层（`tls.rs`）、工作区证书库初始化与 `doctor` 证书状态（ADR-040）。
- **失败模式**：配置解析失败返回 `parse_error`（不可重试）；退出码稳定（0/1）；启用入站 TLS
  而证书材料不可用时拒绝启动并给出证书库路径与 `--tls off`（不静默降级明文）。

## 3. 跨模块约束

| 约束 | 说明 | 强制方式 |
|---|---|---|
| 单写者 | 所有写入经 `whcode-store`；前端不触库 | `test_layering` |
| 同事务 | 任务状态、关键事件、检查点引用同事务提交（FR-403，M1 起） | 集成测试 |
| 错误模型 | 一律 `WhError`（四字段），不得自造错误结构 | 契约测试 |
| 状态命名 | 复用 domain 枚举，不得字符串字面量 | 代码评审 + 测试 |
| 平台分支 | 仅 `whcode-platform` | `test_layering` |

## 4. 新增模块的准入清单（G2）

- [ ] 写出六项（职责/不负责/关键类型/依赖/失败模式/测试位置）
- [ ] 依赖方向符合上图；平台分支不越界
- [ ] 错误码归属明确（复用 `ErrorCode` 或经 ADR 新增）
- [ ] 至少一个正向与一个失败路径测试
- [ ] 若引入新依赖：许可为 BSD-2 兼容、非 GPL 传染、可交叉检查
