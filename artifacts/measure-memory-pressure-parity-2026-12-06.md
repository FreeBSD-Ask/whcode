# measure-memory-pressure 迁移等价证据（B4／G5-02／T457）

- **日期**：2026-12-06
- **脚本**：`.github/scripts/benchmarks/measure-memory-pressure.py`（已删除）→
  `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask --
  measure-memory-pressure [--events N] [--repeat N] [--readers N] [--rounds N] [--out <路径>]`
- **同一夹具**：`target/release/whcode.exe`（同一 sha256 指纹）＋ `target/release/seed_fixture.exe`；
  serve `--web --tls off` 回环、4 线程 × 30 轮 × 3 端点；`bench baseline --events 20000 --repeat 3`。

## 实测对照（默认规模，单机）

| 项 | Python 版 | Rust 版 |
|---|---|---|
| 并发读者 | 中位 46.31 MB／p95 50.51／峰值 52.70（283 样本） | 中位 46.11 MB／p95 49.98／峰值 52.54（274 样本） |
| 写入压力 | 中位 49.50 MB／p95 55.14／峰值 57.62（297 样本） | 中位 48.89 MB／p95 54.16／峰值 56.41（283 样本） |
| 退出码 | 0（RECORDED） | 0（RECORDED） |

**结构一致**：两个场景对象的键集与 Python 版**完全相同**
（`scenario/measured/samples/median_mb/p95_mb/max_mb/…/budget_mb/verdict/method` 等）；
顶层键集仅多 `tool`（Rust 工具标识）与 `os_version`（CIM 取值），`python` 字段置 `null`
并新增 `tool` 说明——属如实登记的工具差异，不含伪造值。`verdict=recorded`、
`budget_mb=null`、零样本判未取得信号的口径保持不变。

## 覆盖（xtask 单测 127/127）

选项解析与默认值、零样本与中位／p95 汇总、路径越界、UTC 形态；场景级异常写
`measured=false` 与原因。HTTP 为回环明文（std `TcpStream`），无新增依赖；RSS 采样为
`sysinfo`（ADR-121 可选特性 `bench-measure`）。

## 未取得

- CI 实跑结论待推送后回填（ADR-037）；`measure-nfr-budgets.py`（NFR-201/202/205/206）
  与 `pr-bench-gate.py` 未迁，`requirements-dev.txt` 中的 pywin32 仍被前者需要。
- 本机默认 `cargo run` 路径受安全软件锁影响时，可用 `--exe`／`--seed-exe` 指向既有
  release 产物；CI 不带这两个诊断参数。