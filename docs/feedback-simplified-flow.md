# 反馈简化流程（WHCode 适配，FR-845／T475）

- **状态**：已落核心面（2026-12-14）。反馈模型块与脱敏计数白名单已实现；生产反馈入口尚未接线。
- **上游依据**：ZCode `82a618d4` 的 `docs/feedback-simplified-flow.md`。

## 1. 规则

- 反馈单带当前会话模型：provider／model／显示名／档位／来源；无可用会话时写
  `model.status = unreported` 与原因，不写空模型名。
- 脱敏对 **token 计数键名** 白名单放行：显式 CLI 计数键与“计数词组合”（至少两段）；
  裸 `token` 仍脱敏；`refresh_tokens`、`session_tokens`、`refreshTokens` 等仍是敏感键。
- `public_key`、`tokenizer` 不算计数键（命名启发式不被单词前缀骗过）。
- 日志、事件与错误消息不插值凭据、会话标识或证书派生值。

## 2. 未取得

- 生产反馈入口（当前无调用方，登记缺口）；
- CodeQL 重新分析后的告警回填。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 计数白名单仍先于敏感判定 | `git grep -n 'is_token_count_key_name' crates/whcode-app/src/feedback.rs` | 消失即复审 |
| 未上报有原因 | `git grep -n 'model_unreported_reason' crates/whcode-app/src/feedback.rs` | 消失即复审 |
