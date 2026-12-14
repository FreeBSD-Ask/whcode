# 手机远控：远端主机一键更新（WHCode 登记，FR-847／T477）

- **状态**：登记不排期（2026-12-14）。手机远控端不进入 WHCode 验收；本文件登记边界与
  将来实现的最小约束。
- **上游依据**：ZCode `82a618d4` 的 `docs/web-remote-control/mobile-remote-host-update.md`。
- **关联**：ADR-013（SSH／Server 只作远程开发目标）、ADR-112（默认不含设备控制）、
  ADR-127（远程项目注册表）。

## 1. 边界

- 远端 Server 过旧时，手机端可经 `remote-projects.updateHost` 触发与桌面**同一条**更新链；
  不另起更新机制。
- 若有运行中任务，服务端回 `running-tasks`，手机端必须显示并**确认后**以同一
  `expectedTarget` 重试；目标在确认期间变化即拒绝，不做静默重定向。
- 目录声明 `canUpdateServer` 与 `errorCode`（如 `update-unavailable`、`host-not-found`）；
  能力缺失时入口禁用而不是报错。
- 默认 feature 关闭：未启用时不开放端口、不注册路由；不进入平台证据与验收结论。

## 2. 未取得

- 任何手机端 UI、更新路由与能力声明；
- 真实远端更新 e2e。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 默认关闭 | `git grep -n 'mobile' crates/whcode-web/Cargo.toml` | 出现默认启用 feature 即复审 |
| 无更新路由 | `git grep -n 'updateHost\|update-host' crates/` | 出现实现即按本文件约束复核 |
