-- v23（T450／FR-821／ADR-106）：自动化与定时任务配置。
-- 单工作区至多 16 行（应用层 MAX_TASKS 强制）；last_slot／attempts 是可恢复的运行状态，
-- 重启后据此跳过积压槽并保留连续失败计数。任务配置属工作区数据，随导出迁移。
CREATE TABLE IF NOT EXISTS automation_tasks (
    id           TEXT PRIMARY KEY,
    interval_ms  BIGINT NOT NULL CHECK (interval_ms > 0),
    first_run_ms BIGINT NOT NULL CHECK (first_run_ms >= 0),
    idle_only    BOOLEAN NOT NULL,
    max_retries  INTEGER NOT NULL CHECK (max_retries BETWEEN 1 AND 3),
    enabled      BOOLEAN NOT NULL,
    last_slot    BIGINT CHECK (last_slot IS NULL OR last_slot >= 0),
    attempts     INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    updated_at   TIMESTAMP NOT NULL DEFAULT current_timestamp
);