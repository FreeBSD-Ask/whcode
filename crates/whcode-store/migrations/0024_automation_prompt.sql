-- v24（T450／FR-821／ADR-117）：定时任务的提示内容。
-- 空串＝尚无动作（旧行保持可用；执行侧按“仅记录”处理，不伪造提示）。
ALTER TABLE automation_tasks ADD COLUMN prompt TEXT NOT NULL DEFAULT '';