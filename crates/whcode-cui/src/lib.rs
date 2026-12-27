//! # whcode-cui
//!
//! 命令行界面：稳定命令树、明确退出码、版本化 JSON 输出（FR-602、§8.1）。
//!
//! 已交付（M3，T062/T065）：
//! - [`context_cmd`]：预算视图（当前预算 / 装入来源 / 截断原因，FR-108）；
//! - [`events_cmd`]：事件 JSON/JSONL 查询与导出，脱敏策略随导出注明（FR-205）。
//!
//! 已交付（T196／ADR-041）：
//! - `format`：终端族记录式排版（标签列 + 值列、多记录成表、显式空态）；
//!   非颜色 ANSI 强调仅在交互终端、未设 `NO_COLOR`、`TERM` 非 `dumb` 时启用。
//!
//! 契约（contracts/cui-cli.md）：所有 JSON 输出必须含 `schema_version`；错误对象必须含
//! `code`/`message`/`retryable`/`details`（类型见 `whcode_domain::error`）。不得暴露任意
//! SQL；`db explain` 只跑只读查询或预定义模板。
//!
//! 注意：本模块是应用服务的**展示包装**（前端禁止触库，ADR-003/005、C-03）；
//! clap 命令树属 M5（T084）；`--json` 信封与退出码属 T085；破坏性命令
//! dry-run/确认属 T086。

#![warn(missing_docs)]

pub mod cli;
pub mod confirm;
pub mod context_cmd;
pub mod events_cmd;
pub mod format;
pub mod output;
pub mod surface_map;

/// 测试夹具用迁移 SQL（include_str，不引入 store 依赖——分层门禁禁止前端触库）。
#[cfg(test)]
pub const TEST_MIGRATIONS: &str = concat!(
    include_str!("../../whcode-store/migrations/0001_initial.sql"),
    include_str!("../../whcode-store/migrations/0002_event_trace_indexes.sql"),
    include_str!("../../whcode-store/migrations/0003_query_indexes.sql"),
    include_str!("../../whcode-store/migrations/0004_session_id_sequence.sql"),
    include_str!("../../whcode-store/migrations/0005_session_stage.sql"),
    include_str!("../../whcode-store/migrations/0006_events_variant.sql"),
    include_str!("../../whcode-store/migrations/0007_json_variant.sql"),
    include_str!("../../whcode-store/migrations/0008_usage_anchor.sql"),
    include_str!("../../whcode-store/migrations/0009_approval_rules.sql"),
    include_str!("../../whcode-store/migrations/0010_session_fork.sql"),
    include_str!("../../whcode-store/migrations/0011_file_preimages.sql"),
    include_str!("../../whcode-store/migrations/0012_findings.sql"),
    include_str!("../../whcode-store/migrations/0013_webhook_deliveries.sql"),
    include_str!("../../whcode-store/migrations/0014_learning_capture.sql"),
    include_str!("../../whcode-store/migrations/0015_coherence_runs.sql"),
    include_str!("../../whcode-store/migrations/0016_messages_tool_linkage.sql"),
    // v19（T442）：sessions.pinned；读取列包含该列，夹具必须同构。
    include_str!("../../whcode-store/migrations/0019_sessions_pinned.sql"),
    include_str!("../../whcode-store/migrations/0020_sessions_read_cursor.sql"),
    include_str!("../../whcode-store/migrations/0021_session_drafts.sql"),
    include_str!("../../whcode-store/migrations/0022_gui_layout.sql"),
    // v26（T466／FR-836）：sessions.cwd；读取列包含该列，夹具必须同构。
    include_str!("../../whcode-store/migrations/0026_session_cwd.sql"),
    include_str!("../../whcode-store/migrations/0027_events_client_id.sql"),
    // v50（z.A.005／FR-810）：Prompt Snapshot 表；清理与删除会话路径都要经过它，
    // 夹具不带会让这些路径在前端测试里报“表不存在”。
    include_str!("../../whcode-store/migrations/0050_session_prompt_snapshot.sql"),
    // v51（z.A.001／FR-810）：sessions.parent_session_id；会话查询读该列，夹具必须同构。
    include_str!("../../whcode-store/migrations/0051_session_parent.sql"),
    // v52（z.E.023／FR-816）：usage_anchor.cached_prompt_tokens；预算视图读该列。
    include_str!("../../whcode-store/migrations/0052_usage_anchor_cache.sql"),
    // v53（REC-006／005）：用量三事实视图；前端读用量面板时依赖它，且夹具版本须与
    // 真实 schema 连续（fixture_migrations 门禁）。
    include_str!("../../whcode-store/migrations/0053_usage_facts.sql"),
);
