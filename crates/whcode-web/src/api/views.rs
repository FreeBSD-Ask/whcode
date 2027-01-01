//! 视图与状态面路由（`/api/search`、`/api/events*`、`/api/goal`、`/api/plan` 等；
//! 006 SA-002 从 `api.rs` 按面拆出）。

use super::*;
use whcode_domain::TraceLevel;

/// 视图与状态面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
#[allow(
    clippy::too_many_arguments,
    reason = "路由面处理函数：入参为请求上下文（连接、主体、请求、路由、查询、locale、LLM 上下文、工作区根），与拆分前 handle_request_with_llm 的局部绑定一一对应"
)]
pub(crate) fn handle_views(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    query: &str,
    default_locale: &str,
    llm: Option<&whcode_app::llm::LlmContext<'_>>,
    workspace_root: Option<&std::path::Path>,
) -> HttpResponse {
    let policy = DefaultPolicy;
    let query_value = |name: &str| -> Option<&str> { query_of(query, name) };
    match (request.method, route) {
        (Method::Get, "/api/search") => {
            // 会话内容检索（P3.3／ADR-076）：关键词有界（1—128 字符），条数上限 100。
            // 缺 `q` 是参数错误（不静默返回全量）；空/超长由 app 层给出可操作错误。
            let Some(needle) = query_value("q") else {
                return error_response(&WhError::invalid_state("缺 q 参数"));
            };
            let limit = query_value("limit")
                .and_then(|raw| raw.parse::<usize>().ok())
                .unwrap_or(whcode_app::CONTENT_SEARCH_DEFAULT_LIMIT);
            // ADR-099／T422：用 ranked 入口，响应如实标注是否按相关度排序——
            // 扩展缺失或中文分词无命中时回退子串，ranked=false，不冒充排序结果。
            match whcode_app::search_session_content_ranked(
                conn,
                &policy,
                actor,
                &whcode_app::ContentSearchQuery {
                    needle: needle.to_string(),
                    limit,
                },
                // Web 检索是读命令：不得触发全表索引重建（2026-12-20 安全审计）。
                false,
            ) {
                Ok((hits, ranked)) => {
                    let items: Vec<serde_json::Value> = hits
                        .iter()
                        .map(|hit| {
                            serde_json::json!({
                                "session_id": hit.session_id,
                                "session_title": hit.session_title,
                                "message_id": hit.message_id,
                                "role": hit.role,
                                "snippet": hit.snippet,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "hits": items,
                            "count": hits.len(),
                            "ranked": ranked,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events") => {
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let after = query_value("after")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            match whcode_app::events_export(
                conn,
                &policy,
                actor,
                session,
                after,
                1000,
                TraceLevel::default(),
            ) {
                Ok(export) => {
                    HttpResponse::json(200, &serde_json::to_value(&export).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events/show") => {
            // 单事件查看（T391／FR-202）：按事件 ID 定位，脱敏与三态同列表口径。
            let Some(event) = query_value("id") else {
                return error_response(&WhError::invalid_state("缺 id 参数"));
            };
            match whcode_app::show_event(conn, &policy, actor, event, TraceLevel::default()) {
                Ok(detail) => {
                    HttpResponse::json(200, &serde_json::to_value(&detail).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/preview") => {
            // 工作区文件只读预览（T446／FR-817 G3-03）：与 GUI 同一 `whcode_app::preview`
            // 口径（白名单、路径边界、大小上限）。二进制（图片/Office/PDF）返回类型与
            // 元数据、内容为空；Web 前端按类型决定展示或委托系统打开。未注入工作区根
            // 显式 invalid_state（不伪造空内容）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let workspace_root = workspace_root.ok_or_else(|| {
                    WhError::invalid_state("文件预览需要工作区根（装配根未注入 workspace_root）")
                })?;
                let path = query_value("path").unwrap_or("").to_string();
                let max_bytes = query_value("max_bytes")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(64 * 1024);
                let outcome =
                    whcode_app::preview::preview_workspace_file(workspace_root, &path, max_bytes)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::to_value(&outcome).unwrap_or_default(),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/goal") => {
            // 会话目标读面（T447／FR-818）：从未设置＝`goal: null`（正确的空）。
            let result = (|| -> Result<HttpResponse, WhError> {
                let Some(session) = query_value("session") else {
                    return Err(WhError::invalid_state("缺 session 参数"));
                };
                let goal = whcode_app::current_goal(conn, &policy, actor, session)?;
                Ok(HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "goal": goal,
                    }),
                ))
            })();
            match result {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/goal") => {
            // 会话目标写面（T447／FR-818）：`text` 设置或替换（可随 `verify` 字段设验证命令）；
            // `action: "resume"` 恢复；`action: "verify-command"` 设/改验证命令；
            // `action: "verify"` 立即验证（用户驱动触发，ADR-122 §2.2）。互斥由后端显式拒绝。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let action = body.get("action").and_then(serde_json::Value::as_str);
                let payload = match action {
                    Some("verify") => {
                        let governance = llm
                            .and_then(|ctx| ctx.shell.clone())
                            .ok_or_else(|| {
                                WhError::invalid_state(
                                    "验证不可用：未启用 shell 治理（.whcode/shell.json opt-in，ADR-070）",
                                )
                            })?;
                        let workspace = workspace_root.ok_or_else(|| {
                            WhError::invalid_state(
                                "验证需要工作区根（装配根未注入 workspace_root）",
                            )
                        })?;
                        let outcome = whcode_app::goal_verification::run_verification(
                            conn,
                            &policy,
                            actor,
                            &session,
                            &governance,
                            workspace,
                            None,
                        )?;
                        let state = match outcome.status {
                            whcode_app::goal_verification::VerificationStatus::Completed => {
                                "completed"
                            }
                            whcode_app::goal_verification::VerificationStatus::FailedClosed => {
                                "failed_closed"
                            }
                            whcode_app::goal_verification::VerificationStatus::Cancelled => {
                                "cancelled"
                            }
                            whcode_app::goal_verification::VerificationStatus::Started => "started",
                        };
                        serde_json::json!({
                            "session": session,
                            "iteration": outcome.iteration,
                            "passed": outcome.passed,
                            "goal_complete": outcome.goal_complete,
                            "state": state,
                        })
                    }
                    Some("resume") => {
                        let view = whcode_app::resume_goal(conn, &policy, actor, &session)?;
                        goal_payload(&view)
                    }
                    Some("verify-command") => {
                        let command = body_str(&body, "command")?.to_string();
                        let view = whcode_app::set_verify_command(
                            conn, &policy, actor, &session, &command,
                        )?;
                        goal_payload(&view)
                    }
                    Some(other) => {
                        return Err(WhError::invalid_state(format!(
                            "未知 action：{other}；支持 resume／verify／verify-command 或省略 action 并提供 text"
                        )));
                    }
                    None => {
                        let text = body_str(&body, "text")?.to_string();
                        let verify = body
                            .get("verify")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string);
                        let view = whcode_app::set_goal_with_verify(
                            conn,
                            &policy,
                            actor,
                            &session,
                            &text,
                            verify.as_deref(),
                        )?;
                        goal_payload(&view)
                    }
                };
                Ok(payload)
            })();
            match result {
                Ok(payload) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "goal": payload,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        // ── SDD 门禁命令（T394／FR-307—312／ADR-089 批 5） ──────────────
        // 读面经 GET；写面经 POST。validate/analyze/next/force-advance 需要
        // 工作区根（specs/ 产物装载）；未注入时显式 invalid_state（不伪造）。
        (Method::Get, "/api/plan") => {
            // 计划模式状态（T287／FR-774／ADR-067）：最新一条 `PlanModeChanged` 即当前值；
            // 从未切换＝关闭且 `seq` 为 null（正确的空，不用 404 冒充不存在）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_plan(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "active": view.active,
                        "seq": view.seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/plan") => {
            // 用户侧切换（ADR-067 决策 4）：用户即决策者、不经审批，但仍落事件（source=user）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let active = body
                    .get("active")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or_else(|| WhError::invalid_state("计划模式请求体需要布尔字段 active"))?;
                let view = whcode_app::set_plan(conn, &policy, actor, &session, active)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "active": view.active,
                    "seq": view.seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/permission-mode") => {
            // 权限模式状态（T442／FR-813／ADR-064 修订）：最新一条 `PermissionModeChanged`
            // 即当前值；从未切换＝ask 且 `seq` 为 null（正确的空，不用 404 冒充不存在）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            match whcode_app::current_permission_mode(conn, &policy, actor, session) {
                Ok(view) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "mode": view.mode,
                        "yolo": view.yolo,
                        "seq": view.seq,
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/permission-mode") => {
            // 用户侧切换：用户即决策者，落 `PermissionModeChanged`（source=user，可撤销）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let body = json_body(request)?;
                let session = body_str(&body, "session")?.to_string();
                let mode = body_str(&body, "mode")?.to_string();
                let view = whcode_app::set_permission_mode(conn, &policy, actor, &session, &mode)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "session_id": session,
                    "mode": view.mode,
                    "yolo": view.yolo,
                    "seq": view.seq,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/workspace/status") => {
            // 工作区 Git 状态（T465／FR-835）：与 GUI 顶栏同一应用层查询（有界解析），
            // 非 Git 工作区返回 `is_repository=false` 的显式空态，不冒充零变更。
            // z.M.134：可选 `path`（相对工作区根或工作区内绝对路径）用于 worktree 会话
            // 悬浮卡片的按 cwd 只读快照；越出工作区根、非目录或不存在一律 400。
            let Some(workspace_root) = workspace_root else {
                return error_response(&WhError::invalid_state(
                    "工作区状态需要工作区根路径（装配根未注入 workspace_root）",
                ));
            };
            let target = match query_value("path")
                .map(str::trim)
                .filter(|raw| !raw.is_empty())
            {
                None => workspace_root.to_path_buf(),
                Some(raw) => {
                    match whcode_app::workspace::resolve_workspace_subdir(workspace_root, raw) {
                        Ok(path) => path,
                        Err(error) => return error_response(&error),
                    }
                }
            };
            match whcode_app::workspace::query_status(&target) {
                Ok(status) => {
                    HttpResponse::json(200, &serde_json::to_value(&status).unwrap_or_default())
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/tasks") => {
            // 任务面板（FR-747）：总览（阶段/完成/阻塞/活跃）＋有界任务卡片
            // （父链依赖、重试计数）；`session` 可选——缺省为工作区级。
            let session = query_value("session");
            match whcode_app::task_panel(conn, &policy, actor, session, 100) {
                Ok(panel) => {
                    let tasks: Vec<serde_json::Value> = panel
                        .tasks
                        .iter()
                        .map(|card| {
                            serde_json::json!({
                                "id": card.id,
                                "title": card.title,
                                "stage": card.stage,
                                "status": card.status.as_str(),
                                "retry_count": card.retry_count,
                                "parent_id": card.parent_id,
                                "depends_on": card.depends_on,
                                // z.L.057：Web 任务时间线分桶用（最近更新时间，Unix 毫秒）。
                                "updated_at_ms": card.updated_at_ms,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": panel.overview.session_id,
                            "total": panel.overview.total,
                            "done": panel.overview.done,
                            "blocked": panel.overview.blocked,
                            "by_stage": panel.overview.by_stage,
                            "active": panel.overview.active.iter().map(|row| serde_json::json!({
                                "id": row.id,
                                "title": row.title,
                                "status": row.status.as_str(),
                                "retry_count": row.retry_count,
                            })).collect::<Vec<_>>(),
                            "tasks": tasks,
                            "truncated": panel.truncated,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/checkpoints") => {
            // 检查点浏览（FR-748）：列表＋差分摘要；回滚能力显式降级，不伪造可回滚。
            let Some(task) = query_value("task") else {
                return error_response(&WhError::invalid_state("缺 task 参数"));
            };
            match whcode_app::checkpoint_view(conn, &policy, actor, task) {
                Ok(view) => {
                    let checkpoints: Vec<serde_json::Value> = view
                        .checkpoints
                        .iter()
                        .map(|entry| {
                            serde_json::json!({
                                "id": entry.id,
                                "step": entry.step,
                                "delta_summary": entry.delta_summary,
                                "message_cursor": entry.message_cursor,
                                "artifact_refs": entry.artifact_refs,
                                "ts_ms": entry.ts_ms,
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "task_id": view.task_id,
                            "checkpoints": checkpoints,
                            "truncated": view.truncated,
                            "rollback": {
                                "supported": view.rollback_supported,
                                "reason": view.rollback_reason,
                            },
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/context") => {
            // 上下文读取面（FR-622／174.1）：与 TUI／GUI 同一 `load_context`，字段同源。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let budget = match query_value("budget") {
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) if parsed > 0 => parsed,
                    Ok(_) => {
                        return error_response(&WhError::invalid_state("budget 不得为 0"));
                    }
                    Err(_) => {
                        return error_response(&WhError::parse_error("budget 取值不是非负整数"));
                    }
                },
                None => whcode_app::DEFAULT_CONTEXT_BUDGET_TOKENS,
            };
            // 缓存命中（z.E.023／FR-816）：最近一次成功请求的实测锚点（单行）。读取失败与
            // “未报告”分开：前者给 cache_hit_error，后者 cache_hit 为 null 或字段为 null
            //（缺省显式，不伪造 0%）。
            let (cache_hit, cache_hit_error) = match whcode_app::panels::usage_anchor(conn) {
                Ok(view) => (
                    view.map(|anchor| {
                        serde_json::json!({
                            "provider": anchor.provider,
                            "model": anchor.model,
                            "prompt_tokens": anchor.prompt_tokens,
                            "cached_prompt_tokens": anchor.cached_prompt_tokens,
                            "hit_rate": anchor.cache_hit_rate,
                        })
                    }),
                    None,
                ),
                Err(error) => (None, Some(error.to_string())),
            };
            // 用量合计（REC-006／005）：只读投影；读取失败与“无用量”分开，不伪造零。
            let (usage, usage_error) =
                match whcode_app::usage::totals(conn, &policy, actor, session) {
                    Ok(view) => (
                        Some(serde_json::json!({
                            "turns": view.turns,
                            "model_requests": view.model_requests,
                            "tool_calls": view.tool_calls,
                            "input_tokens": view.input_tokens,
                            "output_tokens": view.output_tokens,
                            "cached_prompt_tokens": view.cached_prompt_tokens,
                        })),
                        None,
                    ),
                    Err(error) => (None, Some(error.to_string())),
                };
            match whcode_app::load_context(conn, &policy, actor, session, budget) {
                Ok(window) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": session,
                        "budget_tokens": budget,
                        "consumed_budget": window.consumed_budget,
                        "items": window.items.iter().map(|item| serde_json::json!({
                            "id": item.id,
                            "role": item.role,
                            "content_ref": item.content_ref,
                            "token_count": item.token_count,
                            "ts_us": item.ts_us,
                        })).collect::<Vec<_>>(),
                        "sources": window.sources,
                        "truncated_reason": window.truncated_reason,
                        "cache_hit": cache_hit,
                        "cache_hit_error": cache_hit_error,
                        "usage": usage,
                        "usage_error": usage_error,
                        "next_cursor": window.next_cursor.map(|cursor| serde_json::json!({
                            "ts_us": cursor.ts_us,
                            "id": cursor.id,
                        })),
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/usage") => {
            // 用量事实（REC-006／005 增量二）：只读视图聚合，四端同源
            // （`whcode_app::usage::usage_report`，SQL 只在 store）；limit 由 store 侧
            // 钳制到 `MAX_USAGE_ROWS`，会话不存在返回零报告而非错误。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let limit = match query_value("limit") {
                None => whcode_app::usage::DEFAULT_USAGE_TURNS,
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) => parsed,
                    Err(_) => {
                        return error_response(&WhError::parse_error("limit 取值不是非负整数"));
                    }
                },
            };
            match whcode_app::usage::usage_report(conn, &policy, actor, session, limit) {
                Ok(report) => HttpResponse::json(
                    200,
                    &serde_json::json!({
                        "schema_version": whcode_domain::SCHEMA_VERSION,
                        "session_id": report.session_id,
                        "totals": {
                            "turns": report.totals.turns,
                            "model_requests": report.totals.model_requests,
                            "tool_calls": report.totals.tool_calls,
                            "input_tokens": report.totals.input_tokens,
                            "output_tokens": report.totals.output_tokens,
                            "cached_prompt_tokens": report.totals.cached_prompt_tokens,
                        },
                        "turns": report.turns.iter().map(|turn| serde_json::json!({
                            "turn_id": turn.turn_id,
                            "status": turn.status,
                            "termination_reason": turn.termination_reason,
                            "iterations": turn.iterations,
                            "model_requests": turn.model_requests,
                            "tool_calls": turn.tool_calls,
                            "input_tokens": turn.input_tokens,
                            "output_tokens": turn.output_tokens,
                            "cached_prompt_tokens": turn.cached_prompt_tokens,
                            "started_at_us": turn.started_at_us,
                            "completed_at_us": turn.completed_at_us,
                        })).collect::<Vec<_>>(),
                    }),
                ),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/diff") => {
            // diff 预览（FR-622／174.2）：与 TUI／GUI 同一 converge_differences 路径，
            // 有界 ≤200 行 + truncated 标记；未选会话与数据源失败按错误语义区分。
            // 折叠（T446／FR-817）：`expanded` 缺省折叠；`folded` 复用 app 同一口径
            // （`whcode_app::diff_fold`），与 GUI diff 视图同语义——变更行全留、
            // 上下文只留变更前后与首尾若干行，其余连续上下文折叠为计数行。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let expanded = matches!(query_value("expanded"), Some("1" | "true"));
            match whcode_app::overview::converge_differences(conn, &policy, actor, session) {
                Ok(view) => {
                    let folded =
                        whcode_app::diff_fold::fold_diff_lines(&view.differences, expanded)
                            .iter()
                            .map(|row| match row {
                                whcode_app::diff_fold::DiffRenderRow::Line { marker, text } => {
                                    serde_json::json!({ "marker": marker, "text": text })
                                }
                                whcode_app::diff_fold::DiffRenderRow::Folded(count) => {
                                    serde_json::json!({ "folded": count })
                                }
                            })
                            .collect::<Vec<_>>();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": view.session_id,
                            "task_count": view.task_count,
                            "pass_count": view.pass_count,
                            "fail_count": view.fail_count,
                            "not_tested_count": view.not_tested_count,
                            "truncated": view.truncated,
                            "expanded": expanded,
                            "differences": view.differences.iter().map(|line| serde_json::json!({
                                "marker": line.marker,
                                "text": line.text,
                            })).collect::<Vec<_>>(),
                            "folded": folded,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/automation") => {
            // 定时任务只读列表（T450／FR-821）：与 CUI `automation list` 同口径，纯读
            // `whcode_app::automation::load`（不写不调度）。空工作区返回 `{"tasks":[],"count":0}`
            // （FR-622“正确的空”，非错误）。surface `automation.list` 复用 `session.read` 能力；
            // 本读面经 `show_session` 做会话存在性＋能力鉴权（与相邻只读端点同口径），
            // 任务数据本身为工作区级、不随会话过滤。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            if let Err(error) = whcode_app::show_session(conn, &policy, actor, session) {
                return error_response(&error);
            }
            match whcode_app::automation::load(conn) {
                Ok(scheduler) => {
                    let tasks: Vec<serde_json::Value> = scheduler
                        .tasks()
                        .iter()
                        .map(|task| {
                            let spec = &task.spec;
                            serde_json::json!({
                                "id": spec.id,
                                "enabled": task.enabled,
                                "interval_ms": spec.interval_ms,
                                "first_run_ms": spec.first_run_ms,
                                "idle_only": spec.idle_only,
                                "max_retries": spec.max_retries,
                                "last_slot": task.last_slot,
                                "attempts": task.attempts,
                                "has_prompt": !spec.prompt.is_empty(),
                            })
                        })
                        .collect();
                    let count = tasks.len();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "tasks": tasks,
                            "count": count,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/events/export") => {
            // 事件导出（FR-205／174.3）：复用 `events_export` 与 CUI 同一口径；
            // JSONL 首行注明追踪级别与脱敏策略（不引 CUI crate，本地渲染同形输出）。
            let Some(session) = query_value("session") else {
                return error_response(&WhError::invalid_state("缺 session 参数"));
            };
            let after = query_value("after")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            let format = query_value("format").unwrap_or("json");
            if format != "json" && format != "jsonl" {
                return error_response(&WhError::parse_error("format 仅支持 json 与 jsonl"));
            }
            let limit = match query_value("limit") {
                Some(raw) => match raw.parse::<usize>() {
                    Ok(parsed) if (1..=1000).contains(&parsed) => parsed,
                    Ok(_) => {
                        return error_response(&WhError::invalid_state(
                            "limit 须在 1..=1000（有界导出）",
                        ));
                    }
                    Err(_) => {
                        return error_response(&WhError::parse_error("limit 取值不是非负整数"));
                    }
                },
                None => 1000,
            };
            match whcode_app::events_export(
                conn,
                &policy,
                actor,
                session,
                after,
                limit,
                TraceLevel::default(),
            ) {
                Ok(export) => {
                    if format == "jsonl" {
                        let header = serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "session_id": export.session_id,
                            "trace_level": export.trace_level,
                            "redacted": export.redacted,
                            "integrity": export.integrity.to_json(),
                            "count": export.events.len(),
                        });
                        let mut lines = vec![header.to_string()];
                        for event in &export.events {
                            match serde_json::to_string(event) {
                                Ok(line) => lines.push(line),
                                Err(err) => {
                                    return error_response(&WhError::parse_error(format!(
                                        "事件序列化失败：{err}"
                                    )));
                                }
                            }
                        }
                        HttpResponse {
                            status: 200,
                            headers: vec![(
                                "content-type".to_string(),
                                "application/x-ndjson".to_string(),
                            )],
                            body: lines.join("\n").into_bytes(),
                        }
                    } else {
                        HttpResponse::json(200, &serde_json::to_value(&export).unwrap_or_default())
                    }
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/i18n") => {
            // 文本层下发（FR-615，批次 3）：locale 参数优先，其次 Accept-Language。
            let locale = query_value("locale")
                .map(str::trim)
                .filter(|locale| !locale.is_empty())
                .map(str::to_string)
                .or_else(|| preferred_locale(request))
                .unwrap_or_else(|| default_locale.to_string());
            let texts = whcode_domain::i18n::I18n::load(
                &locale,
                whcode_domain::i18n::LocaleSource::Explicit,
            );
            HttpResponse::json(
                200,
                &serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "locale": texts.locale,
                    "rtl": whcode_domain::i18n::is_rtl_locale(&texts.locale),
                    "entries": texts.entries(),
                }),
            )
        }
        (Method::Get, "/ws") => {
            // WebSocket 升级：Origin 校验（安全层已做）+ Sec-WebSocket-Key。
            let Some(key) = request.header("sec-websocket-key") else {
                return error_response(&WhError::invalid_state(
                    "WebSocket 升级缺 Sec-WebSocket-Key（RFC 6455）",
                ));
            };
            HttpResponse::websocket_upgrade(&ws::accept_key(key))
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
