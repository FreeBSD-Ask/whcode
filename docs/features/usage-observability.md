# 用量与可观测性

**状态**：已实现（用量聚合） | **来源**：005 REC-006、`whcode-store::usage`、`whcode-app::usage`

## 目标与范围

- 对模型、工具与回合三个维度聚合用量，供四端读取与展示（Web `#context-usage`、TUI／GUI 顶栏徽标、CUI）。
- 非目标：独立用量面板与配额管理（005 ZR-007 已登记为未完成面，见 ZRC-007）。

## 状态机与口径

- **聚合来源**：`crates/whcode-store/src/usage.rs` 提供 `model_usage`、`tool_usage`、`turn_usage`
  三组只读聚合；写入经 store 唯一写者，前端不触库（ADR-018）。
- **有界**：`MAX_USAGE_ROWS = 200`，聚合结果行数有上限，防止无界累积。
- **应用服务**：`whcode-app` 的 `usage` 模块把聚合结果装配为应用服务返回值，前端只消费该返回值。
- **Web 入口**：`GET /api/usage`；上下文展示由 `/api/context` 提供。
- **口径**：用量只读、可重算；不修改事件与既有数据；未知或缺失计数显式区分“正确的空”与“前置缺失”。

## 验收场景

1. **模型用量**：给定事件流，`model_usage` 返回按模型的聚合计数，且不超过 200 行。
2. **工具用量**：给定工具调用事件，`tool_usage` 返回按工具的聚合计数。
3. **回合用量**：`turn_usage` 返回按回合的聚合计数，与事件流一致。
4. **四端一致**：同一快照下，Web `#context-usage`、CUI 与 TUI／GUI 顶栏徽标展示同口径数值。
5. **不触库**：前端读取用量经应用服务与 HTTP 入口，不直接打开数据库。

## 回退

- 用量聚合为只读视图，出问题时可直接停用对应展示入口，不影响事件主流程。
- 聚合口径变更须回到事件流可重算，不引入破坏性迁移；schema 变更按迁移与回退路径执行。

## 证据锚点

- 存储聚合：`crates/whcode-store/src/usage.rs`（`model_usage`、`tool_usage`、`turn_usage`、
  `MAX_USAGE_ROWS`）。
- 应用服务：`crates/whcode-app/src/usage.rs`。
- Web 入口：`GET /api/usage`、`/api/context`。
- 四端消费：Web `#context-usage`、TUI／GUI 顶栏徽标、CUI。
- 门禁：`cargo test --workspace --skip extreme_scale`；`tests/contract/test_layering.rs`。
