//! turn 子代理派发与目标验证（006 SA-002 从 `turn.rs` 按面拆出）。

use std::time::Instant;

use serde_json::{Value, json};
use whcode_domain::{EventKind, WhError};
use whcode_llm::provider::{LlmMessage, LlmToolCall, Role};
use whcode_store::TurnEventDraft;

use crate::authz::{Actor, Policy};
use crate::llm::LlmContext;

use super::*;

/// 失败尝试事件里错误消息的字符上限（T266／FR-756；事件只留可判定事实，不留整段错误文本）。
pub const MAX_ATTEMPT_MESSAGE_CHARS: usize = 200;

/// 把失败消息截断到 [`MAX_ATTEMPT_MESSAGE_CHARS`]（字符边界安全，截断即标 `…`）。
pub(crate) fn bounded_attempt_message(message: &str) -> String {
    if message.chars().count() <= MAX_ATTEMPT_MESSAGE_CHARS {
        return message.to_string();
    }
    let mut out: String = message.chars().take(MAX_ATTEMPT_MESSAGE_CHARS).collect();
    out.push('…');
    out
}

/// spawn_subagent 的结构化失败回填（事件 + role:tool 消息；不中断父 turn）。
#[expect(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、上下文、请求、进度、观察者、审批、时间等各自独立）；收敛为参数结构体属独立重构"
)]
pub(crate) fn spawn_fail(
    pending_events: &mut Vec<TurnEventDraft>,
    envelope: &mut Vec<Value>,
    messages: &mut Vec<LlmMessage>,
    tool_call: &LlmToolCall,
    request_id: &str,
    turn_id: &str,
    iteration: u32,
    reason: &str,
    detail: &str,
) {
    let started = json!({
        "kind": EventKind::ToolCallStarted.as_str(),
        "turn_id": turn_id,
        "iteration": iteration,
        "request_id": request_id,
        "tool_call_id": tool_call.id,
        "tool_name": tool_call.name,
    });
    pending_events.push(TurnEventDraft {
        kind: EventKind::ToolCallStarted,
        request_id: Some(request_id.to_string()),
        tool_call_id: Some(tool_call.id.clone()),
        client_id: None,
        payload: started.clone(),
    });
    envelope.push(started);
    let finished = json!({
        "kind": EventKind::ToolCallFinished.as_str(),
        "turn_id": turn_id,
        "iteration": iteration,
        "request_id": request_id,
        "tool_call_id": tool_call.id,
        "state": "failed",
        "reason": reason,
        "detail": detail,
    });
    pending_events.push(TurnEventDraft {
        kind: EventKind::ToolCallFinished,
        request_id: Some(request_id.to_string()),
        tool_call_id: Some(tool_call.id.clone()),
        client_id: None,
        payload: finished.clone(),
    });
    envelope.push(finished);
    messages.push(LlmMessage {
        tool_calls: Vec::new(),
        tool_call_id: None,
        role: Role::Tool,
        content: format!("子代理委派被拒绝（{reason}）：{detail}"),
        images: Vec::new(),
    });
}

/// spawn_subagent 执行器（T227/T228、FR-732—733、ADR-111 v2）：深度/数量硬上限校验 →
/// 登记后台派发意图（`SubagentSpawn`，写入 [`TurnOutcome::subagent_spawns`]）＋ ToolCallStarted/
/// Finished（state=queued）→ serve 循环在 turn 边界经子会话 `subagent:<parent>:<id>` 派发、后续
/// turn 边界 join 取结果。父 turn 不内联跑子 turn（ADR-052 同步嵌套已退役）。任何失败经
/// [`spawn_fail`] 结构化回填，不中断父 turn、不伪造成功。
#[expect(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、上下文、请求、进度、观察者、审批、时间等各自独立）；收敛为参数结构体属独立重构"
)]
pub(crate) fn handle_spawn_subagent(
    request: &TurnRequest,
    parent_request_id: &str,
    subagents_spawned: &mut u32,
    tool_call: &LlmToolCall,
    turn_id: &str,
    iteration: u32,
    pending_events: &mut Vec<TurnEventDraft>,
    envelope: &mut Vec<Value>,
    messages: &mut Vec<LlmMessage>,
    observer: Option<TurnObserver<'_>>,
    subagent_spawns: &mut Vec<SubagentSpawn>,
) -> Result<(), WhError> {
    // 硬上限一：递归深度（ADR-111 §2.2——子代理不得再 spawn，深度 1）。
    if request.depth >= 1 {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "depth_exceeded",
            "递归深度超限：子代理不得再委派子代理（ADR-052 §2.3）",
        );
        return Ok(());
    }
    // 硬上限二：每 turn 数量。
    if *subagents_spawned >= MAX_SUBAGENTS_PER_TURN {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "quota_exceeded",
            &format!("每 turn 子代理数量超过上限 {MAX_SUBAGENTS_PER_TURN}"),
        );
        return Ok(());
    }
    // 参数：{ "prompt": 非空子任务描述, "iterations_limit": 可选 }
    let arguments: serde_json::Value = match serde_json::from_str(&tool_call.arguments) {
        Ok(value) => value,
        Err(err) => {
            spawn_fail(
                pending_events,
                envelope,
                messages,
                tool_call,
                parent_request_id,
                turn_id,
                iteration,
                "invalid_arguments",
                &format!("参数不是合法 JSON：{err}"),
            );
            return Ok(());
        }
    };
    let Some(sub_prompt) = arguments
        .get("prompt")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "invalid_arguments",
            "缺少非空 prompt（子任务描述）",
        );
        return Ok(());
    };
    let sub_iterations = arguments
        .get("iterations_limit")
        .and_then(serde_json::Value::as_u64)
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
        .or(request.iterations_limit);

    *subagents_spawned += 1;
    let subagent_id = format!("{parent_request_id}-sub-{subagents_spawned}");
    let exec_id = format!("TX-{parent_request_id}-{iteration}-{subagent_id}");

    // 运行期观察信号（T258／FR-749）：与普通工具卡同路径显示“运行中”（委派已登记）。
    if let Some(observer) = observer {
        observer(TurnSignal::ToolStarted {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            exec_id: exec_id.clone(),
            iteration,
        });
    }
    // ToolCallStarted 带 state=queued（ADR-111 §2.1：spawn 立即返回、不在父 turn 线程内联跑）。
    let started = json!({
        "kind": EventKind::ToolCallStarted.as_str(),
        "turn_id": turn_id,
        "iteration": iteration,
        "request_id": parent_request_id,
        "tool_call_id": tool_call.id,
        "tool_name": tool_call.name,
        "exec_id": exec_id,
        "depth": request.depth + 1,
        "state": "queued",
        "subagent_id": subagent_id,
    });
    pending_events.push(TurnEventDraft {
        kind: EventKind::ToolCallStarted,
        request_id: Some(parent_request_id.to_string()),
        tool_call_id: Some(tool_call.id.clone()),
        client_id: None,
        payload: started.clone(),
    });
    envelope.push(started);

    // 登记派发意图：serve 循环在 turn 边界经子会话 `subagent:<parent>:<id>` 派发（ADR-111 §2.3 修订），
    // 父 turn 不内联跑子 turn——避免子 turn 与父 turn 交错写同一会话破坏事件序（单写者 ADR-001／018）。
    subagent_spawns.push(SubagentSpawn {
        parent_session: request.session_id.clone(),
        parent_request_id: parent_request_id.to_string(),
        tool_call_id: tool_call.id.clone(),
        subagent_id: subagent_id.clone(),
        prompt: sub_prompt.to_string(),
        provider: request.provider.clone(),
        workspace_root: request
            .workspace_root
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        iterations_limit: sub_iterations,
    });
    // 异步工具语义（ADR-111 §2.1）：只落 ToolCallStarted（面板显示“运行中”），不写 queued
    // ToolCallFinished——终态由 join 点据子会话结果落 ToolCallFinished（state=completed/failed），
    // 面板按 tool_call_id 配对 Started/Finished（panels::subagent_runs）。
    // role:tool 回填：告知模型子代理已登记、结果将在后续 turn 边界经 join 提供（不伪造已完成）。
    messages.push(LlmMessage {
        tool_calls: Vec::new(),
        tool_call_id: None,
        role: Role::Tool,
        content: format!(
            "子代理 {subagent_id} 已登记为后台任务（不在本次 turn 内联执行）；其结果将在后续 turn 经 join 提供。"
        ),
        images: Vec::new(),
    });
    Ok(())
}

/// verify_goal 执行器（T447／FR-818／ADR-122）：模型触发对当前目标跑一次用户所附的验证命令。
///
/// 载命令、白名单校验、治理化 shell 执行与落事件由 [`crate::goal_verification::run_verification`]
/// 承接（它直接写 `GoalVerification*` 事件）；本函数负责 turn 侧的护栏与回填：每 turn 至多一次
/// （§2.8）、需 shell 治理与工作区、结构化失败不中断父 turn。
///
/// **事件顺序说明**：`run_verification` 在 turn 内直接落 `GoalVerification*`（seq 取当时 MAX+1），
/// 本函数的 `ToolCallStarted`／`Finished` 经 turn 批量 flush（seq 更晚）——日志中验证事件先于
/// 工具卡事件，属显示顺序细节，非正确性问题（全局 seq 单调、可重放；投影按 seq 取末条验证态）。
#[expect(
    clippy::too_many_arguments,
    reason = "参数是正交上下文（连接、策略、主体、上下文、请求、进度、观察者、审批、时间等各自独立）；收敛为参数结构体属独立重构"
)]
pub(crate) fn handle_verify_goal(
    conn: &mut duckdb::Connection,
    policy: &dyn Policy,
    actor: &Actor,
    context: &LlmContext<'_>,
    request: &TurnRequest,
    parent_request_id: &str,
    verifications_run: &mut u32,
    tool_call: &LlmToolCall,
    turn_id: &str,
    iteration: u32,
    pending_events: &mut Vec<TurnEventDraft>,
    envelope: &mut Vec<Value>,
    messages: &mut Vec<LlmMessage>,
    observer: Option<TurnObserver<'_>>,
) -> Result<(), WhError> {
    // 每 turn 至多一次（防命令风暴，ADR-122 §2.8）。
    if *verifications_run >= MAX_VERIFICATIONS_PER_TURN {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "verification_quota_exceeded",
            &format!("每 turn 至多验证 {MAX_VERIFICATIONS_PER_TURN} 次"),
        );
        return Ok(());
    }
    // 验证需治理化 shell（白名单＋有界执行）与工作区锚点。
    let Some(governance) = context.shell.as_deref() else {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "verification_unavailable",
            "验证不可用：本装配未启用 shell 治理（.whcode/shell.json opt-in，ADR-070）",
        );
        return Ok(());
    };
    let Some(workspace) = request.workspace_root.as_deref() else {
        spawn_fail(
            pending_events,
            envelope,
            messages,
            tool_call,
            parent_request_id,
            turn_id,
            iteration,
            "verification_unavailable",
            "验证不可用：当前 turn 无工作区（无法执行验证命令）",
        );
        return Ok(());
    };

    *verifications_run += 1;
    let exec_id = format!("TX-{parent_request_id}-{iteration}-verify-{verifications_run}");
    if let Some(observer) = observer {
        observer(TurnSignal::ToolStarted {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            exec_id: exec_id.clone(),
            iteration,
        });
    }
    let started = json!({
        "kind": EventKind::ToolCallStarted.as_str(),
        "turn_id": turn_id,
        "iteration": iteration,
        "request_id": parent_request_id,
        "tool_call_id": tool_call.id,
        "tool_name": tool_call.name,
        "exec_id": exec_id,
    });
    pending_events.push(TurnEventDraft {
        kind: EventKind::ToolCallStarted,
        request_id: Some(parent_request_id.to_string()),
        tool_call_id: Some(tool_call.id.clone()),
        client_id: None,
        payload: started.clone(),
    });
    envelope.push(started);

    // 真实后端（载用户验证命令 → 白名单 → 治理化 shell → 落事件）。
    let started_at = Instant::now();
    let result = crate::goal_verification::run_verification(
        conn,
        policy,
        actor,
        &request.session_id,
        governance,
        workspace,
        Some(turn_id),
    );

    match result {
        Ok(outcome) => {
            let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            let finished = json!({
                "kind": EventKind::ToolCallFinished.as_str(),
                "turn_id": turn_id,
                "iteration": iteration,
                "request_id": parent_request_id,
                "tool_call_id": tool_call.id,
                "exec_id": exec_id,
                "state": if outcome.passed { "completed" } else { "failed" },
                "passed": outcome.passed,
                "goal_complete": outcome.goal_complete,
                "verification_iteration": outcome.iteration,
                "duration_ms": duration_ms,
            });
            pending_events.push(TurnEventDraft {
                kind: EventKind::ToolCallFinished,
                request_id: Some(parent_request_id.to_string()),
                tool_call_id: Some(tool_call.id.clone()),
                client_id: None,
                payload: finished.clone(),
            });
            envelope.push(finished);
            if let Some(observer) = observer {
                observer(TurnSignal::ToolFinished {
                    tool_call_id: tool_call.id.clone(),
                    exec_id,
                    state: if outcome.passed {
                        "ok".to_string()
                    } else {
                        "failed".to_string()
                    },
                    side_effect: None,
                    output_value: Some(format!(
                        "迭代 {}：{}（目标{}）",
                        outcome.iteration,
                        if outcome.passed {
                            "通过"
                        } else {
                            "未通过"
                        },
                        if outcome.goal_complete {
                            "已达成"
                        } else {
                            "未达成"
                        },
                    )),
                    output_text: None,
                    error_code: None,
                    duration_ms,
                });
            }
            messages.push(LlmMessage {
                tool_calls: Vec::new(),
                tool_call_id: None,
                role: Role::Tool,
                content: format!(
                    "目标验证（迭代 {}）：{}；目标{}。",
                    outcome.iteration,
                    if outcome.passed {
                        "验证命令退出 0，判定通过"
                    } else {
                        "验证未通过（退出码非零或无法执行）"
                    },
                    if outcome.goal_complete {
                        "已达成"
                    } else {
                        "未达成"
                    },
                ),
                images: Vec::new(),
            });
        }
        Err(err) => {
            // 后端错误（无验证命令／权限／迭代上限／事件写入失败）→ 结构化失败，不中断父 turn。
            let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            let error_code = err.code.as_str().to_string();
            let finished = json!({
                "kind": EventKind::ToolCallFinished.as_str(),
                "turn_id": turn_id,
                "iteration": iteration,
                "request_id": parent_request_id,
                "tool_call_id": tool_call.id,
                "exec_id": exec_id,
                "state": "failed",
                "error_code": error_code,
                "duration_ms": duration_ms,
            });
            pending_events.push(TurnEventDraft {
                kind: EventKind::ToolCallFinished,
                request_id: Some(parent_request_id.to_string()),
                tool_call_id: Some(tool_call.id.clone()),
                client_id: None,
                payload: finished.clone(),
            });
            envelope.push(finished);
            if let Some(observer) = observer {
                observer(TurnSignal::ToolFinished {
                    tool_call_id: tool_call.id.clone(),
                    exec_id,
                    state: "failed".to_string(),
                    side_effect: None,
                    output_value: None,
                    output_text: None,
                    error_code: Some(error_code),
                    duration_ms,
                });
            }
            messages.push(LlmMessage {
                tool_calls: Vec::new(),
                tool_call_id: None,
                role: Role::Tool,
                content: format!("目标验证失败：{err}"),
                images: Vec::new(),
            });
        }
    }
    Ok(())
}
