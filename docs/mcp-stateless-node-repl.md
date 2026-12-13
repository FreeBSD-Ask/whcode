# node-repl 裸引用提醒登记（WHCode，FR-841／T471）

- **状态**：登记（2026-12-14）。WHCode 没有 node-repl 工具面，裸引用提醒（`ReferenceError`
  命中 `agent`／`tab`／`browser`／`app` 时追加一次常量提醒）**无落点**。
- **上游依据**：ZCode `82a618d4` 的 `docs/mcp-stateless-node-repl.md`。

## 1. WHCode 现状

- MCP 客户端（ADR-054／ADR-055）只提供配置的服务器、工具、资源与 instructions；
  没有内置 node-repl，也没有在运行时注入 JavaScript 求值面。
- 技能扫描失败的**分级诊断**已实现（`whcode_app::skills::scan_skills`）：根目录失败记一条
  根级诊断且结果为空；条目失败只跳过该条目并记条目级诊断；ENOENT／ENOTDIR 视为常态缺失；
  诊断去重、上限 32、其余计未列出。
- 因没有 node-repl，不存在“裸引用”的解析路径；不伪造提醒，也不把这个行为移植到无关面。

## 2. 若将来引入 node-repl 的最小约束

- 通过 MCP 服务器提供，而不是在应用进程内求值；
- 求值面默认关闭、需显式启用，输出有界；
- 裸引用提醒只在 `ReferenceError` 且匹配四类名字时追加一次，不重复。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 仍无 node-repl | `git grep -n 'node-repl' crates/` | 出现内置求值面即复审 |
| 技能诊断仍分级 | `git grep -n 'MAX_SCAN_DIAGNOSTICS' crates/whcode-app/src/skills.rs` | 消失即复审 |
