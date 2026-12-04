-- v25（T449／FR-820／ADR-114）：Hook 信任清单。
-- 信任绑定定义指纹（id＋event＋matcher＋command 的 SHA-256），配置改动后指纹失配即
-- 回到未信任；工作区级安全配置，随导出（旧导出缺表按无信任导入）。
CREATE TABLE hook_trust (
    hook_id TEXT PRIMARY KEY CHECK (length(hook_id) > 0),
    fingerprint TEXT NOT NULL CHECK (length(fingerprint) = 64),
    trusted_at TIMESTAMP DEFAULT current_timestamp
);
