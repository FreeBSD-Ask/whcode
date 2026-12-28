//! 动作面路由（前像恢复、工作区 Git 暂存/提交、回溯、任务重试/中止、清理；
//! 006 SA-002 从 `api.rs` 按面拆出）。

use super::*;

/// 动作面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_actions(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    query: &str,
    workspace_root: Option<&std::path::Path>,
) -> HttpResponse {
    let policy = DefaultPolicy;
    let query_value = |name: &str| -> Option<&str> { query_of(query, name) };
    match (request.method, route) {
        (Method::Post, "/api/preimages/restore") => {
            // 前像恢复（T391／FR-776／ADR-068；破坏族）：默认预览（不写工作区、
            // 不审计），`confirm=true` 才执行；审计失败即不执行（app 层口径）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let exec_id = body_str(&body, "exec_id")?.to_string();
                let confirm = body
                    .get("confirm")
                    .map(|_| body_bool(&body, "confirm"))
                    .transpose()?
                    .unwrap_or(false);
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "前像恢复需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionRestore {
                        session_id: session.clone(),
                        exec_id: exec_id.clone(),
                        workspace: workspace_root.to_path_buf(),
                        confirm,
                    },
                )?;
                Ok(match outcome {
                    whcode_app::CommandOutcome::PreimageRestorePreview(rows) => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": true,
                            "session_id": session,
                            "exec_id": exec_id,
                            "count": rows.len(),
                            "preimages": rows.iter().map(|row| serde_json::json!({
                                "id": row.id,
                                "path": row.path,
                                "size_bytes": row.size_bytes,
                                "has_content": row.content.is_some(),
                                "skipped_reason": row.skipped_reason,
                            })).collect::<Vec<_>>(),
                        }),
                    ),
                    whcode_app::CommandOutcome::PreimageRestored { results } => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": false,
                            "session_id": session,
                            "exec_id": exec_id,
                            "restored": results.iter().map(|(path, action)| serde_json::json!({
                                "path": path,
                                "action": action,
                            })).collect::<Vec<_>>(),
                        }),
                    ),
                    _ => {
                        return Err(WhError::internal("门面返回形状不符：应为前像恢复结果"));
                    }
                })
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/workspace/git/stage") => {
            // 工作区暂存／取消暂存（T465／FR-835）：可逆写面——应用层校验路径（工作区
            // 相对、无控制字符、有界）、审计先于执行，固定脚本经 stdin 收路径。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let stage = match body.get("stage") {
                    Some(_) => body_bool(&body, "stage")?,
                    None => true,
                };
                let raw = body
                    .get("paths")
                    .and_then(|value| value.as_array())
                    .ok_or_else(|| {
                        WhError::invalid_state("缺 paths 数组（工作区相对路径，最多 256 条）")
                    })?;
                if raw.is_empty() {
                    return Err(WhError::invalid_state("paths 不得为空"));
                }
                let mut paths = Vec::with_capacity(raw.len());
                for value in raw {
                    let Some(path) = value.as_str() else {
                        return Err(WhError::invalid_state("paths 的每一项必须是字符串"));
                    };
                    paths.push(path.to_string());
                }
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "Git 暂存需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::workspace::stage_paths(
                    conn,
                    &policy,
                    actor,
                    workspace_root,
                    &paths,
                    stage,
                )?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "staged": outcome.staged,
                        "paths": outcome.paths,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/workspace/git/commit") => {
            // 工作区提交（T465／FR-835；确认写面）：缺 confirm 或 false 只校验并预览，
            // 不审计、不执行；confirm=true 审计（只记说明长度）后才执行 `git commit -F -`。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let message = body_str(&body, "message")?;
                let confirm = body
                    .get("confirm")
                    .map(|_| body_bool(&body, "confirm"))
                    .transpose()?
                    .unwrap_or(false);
                let Some(workspace_root) = workspace_root else {
                    return Err(WhError::invalid_state(
                        "Git 提交需要工作区根路径（装配根未注入 workspace_root）",
                    ));
                };
                let outcome = whcode_app::workspace::commit(
                    conn,
                    &policy,
                    actor,
                    workspace_root,
                    message,
                    confirm,
                )?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": !outcome.committed,
                        "committed": outcome.committed,
                        "message": outcome.message,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/rewind") => {
            // 对话剪枝状态（T288／FR-775／ADR-068）：从未回退时两个字段均为 null。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_rewind(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "target_seq": view.target_seq,
                        "rewind_seq": view.rewind_seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/rewind") => {
            // 回退只落边界（不删事件）；目标必须是 TurnFinished 或 0，非法即拒绝。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let to_seq = body
                    .get("to_seq")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| WhError::invalid_state("对话剪枝请求体需要整数字段 to_seq"))?;
                let view = whcode_app::rewind_session(conn, &policy, actor, &session, to_seq)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "target_seq": view.target_seq,
                    "rewind_seq": view.rewind_seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/tasks/retry") | (Method::Post, "/api/tasks/abort") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(task) = body_str(&body, "task") else {
                return error_response(&WhError::invalid_state("缺 task 参数"));
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            let command = if route == "/api/tasks/retry" {
                whcode_app::FrontendCommand::TaskRetry {
                    task_id: task.to_string(),
                    now_ms: now,
                }
            } else {
                whcode_app::FrontendCommand::TaskAbort {
                    task_id: task.to_string(),
                    now_ms: now,
                }
            };
            match whcode_app::execute_command(conn, &policy, actor, &command) {
                Ok(whcode_app::CommandOutcome::Task(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "task": whcode_app::task_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Task")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/purge") => {
            // 清理（FR-204/508/509）：默认预览，`confirm=true` 才执行；审计与保护在 store。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let before_ms = match body_i64(&body, "before_ms") {
                Ok(before_ms) => before_ms,
                Err(error) => return error_response(&error),
            };
            let confirm = body
                .get("confirm")
                .map(|_| body_bool(&body, "confirm"))
                .transpose();
            let confirm = match confirm {
                Ok(confirm) => confirm.unwrap_or(false),
                Err(error) => return error_response(&error),
            };
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            let preview = match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::PurgePreview {
                    before_ms,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::PurgePreview(preview)) => preview,
                Ok(_) => {
                    return error_response(&WhError::internal("门面返回形状不符：应为清理预览"));
                }
                Err(error) => return error_response(&error),
            };
            if !confirm {
                return HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": true,
                        "cutoff_ms": preview.cutoff_ms,
                        "selected_sessions": preview.selected_sessions,
                        "skipped_protected": preview.skipped_protected,
                        "counts": whcode_app::purge_counts_value(&preview.counts),
                    }),
                );
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::PurgeExecute {
                    before_ms,
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::PurgeExecuted(result)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": false,
                        "deleted_sessions": result.deleted_sessions,
                        "skipped_protected": result.skipped_protected,
                        "deleted": whcode_app::purge_counts_value(&result.deleted),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为清理结果")),
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
