# measure-resources 迁移等价证据（B4／G5-02／ADR-121）

- **日期**：2026-12-05
- **脚本**：`.github/scripts/benchmarks/measure-resources.py`（已删除）→
  `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask --
  measure-resources --test session_switch`
- **同一夹具**：`whcode-tests` 的 `session_switch` 集成测试（未改动）。

## 实测对照

| 项 | Python 版 | Rust 版 |
|---|---|---|
| 判定 | PASS | PASS |
| 峰值 RSS | 94.9 MB | 99.4 MB |
| 累计 CPU | 47.27 s | 47.83 s |
| 样本数 | 985 | 936 |
| wall | 49.9 s | 51.0 s |
| 报告键集 | 见下 | 与 Python 完全相同 |

两版报告键集一致：`task／date／platform／budget{peak_rss_mb_per_process,source}／
measurement{method,note}／results[]{target,measured,passed,wall_s,samples,peak_rss_mb,
cpu_s,within_budget,reason,stdout_tail}／violations`；`budget` 与 `platform` 字段逐值相同，
`violations` 均为空，退出码均为 0。

数值差异来源：Python 用 Win32 `GetProcessMemoryInfo` 的 WorkingSetSize，Rust 用
`sysinfo::Process::memory()` 的 resident set；采样时点与轮询抖动带来 ±5 MB 量级差异。
预算判定（≤512 MB）不受影响，ADR-121 §4 已登记该口径差异；**不声明逐字节一致**。

## 失败路径（单测覆盖）

`cargo test --features bench-measure -p whcode-dev --bin whcode-xtask`（111/111）：

- `verdict_requires_measured_budget_and_exit_success`：零样本、测试失败、超预算均判不达标；
- `target_validation_accepts_safe_names_and_rejects_metacharacters`：拒绝路径分隔符与前导 `-`；
- `parse_targets_defaults_and_repeats`：缺省 `session_switch`、重复 `--test`、缺值与未知参数；
- `report_rendering_contains_schema_and_violations`：报告 schema、键序与 violations 渲染；
- `civil_date_conversion_matches_epoch_and_known_date`：日期换算。

## 依赖边界

`cargo tree -p whcode-dev` 在默认特性下不出现 `sysinfo`；仅
`--features bench-measure` 拉起 `sysinfo 0.40.5`（＋ `ntapi`、`objc2-io-kit` 传递项）。
`Cargo.lock` 仅新增上述 3 个包，无既有依赖升级。

## 未取得

- CI 实跑结论待推送后回填（ADR-037）；本机数值不冒充平台结论。
- FreeBSD／ARM64 的进程采样未取得（ADR-013 平台口径）。