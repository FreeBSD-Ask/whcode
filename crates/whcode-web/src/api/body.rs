//! Web API 的请求体与响应辅助（偏好语言、时间、不是支持响应、JSON 体读取、开关/整数解析、
//! turn 请求构造；006 SA-002 从 `api.rs` 拆出）。

use super::*;

/// 从 `Accept-Language` 提取首选语言标签（取第一段，忽略 q 权重——完整协商属后续）。
pub(crate) fn preferred_locale(request: &HttpRequest) -> Option<String> {
    let accept = request.header("accept-language")?;
    let first = accept.split(',').next()?.split(';').next()?.trim();
    (!first.is_empty()).then(|| first.to_string())
}

/// 当前时间（毫秒）；时钟异常返回内部错误而不是静默用 0。
///
/// 时间来源统一为 [`whcode_domain::time::now_ms`]（全仓单一时间语义）。该函数在系统
/// 时钟早于 Unix 纪元时饱和为 `0` 并声明调用方不得把 `0` 当作真实时间；本处按既有
/// `Result` 契约把 `0` 判为时钟异常并报错，保持原行为。
pub(crate) fn now_ms() -> Result<u64, WhError> {
    let now = whcode_domain::time::now_ms();
    if now == 0 {
        return Err(WhError::internal("系统时钟异常：时间早于 Unix 纪元"));
    }
    Ok(now)
}

/// 501 `not_supported` 响应（FR-620、ADR-032）：已登记但 Web 端预留/排除的能力。
///
/// details 由登记表驱动（`surface_id` + Web 端状态码 + 里程碑/理由码）；message 只
/// 说明“能力未在该端提供”与里程碑/理由码，**不回显内部路径细节**（路径可经登记表
/// 公开查询，不作为错误正文）。
/// 测试辅助（FR-620 机制级验证用）：私有响应构造器的可见出口。
#[cfg(test)]
pub(crate) fn not_supported_response_for_test(surface_id: &str, support: &Support) -> HttpResponse {
    not_supported_response(surface_id, support)
}

pub(crate) fn not_supported_response(surface_id: &str, support: &Support) -> HttpResponse {
    let mut details = serde_json::json!({
        "surface_id": surface_id,
        "state": support.state_code(),
    });
    let message = match support {
        Support::Reserved { milestone } => {
            details["milestone"] = serde_json::json!(milestone);
            format!("该能力未在 Web 端提供（预留，里程碑 {milestone}）")
        }
        Support::Excluded { reason } => {
            details["reason_code"] = serde_json::json!(reason.as_str());
            format!(
                "该能力未在 Web 端提供（已登记排除，理由码 {}）",
                reason.as_str()
            )
        }
        _ => format!("该能力未在 Web 端提供（{}）", support.state_code()),
    };
    HttpResponse::json(
        501,
        &serde_json::json!({
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "code": "not_supported",
            "message": message,
            "retryable": false,
            "details": details,
        }),
    )
}

/// 写命令的请求体：必须是 JSON 对象（§8.1：写操作只走 POST + JSON）。
pub fn json_body(request: &HttpRequest) -> Result<serde_json::Value, WhError> {
    let value: serde_json::Value = serde_json::from_slice(&request.body)
        .map_err(|err| WhError::parse_error(format!("请求体不是合法 JSON：{err}")))?;
    if !value.is_object() {
        return Err(WhError::parse_error("请求体必须是 JSON 对象"));
    }
    Ok(value)
}

/// 取非空字符串字段；缺失/空白按“缺参数”处理（错误可操作）。
pub fn body_str<'a>(body: &'a serde_json::Value, field: &str) -> Result<&'a str, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| WhError::invalid_state(format!("缺 {field} 参数（非空字符串）")))
}

/// `GoalView` 的 JSON 形状（T447 写面统一返回）。
pub fn goal_payload(view: &whcode_app::GoalView) -> serde_json::Value {
    serde_json::json!({
        "text": view.text,
        "status": view.status,
        "seq": view.seq,
        "verify": view.verify,
    })
}

/// 取布尔字段（不把字符串 "true" 当布尔——显式拒绝比猜测更安全）。
pub(crate) fn body_bool(body: &serde_json::Value, field: &str) -> Result<bool, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| WhError::parse_error(format!("{field} 必须是布尔值 true/false")))
}

/// 取整数字段。
pub(crate) fn body_i64(body: &serde_json::Value, field: &str) -> Result<i64, WhError> {
    body.get(field)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| WhError::parse_error(format!("{field} 必须是整数")))
}

/// 取可选的非空字符串字段（缺失／空白返回 `None`，不把空串当有效覆盖）。
pub fn optional_body_str<'a>(body: &'a serde_json::Value, field: &str) -> Option<&'a str> {
    body.get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 从请求体构造 turn 请求（`/api/llm/run` 与 serve 工作线程拦截共用，ADR-058 §2.7）。
///
/// 单一构造器的目的：两条入口（同步路由与工作线程拦截）字段完全同形，分开各写一份
/// 会在后续加字段时漂移。三必填（session/provider/prompt）缺失或空白即
/// `invalid_state`；可选项缺省保持 `None`；`iterations_limit`/`budget_tokens` 在请求
/// 面固定为 `None`（只可调低，默认值取引擎常量）。
///
/// `attachment_ids`（T463／ADR-128）为附件暂存中的 ID 列表：`stash` 为 `None` 时显式
/// 拒绝（上传通道未接线），不静默丢弃附件。
///
/// # Errors
///
/// 必填缺失、`attachment_ids` 形状非法或附件不存在／已过期时返回结构化错误。
pub fn turn_request_from_body(
    body: &serde_json::Value,
    workspace_root: Option<&std::path::Path>,
    stash: Option<&crate::attachments::AttachmentStash>,
) -> Result<whcode_app::turn::TurnRequest, WhError> {
    let session = body_str(body, "session")?;
    let attachments = match attachment_ids_from_body(body)? {
        ids if ids.is_empty() => Vec::new(),
        ids => {
            let stash = stash.ok_or_else(|| {
                WhError::invalid_state(
                    "请求带附件但附件暂存未接线：请经 serve 的 POST /api/attachments 上传",
                )
            })?;
            stash.resolve(session, &ids)?
        }
    };
    Ok(whcode_app::turn::TurnRequest {
        session_id: session.to_string(),
        provider: body_str(body, "provider")?.to_string(),
        prompt: body_str(body, "prompt")?.to_string(),
        model: optional_body_str(body, "model").map(str::to_string),
        max_tokens: body.get("max_tokens").and_then(serde_json::Value::as_u64),
        thinking_level: optional_body_str(body, "thinking_level").map(str::to_string),
        request_id: optional_body_str(body, "request_id").map(str::to_string),
        iterations_limit: None,
        budget_tokens: None,
        workspace_root: workspace_root.map(std::path::Path::to_path_buf),
        depth: 0,
        steer: None,
        attachments,
        // z.A.001：客户端身份只认请求体显式携带的 `clientId`，原样校验透传；
        // 连接级身份（ClientId(u64)）与地址／User-Agent 一律不代填。
        client_id: match body.get("clientId").and_then(serde_json::Value::as_str) {
            Some(raw) => Some(InputClientId::parse(raw)?),
            None => None,
        },
        // z.B.012：工具搜索由请求体显式开启（缺省关闭，与上游 CLI 缺省 off 一致）。
        tool_search: body
            .get("toolSearch")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        // z.A.001／FR-810：编辑重发的替换类型（普通发送缺席，不伪造编辑来源）。
        replacement_kind: replacement_kind_from_body(body)?,
    })
}

/// 解析编辑重发的替换类型（z.A.001／FR-810）。
///
/// 显式 `replacementKind` 优先；旧客户端只带 `editOriginalKind` 时按 4.2.0 兼容规则
/// 解析（bare Goal objective 保持 Goal）。非文本意图由 serve 的意图分派执行；本构造器
/// 在分派接线前对非文本值显式拒绝（不把命令文本当提示词运行，也不伪造已执行）。
pub(crate) fn replacement_kind_from_body(
    body: &serde_json::Value,
) -> Result<Option<whcode_app::intent::ReplacementInputKind>, WhError> {
    use whcode_app::intent::{OriginalInputKind, ReplacementInputKind, resolve_replacement_kind};
    let kind = if let Some(value) = body.get("replacementKind") {
        let raw = value
            .as_str()
            .ok_or_else(|| WhError::parse_error("replacementKind 必须是字符串"))?;
        ReplacementInputKind::parse(raw)
            .ok_or_else(|| WhError::parse_error(format!("未知 replacementKind：{raw}")))?
    } else if let Some(value) = body.get("editOriginalKind") {
        let raw = value
            .as_str()
            .ok_or_else(|| WhError::parse_error("editOriginalKind 必须是字符串"))?;
        let original = OriginalInputKind::parse(raw)
            .ok_or_else(|| WhError::parse_error(format!("未知 editOriginalKind：{raw}")))?;
        resolve_replacement_kind(body_str(body, "prompt")?, None, original)
    } else {
        return Ok(None);
    };
    // 非文本意图由 serve 的意图分派执行（Goal 走命令面、压缩走手动压缩、
    // 副会话选区派生）；本构造器只负责解析与透传，不在这里拒绝。
    Ok(Some(kind))
}

/// 取可选 `attachment_ids`（附件暂存 ID 数组；缺失即空，形状非法即显式拒绝）。
///
/// `pub` 供 serve 工作线程拦截路径复用（与 `turn_request_from_body` 同一构造口径）。
pub fn attachment_ids_from_body(body: &serde_json::Value) -> Result<Vec<String>, WhError> {
    let Some(value) = body.get("attachment_ids") else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| WhError::parse_error("attachment_ids 必须是字符串数组"))?;
    array
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .ok_or_else(|| WhError::parse_error("attachment_ids 项必须是非空字符串"))
        })
        .collect()
}
