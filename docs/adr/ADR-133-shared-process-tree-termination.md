# ADR-133：子进程树终止与有界回收的单一实现（worker 与 LSP 共用）

- **状态**：已实施（2026-12-21，承接 2026-12-20 全量安全审计的移交项）
- **关联**：ADR-003（依赖方向）、ADR-008（受控子进程）、ADR-015（并发设计先行）、
  ADR-070（shell 治理）、ADR-078（LSP）、FR-409（进程组与清理）、NFR-101（平台隔离）、
  NFR-215（零 unsafe）、NFR-223（并发优先）
- **上游依据**：Rust `std::process` 官方文档（`Child::kill` 只作用于直接子进程）；
  Microsoft `taskkill /T` 与 Unix 进程组语义文档

## 任务认知卡

| 项 | 内容 |
|---|---|
| 方向 | 所有持子进程的模块共用“按进程树终止＋有界回收”，不再各写弱版本。 |
| 目标 | LSP 客户端超时/析构时回收整棵进程树，并如实报告失败。 |
| 用户意图 | 移交清单第 2 项：LSP 只杀直接子进程；新增依赖需 ADR。 |
| 判据 | `kill_child` 走共享实现；失败有可见诊断；既有 worker 测试与 LSP 测试全绿。 |
| 非目标 | 不改变 LSP 协议与启动配置；不新增 crate 依赖边。 |

## 1. 问题

`whcode-runtime::worker` 与 `whcode-lsp::client` 都持有子进程，但终止逻辑不同：

- worker 已按进程树终止（`whcode_platform::process::terminate_tree`）并保持有界回收；
- LSP 的 `kill_child` 只 `child.kill()`＋`wait()`：语言服务器常经包装脚本启动编译器
  等子进程，只杀直接子进程会留下孤儿；`wait()` 在终止失败时也可能无限阻塞。

两处各写一份，任一侧改进都不会自动惠及另一侧。

## 2. 决策

在 `whcode-runtime::process` 提供单一实现：

- `terminate_tree_and_reap(child) -> Result<(), String>`：先按进程树终止，失败退回
  单进程 kill，随后有界回收（宽限期 2 秒），失败原因如实返回；
- `reap_bounded(child)`：有界 `try_wait` 轮询，避免终止失败后 `wait()` 永久阻塞。

`whcode-runtime::worker` 与 `whcode-lsp::client` 都调用它。依赖方向不变：
`whcode-lsp` 已依赖 `whcode-runtime`（“子进程环境收敛与凭据剥离的唯一实现”，ADR-078
决策 1），本次只是把同一原则扩展到进程终止；**不新增任何 crate 依赖**。

LSP 侧失败不静默：错误写 stderr 诊断，不改变关闭语义（Drop 不得 panic）。

## 3. 威胁模型

- **资产**：进程表与系统资源（孤儿进程可持续占用句柄、CPU、端口）。
- **触发**：语言服务器异常退出、模型调用超时、会话关闭。
- **缓解**：进程树终止＋有界回收；失败可见。
- **不防御**：已脱离进程组/作业对象的进程（Windows 上 `taskkill /T` 依赖父子链，
  被重新父化的孙进程不在树内）——平台限制，记录于此。

## 4. 正负和解

- **正面**：一处修正、两处受益；LSP 不再遗留孤儿；共享代码有 worker 的既有测试覆盖。
- **负面**：LSP 关闭路径多一次进程树查询（毫秒级，仅在关闭时）；`whcode-runtime` 公共
  面新增两个函数，需保持语义稳定。
- **承担者**：维护者承担公共 API 的兼容责任。

## 5. 三重时间

- **过去来源**：worker 的 FR-409 实现、ADR-008 的受控子进程原则、ADR-078 的 LSP 边界。
- **现在证据**：`worker` 既有测试（超时、取消、进程组无残留）＋`whcode-lsp` 单元测试；
  clippy `-D warnings`。
- **将来失效条件**：平台进程终止原语变化（`terminate_tree` 被替换或移除）；
  LSP 改为不持有子进程。

## 6. 已知限制与失效条件

- Windows 的进程树终止依赖作业对象/父子关系；被重新父化的孙进程可能逃逸，失败会以
  `terminate_error`（worker）或 stderr 诊断（LSP）呈现，不伪装成功。
- 有界回收在极端内核状态下可能放弃等待（进程已失去句柄控制），由调用方上报。
- 失效条件：`whcode_platform::process::terminate_tree` 的语义或签名变化；新增第三个
  子进程持有者却绕过本实现（应由复查发现）。
