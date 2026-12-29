//! # whcode-store
//!
//! DuckDB schema、迁移、单写者服务、读取连接、事务、清理与导出（§4.5、§7）。
//!
//! DuckDB 原生依赖采用**官方预编译动态库**（非源码构建）：由 `crates/whcode-dev`（不链接 DuckDB
//! 的 Rust 构建前置）拉取并校验 SHA256，构建期经 `DUCKDB_LIB_DIR` 指向 `vendor/duckdb/<version>/`（不入库）。
//! 平台结论见 `docs/adr/ADR-DB-BUILD.md`。表数量与 schema 版本的权威来源为 [`schema`]
//! 的 `STORE_SCHEMA_VERSION`／`TABLE_COUNT` 常量，本处不维护状态快照。
//!
//! 已交付：
//! - [`smoke`]：M0 数据库冒烟（创建 / 事务写读 / 关闭重启 / 迁移，T022、V-002）；
//! - [`writer`]：事件写者引擎（幂等键 / 批次阈值 / 关键事件确认 / 错误传播，T026、V-005）；
//! - [`schema`]：版本化 schema 与可重复迁移（T032/T033；查询索引；FR-501；当前表数与版本以
//!   `schema::TABLE_COUNT`／`schema::STORE_SCHEMA_VERSION` 为准）；
//! - [`service`]：写者服务（单写线程 + 有界通道 + 同步确认，T034、FR-502/503、ADR-017）；
//! - [`query`]：稳定全序 + 双向游标分页（T035、FR-504、§7.2）；
//! - [`indexes`]：必需索引注册表与完整性检查（T036、§7.2）；
//! - [`overview`]：会话概览预聚合与重建（T037、FR-506、§7.3-8）；
//! - [`usage`]：用量事实只读视图 `model_usage`／`tool_usage`／`turn_usage`
//!   （REC-006／005：事实源是 `events`，不物化、不写通）；
//! - [`monitor`]：数据库统计、表规模、WAL 与写者队列监控（T038、FR-507）；
//! - [`purge`]：会话归档、按时间清理与 TTL，含预览/确认/审计/活跃保护（T039、FR-508/509）；
//! - [`export`]：工作区导出/导入，清单、分块校验和与兼容/冲突检查（T040、FR-508、§7.4）；
//! - [`compact`]：复制—校验—原子切换与四项空间统计（T041、FR-510、R-09/D-10）；
//! - [`wal`]：WAL 阈值策略、显式与空闲窗口 checkpoint（T042、§5.4）；
//! - [`directory`] / [`tasks`]：会话目录与任务投影存储原语（M2/T046—T052 支撑、ADR-018）；
//! - [`tool_exec`]：工具执行“意图—执行—登记”与不确定恢复（T114、FR-409/410、ADR-007）；
//! - [`checkpoints`]：检查点写入、任务状态转移原子事务与恢复读取（G-01、FR-402/403/404）；
//! - [`audit`]：审计记录写入（`CAST(? AS JSON)::VARIANT`；T187、ADR-040 决策 4）；
//! - [`backup`]：迁移前文件级备份、SHA-256 校验与有界保留（P3.4／FR-767／ADR-063）；
//! - [`approval_rules`]：工具级审批规则的本地存储（只存 allow／deny，T256／T257／FR-745）。
//!
//! M1 存储基座（T032—T042）已在本 crate 交付；跨进程/跨连接的验收集成测试
//! （T043—T045）位于仓库 `tests/integration/`（whcode-tests）。
//!
//! 边界（ADR-002）：**唯一**接受应用数据库写命令的组件；其他 crate 不得自行打开写连接。
//! SQL 只在本 crate 内出现（ADR-018）；`whcode-app` 经本 crate 公共 API 编排命令。

#![warn(missing_docs)]

pub mod approval_rules;
pub mod audit;
pub mod automation;
pub mod backup;
pub mod checkpoints;
pub mod coherence;
pub mod compact;
pub mod directory;
pub mod draft;
pub mod export;
pub mod findings;
pub mod fork;
pub mod goal;
pub mod hook_trust;
pub mod indexes;
pub mod interventions;
pub mod layout;
pub mod legacy_auth;
pub mod monitor;
pub mod overview;
pub mod permission_mode;
pub mod plan;
pub mod preimage;
pub mod prompt_snapshot;
pub use preimage::{FileChangeRow, MAX_FILE_CHANGE_PATHS, file_changes};
pub mod purge;
pub mod query;
pub mod rewind;
pub mod runtime_state;
pub mod schema;
pub mod search;
pub mod service;
pub mod smoke;
pub mod tasks;
pub mod tool_exec;
pub mod turn;
pub mod usage;
pub mod usage_anchor;
pub mod wal;
pub mod webhooks;
pub mod writer;

/// 测试临时目录（仅测试构建；见模块文档）。
#[cfg(test)]
mod test_util;

pub use audit::insert_record;
pub use backup::{
    BACKUP_BUFFER_BYTES, BACKUP_DIR_NAME, BackupRecord, MAX_BACKUPS, backup_database,
    backup_directory, backup_file_name, pre_migration_backup, prune_backups, verify_backup,
};
pub use checkpoints::{
    CheckpointInsert, CheckpointRecovery, EventInsertInfo, MAX_ARTIFACT_REFS, MAX_DELTA_JSON_BYTES,
    TaskTransition, TaskTransitionReport, insert_checkpoint, recover_from_checkpoint,
    task_transition,
};
pub use coherence::{
    CoherenceRun, MAX_COHERENCE_REQUIREMENT_CHARS, MAX_COHERENCE_RUN_ROWS, NewCoherenceRun,
    SessionTaskBrief, insert_run, latest_run, list_runs, session_task, session_turn_count,
};
pub use compact::{CompactReport, SpaceReport, capture_space, compact_database};
pub use directory::{
    MAX_LIST_LIMIT, SessionRow, create_session, create_session_with_id, event_cursor, get_session,
    list_sessions, rename_session, touch_session, update_stage,
};
pub use draft::{MAX_DRAFT_BYTES, clear_draft, load_draft, save_draft};
pub use export::{
    EXCLUDED_TABLES, EXPORT_FORMAT, EXPORT_FORMAT_VERSION, EXPORT_TABLES, ExportFile,
    ExportManifest, ExportReport, ImportReport, ROWS_PER_CHUNK, export_workspace,
    has_any_workspace_data, import_workspace,
};
pub use findings::{
    DismissReason, Finding, FindingSeverity, FindingStatus, MAX_FINDING_ROWS,
    MAX_FINDING_TEXT_CHARS, MAX_FINDING_TITLE_CHARS, NewFinding, create_finding, get_finding,
    list_findings, record_finding_recurrence, transition_finding,
};
pub use fork::{ForkOutcome, MAX_FORK_EVENTS, fork_session};
pub use goal::{
    GOAL_STATUSES, GOAL_VERIFICATION_FINISHED, GOAL_VERIFICATION_STARTED, GoalVerificationEvent,
    current_goal, goal_verification_rows, record_goal, record_goal_verification_finished,
    record_goal_verification_started,
};
pub use indexes::{
    REQUIRED_INDEXES, RequiredIndex, installed_indexes, missing_indexes, verify_indexes,
};
pub use interventions::{
    Intervention, InterventionOutcome, InterventionStatus, MAX_INTERVENTION_ROWS,
    MAX_INTERVENTION_TEXT_CHARS, NewIntervention, conclude_intervention, create_intervention,
    get_intervention, list_interventions, list_interventions_for_session,
};
pub use layout::{LayoutRow, MAX_LAYOUT_SESSION_CHARS, MAX_PANES, load_layout, save_layout};
pub use monitor::{
    DatabaseStats, MonitorReport, PlanRow, QueryPlan, TableStat, WalStatus, WriterStats, collect,
    database_stats, plan_query, table_stats, wal_status,
};
pub use overview::{
    OVERVIEW_EVENTUAL_FIELDS, OVERVIEW_STRONG_FIELDS, SessionOverview, compute_overview,
    load_overview, rebuild_all_overviews, rebuild_overview,
};
pub use purge::{
    DEFAULT_ACTIVE_WINDOW_MS, IDS_PER_QUERY, OnProtected, PurgeCounts, PurgeCriteria,
    PurgeCriterion, PurgePreview, PurgeProtection, PurgeResult, execute_purge, preview_purge,
    set_archived, set_pinned, set_session_read,
};
pub use search::{
    ContentHit, MAX_SEARCH_LIMIT, MAX_SEARCH_NEEDLE_CHARS, SNIPPET_CHARS, fts_available,
    search_messages, search_messages_ranked, snippet_around,
};

pub use query::{
    Direction, EventCursor, EventPage, EventRow, MAX_PAGE_SIZE, MessageCursor, MessagePage,
    MessageRow, event_by_id, events_page, latest_seq, messages_page,
};
pub use runtime_state::{
    RuntimeStateRow, get as get_runtime_state, list as list_runtime_states,
    set_enabled as set_runtime_enabled, set_installed as set_runtime_installed,
};
pub use schema::{
    STORE_SCHEMA_VERSION, TABLE_COUNT, apply_migrations, checksum, migration_count, schema_version,
};
pub use service::WriterService;
pub use smoke::{SMOKE_STEPS, SmokeReport, SmokeStep, engine_version};
pub use tasks::{
    ArtifactRefRow, CheckpointRow, MAX_ACTIVE_TASKS, MAX_DETAIL_CHECKPOINTS, MAX_RECENT_EVENTS,
    MAX_SESSION_TASKS, TaskRow, active_tasks, get_task, insert_task, recent_task_events,
    stage_distribution, status_distribution, task_artifacts, task_checkpoints, tasks_of_session,
    update_task_status,
};
pub use tool_exec::{
    MAX_RECOVERED, RecoveredExec, RecoveryReport, ToolExecRow, UNCERTAIN_NEXT_ACTION, load,
    mark_running, record_intent, record_result, recover_uncertain,
};
pub use turn::{AppendTurnReport, TurnEventDraft, TurnMessageDraft, append_turn};
pub use usage::{
    MAX_USAGE_ROWS, ModelUsage, ToolUsage, TurnUsage, UsageTotals, load_model_usage,
    load_tool_usage, load_turn_usage, load_usage_totals,
};
pub use usage_anchor::{ANCHOR_SCOPE, MAX_IDENTIFIER_CHARS, UsageAnchor, load_anchor, save_anchor};

pub use wal::{
    CheckpointReason, CheckpointReport, EffectiveWalSettings, WalPolicy, apply_wal_policy,
    run_checkpoint, should_checkpoint_on_idle,
};
pub use writer::{EventWriter, WriteOutcome, WriterConfig};
