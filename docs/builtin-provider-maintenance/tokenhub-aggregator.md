# TokenHub 聚合入口登记（WHCode，FR-838／T468）

- **状态**：登记（2026-12-14）。WHCode 不内置 TokenHub 聚合入口；若用户自行配置，
  它只是普通剖面，默认不启用、不发起外部请求。
- **上游依据**：ZCode `82a618d4` 的 `docs/builtin-provider-maintenance/tokenhub-aggregator.md`
  与 `docs/coding-plan/overseas-credits-pack-prototype.md`。

## 1. 边界

- **中国站与国际站 Key 不通用**：上游文档明确两者是不同账号体系。WHCode 不在代码或文案中
  猜测用户属于哪一站；配置错误由服务端 4xx 显式返回，不自动换站重试。
- **凭据不落库、不进日志与事件**：剖面只引用环境变量名（`credential_env`），真实 Key 由
  环境提供；追踪保持 `redacted`。
- **可选、默认关闭**：不配置即不存在；不存在时核心能力完全可用，也不发起任何外部请求。
- **加油包／云端权益不实现**：属于账号与计费面，不在本地优先范围。

## 2. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 凭据仍只走环境 | `git grep -n 'credential_env' crates/whcode-llm/src/http/profile.rs` | 出现落库字段即复审 |
| 无硬编码站点 | `git grep -n 'tokenhub' crates/` | 出现内置端点即复审 |
| 无默认联网 | `cargo test -p whcode-tests --test no_network_by_default` | 失败即复审 |
