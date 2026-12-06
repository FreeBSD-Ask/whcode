# ADR-121：开发工具测量依赖 sysinfo 与 measure-resources 迁移

- **状态**：已批准（2026-12-05，用户批准“引入受控依赖继续迁”且范围限 `sysinfo`）
- **关联**：ADR-107（工具链 Rust-only）、ADR-025（性能预算冻结）、ADR-033（长跑稳定性）、
  ADR-013（平台边界：仅 Windows 验收）、ADR-116（`whcode-dev` 依赖面约束）、
  G5-02／T457（FR-828）；`docs/guides/rust-toolchain-policy.md` §2／§5、
  `docs/guides/resource-budget.md` M1
- **上游依据**：sysinfo 0.40.5（MIT）；`Process::memory()` 返回 RSS 字节数，
  `Process::accumulated_cpu_time()` 返回累计 CPU 毫秒；`System::refresh_processes_specifics`
  按 PID 增量刷新。文档：<https://docs.rs/sysinfo/0.40.5/sysinfo/struct.Process.html>
  （2026-12-05 联网核对）。

## 1. 问题

`.github/scripts/benchmarks/measure-resources.py` 运行指定测试目标并采样测试进程的
WorkingSet 峰值与累计 CPU，产出 `artifacts/resource-report.json`，是资源铁律 M1/C4 在 CI 的
唯一进程级证据。它用 `ctypes` 直接调 Win32 `GetProcessMemoryInfo`／`GetProcessTimes`
（50 ms 轮询），因此：

1. 无法用纯 std 等价实现——进程 RSS 与累计 CPU 都要 OS API；
2. 本仓库自有 Rust 代码禁止 `unsafe`（含 `whcode-dev`），不能直接声明 Win32 FFI；
3. 旧实现“每次采样启动 PowerShell”单样本耗时 > 20 s，实测只能采到 1 次，不可接受。

测量口径必须保留：零样本判“未取得信号”（`measured: false`）并计违规，不得以 0 MB 冒充通过。

## 2. 决策

1. **引入 `sysinfo = 0.40.5`（精确版本锁定，MIT）作为 `whcode-dev` 的可选依赖**，仅由
   新特性 `bench-measure` 启用：
   `sysinfo = { version = "=0.40.5", default-features = false, features = ["system"], optional = true }`
   特性 `bench-measure = ["dep:sysinfo"]`。默认特性不含它，普通门禁 `cargo run -p whcode-dev`
   的编译面与依赖图不变；只有测量步骤显式 `--features bench-measure`。
2. **迁为 `whcode-xtask measure-resources`**（模块
   `crates/whcode-dev/src/bin/xtask/measure_resources.rs`）：
   - CLI：`--test <名称>` 可重复，缺省 `session_switch`；目标名白名单
     `[A-Za-z0-9_-]{1,64}`，非法落 2；
   - 构建：`cargo test --locked --no-run --test <target>`，在 `target/debug/deps` 与
     回退布局 `target/debug/build/*/*/out` 中取最新可执行文件；构建失败返回
     `measured: false` 的失败条目（不伪造）；
   - 运行：直接执行测试二进制（不经 cargo），`PATH` 前置 `target/debug` 与
     `target/debug/deps`（DuckDB DLL 可见性，同 Python 口径）；
   - 采样：`System::refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true,
     ProcessRefreshKind::nothing().with_memory().with_cpu())` 每 50 ms 一次，先在进程存活时
     立即采一次；`memory()` 取字节折 MB，`accumulated_cpu_time()` 取毫秒折秒；
   - 判定：`measured && peak_rss_mb <= 512 && 退出码 0`；报告字段与 Python 同 schema
     （`task/date/platform/budget/measurement/results/violations`），JSON 两空格缩进、
     末尾换行、LF、UTF-8 无 BOM；
   - 退出码：全部达标 0，任一违规 1，参数错误 2。
3. **CI 切换**：`platform-verification.yml` 的测量步骤改走
   `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask --
   measure-resources --test session_switch`；脚本移出 `PYTHON_ALLOWLIST` 后删除。
4. **不触碰**：M1 的 512 MB 预算与 `resource-budget.md` 判定口径不改；其他测量脚本
   （memory-pressure、nfr-budgets、pr-bench-gate、run-baseline）本 ADR 只确立依赖边界，
   各自迁移时按其夹具另行验证。

## 3. 形式审查（正负和解、三重时间）

- **正面**：判定与采样都在 Rust 内，安全代码调用第三方安全 API，不破坏 `unsafe_code = "forbid"`；
  50 ms 轮询与零样本判定保留，CI 与本地同源；依赖可选、精确锁版本，普通门禁不受影响。
- **负面**：新增一个第三方 crate（其内部含 `unsafe` 与 `windows` 传递依赖），`cargo vet`／
  deny／SBOM 面扩大；sysinfo 的 RSS 口径是 Resident Set（与 Win32 WorkingSet 近似但非逐位同源），
  同夹具数值会与 Python 版有小幅差异——差值必须由同一轮对照记录，不承诺逐字节一致。
- **承担者**：G5-02 批次；平台证据由 `platform-verification` 的 Windows 测量步骤承担；
  FreeBSD／ARM64 不承诺该测量（ADR-013）。
- **过去来源**：Python 版用 ctypes 直调 Win32 的实测记录（2026-11-21，50 ms 轮询可行）；
  ADR-116 已确立“可选特性隔离重依赖”的先例。
- **现在证据**：同一 `session_switch` 夹具上两版报告的字段与判定一致（wall／采样数／RSS 允许
  小幅差异，逐项记录）；`cargo test -p whcode-dev --bin whcode-xtask` 覆盖目标名校验、
  报告序列化与违规判定；`cargo tree -p whcode-dev` 默认特性不出现 sysinfo。
- **将来失效条件**：见 §4。

## 4. 已知限制与失效条件

- **平台限制**：sysinfo 的 RSS／CPU 采集在 Windows 上实测；FreeBSD／ARM64 的测量结论不由本
  ADR 承诺（ADR-013 平台口径）。**失效条件**：目标平台 sysinfo 返回 0 或缺失进程 ⇒ 采样数按 0
  计并判违规，不静默通过。
- **口径差异**：`Process::memory()` 与 Win32 `WorkingSetSize` 的统计边界略有不同，两版同夹具
  数值不承诺逐字节一致；预算判定（≤512 MB）不受影响，差值须随对照证据登记。
- **依赖面**：sysinfo 0.40.5 的 MSRV 为 1.95（仓库锁定 1.100.0，满足）；升级须同步版本锁定、
  `cargo vet`／审计记录与本 ADR 修订。**失效条件**：sysinfo 破坏性改 API 或引入
  `build.rs` 编译期 C 依赖 ⇒ 复审并考虑回退到 PowerShell 轮询（记录在案的低精度备选）。
- **特性门禁**：测量步骤若忘记 `--features bench-measure`，`measure-resources` 返回“特性未启用”
  并落 2（编译期 `cfg` 分支），不会静默输出空报告。

## 5. 替代方案（不选理由）

- **PowerShell 每样本轮询**：零新依赖，但实测单样本 > 20 s（Python 旧实现记录），50 ms 轮询
  不可行，只能采到极少样本，违背“零样本不得判达标”的信号链纪律。**不选**。
- **Win32 FFI ＋ 局部 `unsafe`**：违背 `unsafe_code = "forbid"` 与 ADR-015 的汇编例外边界。
  **不选**。
- **WMI／CIM 单次查询**：只能取瞬时值，无累计 CPU；且每次查询启动进程，代价同 PowerShell。
  **不选**。

## 6. 复审触发（绑定命令＋判定规则）

1. `cargo tree -p whcode-dev --depth 1` 在默认特性下出现 `sysinfo` ⇒ 特性隔离失效，阻断合入。
2. `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask --
   measure-resources --test session_switch` 非 0，或报告 `violations` 非空 ⇒ 测量或判定弱化，
   阻断合入；报告 `measured: false` 但退出 0 同样判失败。
3. `cargo test -p whcode-dev --bin whcode-xtask` 出现 `measure_resource*` 失败 ⇒ 纯逻辑判定
   回归，阻断合入。
4. sysinfo 上游发布破坏性变更或 MSRV 超过仓库锁定值 ⇒ 触发本 ADR 复审。

## 修订记录

- **2026-12-05（首版）**：确立 `sysinfo` 可选依赖边界（仅 `bench-measure` 特性）与
  `measure-resources` 的 CLI／采样／判定／报告口径，记录与 Win32 口径的数值差异、平台限制、
  失效条件与替代方案；批准依据为用户 2026-12-05 对“引入受控依赖继续迁、范围限 sysinfo”的选择。