//! # B4 高级面板数据门面（T258／T259、FR-749／750／751）
//!
//! 设置页与 GUI 高级面板共用的只读数据：
//!
//! - **技能库**（FR-750）：扫描 `.whcode/skills/`，附可达性检查结果；
//! - **MCP 服务器**（FR-750）：配置态（传输、超时、输出上限）＋最近事件窗口里
//!   观测到的工具与调用终态；
//! - **子代理运行**（FR-749）：`spawn_subagent` 的开始／结束事件配对，给出
//!   运行中／完成／失败与产出摘要；
//! - **审批规则**（FR-751）：直接复用 [`crate::approval_rules`] 的门面。
//!
//! 纪律：
//! - 全部有界（技能行、观测工具、子代理行、事件窗口各有上限常量）；
//! - 不 spawn 进程、不发起网络请求：MCP 的“连接状态”来自配置与已落表事件，
//!   真实的 per-turn 连接仍由 `whcode-app::turn` 在 turn 内建立（ADR-054）；
//! - 只读；SQL 仍只在 `whcode-store`（ADR-018），本模块只做投影与解析。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use duckdb::Connection;
use serde_json::Value;

use whcode_domain::WhError;
use whcode_store::query::{Direction, EventRow, events_page};

/// 技能行上限（超出截断并给 warning）。
pub const MAX_SKILL_ROWS: usize = 64;
/// 技能扫描 warning 上限。
pub const MAX_SKILL_WARNINGS: usize = 32;
/// 单技能可达性问题上限。
pub const MAX_SKILL_ISSUES: usize = 16;
/// 子代理运行行上限（最新在前）。
pub const MAX_SUBAGENT_ROWS: usize = 32;
/// 单服务器观测工具上限。
pub const MAX_OBSERVED_TOOLS: usize = 32;
/// 面板读取的事件窗口（尾部条数）。
pub const MAX_PANEL_EVENTS: usize = 200;
/// 产出摘要字符上限（准备层截断；帧路径不再处理长文本）。
pub const MAX_SUMMARY_CHARS: usize = 200;

/// 用量锚点视图（FR-758／FR-816 用量面板数据源，供原生 GUI 展示）。
///
/// 来自 `usage_anchor` 单行（最近一次成功请求的实测校准）。无锚点时为 `None`
/// ——面板据此显“暂无”，不伪造比例（0 信任）。
#[derive(Debug, Clone, PartialEq)]
pub struct UsageAnchorView {
    /// 供应商名。
    pub provider: String,
    /// 模型 ID。
    pub model: String,
    /// 供应商返回的提示 token 数。
    pub prompt_tokens: u64,
    /// 供应商返回的生成 token 数。
    pub completion_tokens: u64,
    /// 该次请求发送的字符数（比例分母）。
    pub prompt_chars: u64,
    /// 实测字符/token 比；分母为 0 时为 `None`（不伪造）。
    pub chars_per_token: Option<f64>,
    /// 供应商报告的缓存命中 prompt token 数；未报告为 `None`（缺省显式，不伪造 0）。
    pub cached_prompt_tokens: Option<u64>,
    /// 缓存命中率（`cached_prompt_tokens / prompt_tokens`）；无缓存字段或分母为 0 为
    /// `None`（不把缺省当 0%）。
    pub cache_hit_rate: Option<f64>,
    /// 写入时刻（Unix 毫秒）。
    pub observed_at_ms: i64,
}

/// 读取用量锚点（FR-758／FR-816）：最近一次成功请求的实测校准值。
///
/// 只读、无网络、不含凭据；不随会话增长（单行覆盖）。无锚点返回 `None`。
///
/// # Errors
///
/// 读库失败 → [`WhError`]（io_error）。
pub fn usage_anchor(conn: &Connection) -> Result<Option<UsageAnchorView>, WhError> {
    let Some(anchor) = whcode_store::load_anchor(conn)? else {
        return Ok(None);
    };
    let chars_per_token = anchor.chars_per_token();
    let cache_hit_rate = anchor.cache_hit_rate();
    Ok(Some(UsageAnchorView {
        provider: anchor.provider,
        model: anchor.model,
        prompt_tokens: anchor.prompt_tokens,
        completion_tokens: anchor.completion_tokens,
        prompt_chars: anchor.prompt_chars,
        chars_per_token,
        cached_prompt_tokens: anchor.cached_prompt_tokens,
        cache_hit_rate,
        observed_at_ms: anchor.ts_ms,
    }))
}

/// 技能库一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRow {
    /// 技能名（frontmatter `name`）。
    pub name: String,
    /// 描述（frontmatter `description`，已由扫描器截断）。
    pub description: String,
    /// `SKILL.md` 绝对路径。
    pub path: String,
    /// 可达性问题（引用缺失等；空 = 通过）。
    pub issues: Vec<String>,
}

/// 技能库面板。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillsPanel {
    /// 技能行（有界）。
    pub skills: Vec<SkillRow>,
    /// 扫描 warning（坏 frontmatter、缺 SKILL.md、截断提示）。
    pub warnings: Vec<String>,
}

/// 扫描工作区技能库并做可达性检查。
///
/// 传 `None`（数据源未持有工作区）时返回空面板——这是“无法扫描”的空，
/// 与“没有技能”的空由调用方用 `workspace_known` 区分。
#[must_use]
pub fn skills_panel(workspace: Option<&Path>) -> SkillsPanel {
    let Some(workspace) = workspace else {
        return SkillsPanel::default();
    };
    let (entries, mut warnings) = match crate::skills::scan_skills(workspace) {
        Ok(pair) => pair,
        Err(err) => {
            return SkillsPanel {
                skills: Vec::new(),
                warnings: vec![err.to_string()],
            };
        }
    };
    let mut skills = Vec::with_capacity(entries.len().min(MAX_SKILL_ROWS));
    for entry in entries.into_iter().take(MAX_SKILL_ROWS) {
        let dir = entry.path.parent().unwrap_or(workspace);
        let issues = std::fs::read_to_string(&entry.path)
            .map(|content| {
                crate::skills::validate_references(dir, &content)
                    .into_iter()
                    .take(MAX_SKILL_ISSUES)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|err| vec![format!("读取 SKILL.md 失败：{err}")]);
        skills.push(SkillRow {
            name: entry.name,
            description: entry.description,
            path: entry.path.display().to_string(),
            issues,
        });
    }
    if skills.len() == MAX_SKILL_ROWS {
        warnings.push(format!("技能行超过 {MAX_SKILL_ROWS} 条，超出部分未展示"));
    }
    warnings.truncate(MAX_SKILL_WARNINGS);
    SkillsPanel { skills, warnings }
}

/// MCP 服务器状态（稳定码；呈现层负责本地化）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpStatus {
    /// 配置已启用，事件窗口内无调用记录。
    Configured,
    /// 配置显式关闭（`enabled = false`）。
    Disabled,
    /// 最近窗口内有开始事件、无结束事件。
    Running,
    /// 最近一次调用成功。
    Ok,
    /// 最近一次调用失败。
    Failed,
}

impl McpStatus {
    /// 稳定码（JSON 与 GUI 词条键共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Configured => "configured",
            Self::Disabled => "disabled",
            Self::Running => "running",
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }
}

/// MCP 服务器一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerRow {
    /// 服务器名。
    pub name: String,
    /// 传输（`stdio`／`http`）。
    pub transport: String,
    /// 是否启用。
    pub enabled: bool,
    /// 请求超时（毫秒）。
    pub timeout_ms: u64,
    /// 单次输出上限（字节）。
    pub max_output_bytes: usize,
    /// 状态（配置 + 最近事件窗口）。
    pub status: McpStatus,
    /// 最近窗口内观测到的工具名（`mcp__<server>__<tool>` 的 `<tool>` 段）。
    pub tools: Vec<String>,
}

/// MCP 状态面板。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpPanel {
    /// 配置文件是否存在且成功解析。
    pub configured: bool,
    /// 服务器行（配置顺序）。
    pub servers: Vec<McpServerRow>,
    /// 解析或事件读取失败时的显式说明（不伪造空）。
    pub error: Option<String>,
}

/// 读取 MCP 配置并与最近事件窗口里的调用记录合并。
///
/// # Errors
///
/// 配置文件解析失败或事件查询失败时返回 [`WhError`]（显式失败，不伪装成空）。
pub fn mcp_panel(
    workspace: Option<&Path>,
    conn: &Connection,
    session: Option<&str>,
) -> Result<McpPanel, WhError> {
    let Some(workspace) = workspace else {
        return Ok(McpPanel::default());
    };
    let config = whcode_mcp::config::McpConfig::load(workspace)?;
    let Some(config) = config else {
        return Ok(McpPanel::default());
    };
    let (observed, degraded) = observed_calls(conn, session)?;
    let mut servers = Vec::with_capacity(config.servers.len());
    for server in &config.servers {
        let calls = observed.get(&server.name);
        servers.push(McpServerRow {
            name: server.name.clone(),
            transport: if server.url.is_some() {
                "http".to_string()
            } else {
                "stdio".to_string()
            },
            enabled: server.enabled,
            timeout_ms: server.timeout_ms,
            max_output_bytes: server.max_output_bytes,
            status: if !server.enabled {
                McpStatus::Disabled
            } else {
                calls.map_or(McpStatus::Configured, |calls| calls.status)
            },
            tools: calls.map(|calls| calls.tools.clone()).unwrap_or_default(),
        });
    }
    Ok(McpPanel {
        configured: true,
        servers,
        // 载荷损坏已跳过：诊断显式挂在既有的 error 字段上，不伪装成“没有调用”。
        error: degraded_note(degraded),
    })
}

/// 子代理运行状态（稳定码）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentState {
    /// 有开始事件、窗口内无结束事件。
    Running,
    /// 结束事件 `completed`。
    Ok,
    /// 结束事件 `failed`（含委派前置失败）。
    Failed,
}

impl SubagentState {
    /// 稳定码。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }
}

/// 子代理运行一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRunRow {
    /// 执行 ID（无执行 ID 时用 tool call ID）。
    pub exec_id: String,
    /// 状态。
    pub state: SubagentState,
    /// 产出摘要（事件 `output_summary`；无则空）。
    pub output_summary: Option<String>,
    /// 子 turn 终止原因（`model_finished` 等）。
    pub termination: Option<String>,
    /// 子 turn 迭代轮数。
    pub iterations: Option<u32>,
    /// 实测时长（毫秒）。
    pub duration_ms: Option<u64>,
    /// 结构化错误码（失败时）。
    pub error_code: Option<String>,
}

/// 读取某会话最近窗口里的子代理运行记录（最新在前，有界）。
///
/// # Errors
///
/// 事件查询失败时返回 [`WhError`]。
pub fn subagent_runs(
    conn: &Connection,
    session: Option<&str>,
) -> Result<Vec<SubagentRunRow>, WhError> {
    subagent_runs_diagnosed(conn, session).map(|(runs, _)| runs)
}

/// 同 [`subagent_runs`]，并返回载荷解析失败说明（degraded 诊断）。
///
/// 空记录与“解析失败被跳过”由此可区分：前者诊断为空，后者非空。
///
/// # Errors
///
/// 事件查询失败时返回 [`WhError`]。
pub fn subagent_runs_diagnosed(
    conn: &Connection,
    session: Option<&str>,
) -> Result<(Vec<SubagentRunRow>, Vec<String>), WhError> {
    let Some(session) = session else {
        return Ok((Vec::new(), Vec::new()));
    };
    let events = tail_events(conn, session)?;
    // 每行只解析一次：成功值供 Started/Finished 配对，失败说明累计为 degraded。
    let mut degraded: Vec<String> = Vec::new();
    let parsed: Vec<(&EventRow, Option<Value>)> = events
        .iter()
        .map(|row| {
            let (payload, error) = parse_payload(row);
            if let Some(error) = error {
                degraded.push(error);
            }
            (row, payload)
        })
        .collect();
    let mut runs: Vec<SubagentRunRow> = Vec::new();
    for (row, payload) in &parsed {
        if row.kind != "ToolCallStarted" {
            continue;
        }
        let Some(payload) = payload else {
            continue;
        };
        let tool = payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if tool != crate::turn::SPAWN_SUBAGENT_TOOL {
            continue;
        }
        let call_id = payload
            .get("tool_call_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let finished = parsed.iter().find_map(|(candidate_row, candidate)| {
            if candidate_row.kind != "ToolCallFinished" {
                return None;
            }
            candidate.as_ref().filter(|value| {
                value.get("tool_call_id").and_then(Value::as_str) == Some(call_id.as_str())
            })
        });
        let mut run = SubagentRunRow {
            exec_id: payload
                .get("exec_id")
                .and_then(Value::as_str)
                .map_or_else(|| call_id.clone(), str::to_string),
            state: SubagentState::Running,
            output_summary: None,
            termination: None,
            iterations: None,
            duration_ms: None,
            error_code: None,
        };
        if let Some(finished) = finished {
            let state = finished.get("state").and_then(Value::as_str).unwrap_or("");
            run.state = if state == "completed" || state == "ok" {
                SubagentState::Ok
            } else {
                SubagentState::Failed
            };
            run.output_summary = finished
                .get("output_summary")
                .and_then(Value::as_str)
                .map(str::to_string);
            run.termination = finished
                .get("sub_termination_reason")
                .and_then(Value::as_str)
                .map(str::to_string);
            run.iterations = finished
                .get("sub_iterations")
                .and_then(Value::as_u64)
                .map(|value| u32::try_from(value).unwrap_or(u32::MAX));
            run.duration_ms = finished.get("duration_ms").and_then(Value::as_u64);
            run.error_code = finished
                .get("error_code")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        runs.push(run);
        if runs.len() >= MAX_SUBAGENT_ROWS {
            break;
        }
    }
    Ok((runs, degraded))
}

/// 最近窗口内某服务器的观测结果。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ObservedCalls {
    status: McpStatus,
    tools: Vec<String>,
}

/// 从事件窗口提取 MCP 调用记录（服务器 → 工具集合 + 最近终态）与解析失败诊断。
fn observed_calls(
    conn: &Connection,
    session: Option<&str>,
) -> Result<(BTreeMap<String, ObservedCalls>, Vec<String>), WhError> {
    let Some(session) = session else {
        return Ok((BTreeMap::new(), Vec::new()));
    };
    let events = tail_events(conn, session)?;
    // 每行只解析一次：成功值供两轮投影，失败说明累计为 degraded。
    let mut degraded: Vec<String> = Vec::new();
    let parsed: Vec<(&EventRow, Option<Value>)> = events
        .iter()
        .map(|row| {
            let (payload, error) = parse_payload(row);
            if let Some(error) = error {
                degraded.push(error);
            }
            (row, payload)
        })
        .collect();
    let mut finished: BTreeMap<String, String> = BTreeMap::new();
    for (row, payload) in &parsed {
        if row.kind != "ToolCallFinished" {
            continue;
        }
        if let Some(payload) = payload
            && let (Some(call), Some(state)) = (
                payload.get("tool_call_id").and_then(Value::as_str),
                payload.get("state").and_then(Value::as_str),
            )
        {
            finished.insert(call.to_string(), state.to_string());
        }
    }
    let mut observed: BTreeMap<String, ObservedCalls> = BTreeMap::new();
    for (row, payload) in &parsed {
        if row.kind != "ToolCallStarted" {
            continue;
        }
        let Some(payload) = payload else {
            continue;
        };
        let Some(tool_name) = payload.get("tool_name").and_then(Value::as_str) else {
            continue;
        };
        let Some((server, tool)) = whcode_mcp::manager::parse_tool_name(tool_name) else {
            continue;
        };
        let entry = observed.entry(server).or_insert_with(|| ObservedCalls {
            status: McpStatus::Configured,
            tools: Vec::new(),
        });
        if entry.tools.len() < MAX_OBSERVED_TOOLS && !entry.tools.iter().any(|item| item == &tool) {
            entry.tools.push(tool.clone());
            entry.tools.sort();
        }
        let state = payload
            .get("tool_call_id")
            .and_then(Value::as_str)
            .and_then(|call| finished.get(call));
        entry.status = match state.map(String::as_str) {
            Some("ok") => McpStatus::Ok,
            Some(_) => McpStatus::Failed,
            None => McpStatus::Running,
        };
    }
    Ok((observed, degraded))
}

/// 会话事件尾部（最新在前，`MAX_PANEL_EVENTS` 条）。
fn tail_events(conn: &Connection, session: &str) -> Result<Vec<EventRow>, WhError> {
    let page = events_page(conn, session, Direction::Backward, None, MAX_PANEL_EVENTS)?;
    Ok(page.items)
}

/// 解析事件载荷；返回（值，错误说明）。
///
/// 解析失败时值为 `None`、说明为 `Some`：调用方必须区分“事件本来就没有可用载荷”
/// 与“载荷损坏被跳过”，把说明累计到诊断字段（信号链完备，不静默降级）。
fn parse_payload(row: &EventRow) -> (Option<Value>, Option<String>) {
    match serde_json::from_str(&row.payload_json) {
        Ok(value) => (Some(value), None),
        Err(err) => (
            None,
            Some(format!(
                "事件 {}（{}）载荷解析失败：{err}",
                row.id, row.kind
            )),
        ),
    }
}

/// 把载荷解析失败说明收敛为一句有界诊断（`None` = 无降级，不伪造空）。
fn degraded_note(messages: Vec<String>) -> Option<String> {
    if messages.is_empty() {
        return None;
    }
    let total = messages.len();
    let mut note = format!("事件载荷解析失败 {total} 条（已跳过，相关面板可能不完整）");
    for message in messages.iter().take(3) {
        note.push('；');
        note.extend(message.chars().take(80));
    }
    if total > 3 {
        note.push_str("；…");
    }
    Some(note)
}

/// 摘要截断：折叠空白并截到上限（只用于展示层字段）。
#[must_use]
pub fn summarize(text: &str) -> String {
    let collapsed: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut summary: String = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if summary.chars().count() > MAX_SUMMARY_CHARS {
        summary = summary.chars().take(MAX_SUMMARY_CHARS).collect();
        summary.push('…');
    }
    summary
}

/// 工具名去重集合（保留首次出现顺序；用于测试与投影）。
#[must_use]
pub fn stable_tool_set(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for name in names {
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_store::apply_migrations;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    #[test]
    fn usage_anchor_empty_is_none_not_fake() {
        let conn = migrated();
        assert!(
            usage_anchor(&conn).expect("读取").is_none(),
            "无锚点返回 None"
        );
    }

    #[test]
    fn usage_anchor_reads_last_and_derives_ratio() {
        let conn = migrated();
        whcode_store::save_anchor(
            &conn,
            &whcode_store::UsageAnchor {
                provider: "sensenova".to_string(),
                model: "sensenova-6.8-flash-lite".to_string(),
                prompt_tokens: 1000,
                completion_tokens: 200,
                prompt_chars: 4000,
                cached_prompt_tokens: Some(300),
                ts_ms: 1_700_000_000_000,
            },
        )
        .expect("写入锚点");
        let view = usage_anchor(&conn).expect("读取").expect("有锚点");
        assert_eq!(view.provider, "sensenova");
        assert_eq!(view.prompt_tokens, 1000);
        assert_eq!(view.completion_tokens, 200);
        assert_eq!(view.chars_per_token, Some(4.0));
        assert_eq!(view.cached_prompt_tokens, Some(300));
        assert_eq!(view.cache_hit_rate, Some(0.3));
        assert_eq!(view.observed_at_ms, 1_700_000_000_000);
    }

    fn insert_event(conn: &Connection, seq: i64, kind: &str, payload: Value) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id, \
                                 kind, payload_json, ts, persistence_level) \
             VALUES (?, ?, 'S-1', NULL, NULL, NULL, ?, CAST(? AS JSON)::VARIANT, \
                     current_timestamp, 'durable')",
            duckdb::params![seq, format!("E-{seq}"), kind, payload.to_string()],
        )
        .expect("插事件");
    }

    #[test]
    fn subagent_runs_pair_started_and_finished_events() {
        let conn = migrated();
        insert_event(
            &conn,
            1,
            "ToolCallStarted",
            serde_json::json!({
                "tool_name": "spawn_subagent",
                "tool_call_id": "call-1",
                "exec_id": "TX-1",
            }),
        );
        insert_event(
            &conn,
            2,
            "ToolCallFinished",
            serde_json::json!({
                "tool_call_id": "call-1",
                "state": "completed",
                "output_summary": "子任务完成",
                "sub_termination_reason": "model_finished",
                "sub_iterations": 2,
                "duration_ms": 42,
            }),
        );
        let runs = subagent_runs(&conn, Some("S-1")).expect("读取");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].state, SubagentState::Ok);
        assert_eq!(runs[0].termination.as_deref(), Some("model_finished"));
        assert_eq!(runs[0].iterations, Some(2));
        assert_eq!(runs[0].duration_ms, Some(42));
        assert_eq!(runs[0].output_summary.as_deref(), Some("子任务完成"));
    }

    #[test]
    fn subagent_started_without_finish_is_running() {
        let conn = migrated();
        insert_event(
            &conn,
            1,
            "ToolCallStarted",
            serde_json::json!({
                "tool_name": "spawn_subagent",
                "tool_call_id": "call-1",
            }),
        );
        let runs = subagent_runs(&conn, Some("S-1")).expect("读取");
        assert_eq!(runs[0].state, SubagentState::Running);
    }

    #[test]
    fn mcp_panel_reports_missing_config_as_correct_empty() {
        let conn = migrated();
        let temp = whcode_platform::testing::temp_dir_path("whcode-panels").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let temp_checked = temp.display().to_string();
        if temp_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let temp = std::path::PathBuf::from(temp_checked);
        let _cleanup = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).expect("建目录");
        let panel = mcp_panel(Some(&temp), &conn, Some("S-1")).expect("读取");
        assert!(!panel.configured);
        assert!(panel.servers.is_empty());
        let _cleanup = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn degraded_note_is_none_for_correct_empty_and_bounded_when_present() {
        assert!(degraded_note(Vec::new()).is_none(), "无降级不伪造诊断");
        let note = degraded_note(vec!["坏载荷".to_string()]).expect("有诊断");
        assert!(note.contains("坏载荷"));
        assert!(note.contains('1'), "诊断注明条数：{note}");
        let many = degraded_note((0..10).map(|index| format!("坏载荷 {index}")).collect())
            .expect("有诊断");
        assert!(many.contains("10 条"));
        assert!(many.contains('…'), "超出展示上限时显式省略：{many}");
    }

    #[test]
    fn summarize_is_bounded_and_collapses_whitespace() {
        let long = format!("  a\n b\t{}", "x".repeat(MAX_SUMMARY_CHARS + 10));
        let summary = summarize(&long);
        assert!(summary.chars().count() <= MAX_SUMMARY_CHARS + 1);
        assert!(!summary.contains('\n'));
        assert!(summary.ends_with('…'));
    }

    #[test]
    fn skills_panel_without_workspace_is_empty() {
        assert_eq!(skills_panel(None), SkillsPanel::default());
    }

    fn temp_workspace(_tag: &str) -> std::path::PathBuf {
        let dir = whcode_platform::testing::temp_dir_path("whcode-panels").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建工作区");
        dir
    }

    #[test]
    fn skills_panel_lists_skills_and_keeps_bad_entries_as_warnings() {
        let workspace = temp_workspace("skills");
        let good = workspace.join(".whcode").join("skills").join("demo");
        std::fs::create_dir_all(&good).expect("建技能目录");
        std::fs::write(
            good.join("SKILL.md"),
            "---\nname: demo\ndescription: 演示技能\n---\n\n正文\n",
        )
        .expect("写技能");
        let broken = workspace.join(".whcode").join("skills").join("broken");
        std::fs::create_dir_all(&broken).expect("建坏技能目录");
        std::fs::write(broken.join("SKILL.md"), "没有 frontmatter\n").expect("写坏技能");

        let panel = skills_panel(Some(&workspace));
        assert_eq!(panel.skills.len(), 1, "坏技能跳过但不得中断扫描");
        assert_eq!(panel.skills[0].name, "demo");
        assert!(panel.skills[0].issues.is_empty(), "无引用问题");
        assert!(
            panel
                .warnings
                .iter()
                .any(|warning| warning.contains("broken")),
            "坏技能必须留诊断：{:?}",
            panel.warnings
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn mcp_panel_lists_configured_servers_with_transport_and_state() {
        let workspace = temp_workspace("mcp");
        let dir = workspace.join(".whcode");
        std::fs::create_dir_all(&dir).expect("建配置目录");
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"servers":[
                {"name":"web","url":"https://example.invalid/mcp"},
                {"name":"local","command":"mcp-server","enabled":false}
            ]}"#,
        )
        .expect("写 MCP 配置");
        let conn = migrated();
        let panel = mcp_panel(Some(&workspace), &conn, Some("S-1")).expect("面板");
        assert!(panel.configured);
        assert_eq!(panel.servers.len(), 2, "按配置顺序列出");
        assert_eq!(panel.servers[0].name, "web");
        assert_eq!(panel.servers[0].transport, "http");
        assert_eq!(
            panel.servers[0].status,
            McpStatus::Configured,
            "已启用且无调用记录＝已配置"
        );
        assert_eq!(panel.servers[1].transport, "stdio");
        assert!(!panel.servers[1].enabled);
        assert_eq!(panel.servers[1].status, McpStatus::Disabled);
        assert!(panel.servers[1].tools.is_empty());
        assert!(panel.error.is_none(), "无降级不得伪造诊断");
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn stable_tool_set_dedupes_keeping_first_order() {
        assert_eq!(
            stable_tool_set(vec!["b".to_string(), "a".to_string(), "b".to_string()]),
            vec!["b".to_string(), "a".to_string()],
            "保序去重"
        );
        assert!(stable_tool_set(Vec::<String>::new()).is_empty());
    }

    #[test]
    fn mcp_panel_without_workspace_is_default_and_status_codes_are_stable() {
        let conn = migrated();
        let panel = mcp_panel(None, &conn, None).expect("无工作区返回空面板");
        assert_eq!(panel, McpPanel::default());

        assert_eq!(McpStatus::Configured.as_str(), "configured");
        assert_eq!(McpStatus::Disabled.as_str(), "disabled");
        assert_eq!(McpStatus::Running.as_str(), "running");
        assert_eq!(McpStatus::Ok.as_str(), "ok");
        assert_eq!(McpStatus::Failed.as_str(), "failed");

        assert_eq!(SubagentState::Running.as_str(), "running");
        assert_eq!(SubagentState::Ok.as_str(), "ok");
        assert_eq!(SubagentState::Failed.as_str(), "failed");
    }
}
