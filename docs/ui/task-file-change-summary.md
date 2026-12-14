# 任务文件变更摘要（WHCode 适配，FR-835／T465）

- **状态**：部分实现（2026-12-15）。Changes 浮层、Git 变更条目与 Git 写面（暂存／提交）
  已在 GUI／Web／TUI／CUI 四端落地；任务／项目二级结构未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/task-file-change-summary.md`。

## 1. 已落

- 文件变更摘要来自前像表（`file_preimages`）：只取路径与次数，不含正文；读取按
  `SessionRead` 授权，上限由存储层常量约束。
- Changes 浮层消费既有只读快照（不新增查询）：Agent 文件区 ≤8 行＋“另有 N 个文件”；
  Git 区 ≤12 行＋“另有 N 行”；空区显式。
- 每行可系统打开（经装配根 `FilePreviewer`，不内嵌浏览器）或复制相对路径引用。
- Git 变更条目由 porcelain v2 解析：普通、重命名（新路径＋原路径）、冲突、未跟踪；
  上限 4096 条，超出显式拒绝。
- Git 写面（T465 续，2026-12-15）：应用层 `whcode_app::workspace::stage_paths`／
  `commit`——路径先校验（工作区相对、无控制字符、≤256 条、排序去重），说明校验
  （≤200 字符、仅换行／制表符），审计先于执行（`git_stage`／`git_commit`，提交说明
  只记长度），固定脚本经 stdin 收数据（`git add --pathspec-from-file=-`、
  `git restore --staged --pathspec-from-file=-`、`git commit -F -`），不拼 shell。
  四端入口：GUI 顶部 Git 浮层（逐条暂存／取消＋说明→确认两段式）、Web
  `GET /api/workspace/status` ＋`POST /api/workspace/git/stage|commit`
  （提交缺 `confirm` 只预览）、TUI `g`／`G` 输入路径、`c` 输入说明后 `y` 确认、
  CUI `session git-stage|git-commit`（提交默认预览、`--yes` 执行）。

## 2. 未取得

- 任务／项目二级结构（沿用 T465 既有缺口登记）；
- 提交推送合一的外部对话框形态（ZCode `Commit & Push` 的宿主外对话框）——WHCode
  四端入口为原生确认，未接外部宿主，登记为有意差异。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 摘要不含正文 | `git grep -n 'FileChangeSummary' crates/whcode-app/src/workspace.rs` | 出现正文字段即复审 |
| 打开走装配根 | `git grep -n 'ChangesOpenFile' crates/whcode-gui/src/lib.rs` | 改为直读文件即复审 |
| 条目有界 | `git grep -n 'MAX_STATUS_ENTRIES' crates/whcode-app/src/workspace.rs` | 消失即复审 |
| 写面走应用层 | `git grep -n 'stage_paths\|fn commit' crates/whcode-app/src/workspace.rs` | 删除或下沉为拼 shell 即复审 |
| 提交说明不回显正文 | `git grep -n 'message_chars' crates/whcode-app/src/workspace.rs` | 出现说明正文字段即复审 |
