//! 会话分享面（T474／FR-844）：路径校验与三组响应构造辅助 + `/api/sessions/share*` 路由
//! （006 SA-002 从 `api.rs` 按面拆出）。

use super::*;

/// 分享导出路径：工作区相对路径 → 工作区内绝对路径（T474／FR-844）。
///
/// 词法检查拒绝绝对路径、`..`、根与盘符前缀；随后从目标向上找最近的已存在祖先，
/// `canonicalize` 后校验仍以工作区根为前缀（符号链接逃逸同样被拒）。目标与中间目录
/// 通常尚不存在（父目录由原子写盘创建），因此不能用目标自身的规范路径校验。
pub(crate) fn resolve_share_out(workspace_root: &Path, raw: &str) -> Result<PathBuf, WhError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WhError::invalid_state("分享导出路径不得为空"));
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute()
        || candidate.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(WhError::invalid_state(
            "分享导出路径必须是工作区相对路径（拒绝绝对路径与 ..）",
        ));
    }
    let canonical_root = std::fs::canonicalize(workspace_root)
        .map_err(|err| WhError::invalid_state(format!("工作区根不可访问：{err}")))?;
    let joined = canonical_root.join(candidate);
    let mut probe = joined.as_path();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            return Err(WhError::invalid_state("分享导出路径没有可用的上级目录"));
        };
        suffix.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            return Err(WhError::invalid_state("分享导出路径没有可用的上级目录"));
        };
        probe = parent;
    }
    let canonical_existing = std::fs::canonicalize(probe)
        .map_err(|err| WhError::invalid_state(format!("路径不可访问：{err}")))?;
    if !canonical_existing.starts_with(&canonical_root) {
        return Err(WhError::invalid_state("分享导出路径越出工作区根（拒绝）"));
    }
    let mut resolved = canonical_existing;
    for name in suffix.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

/// 会话分享预检（T474／FR-844）：材料计数、降级摘要与确认令牌；不写盘。
pub(crate) fn share_plan_response(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let session = body_str(body, "session")?.to_string();
    let plan = whcode_app::share::plan_session(conn, policy, actor, &session)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "dry_run": true,
            "session_id": plan.session_id,
            "events": plan.events,
            "tasks": plan.tasks,
            "truncated": plan.truncated,
            "degraded": plan.degraded,
            "confirmation": plan.confirmation,
        }),
    ))
}

/// 会话分享导出（T474／FR-844）：`confirmation` 必须等于按当前材料重算的令牌；
/// 不符即拒绝且不写盘。`out` 为工作区相对路径，父目录可创建，目标已存在由 app 层拒绝。
pub(crate) fn share_export_response(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let session = body_str(body, "session")?.to_string();
    let out = body_str(body, "out")?.to_string();
    let confirmation = body_str(body, "confirmation")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享导出需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &out)?;
    let export = whcode_app::share::export_session_confirmed(
        conn,
        policy,
        actor,
        &session,
        &path,
        now_ms()?,
        &confirmation,
    )?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "path": export.path,
            "sha256": export.sha256,
            "bytes": export.bytes,
            "events": export.events,
            "tasks": export.tasks,
            "truncated": export.truncated,
            "redacted": export.redacted,
            "trace_level": export.trace_level,
            "degraded": export.degraded,
        }),
    ))
}

/// 分享撤销预检（T474／FR-844）：校验目标确为分享包并给出确认令牌；不删除文件。
pub(crate) fn share_revoke_plan_response(
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let raw = body_str(body, "path")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享撤销需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &raw)?;
    let plan = whcode_app::share::plan_revoke(policy, actor, &path)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "dry_run": true,
            "path": plan.path,
            "bytes": plan.bytes,
            "confirmation": plan.confirmation,
        }),
    ))
}

/// 分享撤销（T474／FR-844）：`confirmation` 必须等于当前文件重算的自校验和；
/// 不符即拒绝且不删除。`path` 为工作区相对路径（同导出越界口径）。
pub(crate) fn share_revoke_response(
    policy: &dyn Policy,
    actor: &Actor,
    workspace_root: Option<&Path>,
    body: &serde_json::Value,
) -> Result<HttpResponse, WhError> {
    let raw = body_str(body, "path")?.to_string();
    let confirmation = body_str(body, "confirmation")?.to_string();
    let workspace_root = workspace_root.ok_or_else(|| {
        WhError::invalid_state("分享撤销需要工作区根（装配根未注入 workspace_root）")
    })?;
    let path = resolve_share_out(workspace_root, &raw)?;
    let revoked = whcode_app::share::revoke_export_confirmed(policy, actor, &path, &confirmation)?;
    Ok(HttpResponse::json(
        200,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "path": revoked.path,
            "bytes": revoked.bytes,
        }),
    ))
}

/// 会话分享面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_share(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    workspace_root: Option<&std::path::Path>,
) -> HttpResponse {
    let policy = DefaultPolicy;
    match (request.method, route) {
        (Method::Post, "/api/sessions/share/plan") => {
            // 两段式分享（T474／FR-844）：缺省只预检，材料计数＋降级摘要＋确认令牌，不写盘。
            match json_body(request)
                .and_then(|body| share_plan_response(conn, &policy, actor, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/export") => {
            // 带确认令牌才写盘；`out` 必须是工作区相对路径（拒绝绝对路径与 .. 越界）。
            match json_body(request)
                .and_then(|body| share_export_response(conn, &policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/revoke/plan") => {
            // 撤销预检：只校验分享包并给令牌，不删除。
            match json_body(request)
                .and_then(|body| share_revoke_plan_response(&policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/sessions/share/revoke") => {
            // 带确认令牌才删除；只接受通过分享包格式与自校验和校验的文件。
            match json_body(request)
                .and_then(|body| share_revoke_response(&policy, actor, workspace_root, &body))
            {
                Ok(response) => response,
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
