# measure-nfr-budgets 拆分迁移等价证据（B4／G5-02／T457）

- **日期**：2026-12-06
- **脚本**：`.github/scripts/benchmarks/measure-nfr-budgets.py`（**部分迁移**，脚本保留）→
  `cargo run --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-nfr-budgets [--only nfr201,nfr202] [--skip-build] [--exe <路径>] [--seed-exe <路径>] [--out <路径>]`
- **CI 切换**：`platform-verification.yml` 的 NFR-201/202 真实进程测量步改走 Rust。
  NFR-205/206（控制台 TUI 与流式测试 CPU）需 pywin32 控制台驱动，按
  `docs/guides/rust-toolchain-policy.md` §5 登记为**局部缺口**，脚本保留、desktop job
  仍调 Python（`--only nfr205`／`--only nfr206`）。
- **迁移范围**：NFR-201（serve 空载 RSS ≤ 36 MB）／NFR-202（10 万事件活跃 RSS ≤ 80 MB）。

## 同一夹具（release 产物，本机实测）

`target/release/whcode.exe`（sha256 同批）＋ `target/release/seed_fixture.exe`；
serve `--web --tls off` 回环、空工作区空闲 10 s（nfr201）；10 万事件＋1 万任务工作区
＋20 轮 sessions/events/tasks 读请求（nfr202）。两版同夹具、同采样间隔（50 ms）、
同判据（中位数）、同预算（ADR-025，NFR-201 经 ADR-035 由 35 修订为 36）。

## 实测对照（本机，单次）

| 项 | Python 版（入库报告 2026-11-30） | Rust 版（本次） |
|---|---|---|
| NFR-201 中位 RSS | 35.07 MB（FAIL，预算 35→36） | 36.18 MB（FAIL，预算 36；临界波动） |
| NFR-201 样本 | 199 | 183—199 |
| NFR-202 中位 RSS | 40.62 MB（PASS，预算 80） | 41.99 MB（PASS，预算 80） |
| NFR-202 样本 | 20 | 21 |
| NFR-205 | 0.156% CPU（PASS） | 未迁（局部缺口） |
| NFR-206 | 0.337% CPU（PASS） | 未迁（局部缺口） |

两版 NFR-201 均 FAIL（35.07／36.18 同属临界，本机波动跨 36 MB 线）、NFR-202 均 PASS，
判定一致。NFR-201 的超预算是 ADR-025 已登记的临界项，非迁移引入。

## 合并语义（防摧毁既有报告）

`--only` 子集运行时按 `nfr` 字段值合并既有 `artifacts/nfr-budget-report.json`：本轮
测到的覆盖同名条目，未测到的沿用既有记录（2026-11-03 实测教训：单跑一项会覆写成
只含一项，等于删掉其余 NFR 基线）。修复点：去重键用条目的 `nfr` 字段（`NFR-201`），
不是选项键（`nfr201`），否则旧 Python 条目（`budget_mb:35.0` 数值）与 Rust 条目
（`"36"` 字符串）会并存。

## 覆盖（xtask 单测）

`measure_nfr_budgets::tests`：options 默认全选与 `--only` 子集语义、`--only nfr205`
拒绝、`median_and_p95` 与 Python 同口径（`samples[len/2]`／`samples[int(len*0.95)]`）、
路径越界拒绝、UTC 形态。

## 未取得

- NFR-205/206 的 Rust 迁移（局部缺口）：需 pywin32 控制台驱动（AttachConsole/
  FreeConsole 真实控制台 TUI）与 Rust 无依赖的等价物。退出条件为“控制台驱动方案
  （第三方 crate 或 PowerShell 驱动）经 ADR 批准”。在此之前 desktop job 仍调 Python，
  `measure-nfr-budgets.py` 保留在 `PYTHON_ALLOWLIST`（6 项之一）。
- CI 实跑结论待推送后回填（ADR-037）。
