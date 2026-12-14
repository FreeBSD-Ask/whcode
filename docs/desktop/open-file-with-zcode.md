# 文件关联与“用 WHCode 打开”（WHCode 适配，FR-846／T476）

- **状态**：部分实现（2026-12-14）。文件关联的纯模型已落；系统注册／注销与向运行中实例
  投递未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/desktop/open-file-with-zcode.md`。
- **关联**：`docs/desktop/configurable-data-directory.md`（数据目录迁移计划）。

## 1. 已落

`whcode-platform::file_association` 纯模型：

- 24 个登记类型及六类分组；代码文件与不可预览视频**不登记**（由编辑器或系统打开更合适）。
- 启动参数分类：附件、deep link、其它；去重保序，上限 10 条并计 dropped。
- 最近聚焦主窗口选择：同刻按窗口 ID 确定，不依赖枚举顺序。

## 2. 未取得

- 系统注册表（Windows）／LaunchServices（macOS）的注册与注销：必须可撤销、无残留，
  且只接管登记类型；
- 把打开请求投递到运行中实例（单实例语义）；
- 关联注册的测试（不能只测纯模型）。

## 3. 边界

- 注册是用户可见、可撤销的：提供注销路径，不静默接管扩展名。
- 打开参数按分类有界处理；超限丢弃并计数，不无界累积。
- 不在注册表写入凭据或工作区路径以外的敏感信息。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 类型闭集 | `git grep -n 'REGISTERED' crates/whcode-platform/src/file_association.rs` | 类型表变化即复审 |
| 启动参数有界 | `git grep -n 'MAX_' crates/whcode-platform/src/file_association.rs` | 上限消失即复审 |
| 不登记代码文件 | `git grep -n '不可预览' crates/whcode-platform/src/file_association.rs` | 规则变化即复审 |
