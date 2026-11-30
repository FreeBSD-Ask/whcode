//! V4 会话投影（FR-810／ADR-105）：事件与消息 → 只读投影行。
//!
//! 前端只消费投影行，不从平铺消息重新推导 turn 边界、工具状态或结束状态。本模块
//! 是**只读**适配层：不写库、不复制 ZCode 的 TypeScript 实现，投影规则以
//! `docs/v4-refactor/02-projection.md` 与 `10-protocol-spec.md` 的行为为准。
//!
//! 已覆盖：turn 头、用户输入、assistant 正文、工具调用（开始／结束合并）、交付物、
//! 压缩／回退／计划模式时间线标记。**未覆盖**（无对应事件，登记为缺口）：reasoning
//! 增量、hook 调用、子代理专用行；这些行在事件模型补齐前不得伪造。

use duckdb::Connection;
use serde::Serialize;
use serde_json::Value;
use whcode_domain::WhError;
use whcode_store::query::{self, Direction, EventRow};

use crate::authz::{Actor, Policy};
use crate::llm::{ConversationEntry, MAX_CONVERSATION_TAIL, conversation_tail};

/// 投影快照的事件回扫上限（有界；与消息上限同量级）。
pub const MAX_PROJECTION_EVENTS: usize = 500;
/// 投影 schema 版本（字段变化时递增，前端按版本拒绝未知形态）。
pub const PROJECTION_SCHEMA_VERSION: u32 = 1;

/// 投影行（`kind` 为稳定标签；字段只含展示所需，不含工具参数与正文之外的载荷）。
#[derive(Debug, Clone, PartialEq, Serialize)]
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

/// 投影快照：原子替换语义由调用方（Web WS／GUI）负责；本结构只承载一次读取结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectionSnapshot {
    /// 投影 schema 版本。
    pub schema_version: u32,
    /// 会话 ID。
    pub session_id: String,
    /// 投影行（按事件／消息序号升序）。
    pub rows: Vec<ProjectionRow>,
    /// 是否因上限截断（消息或事件任一达到上限）。
    pub truncated: bool,
}

#[derive(Debug)]
struct TurnSpan {
    request_id: String,
    start_seq: i64,
    end_seq: Option<i64>,
    state: String,
    ts_us: i64,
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

fn turn_state(reason: Option<&str>) -> String {
    match reason {
        Some("model_finished") => "completed_success".to_string(),
        Some("cancel" | "cancelled" | "cancelled_by_user") => "completed_interrupted".to_string(),
        Some("error") => "failed".to_string(),
        Some("budget" | "limit" | "max_iterations") => "completed_interrupted".to_string(),
        Some(other) => other.to_string(),
        None => "running".to_string(),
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
    spans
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

fn build_rows(entries: &[ConversationEntry], events: &[EventRow]) -> Vec<ProjectionRow> {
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
        });
    }

    let mut ordered: Vec<OrderedRow> = Vec::new();
    for span in &spans {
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
            _ => {}
        }
    }

    ordered.sort_by_key(|item| (item.order, item.priority));
    ordered.into_iter().map(|item| item.row).collect()
}

/// 构建一次投影快照。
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
    let truncated = messages.len() >= max_messages || events.len() >= MAX_PROJECTION_EVENTS;
    Ok(ProjectionSnapshot {
        schema_version: PROJECTION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        rows: build_rows(&messages, &events),
        truncated,
    })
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
            kind: kind.to_string(),
            payload_json: payload.to_string(),
            ts_us: seq * 10,
            persistence_level: "critical".to_string(),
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

    #[test]
    fn turn_state_maps_termination_reason() {
        assert_eq!(turn_state(Some("model_finished")), "completed_success");
        assert_eq!(turn_state(Some("cancel")), "completed_interrupted");
        assert_eq!(turn_state(Some("error")), "failed");
        assert_eq!(turn_state(None), "running");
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
}
