# 可配置数据目录（WHCode 适配，FR-846／T476）

- **状态**：部分实现（2026-12-14）。数据目录当前固定为装配根定位的路径；迁移计划（纯裁决）
  已落，真实迁移执行、备份查询与回滚证据未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/desktop/configurable-data-directory.md`。
- **关联**：`docs/desktop/open-file-with-zcode.md`。

## 1. 当前口径

- 工作区数据库在装配根定位的 `whcode.duckdb`；用户级配置（子代理模型、远程项目注册表）在
  `WHCODE_CONFIG_DIR` 或平台用户配置根下，可重定向。
- `whcode_app::data_directory::plan_migration` 只做路径与版本裁决：
  - 源与目标非空、不得相同、不得互相包含（防递归复制与覆盖源）；
  - 源版本必须等于 `MIGRATION_SCHEMA_VERSION`；
  - 步骤固定为：校验源 → 备份 → 复制 → 校验目标 → 切换；
  - 备份目录与目标同级（`<target>.backup`），回滚计划恢复备份到源并清理半成品目标。
- 迁移**不删除源目录**；切换只在目标校验通过后发生。

## 2. 未取得

- 迁移的真实执行、备份可查询与失败回滚证据；
- 数据目录的图形／命令行配置入口；
- 迁移期间独占访问（运行中的会话必须先停止）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 路径互斥 | `git grep -n 'plan_migration' crates/whcode-app/src/data_directory.rs` | 消失即复审 |
| 版本校验 | `git grep -n 'MIGRATION_SCHEMA_VERSION' crates/whcode-app/src/data_directory.rs` | 变化即复审 |
| 用户级配置可重定向 | `git grep -n 'WHCODE_CONFIG_DIR' crates/whcode-platform/src` | 消失即复审 |
