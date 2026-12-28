//! 对话面路由（对话尾部／投影／重同步／编辑；006 SA-002 从 `api.rs` 按面拆出）。

use super::*;

/// 对话面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_chat(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    query: &str,
) -> HttpResponse {
    let policy = DefaultPolicy;
    let query_value = |name: &str| -> Option<&str> { query_of(query, name) };
    match (request.method, route) {
        (Method::Post, "/api/chat/edit") => {
            // 编辑入口（T464／FR-834）：消费投影 can_edit——只有最后一条用户消息且无
            // 进行中回合才给回退计划；本路由不写任何状态（回退走 POST /api/rewind）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let message = body_str(&body, "message")?.to_string();
                let plan =
                    whcode_app::edit::chat_edit_plan(conn, &policy, actor, &session, &message)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "message_id": message,
                    "message_seq": plan.message_seq,
                    "rewind_to_seq": plan.rewind_to_seq,
                    "draft": plan.draft,
                    // z.A.001／FR-810：原消息输入类型；编辑重发时随请求带回，服务端按
                    // 4.2.0 兼容规则解析替换意图（客户端不复制解析逻辑）。
                    "original_kind": plan.original_kind.as_str(),
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/tail") => {
            // 对话尾部（T251/FR-742）：view.chat 读面（SessionRead 在 app 层判定）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::llm::conversation_tail(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(entries) => HttpResponse::json(
                    200,
                    &whcode_app::views::conversation_entries_value(&entries),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/projection") => {
            // V4 投影（T439／FR-810）：只读投影行；SessionRead 在 app 层判定。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::projection::projection_snapshot(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(snapshot) => match serde_json::to_value(&snapshot) {
                    Ok(value) => HttpResponse::json(200, &value),
                    Err(error) => {
                        error_response(&WhError::parse_error(format!("投影序列化失败：{error}")))
                    }
                },
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/chat/projection/resync") => {
            // V4 重同步（T439／FR-810；投影 v6 的 resume／snapshot 二分，矩阵 z.L.078）：
            // 客户端带 `epoch`＋`seq` 作为 base；缺 base／epoch 不同／base 超前／超出保留窗
            // 一律回完整快照（快照永远正确）；同水位回空 resume。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let base_epoch = query_value("epoch");
            let base_seq = match query_value("seq") {
                Some(raw) => match raw.parse::<u64>() {
                    Ok(value) => Some(value),
                    Err(_) => {
                        return error_response(&WhError::parse_error("seq 必须为非负整数（u64）"));
                    }
                },
                None => None,
            };
            match whcode_app::projection::projection_snapshot(
                conn,
                &policy,
                actor,
                session,
                whcode_app::llm::MAX_CONVERSATION_TAIL,
            ) {
                Ok(snapshot) => {
                    let log =
                        whcode_app::projection::ProjectionLog::from_snapshot(snapshot.clone());
                    let base = match (base_epoch, base_seq) {
                        (Some(epoch), Some(seq)) => Some((epoch, seq)),
                        _ => None,
                    };
                    let value = match log.resync(base) {
                        whcode_app::projection::ResyncPlan::ResumeEmpty => serde_json::json!({
                            "mode": "resume",
                            "epoch": snapshot.epoch,
                            "seq": snapshot.seq,
                            "deltas": [],
                        }),
                        whcode_app::projection::ResyncPlan::Resume(deltas) => serde_json::json!({
                            "mode": "resume",
                            "epoch": snapshot.epoch,
                            "seq": snapshot.seq,
                            "deltas": deltas,
                        }),
                        whcode_app::projection::ResyncPlan::Snapshot { reason } => {
                            serde_json::json!({
                                "mode": "snapshot",
                                "reason": reason,
                                "snapshot": snapshot,
                            })
                        }
                    };
                    HttpResponse::json(200, &value)
                }
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
