# 既有代码复核表（T456／FR-827／ADR-108）

- **日期**：2026-12-02
- **范围**：17 个成员 crate ＋ `tests`（`whcode-tests`）
- **基线提交**：`4588f8d`（会话置顶落地后的全绿基线；独立 worktree `local/wt-review` 检出，
  独立 `CARGO_TARGET_DIR`，避免与并行会话的未提交改动混用）
- **判定标准**：ADR-108 四级结论（保持／重构／重写／退役）与六条重写判据
- **结论**：保持 18；重构 0；重写 0；退役 0。登记 3 项结构债（非重写）与 4 项证据缺口。

## 1. 证据

| 证据 | 内容 | 位置 |
|---|---|---|
| 全量测试 | `cargo test --locked --workspace`：74 个测试二进制全部 ok，1590 passed，0 failed，19 ignored | `local/wt-review-test.log`（本机，不入库） |
| CI 复核 | `platform-verification` run [46861399086](https://github.com/FreeBSD-Ask/whcode/actions/runs/46861399086)（`88d30da`）success；`platform-windows` 通道另跑 `runtime-js`、ignored 专项，合计 1746 passed | GitHub Actions 日志 |
| 单 crate 计数 | 逐个 `cargo test --locked -p <crate>`（`whcode-llm` 补 `--features http`，与 workspace 特性统一后的口径一致） | 本文第 2 节 |
| 静态结构 | 自有 crate 的 `unsafe` 出现 0 次（仅注释提及）；`cfg(target_os)` 仅 `whcode-platform`（22 处）；SQL 只在 `whcode-store` | `rg`／`test_layering` |
| 覆盖率 | `whcode-app` 行覆盖 89.42%、`whcode-store` 89.70%（FR-762 阈值 90%，CI 非阻断） | `whcode-xtask coverage` |
| 分层与布局 | `test_layering`、`test_layout` 在基线与 CI 均通过 | CI 日志 |

本表是结构级＋测试级复核，不是逐行代码审计；凡涉及“串行瓶颈”“并发模型错误”的判断，
没有同夹具测量即标 `[待验证]`，不据此重写（ADR-108 §4）。

## 2. 复核表

依赖计数为 `Cargo.toml` 直接依赖数（外部依赖不含 `whcode-*`）；LOC 为 `src/` 下 Rust 行数。
测试数为基线提交的单 crate 实测（括号内为特性说明）。

| crate | 职责边界 | 契约来源 | 并发模型 | 资源上限（示例） | 测试 | 结论 |
|---|---|---|---|---|---|---|
| `whcode-domain` | 状态、事件、错误、门禁、审计、追踪、i18n；零 I/O | `data-model.md`、ADR-036、ADR-085 | 无线程、无共享可变状态 | `MAX_PENDING_APPROVALS`、`MAX_RETAINED` 等 17 个常量 | 90 | 保持 |
| `whcode-platform` | 平台分支唯一落点：进程树终止、终端探测、字体注册表 | ADR-013、ADR-073、FR-717 | 子进程 `reg.exe` 短生命周期；无自建线程池 | 终端探测返回 `None`；核数为 0 启动期失败 | 30 | 保持 |
| `whcode-store` | 唯一 DuckDB 链接点、迁移、单写者、分页、清理、导出导入、compact | ADR-018、ADR-036、ADR-080、`data-model.md` | 单写者服务＋有界写队列；读连接只读 | `MAX_LIST_LIMIT`、`ROWS_PER_CHUNK`、`MAX_APPROVAL_RULES` 等 45 个常量 | 203 | 保持 |
| `whcode-app` | 命令编排、权限、快照、投影、turn、字体编排；不触 SQL、不依赖前端 | ADR-003、ADR-018、ADR-032、ADR-044、ADR-106 | 命令同步执行；turn 队列有界；投影 delta 环上限 64 | `MAX_COMMAND_DEDUP`、`MAX_PROJECTION_DELTAS`、`MAX_DELIVERABLE_EVENTS` 等 113 个常量 | 330 | 保持（结构债 S1） |
| `whcode-tools` | 工具注册表、权限门、输出截断、todo／计划工具 | ADR-048、ADR-015 | 同步调用；超时与输出上限显式 | `MAX_TOOL_OUTPUT_BYTES`、`MAX_TODO_ITEMS`、超时上下限 | 56 | 保持 |
| `whcode-llm` | Provider 抽象、流式响应、重试、计量；`http` 可选 | ADR-031、ADR-040、ADR-055 §2.10 | 阻塞式 HTTP；流缓冲有界环形队列 | `CRITICAL_CAPACITY`、`DISPLAY_CAPACITY`、`MAX_FRAME_BYTES` | 107（`http`） | 保持 |
| `whcode-speckit` | SDD 工作流、门禁判定与重试策略 | `spec.md` M4、ADR-045 | 无线程；纯状态转换 | `DEFAULT_CORRECTION_RETRIES`（上限由调用方约束） | 22 | 保持 |
| `whcode-runtime` | 进程、PTY、JS 运行时、有界并行执行器 | ADR-015、ADR-029、ADR-106 | `run_bounded`（作用域线程＋门限，默认上限 4） | `MAX_REQUEST_BYTES`、`MAX_OUTPUT_BYTES`、`LOOP_ITERATION_LIMIT` | 51 | 保持 |
| `whcode-mcp` | MCP 客户端、握手、工具发现、stdio／HTTP 传输 | ADR-054、ADR-055 | 有界并行握手；逐服务器记录失败 | `MAX_LINE_BYTES`、`MAX_TOOLS_PER_SERVER`、`MAX_SCHEMA_BYTES` | 50 | 保持 |
| `whcode-lsp` | LSP 客户端、诊断缓存、配置校验 | `module-design.md`、ADR-048 | 每服务器一个子进程与读线程；缓存按文档版本替换 | `MAX_SERVERS`、`MAX_ARGS`、`MAX_CONFIG_BYTES` | 19 | 保持 |
| `whcode-tui` | 终端界面、事件循环、行缓冲 | contracts（CUI/TUI 对等）、FR-617 | 单线程事件循环＋有界通道 | `CHAT_BUFFER_MAX`、`CHAT_CHANNEL_CAP`、`CHAT_HISTORY_MAX` | 82 | 保持 |
| `whcode-cui` | 命令行输出与退出码、CUI 视图 | `contracts/cui-cli.md`、ADR-032 | 同步；无后台线程 | 输出宽度与分页由调用参数约束 | 32 | 保持 |
| `whcode-web` | Web 产品路由、静态资源、投影广播、commandId 去重 | ADR-014、ADR-018、ADR-030、`contracts/api.md` | 连接由装配根驱动；订阅者队列与投影基线上限显式 | `MAX_WS_CLIENTS`、`MAX_QUEUED_FRAMES`、`MAX_COMMAND_RESPONSES` | 92 | 保持 |
| `whcode-ssh` | SSH 服务、会话通道、命令队列、审计 | ADR-030、`contracts/` | tokio 每连接任务；通道与队列有界 | `COMMAND_QUEUE_CAPACITY`、`OUTPUT_LIMIT_BYTES`、`AUDIT_CAPACITY` | 47 | 保持 |
| `whcode-gui` | 原生 iced 桌面界面、命令面板、预览、工作台 | ADR-026、ADR-027、FR-711—715 | iced 消息循环；后台 turn 进度经有界通道（8／64） | `MAX_TOOL_CARDS`、`SIDEBAR_SESSION_ROWS`、`PALETTE_MAX_ROWS` | 64 | 保持（结构债 S2） |
| `whcode-bin` | 装配根：配置、日志、serve／SSH／TLS、CUI 分发、store 适配 | ADR-003、ADR-018、ADR-031、ADR-040、`quickstart.md` | 每连接线程＋有界 turn 槽位；SSE／WS 轮询 | `MAX_ACTIVE_TURNS`、`TURN_PROGRESS_CAPACITY`、请求体上限 | 166 | 保持（结构债 S3） |
| `whcode-dev` | 构建前置（DuckDB 载荷）与 `whcode-xtask` 门禁 | ADR-073、ADR-107 | 同步子进程；无后台线程 | 下载分块、清单条目上限 | 48 | 保持 |
| `whcode-tests` | 分层、布局、JSON 信封、三端对等、Web 安全默认等契约 | ADR-037、`contracts/` | 测试进程内并发；无生产代码 | 夹具大小与超时显式 | 101（35 个测试二进制） | 保持 |

## 3. 四级结论与判据核对

| 重写判据（ADR-108 §2.3） | 核对结果 | 依据 |
|---|---|---|
| 共享状态无法安全并行且并行是目标能力 | 未触发：唯一串行点 `whcode-store` 单写者是 ADR-018 的刻意设计，不是待修的共享状态；其余并行面已有 `run_bounded` | 分层门禁、`runtime::parallel` 测试 |
| 关键路径串行且测量证明是瓶颈 | 未触发：无同夹具前后测量；T455 并发收口尚未完成，相关判断标 `[待验证]` | 本表证据栏 |
| 公开契约与 `spec.md`／`contracts/` 不一致 | 未触发：契约测试与三端对等测试全绿 | CI run 46861399086 |
| 资源无界、句柄泄漏或无法写释放测试 | 未触发：各 crate 有上限常量与释放测试；`std::sync::mpsc::channel` 仅用于一次性完成信号（`serve` turn 完成、SDK 测试服务器），不构成无界累积 | 源码检索＋测试 |
| 职责跨越分层边界、靠白名单维持 | 未触发：`test_layering` 无新增白名单 | 分层门禁 |
| 测试无法覆盖主要失败路径 | 未触发：各 crate 均有失败路径用例；覆盖率缺口见第 4 节 | 单 crate 测试 |

因此本轮没有“重写”批次；用户指令“需要重写的一律重写”在本轮证据下不产生重写对象。
若后续 T455 的同夹具测量证明 turn 循环或门禁路径存在无法局部修复的串行瓶颈，按 ADR-108
重新评估 `whcode-app::turn` 与 `whcode-bin::serve`，不以本轮结论封死。

## 4. 结构债与证据缺口

**结构债（登记为重构候选，不是重写；当前不改）**

- **S1 `whcode-app`**：33 050 行、113 个上限常量，命令、投影、turn、字体集中于一个 crate。
  触发重构的条件：单文件超过 12 000 行，或新增能力面需要跨三个以上子模块同步改动。
- **S2 `whcode-gui`**：`lib.rs` 约 9 200 行、单文件状态机；已抽出 `palette.rs`。
  触发条件：单文件超过 12 000 行，或新面板使消息枚举超过 200 个变体。
- **S3 `whcode-bin`**：`serve.rs` 约 20 800 行，HTTP／WS／SSE／TLS 与业务路由同文件。
  触发条件：新增协议面需要改动同一函数的三处以上，或单文件超过 25 000 行。

**证据缺口**

1. `whcode-app`／`whcode-store` 行覆盖 89.42%／89.70%，低于 FR-762 的 90%（CI 非阻断）；
   手动 dispatch run 46886206516 的 `coverage-pilot` job 因此退出码 1（2026-12-02 实测）。
2. FreeBSD／ARM64 的平台复核结论只作平台证据，未进入本表判定（ADR-013／ADR-074）。
3. 性能类判据缺同夹具测量；T455 完成后补测，再复核 `whcode-app::turn`、`whcode-bin::serve`。
4. 本表基线为 `4588f8d`；工作树中并行会话的未提交改动不在复核范围，合入后需增量复核受影响 crate。

## 5. 复审触发

1. `cargo test --locked --workspace` 任一 crate 失败，或单 crate 测试数低于本表记录。
2. `test_layering`／`test_layout` 新增白名单条目。
3. `whcode-xtask coverage` 显示 `whcode-app`／`whcode-store` 低于 85%（回退警戒线）。
4. 任一 crate 新增无上限容器、常驻线程或 `unsafe`（`unsafe_code = "forbid"` 已阻断后者）。
5. T455 并发测量完成，或 ADR-106 的执行器接入面发生变化。
