# smoke-sensesova 迁移等价证据（B4／G5-02／T457）

- **日期**：2026-12-05
- **脚本**：`.github/scripts/smoke-sensesova.py`（已删除）→
  `cargo run -p whcode-dev --bin whcode-xtask -- smoke-sensenova [--artifact <路径>]`
- **凭据纪律**：只经临时 `curl -K` 配置文件传入 `Authorization` 头，不进 argv、不进日志；
  产物与 stdout 只含端点主机、模型、耗时与 token 计数。迁移中修复一处真实缺陷：首版
  payload 的 `model` 值漏引号导致 API 返回 `invalid arguments`（HTTP 400），
  修复后同凭据实跑通过。

## 同凭据实跑对照（两次均为 PASS）

| 项 | Python 版 | Rust 版 |
|---|---|---|
| 判定 | pass（HTTP 200） | pass（HTTP 200） |
| 端点 | token.sensenova.cn | 同 |
| 模型 | sensenova-6.8-flash-lite | 同 |
| `content_nonempty` | true | 同 |
| `reasoning_chars` | 0 | 同 |
| `finish_reason` | stop | 同 |
| usage | 62／2／64 | 同 |

除 `latency_ms`（时序差，约 0.8 s／1.0 s 量级）与 `checked_at` 外，两版记录逐字段一致。
无凭据路径：本地无凭据时两版均判 `skip` 并明确“不是通过”，退出码一致。

## 覆盖

`cargo test -p whcode-dev --bin whcode-xtask` 覆盖：env 文件解析（`export`／引号）、
路径越界（相对与绝对）、主机名解析、判定三态（2xx 有正文／200 空正文／HTTP 500）、
`--write-out` 状态码分离。

## 未取得

- 连续两个批次 `skip` 的复审条件（AGENTS.md §3.1）：本机有凭据、CI 无凭据，
  真实平台结论待推送后回填（ADR-037）。
- `measure-nfr-budgets.py`（NFR-205 控制台测量）不在本批范围。