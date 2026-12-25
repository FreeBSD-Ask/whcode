-- v50（z.A.005／FR-810）：会话级 Prompt Snapshot（系统前缀冻结）。
--
-- 编号按 004 plan.md §5 的迁移号分段（004 新增面从 0050 起，每域一段）；
-- 与 v27 之间的空档是有意预留，不是断号。
--
-- 一个会话一行：provider + model 标识快照适用的模型，system_json 为冻结的
-- 领先 system 消息数组。无行表示“无快照”（历史会话、compaction 成功后、
-- 读取失败三种情况同此态）；compaction 成功后删除该行，tombstone 等价于无行。
--
-- 不加 FOREIGN KEY（与库内其余表一致）：清理必须在**单个事务**内完成
-- “逐表删除 + 审计同事务提交”，而 DuckDB 的外键检查不认本事务已删的子行，
-- 会让带快照的会话无法清理（2026-12-24 以 DuckDB 2.0.1 实测确认）。
-- 删除顺序由 `purge` 的显式清单保证，孤儿行风险由 `PurgeCounts`
-- 的 `session_prompt_snapshots` 上报与回归测试覆盖。
CREATE TABLE IF NOT EXISTS session_prompt_snapshots (
    session_id  TEXT PRIMARY KEY,
    provider    TEXT NOT NULL,
    model       TEXT NOT NULL,
    system_json VARIANT NOT NULL,
    updated_at  TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);
