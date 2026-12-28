//! # Agent turn 循环编排器（T207—T209、FR-718—723、ADR-044）
//!
//! 把 `llm.rs` 的单次模型调用升级为**多轮 turn 循环**：中止/预算检查 → 消息组装 →
//! 模型 step → 终止判定 →（工具执行回填为 P0-2 接线点，本模块按 FR-724 记录
//! `unknown` 并显式终止，T216 接线后替换）。
//!
//! 边界与取舍（承接 `llm.rs` 既有口径）：
//! - **同步、无线程**：turn 占用调用线程，不新增线程/异步运行时（NFR-216）；
//! - **有界**：迭代上限 [`MAX_TURN_ITERATIONS`]（FR-719，请求只可调低）、每步
//!   chunk/正文上限沿用 `llm.rs` 常量、事件与消息落表走 [`whcode_store::append_turn`]
//!   （同事务、超限拒绝，不静默丢）；
//! - **事实源**：turn 关键事件与 user/assistant/tool 消息轮次落 `events`/`messages`
//!   表（FR-722，payload 只带标识与计数）；信封 `events` 与落表事件**同名同 payload**
//!   （`EventKind` 稳定名，命名收敛）；每个事件批次恰好落表一次，不重放；
//! - **取消跨进程**：每轮迭代前与每个 chunk 前检查 `.cancel` 标记（FR-723，"下一
//!   chunk 边界生效"语义不变）；单会话至多一个活跃 turn（`turn-<session>.live` RAII）；
//! - **不伪造**：五种终止（model_finished/iteration_limit/cancelled/budget_exceeded/
//!   tool_not_wired）全部以 [`whcode_domain::EventKind::RuntimeTerminated`] 事件显式落表（FR-718）；
//!   截断/流中断按 `error` 终止并保留 `truncated`/`integrity_gaps` 证据（FR-208）。
//!
//! 模块拆分（006 SA-002 按面拆）：`controls`（投喂队列与开关）、`marker`（活跃标记与
//! 落表器）、`run`（入口与主循环）、`subagent`（子代理与目标验证）、`tools`（工具执行）；
//! 根文件保留常量与公开类型并重导出，公开路径 `whcode_app::turn::*` 不变。

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;
use whcode_domain::InputClientId;
use whcode_llm::Usage;

use crate::llm::LlmChunkView;

mod controls;
mod marker;
mod run;
mod subagent;
mod tools;

#[cfg(test)]
mod subagent_tests;
#[cfg(test)]
mod tests;

pub use controls::{STEER_QUEUE_CAPACITY, SteerHandle, TurnControls};
pub use run::{
    TurnObserver, TurnProgress, TurnSignal, run_turn, run_turn_with_approval,
    run_turn_with_progress,
};
pub use subagent::MAX_ATTEMPT_MESSAGE_CHARS;

pub(crate) use marker::*;
pub(crate) use subagent::*;
pub(crate) use tools::*;

/// turn 迭代硬上限（FR-719；请求可用 `iterations_limit` 调低，不可调高）。
pub const MAX_TURN_ITERATIONS: u32 = 16;
/// 默认上下文预算（token；FR-105 契约口径）。
pub const DEFAULT_TURN_BUDGET_TOKENS: usize = 128_000;
/// 活跃 turn 标记后缀（`turn-<session>.live`；FR-723）。
const TURN_LIVE_SUFFIX: &str = ".live";
/// 每 turn 子代理数量上限（BH"恰好 3"样例；ADR-052 §2.3）。
pub const MAX_SUBAGENTS_PER_TURN: u32 = 2;
/// spawn_subagent 工具稳定名（ADR-052 §2.1）。
pub const SPAWN_SUBAGENT_TOOL: &str = "spawn_subagent";

/// 每 turn 目标验证次数上限（ADR-122 §2.2/§2.8：防命令风暴，至多一次）。
pub const MAX_VERIFICATIONS_PER_TURN: u32 = 1;

/// 终止原因稳定名（FR-718／plan-p0-1 §2.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminationReason {
    /// 模型返回无工具调用（正常完成）。
    ModelFinished,
    /// 达到迭代上限。
    IterationLimit,
    /// 用户取消。
    Cancelled,
    /// 上下文预算超限。
    BudgetExceeded,
    /// 工具执行未接线（P0-1 过渡行为，FR-724；T216 接线后替换）。
    ToolNotWired,
    /// 供应商错误、截断或流完整性缺口（FR-208 证据随事件保留）。
    Error,
}

impl TerminationReason {
    /// 稳定名（事件 payload 与信封共用）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TerminationReason::ModelFinished => "model_finished",
            TerminationReason::IterationLimit => "iteration_limit",
            TerminationReason::Cancelled => "cancelled",
            TerminationReason::BudgetExceeded => "budget_exceeded",
            TerminationReason::ToolNotWired => "tool_not_wired",
            TerminationReason::Error => "error",
        }
    }
}

/// `llm turn` 的请求（`llm run` 字段 + turn 专属可调项）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRequest {
    /// 会话 ID（必须先存在）。
    pub session_id: String,
    /// 剖面名（用户显式选择）。
    pub provider: String,
    /// 提示词正文（本轮 user 消息；不进入事件）。
    pub prompt: String,
    /// 模型覆盖（`None` 用剖面值）。
    pub model: Option<String>,
    /// `max_tokens` 覆盖（`None` 用剖面值）。
    pub max_tokens: Option<u64>,
    /// 思考档位（T469／FR-839；`None` = 由协议层取模型默认档位）。
    pub thinking_level: Option<String>,
    /// 预置请求 ID（贯穿 turn 内全部模型 step；`None` 自动生成）。
    pub request_id: Option<String>,
    /// 迭代上限（只可调低 [`MAX_TURN_ITERATIONS`]）。
    pub iterations_limit: Option<u32>,
    /// 上下文预算（token；`None` 用 [`DEFAULT_TURN_BUDGET_TOKENS`]）。
    pub budget_tokens: Option<usize>,
    /// 工具执行的工作区根（ADR-048；`None` 时所有工具调用以结构化失败回填，
    /// turn 继续——前端未绑定工作区属装配缺口，显式暴露而非静默降级）。
    pub workspace_root: Option<PathBuf>,
    /// 嵌套深度（0 = 顶层 turn；子代理 = 父深度 + 1；ADR-052 §2.3 深度上限 1）。
    pub depth: u32,
    /// 可选的中途投喂队列（ADR-100）；`None` 时行为与引入前一致。
    pub steer: Option<SteerHandle>,
    /// Composer 附件（T463／ADR-128）：路径来源在应用层读取，内联来源已是字节；
    /// 空表示无附件（发送路径与引入附件前一致）。
    pub attachments: Vec<crate::attachments::AttachmentSpec>,
    /// 启动本轮输入的客户端安装身份（z.A.001／FR-810）。
    ///
    /// 由入口从命令信封原样透传并校验；`None` 表示输入未携带（不写默认值、
    /// 不由服务端按连接或地址代填）。只进入 `TurnStarted` 事件与 `events.client_id`，
    /// 不进入日志与错误消息。
    pub client_id: Option<InputClientId>,
    /// 工具搜索（ToolSearch＋DeferredToolCall，z.B.012／FR-810）：`false` 时全部工具
    /// 照旧进入请求，行为与引入前完全相同（与上游缺省 off 一致）。
    ///
    /// 开启后每步只发送常驻工具与已发现的延迟工具 schema，发现集合活在本 turn 内。
    /// 由各端显式打开（可见、可改、可撤销），不做隐式默认。
    pub tool_search: bool,
    /// 编辑替换的输入类型（z.A.001／FR-810；4.2.0 `editUserQuery.replacementKind`）。
    ///
    /// `Some` 表示本轮来自“编辑用户消息后的重发”（值＝替换意图）；普通发送为 `None`
    /// （不伪造编辑来源）。只进入 `TurnStarted` 载荷供投影 v7 承载，不进入日志与错误消息。
    pub replacement_kind: Option<crate::intent::ReplacementInputKind>,
}

/// turn 的结果（信封；`LlmRunOutcome` 的 turn 扩展，四端适配属 T210）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TurnOutcome {
    /// 信封 schema 版本。
    pub schema_version: u32,
    /// turn ID（会话内单调，从库内事件状态派生、不依赖时钟）。
    pub turn_id: String,
    /// 请求 ID（贯穿 turn 内全部模型 step）。
    pub request_id: String,
    /// 剖面名。
    pub provider: String,
    /// 线协议稳定标识。
    pub protocol: String,
    /// 实际使用的模型。
    pub model: String,
    /// 实际执行的模型 step 数。
    pub iterations: u32,
    /// 终止原因稳定名。
    pub termination_reason: String,
    /// 末轮 chunk 视图（只带计数）。
    pub chunks: Vec<LlmChunkView>,
    /// 末轮拼接正文。
    pub text: String,
    /// 末轮供应商终止原因。
    pub finish_reason: Option<String>,
    /// 末轮是否读到终结 chunk。
    pub completed: bool,
    /// 末轮是否因上限截断。
    pub truncated: bool,
    /// 末轮 chunk 序号不连续次数。
    pub integrity_gaps: u64,
    /// 末轮计量。
    pub usage: Option<Usage>,
    /// 有界事件序列（稳定名；与落表事件同名同 payload）。
    pub events: Vec<Value>,
    /// 传输只读快照（真实 Provider 提供）。
    pub transport: Option<whcode_llm::TransportSnapshot>,
    /// 父 turn 委派的子代理派发意图（ADR-111 §2.3 修订·子会话策略）。
    ///
    /// 父 turn 不再内联跑子 turn（ADR-052 同步嵌套已退役）：遇到 `spawn_subagent`
    /// 只登记一个意图（子 turn 写独立子会话 `subagent:<parent>:<id>`），由 serve 循环在
    /// turn 边界经 `dispatch_subagent_turn`（whcode-bin 原语）派发、在后续 turn 边界
    /// join 取结果落 orchestrator 终态。空 Vec＝本轮未委派子代理（既有零行为变化）。
    pub subagent_spawns: Vec<SubagentSpawn>,
}

/// 父 turn 委派子代理的派发意图（ADR-111 v2：父 turn 登记后立即返回，serve 循环在边界
/// 经子会话派发并 join；不在父 turn 线程内联跑子 turn，避免单写者事件序交错）。
///
/// 字段是从父 turn 上下文派生的、用于重建子 turn 请求的最小集；子会话 id 由
/// `subagent:<parent_request_id>:<subagent_id>` 派生（父侧 join 点据此找回产出，不另存列）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubagentSpawn {
    /// 父会话 id（子会话 id 派生 `subagent:<parent_session>:<id>`，ADR-111 §2.3 修订）。
    pub parent_session: String,
    /// 父 turn 的请求 ID（join 点据此把子代理结果关联回父会话）。
    pub parent_request_id: String,
    /// 父 turn 中 `spawn_subagent` 调用的工具调用 ID（join 点终态事件据此与
    /// `queued` 标记配对，面板按 `tool_call_id` 配对 Started/Finished，ADR-111 §2.1）。
    pub tool_call_id: String,
    /// 子代理稳定 id（父会话内单调；派生子会话 id 的尾段）。
    pub subagent_id: String,
    /// 子任务提示词（非空，已校验）。
    pub prompt: String,
    /// 继承自父 turn 的剖面名（子代理不另选剖面）。
    pub provider: String,
    /// 继承自父 turn 的工作区根（可空）。
    pub workspace_root: Option<String>,
    /// 子代理迭代上限（继承父 turn 或子任务显式指定）。
    pub iterations_limit: Option<u32>,
}
