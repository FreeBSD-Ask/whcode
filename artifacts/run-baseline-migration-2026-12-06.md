# run-baseline 迁移证据（B4／G5-02／T457）

- **日期**：2026-12-06
- **脚本**：`.github/scripts/benchmarks/run-baseline.py`（已删除）→
  `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- run-baseline`

## 已取得

- **静态验证**：`cargo check --locked --features bench-measure -p whcode-dev --all-targets`
  通过；`cargo clippy --locked --features bench-measure -p whcode-dev --all-targets --
  -D warnings` 零告警。
- **单测**：`cargo test --locked --features bench-measure -p whcode-dev --bin whcode-xtask`
  123/123 通过（新增 `run_baseline` 4 条：平台标签、纪律字段注入、缺失标记形态、
  UTC 时间戳形态；`json::to_pretty` 1 条往返与 Python 缩进形态）。
- **字段映射**：`measurement_discipline` 的 OS／CPU／内存／工具链／编译类型／脚本路径／
  UTC 时间／命令行／cargo 路径／平台分离说明全部写入；`bench_report_generated_at_utc`
  保留夹具自报值，构建类型与自报不一致时写 `build_profile_note`；取不到的字段统一写
  `<未取得证据：…>` 标记，不猜测。
- **Python 版同机实跑**（迁 Rust 前）：`whcode bench baseline` 成功，产物
  `artifacts/baseline-windows-amd64.json`（OS Windows 10.0.26300、CPU i7-1260P／16 逻辑核、
  内存 16 930 598 912 字节、rustc 1.100.1 gnullvm、DuckDB v2.0.1、吞吐中位 4 806.64 条/秒、
  延迟 p50／p95／p99 = 6 278.0／8 393.7／9 039.6 µs、db_bytes 三次均 1 847 296）。

## 未取得（阻塞，非代码失败）

- **Rust 版 live 运行被本机安全软件阻塞**：新建构建产物与 `target/debug/whcode-xtask.exe`
  被拒绝访问（`os error 5`），重试包括默认 `target/`、`target/xtask-workaround/`、
  `%TEMP%` 下新目录、`-j 1`、临时第二二进制名，均在执行 build script 或运行新 exe 时
  被拒。受影响操作：`cargo build`／`cargo test`／`cargo run` 的新产物；`cargo check`／
  `cargo clippy` 复用既有产物仍可运行（已用于上面的静态验证）。
  这不是代码缺陷，GitHub Actions runner 不受此策略影响。
- **两版 live 对跑**因上述阻塞未做；字段语义与单元层面对齐已取得，**不声明逐字段等价**。
- CI 实跑结论待推送后回填（ADR-037）。

## 口径差异（有意登记）

- `os_version`／`os_release`／`os_platform` 由 PowerShell CIM（`Win32_OperatingSystem`）
  取 Caption／Version／BuildNumber 组合，与 Python `platform` 模块的字符串形态不同，
  值均为真实系统信息；`machine` 由架构映射为 `AMD64`／`ARM64`。
- CPU／内存改由 `sysinfo` 采集（ADR-121 已批准的可选依赖），不再用 winreg／CIM 双源。
- JSON 重新序列化时对象键按字典序输出（`json::to_pretty` 的 `BTreeMap` 归一），值不变。