//! # whcode-app
//!
//! 统一应用服务：命令处理、权限检查、用例编排与状态快照生成。
//!
//! 边界（ADR-003/005/018）：TUI、CUI、Web、SSH **只**经本层的命令／快照／事件访问
//! 状态，不得直接触库；本 crate 不依赖任何前端，且**不内嵌 SQL**——存储访问一律经
//! 存储访问一律经 `whcode-store` 的公共 API（ADR-018）。
//!
//! 已交付（M3，T060/T061/T065/T066）：
//! - [`context`]：上下文加载器契约（`items + next_cursor + consumed_budget +
//!   truncated_reason`，有界迭代，FR-105）与压缩摘要指针（压缩后原文仍可查，FR-107）；
//! - [`replay`]：按持久化游标的补拉与重连（FR-202/605）；
//! - [`events`]：事件导出（脱敏策略随导出注明，FR-205；CUI 复用——前端禁止触库）。
//!
//! 已交付（M2，T046—T052）：
//! - [`authz`]：能力模型与统一拒绝语义（`permission_denied`、不可重试，FR-604）；
//! - [`session`]：会话命令 new/list/show/rename/archive/delete（FR-101）与会话切换
//!   的有界加载（元数据 + 概览 + 有界尾部 + 游标，FR-102、V-101）；
//! - [`overview`]：任务总览——阶段分布、完成度、阻塞、活跃任务（FR-103，强一致）；
//! - [`task`]：任务详情五类信息（FR-104）与 retry/abort 状态机（FR-401/408）；
//! - [`snapshot`]：四端同源状态快照（FR-314；M2 未覆盖字段显式标注，见模块文档）；
//! - [`queue`]：有界队列与满载语义（T015，基础设施）。
//!
//! 已交付（T187，ADR-040）：
//! - [`cert`]：工作区证书库编排（初始化、保真刷新、CA 读取／写入／重置、自签证书生成、
//!   外部证书对校验、状态投影与变更审计）。
//!
//! SDD 门禁编排见模块文档与 `docs/matrices/`；能力清单由 [`surface`] 单一登记。

#![warn(missing_docs)]

pub mod approval;
pub mod approval_rules;
pub mod attachments;
pub mod authz;
pub mod automation;
pub mod calendar;
pub mod capabilities;
pub mod cert;
pub mod coherence;
pub mod commands;
pub mod compaction;
pub mod context;
pub mod data_directory;
pub mod deliverables;
pub mod device_face;
pub mod diff_fold;
pub mod edit;
pub mod error_banner;
pub mod events;
pub mod feedback;
pub mod findings;
pub mod fonts;
pub mod gates;
pub mod goal;
pub mod goal_verification;
pub mod greeting;
pub mod hooks;
pub mod input_client;
pub mod intent;
pub mod interventions;
pub mod layout;
pub mod llm;
pub mod maintenance;
pub mod media;
pub mod overview;
pub mod panels;
pub mod permission_mode;
pub mod plan;
pub mod preimage;
pub mod preview;
pub mod projection;
pub mod prompt_snapshot;
pub mod queue;
pub mod remote;
pub mod replay;
pub mod residency;
pub mod rewind;
pub mod runtime_mgmt;
pub mod search;
pub mod session;
pub mod share;
pub mod skills;
pub mod slash;
pub mod snapshot;
pub mod stage_role;
/// 会话级中途投喂队列注册表（z.A.002／FR-808，ADR-100）：turn 运行期间前端投喂的共享入口。
pub mod steer;
pub mod subagent_model;
pub mod subagents;
pub mod surface;
pub mod task;
pub mod terminal;
/// 思考档位展示投影（z.K.123／FR-839）：关闭类判定、词条键、阶梯进度与循环切换。
pub mod thought_level;
pub mod todo;
pub mod tool_call;
pub mod turn;
pub mod usage;
pub mod view_source;
pub mod views;
pub mod webhooks;
pub mod workflow;
pub mod workspace;
pub mod workspace_auth;
pub mod workspace_trust;
pub mod worktree;

pub use approval::{
    ApprovalAnswerer, ApprovalDecision, ApprovalGate, ApprovalPolicy, DEFAULT_APPROVAL_WAIT_MS,
    MAX_APPROVAL_TOOL_RULES, MAX_APPROVAL_WAIT_MS,
};
pub use authz::{Actor, Capability, DefaultPolicy, Policy, actor_with_all_capabilities, require};
pub use coherence::{CoherenceView, audit as audit_coherence, latest as latest_coherence};
pub use commands::{CommandExecutor, CommandOutcome, FrontendCommand, execute_command};
pub use context::{
    CONTEXT_PAGE_SIZE, ContextCompression, ContextItem, ContextWindow,
    DEFAULT_CONTEXT_BUDGET_TOKENS, REASON_BUDGET_EXHAUSTED, SummaryPointer, compress_context,
    load_context, load_summary_pointer,
};
pub use deliverables::{Deliverable, DeliverableView, list as list_deliverables};
pub use device_face::{
    DEFAULT_INSTALLED_DEVICE_COMPONENTS, DeviceCapability, DevicePermissions,
    installed_device_components,
};
pub use events::{EventContextState, EventDetail, EventsExport, events_export, show_event};
pub use feedback::{
    DiagnosticLine, FEEDBACK_KIND, FEEDBACK_SCHEMA_VERSION, FeedbackBundle, FeedbackExport,
    FeedbackInput, FeedbackModel, FeedbackPreview, MAX_FEEDBACK_BYTES, MAX_FEEDBACK_LINE_CHARS,
    MAX_FEEDBACK_LINES, UpdatePreference, is_token_count_key_name, redact_text,
};
pub use findings::{
    DEFAULT_FINDING_LIMIT, FindingDraft, list_finding_rows, move_finding, record_finding,
};
pub use gates::{ForceAdvance, TransitionContext, force_advance, request_transition};
pub use goal::{
    GoalView, MAX_GOAL_CHARS, ParsedGoal, current as current_goal,
    parse_command as parse_goal_command, resume as resume_goal, set as set_goal,
    set_verify_command, set_with_verify as set_goal_with_verify,
};
pub use goal_verification::{
    MAX_VERIFICATIONS, VerificationEntry, VerificationStatus, VerificationTimeline,
};
pub use hooks::{
    HookDefinition, HookEvent, HookRegistry, HookRunReport, HookSelection, MAX_HOOK_COMMAND_CHARS,
    MAX_HOOKS, MAX_HOOKS_CONFIG_BYTES, MAX_MATCHER_PATTERNS, WORKSPACE_HOOKS_FILE,
    load_workspace_hooks,
};
pub use interventions::{
    DEFAULT_INTERVENTION_LIMIT, InterventionDraft, conclude_intervention, list_intervention_rows,
    list_session_interventions, record_intervention,
};
pub use layout::{GuiLayout, load_gui_layout, normalize_widths, save_gui_layout};
pub use llm::{
    LlmCancelOutcome, LlmChunkView, LlmContext, LlmRunOutcome, LlmRunRequest, ModelOption,
    ProfileCatalogue, ProviderFactory, ProviderRegistry, cancel_dir_from_env, model_catalogue,
    profiles_path_from_env,
};
pub use maintenance::{
    PurgeCounts, PurgeCriteria, PurgePreview, PurgeProtection, PurgeResult, purge_execute,
    purge_preview,
};
pub use media::{
    AttachmentError, ImageKind, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_TOTAL_ATTACHMENT_BYTES,
    sniff_image, validate_attachments, validate_image, validate_workspace_path,
};
pub use overview::{TaskCard, TaskOverview, TaskPanel, task_overview, task_panel};
pub use permission_mode::{
    DEFAULT_PERMISSION_MODE, PermissionModeView, current as current_permission_mode,
    is_yolo as permission_mode_is_yolo, set as set_permission_mode,
};
pub use plan::{PlanView, current as current_plan, is_active as plan_is_active, set as set_plan};
pub use preimage::{
    MAX_PREIMAGE_LIST, PreimageCapture, capture as capture_preimage, list as list_preimages,
    preview as preview_preimage, restore as restore_preimage,
};
pub use queue::BoundedQueue;
pub use replay::{REPLAY_PAGE_LIMIT, ReplayPage, replay_since};
pub use residency::{ResidencyManager, ResidencyState, UnloadedSession, idle_unload_due};
pub use rewind::{RewindView, current as current_rewind, rewind as rewind_session};
pub use runtime_mgmt::{
    RuntimeEntry, RuntimeStatusView, disable as runtime_disable, enable as runtime_enable,
    install as runtime_install, inventory as runtime_inventory, status as runtime_status,
};
pub use search::{
    CONTENT_SEARCH_DEFAULT_LIMIT, ContentHit, ContentSearchQuery, search_session_content,
    search_session_content_ranked,
};
pub use workspace::FileChangeSummary;

pub use session::{
    LIST_SESSIONS_LIMIT, MAX_SESSION_SEARCH_CHARS, NewSession, SWITCH_TAIL_LIMIT,
    SessionDirectoryQuery, SessionEntry, SessionGroup, SessionSort, SessionView,
    clear_session_draft, delete_session, list_sessions, load_session_draft, new_session,
    preview_delete_session, rename_session, save_session_draft, session_directory,
    set_session_archived, set_session_pinned, set_session_read_state, show_session, switch_session,
};
pub use snapshot::{StateSnapshot, build_snapshot};
pub use stage_role::{StageRole, role_for};
pub use task::{
    CheckpointEntry, CheckpointView, TaskDetail, abort_task, checkpoint_view, retry_task,
    task_detail,
};
pub use todo::{TodoEntry, TodoView, counts_by_status, current as current_todos};
pub use views::{purge_counts_value, session_value, task_value};
pub use whcode_store::MAX_DRAFT_BYTES;
pub use workflow::{
    MAX_PROMPT_CHARS as MAX_WORKFLOW_PROMPT_CHARS, MAX_READY_BATCH, MAX_STEPS, StepState,
    WorkflowRun, WorkflowStep,
};
// 会话行类型（门面 `CommandOutcome::Session` 的载荷；前端据此渲染，无需依赖 store）。
pub use whcode_store::SessionRow;
