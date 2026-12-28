//! 会话面路由（`/api/sessions*`：目录与写命令；006 SA-002 从 `api.rs` 按面拆出）。

use super::*;

/// 会话面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_sessions(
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
        (Method::Get, "/api/sessions") => {
            // 侧栏目录（FR-746）：搜索/排序/归档/置顶分组与分页同 GUI 同一应用服务
            // （session_directory）。参数非法值回落默认（不报错）：`sort` 未知→最近活跃，
            // `group` 未知→仅活跃，`page`/`page_size` 非法→回落。
            let page_size = query_value("page_size")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(whcode_app::LIST_SESSIONS_LIMIT)
                .clamp(1, 50);
            let page = query_value("page")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            let directory_query = whcode_app::SessionDirectoryQuery {
                search: query_value("q").unwrap_or("").to_string(),
                sort: match query_value("sort") {
                    Some("created") => whcode_app::SessionSort::Created,
                    Some("title") => whcode_app::SessionSort::Title,
                    _ => whcode_app::SessionSort::LastActive,
                },
                include_archived: matches!(query_value("group"), Some("all" | "archived")),
                unread_only: matches!(query_value("unread"), Some("1" | "true")),
                offset: page.saturating_sub(1).saturating_mul(page_size),
                limit: page_size,
            };
            match whcode_app::session_directory(conn, &policy, actor, &directory_query) {
                Ok(entries) => {
                    let sessions: Vec<serde_json::Value> = entries
                        .iter()
                        .map(|entry| {
                            let mut value =
                                serde_json::to_value(&entry.session).unwrap_or_default();
                            if let Some(object) = value.as_object_mut() {
                                object.insert(
                                    "group".to_string(),
                                    serde_json::json!(match entry.group {
                                        whcode_app::SessionGroup::Pinned => "pinned",
                                        whcode_app::SessionGroup::Active => "active",
                                        whcode_app::SessionGroup::Archived => "archived",
                                    }),
                                );
                            }
                            value
                        })
                        .collect();
                    // 总数取自同一有界窗口（LIST_SESSIONS_LIMIT 封顶）：分页只在窗口内。
                    let total = whcode_app::session_directory(
                        conn,
                        &policy,
                        actor,
                        &whcode_app::SessionDirectoryQuery {
                            offset: 0,
                            limit: whcode_app::LIST_SESSIONS_LIMIT,
                            ..directory_query.clone()
                        },
                    )
                    .map(|window| window.len())
                    .unwrap_or(sessions.len());
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "sessions": sessions,
                            "offset": directory_query.offset,
                            "limit": page_size,
                            "total": total,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/new") => {
            // 会话创建（FR-101/609）：与 CUI `session new` 同一应用服务。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let title = match body_str(&body, "title") {
                Ok(title) => title,
                Err(error) => return error_response(&error),
            };
            let model = body
                .get("model")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            let now = match now_ms() {
                Ok(now) => now,
                Err(error) => return error_response(&error),
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionNew {
                    title: title.to_string(),
                    model,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => {
                    // ADR-120 §7：会话创建成功后触发 `session_start` Hook（受限、失败隔离、
                    // 不阻塞创建结果）。无工作区根即跳过（不伪造执行，与 turn 级同口径）。
                    if let Some(workspace) = workspace_root {
                        whcode_app::hooks::dispatch_session_lifecycle(
                            workspace,
                            conn,
                            actor,
                            whcode_app::hooks::HookEvent::SessionStart,
                        );
                    }
                    HttpResponse::json(
                        201,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session": whcode_app::session_value(&row),
                        }),
                    )
                }
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/rename") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(title)) = (body_str(&body, "session"), body_str(&body, "title"))
            else {
                return error_response(&WhError::invalid_state("缺 session 或 title 参数"));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionRename {
                    session_id: session.to_string(),
                    title: title.to_string(),
                    now_ms: now_ms().unwrap_or(0),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/read") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(read)) = (body_str(&body, "session"), body_bool(&body, "read"))
            else {
                return error_response(&WhError::invalid_state(
                    "缺 session 参数或 read 不是布尔值",
                ));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionReadMark {
                    session_id: session.to_string(),
                    read,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&row),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/draft") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            // `body` 缺失按空草稿处理：空串即清空（显式动作，见 T442）。
            let draft = body
                .get("body")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::DraftSave {
                    session_id: session.to_string(),
                    body: draft.to_string(),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Draft { .. }) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": session,
                        "present": !draft.is_empty(),
                        "limit": whcode_app::MAX_DRAFT_BYTES,
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Draft")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/draft/load") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::DraftLoad {
                    session_id: session.to_string(),
                },
            ) {
                Ok(whcode_app::CommandOutcome::Draft { body, .. }) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": session,
                        "body": body,
                        "present": body.is_some(),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Draft")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/archive") => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let (Ok(session), Ok(archived)) =
                (body_str(&body, "session"), body_bool(&body, "archived"))
            else {
                return error_response(&WhError::invalid_state(
                    "缺 session 参数或 archived 不是布尔值",
                ));
            };
            // 契约 §2-1 破坏族：默认只预览（confirm 缺失/false），显式 true 才执行（ADR-038）。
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
            if !confirm {
                return match whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionArchive {
                        session_id: session.to_string(),
                        archived,
                        confirm: false,
                        now_ms: now,
                    },
                ) {
                    Ok(whcode_app::CommandOutcome::SessionArchivePreview {
                        session: row,
                        target_archived,
                    }) => HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "dry_run": true,
                            "session": session,
                            "current_archived": row.archived,
                            "archived": target_archived,
                            "changed": row.archived != target_archived,
                        }),
                    ),
                    Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为归档预览")),
                    Err(error) => error_response(&error),
                };
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionArchive {
                    session_id: session.to_string(),
                    archived,
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::Session(row)) => {
                    // ADR-120 §7：归档（`archived=true`）成功后触发 `session_end` Hook
                    // （受限、失败隔离、不阻塞归档结果）；取消归档（`archived=false`）不是
                    // 会话结束，不触发。无工作区根即跳过（不伪造执行）。
                    if archived && let Some(workspace) = workspace_root {
                        whcode_app::hooks::dispatch_session_lifecycle(
                            workspace,
                            conn,
                            actor,
                            whcode_app::hooks::HookEvent::SessionEnd,
                        );
                    }
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session": whcode_app::session_value(&row),
                        }),
                    )
                }
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为 Session")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/delete") => {
            // 破坏性命令：默认只预览（confirm 缺失/false），显式 true 才执行（§8.1）。
            let body = match json_body(request) {
                Ok(body) => body,
                Err(error) => return error_response(&error),
            };
            let Ok(session) = body_str(&body, "session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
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
            // 用户点名删除 + confirm：不套用 TTL 活跃窗口（口径在门面统一，FR-623）。
            if !confirm {
                return match whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionDelete {
                        session_id: session.to_string(),
                        confirm: false,
                        now_ms: now,
                    },
                ) {
                    Ok(whcode_app::CommandOutcome::SessionDeletePreview(preview)) => {
                        HttpResponse::json(
                            200,
                            &serde_json::json!({
                                "schema_version": whcode_domain::SCHEMA_VERSION,
                                "dry_run": true,
                                "session": session,
                                "selected_sessions": preview.selected_sessions,
                                "skipped_protected": preview.skipped_protected,
                                "counts": whcode_app::purge_counts_value(&preview.counts),
                            }),
                        )
                    }
                    Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为删除预览")),
                    Err(error) => error_response(&error),
                };
            }
            match whcode_app::execute_command(
                conn,
                &policy,
                actor,
                &whcode_app::FrontendCommand::SessionDelete {
                    session_id: session.to_string(),
                    confirm: true,
                    now_ms: now,
                },
            ) {
                Ok(whcode_app::CommandOutcome::SessionDeleted(result)) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "dry_run": false,
                        "deleted_sessions": result.deleted_sessions,
                        "skipped_protected": result.skipped_protected,
                        "deleted": whcode_app::purge_counts_value(&result.deleted),
                    }),
                ),
                Ok(_) => error_response(&WhError::internal("门面返回形状不符：应为删除结果")),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/fork") => {
            // 会话分叉（T391／FR-769／ADR-065）：经门面执行，与 CUI/TUI 同一入口。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let at_seq = body
                    .get("at_seq")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| WhError::invalid_state("分叉请求体需要整数字段 at_seq"))?;
                let title = body
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                let now = now_ms()?;
                let outcome = whcode_app::execute_command(
                    conn,
                    &policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionFork {
                        source_session: session,
                        at_seq,
                        title,
                        now_ms: now,
                    },
                )?;
                let whcode_app::CommandOutcome::SessionForked(fork) = outcome else {
                    return Err(WhError::internal("门面返回形状不符：应为 SessionForked"));
                };
                Ok(HttpResponse::json(
                    201,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&fork.session),
                        "source_session": fork.source_session,
                        "forked_at_seq": fork.forked_at_seq,
                        "inherited_events": fork.inherited_events,
                        "inherited_messages": fork.inherited_messages,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/switch") => {
            // 会话切换（T391／FR-102）：有界加载——元数据＋概览＋活跃尾部计数＋游标。
            let result = (|| -> Result<HttpResponse, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let view = whcode_app::session::switch_session(conn, &policy, actor, &session)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session": whcode_app::session_value(&view.session),
                        "overview": view.overview.as_ref().map(|overview| serde_json::json!({
                            "total": overview.total,
                            "done": overview.done,
                            "blocked": overview.blocked,
                            "refreshed_at_us": overview.refreshed_at_us,
                        })),
                        "tail_count": view.tail.len(),
                        "tail_complete": view.tail_complete,
                        "event_cursor": view.event_cursor,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
