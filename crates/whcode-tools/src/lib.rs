//! # whcode-tools（ADR-048：P0-2 工具系统）
//!
//! 工具注册表、输入校验、工作区路径绑定与内建工具（六件套＋`apply_patch`；
//! FR-725—726、FR-729、REC-003 增量二）。
//!
//! 分层边界（`test_layering`）：本 crate 只依赖 `whcode-domain`（叶子）；文件操作用
//! `std::fs`（无平台条件编译，平台差异归 `whcode-platform`）；**不做持久化**——
//! 工具执行的三步登记协议（prepared→running→终态 + `recover_uncertain`，§0.3-8 不承诺
//! exactly-once；FR-410 unknown 语义）由 `whcode-app` 经 `whcode-store` 公共 API 落库
//! （ADR-018：SQL 只在 store；登记接线属 T215）。
//!
//! 有界性（NFR-215）：[`MAX_TOOL_OUTPUT_BYTES`] 输出上限、读文件 1 MiB 上限
//! （[`builtins::MAX_READ_BYTES`]）、遍历目录数与结果条目上限；全部同步执行，不新增线程。

#![warn(missing_docs)]

pub mod builtins;
pub mod catalogue;
pub mod command_risk;
pub mod lsp;
pub mod patch;
pub mod paths;
pub mod plan;
pub mod present;
pub mod reachability;
pub mod registry;
pub mod shell;
pub mod skill;
pub mod subagent;
pub mod todo;
pub mod verify;

/// 工具输出正文上限（64 KiB；超限截断并显式标记，FR-728/R-05 对策）。
pub const MAX_TOOL_OUTPUT_BYTES: usize = 64 * 1024;

pub use builtins::{
    EDIT_FILE_TOOL, WRITE_FILE_TOOL, default_registry, registry_with_optional_tools,
    registry_with_shell, registry_with_shell_and_lsp, registry_with_turn_tools,
};
pub use command_risk::{
    CommandRisk, classify as classify_command_risk, describe as describe_command_risk,
};
pub use lsp::{
    DiagnosticView, LSP_DEFINITION_TOOL, LSP_DIAGNOSTICS_TOOL, LSP_HOVER_TOOL, LSP_REFERENCES_TOOL,
    LSP_TOOL_TIMEOUT_MS, LocationView, LspQueryExecutor, LspQueryKind, LspQueryOutcome,
    LspQueryRequest, LspQueryResult, LspTool,
};
pub use patch::{
    APPLY_PATCH_TOOL, ApplyPatch, FilePatch, Hunk, HunkLine, HunkLineKind, MAX_HUNK_DRIFT,
    MAX_PATCH_BYTES, parse_patch,
};
pub use paths::{ensure_within_workspace, resolve_in_workspace};
pub use plan::{
    MAX_PLAN_GUIDANCE_CHARS, PLAN_GUIDANCE, PLAN_MODE_EXIT_RULE, PLAN_MODE_TOOL,
    plan_active_from_arguments,
};
pub use present::{
    MAX_DELIVERABLE_PATH_CHARS, MAX_DELIVERABLES_PER_CALL, PRESENT_DELIVERABLES_TOOL,
    entries_from_arguments as deliverable_entries_from_arguments,
};
pub use reachability::{
    DEFAULT_SEARCH_RESULTS, DEFERRED_TOOL_CALL_NAME, DeferredCallRejection, DeferredToolCall,
    DeferredToolCallControl, ExternalTool, MAX_DEFERRED_INPUT_BYTES, MAX_REACHABILITY_TOOLS,
    MAX_SEARCH_RESULTS, ReachabilityEntry, ReachabilityKind, ReachabilityPolicy,
    ReachabilitySnapshot, TOOL_SEARCH_NAME, ToolSearchControl, ToolSearchHit, ToolSearchOutcome,
    ToolSearchQuery, deferred_call_parameters, parse_search_query, resolve_deferred_call,
    search_parameters, search_tools,
};
pub use registry::{
    DEFAULT_TOOL_TIMEOUT_MS, MAX_TOOL_TIMEOUT_MS, ParamType, SideEffectScope, Tool, ToolDescriptor,
    ToolOutput, ToolParameter, ToolRegistry, effective_deadline, validate_arguments,
};
pub use shell::{
    MAX_ALLOWED_COMMANDS, MAX_TASK_TAIL_BYTES, SHELL_MAX_SCRIPT_BYTES, SHELL_TOOL, Shell,
    ShellExecutor, ShellGovernance, ShellOutcome, ShellRequest, TASK_OUTPUT_TOOL, TASK_STOP_TOOL,
    TaskOutput, TaskSnapshot, TaskStatus, TaskStop, whitelist_allows,
};
pub use skill::{
    MAX_SKILL_BODY_BYTES, MAX_SKILL_NAME_CHARS, MAX_SKILL_REFERENCES, MAX_SKILLS, SKILL_TOOL,
    SkillCatalog, SkillDocument, SkillSummary, SkillTool,
};
pub use subagent::{SPAWN_SUBAGENT_TOOL, SpawnSubagent};
pub use todo::{MAX_TODO_CONTENT_CHARS, MAX_TODO_ITEMS, TODO_WRITE_TOOL, snapshot_from_arguments};
pub use verify::{VERIFY_GOAL_TOOL, VerifyGoal};
