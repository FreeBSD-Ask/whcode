# worktree 任务与设备管理（WHCode 适配，FR-836／T466）

- **状态**：部分实现（2026-12-14）。CUI 有列举、创建、删除三个执行面；会话 cwd 切换、
  按设备分组、设置页、异步删除与中断残留判定未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/git/worktree.md`。

## 1. 已落

| 面 | 命令 | 语义 |
|---|---|---|
| `worktree.list` | `session worktrees` | 只读：`git worktree list --porcelain` 解析并分类（主检出／受管／遗留／根外），显示分支、锁定与可清理标记 |
| `worktree.add` | `session worktree-add <name> [--branch <分支>] [--yes]` | 写面：目录名须为单个普通分量，目标已存在拒绝；分支名做脚本安全校验；默认预览，`--yes` 执行；`workspace.manage` 能力，审计先行（`worktree_add`） |
| `worktree.remove` | `session worktree-remove --path <路径> [--yes]` | 破坏族：只删受管根内非主条目，锁定条目拒绝；默认预览，`--yes` 执行；审计先行（`worktree_remove`） |

受管根为工作区下 `.whcode/worktrees/`；所有执行经 gitbash 运行时，不新开 shell 通道。

## 2. 未取得

- worktree 作为**会话 cwd**：会话目录切换与任务 key 取项目；
- 设置页按设备分组、逐个异步删除、中断残留判定与失败重试；
- 不支持 `managedWorktrees` 的设备入口禁用；
- `worktree.add`／`worktree.remove` 的真机 e2e 与 CI 冒烟。

## 3. 已知限制

- 删除是同步执行（受控子进程），不是上游的异步删除；大 worktree 会阻塞当前命令。
- 分支名不允许空格与引号（安全校验），比 git 本身更严格。
- 不自动清理 worktree；只支持逐个显式删除。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 受管根固定 | `git grep -n 'MANAGED_WORKTREE_DIR' crates/whcode-app/src/worktree.rs` | 消失即复审 |
| 删除仍拒绝主检出 | `git grep -n '主检出不可删除' crates/whcode-app/src/worktree.rs` | 消失即复审 |
| 创建审计先行 | `git grep -n 'WorktreeAdd' crates/whcode-bin/src/cui_dispatch.rs` | 消失即复审 |
