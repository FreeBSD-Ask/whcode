# ADR-115：side pane 管道式 shell 标签（无 PTY、有界、显式）

- **状态**：已批准（2026-12-03，用户指令“继续 G2”，并在范围问询中选择“管道式 shell 标签”）
- **关联**：ADR-015（设计先行并发与汇编）、ADR-018（SQL 只在 store；前端不触库）、
  ADR-026（原生 GUI）、ADR-070（shell 工具语义与治理）、ADR-102（ZCode 形制侧栏）；
  FR-814／T443／Check 515；`docs/guides/performance-and-concurrency.md` §2.3
- **上游依据**：POSIX.1-2024（IEEE 1003.1-2024，Open Group Issue 8；管道为无消息边界的
  字节流，读写端生命周期由进程持有——已登记于 `standards-baseline.md`）；
  Microsoft Learn `cmd` 命令文档（`/Q` 关闭回显、`/K` 保持命令解释器；`2>&1` 重定向）；
  Rust 标准库 `std::process::Command`、`Child::try_wait`、`Child::kill` 官方文档
  （子进程标准流、管道与回收语义）

## 1. 问题

ZCode 4.0 的 side pane 有终端标签，WHCode 目前只有 SSH 远程终端面（矩阵“终端标签”行
记为缺）。若直接做完整 PTY 终端，需要新增 PTY 与终端模拟依赖、每终端读线程与 ANSI
屏幕模型，回归面与供应链面都显著扩大；若不做，G2 的 side pane 标签面始终缺一项。

真实需求是“在应用内对工作区跑命令并看到输出”，不是“完整交互式终端”。本 ADR 以
**管道式 shell 标签**作为当前和解：单一标签、显式打开、行输入、有界输出；不冒充
支持交互式 TUI 程序（vim／top 等需要 PTY 的程序明确不在范围内）。

## 2. 决策

1. **无 PTY，用标准进程管道**：装配根实现 `std::process::Command` 会话，shell 由
   `whcode-platform` 给出（Windows `cmd.exe /Q /K`，类 Unix `$SHELL` 或 `/bin/sh`）；
   stdout 与 stderr 各一个读线程，写入同一有界通道（单会话上限 ⇒ 最多 2 个读线程）。
2. **单会话、有界**：同一时刻最多 **1** 个终端会话；输出环形缓冲 **500 行／64 KiB**
   （超限丢最旧并置 `truncated`）；每次排空最多交付 **200 行**；输入行 ≤ **4 KiB**；
   关闭标签即 `kill`＋回收子进程，不持久化输出、不写事件与审计。
3. **显式且隔离**：终端只由用户点击“终端”标签打开；不暴露给模型、工具调用、Web 路由
   或投影；不读写会话库。工作目录固定为工作区根；环境变量按进程继承（在已知限制中
   写明）。终端文本不进入日志、事件与错误消息。
4. **前端不触进程**：`whcode-gui` 只声明 `TerminalHost`／`TerminalSession` 接口并经
   `RunOptions` 注入；实现放 `whcode-bin`，平台分支放 `whcode-platform`。GUI 侧用
   iced 时间订阅（仅终端标签打开时启用，250 ms）排空缓冲，不新建轮询线程。
5. **失败显式**：shell 不可用、启动失败、读线程结束与进程退出分别给出可区分状态；
   不以空输出冒充成功，不以“终端不可用”静默降级为空面板。

## 3. 并发设计档案（ADR-015 §2.3）

| 字段 | 内容 |
|---|---|
| 问题与边界 | 两个子进程读线程（stdout／stderr）与 GUI 主线程共享“输出通道 + 环形缓冲”；除此之外无共享可变状态。会话对象本身只在 GUI 线程使用，不跨线程借用。 |
| 不变量 | 缓冲行数 ≤ 500 且字节 ≤ 64 KiB；`truncated` 一旦置位在本会话内保持；读线程只在子进程存活或管道未 EOF 时写；关闭后不再追加。 |
| 线性化点 | 读线程的“发送”与 GUI 的“排空”以有界同步通道的入队／出队为线性化点；`Child::try_wait` 的状态只作展示，不作正确性依据。 |
| 内存序 | 只用 `std::sync::Mutex`（acquire／release 由标准库保证）；无自旋、无原子标志、无 `SeqCst` 滥用。 |
| 进展保证 | 阻塞式（blocking）：读线程阻塞在管道读；锁临界区只做有界拷贝，不调用 I/O、不加第二把锁；GUI 线程不阻塞。 |
| 数据所有权 | 子进程由会话对象拥有并在 `close`／`Drop` 中 `kill`＋`wait`；两个读线程各拥有一个管道读端，EOF 后退出；通道由 `TerminalSender`（`SyncSender`，容量 16）共享，读线程退出即释放。 |
| 失败模式 | shell 缺失、管道创建失败、读线程 panic、子进程僵死、输出洪泛。对策：错误显式进入状态；洪泛由同步通道背压与 GUI 环形上限截断；单读线程 panic 只损失该流，主线程状态行显式提示退出。 |
| 验证计划 | GUI：伪 `TerminalHost` 覆盖打开／输入／排空／关闭与上限；bin：真实 shell 跑 `echo`、超限输出、关闭后进程回收；平台：Windows 本地＋FreeBSD CI 编译与测试；不引入 Loom（无自定义同步原语）。 |
| 回退方案 | 删除终端标签与 `TerminalHost` 注入即可回到现状；缓冲与接口均为新增，不改变既有命令、投影与库结构。 |
| 文献依据 | POSIX.1-2024 管道语义；Rust `std::process` 文档；Microsoft `cmd` 重定向文档；ADR-015 与 `performance-and-concurrency.md` §2.3。 |
| 复审触发 | 引入 PTY、增加并发会话数、改变上限、把终端文本接入模型／事件／Web，或平台 shell 策略变化时重审。 |

## 4. 正负和解

- **正面**：不新增第三方依赖与 `unsafe`；单会话单线程、缓冲有界；用户可在应用内跑
  构建／测试命令并看到输出；失败与截断显式。
- **负面**：无 PTY，交互式 TUI 程序、作业控制、窗口尺寸与 ANSI 颜色均不支持；输出为
  解码后的纯文本行；shell 继承环境变量，用户需自行注意敏感变量。
- **承担者**：whcode-gui（渲染与输入）、whcode-bin（进程与线程）、whcode-platform
  （shell 选择）；用户承担“终端里执行什么”的判断责任。
- **和解理由**：以最小依赖与可判定边界换取真实可用的命令面；不把“看起来像终端”当作
  完整终端能力。

## 5. 已知限制与失效条件

- 不提供 PTY、ANSI 屏幕、光标定位、颜色、窗口缩放与作业控制；需要这些能力的程序
  明确不可用。
- 环境变量完整继承；本 ADR 不提供环境清洗，终端文本不落库、不写日志。
- 单会话上限为 1；多标签、会话保活与跨窗口恢复不在本批。
- 输出按 UTF-8 有损解码（`from_utf8_lossy`）；非 UTF-8 字节显示为替换符，不保证与原
  字节等价。
- 若平台无法给出 shell，终端标签显示显式不可用状态并保持空态，不伪造输出。

## 6. 复审触发

1. `cargo test -p whcode-bin pipe_terminal` 与 `cargo test -p whcode-gui terminal` 随批
   执行；任一失败即复审。
2. 任何上限（500 行／64 KiB／200 行／4 KiB）或单会话约束被修改 ⇒ 修订第 2 节并补
   负极性测试。
3. 引入 PTY、把终端接入模型／工具／Web／事件，或新增第二个终端会话 ⇒ 必须先修订本
   ADR 并重做并发档案。
4. 平台 shell 选择变化（例如 Windows 默认改为 PowerShell）⇒ 复核 `whcode-platform`
   的映射与测试。

## 7. 实施摘要

- `whcode-gui`：`TerminalHost`／`TerminalSession` 接口、side pane `Terminal` 标签、
  行输入与有界输出渲染、250 ms 排空订阅（仅标签打开时）；伪宿主用例覆盖生命周期。
- `whcode-bin`：`PipeTerminalHost`（标准进程管道＋单读线程＋环形缓冲）。
- `whcode-platform`：`shell_command()` 平台映射（程序、参数、行结束符）。
- 不改 `FrontendCommand`、投影与 Web 路由冻结面；终端不进入会话库。

## 8. 修订记录

- **2026-12-30（z.M.062 补齐，用户批准）**：终端端口类型迁至 `whcode_app::terminal`
  （`TerminalEvent`／`TerminalSender`／`TerminalChannel`／`TerminalSession`／`TerminalHost`，
  GUI 与 TUI 共用；GUI 的 iced 订阅流保留在 `whcode-gui`）；新增 TUI 终端面板（`T` 键
  打开／关闭、`i` 行输入、Enter 写入一行、Esc 退出输入态；缓冲 500 行／64 KiB、单次
  排空 200 行；单会话，关闭即回收）。GUI side pane Terminal 与 TUI 终端面板同源（同一
  `PipeTerminalHost`），上限与边界不变。
