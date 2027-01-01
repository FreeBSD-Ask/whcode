//! # 会话分享脱敏导出（T261／FR-752；proposal-v3 P3.6）
//!
//! 把一个会话导出为**本地文件**，供离线分享：会话元数据＋任务清单＋事件流。
//! 纪律：
//!
//! - **只脱敏、不提供 full 选项**：事件载荷一律经 `whcode_llm::trace::sanitize`
//!   的 `redacted` 级处理（字段名与值模式命中即换 `[REDACTED]`），并随包注明
//!   `trace_level = "redacted"` 与 `redacted = true`；
//! - **无上传、无联网**：只读库＋`std::fs` 原子写盘，不调用任何网络栈；
//! - **自校验和**：`sha256` 覆盖 `body` 的规范 JSON（键按字典序、紧凑编码）；
//!   校验时对 `body` 重新规范化后求值，与文件排版无关；
//! - **有界**：事件 ≤ [`MAX_SHARE_EVENTS`]、任务 ≤ `MAX_SESSION_TASKS`、
//!   文件 ≤ [`MAX_SHARE_BYTES`]；超限显式 `truncated`（事件）或拒绝写盘（字节）；
//! - **不覆盖**：目标已存在即拒绝；原子写盘沿用证书落盘口径（同目录临时文件＋
//!   `sync_all`＋`rename`）。
//!
//! 已知限制（威胁模型见 ADR-057）：标题、任务标题与验收条件、事件正文属自由文本，
//! 脱敏只识别字段名与已知令牌模式；自由文本中的秘密需分享者自行复核。

use std::fs::File;
use std::io::Read;
use std::path::Path;

use duckdb::Connection;
use serde::Serialize;
use serde_json::{Value, json};
use whcode_domain::{ErrorCode, TraceLevel, WhError};
use whcode_store::query::EventRow;

use crate::authz::{Actor, Capability, Policy, require};
use crate::events::{EXPORT_PAGE_LIMIT, events_export};

/// 分享包 schema 版本（结构破坏性变更时递增）。
pub const SHARE_SCHEMA_VERSION: u32 = 1;
/// 单次分享的事件上限（超出显式 `truncated`，计数不伪造）。
pub const MAX_SHARE_EVENTS: usize = 2_000;
/// 分享包字节上限（规范 JSON 主体；超限拒绝写盘，不静默截断）。
pub const MAX_SHARE_BYTES: usize = 16 * 1024 * 1024;
/// 降级摘要最多列出的条目数（跨分组共享；其余只计数量）。
pub const MAX_SHARE_ISSUES: usize = 5;
/// 分享包文件字节上限（含外层 `sha256` 包装与排版；撤销时读取同口径）。
pub const MAX_SHARE_FILE_BYTES: usize = 32 * 1024 * 1024;

/// 分享降级问题类别；枚举顺序即分组展示顺序（文件类在前）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareIssueKind {
    /// 文件没有进入分享包（只有引用）。
    UnuploadedFile,
    /// 内容仍在包内，但以简化形式显示（已脱敏）。
    SimplifiedDisplay,
}

impl ShareIssueKind {
    /// 稳定字符串（JSON 与展示共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnuploadedFile => "unuploaded_file",
            Self::SimplifiedDisplay => "simplified_display",
        }
    }
}

/// 一条降级问题（只写事件序号与类别，不复述文件路径或正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareIssue {
    /// 类别。
    pub kind: ShareIssueKind,
    /// 有界说明（不含凭据与正文）。
    pub detail: String,
}

/// 一个降级分组（空组不生成）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShareIssueGroup {
    /// 分组类别。
    pub kind: &'static str,
    /// 该组总条数（可能大于 `items`）。
    pub count: usize,
    /// 本组列出的条目（受全局上限约束）。
    pub items: Vec<String>,
}

/// 跨文件／文件的降级摘要：最多 [`MAX_SHARE_ISSUES`] 条，其余只计数量。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ShareIssueSummary {
    /// 非空分组，按文件类在前排列。
    pub groups: Vec<ShareIssueGroup>,
    /// 因上限未列出的条数。
    pub omitted: usize,
}

impl ShareIssueSummary {
    /// 摘要里的总问题数（含未列出项）。
    #[must_use]
    pub fn total(&self) -> usize {
        self.groups.iter().map(|group| group.count).sum()
    }
}

/// 汇总降级问题：按类别分组、文件类在前、全局最多 5 条，其余计入 `omitted`。
#[must_use]
pub fn summarize_share_issues(issues: &[ShareIssue]) -> ShareIssueSummary {
    let mut ordered: Vec<&ShareIssue> = issues.iter().collect();
    ordered.sort_by_key(|issue| issue.kind);
    let mut groups: Vec<ShareIssueGroup> = Vec::new();
    let mut slots = MAX_SHARE_ISSUES;
    for issue in ordered {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.kind == issue.kind.as_str())
        {
            group.count += 1;
            if slots > 0 {
                group.items.push(issue.detail.clone());
                slots -= 1;
            }
        } else if slots > 0 {
            groups.push(ShareIssueGroup {
                kind: issue.kind.as_str(),
                count: 1,
                items: vec![issue.detail.clone()],
            });
            slots -= 1;
        } else {
            groups.push(ShareIssueGroup {
                kind: issue.kind.as_str(),
                count: 1,
                items: Vec::new(),
            });
        }
    }
    let total: usize = groups.iter().map(|group| group.count).sum();
    let listed: usize = groups.iter().map(|group| group.items.len()).sum();
    ShareIssueSummary {
        groups,
        omitted: total - listed,
    }
}

/// 从已脱敏的导出事件收集降级问题：出现 `[REDACTED]` 记简化显示；
/// `artifact`／`attachment` 键的非空引用记未上传文件。每个事件每类只记一条。
#[must_use]
pub fn collect_share_issues(events: &[Value]) -> Vec<ShareIssue> {
    let mut issues = Vec::new();
    for event in events {
        let seq = event["seq"].as_i64().unwrap_or(0);
        let mut kinds = std::collections::BTreeSet::new();
        scan_payload(&event["payload"], &mut kinds);
        for kind in kinds {
            let detail = match kind {
                ShareIssueKind::UnuploadedFile => {
                    format!("事件 {seq} 引用的文件未随包上传")
                }
                ShareIssueKind::SimplifiedDisplay => {
                    format!("事件 {seq} 的部分内容已脱敏，以简化形式显示")
                }
            };
            issues.push(ShareIssue { kind, detail });
        }
    }
    issues
}

fn scan_payload(value: &Value, kinds: &mut std::collections::BTreeSet<ShareIssueKind>) {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let lower = key.to_ascii_lowercase();
                if (lower.contains("artifact") || lower.contains("attachment")) && !item.is_null() {
                    kinds.insert(ShareIssueKind::UnuploadedFile);
                }
                scan_payload(item, kinds);
            }
        }
        Value::Array(items) => {
            for item in items {
                scan_payload(item, kinds);
            }
        }
        Value::String(text) if text == "[REDACTED]" => {
            kinds.insert(ShareIssueKind::SimplifiedDisplay);
        }
        _ => {}
    }
}

/// 导出结果（写盘后的可核验摘要）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShareExport {
    /// 落盘路径（原样回显）。
    pub path: String,
    /// 规范 JSON 主体的 SHA-256（小写十六进制）。
    pub sha256: String,
    /// 文件字节数（含外层包装与排版）。
    pub bytes: usize,
    /// 导出事件数（≤ [`MAX_SHARE_EVENTS`]）。
    pub events: usize,
    /// 导出任务数（≤ [`whcode_store::tasks::MAX_SESSION_TASKS`]）。
    pub tasks: usize,
    /// 事件是否因上限被截断（显式，不静默）。
    pub truncated: bool,
    /// 是否已脱敏（固定为真：本入口不提供 full）。
    pub redacted: bool,
    /// 追踪级别（固定 `redacted`）。
    pub trace_level: String,
    /// 降级问题总数（文件未上传／简化显示；0 表示无降级）。
    pub degraded: usize,
}

/// 导出会话分享包到本地文件。
///
/// # Errors
///
/// 缺 [`Capability::SessionRead`]、会话不存在、目标已存在/路径非法、超过字节上限
/// 或读写失败时返回 [`WhError`]。
/// 分享预检计划（二次确认的前置结果；不含正文与凭据）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharePlan {
    /// 会话 ID（仅本地返回，不写入分享包）。
    pub session_id: String,
    /// 将导出的事件数。
    pub events: usize,
    /// 将导出的任务数。
    pub tasks: usize,
    /// 事件是否因上限截断。
    pub truncated: bool,
    /// 降级摘要（两类分组、最多 5 条、其余计 omitted）。
    pub degraded: ShareIssueSummary,
    /// 确认令牌：材料（会话、事件、任务、截断、降级）变化即失配。
    pub confirmation: String,
}

/// 一次分享导出的材料（预检与确认共用同一收集路径）。
struct ShareMaterials {
    session: whcode_store::SessionRow,
    events: Vec<Value>,
    tasks: Vec<Value>,
    truncated: bool,
    issues: Vec<ShareIssue>,
}

impl ShareMaterials {
    /// 确认令牌：对材料规范 JSON 求 SHA-256；不写入分享包。
    fn confirmation(&self) -> Result<String, WhError> {
        let issues: Vec<(&str, &str)> = self
            .issues
            .iter()
            .map(|issue| (issue.kind.as_str(), issue.detail.as_str()))
            .collect();
        let canonical = canonicalize(&json!({
            "session": self.session.id,
            "events": self.events,
            "tasks": self.tasks,
            "truncated": self.truncated,
            "issues": issues,
        }));
        let bytes = serde_json::to_vec(&canonical).map_err(|err| {
            WhError::new(ErrorCode::Internal, format!("分享材料序列化失败：{err}"))
        })?;
        Ok(crate::cert::sha256_hex(&bytes))
    }

    /// 分享包主体：会话元数据（不含会话 ID）、任务、事件、降级摘要与计数。
    fn body(&self, now_ms: u64) -> Value {
        json!({
            "kind": "whcode-session-share",
            "share_schema_version": SHARE_SCHEMA_VERSION,
            "schema_version": whcode_domain::SCHEMA_VERSION,
            "created_at_ms": now_ms,
            "trace_level": TraceLevel::Redacted.as_str(),
            "redacted": true,
            "session": {
                "title": self.session.title,
                "created_at_ms": self.session.created_at_ms,
                "last_active_at_ms": self.session.last_active_at_ms,
                "model": self.session.model,
                "archived": self.session.archived,
                "status": self.session.status,
                "stage": self.session.stage,
            },
            "tasks": self.tasks,
            "events": self.events,
            "degraded": summarize_share_issues(&self.issues),
            "counts": {
                "tasks": self.tasks.len(),
                "events": self.events.len(),
                "truncated": self.truncated,
            },
        })
    }
}

fn collect_materials(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<ShareMaterials, WhError> {
    let session = whcode_store::get_session(conn, session_id)?.ok_or_else(|| {
        WhError::new(
            ErrorCode::NotFound,
            format!("会话不存在：{session_id}；用 session list 查看现存会话，或核对会话 ID 后重试"),
        )
    })?;
    let (events, truncated) = collect_events(conn, policy, actor, session_id)?;
    let tasks = collect_tasks(conn, session_id)?;
    let issues = collect_share_issues(&events);
    Ok(ShareMaterials {
        session,
        events,
        tasks,
        truncated,
        issues,
    })
}

/// 导出前的预检：材料计数、降级摘要与确认令牌；不写盘。
///
/// # Errors
///
/// 缺 [`Capability::SessionRead`]、会话不存在或读取失败时返回 [`WhError`]。
pub fn plan_session(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<SharePlan, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let materials = collect_materials(conn, policy, actor, session_id)?;
    Ok(SharePlan {
        session_id: materials.session.id.clone(),
        events: materials.events.len(),
        tasks: materials.tasks.len(),
        truncated: materials.truncated,
        degraded: summarize_share_issues(&materials.issues),
        confirmation: materials.confirmation()?,
    })
}

/// 带二次确认的导出：`confirmation` 必须等于本次重新收集材料算出的令牌。
///
/// 预检后材料发生变化（新事件、任务变化、降级变化）或令牌不符时拒绝且不写盘。
///
/// # Errors
///
/// 缺能力、会话不存在、目标已存在／路径非法、确认不符、超过字节上限或读写失败。
pub fn export_session_confirmed(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    out: &Path,
    now_ms: u64,
    confirmation: &str,
) -> Result<ShareExport, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if out.as_os_str().is_empty() {
        return Err(WhError::invalid_state("分享导出必须给出目标文件路径"));
    }
    if out.exists() {
        return Err(WhError::invalid_state(format!(
            "目标文件已存在：{}（不覆盖；换一个路径或先移除）",
            out.display()
        )));
    }
    let materials = collect_materials(conn, policy, actor, session_id)?;
    if materials.confirmation()? != confirmation {
        return Err(WhError::invalid_state(
            "分享材料在预检后已变化（或确认令牌不符）：请重新预检并确认",
        ));
    }
    write_materials(&materials, out, now_ms)
}

fn write_materials(
    materials: &ShareMaterials,
    out: &Path,
    now_ms: u64,
) -> Result<ShareExport, WhError> {
    let body = materials.body(now_ms);
    let canonical = canonicalize(&body);
    let body_bytes = serde_json::to_vec(&canonical)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("分享包序列化失败：{err}")))?;
    if body_bytes.len() > MAX_SHARE_BYTES {
        return Err(WhError::invalid_state(format!(
            "分享包主体 {} 字节超过上限 {MAX_SHARE_BYTES}：请减少事件或改用其他方式导出",
            body_bytes.len()
        )));
    }
    let digest = crate::cert::sha256_hex(&body_bytes);
    let document = json!({ "sha256": digest, "body": canonical });
    let file_bytes = serde_json::to_vec_pretty(&document)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("分享包序列化失败：{err}")))?;
    crate::cert::atomic_write(out, &file_bytes)?;
    Ok(ShareExport {
        path: out.display().to_string(),
        sha256: digest,
        bytes: file_bytes.len(),
        events: materials.events.len(),
        tasks: materials.tasks.len(),
        truncated: materials.truncated,
        redacted: true,
        trace_level: TraceLevel::Redacted.as_str().to_string(),
        degraded: materials.issues.len(),
    })
}

/// 导出会话分享包到本地文件（显式调用即用户确认；UI 流程用
/// [`plan_session`]＋[`export_session_confirmed`]）。
///
/// # Errors
///
/// 缺 [`Capability::SessionRead`]、会话不存在、目标已存在/路径非法、超过字节上限
/// 或读写失败时返回 [`WhError`]。
pub fn export_session(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    out: &Path,
    now_ms: u64,
) -> Result<ShareExport, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if out.as_os_str().is_empty() {
        return Err(WhError::invalid_state("分享导出必须给出目标文件路径"));
    }
    if out.exists() {
        return Err(WhError::invalid_state(format!(
            "目标文件已存在：{}（不覆盖；换一个路径或先移除）",
            out.display()
        )));
    }
    let materials = collect_materials(conn, policy, actor, session_id)?;
    write_materials(&materials, out, now_ms)
}

/// 撤销（删除）本地分享包的预检结果：绑定具体文件的自校验和。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShareRevokePlan {
    /// 待删除文件路径（原样回显）。
    pub path: String,
    /// 文件字节数。
    pub bytes: usize,
    /// 确认令牌＝文件内 body 的规范 JSON SHA-256。
    pub confirmation: String,
}

/// 撤销（删除）本地分享包的确认结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShareRevoke {
    /// 已删除文件路径（原样回显）。
    pub path: String,
    /// 被删除文件字节数。
    pub bytes: usize,
}

/// 读取并校验分享包文件：返回（文件字节数，原 body，自校验和）。
///
/// 只接受本仓库导出格式（`kind = whcode-session-share` 且 sha256 与 body 重算一致），
/// 其它 JSON、被改动或损坏的文件一律拒绝，避免把撤销入口变成任意文件删除。
fn read_share_document(path: &Path) -> Result<(usize, Value, String), WhError> {
    let file = File::open(path).map_err(|err| {
        WhError::new(
            ErrorCode::NotFound,
            format!("分享包不存在或不可读：{}（{err}）", path.display()),
        )
    })?;
    let declared = file
        .metadata()
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("读取分享包元数据失败：{err}")))?
        .len();
    if declared > MAX_SHARE_FILE_BYTES as u64 {
        return Err(WhError::invalid_state(format!(
            "分享包文件超过读取上限 {MAX_SHARE_FILE_BYTES} 字节：拒绝撤销"
        )));
    }
    let mut reader = file.take(MAX_SHARE_FILE_BYTES as u64 + 1);
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("读取分享包失败：{err}")))?;
    if bytes.len() > MAX_SHARE_FILE_BYTES {
        return Err(WhError::invalid_state(format!(
            "分享包文件超过读取上限 {MAX_SHARE_FILE_BYTES} 字节：拒绝撤销"
        )));
    }
    let document: Value = serde_json::from_slice(&bytes)
        .map_err(|_| WhError::invalid_state("目标不是有效的分享包 JSON，拒绝删除"))?;
    let stored = document
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| WhError::invalid_state("目标缺少 sha256，拒绝删除"))?;
    let body = document
        .get("body")
        .ok_or_else(|| WhError::invalid_state("目标缺少 body，拒绝删除"))?;
    if body.get("kind").and_then(Value::as_str) != Some("whcode-session-share") {
        return Err(WhError::invalid_state(
            "目标不是 WHCode 会话分享包，拒绝删除",
        ));
    }
    let canonical = canonicalize(body);
    let canonical_bytes = serde_json::to_vec(&canonical)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("分享包序列化失败：{err}")))?;
    let digest = crate::cert::sha256_hex(&canonical_bytes);
    if digest != stored {
        return Err(WhError::invalid_state(
            "分享包自校验和不符（文件被改动或损坏），拒绝删除",
        ));
    }
    Ok((bytes.len(), canonical, digest))
}

/// 撤销分享包前的预检：校验文件确为分享包并给出确认令牌；不删除文件。
///
/// # Errors
///
/// 缺 [`Capability::SessionRead`]、路径为空、文件不存在／超限／不是本仓库分享包或
/// 自校验和不符时返回 [`WhError`]。
pub fn plan_revoke(
    policy: &dyn Policy,
    actor: &Actor,
    path: &Path,
) -> Result<ShareRevokePlan, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if path.as_os_str().is_empty() {
        return Err(WhError::invalid_state("撤销分享必须给出文件路径"));
    }
    let (bytes, _body, confirmation) = read_share_document(path)?;
    Ok(ShareRevokePlan {
        path: path.display().to_string(),
        bytes,
        confirmation,
    })
}

/// 带二次确认的撤销（删除）：令牌必须等于当前文件重算的自校验和。
///
/// 预检后文件被替换或改动时拒绝且不删除；只删除通过分享包校验的文件。
///
/// # Errors
///
/// 缺能力、路径为空、文件不存在／超限／不是分享包、令牌不符或删除失败时返回
/// [`WhError`]。
pub fn revoke_export_confirmed(
    policy: &dyn Policy,
    actor: &Actor,
    path: &Path,
    confirmation: &str,
) -> Result<ShareRevoke, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    if path.as_os_str().is_empty() {
        return Err(WhError::invalid_state("撤销分享必须给出文件路径"));
    }
    let (bytes, _body, digest) = read_share_document(path)?;
    if digest != confirmation {
        return Err(WhError::invalid_state(
            "分享包在预检后已变化（或确认令牌不符）：请重新预检并确认",
        ));
    }
    std::fs::remove_file(path).map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("删除分享包失败：{}（{err}）", path.display()),
        )
    })?;
    Ok(ShareRevoke {
        path: path.display().to_string(),
        bytes,
    })
}

/// 分页读取事件并按 `redacted` 级脱敏；返回（事件值，是否截断）。
fn collect_events(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<(Vec<Value>, bool), WhError> {
    let mut after_seq = 0_i64;
    let mut events: Vec<Value> = Vec::with_capacity(MAX_SHARE_EVENTS.min(EXPORT_PAGE_LIMIT));
    loop {
        let remaining = MAX_SHARE_EVENTS.saturating_sub(events.len());
        if remaining == 0 {
            break;
        }
        let want = remaining.min(EXPORT_PAGE_LIMIT);
        let page = events_export(
            conn,
            policy,
            actor,
            session_id,
            after_seq,
            want,
            TraceLevel::Redacted,
        )?;
        let received = page.events.len();
        if received == 0 {
            return Ok((events, false));
        }
        for event in page.events {
            after_seq = after_seq.max(event.seq);
            events.push(event_value(event)?);
        }
        if received < want {
            return Ok((events, false));
        }
    }
    // 达到上限后再探测一条：有后续事件才置 truncated（不把“恰好 2000 条”误报为截断）。
    let probe = events_export(
        conn,
        policy,
        actor,
        session_id,
        after_seq,
        1,
        TraceLevel::Redacted,
    )?;
    Ok((events, !probe.events.is_empty()))
}

fn event_value(event: EventRow) -> Result<Value, WhError> {
    let payload: Value = serde_json::from_str(&event.payload_json)
        .map_err(|err| WhError::parse_error(format!("事件 {} 载荷损坏：{err}", event.seq)))?;
    Ok(json!({
        "seq": event.seq,
        "kind": event.kind,
        "ts_us": event.ts_us,
        "persistence_level": event.persistence_level,
        "payload": payload,
    }))
}

/// 任务清单（元数据＋验收条件；解析失败用 `acceptance_valid = false` 显式区分）。
fn collect_tasks(conn: &Connection, session_id: &str) -> Result<Vec<Value>, WhError> {
    let rows = whcode_store::tasks::tasks_of_session(
        conn,
        session_id,
        whcode_store::tasks::MAX_SESSION_TASKS,
    )?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let parsed = serde_json::from_str::<Value>(&row.acceptance_json);
            let (acceptance, acceptance_valid) = match parsed {
                Ok(value) => (value, true),
                Err(_) => (Value::Null, false),
            };
            json!({
                "id": row.id,
                "title": row.title,
                "stage": row.stage,
                "status": row.status.as_str(),
                "parent_id": row.parent_id,
                "retry_count": row.retry_count,
                "updated_at_ms": row.updated_at_ms,
                "acceptance": acceptance,
                "acceptance_valid": acceptance_valid,
            })
        })
        .collect())
}

/// 规范 JSON：对象键按字典序递归排序（不依赖 `serde_json` 的 `preserve_order` 特性）。
fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut sorted = serde_json::Map::new();
            for key in keys {
                sorted.insert(key.clone(), canonicalize(&map[key]));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::{DefaultPolicy, actor_with_all_capabilities};
    use duckdb::params;
    use whcode_store::{apply_migrations, create_session_with_id};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn temp_dir(_tag: &str) -> std::path::PathBuf {
        let path = whcode_platform::testing::temp_dir_path("whcode-share").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let path_checked = path.display().to_string();
        if path_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let path = std::path::PathBuf::from(path_checked);
        let _cleanup = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建临时目录");
        path
    }

    fn insert_event(conn: &Connection, seq: i64, session_id: &str, payload: &str) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT,
                     current_timestamp, 'redacted')",
            params![seq, format!("E-{seq}"), session_id, payload],
        )
        .expect("插入事件");
    }

    #[test]
    fn share_bundle_redacts_secrets_and_self_verifies() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "分享会话", "active", 1_000).expect("创建");
        insert_event(
            &conn,
            1,
            "S-1",
            r#"{"api_key":"sk-secret1","prompt":"写一个排序算法"}"#,
        );
        insert_event(
            &conn,
            2,
            "S-1",
            r#"{"note":"Bearer eyJhbGciOi","answer":"用归并排序"}"#,
        );
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("redact");
        let out = dir.join("share.json");

        let result = export_session(&conn, &policy, &actor, "S-1", &out, 2_000).expect("导出");
        assert!(result.redacted);
        assert_eq!(result.trace_level, "redacted");
        assert_eq!(result.events, 2);
        assert_eq!(result.tasks, 0);
        assert!(!result.truncated);

        let text = std::fs::read_to_string(&out).expect("读文件");
        assert!(!text.contains("sk-secret1"), "凭据不得出现在分享包");
        assert!(!text.contains("eyJhbGciOi"), "令牌不得出现在分享包");
        assert!(text.contains("写一个排序算法"), "普通正文保留");
        assert!(text.contains("用归并排序"));

        // 校验和覆盖规范 JSON 主体；与文件排版无关。
        let document: Value = serde_json::from_str(&text).expect("解析");
        let canonical = canonicalize(&document["body"]);
        let bytes = serde_json::to_vec(&canonical).expect("序列化");
        assert_eq!(
            document["sha256"].as_str().expect("sha256"),
            crate::cert::sha256_hex(&bytes)
        );
        assert_eq!(document["body"]["counts"]["truncated"], false);

        // 不覆盖：第二次导出到同一路径必须拒绝。
        let err =
            export_session(&conn, &policy, &actor, "S-1", &out, 3_000).expect_err("已存在必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_bundle_distinguishes_missing_session_and_empty_session() {
        let conn = migrated();
        create_session_with_id(&conn, "S-empty", "空会话", "active", 1_000).expect("创建");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("empty");

        let empty = export_session(
            &conn,
            &policy,
            &actor,
            "S-empty",
            &dir.join("empty.json"),
            2_000,
        )
        .expect("存在但零事件是正确的空");
        assert_eq!(empty.events, 0);
        assert_eq!(empty.tasks, 0);

        let err = export_session(
            &conn,
            &policy,
            &actor,
            "S-missing",
            &dir.join("missing.json"),
            2_000,
        )
        .expect_err("不存在的会话必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(!dir.join("missing.json").exists(), "失败不得留下半成品");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_bundle_caps_events_and_marks_truncation() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "大量事件", "active", 1_000).expect("创建");
        for seq in 1..=(MAX_SHARE_EVENTS as i64 + 1) {
            insert_event(&conn, seq, "S-1", r#"{"n":1}"#);
        }
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("cap");
        let result = export_session(&conn, &policy, &actor, "S-1", &dir.join("cap.json"), 2_000)
            .expect("导出");
        assert_eq!(result.events, MAX_SHARE_EVENTS);
        assert!(result.truncated, "超出上限必须显式标记");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T451／FR-822：工具事件载荷里的嵌套凭据同样被脱敏；分享包不含敏感材料。
    #[test]
    fn share_bundle_redacts_nested_tool_credentials() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "工具会话", "active", 1_000).expect("创建");
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', 'S-1', NULL, NULL, 'call-1', 'ToolCallStarted',
                     CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
            params![
                r#"{"tool_name":"shell","arguments":{"api_key":"sk-live-1","nested":{"password":"p@ss-1"}},"note":"普通说明"}"#
            ],
        )
        .expect("插入工具事件");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("tool-redact");
        let out = dir.join("tool.json");
        let result =
            export_session(&conn, &policy, &actor, "S-1", &out, 2_000).expect("导出工具会话");
        assert!(result.redacted);

        let text = std::fs::read_to_string(&out).expect("读文件");
        assert!(!text.contains("sk-live-1"), "嵌套 api_key 不得出现");
        assert!(!text.contains("p@ss-1"), "嵌套 password 不得出现");
        assert!(text.contains("普通说明"), "普通正文保留");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_requires_session_read_capability() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "权限", "active", 1_000).expect("创建");
        let policy = DefaultPolicy;
        let actor = crate::authz::Actor::new("no-read", Vec::new());
        let dir = temp_dir("capability");
        let err = export_session(
            &conn,
            &policy,
            &actor,
            "S-1",
            &dir.join("denied.json"),
            2_000,
        )
        .expect_err("缺能力必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// FR-844：降级按两类分组、文件类在前、全局最多 5 条，其余计 omitted。
    #[test]
    fn degraded_summary_groups_file_first_and_caps_at_five() {
        let mut issues = Vec::new();
        for index in 0..3 {
            issues.push(ShareIssue {
                kind: ShareIssueKind::SimplifiedDisplay,
                detail: format!("简化 {index}"),
            });
        }
        for index in 0..4 {
            issues.push(ShareIssue {
                kind: ShareIssueKind::UnuploadedFile,
                detail: format!("文件 {index}"),
            });
        }
        let summary = summarize_share_issues(&issues);
        assert_eq!(summary.total(), 7);
        assert_eq!(summary.groups.len(), 2);
        assert_eq!(summary.groups[0].kind, "unuploaded_file", "文件类在前");
        assert_eq!(summary.groups[0].count, 4);
        assert_eq!(summary.groups[0].items.len(), 4);
        assert_eq!(summary.groups[1].kind, "simplified_display");
        assert_eq!(summary.groups[1].count, 3);
        assert_eq!(summary.groups[1].items.len(), 1, "全局上限 5 条");
        assert_eq!(summary.omitted, 2);
    }

    /// FR-844：空组不生成；单类问题只出现一个分组。
    #[test]
    fn degraded_summary_hides_empty_groups() {
        let summary = summarize_share_issues(&[ShareIssue {
            kind: ShareIssueKind::SimplifiedDisplay,
            detail: "一条".to_string(),
        }]);
        assert_eq!(summary.groups.len(), 1);
        assert_eq!(summary.groups[0].kind, "simplified_display");
        assert_eq!(summary.omitted, 0);
        assert!(summarize_share_issues(&[]).groups.is_empty());
    }

    /// FR-844：导出时从真实事件派生两类降级并写入包；干净事件无降级。
    #[test]
    fn share_export_reports_degraded_groups() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "降级会话", "active", 1_000).expect("创建");
        insert_event(
            &conn,
            1,
            "S-1",
            r#"{"artifact":"report.md","api_key":"sk-live-2","note":"普通说明"}"#,
        );
        insert_event(&conn, 2, "S-1", r#"{"answer":"没有问题"}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("degraded");
        let out = dir.join("share.json");
        let result = export_session(&conn, &policy, &actor, "S-1", &out, 2_000).expect("导出");
        assert_eq!(result.degraded, 2, "一条未上传文件＋一条简化显示");
        let text = std::fs::read_to_string(&out).expect("读文件");
        assert!(!text.contains("sk-live-2"), "凭据不得出现在分享包");
        assert!(text.contains("\"kind\": \"unuploaded_file\""), "{text}");
        assert!(text.contains("\"kind\": \"simplified_display\""), "{text}");
        assert!(text.contains("\"omitted\": 0"), "{text}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// FR-844：没有降级时摘要为空且不伪造条目。
    #[test]
    fn share_export_without_degradation_is_empty() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "干净会话", "active", 1_000).expect("创建");
        insert_event(&conn, 1, "S-1", r#"{"answer":"普通回答"}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("clean");
        let out = dir.join("share.json");
        let result = export_session(&conn, &policy, &actor, "S-1", &out, 2_000).expect("导出");
        assert_eq!(result.degraded, 0);
        let document: Value =
            serde_json::from_str(&std::fs::read_to_string(&out).expect("读文件")).expect("解析");
        assert_eq!(document["body"]["degraded"]["groups"], json!([]));
        assert_eq!(document["body"]["degraded"]["omitted"], 0);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// FR-844：预检给材料计数与确认令牌，材料变化即换令牌。
    #[test]
    fn plan_reports_materials_and_confirmation_tracks_content() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "预检会话", "active", 1_000).expect("创建");
        insert_event(&conn, 1, "S-1", r#"{"note":"第一段"}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let first = plan_session(&conn, &policy, &actor, "S-1").expect("预检");
        assert_eq!(first.session_id, "S-1");
        assert_eq!(first.events, 1);
        assert_eq!(first.tasks, 0);
        assert!(!first.truncated);

        insert_event(&conn, 2, "S-1", r#"{"note":"第二段"}"#);
        let second = plan_session(&conn, &policy, &actor, "S-1").expect("预检");
        assert_eq!(second.events, 2);
        assert_ne!(first.confirmation, second.confirmation, "材料变化即换令牌");
    }

    /// FR-844：确认令牌不符或材料在预检后变化时拒绝且不写盘；重新预检后可导出。
    #[test]
    fn confirmed_export_rejects_stale_confirmation_and_writes_nothing() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "确认会话", "active", 1_000).expect("创建");
        insert_event(&conn, 1, "S-1", r#"{"note":"第一段"}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("confirm");
        let out = dir.join("share.json");
        let plan = plan_session(&conn, &policy, &actor, "S-1").expect("预检");

        let wrong = export_session_confirmed(
            &conn,
            &policy,
            &actor,
            "S-1",
            &out,
            2_000,
            "0000000000000000000000000000000000000000000000000000000000000000",
        )
        .expect_err("错误令牌必须拒绝");
        assert!(wrong.to_string().contains("重新预检"), "{wrong}");
        assert!(!out.exists(), "拒绝不得留下半成品");

        insert_event(&conn, 2, "S-1", r#"{"note":"预检后新增"}"#);
        let stale = export_session_confirmed(
            &conn,
            &policy,
            &actor,
            "S-1",
            &out,
            2_000,
            &plan.confirmation,
        )
        .expect_err("预检后材料变化必须拒绝");
        assert!(stale.to_string().contains("重新预检"), "{stale}");
        assert!(!out.exists());

        let plan = plan_session(&conn, &policy, &actor, "S-1").expect("重新预检");
        let exported = export_session_confirmed(
            &conn,
            &policy,
            &actor,
            "S-1",
            &out,
            2_000,
            &plan.confirmation,
        )
        .expect("确认后导出");
        assert_eq!(exported.events, 2);
        let text = std::fs::read_to_string(&out).expect("读文件");
        assert!(!text.contains("S-1"), "分享包不写会话标识");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T474：撤销须先预检取令牌；令牌不符不删除，匹配才删除。
    #[test]
    fn revoke_requires_matching_confirmation_and_deletes_only_share_bundle() {
        let conn = migrated();
        create_session_with_id(&conn, "S-1", "撤销会话", "active", 1_000).expect("创建");
        insert_event(&conn, 1, "S-1", r#"{"prompt":"你好"}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("revoke");
        let out = dir.join("share.json");
        export_session(&conn, &policy, &actor, "S-1", &out, 2_000).expect("导出");

        let plan = plan_revoke(&policy, &actor, &out).expect("撤销预检");
        assert!(plan.bytes > 0);
        assert!(out.exists(), "预检不删除文件");

        let wrong = revoke_export_confirmed(&policy, &actor, &out, "not-the-token")
            .expect_err("令牌不符必须拒绝");
        assert!(wrong.to_string().contains("重新预检"), "{wrong}");
        assert!(out.exists(), "令牌不符不得删除");

        let revoked =
            revoke_export_confirmed(&policy, &actor, &out, &plan.confirmation).expect("确认后删除");
        assert_eq!(revoked.bytes, plan.bytes);
        assert!(!out.exists(), "确认后文件删除");

        let missing = plan_revoke(&policy, &actor, &out).expect_err("已删除文件不可再预检");
        assert!(missing.to_string().contains("不存在"), "{missing}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T474：撤销入口只删除符合分享包格式与自校验和的文件，普通 JSON 显式拒绝。
    #[test]
    fn revoke_rejects_non_share_files() {
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let dir = temp_dir("revoke-guard");
        let plain = dir.join("plain.json");
        std::fs::write(&plain, r#"{"kind":"other","note":"keep"}"#).expect("写入");
        let rejected = plan_revoke(&policy, &actor, &plain).expect_err("非分享包必须拒绝");
        assert!(rejected.to_string().contains("拒绝删除"), "{rejected}");
        assert!(plain.exists(), "拒绝后不得删除");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }
}
