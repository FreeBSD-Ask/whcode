-- T466／FR-836（ADR-123 对齐上游 docs/git/worktree.md §1）：会话 cwd。
--
-- worktree 不是新的 workspace，它只是会话的 cwd；workspace key（本仓＝工作区根）
-- 仍由装配根注入，不进入本表。NULL 或空串 = 项目主目录（工作区根）；非空 = 工作区
-- 相对路径（受管 worktree，`git worktree list --porcelain` 可解析的条目）。
-- 只写本列不改既有行语义：旧会话保持主目录，读取按 COALESCE(cwd, '') 处理。
ALTER TABLE sessions ADD COLUMN cwd TEXT;
