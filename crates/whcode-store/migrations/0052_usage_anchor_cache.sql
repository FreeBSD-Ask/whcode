-- 004 号段（z.E.023／FR-816）：usage 锚点补缓存命中列。
--
-- 可空：供应商未报告缓存字段时为 NULL（缺省显式，不伪造 0）。仅记录最近一次成功
-- 请求的 cached_prompt_tokens，供四端展示缓存命中率；单行覆盖，不随会话增长。
ALTER TABLE usage_anchor ADD COLUMN cached_prompt_tokens BIGINT;
