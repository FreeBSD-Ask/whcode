# 文件关联与“用 WHCode 打开”（WHCode 适配，FR-846／T476）

- **状态**：部分实现（2026-12-14）。文件关联的纯模型已落；系统注册／注销与向运行中实例
  投递未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/desktop/open-file-with-zcode.md`。
- **关联**：`docs/desktop/configurable-data-directory.md`（数据目录迁移计划）。

## 1. 已落

`whcode-platform::file_association` 纯模型与命令计划：

- 24 个登记类型及六类分组；代码文件与不可预览视频**不登记**（由编辑器或系统打开更合适）。
- 启动参数分类：附件、deep link、其它；去重保序，上限 10 条并计 dropped。
- 最近聚焦主窗口选择：同刻按窗口 ID 确定，不依赖枚举顺序。
- 注册计划：`registration_plan(scope, executable)` 只为登记类型生成 `Register` 动作；
  空或相对路径的执行文件返回空计划（拒绝注册而非猜路径）；作用域不进入计划内容。
- 命令展开：`windows_commands(plan)`／`windows_commands_for(scope, plan)` 把动作展开为
  `reg.exe` 的逐段 argv（`HKCU`／`HKLM` 两种根键），不经 shell；扩展名只允许 ASCII
  字母数字，执行文件路径不得含控制字符或双引号，非法条目跳过而非修正。
- 注销计划：`unregistration_plan()` 只为登记类型生成 `Unregister`，展开为逐扩展名的
  `reg delete` 两条命令（键与 ProgID）。
- 执行器：`CommandRunner` 抽象＋`StdCommandRunner`（逐段传 argv、不经 shell、空 argv 拒绝）；
  `apply_commands` 顺序执行，首条失败即停并计 applied／failed／skipped。
  计划与 argv 构造**不启动进程、不写注册表**；执行器本身不内置确认，调用方必须先展示计划。

## 2. 未取得

- 系统注册表（Windows）／LaunchServices（macOS）的**真实执行与回滚证据**：执行器已就位，
  但未在测试或 UI 流程中实际运行，失败回滚也未接线；
- 把打开请求投递到运行中实例（单实例语义）；
- 关联注册的端到端测试（纯模型、argv 形态与执行器顺序已测，实际注册效果未测）。

## 3. 边界

- 注册是用户可见、可撤销的：提供注销路径，不静默接管扩展名。
- 打开参数按分类有界处理；超限丢弃并计数，不无界累积。
- 不在注册表写入凭据或工作区路径以外的敏感信息。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 类型闭集 | `git grep -n 'FILE_ASSOCIATIONS' crates/whcode-platform/src/file_association.rs` | 类型表变化即复审 |
| 启动参数有界 | `git grep -n 'MAX_' crates/whcode-platform/src/file_association.rs` | 上限消失即复审 |
| 不登记代码文件 | `git grep -n '无法预览' crates/whcode-platform/src/file_association.rs` | 规则变化即复审 |
| argv 不注入 | `git grep -n 'windows_commands\|registration_plan\|unregistration_plan\|apply_commands' crates/whcode-platform/src/file_association.rs` | 命令展开、执行顺序或字符集校验变化即复审 |
