# 日志导出与保留（WHCode 适配，FR-845／T475）

- **状态**：部分实现（2026-12-14）。日志脱敏与追踪级别已落；日志文件的保留策略与导出界面
  未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/desktop/log-export-retention.md`。

## 1. 已落

- 日志输出前经 `logging::redact`：凭据形态（密钥、令牌、证书材料）不进入日志正文。
- 追踪级别控制事件侧载荷：`off`／`metadata`／`redacted`／`full`；默认 `redacted`，
  分享与反馈路径固定 `redacted`。
- 错误消息只写字段名、路径与原因，不插值密钥片段。
- 代码扫描的敏感数据模型：命名启发式来源、bool／无字段枚举是屏障、dyn 调用保守传播。

## 2. 未取得

- 日志文件的轮转与保留上限（当前没有自动清理策略的代码路径）；
- 日志导出界面或命令；
- 导出的二次确认与脱敏复检。

## 3. 若将来提供导出与保留的最小约束

- 默认有界保留（数量与总字节），超出按最旧删除并记录一次；
- 导出必须再次脱敏并显示将导出的条目数，二次确认后才写盘；
- 不自动上传；不写入工作区数据库。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 输出前脱敏 | `git grep -n 'redact' crates/whcode-bin/src/logging.rs` | 消失即复审 |
| 默认追踪级别 | `git grep -n 'TraceLevel::Redacted' crates/whcode-domain/src` | 变化即复审 |
| 无自动上传 | `cargo test -p whcode-tests --test no_network_by_default` | 失败即复审 |
