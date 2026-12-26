-- 0053：用量三事实视图（REC-006／005；对位上游 model_usage／turn_usage／tool_usage）
--
-- 口径：三个关系是**只读视图**，不是物化表。事实源唯一 = `events`（RequestStarted／
-- RequestCompleted／RequestFailed／ToolCallStarted／ToolCallFinished／TurnStarted／
-- TurnFinished 的 payload）；视图按 payload 字段即时投影，因此天然可重放、无需写通、
-- 不会与事件产生第二事实源。上游用物化表是为了跨会话聚合与索引，本仓单库单会话的
-- 读取规模由调用方 LIMIT 控制；若将来测量证明视图读取不可接受，再以 ADR 升级为
-- 物化投影（写通点与重建函数同 `session_overview` 模式）。
--
-- 字段只承载事件里已有的标识与计数，不新增正文（FR-203）。上游的 cost_estimate／
-- reasoning 等本仓事件未记录的列不在此投影（缺失显式，不伪造）。
--
-- 视图命名与上游一致（model_usage／tool_usage／turn_usage），便于 004 对等矩阵引用。

CREATE OR REPLACE VIEW model_usage AS
SELECT
    CAST(CAST(s.payload_json AS JSON)->>'$.request_id' AS VARCHAR) AS request_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.iteration' AS BIGINT) AS iteration,
    s.session_id AS session_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.turn_id' AS VARCHAR) AS turn_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.provider' AS VARCHAR) AS provider,
    CAST(CAST(s.payload_json AS JSON)->>'$.model' AS VARCHAR) AS model,
    CAST(CAST(s.payload_json AS JSON)->>'$.protocol' AS VARCHAR) AS protocol,
    CASE
        WHEN c.seq IS NOT NULL THEN 'completed'
        WHEN f.seq IS NOT NULL THEN 'failed'
        ELSE 'started'
    END AS status,
    COALESCE(CAST(CAST(c.payload_json AS JSON)->>'$.usage.prompt_tokens' AS BIGINT), 0)
        AS prompt_tokens,
    COALESCE(CAST(CAST(c.payload_json AS JSON)->>'$.usage.completion_tokens' AS BIGINT), 0)
        AS completion_tokens,
    COALESCE(CAST(CAST(c.payload_json AS JSON)->>'$.usage.cached_prompt_tokens' AS BIGINT), 0)
        AS cached_prompt_tokens,
    CAST(CAST(c.payload_json AS JSON)->>'$.usage.latency_ms' AS BIGINT) AS latency_ms,
    CAST(CAST(c.payload_json AS JSON)->>'$.finish_reason' AS VARCHAR) AS finish_reason,
    s.ts AS started_at,
    c.ts AS completed_at
FROM (
    SELECT seq, session_id, kind, ts, payload_json
    FROM events
    WHERE kind = 'RequestStarted'
    QUALIFY row_number() OVER (
        PARTITION BY session_id,
                     CAST(CAST(payload_json AS JSON)->>'$.request_id' AS VARCHAR),
                     CAST(CAST(payload_json AS JSON)->>'$.iteration' AS BIGINT)
        ORDER BY seq DESC
    ) = 1
) s
LEFT JOIN events c
    ON c.session_id = s.session_id
   AND c.kind = 'RequestCompleted'
   AND CAST(CAST(c.payload_json AS JSON)->>'$.request_id' AS VARCHAR)
       = CAST(CAST(s.payload_json AS JSON)->>'$.request_id' AS VARCHAR)
   AND CAST(CAST(c.payload_json AS JSON)->>'$.iteration' AS BIGINT)
       = CAST(CAST(s.payload_json AS JSON)->>'$.iteration' AS BIGINT)
LEFT JOIN events f
    ON f.session_id = s.session_id
   AND f.kind = 'RequestFailed'
   AND CAST(CAST(f.payload_json AS JSON)->>'$.request_id' AS VARCHAR)
       = CAST(CAST(s.payload_json AS JSON)->>'$.request_id' AS VARCHAR)
   AND CAST(CAST(f.payload_json AS JSON)->>'$.iteration' AS BIGINT)
       = CAST(CAST(s.payload_json AS JSON)->>'$.iteration' AS BIGINT);

CREATE OR REPLACE VIEW tool_usage AS
SELECT
    s.tool_call_id AS tool_call_id,
    s.session_id AS session_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.turn_id' AS VARCHAR) AS turn_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.request_id' AS VARCHAR) AS request_id,
    CAST(CAST(s.payload_json AS JSON)->>'$.iteration' AS BIGINT) AS iteration,
    CAST(CAST(s.payload_json AS JSON)->>'$.tool_name' AS VARCHAR) AS tool_name,
    CAST(CAST(f.payload_json AS JSON)->>'$.state' AS VARCHAR) AS state,
    CAST(CAST(f.payload_json AS JSON)->>'$.side_effect' AS VARCHAR) AS side_effect,
    CAST(CAST(f.payload_json AS JSON)->>'$.duration_ms' AS BIGINT) AS duration_ms,
    s.ts AS started_at,
    f.ts AS finished_at
FROM (
    SELECT seq, session_id, kind, ts, tool_call_id, payload_json
    FROM events
    WHERE kind = 'ToolCallStarted'
    QUALIFY row_number() OVER (
        PARTITION BY session_id, tool_call_id ORDER BY seq DESC
    ) = 1
) s
LEFT JOIN (
    SELECT seq, session_id, tool_call_id, ts, payload_json
    FROM events
    WHERE kind = 'ToolCallFinished'
    QUALIFY row_number() OVER (
        PARTITION BY session_id, tool_call_id ORDER BY seq DESC
    ) = 1
) f
    ON f.session_id = s.session_id
   AND f.tool_call_id = s.tool_call_id;

CREATE OR REPLACE VIEW turn_usage AS
WITH bounds AS (
    SELECT
        session_id,
        CAST(CAST(payload_json AS JSON)->>'$.turn_id' AS VARCHAR) AS turn_id,
        MIN(ts) FILTER (WHERE kind = 'TurnStarted') AS started_at,
        MAX(ts) FILTER (WHERE kind = 'TurnFinished') AS completed_at,
        MAX(CAST(CAST(payload_json AS JSON)->>'$.iterations' AS BIGINT))
            FILTER (WHERE kind = 'TurnFinished') AS iterations,
        MAX(CAST(CAST(payload_json AS JSON)->>'$.termination_reason' AS VARCHAR))
            FILTER (WHERE kind = 'TurnFinished') AS termination_reason
    FROM events
    WHERE kind IN ('TurnStarted', 'TurnFinished')
    GROUP BY session_id, CAST(CAST(payload_json AS JSON)->>'$.turn_id' AS VARCHAR)
),
model AS (
    SELECT session_id, turn_id,
           count(*) AS model_request_count,
           sum(prompt_tokens) AS input_tokens,
           sum(completion_tokens) AS output_tokens,
           sum(cached_prompt_tokens) AS cached_prompt_tokens
    FROM model_usage
    GROUP BY session_id, turn_id
),
tool AS (
    SELECT session_id, turn_id, count(*) AS tool_call_count
    FROM tool_usage
    GROUP BY session_id, turn_id
)
SELECT
    b.session_id AS session_id,
    b.turn_id AS turn_id,
    CASE
        WHEN b.completed_at IS NULL THEN 'interrupted'
        WHEN b.termination_reason = 'error' THEN 'error'
        ELSE 'completed'
    END AS status,
    b.termination_reason AS termination_reason,
    b.iterations AS iterations,
    COALESCE(m.model_request_count, 0) AS model_request_count,
    COALESCE(t.tool_call_count, 0) AS tool_call_count,
    COALESCE(m.input_tokens, 0) AS input_tokens,
    COALESCE(m.output_tokens, 0) AS output_tokens,
    COALESCE(m.cached_prompt_tokens, 0) AS cached_prompt_tokens,
    b.started_at AS started_at,
    b.completed_at AS completed_at
FROM bounds b
LEFT JOIN model m
    ON m.session_id = b.session_id AND m.turn_id = b.turn_id
LEFT JOIN tool t
    ON t.session_id = b.session_id AND t.turn_id = b.turn_id
WHERE b.turn_id IS NOT NULL;
