# 工具审批

**状态**：已实现 | **来源**：001 审批契约、`whcode-domain::approval`

## 目标与范围

- 对需要用户授权的工具调用建立统一的审批模型：允许一次、拒绝、取消、不可用，默认 fail-closed。
- 非目标：审批 UI 的具体呈现（由各前端适配器承担）；远程审批传输（见 004 相关登记）。

## 状态机与口径

审批由 `whcode-domain::approval` 定义，关键口径：

- **结果枚举** `ApprovalOutcome`：`AllowedOnce`、`Rejected`、`Cancelled`、`Unavailable`。
  - `Unavailable` 表示无法取得授权（例如无人可答），按 fail-closed 处理，不视为允许。
- **规则** `ApprovalRule`：声明哪些调用需要审批以及如何匹配；规则求值在领域层完成。
- **状态** `ApprovalState`：审批请求的待决与终结状态，转移由应用服务驱动。
- **上限** `MAX_PENDING_APPROVALS = 64`：待决审批数量有界，防止无界累积。
- **fail-closed**：任何无法判定、超时或不可用的情形默认拒绝，不默认放行。
- **证据与脱敏**：审批记录与事件遵循 `redacted` 追踪口径，凭据不入日志与事件正文。

## 验收场景

1. **允许一次**：用户允许一次后，对应调用放行，且“一次”语义不自动延展到下一次。
2. **拒绝**：用户拒绝后调用不执行，状态记为 `Rejected`，可追溯。
3. **取消**：请求被取消时记为 `Cancelled`，不执行调用。
4. **不可用**：无人可答或通道不可用时记为 `Unavailable`，调用不执行（fail-closed）。
5. **有界**：并发待决审批超过上限时，新的请求被拒绝或排队，不得无界增长。
6. **不泄漏**：审批事件与日志中不含凭据与会话密钥派生值。

## 回退

- 审批规则可收紧不可放宽：新增或修改审批规则须走 ADR 并写明威胁模型、证据与代价。
- 出问题时默认拒绝，不自动放行；规则变更可回退到上一版本规则集。

## 证据锚点

- 领域类型：`crates/whcode-domain/src/approval.rs`（`ApprovalOutcome`、`ApprovalRule`、
  `ApprovalState`、`MAX_PENDING_APPROVALS`）。
- 事件：`crates/whcode-domain/src/event.rs`（审批相关事件）。
- 门禁：`cargo test --workspace --skip extreme_scale`（领域与应用层测试）。
