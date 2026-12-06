# pr-bench-gate 迁移等价证据（B4／G5-02／T457）

- **日期**：2026-12-06
- **脚本**：`.github/scripts/benchmarks/pr-bench-gate.py`（已删除）→
  `cargo run -p whcode-dev --bin whcode-xtask -- pr-bench-gate [--rounds N] [--baseline <路径>] [--write-baseline <路径>] [--json <路径>] [--tolerance N] [--slack-ms N] [--self-test]`
- **CI 切换**：`platform-verification.yml` 的 PR 门禁步（`pull_request` 触发）与
  perf-budget 基线产出步改走 Rust；脚本删除、`PYTHON_ALLOWLIST` 7→6。

## runner_class 逐字复刻（关键差异点）

Python `platform.platform()` 的 Windows 串由三来源拼装（CPython 3.15.2 实测溯源）：
WMI 优先（`_wmi_query('OS','Version','ProductType','BuildType',
'ServicePackMajorVersion','ServicePackMinorVersion')`），失败回退 `sys.getwindowsversion()`
＋ `ver`，再回退注册表 `CurrentType`。Rust 侧按同口径取 CIM 同名属性：

| 字段 | 来源（Rust） | 说明 |
|---|---|---|
| `version` | CIM `Version` | `major.minor.build`（如 `10.0.26300`） |
| 发行名 | CIM `ProductType` 选客户端／服务器表 | 与 CPython `_WIN32_CLIENT_RELEASES`／`_WIN32_SERVER_RELEASES` 同表，取不超过当前版本的最大键 |
| SP 段 | CIM `ServicePackMajorVersion` | `spminor==0` 时 CPython 输出 `SP{spmajor}`（即 `SP0` 也保留） |

**注意**：CIM 的 `CSDVersion` 在 Win11 上为 `null`，与 WMI 的
`ServicePackMajorVersion=0` 不同源——若误用 `CSDVersion` 会丢 SP 段。Rust 侧查
`ServicePackMajorVersion`，与 Python WMI 路径同源。

## 实测对照（本机 Python 3.15.2）

| 项 | Python `platform.platform()` | Rust `pr-bench-gate` |
|---|---|---|
| 本机 runner_class | `Windows-11-10.0.26300-SP0` | `Windows-11-10.0.26300-SP0` |
| 与基线比较 | SKIP（基线 `Windows-2025Server-10.0.26100-SP0`） | SKIP（同一基线串） |

两版输出**逐字一致**。基线串 `Windows-2025Server-10.0.26100-SP0` 由托管 runner
（ProductType≠1＋build 26100 命中服务器表）产出，本机（ProductType=1＋build 26300）
与之不同，故两版均显式 SKIP 且不声称通过——信号链完备的“正确的空”。

## 判定逻辑等价

`--self-test` 六探针（Rust 单测 `pr_bench_gate::tests` 同覆盖）：抖动放行、成倍回归
拦截、基线缺指标拒绝、绝对兜底（baseline+slack 取宽）、分位数行解析、跨轮中位
（奇偶样本）。`limits` 取 `baseline×(1+tolerance)` 与 `baseline+slack_ms` 的较宽者，
与 Python `max(...)` 同语义。`parse_metric` 按标签行内截断后匹配 `p50=`／`p95=`，
与 Python 正则同口径（`--nocapture` 进度行与标签同行）。

## 覆盖（xtask 单测）

`pr_bench_gate::tests`：options 默认值与校验、`limits` 取宽、`median_of_rounds`
奇偶中位、`parse_metric` 行内前缀匹配、路径越界拒绝。

## 未取得

- CI 实跑结论待推送后回填（ADR-037）；托管 runner 上的三指标判定需同类 runner 重抓
  基线后才进入（当前基线 runner_class 与本机不同，PR 门禁在托管 runner 上才会判定）。
