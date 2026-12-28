//! LLM 调用面路由（模型目录／run／取消／附件上传；006 SA-002 从 `api.rs` 按面拆出）。

use super::*;

/// 装配根未注入 LLM 上下文时的结构化错误（不伪装成功，也不以 404 掩盖已登记能力）。
fn llm_not_wired() -> WhError {
    WhError::invalid_state(
        "LLM 面未接线：装配根未注入 LLM 上下文；请设置 WHCODE_LLM_PROFILES（仓库外剖面 JSON）\
         后重启 serve --web（ADR-031：无剖面即无请求，默认离线）",
    )
}

/// LLM 调用面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_llm(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    llm: Option<&whcode_app::llm::LlmContext<'_>>,
    workspace_root: Option<&std::path::Path>,
    mut attachments: Option<&mut crate::attachments::AttachmentStash>,
) -> HttpResponse {
    let policy = DefaultPolicy;
    match (request.method, route) {
        (Method::Get, "/api/llm/models") => {
            // 模型目录（T286／FR-773）：只读、无网络、不含凭据与端点；选择器与 badge 的数据源。
            // 未接线／未配置剖面走结构化错误（不返回空清单冒充“没有可用模型”）。
            let Some(llm) = llm else {
                return error_response(&llm_not_wired());
            };
            match whcode_app::llm::model_catalogue(&policy, actor, llm) {
                Ok(profiles) => {
                    let profiles: Vec<serde_json::Value> = profiles
                        .iter()
                        .map(|profile| {
                            serde_json::json!({
                                "name": profile.name,
                                "protocol": profile.protocol,
                                "default_model": profile.default_model,
                                "models": profile.models.iter().map(|option| {
                                    serde_json::json!({
                                        "id": option.id,
                                        "label": option.label,
                                        "capabilities": option.capabilities,
                                        "thought_levels": option.thought_levels.iter().map(|level| {
                                            serde_json::json!({
                                                "value": level.value,
                                                "label": level.label,
                                            })
                                        }).collect::<Vec<_>>(),
                                        "thought_level_default": option.thought_level_default,
                                    })
                                }).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    HttpResponse::json(
                        200,
                        &serde_json::json!({
                            "schema_version": whcode_domain::SCHEMA_VERSION,
                            "profiles": profiles,
                        }),
                    )
                }
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/llm/run") => {
            // 真实调用（T167）：权限、会话、剖面、凭据与流式收集都在应用层；
            // Web 只做请求体解析与信封输出。剖面注册表来自装配根（ADR-031 决策 1）。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(llm) = llm else {
                    return Err(llm_not_wired());
                };
                let body = json_body(request)?;
                let attachment_ids = attachment_ids_from_body(&body)?;
                // T466／FR-836：workspace 根由 turn 按会话 cwd 解析；此处传全局根。
                let turn_request =
                    turn_request_from_body(&body, workspace_root, attachments.as_deref())?;
                let outcome = whcode_app::turn::run_turn(
                    conn,
                    &policy,
                    actor,
                    llm,
                    &turn_request,
                    now_ms()?,
                )?;
                // 附件一次性消费：turn 成功后从暂存移除（失败保留供重试）。
                if let Some(stash) = attachments.as_deref_mut() {
                    stash.remove(&turn_request.session_id, &attachment_ids);
                }
                serde_json::to_value(&outcome)
                    .map_err(|err| WhError::internal(format!("LLM 结果序列化失败：{err}")))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/attachments") => {
            // 附件上传通道（T463／ADR-128）：请求体上限 1 MiB 与附件单件上限 5 MiB 之间
            // 的桥。校验后存入进程内有界暂存，`/api/llm/run` 以 `attachment_ids` 引用。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(stash) = attachments.as_deref_mut() else {
                    return Err(WhError::invalid_state(
                        "附件上传未接线：装配根未注入附件暂存（仅 serve 进程内提供）",
                    ));
                };
                let body = json_body(request)?;
                let session = body_str(&body, "session")?;
                // 会话必须存在且在调用方权限内——不把附件存给不存在的会话。
                whcode_app::session::show_session(conn, &policy, actor, session)?;
                let name = body_str(&body, "name")?;
                let data = body_str(&body, "data_base64")?;
                let bytes = whcode_app::attachments::decode_upload_base64(data)?;
                let attachment_id = stash.insert(session, name, bytes)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "attachment_id": attachment_id,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/llm/cancel") => {
            // 取消（T167）：标记文件对同机跨进程生效；Web 单线程服务无法在同请求内互相取消。
            let result = (|| -> Result<serde_json::Value, WhError> {
                let Some(llm) = llm else {
                    return Err(llm_not_wired());
                };
                let body = json_body(request)?;
                let request_id = body_str(&body, "request_id")?;
                let outcome = whcode_app::llm::cancel(&policy, actor, llm, request_id)?;
                serde_json::to_value(&outcome)
                    .map_err(|err| WhError::internal(format!("取消失败结果序列化失败：{err}")))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
