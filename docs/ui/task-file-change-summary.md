# 任务文件变更摘要（WHCode 适配，FR-835／T465）

- **状态**：部分实现（2026-12-14）。Changes 浮层与 Git 变更条目已落；暂存／提交未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/task-file-change-summary.md`。

## 1. 已落

- 文件变更摘要来自前像表（`file_preimages`）：只取路径与次数，不含正文；读取按
  `SessionRead` 授权，上限由存储层常量约束。
- Changes 浮层消费既有只读快照（不新增查询）：Agent 文件区 ≤8 行＋“另有 N 个文件”；
  Git 区 ≤12 行＋“另有 N 行”；空区显式。
- 每行可系统打开（经装配根 `FilePreviewer`，不内嵌浏览器）或复制相对路径引用。
- Git 变更条目由 porcelain v2 解析：普通、重命名（新路径＋原路径）、冲突、未跟踪；
  上限 4096 条，超出显式拒绝。

## 2. 未取得

- 逐文件暂存与提交（写面、能力、审计）；
- Web 对等视图。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 摘要不含正文 | `git grep -n 'FileChangeSummary' crates/whcode-app/src/workspace.rs` | 出现正文字段即复审 |
| 打开走装配根 | `git grep -n 'ChangesOpenFile' crates/whcode-gui/src/lib.rs` | 改为直读文件即复审 |
| 条目有界 | `git grep -n 'MAX_STATUS_ENTRIES' crates/whcode-app/src/workspace.rs` | 消失即复审 |
