# 工作区顶栏结构（WHCode 适配，FR-835／T465）

- **状态**：部分实现（2026-12-15）。顶栏状态行、Changes 浮层、顶部 Git 浮层与
  暂存／提交写面（四端）已落；任务／项目二级顶栏未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/workspace-header-structure.md`。

## 1. 已落

- 顶栏状态行：工作区路径（尾部截断）、分支（分离头指针显式）、已暂存／未暂存／未跟踪
  计数；显式刷新按钮，无定时器。数据来自受控子进程 `git status --porcelain=v2 --branch`
  的有界解析（非 Git 目录显式空态）。
- Changes 浮层：Agent 文件变更（≤8 行＋总数，可系统打开／复制路径引用）与独立 Git 区
  （`side_diff` ≤12 行），两区不混合计数。
- 顶部 Git 浮层：porcelain 变更条目（≤12 行＋其余计数），显示 `XY` 状态码、路径、
  冲突与重命名原路径；忽略项不入列。
- 暂存／提交写面（T465 续，2026-12-15）：应用层 `stage_paths`／`commit` 先校验、再审计、
  后执行；脚本固定、数据走 stdin。四端入口：
  - GUI：顶部 Git 浮层逐条“暂存／取消暂存”，提交说明输入→确认态→执行；结果与失败
    都在浮层内显式，写动作后刷新一次状态（无定时器）。
  - Web：`GET /api/workspace/status`、`POST /api/workspace/git/stage|commit`；Diff 视图
    Git 区列出条目（≤50，另有计数）、逐条暂存，提交“预览→确认”两段式。
  - TUI：`g`／`G` 输入工作区相对路径（暂存／取消暂存），`c` 输入提交说明后进入确认，
    `y` 执行；进入输入前先显示一次状态摘要。
  - CUI：`whcode session git-stage --path [--unstage]`；`whcode session git-commit
    --message`（默认预览，`--yes` 执行并审计）。
- 所有动作经应用服务命令或装配根来源，前端不直连数据库。

## 2. 未取得

- 任务／项目二级顶栏；
- 与 ZCode 一致的“分支切换、Pending sync、Commit & Push 外部对话框”形态：WHCode 当前
  以原生暂存／提交入口替代，推送与分支切换未纳入本批，登记为有意差异（复审见 §3）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 计数来自解析而非猜测 | `git grep -n 'parse_porcelain_v2' crates/whcode-app/src/workspace.rs` | 消失即复审 |
| 顶栏刷新显式 | `git grep -n 'WorkspaceStatusRefresh' crates/whcode-gui/src/lib.rs` | 消失即复审 |
| 写面仍经应用层 | `git grep -n 'fn stage_paths\|pub fn commit' crates/whcode-app/src/workspace.rs` | 删除即复审 |
| 写面必须审计先行 | `git grep -n 'git_stage\|git_commit' crates/whcode-domain/src/audit.rs` | 审计动作消失即复审 |
| 前端不直连数据库 | `cargo test -p whcode-tests --test layering` | 失败即复审 |
| Web 路由与面登记一致 | `git grep -n 'workspace.git.stage' crates/whcode-web/src/surface_map.rs` | 消失即复审 |
