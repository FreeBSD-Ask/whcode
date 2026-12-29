# tests/integration

端到端集成测试（tasks.md T008 起）：存储—事件—检查点—恢复—门禁链路。
经本包 `Cargo.toml` 的 `[[test]]` 显式注册（嵌套目录必须显式声明）。

## 已建立

常规回归（直接 `cargo test` 执行）：

- `test_migration.rs`（`migration`）——v0／v1／v2／v5 → 当前版本与 v6→v7、v7→v8 迁移、v2／v3 中断回滚；
  现行 schema v53（`whcode-store::schema::STORE_SCHEMA_VERSION`，迁移 0001—0053）：
  `events.payload_json` 与其余 6 个 JSON 语义列为 `VARIANT`，`stage_artifacts.content` 仍为 `TEXT`
  （T033、T036；ADR-034/036）；v8 增加 usage 锚点单行表（FR-758／T268，ADR-060 项 E）。
- `test_durability.rs`（`durability`）——已确认事务的进程终止/重启一致性（T043）；子进程用例
  带 `#[ignore]`，只由父测试以环境变量调用。
- `test_idempotency.rs`（`idempotency`）——重复幂等键跨重启不增行（T044）。
- `test_space_report.rs`（`space_report`）——清理/压缩空间四项统计与 VACUUM 不承诺（T045）。
- `test_session_switch.rs`（`session_switch`）——10 万事件会话的有界加载与游标稳定性（T054）。
- `test_overview_perf.rs`（`overview_perf`）——1 万任务概览 p50/p95/p99，对照 ADR-025 冻结值（T055）。
- `test_trace_and_context.rs`（`trace_and_context`）——脱敏、链路串联、预算截断与重连补拉
  （T067、V-103/V-104）。
- `test_extreme_scale.rs`（`extreme_scale`）——1M 事件极限规模 X1—X5；进程峰值 RSS 由
  `whcode-xtask measure-resources --test extreme_scale`（`--features bench-measure`）外部测量。
- `test_sdd_gates.rs`（`sdd_gates`）——V-201—V-207。
- `test_runtime_acceptance.rs`（`runtime_acceptance`）——V-301—V-307。
- `test_turn_loop.rs`（`turn_loop`）——turn 循环集成验收：事件 seq 单调、`turn_id` 贯穿、
  messages 轮次可重建会话对话（T211、Check 307、FR-718—724）。

实验记录器（`#[ignore]`，需 `-- --ignored` 显式运行）：

- `test_writer_stress.rs`（`writer_stress`）——写者服务并发压力实验（T034、ADR-017），
  结果写 `artifacts/writer-service-stress.json`；由 stability workflow 驱动。
- `test_query_plan.rs`（`query_plan`）——索引与查询计划基准（T036、§7.2），含 VARIANT 用例，
  报告写 `artifacts/query-plan-report.json`；由 stability workflow 驱动。
- `test_memory_limit.rs`（`memory_limit`）——DuckDB `memory_limit` 边界实验（ADR-012）：
  ①基线组（128／192／384／1024 MB × 2000／20000 条，stability workflow 驱动）；
  ②大载荷组（1 MiB × 512 条，2026-11-03）；③**溢写路径组**（96MB × 1.5M 行外排序，
  `temp_directory` 峰值轮询＋缺失/不可写路径，2026-11-16 M1 校准收口，结果写
  `artifacts/memory-limit-spill-experiment.json`）。

夹具生成器（非验收断言）：

- `seed_web_demo.rs`（`seed_web_demo`）——生成 `artifacts/web-demo/whcode.duckdb` 演示工作区；
  打开前删除旧库与 WAL，避免旧存储版本无法容纳 `VARIANT` 列。

## 端到端场景（REC-005，ZR-009）

六个端到端场景各是一个 `[[test]]` 目标，共用夹具模块 `e2e_support.rs`（不注册为目标）。
覆盖“命令门面／turn 落库到读路径回显”的完整链路，crate 内单测不重复覆盖：

| 目标 | 场景 |
|---|---|
| `e2e_session_lifecycle` | 会话创建与恢复（`SessionNew`／归档预览→确认→恢复、文件库重开持久化、缺失会话 `NotFound`） |
| `e2e_tool_approval` | 工具执行与审批（`run_turn_with_approval`＋`InteractiveApprovals` 四态：批准执行与拒绝回填） |
| `e2e_compaction` | 上下文压缩（`compact_now` 模型摘要成功路径与短摘要失败路径） |
| `e2e_fork` | 分叉（边界校验拒绝非边界／越界、边界内事件前缀同构继承、源会话不变） |
| `e2e_steer` | steer 背压（有界队列、注册表、每步消费与空队列不产生事件） |
| `e2e_projection` | 投影迟到帧（真实快照下迟到帧 `Duplicate`、gap／epoch／无 base／schema 失败路径） |

## 运行

```powershell
# 常规回归
cargo test -p whcode-tests --test migration
cargo test -p whcode-tests --test durability

# 实验记录器（独占运行，避免资源测量互相污染）
cargo test -p whcode-tests --test writer_stress -- --ignored --nocapture
cargo test -p whcode-tests --test query_plan -- --ignored --nocapture
cargo test -p whcode-tests --test memory_limit -- --ignored --nocapture

# 夹具生成
cargo test -p whcode-tests --test seed_web_demo
```

运行期产物只写 `artifacts/`（如 `artifacts/query-plan-report.json`），不写回 `tests/`。
