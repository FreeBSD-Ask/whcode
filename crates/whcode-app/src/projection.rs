//! V4 会话投影（FR-810／ADR-105）：事件与消息 → 只读投影行。
//!
//! 前端只消费投影行，不从平铺消息重新推导 turn 边界、工具状态或结束状态。本模块
//! 是**只读**适配层：不写库、不复制上游 TypeScript 实现，投影规则以
//! `docs/v4-refactor/02-projection.md` 与 `docs/v4-refactor/10-protocol-spec.md` 的行为为准。
//!
//! 已覆盖：turn 头、用户输入、assistant 正文、工具调用（开始／结束合并）、交付物、
//! 压缩／回退／计划模式时间线标记。**未覆盖**（无对应事件，登记为缺口）：reasoning
//! 增量、hook 调用、子代理专用行；这些行在事件模型补齐前不得伪造。

use std::collections::{BTreeMap, VecDeque};
use std::sync::OnceLock;

use duckdb::Connection;
use serde::Serialize;
use serde_json::Value;
use whcode_domain::WhError;
use whcode_domain::event::InputClientId;
use whcode_store::query::{self, Direction, EventRow};

use crate::authz::{Actor, Policy};
use crate::llm::{ConversationEntry, MAX_CONVERSATION_TAIL, conversation_tail};

/// 投影快照的事件回扫上限（有界；与消息上限同量级）。
pub const MAX_PROJECTION_EVENTS: usize = 500;
/// 投影 schema 版本（字段变化时递增，前端按版本拒绝未知形态）。
///
/// v2：快照新增可缺席的 `latest_file_changes`（FR-831，additive；旧字段语义不变）。
/// v3：快照新增 `completed_activity_count`（T461，additive）。
/// v4：用户输入行新增 `can_edit`（T464，additive；规则见 `edit::can_edit_user_message`）。
/// v5：快照新增 `active_input_client_id`／`active_input_interrupted`（z.A.001／FR-810；
/// 强制四端同步：旧前端收到 v5 必须 `SchemaMismatch` 并重同步，不得静默缺席）。
/// v6：工具调用行新增 `output_text`（z.B.011，additive：展示面正文；双端常量同步）。
/// v7：用户输入行新增 `replacement_kind`（z.A.001／FR-810，additive：编辑重发的替换
/// 意图；普通发送缺席＝不是编辑来源）。
pub const PROJECTION_SCHEMA_VERSION: u32 = 7;
/// 增量保留窗（帧数；有界。base 早于窗口只能快照重同步——gap 语义由窗口定义）。
pub const MAX_PROJECTION_DELTAS: usize = 64;

/// 投影行（`kind` 为稳定标签；字段只含展示所需，不含工具参数与正文之外的载荷）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectionRow {
    /// turn 头：turn 边界与终态由事件裁决，不由 UI 推导。
    TurnHeader {
        /// 请求 ID（缺失时用 `turn-<seq>`）。
        turn_id: String,
        /// 来源（当前只有 `user_input`；后台结果／目标继续尚无事件）。
        origin: String,
        /// 状态：`running`／`completed_success`／`completed_interrupted`／`failed`。
        state: String,
        /// 开始时间（Unix 微秒）。
        started_ts_us: i64,
    },
    /// 用户输入。
    UserInput {
        /// 消息 ID（`MSG-<seq>`）。
        message_id: String,
        /// 正文。
        text: String,
        /// 时间（Unix 微秒）。
        ts_us: i64,
        /// 是否可编辑（最后一条用户输入且无进行中回合；T464／FR-834）。
        can_edit: bool,
        /// 编辑重发的替换意图（v7，z.A.001／FR-810；普通发送缺席＝不是编辑来源）。
        replacement_kind: Option<String>,
        /// 本轮发送附件的展示元数据（z.M.108；无附件为空数组）。
        attachments: Vec<Value>,
    },
    /// assistant 正文。
    AssistantText {
        /// 消息 ID。
        message_id: String,
        /// 正文。
        text: String,
        /// 状态：`complete`（历史读取时不区分流式）。
        state: String,
        /// 时间（Unix 微秒）。
        ts_us: i64,
    },
    /// 工具调用（Started 与 Finished 合并为一行）。
    ToolCall {
        /// 工具调用 ID。
        tool_call_id: String,
        /// 工具名。
        tool_name: String,
        /// 执行 ID（若有）。
        exec_id: Option<String>,
        /// 状态：`running`／`completed`／失败态字符串。
        state: String,
        /// 实测时长（毫秒）。
        duration_ms: Option<u64>,
        /// 结构化错误码（若有）。
        error_code: Option<String>,
        /// 展示面正文（v6，z.B.011／FR-727）：文本工具正文（有界＋脱敏）；ToolSearch
        /// 的结果文本含“已加载：…”清单，因此本字段同时承载发现结果的可视部分。
        output_text: Option<String>,
        /// 时间（Unix 微秒）。
        ts_us: i64,
    },
    /// 交付物登记。
    Artifact {
        /// 已存在文件路径（已由 app 层校验）。
        path: String,
        /// 时间（Unix 微秒）。
        ts_us: i64,
    },
    /// 会话目标（T447；最新一条 `GoalChanged` 即当前目标，单行展示）。
    Goal {
        /// 目标文本（有界，已由应用层钳制）。
        text: String,
        /// 状态：`active`／`paused`。
        status: String,
        /// 时间（Unix 微秒）。
        ts_us: i64,
        /// 最近验证状态（ADR-122：`running`／`passed`／`failed`；无验证为 `None`）。
        verify_state: Option<String>,
        /// 目标是否已据验证判定完成（末行 `passed=true` 且无进行中）。
        goal_complete: bool,
    },
    /// 时间线标记（压缩、回退、计划模式、失败尝试等）。
    TimelineMarker {
        /// 稳定标记名（事件 kind 的 snake_case）。
        marker: String,
        /// 可选说明（不含正文与凭据）。
        detail: Option<String>,
        /// 时间（Unix 微秒）。
        ts_us: i64,
    },
}

impl ProjectionRow {
    /// 行身份（增量 upsert／remove 的稳定键；与展示文案无关）。
    ///
    /// 身份规则对齐 4.2.0 基线的 rowId 口径：同一事实的更新（工具调用 Started→Finished、
    /// turn 状态变化）落在同一个 rowId 上，增量只发 upsert；行消失发 remove。
    #[must_use]
    pub fn row_id(&self) -> String {
        match self {
            Self::TurnHeader { turn_id, .. } => format!("turn:{turn_id}"),
            Self::UserInput { message_id, .. } | Self::AssistantText { message_id, .. } => {
                format!("msg:{message_id}")
            }
            Self::ToolCall { tool_call_id, .. } => format!("tool:{tool_call_id}"),
            Self::Goal { .. } => "goal".to_string(),
            Self::Artifact { path, ts_us } => format!("artifact:{path}:{ts_us}"),
            Self::TimelineMarker { marker, ts_us, .. } => format!("marker:{marker}:{ts_us}"),
        }
    }
}

/// 最近有文件修改的轮次摘要（FR-831）：轻量引用与摘要，不含文件内容或 patch。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TurnFileChanges {
    /// 轮次 ID（与 `TurnHeader` 的 `turn_id` 相同）。
    pub turn_id: String,
    /// 该轮实际写入的文件路径（规范路径去重、有界）。
    pub files: Vec<String>,
}

/// `latest_file_changes` 最多列出的文件数（有界；超出静默截断，计数由 `files.len()` 之外的
/// 调用方不承诺）。
pub const MAX_LATEST_FILE_CHANGES: usize = 32;

/// 文件写入类工具（只有它们的成功完成才产生文件修改）。
const FILE_WRITE_TOOLS: [&str; 2] = ["write_file", "edit_file"];

/// 投影快照：原子替换语义由调用方（Web WS／GUI）负责；本结构只承载一次读取结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectionSnapshot {
    /// 投影 schema 版本。
    pub schema_version: u32,
    /// 会话 ID。
    pub session_id: String,
    /// 日志代际（进程启动时生成；跨重启不恢复旧代际——旧 base 只能快照重同步）。
    pub epoch: String,
    /// 快照对应的 seq（本会话可见事件的最大序号；无事件为 0）。
    pub seq: u64,
    /// 投影行（按事件／消息序号升序）。
    pub rows: Vec<ProjectionRow>,
    /// 是否因上限截断（消息或事件任一达到上限）。
    pub truncated: bool,
    /// 最近有文件修改的轮次（additive、可缺席：旧快照缺字段即能力缺席，不伪造）。
    ///
    /// 只由成功完成的 `write_file`／`edit_file` 派生；`Bash` 等外部工具不统计，
    /// 不扫描 Git 工作区、不解析模型正文。迟到完成的旧轮不会抢占更新轮次。
    pub latest_file_changes: Option<TurnFileChanges>,
    /// 当前批次已结束的独立活动数（T461／FR-831）：只计成功完成的工具调用。
    ///
    /// 批次按 turn 归并；空轮不切换计数（最近一个有活动的轮次保留），失败与停止不计入，
    /// 拒绝的候选随失败回滚。计数不受预览条数限制（第 101 个成功同样发布）。
    pub completed_activity_count: usize,
    /// 启动最新未闭合 turn 的输入所携带的客户端安装身份（z.A.001／FR-810）。
    ///
    /// 只在存在未闭合 turn 且该 turn 的 `TurnStarted` 携带 `client_id` 时出现；
    /// turn 结束后缺席；多个未闭合 turn 只取最新（primaryTurn 口径）；不读取子代理
    /// 会话（子代理是独立会话，事件本就按会话过滤）。缺省为 `null`，不是缺键。
    pub active_input_client_id: Option<String>,
    /// 最新未闭合 turn 是否已被判定为中断残留（决策 7）。
    ///
    /// 事件日志本身不含进程存活信息，无法把“正在运行”与“崩溃残留”逐条区分；
    /// 因此只把**可证**的残留标为中断：同一会话至多一个活跃 turn（FR-723），
    /// 若最新未闭合 turn 之后又出现了新的 `TurnStarted`，它必然不可能仍在运行。
    /// 此时 `active_input_client_id` 保留原值但以本字段标注中断，恢复后的新 turn
    /// 会重新判定。无未闭合 turn 时为 `false`。
    pub active_input_interrupted: bool,
}

#[derive(Debug)]
struct TurnSpan {
    request_id: String,
    start_seq: i64,
    end_seq: Option<i64>,
    state: String,
    ts_us: i64,
    /// 启动该 turn 的输入携带的客户端身份（z.A.001；历史事件为 `None`）。
    client_id: Option<String>,
    /// 编辑重发的替换意图（v7，z.A.001；普通发送与历史事件为 `None`）。
    replacement_kind: Option<String>,
    /// 本轮发送附件的展示元数据（z.M.108；普通发送与历史事件为 `None`）。
    attachment_items: Option<Vec<Value>>,
}

#[derive(Debug)]
struct OrderedRow {
    order: i64,
    priority: u8,
    row: ProjectionRow,
}

fn message_seq(message_id: &str) -> Option<i64> {
    message_id.strip_prefix("MSG-")?.parse().ok()
}

fn payload(event: &EventRow) -> Value {
    serde_json::from_str(&event.payload_json).unwrap_or(Value::Null)
}

/// turn 头状态取值（封闭词表；未知终止原因一律 `unknown`，不把原始原因字符串
/// 透传成新状态——否则 UI 会面对无界状态集，“状态封闭”判据失效）。
pub const TURN_STATES: [&str; 5] = [
    "running",
    "completed_success",
    "completed_interrupted",
    "failed",
    "unknown",
];

fn turn_state(reason: Option<&str>) -> String {
    match reason {
        None => "running".to_string(),
        Some("model_finished") => "completed_success".to_string(),
        Some("error") => "failed".to_string(),
        Some(
            "cancel" | "cancelled" | "cancelled_by_user" | "budget" | "limit" | "max_iterations",
        ) => "completed_interrupted".to_string(),
        Some(_) => "unknown".to_string(),
    }
}

fn turn_spans(events: &[EventRow]) -> Vec<TurnSpan> {
    let mut spans: Vec<TurnSpan> = Vec::new();
    for event in events {
        match event.kind.as_str() {
            "TurnStarted" => spans.push(TurnSpan {
                request_id: event
                    .request_id
                    .clone()
                    .unwrap_or_else(|| format!("turn-{}", event.seq)),
                start_seq: event.seq,
                end_seq: None,
                state: "running".to_string(),
                ts_us: event.ts_us,
                // 0 信任：库内值可能来自外部夹具或旧版本；非法值按缺席处理，
                // 不把未校验的客户端身份透传给前端。
                client_id: event
                    .client_id
                    .clone()
                    .filter(|client_id| InputClientId::parse(client_id).is_ok()),
                // 0 信任：替换类型只认闭集内的稳定字符串；未知值按缺席（不是编辑来源）。
                replacement_kind: payload(event)
                    .get("replacementKind")
                    .and_then(Value::as_str)
                    .filter(|kind| crate::intent::ReplacementInputKind::parse(kind).is_some())
                    .map(str::to_string),
                // 0 信任：附件元数据只接受对象数组（name/kind 字符串）；非法值按缺席。
                attachment_items: payload(event)
                    .get("attachment_items")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter(|item| {
                                item.get("name").is_some_and(Value::is_string)
                                    && item.get("kind").is_some_and(Value::is_string)
                            })
                            .cloned()
                            .collect()
                    })
                    .filter(|items: &Vec<Value>| !items.is_empty()),
            }),
            "TurnFinished" => {
                let reason = payload(event)
                    .get("termination_reason")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let request_id = event.request_id.clone().unwrap_or_default();
                let index = spans
                    .iter()
                    .rposition(|span| span.end_seq.is_none() && span.request_id == request_id)
                    .or_else(|| spans.iter().rposition(|span| span.end_seq.is_none()));
                if let Some(index) = index {
                    let span = &mut spans[index];
                    span.end_seq = Some(event.seq);
                    span.state = turn_state(reason.as_deref());
                }
            }
            _ => {}
        }
    }
    // 决策 7：可证的中断残留。单会话至多一个活跃 turn（FR-723），因此除最新
    // `TurnStarted` 外的未闭合 span 不可能仍在运行——标为中断，不再显示为运行中。
    // 最新未闭合 span 保持 running：事件日志无法区分它与崩溃残留，宁可如实“运行中”
    // 也不把活跃 turn 误标为中断（那会放开中途编辑）。
    let latest_start = spans.iter().map(|span| span.start_seq).max();
    for span in &mut spans {
        if span.end_seq.is_none() && Some(span.start_seq) < latest_start {
            span.state = "completed_interrupted".to_string();
        }
    }
    spans
}

/// 最新未闭合 turn 的客户端身份与中断标记（z.A.001／FR-810；决策 7）。
///
/// 多未闭合 turn 只取最新；turn 结束后缺席。`interrupted` 只在最新未闭合 span
/// 之后还有更新的 span 时为真（见 [`ProjectionSnapshot::active_input_interrupted`]）。
fn active_input(spans: &[TurnSpan]) -> (Option<String>, bool) {
    let Some(latest) = spans.iter().rev().find(|span| span.end_seq.is_none()) else {
        return (None, false);
    };
    let interrupted = spans.iter().any(|span| span.start_seq > latest.start_seq);
    (latest.client_id.clone(), interrupted)
}

/// 最近有文件修改的轮次（FR-831）：只认成功完成的 `write_file`／`edit_file`。
///
/// 轮次按事件顺序归并；迟到完成的旧轮只更新自己的条目，不会抢占更新轮次的选择。
fn latest_file_changes(events: &[EventRow]) -> Option<TurnFileChanges> {
    let mut current_turn: Option<String> = None;
    let mut turn_order: Vec<String> = Vec::new();
    let mut pending: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut per_turn: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for event in events {
        let value = payload(event);
        match event.kind.as_str() {
            "TurnStarted" => {
                let turn = event
                    .request_id
                    .clone()
                    .unwrap_or_else(|| format!("turn-{}", event.seq));
                if !turn_order.contains(&turn) {
                    turn_order.push(turn.clone());
                }
                current_turn = Some(turn);
            }
            "ToolCallStarted" => {
                let tool = value.get("tool_name").and_then(Value::as_str).unwrap_or("");
                let Some(turn) = current_turn.clone() else {
                    continue;
                };
                if !FILE_WRITE_TOOLS.contains(&tool) {
                    continue;
                }
                let path = value
                    .get("arguments")
                    .and_then(|arguments| arguments.get("path"))
                    .and_then(Value::as_str)
                    .or_else(|| value.get("path").and_then(Value::as_str));
                let Some(path) = path else {
                    continue;
                };
                let id = event
                    .tool_call_id
                    .clone()
                    .or_else(|| {
                        value
                            .get("tool_call_id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| format!("tool-{}", event.seq));
                pending.insert(id, (turn, path.to_string()));
            }
            "ToolCallFinished" => {
                let id = event.tool_call_id.clone().or_else(|| {
                    value
                        .get("tool_call_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                let Some(id) = id else {
                    continue;
                };
                let Some((turn, path)) = pending.remove(&id) else {
                    continue;
                };
                let failed = value.get("error_code").is_some()
                    || value.get("state").and_then(Value::as_str) == Some("failed");
                if failed {
                    continue;
                }
                per_turn.entry(turn).or_default().push(path);
            }
            _ => {}
        }
    }
    // 按轮次开始顺序取最近一个有修改的轮次：迟到完成的旧轮不抢占新轮。
    let (turn_id, mut files) = turn_order
        .iter()
        .rev()
        .find_map(|turn| per_turn.remove(turn).map(|files| (turn.clone(), files)))?;
    let mut seen = std::collections::BTreeSet::new();
    files.retain(|file| seen.insert(file.clone()));
    files.truncate(MAX_LATEST_FILE_CHANGES);
    Some(TurnFileChanges { turn_id, files })
}

/// 当前批次已结束的独立活动数（T461／FR-831）：只计成功完成的工具调用。
///
/// 空轮保留最近一个有活动的轮次；失败／超时／停止不计入（拒绝的候选随失败回滚）；
/// 计数不受预览条数限制。
fn completed_activity_count(events: &[EventRow]) -> usize {
    let mut current_turn: Option<String> = None;
    let mut turn_order: Vec<String> = Vec::new();
    let mut active: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut succeeded: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        let value = payload(event);
        match event.kind.as_str() {
            "TurnStarted" => {
                let turn = event
                    .request_id
                    .clone()
                    .unwrap_or_else(|| format!("turn-{}", event.seq));
                if !turn_order.contains(&turn) {
                    turn_order.push(turn.clone());
                }
                current_turn = Some(turn);
            }
            "ToolCallStarted" => {
                if let Some(turn) = current_turn.clone() {
                    active.insert(turn);
                }
            }
            "ToolCallFinished" => {
                let Some(turn) = current_turn.clone() else {
                    continue;
                };
                active.insert(turn.clone());
                let state = value.get("state").and_then(Value::as_str);
                let failed = value.get("error_code").is_some()
                    || matches!(state, Some("failed" | "timed_out" | "cancelled"));
                if !failed {
                    *succeeded.entry(turn).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    turn_order
        .iter()
        .rev()
        .find(|turn| active.contains(*turn))
        .map_or(0, |turn| succeeded.get(turn).copied().unwrap_or(0))
}

fn marker_detail(event: &EventRow) -> Option<String> {
    let value = payload(event);
    match event.kind.as_str() {
        "CompactionFinished" => {
            let applied = value.get("applied").and_then(Value::as_bool);
            let failure = value.get("failure_code").and_then(Value::as_str);
            match (applied, failure) {
                (Some(applied), _) => Some(format!("applied={applied}")),
                (None, Some(failure)) => Some(failure.to_string()),
                _ => None,
            }
        }
        "SessionRewound" => value
            .get("target_seq")
            .and_then(Value::as_i64)
            .map(|seq| format!("target_seq={seq}")),
        "PlanModeChanged" => value
            .get("active")
            .and_then(Value::as_bool)
            .map(|active| format!("active={active}")),
        "AssistantAttempt" => value
            .get("error_code")
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    }
}

/// 测试与旧调用口径的行构建（不含 v5 快照级派生，等价于“无客户端身份”时的一行式计算）。
///
/// 生产路径改为 `turn_spans_with_legacy` ＋ `build_rows_from_spans`，让行构建与
/// `active_input_*` 共用同一份 span 判据；本函数保留为测试入口，避免用例重复拼装 span。
#[cfg(test)]
fn build_rows(entries: &[ConversationEntry], events: &[EventRow]) -> Vec<ProjectionRow> {
    let spans = turn_spans_with_legacy(entries, events);
    build_rows_from_spans(entries, events, &spans)
}

/// turn span 集；无任何 turn 事件但已有消息时为旧会话补一个 `unknown` 头。
fn turn_spans_with_legacy(entries: &[ConversationEntry], events: &[EventRow]) -> Vec<TurnSpan> {
    let mut spans = turn_spans(events);
    if spans.is_empty()
        && let Some(first) = entries.first()
        && let Some(seq) = message_seq(&first.id)
    {
        spans.push(TurnSpan {
            request_id: format!("legacy-{seq}"),
            start_seq: seq,
            end_seq: None,
            state: "unknown".to_string(),
            ts_us: first.ts_us,
            client_id: None,
            replacement_kind: None,
            attachment_items: None,
        });
    }
    spans
}

fn build_rows_from_spans(
    entries: &[ConversationEntry],
    events: &[EventRow],
    spans: &[TurnSpan],
) -> Vec<ProjectionRow> {
    let mut ordered: Vec<OrderedRow> = Vec::new();
    for span in spans {
        ordered.push(OrderedRow {
            order: span.start_seq,
            priority: 0,
            row: ProjectionRow::TurnHeader {
                turn_id: span.request_id.clone(),
                origin: "user_input".to_string(),
                state: span.state.clone(),
                started_ts_us: span.ts_us,
            },
        });
    }

    for entry in entries {
        let Some(seq) = message_seq(&entry.id) else {
            continue;
        };
        let row = match entry.role.as_str() {
            "user" => ProjectionRow::UserInput {
                message_id: entry.id.clone(),
                text: entry.content.clone(),
                ts_us: entry.ts_us,
                // 由 build_rows 结束后统一标记（需要全体行与 turn 状态）。
                can_edit: false,
                replacement_kind: None,
                attachments: Vec::new(),
            },
            "assistant" => ProjectionRow::AssistantText {
                message_id: entry.id.clone(),
                text: entry.content.clone(),
                state: "complete".to_string(),
                ts_us: entry.ts_us,
            },
            _ => continue,
        };
        ordered.push(OrderedRow {
            order: seq,
            priority: 1,
            row,
        });
    }

    let mut tool_indexes: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    let mut latest_goal: Option<(i64, String, String, i64)> = None;
    // 目标验证状态（ADR-122）：最近一条验证的终态与是否有进行中迭代（事件驱动，无需 i18n）。
    let mut verify_state: Option<String> = None;
    let mut verify_running = false;
    for event in events {
        let value = payload(event);
        match event.kind.as_str() {
            "ToolCallStarted" => {
                let tool_call_id = event
                    .tool_call_id
                    .clone()
                    .or_else(|| {
                        value
                            .get("tool_call_id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| format!("tool-{}", event.seq));
                let tool_name = value
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                let index = ordered.len();
                tool_indexes.insert(tool_call_id.clone(), index);
                ordered.push(OrderedRow {
                    order: event.seq,
                    priority: 1,
                    row: ProjectionRow::ToolCall {
                        tool_call_id,
                        tool_name,
                        exec_id: value
                            .get("exec_id")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        state: "running".to_string(),
                        duration_ms: None,
                        error_code: None,
                        output_text: None,
                        ts_us: event.ts_us,
                    },
                });
            }
            "ToolCallFinished" => {
                let key = event.tool_call_id.clone().or_else(|| {
                    value
                        .get("tool_call_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                if let Some(index) = key.as_ref().and_then(|key| tool_indexes.get(key).copied())
                    && let ProjectionRow::ToolCall {
                        state,
                        duration_ms,
                        error_code,
                        output_text,
                        ..
                    } = &mut ordered[index].row
                {
                    *state = value
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or("completed")
                        .to_string();
                    *duration_ms = value.get("duration_ms").and_then(Value::as_u64);
                    *error_code = value
                        .get("error_code")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    *output_text = value
                        .get("output_text")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
            "DeliverablePresented" => {
                if let Some(paths) = value.get("paths").and_then(Value::as_array) {
                    for path in paths {
                        if let Some(path) = path.as_str() {
                            ordered.push(OrderedRow {
                                order: event.seq,
                                priority: 2,
                                row: ProjectionRow::Artifact {
                                    path: path.to_string(),
                                    ts_us: event.ts_us,
                                },
                            });
                        }
                    }
                }
            }
            "CompactionStarted" | "CompactionFinished" | "SessionRewound" | "PlanModeChanged"
            | "AssistantAttempt" | "RequestFailed" => ordered.push(OrderedRow {
                order: event.seq,
                priority: 2,
                row: ProjectionRow::TimelineMarker {
                    marker: event.kind.to_ascii_lowercase(),
                    detail: marker_detail(event),
                    ts_us: event.ts_us,
                },
            }),
            "GoalChanged" => {
                let value = payload(event);
                if let (Some(text), Some(status)) = (
                    value.get("text").and_then(Value::as_str),
                    value.get("status").and_then(Value::as_str),
                ) {
                    latest_goal =
                        Some((event.seq, text.to_string(), status.to_string(), event.ts_us));
                }
            }
            whcode_store::GOAL_VERIFICATION_STARTED => {
                verify_running = true;
                verify_state = Some("running".to_string());
            }
            whcode_store::GOAL_VERIFICATION_FINISHED => {
                verify_running = false;
                let passed = payload(event)
                    .get("passed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                verify_state = Some(if passed {
                    "passed".to_string()
                } else {
                    "failed".to_string()
                });
            }
            _ => {}
        }
    }
    if let Some((seq, text, status, ts_us)) = latest_goal {
        let goal_complete = !verify_running && verify_state.as_deref() == Some("passed");
        ordered.push(OrderedRow {
            order: seq,
            priority: 2,
            row: ProjectionRow::Goal {
                text,
                status,
                ts_us,
                verify_state,
                goal_complete,
            },
        });
    }

    ordered.sort_by_key(|item| (item.order, item.priority));
    let mut rows: Vec<ProjectionRow> = ordered.into_iter().map(|item| item.row).collect();
    attach_replacement_kinds(&mut rows, spans);
    attach_attachment_items(&mut rows, spans);
    mark_can_edit(&mut rows);
    rows
}

/// 把 `TurnStarted` 载荷的替换意图（v7，z.A.001）挂到该 turn 内第一条用户输入行：
/// 编辑重发产生的新消息即本轮用户消息，挂错会伪造编辑来源。
fn attach_replacement_kinds(rows: &mut [ProjectionRow], spans: &[TurnSpan]) {
    for span in spans {
        let Some(kind) = span.replacement_kind.as_deref() else {
            continue;
        };
        let end = span.end_seq.unwrap_or(i64::MAX);
        let mut target: Option<(i64, usize)> = None;
        for (index, row) in rows.iter().enumerate() {
            let ProjectionRow::UserInput { message_id, .. } = row else {
                continue;
            };
            let Some(seq) = message_seq(message_id) else {
                continue;
            };
            if seq <= span.start_seq || seq >= end {
                continue;
            }
            if target.is_none_or(|(best, _)| seq < best) {
                target = Some((seq, index));
            }
        }
        if let Some((_, index)) = target
            && let ProjectionRow::UserInput {
                replacement_kind, ..
            } = &mut rows[index]
        {
            *replacement_kind = Some(kind.to_string());
        }
    }
}

/// 把 `TurnStarted` 载荷的附件展示元数据（z.M.108）挂到该 turn 内第一条用户输入行。
/// 编辑重发产生的新消息即本轮用户消息，挂错会把上一轮的附件显示到本轮行上。
fn attach_attachment_items(rows: &mut [ProjectionRow], spans: &[TurnSpan]) {
    for span in spans {
        let Some(items) = span.attachment_items.as_ref() else {
            continue;
        };
        let end = span.end_seq.unwrap_or(i64::MAX);
        let mut target: Option<(i64, usize)> = None;
        for (index, row) in rows.iter().enumerate() {
            let ProjectionRow::UserInput { message_id, .. } = row else {
                continue;
            };
            let Some(seq) = message_seq(message_id) else {
                continue;
            };
            if seq <= span.start_seq || seq >= end {
                continue;
            }
            if target.is_none_or(|(best, _)| seq < best) {
                target = Some((seq, index));
            }
        }
        if let Some((_, index)) = target
            && let ProjectionRow::UserInput { attachments, .. } = &mut rows[index]
        {
            *attachments = items.clone();
        }
    }
}

/// 标记可编辑的用户输入（T464／FR-834）：最后一条用户输入且无进行中回合。
///
/// 裁决规则只来自 [`crate::edit::can_edit_user_message`]，投影不复制规则。
fn mark_can_edit(rows: &mut [ProjectionRow]) {
    let total_user = rows
        .iter()
        .filter(|row| matches!(row, ProjectionRow::UserInput { .. }))
        .count();
    let turn_running = rows
        .iter()
        .rev()
        .find_map(|row| match row {
            ProjectionRow::TurnHeader { state, .. } => Some(state == "running"),
            _ => None,
        })
        .unwrap_or(false);
    let mut ordinal = 0;
    for row in rows.iter_mut() {
        if let ProjectionRow::UserInput { can_edit, .. } = row {
            *can_edit = crate::edit::can_edit_user_message(ordinal, total_user, turn_running);
            ordinal += 1;
        }
    }
}

/// 日志代际（进程级）：不同进程启动得到不同 epoch；跨重启的旧 base 只能快照重同步。
///
/// 取值是启动时刻的纳秒时间戳（非随机、非秘密——epoch 只用于判定新旧，不承担安全职责）。
#[must_use]
pub fn process_epoch() -> &'static str {
    static EPOCH: OnceLock<String> = OnceLock::new();
    EPOCH.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        format!("ep-{nanos}")
    })
}

/// 构建一次投影快照（epoch 取进程级 [`process_epoch`]）。
///
/// 权限＝`SessionRead`（由 [`conversation_tail`] 判定）；会话不存在返回 `not_found`，
/// 存在但无消息返回空行（正确的空）。事件回扫有界，超出即 `truncated=true`。
///
/// # Errors
///
/// 权限不足、会话不存在、消息上限非法或数据库查询失败时返回 [`WhError`]。
pub fn projection_snapshot(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    max_messages: usize,
) -> Result<ProjectionSnapshot, WhError> {
    projection_snapshot_with_epoch(
        conn,
        policy,
        actor,
        session_id,
        max_messages,
        process_epoch(),
    )
}

/// 同 [`projection_snapshot`]，但显式指定 epoch（重同步判定测试用，避免依赖进程状态）。
///
/// # Errors
///
/// 同 [`projection_snapshot`]。
pub fn projection_snapshot_with_epoch(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    max_messages: usize,
    epoch: &str,
) -> Result<ProjectionSnapshot, WhError> {
    let max_messages = max_messages.clamp(1, MAX_CONVERSATION_TAIL);
    let messages = conversation_tail(conn, policy, actor, session_id, max_messages)?;
    let page = query::events_page(
        conn,
        session_id,
        Direction::Backward,
        None,
        MAX_PROJECTION_EVENTS,
    )?;
    let mut events = page.items;
    events.reverse();
    let seq = events
        .iter()
        .map(|event| u64::try_from(event.seq).unwrap_or(0))
        .max()
        .unwrap_or(0);
    let truncated = messages.len() >= max_messages || events.len() >= MAX_PROJECTION_EVENTS;
    // span 只计算一次：行构建与 activeInputClientId 派生共用同一份判据。
    let spans = turn_spans_with_legacy(&messages, &events);
    let (active_input_client_id, active_input_interrupted) = active_input(&spans);
    Ok(ProjectionSnapshot {
        schema_version: PROJECTION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        epoch: epoch.to_string(),
        seq,
        rows: build_rows_from_spans(&messages, &events, &spans),
        truncated,
        latest_file_changes: latest_file_changes(&events),
        completed_activity_count: completed_activity_count(&events),
        active_input_client_id,
        active_input_interrupted,
    })
}

// ── 快照／增量协议（T439：sync 层）────────────────────────────────────────

/// 增量操作（按行身份 upsert／remove；前端按键控插入，不重排既有行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DeltaOp {
    /// 新增或替换一行（同一 rowId 的更新落在原地）。
    Upsert {
        /// 行身份（`ProjectionRow::row_id`）。
        row_id: String,
        /// 行内容。
        row: ProjectionRow,
    },
    /// 删除一行（快照里不再出现该 rowId）。
    Removed {
        /// 行身份。
        row_id: String,
    },
}

/// 一帧增量：`from_seq`（不含）→ `to_seq`（含）的连续变更。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectionDelta {
    /// 日志代际（必须与订阅端当前 epoch 相同，否则触发快照重同步）。
    pub epoch: String,
    /// 起始 seq（客户端的已应用水位）。
    pub from_seq: u64,
    /// 目标 seq。
    pub to_seq: u64,
    /// 变更操作（有序；同一 rowId 至多出现一次）。
    pub ops: Vec<DeltaOp>,
    /// 快照级字段：本帧之后的最新未闭合 turn 客户端身份（空操作帧也承载变化）。
    pub active_input_client_id: Option<String>,
    /// 快照级字段：本帧之后的中断残留标记。
    pub active_input_interrupted: bool,
}

/// 重同步裁决（与投影 v6 的 resume／snapshot 二分对齐，矩阵 z.L.078）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResyncPlan {
    /// base 就是当前水位：无需传输（空 resume）。
    ResumeEmpty,
    /// base 在保留窗内：返回连续增量。
    Resume(Vec<ProjectionDelta>),
    /// 需要完整快照（无 base、epoch 变化、base 超前或超出保留窗）。
    Snapshot {
        /// 稳定原因码（`no_base`／`epoch_mismatch`／`base_ahead`／`window_exceeded`）。
        reason: &'static str,
    },
}

/// 服务端投影日志：当前快照 ＋ 有界增量保留窗（单线程所有权，供 WS 泵使用）。
///
/// `seq` 只在 `apply` 产生**实际变化**时递增；重复应用同一行集合不产生帧。
#[derive(Debug)]
pub struct ProjectionLog {
    session_id: String,
    epoch: String,
    seq: u64,
    rows: Vec<ProjectionRow>,
    deltas: VecDeque<ProjectionDelta>,
    truncated: bool,
    latest_file_changes: Option<TurnFileChanges>,
    completed_activity_count: usize,
    active_input_client_id: Option<String>,
    active_input_interrupted: bool,
}

impl ProjectionLog {
    /// 由一次快照建立日志。
    #[must_use]
    pub fn from_snapshot(snapshot: ProjectionSnapshot) -> Self {
        Self {
            session_id: snapshot.session_id,
            epoch: snapshot.epoch,
            seq: snapshot.seq,
            rows: snapshot.rows,
            deltas: VecDeque::new(),
            truncated: snapshot.truncated,
            latest_file_changes: snapshot.latest_file_changes,
            completed_activity_count: snapshot.completed_activity_count,
            active_input_client_id: snapshot.active_input_client_id,
            active_input_interrupted: snapshot.active_input_interrupted,
        }
    }

    /// 会话 ID。
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 当前 epoch。
    #[must_use]
    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// 当前水位。
    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// 当前行（只读）。
    #[must_use]
    pub fn rows(&self) -> &[ProjectionRow] {
        &self.rows
    }

    /// 转成可传输快照（原子替换口径：调用方整帧替换旧状态）。
    #[must_use]
    pub fn snapshot(&self) -> ProjectionSnapshot {
        ProjectionSnapshot {
            schema_version: PROJECTION_SCHEMA_VERSION,
            session_id: self.session_id.clone(),
            epoch: self.epoch.clone(),
            seq: self.seq,
            rows: self.rows.clone(),
            truncated: self.truncated,
            latest_file_changes: self.latest_file_changes.clone(),
            completed_activity_count: self.completed_activity_count,
            active_input_client_id: self.active_input_client_id.clone(),
            active_input_interrupted: self.active_input_interrupted,
        }
    }

    /// 应用一次新的行集合与快照级字段；有变化时产生一帧增量并推进 seq，无变化返回 `None`。
    ///
    /// 快照级字段（截断标志、`active_input_client_id`、`active_input_interrupted`）
    /// 变化时即使行集合不变也发帧（`ops` 为空），保证“有变化必有帧”。
    /// 保留窗满时丢弃最旧帧（`MAX_PROJECTION_DELTAS`）；老 base 因此自然落回快照。
    pub fn apply(
        &mut self,
        rows: Vec<ProjectionRow>,
        truncated: bool,
        active_input_client_id: Option<String>,
        active_input_interrupted: bool,
    ) -> Option<ProjectionDelta> {
        let old: BTreeMap<String, &ProjectionRow> =
            self.rows.iter().map(|row| (row.row_id(), row)).collect();
        let new: BTreeMap<String, &ProjectionRow> =
            rows.iter().map(|row| (row.row_id(), row)).collect();
        if old == new
            && truncated == self.truncated
            && active_input_client_id == self.active_input_client_id
            && active_input_interrupted == self.active_input_interrupted
        {
            return None;
        }
        let mut ops: Vec<DeltaOp> = Vec::new();
        for (row_id, row) in &new {
            if old.get(row_id) != Some(row) {
                ops.push(DeltaOp::Upsert {
                    row_id: row_id.clone(),
                    row: (*row).clone(),
                });
            }
        }
        for row_id in old.keys() {
            if !new.contains_key(row_id) {
                ops.push(DeltaOp::Removed {
                    row_id: row_id.clone(),
                });
            }
        }
        // 行集合与快照级字段都未变时不发帧（上面已判）；快照级字段变化以空操作帧传达，
        // 避免调用方把“无帧”误解为“未变化”。
        let from_seq = self.seq;
        self.seq = self.seq.saturating_add(1);
        let delta = ProjectionDelta {
            epoch: self.epoch.clone(),
            from_seq,
            to_seq: self.seq,
            ops,
            active_input_client_id: active_input_client_id.clone(),
            active_input_interrupted,
        };
        self.rows = rows;
        self.truncated = truncated;
        self.active_input_client_id = active_input_client_id;
        self.active_input_interrupted = active_input_interrupted;
        self.deltas.push_back(delta.clone());
        while self.deltas.len() > MAX_PROJECTION_DELTAS {
            self.deltas.pop_front();
        }
        Some(delta)
    }

    /// 重同步裁决：base 为 `(epoch, seq)`；`None` 表示客户端无 base。
    #[must_use]
    pub fn resync(&self, base: Option<(&str, u64)>) -> ResyncPlan {
        let Some((epoch, seq)) = base else {
            return ResyncPlan::Snapshot { reason: "no_base" };
        };
        if epoch != self.epoch {
            return ResyncPlan::Snapshot {
                reason: "epoch_mismatch",
            };
        }
        // base 超越服务端水位：不信任（客户端可能来自别的实例或稍后被回退）。
        if seq > self.seq {
            return ResyncPlan::Snapshot {
                reason: "base_ahead",
            };
        }
        if seq == self.seq {
            return ResyncPlan::ResumeEmpty;
        }
        // 保留窗是否覆盖 (seq, self.seq]：第一帧的 from_seq 必须 ≤ base。
        let covered = self
            .deltas
            .front()
            .is_some_and(|first| first.from_seq <= seq);
        if !covered {
            return ResyncPlan::Snapshot {
                reason: "window_exceeded",
            };
        }
        let deltas: Vec<ProjectionDelta> = self
            .deltas
            .iter()
            .filter(|delta| delta.to_seq > seq)
            .cloned()
            .collect();
        // 连续性校验：首帧必须正好从 base 接上，后续逐帧相接；否则快照。
        let mut expected = seq;
        for delta in &deltas {
            if delta.from_seq != expected {
                return ResyncPlan::Snapshot {
                    reason: "window_exceeded",
                };
            }
            expected = delta.to_seq;
        }
        if expected != self.seq {
            return ResyncPlan::Snapshot {
                reason: "window_exceeded",
            };
        }
        ResyncPlan::Resume(deltas)
    }
}

/// 服务端投影缓存容量（会话数；有界。活跃会话通常 1—2 个，16 已覆盖并发编辑场景）。
pub const MAX_PROJECTION_SESSIONS: usize = 16;

/// 服务端投影缓存：按会话保留最近一次日志，供 WS 泵产出实时增量。
///
/// 单线程所有权（服务循环内使用），无锁、零新增线程；条数有界，超出淘汰最旧。
/// 同一会话的 `epoch` 变化（进程内不会发生，防御性处理）按新快照替换并不发增量。
#[derive(Debug, Default)]
pub struct ProjectionCache {
    entries: VecDeque<ProjectionLog>,
}

impl ProjectionCache {
    /// 空缓存。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 缓存条数（有界性测试）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 某会话的当前日志（只读）。
    #[must_use]
    pub fn get(&self, session: &str) -> Option<&ProjectionLog> {
        self.entries.iter().find(|log| log.session_id() == session)
    }

    /// 用最新快照更新缓存：已有同会话日志返回增量（无变化为 `None`），
    /// 新会话仅建立日志（客户端仍需先取快照，故不返回增量）。
    pub fn update(&mut self, snapshot: ProjectionSnapshot) -> Option<ProjectionDelta> {
        if let Some(index) = self
            .entries
            .iter()
            .position(|log| log.session_id() == snapshot.session_id)
        {
            let mut log = self.entries.remove(index).expect("刚定位的条目");
            let delta = if log.epoch() == snapshot.epoch {
                log.apply(
                    snapshot.rows,
                    snapshot.truncated,
                    snapshot.active_input_client_id,
                    snapshot.active_input_interrupted,
                )
            } else {
                log = ProjectionLog::from_snapshot(snapshot);
                None
            };
            self.entries.push_back(log);
            return delta;
        }
        self.entries
            .push_back(ProjectionLog::from_snapshot(snapshot));
        while self.entries.len() > MAX_PROJECTION_SESSIONS {
            self.entries.pop_front();
        }
        None
    }
}

/// 订阅端增量应用结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// 已应用（快照或增量）。
    Applied,
    /// 重复／迟到帧（to_seq ≤ 已应用水位）：丢弃，不覆盖新状态。
    Duplicate,
    /// 缺帧（from_seq 与已应用水位不相等）：必须重同步。
    Gap,
    /// epoch 变化：必须快照重同步。
    EpochMismatch,
    /// schema 版本不认识：拒绝（前向不兼容）。
    SchemaMismatch,
    /// 无 base 就收到增量：必须快照重同步。
    NoBase,
}

/// 订阅端投影 store（原子快照替换 ＋ 增量 reducer；UI 只读该状态）。
#[derive(Debug, Default)]
pub struct ProjectionStore {
    schema_version: u32,
    epoch: Option<String>,
    seq: Option<u64>,
    rows: Vec<ProjectionRow>,
    active_input_client_id: Option<String>,
    active_input_interrupted: bool,
}

impl ProjectionStore {
    /// 空 store（尚未收到快照）。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前行（只读；快照应用前为空）。
    #[must_use]
    pub fn rows(&self) -> &[ProjectionRow] {
        &self.rows
    }

    /// 当前最新未闭合 turn 的客户端身份（快照或已应用增量给出的值）。
    #[must_use]
    pub fn active_input_client_id(&self) -> Option<&str> {
        self.active_input_client_id.as_deref()
    }

    /// 当前最新未闭合 turn 是否中断残留。
    #[must_use]
    pub fn active_input_interrupted(&self) -> bool {
        self.active_input_interrupted
    }

    /// 当前水位 `(epoch, seq)`；无 base 时为 `None`。
    #[must_use]
    pub fn base(&self) -> Option<(&str, u64)> {
        match (&self.epoch, self.seq) {
            (Some(epoch), Some(seq)) => Some((epoch.as_str(), seq)),
            _ => None,
        }
    }

    /// 应用完整快照：版本不符拒绝；全部校验通过后一次性替换（原子替换口径）。
    pub fn apply_snapshot(&mut self, snapshot: &ProjectionSnapshot) -> ApplyOutcome {
        if snapshot.schema_version != PROJECTION_SCHEMA_VERSION {
            return ApplyOutcome::SchemaMismatch;
        }
        // 先构建再替换：中途失败不会留下半新半旧的行集。
        let rows = snapshot.rows.clone();
        self.schema_version = snapshot.schema_version;
        self.epoch = Some(snapshot.epoch.clone());
        self.seq = Some(snapshot.seq);
        self.rows = rows;
        self.active_input_client_id = snapshot.active_input_client_id.clone();
        self.active_input_interrupted = snapshot.active_input_interrupted;
        ApplyOutcome::Applied
    }

    /// 应用一帧增量：重复／迟到帧丢弃；gap／epoch 变化要求重同步。
    pub fn apply_delta(&mut self, delta: &ProjectionDelta) -> ApplyOutcome {
        let (Some(epoch), Some(seq)) = (self.epoch.as_deref(), self.seq) else {
            return ApplyOutcome::NoBase;
        };
        if delta.epoch != epoch {
            return ApplyOutcome::EpochMismatch;
        }
        // 迟到／重复帧：不覆盖新状态（判据“迟到帧不覆盖”）。
        if delta.to_seq <= seq {
            return ApplyOutcome::Duplicate;
        }
        if delta.from_seq != seq {
            return ApplyOutcome::Gap;
        }
        // 先构造结果再提交：任一操作不合法即整体不应用（不留半帧）。
        let mut rows = self.rows.clone();
        for op in &delta.ops {
            match op {
                DeltaOp::Upsert { row_id, row } => {
                    if row.row_id() != *row_id {
                        return ApplyOutcome::Gap;
                    }
                    match rows
                        .iter_mut()
                        .find(|existing| existing.row_id() == *row_id)
                    {
                        Some(existing) => *existing = row.clone(),
                        None => rows.push(row.clone()),
                    }
                }
                DeltaOp::Removed { row_id } => {
                    rows.retain(|existing| existing.row_id() != *row_id);
                }
            }
        }
        self.rows = rows;
        self.seq = Some(delta.to_seq);
        self.active_input_client_id = delta.active_input_client_id.clone();
        self.active_input_interrupted = delta.active_input_interrupted;
        ApplyOutcome::Applied
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    fn user(id: &str, text: &str) -> ProjectionRow {
        ProjectionRow::UserInput {
            message_id: id.to_string(),
            text: text.to_string(),
            ts_us: 1,
            can_edit: false,
            replacement_kind: None,
            attachments: Vec::new(),
        }
    }

    fn tool(id: &str, state: &str, duration: Option<u64>) -> ProjectionRow {
        ProjectionRow::ToolCall {
            tool_call_id: id.to_string(),
            tool_name: "read_file".to_string(),
            exec_id: None,
            state: state.to_string(),
            duration_ms: duration,
            error_code: None,
            output_text: None,
            ts_us: 2,
        }
    }

    fn snapshot(epoch: &str, seq: u64, rows: Vec<ProjectionRow>) -> ProjectionSnapshot {
        ProjectionSnapshot {
            schema_version: PROJECTION_SCHEMA_VERSION,
            session_id: "S-1".to_string(),
            epoch: epoch.to_string(),
            seq,
            rows,
            truncated: false,
            latest_file_changes: None,
            completed_activity_count: 0,
            active_input_client_id: None,
            active_input_interrupted: false,
        }
    }

    fn base_log(epoch: &str) -> ProjectionLog {
        ProjectionLog::from_snapshot(snapshot(epoch, 10, vec![user("MSG-1", "问题")]))
    }

    /// 行身份稳定：同一事实的更新共享 rowId，展示字段不影响身份。
    #[test]
    fn row_ids_are_stable_identity_keys() {
        assert_eq!(user("MSG-1", "a").row_id(), user("MSG-1", "b").row_id());
        assert_ne!(user("MSG-1", "a").row_id(), user("MSG-2", "a").row_id());
        assert_eq!(tool("TC-1", "running", None).row_id(), "tool:TC-1");
        assert_eq!(
            ProjectionRow::Artifact {
                path: "a.md".to_string(),
                ts_us: 5,
            }
            .row_id(),
            "artifact:a.md:5"
        );
    }

    /// 增量：只有实际变化才发帧；新增／更新／删除各产生正确操作。
    #[test]
    fn apply_emits_only_on_change_and_covers_upsert_remove() {
        let mut log = base_log("ep-1");
        assert_eq!(log.seq(), 10);
        assert!(
            log.apply(vec![user("MSG-1", "问题")], false, None, false)
                .is_none(),
            "无变化不得发帧"
        );
        let delta = log
            .apply(
                vec![user("MSG-1", "问题（改）"), tool("TC-1", "running", None)],
                false,
                None,
                false,
            )
            .expect("有变化必须发帧");
        assert_eq!(delta.from_seq, 10);
        assert_eq!(delta.to_seq, 11);
        assert_eq!(log.seq(), 11);
        assert_eq!(delta.ops.len(), 2, "更新＋新增各一条");
        assert!(
            delta
                .ops
                .iter()
                .any(|op| matches!(op, DeltaOp::Upsert { row_id, .. } if row_id == "msg:MSG-1"))
        );
        assert!(
            delta
                .ops
                .iter()
                .any(|op| matches!(op, DeltaOp::Upsert { row_id, .. } if row_id == "tool:TC-1"))
        );

        let removed = log
            .apply(vec![tool("TC-1", "completed", Some(9))], false, None, false)
            .expect("删除＋更新必须发帧");
        assert!(
            removed
                .ops
                .iter()
                .any(|op| matches!(op, DeltaOp::Removed { row_id } if row_id == "msg:MSG-1"))
        );
        assert!(
            removed
                .ops
                .iter()
                .any(|op| matches!(op, DeltaOp::Upsert { row_id, .. } if row_id == "tool:TC-1"))
        );
    }

    /// 重同步裁决：无 base／epoch 不同／base 超前都回快照；同水位为空 resume；
    /// 窗口内连续 resume；超出窗口快照。
    #[test]
    fn resync_decides_snapshot_or_resume() {
        let mut log = base_log("ep-1");
        assert_eq!(log.resync(None), ResyncPlan::Snapshot { reason: "no_base" });
        assert_eq!(
            log.resync(Some(("ep-other", 10))),
            ResyncPlan::Snapshot {
                reason: "epoch_mismatch"
            }
        );
        assert_eq!(
            log.resync(Some(("ep-1", 11))),
            ResyncPlan::Snapshot {
                reason: "base_ahead"
            },
            "客户端水位超前于服务端：不信任，必须快照"
        );
        assert_eq!(log.resync(Some(("ep-1", 10))), ResyncPlan::ResumeEmpty);

        for index in 0..3 {
            let _value = log.apply(
                vec![user("MSG-1", &format!("第 {index} 版"))],
                false,
                None,
                false,
            );
        }
        assert_eq!(log.seq(), 13);
        let plan = log.resync(Some(("ep-1", 11)));
        match plan {
            ResyncPlan::Resume(deltas) => {
                assert_eq!(deltas.len(), 2);
                assert_eq!(deltas[0].from_seq, 11);
                assert_eq!(deltas[0].to_seq, 12);
                assert_eq!(deltas[1].to_seq, 13);
            }
            other => panic!("窗口内必须 resume：{other:?}"),
        }

        // 超出保留窗：旧 base 只能快照。
        let mut log = base_log("ep-1");
        for index in 0..(MAX_PROJECTION_DELTAS + 2) {
            let _value = log.apply(
                vec![user("MSG-1", &format!("v{index}"))],
                false,
                None,
                false,
            );
        }
        assert_eq!(
            log.resync(Some(("ep-1", 10))),
            ResyncPlan::Snapshot {
                reason: "window_exceeded"
            }
        );
    }

    /// 订阅端：快照原子替换；增量连续应用；迟到帧不覆盖；gap／epoch 需重同步。
    #[test]
    fn store_applies_snapshot_and_rejects_late_or_gapped_frames() {
        let mut store = ProjectionStore::new();
        assert_eq!(
            store.apply_delta(&ProjectionDelta {
                epoch: "ep-1".to_string(),
                from_seq: 0,
                to_seq: 1,
                ops: vec![],
                active_input_client_id: None,
                active_input_interrupted: false,
            }),
            ApplyOutcome::NoBase,
            "无 base 的增量必须拒绝"
        );
        assert_eq!(
            store.apply_snapshot(&snapshot("ep-1", 10, vec![user("MSG-1", "a")])),
            ApplyOutcome::Applied
        );
        assert_eq!(store.base(), Some(("ep-1", 10)));

        // 正常增量：更新＋新增。
        let delta = ProjectionDelta {
            epoch: "ep-1".to_string(),
            from_seq: 10,
            to_seq: 11,
            ops: vec![
                DeltaOp::Upsert {
                    row_id: "msg:MSG-1".to_string(),
                    row: user("MSG-1", "b"),
                },
                DeltaOp::Upsert {
                    row_id: "tool:TC-1".to_string(),
                    row: tool("TC-1", "running", None),
                },
            ],
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        assert_eq!(store.apply_delta(&delta), ApplyOutcome::Applied);
        assert_eq!(store.base(), Some(("ep-1", 11)));
        assert_eq!(store.rows().len(), 2);

        // 迟到帧（to_seq ≤ 水位）：丢弃且不覆盖。
        let late = ProjectionDelta {
            epoch: "ep-1".to_string(),
            from_seq: 10,
            to_seq: 11,
            ops: vec![DeltaOp::Upsert {
                row_id: "msg:MSG-1".to_string(),
                row: user("MSG-1", "迟到旧值"),
            }],
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        assert_eq!(store.apply_delta(&late), ApplyOutcome::Duplicate);
        assert!(
            matches!(&store.rows()[0], ProjectionRow::UserInput { text, .. } if text == "b"),
            "迟到帧不得覆盖新状态"
        );

        // gap：from_seq 与水位不接 → 必须重同步。
        let gap = ProjectionDelta {
            epoch: "ep-1".to_string(),
            from_seq: 12,
            to_seq: 13,
            ops: vec![],
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        assert_eq!(store.apply_delta(&gap), ApplyOutcome::Gap);
        assert_eq!(store.base(), Some(("ep-1", 11)), "gap 不得推进水位");

        // epoch 变化 → 必须快照。
        let other_epoch = ProjectionDelta {
            epoch: "ep-2".to_string(),
            from_seq: 11,
            to_seq: 12,
            ops: vec![],
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        assert_eq!(store.apply_delta(&other_epoch), ApplyOutcome::EpochMismatch);

        // 未知 schema → 拒绝且不替换旧状态。
        let mut unknown = snapshot("ep-1", 20, vec![]);
        unknown.schema_version = PROJECTION_SCHEMA_VERSION + 1;
        assert_eq!(store.apply_snapshot(&unknown), ApplyOutcome::SchemaMismatch);
        assert_eq!(store.rows().len(), 2, "拒绝的快照不得清空既有行");

        // 快照原子替换。
        assert_eq!(
            store.apply_snapshot(&snapshot("ep-3", 30, vec![user("MSG-9", "新")])),
            ApplyOutcome::Applied
        );
        assert_eq!(store.base(), Some(("ep-3", 30)));
        assert_eq!(store.rows().len(), 1);
    }

    /// 服务端缓存：新会话只建日志不发增量；同会话变化产出增量；条数有界。
    #[test]
    fn cache_emits_deltas_for_known_sessions_and_stays_bounded() {
        let mut cache = ProjectionCache::new();
        assert!(cache.is_empty());
        assert!(
            cache
                .update(snapshot("ep-1", 5, vec![user("MSG-1", "a")]))
                .is_none(),
            "新会话不发增量（客户端先取快照）"
        );
        assert_eq!(cache.len(), 1);
        let delta = cache
            .update(snapshot("ep-1", 6, vec![user("MSG-1", "b")]))
            .expect("同会话变化必须产出增量");
        assert_eq!((delta.from_seq, delta.to_seq), (5, 6));
        assert_eq!(cache.get("S-1").map(ProjectionLog::seq), Some(6));
        assert!(
            cache
                .update(snapshot("ep-1", 6, vec![user("MSG-1", "b")]))
                .is_none(),
            "无变化不发增量"
        );

        for index in 0..(MAX_PROJECTION_SESSIONS + 3) {
            let mut snap = snapshot("ep-1", 1, vec![user("MSG-1", "x")]);
            snap.session_id = format!("S-{index}");
            cache.update(snap);
        }
        assert!(cache.len() <= MAX_PROJECTION_SESSIONS, "缓存必须有界");
    }

    /// §7-8：v5 快照往返；v4 客户端收到 v5 即 SchemaMismatch 且不清空既有状态。
    #[test]
    fn v5_snapshot_round_trips_active_input_fields_and_v4_is_rejected() {
        let mut snap = snapshot("ep-1", 10, vec![user("MSG-1", "a")]);
        snap.active_input_client_id = Some("web-1".to_string());
        snap.active_input_interrupted = true;
        let mut store = ProjectionStore::new();
        assert_eq!(store.apply_snapshot(&snap), ApplyOutcome::Applied);
        assert_eq!(store.active_input_client_id(), Some("web-1"));
        assert!(store.active_input_interrupted());

        // 旧前端（v4）收到 v5：显式拒绝，既有行与字段不得被清空。
        let mut old = snap.clone();
        old.schema_version = 4;
        old.rows = vec![user("MSG-9", "旧端不可见")];
        assert_eq!(
            store.apply_snapshot(&old),
            ApplyOutcome::SchemaMismatch,
            "版本不等一律拒绝"
        );
        assert_eq!(store.rows().len(), 1);
        assert_eq!(store.active_input_client_id(), Some("web-1"));

        // v5 快照经日志再取回：字段不丢。
        let log = ProjectionLog::from_snapshot(snap);
        let round_trip = log.snapshot();
        assert_eq!(round_trip.active_input_client_id.as_deref(), Some("web-1"));
        assert!(round_trip.active_input_interrupted);
    }

    /// 决策 6：快照级字段变化必须有帧（空操作帧），并通过增量到达订阅端。
    #[test]
    fn snapshot_level_change_always_emits_a_frame_and_applies() {
        let mut log = base_log("ep-1");
        let rows = log.rows().to_vec();
        assert!(
            log.apply(rows.clone(), false, None, false).is_none(),
            "无变化不得发帧"
        );
        let delta = log
            .apply(rows.clone(), false, Some("web-1".to_string()), false)
            .expect("client id 变化必须发帧");
        assert!(delta.ops.is_empty(), "快照级变化以空操作帧承载");
        assert_eq!(delta.active_input_client_id.as_deref(), Some("web-1"));

        let mut store = ProjectionStore::new();
        assert_eq!(
            store.apply_snapshot(&snapshot("ep-1", 10, rows.clone())),
            ApplyOutcome::Applied
        );
        assert_eq!(store.apply_delta(&delta), ApplyOutcome::Applied);
        assert_eq!(store.active_input_client_id(), Some("web-1"));
        assert!(!store.active_input_interrupted());

        let interrupted = log
            .apply(rows.clone(), false, Some("web-1".to_string()), true)
            .expect("中断标记变化必须发帧");
        assert!(interrupted.active_input_interrupted);
        let cleared = log.apply(rows, false, None, false).expect("清除也必须发帧");
        assert_eq!(cleared.active_input_client_id, None);
        assert!(!cleared.active_input_interrupted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, role: &str, content: &str, ts_us: i64) -> ConversationEntry {
        ConversationEntry {
            id: id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            ts_us,
        }
    }

    fn event(
        seq: i64,
        kind: &str,
        request_id: Option<&str>,
        tool_call_id: Option<&str>,
        payload: &str,
    ) -> EventRow {
        EventRow {
            seq,
            id: format!("E-{seq}"),
            session_id: Some("S-1".to_string()),
            task_id: None,
            request_id: request_id.map(str::to_string),
            tool_call_id: tool_call_id.map(str::to_string),
            client_id: None,
            kind: kind.to_string(),
            payload_json: payload.to_string(),
            ts_us: seq * 10,
            persistence_level: "critical".to_string(),
        }
    }

    fn event_with_client(
        seq: i64,
        kind: &str,
        request_id: &str,
        client_id: Option<&str>,
    ) -> EventRow {
        let mut row = event(seq, kind, Some(request_id), None, "{}");
        row.client_id = client_id.map(str::to_string);
        row
    }

    /// z.A.001／FR-810（v7）：编辑重发在 `TurnStarted` 载荷带替换意图时，挂到该轮第一条
    /// 用户输入行；普通发送与非法值缺席（不伪造编辑来源；非法值按 0 信任丢弃）。
    #[test]
    fn user_row_carries_replacement_kind_only_from_started_payload() {
        let entries = vec![
            entry("MSG-2", "user", "改过的输入", 20),
            entry("MSG-3", "assistant", "好", 30),
        ];
        let edited = build_rows(
            &entries,
            &[event(
                1,
                "TurnStarted",
                Some("r1"),
                None,
                r#"{"replacementKind":"sendText"}"#,
            )],
        );
        let kinds: Vec<Option<String>> = edited
            .iter()
            .filter_map(|row| match row {
                ProjectionRow::UserInput {
                    replacement_kind, ..
                } => Some(replacement_kind.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(kinds, vec![Some("sendText".to_string())]);

        for payload in ["{}", r#"{"replacementKind":"bogus"}"#] {
            let rows = build_rows(
                &entries,
                &[event(1, "TurnStarted", Some("r1"), None, payload)],
            );
            let found = rows
                .iter()
                .find(|row| matches!(row, ProjectionRow::UserInput { .. }));
            assert!(
                matches!(
                    found,
                    Some(ProjectionRow::UserInput {
                        replacement_kind: None,
                        ..
                    })
                ),
                "普通发送或非法值必须缺席：{payload}"
            );
        }
    }

    /// z.M.108／FR-833：已发送用户行承载本轮附件展示元数据（名称＋类型）；
    /// 普通发送与非法值（缺 kind）缺席（不伪造附件来源）。
    #[test]
    fn user_row_carries_attachment_items_only_from_started_payload() {
        let entries = vec![
            entry("MSG-2", "user", "带附件", 20),
            entry("MSG-3", "assistant", "好", 30),
        ];
        let rows = build_rows(
            &entries,
            &[event(
                1,
                "TurnStarted",
                Some("r1"),
                None,
                r#"{"attachment_items":[{"name":"a.png","kind":"image"},{"name":"b.pdf","kind":"pdf"}]}"#,
            )],
        );
        let found = rows
            .iter()
            .find(|row| matches!(row, ProjectionRow::UserInput { .. }))
            .expect("用户输入行");
        match found {
            ProjectionRow::UserInput { attachments, .. } => {
                assert_eq!(attachments.len(), 2);
                assert_eq!(attachments[0]["name"], "a.png");
                assert_eq!(attachments[0]["kind"], "image");
            }
            other => panic!("不是用户输入行：{other:?}"),
        }

        for payload in ["{}", r#"{"attachment_items":[{"name":"x"}]}"#] {
            let rows = build_rows(
                &entries,
                &[event(1, "TurnStarted", Some("r1"), None, payload)],
            );
            let found = rows
                .iter()
                .find(|row| matches!(row, ProjectionRow::UserInput { .. }));
            assert!(
                matches!(
                    found,
                    Some(ProjectionRow::UserInput {
                        attachments,
                        ..
                    }) if attachments.is_empty()
                ),
                "普通发送或非法值必须空：{payload}"
            );
        }
    }

    #[test]
    fn header_messages_tool_and_artifact_are_ordered() {
        let entries = vec![
            entry("MSG-2", "user", "你好", 20),
            entry("MSG-3", "assistant", "世界", 30),
        ];
        let events = vec![
            event(1, "TurnStarted", Some("r1"), None, "{}"),
            event(
                4,
                "ToolCallStarted",
                Some("r1"),
                Some("TC-1"),
                r#"{"tool_name":"read_file","exec_id":"TX-1"}"#,
            ),
            event(
                5,
                "ToolCallFinished",
                Some("r1"),
                Some("TC-1"),
                r#"{"state":"completed","duration_ms":12}"#,
            ),
            event(
                6,
                "DeliverablePresented",
                Some("r1"),
                None,
                r#"{"paths":["a.md"]}"#,
            ),
            event(
                10,
                "TurnFinished",
                Some("r1"),
                None,
                r#"{"termination_reason":"model_finished"}"#,
            ),
        ];
        let rows = build_rows(&entries, &events);
        assert!(matches!(rows[0], ProjectionRow::TurnHeader { .. }));
        assert!(matches!(rows[1], ProjectionRow::UserInput { .. }));
        assert!(matches!(rows[2], ProjectionRow::AssistantText { .. }));
        assert!(matches!(
            &rows[3],
            ProjectionRow::ToolCall {
                state,
                duration_ms: Some(12),
                ..
            } if state == "completed"
        ));
        assert!(matches!(&rows[4], ProjectionRow::Artifact { path, .. } if path == "a.md"));
        assert!(matches!(
            &rows[0],
            ProjectionRow::TurnHeader { state, .. } if state == "completed_success"
        ));
    }

    /// v6（z.B.011／FR-727）：工具输出正文随 `ToolCallFinished` 进入投影行；
    /// 无正文保持 `None`（正确的空），不伪造。
    #[test]
    fn tool_row_carries_output_text() {
        let events = vec![
            event(
                1,
                "ToolCallStarted",
                Some("r1"),
                Some("TC-1"),
                r#"{"tool_name":"read_file","exec_id":"TX-1"}"#,
            ),
            event(
                2,
                "ToolCallFinished",
                Some("r1"),
                Some("TC-1"),
                r#"{"state":"completed","output_text":"line one\nline two"}"#,
            ),
        ];
        let rows = build_rows(&[], &events);
        let output = rows
            .iter()
            .find_map(|row| match row {
                ProjectionRow::ToolCall { output_text, .. } => Some(output_text.clone()),
                _ => None,
            })
            .expect("工具行");
        assert_eq!(output.as_deref(), Some("line one\nline two"));

        // 无 output_text：保持 None（不把缺失当空串，也不伪造）。
        let events = vec![
            event(
                1,
                "ToolCallStarted",
                Some("r1"),
                Some("TC-2"),
                r#"{"tool_name":"read_file"}"#,
            ),
            event(
                2,
                "ToolCallFinished",
                Some("r1"),
                Some("TC-2"),
                r#"{"state":"completed"}"#,
            ),
        ];
        let rows = build_rows(&[], &events);
        let output = rows
            .iter()
            .find_map(|row| match row {
                ProjectionRow::ToolCall { output_text, .. } => Some(output_text.clone()),
                _ => None,
            })
            .expect("工具行");
        assert!(output.is_none(), "缺正文必须是 None");
    }

    #[test]
    fn open_turn_stays_running() {
        let entries = vec![entry("MSG-2", "user", "问题", 20)];
        let events = vec![event(1, "TurnStarted", Some("r1"), None, "{}")];
        let rows = build_rows(&entries, &events);
        assert!(matches!(
            &rows[0],
            ProjectionRow::TurnHeader { state, .. } if state == "running"
        ));
    }

    /// T464／FR-834：只有最后一条用户输入可编辑；进行中的回合全部不可编辑。
    #[test]
    fn can_edit_marks_only_last_user_input_without_running_turn() {
        let entries = vec![
            entry("MSG-1", "user", "第一问", 10),
            entry("MSG-2", "assistant", "答", 15),
            entry("MSG-3", "user", "第二问", 20),
        ];
        let flags = |rows: &[ProjectionRow]| -> Vec<bool> {
            rows.iter()
                .filter_map(|row| match row {
                    ProjectionRow::UserInput { can_edit, .. } => Some(*can_edit),
                    _ => None,
                })
                .collect()
        };
        let finished = vec![
            event(1, "TurnStarted", Some("r1"), None, "{}"),
            event(
                5,
                "TurnFinished",
                Some("r1"),
                None,
                r#"{"termination_reason":"model_finished"}"#,
            ),
        ];
        let rows = build_rows(&entries, &finished);
        assert_eq!(flags(&rows), vec![false, true], "只有最后一条可编辑");

        let running = vec![event(1, "TurnStarted", Some("r1"), None, "{}")];
        let rows = build_rows(&entries, &running);
        assert_eq!(flags(&rows), vec![false, false], "进行中回合不可编辑");
    }

    #[test]
    fn turn_state_maps_termination_reason() {
        assert_eq!(turn_state(Some("model_finished")), "completed_success");
        assert_eq!(turn_state(Some("cancel")), "completed_interrupted");
        assert_eq!(turn_state(Some("error")), "failed");
        assert_eq!(turn_state(None), "running");
        // 状态封闭：未知终止原因不得透传成新状态。
        assert_eq!(turn_state(Some("provider_quirk")), "unknown");
        for reason in [
            None,
            Some("model_finished"),
            Some("cancel"),
            Some("error"),
            Some("budget"),
            Some("provider_quirk"),
        ] {
            let state = turn_state(reason);
            assert!(
                TURN_STATES.contains(&state.as_str()),
                "{reason:?} 产出词表外状态 {state}"
            );
        }
    }

    /// T447：GoalChanged 只暴露最新目标为单行；多次变更不产生多行。
    #[test]
    fn goal_changed_surfaces_latest_as_single_row() {
        let events = vec![
            event(
                1,
                "GoalChanged",
                Some("r1"),
                None,
                r#"{"text":"旧目标","status":"active"}"#,
            ),
            event(
                2,
                "GoalChanged",
                Some("r1"),
                None,
                r#"{"text":"新目标","status":"active"}"#,
            ),
        ];
        let rows = build_rows(&[], &events);
        let goals: Vec<&ProjectionRow> = rows
            .iter()
            .filter(|row| matches!(row, ProjectionRow::Goal { .. }))
            .collect();
        assert_eq!(goals.len(), 1, "目标只暴露最新一行");
        match goals[0] {
            ProjectionRow::Goal { text, status, .. } => {
                assert_eq!(text, "新目标");
                assert_eq!(status, "active");
            }
            other => panic!("应为 Goal：{other:?}"),
        }
        assert_eq!(goals[0].row_id(), "goal");
    }

    /// ADR-122：目标行据验证事件暴露最近验证状态与 goal_complete。
    #[test]
    fn goal_row_surfaces_verification_status() {
        let events = vec![
            event(
                1,
                "GoalChanged",
                Some("r1"),
                None,
                r#"{"text":"目标","status":"active"}"#,
            ),
            event(
                2,
                whcode_store::GOAL_VERIFICATION_STARTED,
                Some("r1"),
                None,
                r#"{"target_id":"s","iteration":1}"#,
            ),
            event(
                3,
                whcode_store::GOAL_VERIFICATION_FINISHED,
                Some("r1"),
                None,
                r#"{"target_id":"s","iteration":1,"state":"completed","passed":false}"#,
            ),
        ];
        let rows = build_rows(&[], &events);
        let goal = rows
            .iter()
            .find_map(|row| match row {
                ProjectionRow::Goal {
                    verify_state,
                    goal_complete,
                    ..
                } => Some((verify_state.clone(), *goal_complete)),
                _ => None,
            })
            .expect("目标行");
        assert_eq!(goal.0.as_deref(), Some("failed"), "未通过验证 -> failed");
        assert!(!goal.1, "未通过不得判定完成");

        // 再补一条通过的验证 -> passed + goal_complete。
        let mut events2 = events;
        events2.push(event(
            4,
            whcode_store::GOAL_VERIFICATION_STARTED,
            Some("r1"),
            None,
            r#"{"target_id":"s","iteration":2}"#,
        ));
        events2.push(event(
            5,
            whcode_store::GOAL_VERIFICATION_FINISHED,
            Some("r1"),
            None,
            r#"{"target_id":"s","iteration":2,"state":"completed","passed":true}"#,
        ));
        let rows2 = build_rows(&[], &events2);
        let goal2 = rows2
            .iter()
            .find_map(|row| match row {
                ProjectionRow::Goal {
                    verify_state,
                    goal_complete,
                    ..
                } => Some((verify_state.clone(), *goal_complete)),
                _ => None,
            })
            .expect("目标行");
        assert_eq!(goal2.0.as_deref(), Some("passed"));
        assert!(goal2.1, "末行通过即判定完成");
    }

    /// 负极性（Check 511 判据）：没有 TurnFinished 时，消息与中间事件不得让 turn
    /// 头变成 completed／failed——结束状态只能由结束事件裁决，不由 UI／消息推导。
    #[test]
    fn turn_outcome_requires_finish_event() {
        let entries = vec![entry("MSG-2", "assistant", "正文", 20)];
        let events = vec![
            event(1, "TurnStarted", Some("r1"), None, "{}"),
            event(
                3,
                "AssistantAttempt",
                Some("r1"),
                None,
                r#"{"error_code":null}"#,
            ),
            event(4, "StreamingChunk", Some("r1"), None, r#"{"n":1}"#),
        ];
        let rows = build_rows(&entries, &events);
        assert!(matches!(
            &rows[0],
            ProjectionRow::TurnHeader { state, .. } if state == "running"
        ));
    }

    /// T461／FR-831：活动计数只取最近一个仍有活动的轮次；新空轮不把计数清零，
    /// 失败／拒绝的候选随失败回滚（不计入）。
    #[test]
    fn completed_activity_count_counts_latest_active_turn_only() {
        let events = vec![
            event(1, "TurnStarted", Some("turn-a"), None, "{}"),
            event(2, "ToolCallStarted", Some("turn-a"), Some("t1"), "{}"),
            event(
                3,
                "ToolCallFinished",
                Some("turn-a"),
                Some("t1"),
                r#"{"state":"completed"}"#,
            ),
            event(4, "ToolCallStarted", Some("turn-a"), Some("t2"), "{}"),
            event(
                5,
                "ToolCallFinished",
                Some("turn-a"),
                Some("t2"),
                r#"{"state":"completed"}"#,
            ),
            event(6, "TurnStarted", Some("turn-b"), None, "{}"),
            event(7, "ToolCallStarted", Some("turn-b"), Some("t3"), "{}"),
            event(
                8,
                "ToolCallFinished",
                Some("turn-b"),
                Some("t3"),
                r#"{"state":"completed"}"#,
            ),
            event(
                9,
                "ToolCallFinished",
                Some("turn-b"),
                Some("t4"),
                r#"{"state":"failed","error_code":"denied"}"#,
            ),
            event(10, "TurnStarted", Some("turn-c"), None, "{}"),
        ];
        assert_eq!(
            completed_activity_count(&events),
            1,
            "新空轮保留上一批计数；失败与拒绝不计入"
        );
    }

    /// T461／FR-831：计数不受预览条数限制——第 101 个成功同样计入。
    #[test]
    fn completed_activity_count_is_not_capped_by_preview_window() {
        let mut events = vec![event(1, "TurnStarted", Some("turn-a"), None, "{}")];
        for index in 0..101 {
            let id = format!("t{index}");
            let started = 2 + index * 2;
            events.push(event(
                started,
                "ToolCallStarted",
                Some("turn-a"),
                Some(&id),
                "{}",
            ));
            events.push(event(
                started + 1,
                "ToolCallFinished",
                Some("turn-a"),
                Some(&id),
                r#"{"state":"completed"}"#,
            ));
        }
        assert_eq!(completed_activity_count(&events), 101);
    }

    #[test]
    fn message_seq_parses_only_msg_prefix() {
        assert_eq!(message_seq("MSG-42"), Some(42));
        assert_eq!(message_seq("msg-42"), None);
        assert_eq!(message_seq("MSG-x"), None);
    }

    #[test]
    fn marker_detail_does_not_include_payload_body() {
        let event = event(
            5,
            "AssistantAttempt",
            Some("r1"),
            None,
            r#"{"error_code":"provider_error","content":"secret"}"#,
        );
        assert_eq!(marker_detail(&event), Some("provider_error".to_string()));
    }

    #[test]
    fn legacy_session_without_events_gets_unknown_header() {
        let entries = vec![entry("MSG-7", "user", "旧会话", 70)];
        let rows = build_rows(&entries, &[]);
        assert!(matches!(
            &rows[0],
            ProjectionRow::TurnHeader { state, .. } if state == "unknown"
        ));
    }

    #[test]
    fn latest_file_changes_tracks_last_successful_write_turn() {
        let events = vec![
            event(1, "TurnStarted", Some("turn-a"), None, "{}"),
            event(
                2,
                "ToolCallStarted",
                Some("turn-a"),
                Some("call-1"),
                r#"{"tool_name":"write_file","arguments":{"path":"a.md"}}"#,
            ),
            event(
                3,
                "ToolCallFinished",
                Some("turn-a"),
                Some("call-1"),
                r#"{"state":"completed"}"#,
            ),
            event(4, "TurnStarted", Some("turn-b"), None, "{}"),
            event(
                5,
                "ToolCallStarted",
                Some("turn-b"),
                Some("call-2"),
                r#"{"tool_name":"edit_file","arguments":{"path":"b.md"}}"#,
            ),
            event(
                6,
                "ToolCallFinished",
                Some("turn-b"),
                Some("call-2"),
                r#"{"state":"completed"}"#,
            ),
        ];
        let latest = latest_file_changes(&events).expect("有修改轮次");
        assert_eq!(latest.turn_id, "turn-b");
        assert_eq!(latest.files, vec!["b.md".to_string()]);
    }

    #[test]
    fn latest_file_changes_ignores_failed_and_non_file_tools() {
        let events = vec![
            event(1, "TurnStarted", Some("turn-a"), None, "{}"),
            event(
                2,
                "ToolCallStarted",
                Some("turn-a"),
                Some("call-bash"),
                r#"{"tool_name":"shell","arguments":{"path":"x.sh"}}"#,
            ),
            event(
                3,
                "ToolCallFinished",
                Some("turn-a"),
                Some("call-bash"),
                "{}",
            ),
            event(
                4,
                "ToolCallStarted",
                Some("turn-a"),
                Some("call-write"),
                r#"{"tool_name":"write_file","arguments":{"path":"failed.md"}}"#,
            ),
            event(
                5,
                "ToolCallFinished",
                Some("turn-a"),
                Some("call-write"),
                r#"{"state":"failed","error_code":"io_error"}"#,
            ),
        ];
        assert_eq!(latest_file_changes(&events), None, "失败与非文件工具不统计");
    }

    #[test]
    fn latest_file_changes_keeps_newer_turn_when_older_turn_finishes_late() {
        let events = vec![
            event(1, "TurnStarted", Some("turn-a"), None, "{}"),
            event(
                2,
                "ToolCallStarted",
                Some("turn-a"),
                Some("call-old"),
                r#"{"tool_name":"write_file","arguments":{"path":"old.md"}}"#,
            ),
            event(3, "TurnStarted", Some("turn-b"), None, "{}"),
            event(
                4,
                "ToolCallStarted",
                Some("turn-b"),
                Some("call-new"),
                r#"{"tool_name":"write_file","arguments":{"path":"new.md"}}"#,
            ),
            event(
                5,
                "ToolCallFinished",
                Some("turn-b"),
                Some("call-new"),
                "{}",
            ),
            event(
                6,
                "ToolCallFinished",
                Some("turn-a"),
                Some("call-old"),
                "{}",
            ),
        ];
        let latest = latest_file_changes(&events).expect("有修改轮次");
        assert_eq!(latest.turn_id, "turn-b", "迟到旧轮不抢占新轮");
        assert_eq!(latest.files, vec!["new.md".to_string()]);
    }

    #[test]
    fn latest_file_changes_dedups_and_caps() {
        let mut events = vec![event(1, "TurnStarted", Some("turn-a"), None, "{}")];
        let mut seq = 2;
        for index in 0..MAX_LATEST_FILE_CHANGES + 3 {
            let id = format!("call-{index}");
            events.push(event(
                seq,
                "ToolCallStarted",
                Some("turn-a"),
                Some(&id),
                &format!(r#"{{"tool_name":"write_file","arguments":{{"path":"f{index}.md"}}}}"#),
            ));
            events.push(event(
                seq + 1,
                "ToolCallFinished",
                Some("turn-a"),
                Some(&id),
                "{}",
            ));
            seq += 2;
        }
        // 同一路径重复写入只保留一次。
        events.push(event(
            seq,
            "ToolCallStarted",
            Some("turn-a"),
            Some("call-dup"),
            r#"{"tool_name":"write_file","arguments":{"path":"f0.md"}}"#,
        ));
        events.push(event(
            seq + 1,
            "ToolCallFinished",
            Some("turn-a"),
            Some("call-dup"),
            "{}",
        ));
        let latest = latest_file_changes(&events).expect("有修改轮次");
        assert_eq!(latest.files.len(), MAX_LATEST_FILE_CHANGES, "有界");
        assert_eq!(latest.files[0], "f0.md");
        assert_eq!(
            latest.files.iter().filter(|file| *file == "f0.md").count(),
            1,
            "规范路径去重"
        );
    }

    // ── z.A.001／FR-810：activeInputClientId ─────────────────────────────

    /// §7-1／2／3：未闭合 turn 携带 clientId 时出现；结束后缺席；无 clientId 即缺席。
    #[test]
    fn active_input_client_id_follows_open_turn_and_disappears_on_finish() {
        let started = vec![event_with_client(1, "TurnStarted", "r1", Some("web-1"))];
        assert_eq!(
            active_input(&turn_spans(&started)),
            (Some("web-1".to_string()), false)
        );

        let mut finished = started;
        finished.push(event(
            2,
            "TurnFinished",
            Some("r1"),
            None,
            r#"{"termination_reason":"model_finished"}"#,
        ));
        assert_eq!(
            active_input(&turn_spans(&finished)),
            (None, false),
            "turn 结束后必须缺席"
        );

        let anonymous = vec![event(1, "TurnStarted", Some("r1"), None, "{}")];
        assert_eq!(
            active_input(&turn_spans(&anonymous)),
            (None, false),
            "输入未携带 clientId 时不得造假值"
        );
    }

    /// §7-4：旧会话没有任何 turn 事件（仅有消息的 legacy 头）时缺席。
    #[test]
    fn active_input_client_id_is_absent_for_legacy_session() {
        let entries = vec![entry("MSG-1", "user", "旧会话", 10)];
        let spans = turn_spans_with_legacy(&entries, &[]);
        assert_eq!(spans.len(), 1, "legacy 头仍在");
        assert_eq!(active_input(&spans), (None, false));
    }

    /// §7-5：多 turn 只取最新未闭合；旧 turn 完成不把旧 client 带回来。
    #[test]
    fn active_input_client_id_prefers_latest_open_turn() {
        let mut events = vec![
            event_with_client(1, "TurnStarted", "r1", Some("client-a")),
            event_with_client(3, "TurnStarted", "r2", Some("client-b")),
        ];
        assert_eq!(
            active_input(&turn_spans(&events)),
            (Some("client-b".to_string()), false),
            "多未闭合 turn 只取最新"
        );

        events.push(event(4, "TurnFinished", Some("r1"), None, "{}"));
        assert_eq!(
            active_input(&turn_spans(&events)),
            (Some("client-b".to_string()), false),
            "旧 turn 完成后不得把 A 带回来"
        );

        events.push(event(5, "TurnFinished", Some("r2"), None, "{}"));
        assert_eq!(active_input(&turn_spans(&events)), (None, false));
    }

    /// §7-6：迟到／乱序不张冠李戴——结束事件按 request_id 配对，先于开始的结束事件
    /// 不得关闭别的 span。
    #[test]
    fn late_finish_pairs_by_request_id_and_never_steals_newer_turn() {
        let events = vec![
            event(1, "TurnFinished", Some("r1"), None, "{}"),
            event_with_client(2, "TurnStarted", "r1", Some("client-a")),
        ];
        let spans = turn_spans(&events);
        assert_eq!(spans.len(), 1, "无对应开始的结束事件不制造 span");
        assert_eq!(spans[0].end_seq, None, "先到的结束事件不得关闭后到的开始");
        assert_eq!(active_input(&spans), (Some("client-a".to_string()), false));

        let events = vec![
            event_with_client(1, "TurnStarted", "r1", Some("client-a")),
            event_with_client(3, "TurnStarted", "r2", Some("client-b")),
            event(4, "TurnFinished", Some("r1"), None, "{}"),
        ];
        let spans = turn_spans(&events);
        assert_eq!(spans[1].end_seq, None, "迟到的 r1 结束不得关掉更新的 r2");
        assert_eq!(active_input(&spans), (Some("client-b".to_string()), false));
    }

    /// 决策 7：可证的中断残留显式 interrupted，client id 保留但标注中断。
    #[test]
    fn stale_unclosed_turn_is_interrupted_and_keeps_client_id() {
        let events = vec![
            event_with_client(1, "TurnStarted", "r1", Some("client-a")),
            event_with_client(3, "TurnStarted", "r2", Some("client-b")),
            event(
                5,
                "TurnFinished",
                Some("r2"),
                None,
                r#"{"termination_reason":"model_finished"}"#,
            ),
        ];
        let spans = turn_spans(&events);
        assert_eq!(
            spans[0].state, "completed_interrupted",
            "崩溃残留不得显示为仍在运行"
        );
        assert_eq!(
            active_input(&spans),
            (Some("client-a".to_string()), true),
            "client id 保留但标注中断"
        );
    }

    /// §7-7：非法 clientId 永远进不了投影（库内外部夹具值按缺席处理）。
    #[test]
    fn invalid_client_id_never_reaches_projection() {
        let mut too_long = event(1, "TurnStarted", Some("r1"), None, "{}");
        too_long.client_id = Some("a".repeat(whcode_domain::MAX_CLIENT_ID_LEN + 1));
        assert_eq!(active_input(&turn_spans(&[too_long])), (None, false));

        let mut bad_char = event(1, "TurnStarted", Some("r1"), None, "{}");
        bad_char.client_id = Some("bad id".to_string());
        assert_eq!(active_input(&turn_spans(&[bad_char])), (None, false));
    }
}
