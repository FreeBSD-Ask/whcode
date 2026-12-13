# 海外加油包原型登记（WHCode，FR-838／T468）

- **状态**：登记不实现（2026-12-14）。加油包属于账号与计费面，不在 WHCode 的本地优先范围；
  仓库不内置购买入口、不发起联网请求。
- **上游依据**：ZCode `82a618d4` 的 `docs/coding-plan/overseas-credits-pack-prototype.md`。

## 1. 边界

- 不实现计费、权益查询或加油包购买；没有相关命令、端口或后台任务。
- TokenHub 等聚合供应商若由用户配置，只是普通剖面，默认关闭；中国站与国际站 Key 不通用，
  配置错误由服务端 4xx 显式返回，不自动换站重试。
- 凭据只经环境变量提供，不落库、不进日志与事件；追踪保持 `redacted`。

## 2. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 无内置计费入口 | `git grep -n 'credits\|加油包' crates/` | 出现生产入口即复审 |
| 默认不联网 | `cargo test -p whcode-tests --test no_network_by_default` | 失败即复审 |
