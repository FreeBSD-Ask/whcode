# ADR-130：剩余 Python 验收迁 Rust：PTY 控制台测量与 GUI 探针

状态：已批准（2026-12-15 用户指令“PTY＋安全 crate 路线”，2026-12-16 实施）
适用版本：0.1.0（M0 基线，未发布）

## 1. 背景与动机

任务书 v4／TB-12 与“全仓 Rust-only”目标要求 CI 与本机同源、删除被执行的 Python。
`web-ui-check.py` 已于 2026-12-15 迁为 `whcode-xtask web-a11y-check`／
`web-mobile-check`（决策 10）。剩余两项：

- `measure-nfr-budgets.py` 的 NFR-205：用 pywin32 `AttachConsole`＋`WriteConsoleInputW`
  驱动真实控制台 TUI 并注入 `q` 退出，采样空闲 10 s CPU（预算 ≤ 0.5% 单核）；
- NFR-206：采样流式测试可执行文件 CPU（预算 ≤ 8% 单核），其 Python 版用
  `GetProcessTimes`／`GetProcessMemoryInfo` 与 `subprocess`，无控制台语义；
- `gui-probe.py`：窗口枚举、DPI 感知、移动窗口与截图（Pillow）、像素统计、空闲资源
  采样（FR-712—714／Check 252）。

零 unsafe 铁律（NFR-215）禁止在自有 Rust 代码中做 Win32 FFI；ADR-015 的汇编例外不覆盖
Win32。pywin32 的 `AttachConsole` 无经审计的纯 Rust 等价物。

## 2. 决策

1. **NFR-205 改走 PTY（portable-pty 0.9.0，ConPTY）**：spawn `whcode --tui
   --workspace <tmp>`，2 s 后取首帧 CPU，空闲 10 s 用 sysinfo 累计 CPU 前后差 ÷ 墙钟
   得单核百分比，再注入 `q`；未退出则终止进程。判据只取空闲窗口的 CPU 预算；`q`
   响应记入 `quit_via_q` 作信息项，不以终止冒充退出。
2. **NFR-206 改走 sysinfo 采样**：由 `cargo test` 派生测试进程，沿父进程树定位
   `nfr_budget-*` 子进程采样 CPU／RSS；不直接执行从 cargo 输出解析出的路径。
3. **`gui-probe.py` 改走 xcap＋enigo（安全 API）＋GUI 新增窗口尺寸测试钩子**：截图与
   像素统计用 xcap，按键注入用 enigo，窗口尺寸固定为 GUI 可接受的测试值，避免 Win32
   窗口控制。
4. 三项均只在 `whcode-dev` 的可选特性下引入（`bench-measure`／`gui-probe`），不进入
   产品运行期；`toolchain-no-python` 的 workflow 登记随迁移同步收缩。

## 3. 正负和解

- 正面：全仓工具链 Rust-only，CI 不再 `pip install`；NFR-205 的 CPU 判据可复现。
- 负面：ConPTY 与真实控制台（`CREATE_NEW_CONSOLE`）存在差异——crossterm 在 ConPTY 下
  的按键投递不稳定（本机实测 `quit_via_q=false`），故退出方式从“q 响应”退化为
  “终止进程”，且 `q` 不再作为判据；xcap 截图不覆盖最小化停绘的窗口级语义。
- 承担者：测量工具（`whcode-xtask`），不影响产品功能。
- 和解理由：CPU 预算是 NFR-205 的判据，退出方式只是完整性检查；退化为终止进程不削弱
  判据，且以 `quit_via_q` 显式登记，不伪造。

## 4. 已知限制与复审触发

- ConPTY 按键投递不稳定：`quit_via_q=false` 时退出方式为终止。绑定命令：
  `whcode-xtask measure-nfr-budgets --only nfr205 --skip-build --exe target/release/whcode.exe`
  连续 3 次 `quit_via_q=true` 即触发复审（可删除兜底）。
- GUI 探针的线程／句柄计数依赖 Win32 FFI，零 unsafe 下未实现；窗口尺寸测试钩子已落地。
- 复审触发：portable-pty 停止维护、ConPTY 语义变化，或出现经安全审计的纯 Rust 控制台驱动。

## 5. 三重时间

- 过去来源：NFR-205 的 pywin32 实现（`.github/scripts/benchmarks/measure-nfr-budgets.py`，
  2026-11-03 实测口径）。
- 现在证据：本机 PTY 实跑 NFR-205 `cpu_pct=0.0`、`measured=true`、`passed=true`。
- 将来失效条件：portable-pty 停止维护或 ConPTY 语义变化；出现经安全审计的纯 Rust 控制台
  驱动。

## 6. 修订记录

- 2026-12-16（首版）：NFR-205 迁 Rust PTY；NFR-206 与 `gui-probe.py` 登记缺口待续。
- 2026-12-16（补立）：本文件曾在提交 65641640 中撤回，理由是并行会话未提交的 ADR-128／129
  会造成编号空档；两者入库后按撤回说明补立。期间实施已推进：NFR-206 改为测试进程自采样
  （180a4eec），`measure-nfr-budgets.py` 已删除（fb33c591），`gui-probe.py` 迁为
  `whcode-xtask gui-probe`（`crates/whcode-dev/src/bin/xtask/gui_probe.rs`）。
