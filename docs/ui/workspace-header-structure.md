# 工作区顶栏结构（WHCode 适配，FR-835／T465）

- **状态**：部分实现（2026-12-14）。顶栏状态行、Changes 浮层与顶部 Git 浮层已落；
  任务／项目二级顶栏与暂存／提交入口未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/workspace-header-structure.md`。

## 1. 已落

- 顶栏状态行：工作区路径（尾部截断）、分支（分离头指针显式）、已暂存／未暂存／未跟踪
  计数；显式刷新按钮，无定时器。数据来自受控子进程 `git status --porcelain=v2 --branch`
  的有界解析。
- 非 Git 工作区与未接线都显式空态，不冒充“零变更”。
- Changes 浮层：Agent 文件变更（≤8 行＋总数，可系统打开／复制路径引用）与独立 Git 区
  （`side_diff` ≤12 行），两区不混合计数。
- 顶部 Git 浮层：porcelain 变更条目（≤12 行＋其余计数），显示 `XY` 状态码、路径、
  冲突与重命名原路径；忽略项不入列。
- 所有动作经应用服务命令或装配根来源，前端不直连数据库。

## 2. 未取得

- 任务／项目二级顶栏；
- `git add`／`git commit` 入口（暂存与提交写面）；
- 顶栏与浮层的 Web 对等。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 计数来自解析而非猜测 | `git grep -n 'parse_porcelain_v2' crates/whcode-app/src/workspace.rs` | 消失即复审 |
| 顶栏刷新显式 | `git grep -n 'WorkspaceStatusRefresh' crates/whcode-gui/src/lib.rs` | 消失即复审 |
| Git 浮层只读 | `git grep -n 'GitToggle' crates/whcode-gui/src/lib.rs` | 出现写操作即复审 |
