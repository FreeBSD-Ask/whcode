//! TUI 视图数据源（装配根实现）：经 `whcode-app` 只读命令产出 [`ViewSnapshot`]。
//!
//! 渲染纪律（§5.3）：查询发生在**准备层**——视图切换、会话选择（`j`/`k`）与显式刷新
//! （`r`）的边界；帧路径只消费快照。每个视图只取自己需要的数据，且全部有界：
//! 会话 ≤ 200、事件尾部 ≤ 200、活跃任务由 `task_overview` 有界返回、diff 视图的
//! 会话任务 ≤ 200 且差异行 ≤ 200（`converge_differences`）。
//!
//! 错误处理：查询失败**不 panic、不伪造**——快照的 `summary` 写明数据源错误（显式失败），
//! 视图其余内容为空。
//!
//! 边界：本类型在装配根（`whcode-bin`）中构造并注入，`whcode-tui` 不接触数据库
//! （C-03）；Diff 视图经 `whcode_app::overview::converge_differences` 产出 converge
//! 差异（Check 179），TUI 与原生 GUI 共用本 trait 实现，自动同源。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use duckdb::Connection;
use whcode_app::tool_call::{TOOL_STARTED, describe};
use whcode_app::view_source::{
    CheckpointItem, EventRow, SessionRow, TaskRow, ViewId, ViewSnapshot, ViewSource,
};
use whcode_app::{Actor, DefaultPolicy, actor_with_all_capabilities};
use whcode_domain::i18n::I18n;
use whcode_domain::sync::MutexExt as _;
use whcode_domain::{TraceLevel, WhError};
use whcode_store::ContentHit;

/// 会话清单上限。
const SESSION_LIMIT: usize = 200;
/// 事件尾部条数（V-101“有界尾部”口径）。
const EVENT_TAIL: usize = 200;
/// 上下文展示预算（token 数；仅用于概览行）。
const CONTEXT_DISPLAY_BUDGET: usize = 4096;
/// 事件摘要最大字符数（准备层截断；帧路径不解析 JSON）。
const SUMMARY_CHARS: usize = 96;
/// 目标摘要中目标文本的展示字符上限（超出截断并加省略号）。
const GOAL_SUMMARY_CHARS: usize = 60;

/// 工作区只读视图数据源。
pub struct StoreViewSource {
    conn: Arc<Mutex<Connection>>,
    policy: DefaultPolicy,
    actor: Actor,
    texts: I18n,
    /// 工作区根（技能库与 MCP 配置读取用；`None` = 未注入，面板显式为空）。
    workspace: Option<std::path::PathBuf>,
}

impl StoreViewSource {
    /// 以已打开的工作区连接构造（连接与文本层由装配根持有）。
    #[must_use]
    pub fn new(conn: Arc<Mutex<Connection>>, texts: I18n) -> Self {
        Self {
            conn,
            policy: DefaultPolicy,
            actor: actor_with_all_capabilities("tui-local"),
            texts,
            workspace: None,
        }
    }

    /// 追加工作区根（T258：技能库与 MCP 配置读取）。
    #[must_use]
    pub fn with_workspace(mut self, workspace: impl Into<std::path::PathBuf>) -> Self {
        self.workspace = Some(workspace.into());
        self
    }

    fn build(&self, view: ViewId, session: Option<&str>) -> Result<ViewSnapshot, WhError> {
        match view {
            ViewId::Sessions => self.build_sessions(),
            ViewId::Tasks => self.build_tasks(session),
            ViewId::Events => self.build_events(session),
            ViewId::Context => self.build_context(session),
            ViewId::Diff => self.build_diff(session),
            // 对话视图（ADR-056）：无独立快照——输入与摘要由 GUI/TUI 自持状态，
            // turn 历史经 Events 视图查看。
            ViewId::Chat => Ok(ViewSnapshot::default()),
        }
    }

    /// 持久化事件游标（FR-624/T178）：O(1) 单值查询，供 TUI 低频在线可见检查。
    fn cursor_of(&self) -> Option<i64> {
        whcode_store::latest_seq(&self.conn.lock_or_recover()).ok()
    }

    fn build_sessions(&self) -> Result<ViewSnapshot, WhError> {
        let rows = whcode_app::list_sessions(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            true,
            SESSION_LIMIT,
        )?;
        let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
        let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        // 活泼性（FR-813）：只对列出 id 查未结束 turn；查询失败按“无活跃”降级（不阻断列表）。
        snapshot.active_sessions = {
            let conn = self.conn.lock_or_recover();
            whcode_store::directory::active_session_ids(&conn, &ids).unwrap_or_default()
        };
        snapshot.sessions = rows
            .into_iter()
            .map(|row| SessionRow {
                id: row.id,
                title: row.title,
                stage: row.stage,
                status: row.status,
                archived: row.archived,
                created_at_ms: row.created_at_ms,
                last_active_at_ms: row.last_active_at_ms,
                pinned: row.pinned,
                unread: row.unread,
                tasks_total: row.tasks_total,
                tasks_active: row.tasks_active,
            })
            .collect();
        Ok(snapshot)
    }

    fn build_tasks(&self, session: Option<&str>) -> Result<ViewSnapshot, WhError> {
        let Some(session) = session else {
            return Ok(no_session(ViewId::Tasks, &self.texts));
        };
        // 任务面板（FR-747）：全状态卡片＋父链依赖，而非只看 running。
        let panel = whcode_app::task_panel(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            Some(session),
            100,
        )?;
        let overview = &panel.overview;
        let mut snapshot = ViewSnapshot::empty(ViewId::Tasks);
        snapshot.summary = self.texts.resolve_fmt(
            "summary.tasks",
            &[
                ("session", session),
                ("total", &overview.total.to_string()),
                ("done", &overview.done.to_string()),
                ("blocked", &overview.blocked.to_string()),
            ],
        );
        snapshot.tasks = panel
            .tasks
            .into_iter()
            .map(|card| TaskRow {
                id: card.id,
                title: card.title,
                status: card.status.as_str().to_string(),
                retry_count: card.retry_count,
                parent_id: card.parent_id,
                updated_at_ms: card.updated_at_ms,
            })
            .collect();
        Ok(snapshot)
    }

    fn build_events(&self, session: Option<&str>) -> Result<ViewSnapshot, WhError> {
        let Some(session) = session else {
            return Ok(no_session(ViewId::Events, &self.texts));
        };
        let cursor = whcode_app::build_snapshot(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session,
        )?
        .event_cursor;
        let after = cursor
            .saturating_sub(i64::try_from(EVENT_TAIL).unwrap_or(i64::MAX))
            .max(0);
        let export = whcode_app::events_export(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session,
            after,
            EVENT_TAIL,
            TraceLevel::default(),
        )?;
        let mut snapshot = ViewSnapshot::empty(ViewId::Events);
        snapshot.summary = self.texts.resolve_fmt(
            "summary.events",
            &[
                ("session", session),
                ("from", &after.to_string()),
                ("to", &cursor.to_string()),
                ("limit", &EVENT_TAIL.to_string()),
            ],
        );
        // Check 348：结束事件通常不带工具名，先用同页开始事件按 tool_call_id 配对。
        // 配对表上限由事件尾部（EVENT_TAIL）自然约束；未配对的结束事件显示 `?`，不猜。
        let mut tool_names: HashMap<String, String> = HashMap::new();
        for row in &export.events {
            if row.kind == TOOL_STARTED
                && let Some(event) = describe(&row.kind, &row.payload_json)
                && let Some(tool) = event.tool
            {
                tool_names.insert(event.call_id, tool);
            }
        }
        snapshot.events = export
            .events
            .into_iter()
            .map(|row| {
                let hint = describe(&row.kind, &row.payload_json).and_then(|event| {
                    event
                        .tool
                        .clone()
                        .or_else(|| tool_names.get(&event.call_id).cloned())
                });
                let summary = crate::tool_call_text::event_summary(
                    &self.texts,
                    &row.kind,
                    &row.payload_json,
                    hint.as_deref(),
                )
                .unwrap_or_else(|| summarize_payload(&row.payload_json));
                EventRow {
                    seq: row.seq,
                    kind: row.kind,
                    summary,
                }
            })
            .collect();
        Ok(snapshot)
    }

    fn build_context(&self, session: Option<&str>) -> Result<ViewSnapshot, WhError> {
        let Some(session) = session else {
            return Ok(no_session(ViewId::Context, &self.texts));
        };
        let window = whcode_app::load_context(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session,
            CONTEXT_DISPLAY_BUDGET,
        )?;
        let mut snapshot = ViewSnapshot::empty(ViewId::Context);
        let truncated = window
            .truncated_reason
            .map(|reason| {
                self.texts
                    .resolve_fmt("summary.context_truncated", &[("reason", reason)])
            })
            .unwrap_or_default();
        snapshot.summary = self.texts.resolve_fmt(
            "summary.context",
            &[
                ("session", session),
                ("budget", &CONTEXT_DISPLAY_BUDGET.to_string()),
                ("used", &window.consumed_budget.to_string()),
                ("items", &window.items.len().to_string()),
                ("truncated", &truncated),
            ],
        );
        // 缓存命中（z.E.023／FR-816）：锚点是单行（最近一次成功请求），与“会话窗口”
        // 同栏展示时文案明确“最近一次请求”以避免跨会话误读；未报告／读取失败显式
        // 区分（缺省不伪造 0%）。
        let cache = match whcode_app::panels::usage_anchor(&self.conn.lock_or_recover()) {
            Ok(Some(view)) => match (view.cache_hit_rate, view.cached_prompt_tokens) {
                (Some(rate), Some(cached)) => self.texts.resolve_fmt(
                    "summary.context_cache",
                    &[
                        ("rate", &format!("{:.1}%", rate * 100.0)),
                        ("cached", &cached.to_string()),
                        ("prompt", &view.prompt_tokens.to_string()),
                    ],
                ),
                _ => self
                    .texts
                    .resolve("summary.context_cache_unreported")
                    .to_string(),
            },
            Ok(None) => self
                .texts
                .resolve("summary.context_cache_unreported")
                .to_string(),
            Err(_) => self
                .texts
                .resolve("summary.context_cache_failed")
                .to_string(),
        };
        // 窗口徽标（z.E.023／FR-816）：TUI／GUI 顶栏直接读 `context_summary`；空值不占位。
        snapshot.context_summary = self.texts.resolve_fmt(
            "summary.context_badge",
            &[
                ("used", &window.consumed_budget.to_string()),
                ("budget", &CONTEXT_DISPLAY_BUDGET.to_string()),
                ("cache", &cache),
                ("truncated", &truncated),
            ],
        );
        // 用量合计（REC-006 增量四-b）：与 Web 上下文视图同源（`whcode_app::usage::totals`，
        // 先过 SessionRead 判定）；读取失败不追加（不伪造数值，也不隐瞒已成功的徽标）。
        if let Ok(usage) = whcode_app::usage::totals(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session,
        ) {
            let segment = self.texts.resolve_fmt(
                "summary.context_usage",
                &[
                    ("turns", &usage.turns.to_string()),
                    ("model_requests", &usage.model_requests.to_string()),
                    ("input_tokens", &usage.input_tokens.to_string()),
                    ("output_tokens", &usage.output_tokens.to_string()),
                    (
                        "cached_prompt_tokens",
                        &usage.cached_prompt_tokens.to_string(),
                    ),
                ],
            );
            snapshot.context_summary = format!("{} · {}", snapshot.context_summary, segment);
        }
        // 三档能力等级在 UI 可见（FR-702、Check 101）：界面路径不探测子进程，只展示声明。
        let runtimes = crate::runtimes::summary(false);
        snapshot.summary = format!(
            "{} · {}",
            snapshot.summary,
            self.texts
                .resolve_fmt("tui.runtimes", &[("list", &runtimes)])
        );
        Ok(snapshot)
    }

    /// diff 视图：会话任务的 converge 差异（Check 179、FR-310/311）。
    ///
    /// 数据由 `whcode_app::overview::converge_differences` 产出（权限、状态映射、
    /// 有界与截断标记都在应用层）；本方法只做 i18n 摘要与行投影。
    fn build_diff(&self, session: Option<&str>) -> Result<ViewSnapshot, WhError> {
        let Some(session) = session else {
            return Ok(no_session(ViewId::Diff, &self.texts));
        };
        let view = whcode_app::overview::converge_differences(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session,
        )?;
        let truncated = if view.truncated {
            self.texts.resolve("summary.diff.truncated").to_string()
        } else {
            String::new()
        };
        let mut snapshot = ViewSnapshot::empty(ViewId::Diff);
        snapshot.summary = self.texts.resolve_fmt(
            "summary.diff",
            &[
                ("session", session),
                ("total", &view.task_count.to_string()),
                ("pass", &view.pass_count.to_string()),
                ("fail", &view.fail_count.to_string()),
                ("untested", &view.not_tested_count.to_string()),
                ("truncated", &truncated),
            ],
        );
        snapshot.diff = view.differences;
        Ok(snapshot)
    }
}

impl ViewSource for StoreViewSource {
    fn snapshot(&self, view: ViewId, session: Option<&str>) -> ViewSnapshot {
        let mut snapshot = match self.build(view, session) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                // 显式失败：摘要行写明错误（不伪造数据，不静默为空）。
                let mut snapshot = ViewSnapshot::empty(view);
                snapshot.summary = self
                    .texts
                    .resolve_fmt("error.datasource", &[("error", &err.to_string())]);
                snapshot
            }
        };
        // ADR-102 composer 计划模式切换器：状态与会话相关、与视图无关，故在此统一填充。
        // 读失败按“关闭”处理——它是辅助显示，不阻断主流程；真实切换仍由命令层裁决。
        if let Some(session) = session {
            let conn = self.conn.lock_or_recover();
            snapshot.plan_active = whcode_app::plan::is_active(&conn, session).unwrap_or(false);
            // T447／FR-818：Goal 与待办摘要（辅助显示；读失败按空处理，不伪造）。
            snapshot.goal_summary =
                goal_summary_line(&conn, session, &self.policy, &self.actor, &self.texts);
        }
        snapshot
    }

    fn cursor(&self, _session: Option<&str>) -> Option<i64> {
        self.cursor_of()
    }

    /// 会话内容检索（T319／FR-780）：委托应用命令（同一权限与片段口径）。
    fn content_search(&self, needle: &str, limit: usize) -> Result<Vec<ContentHit>, WhError> {
        let conn = self.conn.lock_or_recover();
        whcode_app::search::search_session_content(
            &conn,
            &self.policy,
            &self.actor,
            &whcode_app::search::ContentSearchQuery {
                needle: needle.to_string(),
                limit,
            },
        )
    }

    /// 单事件详情（T392／events.show）：委托应用命令（同一脱敏与三态口径），
    /// 返回一行摘要文本；错误原样上抛（TUI 状态行显示）。
    fn event_detail(&self, event_id: &str) -> Result<String, WhError> {
        let detail = whcode_app::show_event(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            event_id,
            TraceLevel::default(),
        )?;
        Ok(format!(
            "{} #{} [{}] {} {} {}",
            detail.event.id,
            detail.event.seq,
            detail.event.kind,
            detail.state.as_str(),
            detail.trace_level,
            detail.event.payload_json
        ))
    }

    fn conversation_tail(&self, session_id: &str, max: usize) -> Vec<(String, String)> {
        // 视图数据尽力而为（trait 契约）：读取失败返回空，不阻塞界面；
        // 错误可见性由命令面承担（与 cursor 的 .ok() 口径一致）。
        whcode_app::llm::conversation_tail(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            session_id,
            max,
        )
        .map(|entries| {
            entries
                .into_iter()
                .map(|entry| (entry.role, entry.content))
                .collect()
        })
        .unwrap_or_default()
    }

    fn edit_plan(&self, session_id: &str, user_index: usize) -> Option<whcode_app::edit::EditPlan> {
        let conn = self.conn.lock_or_recover();
        let entries = whcode_app::llm::conversation_tail(
            &conn,
            &self.policy,
            &self.actor,
            session_id,
            whcode_app::llm::MAX_CONVERSATION_TAIL,
        )
        .ok()?;
        let user = entries
            .iter()
            .filter(|entry| entry.role == "user")
            .nth(user_index)?;
        let seq = whcode_app::rewind::message_seq(&user.id)?;
        whcode_app::edit::plan_edit(&conn, &self.policy, &self.actor, session_id, seq).ok()
    }

    fn checkpoints(&self, task: &str) -> Vec<CheckpointItem> {
        // FR-748：检查点浏览。读取失败返回空（与 cursor／conversation_tail 同口径的
        // “尽力而为”契约）；回滚能力不在此接口——后端未实现，由命令面显式降级。
        let view = whcode_app::checkpoint_view(
            &self.conn.lock_or_recover(),
            &self.policy,
            &self.actor,
            task,
        );
        match view {
            Ok(view) => view
                .checkpoints
                .into_iter()
                .map(|entry| CheckpointItem {
                    id: entry.id,
                    step: entry.step,
                    summary: entry.delta_summary,
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn panels(&self, session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
        // T258／FR-749／750／751：准备阶段读取；每一项错误各自显式，不伪造空。
        let mut snapshot = whcode_app::view_source::PanelsSnapshot::default();
        let skills = whcode_app::panels::skills_panel(self.workspace.as_deref());
        snapshot.skills = skills.skills;
        snapshot.skill_warnings = skills.warnings;

        let conn = self.conn.lock_or_recover();
        match whcode_app::panels::mcp_panel(self.workspace.as_deref(), &conn, session) {
            Ok(panel) => {
                snapshot.mcp_configured = panel.configured;
                snapshot.mcp = panel.servers;
                snapshot.mcp_error = panel.error;
            }
            Err(err) => snapshot.mcp_error = Some(err.to_string()),
        }
        match whcode_app::panels::subagent_runs(&conn, session) {
            Ok(runs) => snapshot.subagents = runs,
            Err(err) => {
                if snapshot.error.is_none() {
                    snapshot.error = Some(err.to_string());
                }
            }
        }
        match whcode_app::approval_rules::list_rules(&conn, &self.policy, &self.actor) {
            Ok(rules) => snapshot.rules = rules,
            Err(err) => {
                if snapshot.error.is_none() {
                    snapshot.error = Some(err.to_string());
                }
            }
        }
        match whcode_app::panels::usage_anchor(&conn) {
            Ok(usage) => snapshot.usage = usage,
            Err(err) => {
                if snapshot.error.is_none() {
                    snapshot.error = Some(err.to_string());
                }
            }
        }
        snapshot
    }

    /// 证书库状态（T407／FR-800）：工作区证书目录只读状态，不含私钥内容。
    fn tls_status(&self) -> Result<whcode_domain::TlsStatus, WhError> {
        let Some(workspace) = self.workspace.as_deref() else {
            return Err(WhError::invalid_state(
                "证书状态需要工作区根（装配根未注入）",
            ));
        };
        let paths = whcode_app::cert::CertPaths::for_workspace(workspace);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
        whcode_app::cert::status(&paths, now_ms)
    }
}

/// TUI/GUI 写命令执行器（T177/FR-623、ADR-056 Phase 2）：与视图数据源共享同一条
/// 工作区连接（`Arc<Mutex>`——GUI 后台执行 turn 需跨线程，互斥保证单写路径；
/// Check 98 口径——写者服务/单连接为唯一写路径），经 `whcode-app::commands` 门面执行。
pub struct TuiCommandExecutor {
    conn: Arc<Mutex<Connection>>,
    /// 工作区根（T392／FR-776）：前像恢复写回工作区文件——装配细节由执行器注入，
    /// 前端命令不携带路径（`SessionRestore.workspace` 在此统一覆写）。
    workspace: Option<std::path::PathBuf>,
}

impl TuiCommandExecutor {
    #[must_use]
    pub fn new(conn: Arc<Mutex<Connection>>) -> Self {
        Self {
            conn,
            workspace: None,
        }
    }

    /// 注入的工作区根（spec 门禁命令与前像恢复共用；未注入显式失败）。
    fn workspace(&self) -> Result<std::path::PathBuf, WhError> {
        self.workspace
            .clone()
            .ok_or_else(|| WhError::invalid_state("写命令需要工作区根（装配根未注入）"))
    }

    /// 注入工作区根（前像恢复需要；未注入时恢复动作显式失败）。
    #[must_use]
    pub fn with_workspace(mut self, workspace: std::path::PathBuf) -> Self {
        self.workspace = Some(workspace);
        self
    }

    /// 证书写操作（ADR-092／FR-800 批 3，ADR-040 决策 4 修订）：装配根持有工作区与连接，
    /// 构造 `CertPaths`＋`StoreAudit` 后委托 app 层 `cert::*`（降档确认与审计由 app 保证，
    /// 私钥材料只在本帧存活，不写日志／事件）。见 `FrontendCommand::CertWrite` 注释。
    fn execute_cert_write(
        &self,
        action: whcode_app::commands::CertWriteAction,
    ) -> Result<whcode_app::CommandOutcome, WhError> {
        use whcode_app::commands::CertWriteAction;
        let workspace = self.workspace()?;
        let paths = whcode_app::cert::CertPaths::for_workspace(&workspace);
        let conn = self.conn.lock_or_recover();
        let policy = DefaultPolicy;
        let actor = whcode_app::actor_with_all_capabilities("tui-local");
        let audit = whcode_app::cert::StoreAudit;
        let status = match action {
            CertWriteAction::SetModes {
                outbound,
                inbound,
                confirm,
                now_ms,
            } => whcode_app::cert::update_settings(
                &conn,
                &paths,
                &policy,
                &actor,
                &audit,
                whcode_domain::TlsSettings {
                    schema_version: whcode_domain::SETTINGS_SCHEMA_VERSION,
                    outbound,
                    inbound,
                },
                confirm,
                now_ms,
            )?,
            CertWriteAction::WriteCa {
                kind,
                pem,
                confirm,
                now_ms,
            } => whcode_app::cert::write_ca(
                &conn, &paths, &policy, &actor, &audit, kind, &pem, confirm, now_ms,
            )?,
            CertWriteAction::ResetCa { kind, now_ms } => {
                whcode_app::cert::reset_ca(&conn, &paths, &policy, &actor, &audit, kind, now_ms)?
            }
            CertWriteAction::WriteServer {
                cert_pem,
                key_pem,
                confirm,
                now_ms,
            } => whcode_app::cert::write_server_cert(
                &conn, &paths, &policy, &actor, &audit, &cert_pem, &key_pem, confirm, now_ms,
            )?,
            CertWriteAction::RegenerateServer {
                required_sans,
                now_ms,
            } => whcode_app::cert::regenerate_server_cert(
                &conn,
                &paths,
                &policy,
                &actor,
                &audit,
                &required_sans,
                false,
                now_ms,
            )?,
        };
        Ok(whcode_app::CommandOutcome::CertWritten(Box::new(status)))
    }
}

impl whcode_app::commands::CommandExecutor for TuiCommandExecutor {
    fn execute(
        &self,
        command: whcode_app::FrontendCommand,
    ) -> Result<whcode_app::CommandOutcome, WhError> {
        // 证书写操作由装配根注入 CertPaths/CertAudit（门面不持有工作区上下文）。
        if let whcode_app::FrontendCommand::CertWrite(action) = command {
            return self.execute_cert_write(action);
        }
        let command = match command {
            whcode_app::FrontendCommand::SessionRestore {
                session_id,
                exec_id,
                confirm,
                ..
            } => whcode_app::FrontendCommand::SessionRestore {
                session_id,
                exec_id,
                workspace: self.workspace()?,
                confirm,
            },
            // 工作区 Git 写面（T465／FR-835）：工作区根由执行器注入，前端不传路径。
            whcode_app::FrontendCommand::GitStage { paths, stage, .. } => {
                whcode_app::FrontendCommand::GitStage {
                    paths,
                    stage,
                    workspace: self.workspace()?,
                }
            }
            whcode_app::FrontendCommand::GitCommit {
                message, confirm, ..
            } => whcode_app::FrontendCommand::GitCommit {
                message,
                workspace: self.workspace()?,
                confirm,
            },
            other => other,
        };
        // ADR-120 §7：会话创建/归档（实际执行，非预览）成功后自动触发生命周期 Hook——
        // 与 Web／CUI 同口径（失败隔离、不中断/回滚命令结果、无配置即空操作）。
        let lifecycle_event = match &command {
            whcode_app::FrontendCommand::SessionNew { .. } => {
                Some(whcode_app::hooks::HookEvent::SessionStart)
            }
            whcode_app::FrontendCommand::SessionArchive { archived: true, .. } => {
                Some(whcode_app::hooks::HookEvent::SessionEnd)
            }
            _ => None,
        };
        let actor = whcode_app::actor_with_all_capabilities("tui-local");
        let mut conn = self.conn.lock_or_recover();
        let outcome = whcode_app::execute_command(&mut conn, &DefaultPolicy, &actor, &command);
        // 先释放连接锁，再异步派发：不在调用线程（GUI UI 线程）同步阻塞。
        drop(conn);
        if matches!(outcome, Ok(whcode_app::CommandOutcome::Session(_)))
            && let Some(event) = lifecycle_event
            && let Ok(workspace) = self.workspace()
        {
            // z.J.043：GUI 侧异步执行接线——生命周期 Hook 在后台短线程运行（不在 GUI UI
            // 线程同步阻塞）。有界：Hook 子进程受 `HOOK_RUN_TIMEOUT_SECS` 约束；失败隔离
            // 由 `dispatch_session_lifecycle` 承担（不中断/回滚命令结果）；无配置即空操作；
            // 线程名固定便于诊断，spawn 失败不影响命令结果。
            let conn = std::sync::Arc::clone(&self.conn);
            let _ = std::thread::Builder::new()
                .name("whcode-hook-lifecycle".to_string())
                .spawn(move || {
                    let conn = conn.lock_or_recover();
                    whcode_app::hooks::dispatch_session_lifecycle(&workspace, &conn, &actor, event);
                });
        }
        outcome
    }

    /// 用户驱动目标验证（T447／ADR-122 §2.2）：装配根持工作区与连接，构造 shell 治理后
    /// 调验证后端；未启用 shell 治理显式拒绝（验证不可用，不伪造通过）。
    fn verify_goal(
        &self,
        session_id: &str,
    ) -> Result<whcode_app::goal_verification::VerificationOutcome, WhError> {
        let workspace = self.workspace()?;
        let governance = crate::shell_tool::build_governance(&workspace)?.ok_or_else(|| {
            WhError::invalid_state(
                "验证不可用：未启用 shell 治理（.whcode/shell.json opt-in，ADR-070）",
            )
        })?;
        let conn = self.conn.lock_or_recover();
        let actor = whcode_app::actor_with_all_capabilities("tui-local");
        whcode_app::goal_verification::run_verification(
            &conn,
            &DefaultPolicy,
            &actor,
            session_id,
            &governance,
            &workspace,
            None,
        )
    }

    /// 编辑并可选重置文件（T463／FR-833）：装配根持有工作区与连接，先恢复后回退。
    fn edit_replace(
        &self,
        session_id: &str,
        message_seq: i64,
        reset_files: bool,
    ) -> Result<whcode_app::edit::EditApplied, WhError> {
        let workspace = self.workspace()?;
        let actor = whcode_app::actor_with_all_capabilities("tui-local");
        let conn = self.conn.lock_or_recover();
        whcode_app::edit::apply_edit(
            &conn,
            &DefaultPolicy,
            &actor,
            session_id,
            message_seq,
            reset_files,
            &workspace,
        )
    }

    /// 工作区 Git 状态（T465／FR-835）：受控子进程执行固定命令，经应用层有界解析；
    /// 非 Git 工作区返回显式空态，其余失败照常报错（不冒充零变更）。
    fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
        let workspace = self.workspace()?;
        whcode_app::workspace::query_status(&workspace)
    }

    /// 暂存／取消暂存（T465／FR-835）：委托应用层（校验 → 审计 → 固定脚本执行），
    /// 装配根只负责注入工作区、连接与本地调用者。
    fn git_stage(
        &self,
        paths: &[String],
        stage: bool,
    ) -> Result<whcode_app::workspace::StageOutcome, WhError> {
        let workspace = self.workspace()?;
        let actor = actor_with_all_capabilities("gui-local");
        let conn = self
            .conn
            .lock()
            .map_err(|_| WhError::invalid_state("store 连接锁中毒"))?;
        whcode_app::workspace::stage_paths(&conn, &DefaultPolicy, &actor, &workspace, paths, stage)
    }

    /// 提交（T465／FR-835）：委托应用层；GUI 已在确认态之后才调用，故这里即执行。
    fn git_commit(&self, message: &str) -> Result<whcode_app::workspace::CommitOutcome, WhError> {
        let workspace = self.workspace()?;
        let actor = actor_with_all_capabilities("gui-local");
        let conn = self
            .conn
            .lock()
            .map_err(|_| WhError::invalid_state("store 连接锁中毒"))?;
        whcode_app::workspace::commit(&conn, &DefaultPolicy, &actor, &workspace, message, true)
    }

    /// 读取会话权限模式（z.K.052／FR-813 徽标）：只读，不触审计、不改状态；
    /// 授权事实以用户级清单为准（应用层 `current_permission_mode` 单一裁决）。
    fn permission_mode(
        &self,
        session_id: &str,
    ) -> Result<whcode_app::permission_mode::PermissionModeView, WhError> {
        let conn = self.conn.lock_or_recover();
        let actor = actor_with_all_capabilities("gui-local");
        whcode_app::current_permission_mode(&conn, &DefaultPolicy, &actor, session_id)
    }
}

/// 未选择会话时的显式提示（正确的空：不是“暂无数据”而是“还没有选择”）。
fn no_session(view: ViewId, texts: &I18n) -> ViewSnapshot {
    let mut snapshot = ViewSnapshot::empty(view);
    snapshot.summary = texts.resolve("tui.no_session").to_string();
    snapshot
}

/// 目标摘要（T447／FR-818）：当前 Goal 文本（截 60 字符）与待办完成/总数。
///
/// 无目标或读取失败返回空串——辅助显示不阻断主流程，也不伪造“0 个目标”。
fn goal_summary_line(
    conn: &Connection,
    session: &str,
    policy: &whcode_app::DefaultPolicy,
    actor: &whcode_app::Actor,
    texts: &I18n,
) -> String {
    let Ok(Some(goal)) = whcode_app::current_goal(conn, policy, actor, session) else {
        return String::new();
    };
    let mut text = goal.text.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    if text.chars().count() > GOAL_SUMMARY_CHARS {
        text = text.chars().take(GOAL_SUMMARY_CHARS).collect();
        text.push('…');
    }
    let todos = whcode_app::current_todos(conn, policy, actor, session).ok();
    let mut line = match todos {
        Some(view) if !view.items.is_empty() => {
            let counts = whcode_app::counts_by_status(&view.items);
            let done = counts.get("completed").copied().unwrap_or(0);
            let active = counts.get("in_progress").copied().unwrap_or(0);
            let mut line = texts.resolve_fmt(
                "tui.goal.summary",
                &[
                    ("goal", &text),
                    ("done", &done.to_string()),
                    ("total", &view.items.len().to_string()),
                ],
            );
            // 分组摘要（z.G.032）：有进行中条目时追加计数；0 不占位（正确的空）。
            if active > 0 {
                line.push_str(
                    &texts.resolve_fmt("tui.goal.active", &[("active", &active.to_string())]),
                );
            }
            line
        }
        _ => texts.resolve_fmt("tui.goal.summary_no_todos", &[("goal", &text)]),
    };
    // 验证徽标（ADR-122 §2.7）：按事件重放取末行状态；读失败不伪造（不加徽标）。
    if let Ok(rows) = whcode_store::goal_verification_rows(conn, session)
        && let Ok(timeline) = whcode_app::goal_verification::from_events(session, rows)
    {
        let badge = if timeline.goal_complete() {
            Some("tui.goal.verify_passed")
        } else {
            timeline.entries().last().map(|entry| {
                if entry.status == whcode_app::goal_verification::VerificationStatus::Started {
                    "tui.goal.verify_running"
                } else {
                    "tui.goal.verify_failed"
                }
            })
        };
        if let Some(key) = badge {
            line.push_str(" · ");
            line.push_str(texts.resolve(key));
        }
    }
    line
}

/// 载荷摘要：折叠空白并截断到 [`SUMMARY_CHARS`] 字符（不解析 JSON）。
fn summarize_payload(payload: &str) -> String {
    let collapsed: String = payload
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut summary: String = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if summary.chars().count() > SUMMARY_CHARS {
        summary = summary.chars().take(SUMMARY_CHARS).collect::<String>();
        summary.push('…');
    }
    summary
}

/// 后台 shell 任务只读来源（FR-814／T443）：复用 turn 同一条治理束与任务表。
///
/// 只读：`task_list` 刷新状态并做有界尾读，不启动／停止任务。
pub struct ShellBackgroundTasks {
    governance: Arc<whcode_tools::ShellGovernance>,
}

impl ShellBackgroundTasks {
    /// 由 shell 治理束构造（与 LLM 执行器同一实例，任务表因此同源）。
    #[must_use]
    pub fn new(governance: Arc<whcode_tools::ShellGovernance>) -> Self {
        Self { governance }
    }
}

impl whcode_gui::BackgroundTaskSource for ShellBackgroundTasks {
    fn tasks(&self) -> Result<Vec<whcode_gui::BackgroundTaskRow>, WhError> {
        Ok(self
            .governance
            .executor
            .task_list()?
            .into_iter()
            .map(|task| whcode_gui::BackgroundTaskRow {
                task_id: task.task_id,
                status: task.status.as_str().to_string(),
                exit_code: task.exit_code,
                output_tail: task.output_tail,
                truncated: task.truncated,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{StoreViewSource, summarize_payload};
    use whcode_app::view_source::{ViewId, ViewSource};
    use whcode_domain::TaskStatus;
    use whcode_domain::i18n::{I18n, LocaleSource};
    use whcode_domain::sync::MutexExt as _;
    use whcode_store::tasks::NewTask;
    use whcode_store::{insert_task, update_task_status};

    fn migrated_conn() -> duckdb::Connection {
        let conn = duckdb::Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    #[test]
    fn empty_workspace_reports_correct_emptiness() {
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(migrated_conn())),
            I18n::default(),
        );
        let sessions = source.snapshot(ViewId::Sessions, None);
        assert!(sessions.sessions.is_empty(), "空工作区无会话");
        assert!(sessions.summary.is_empty(), "会话视图不带摘要");

        let tasks = source.snapshot(ViewId::Tasks, None);
        assert_eq!(
            tasks.summary, "（未选择会话——按 j/k 选择会话）",
            "未选择会话是显式状态"
        );
        // 英文文本层：同一快照的摘要切换语言（数据字段不翻译）。
        let english = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(migrated_conn())),
            I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit),
        );
        let tasks = english.snapshot(ViewId::Tasks, None);
        assert_eq!(tasks.summary, "(no session selected — press j/k)");
    }

    #[test]
    fn context_view_reports_window_badge_and_cache_hit() {
        let conn = migrated_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-E', '上下文徽标', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
            [],
        )
        .expect("插入会话");
        for index in 0..3 {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, 'S-E', 'user', ?, 100, current_timestamp, NULL)",
                duckdb::params![format!("M-{index}"), format!("ref-{index}")],
            )
            .expect("插入消息");
        }
        conn.execute(
            "INSERT INTO usage_anchor
                 (scope, provider, model, prompt_tokens, completion_tokens, prompt_chars, ts,
                  cached_prompt_tokens)
             VALUES ('last', 'sensenova', '6.8-flash-lite', 200, 20, 800, epoch_ms(1000), 150)",
            [],
        )
        .expect("写入锚点");
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );
        let snapshot = source.snapshot(ViewId::Context, Some("S-E"));
        assert!(
            snapshot.summary.contains("已用 300"),
            "预算摘要同源：{}",
            snapshot.summary
        );
        assert_eq!(
            snapshot.context_summary,
            "上下文 300/4096 token · 最近一次请求缓存命中 75.0%（150/200） · 用量 0 轮 · 0 次请求 · 0/0 tokens · 缓存 0",
            "徽标必须同源带出已用／预算与缓存命中（z.E.023／FR-816）"
        );

        // 无锚点：缓存命中显式“未报告”，不伪造 0%。
        let conn = migrated_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-N', '无锚点', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
            [],
        )
        .expect("插入会话");
        let no_cache = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );
        let snapshot = no_cache.snapshot(ViewId::Context, Some("S-N"));
        assert_eq!(
            snapshot.context_summary,
            "上下文 0/4096 token · 最近一次请求缓存未报告 · 用量 0 轮 · 0 次请求 · 0/0 tokens · 缓存 0",
            "无锚点时缓存命中显式未报告（缺省不伪造 0%）"
        );
    }

    #[test]
    fn checkpoints_are_reachable_through_the_view_source_trait() {
        // 回归（2026-11-07）：`checkpoints` 曾落在固有 impl 上，GUI 经 `dyn ViewSource`
        // 派发只拿到默认空向量——“能编译”不等于“信号可达”（信号链完备原则）。
        let conn = migrated_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-K', '检查点数据源', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
            [],
        )
        .expect("插入会话");
        conn.execute(
            "INSERT INTO tasks (id, session_id, title, stage, status, parent_id, acceptance_json,
                                retry_count, updated_at)
             VALUES ('T-K', 'S-K', '检查点任务', 'implement', 'running', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp)",
            [],
        )
        .expect("插入任务");
        conn.execute(
            "INSERT INTO checkpoints (id, task_id, step, delta_json, message_cursor,
                                      artifact_refs_json, ts)
             VALUES ('C-K', 'T-K', 1, CAST('{\"from\":\"ready\",\"to\":\"running\"}' AS JSON)::VARIANT,
                     'M-1', CAST('[]' AS JSON)::VARIANT, current_timestamp)",
            [],
        )
        .expect("插入检查点");
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );

        // 关键：经 trait 对象调用（GUI 的实际路径），而非具体类型。
        let view: &dyn ViewSource = &source;
        let points = view.checkpoints("T-K");
        assert_eq!(points.len(), 1, "trait 派发必须命中装配根实现");
        assert_eq!(points[0].id, "C-K");
        assert_eq!(points[0].step, 1);
        assert!(
            points[0].summary.contains("to=running"),
            "{}",
            points[0].summary
        );

        // 不存在的任务：trait 契约是空向量（不得 panic，也不伪造条目）。
        assert!(view.checkpoints("T-none").is_empty());
    }

    #[test]
    fn sessions_and_events_come_from_app_service() {
        let conn = migrated_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-T', '数据源测试', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'plan')",
            [],
        )
        .expect("插入会话");
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id, kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', 'S-T', NULL, NULL, NULL, 'RequestStarted', CAST('{\"model\":\"demo\"}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
            [],
        )
        .expect("插入事件");
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );

        let sessions = source.snapshot(ViewId::Sessions, None);
        assert_eq!(sessions.sessions.len(), 1);
        assert_eq!(sessions.sessions[0].id, "S-T");
        assert_eq!(sessions.sessions[0].stage, "plan");

        let events = source.snapshot(ViewId::Events, Some("S-T"));
        assert_eq!(events.events.len(), 1);
        assert_eq!(events.events[0].seq, 1);
        assert_eq!(events.events[0].kind, "RequestStarted");
        assert!(
            events.summary.starts_with("会话 S-T · 游标"),
            "摘要行写明会话与游标：{}",
            events.summary
        );
    }

    /// diff 夹具：S-T 三个任务（completed 2 条件 / failed 1 条件 / running 1 条件）。
    fn seed_diff_fixture(conn: &duckdb::Connection) {
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-T', '差异测试', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
            [],
        )
        .expect("插入会话");
        for (id, acceptance, ts) in [
            ("T-1", "[\"条件甲\",\"条件乙\"]", 1_000_u64),
            ("T-2", "[\"条件丙\"]", 2_000),
            ("T-3", "[\"条件丁\"]", 3_000),
        ] {
            insert_task(
                conn,
                &NewTask {
                    id,
                    session_id: "S-T",
                    title: "任务",
                    stage: "implement",
                    parent_id: None,
                    acceptance_json: acceptance,
                },
                ts,
            )
            .expect("插入任务");
        }
        update_task_status(conn, "T-1", TaskStatus::Completed, 0, 4_100).expect("完成");
        update_task_status(conn, "T-2", TaskStatus::Failed, 0, 4_200).expect("失败");
        update_task_status(conn, "T-3", TaskStatus::Running, 0, 4_300).expect("执行中");
    }

    #[test]
    fn diff_view_wires_converge_differences() {
        let conn = migrated_conn();
        seed_diff_fixture(&conn);
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );

        let diff = source.snapshot(ViewId::Diff, Some("S-T"));
        assert_eq!(
            diff.summary, "会话 S-T · 任务 3 · 通过 2 / 失败 1 / 未测 1",
            "摘要行写明核对结果：{}",
            diff.summary
        );
        // 差异行按 updated_at 倒序：T-3（未测，marker 空格）→ T-2（失败，marker '-'）；
        // T-1 全部通过不产生差异行。
        assert_eq!(diff.diff.len(), 2);
        assert_eq!(diff.diff[0].marker, ' ');
        assert_eq!(diff.diff[0].text, "T-3 条件丁 — 未测试：无运行结果引用");
        assert_eq!(diff.diff[1].marker, '-');
        assert_eq!(diff.diff[1].text, "T-2 条件丙 — 验收失败：task:T-2:failed");

        // 未选择会话是显式状态（正确的空），不是“暂无数据”。
        let none = source.snapshot(ViewId::Diff, None);
        assert_eq!(none.summary, "（未选择会话——按 j/k 选择会话）");
        assert!(none.diff.is_empty());

        // 英文文本层：摘要切换语言，差异行数据字段不翻译。
        let english_conn = migrated_conn();
        seed_diff_fixture(&english_conn);
        let english = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(english_conn)),
            I18n::load("en", LocaleSource::Explicit),
        );
        let diff = english.snapshot(ViewId::Diff, Some("S-T"));
        assert_eq!(
            diff.summary,
            "Session S-T · tasks 3 · pass 2 / fail 1 / untested 1"
        );
        assert_eq!(diff.diff.len(), 2);
    }

    #[test]
    fn payload_summary_is_bounded_and_single_line() {
        let raw = "{\n  \"text\": \"line one\\nline two\"\n}";
        let summary = summarize_payload(raw);
        assert!(!summary.contains('\n'), "摘要必须单行");
        let long = "x".repeat(500);
        let summary = summarize_payload(&long);
        assert_eq!(summary.chars().count(), 97, "96 字符 + 省略号");
        assert!(summary.ends_with('…'));
    }

    /// Check 348：TUI 事件行对工具调用给结构化文本，结束事件按同页开始事件配对工具名。
    #[test]
    fn tool_call_event_rows_are_structured_and_paired() {
        let conn = migrated_conn();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
             VALUES ('S-TC', '工具卡', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
            [],
        )
        .expect("插入会话");
        for (seq, id, kind, payload) in [
            (
                1_i64,
                "E-TC-1",
                "ToolCallStarted",
                r#"{"tool_name":"read_file","tool_call_id":"call-1","exec_id":"exec-9","iteration":2}"#,
            ),
            (
                2,
                "E-TC-2",
                "ToolCallFinished",
                r#"{"tool_call_id":"call-1","exec_id":"exec-9","state":"completed","duration_ms":42,"output_value":"done"}"#,
            ),
            (
                3,
                "E-TC-3",
                "ToolCallFinished",
                r#"{"tool_call_id":"call-2","state":"failed","error_code":"permission_denied","duration_ms":7}"#,
            ),
        ] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, 'S-TC', NULL, NULL, NULL, ?, CAST(? AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                duckdb::params![seq, id, kind, payload],
            )
            .expect("插入事件");
        }
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );
        let events = source.snapshot(ViewId::Events, Some("S-TC"));
        assert_eq!(events.events.len(), 3);
        let started = &events.events[0].summary;
        assert!(
            started.contains("read_file")
                && started.contains("exec-9")
                && started.contains("迭代 2"),
            "开始行含工具、执行与轮次：{started}"
        );
        let finished = &events.events[1].summary;
        assert!(
            finished.contains("read_file") && finished.contains("state=completed"),
            "结束行靠配对补工具名：{finished}"
        );
        assert!(finished.contains("42") && finished.contains("输出=done"));
        let unpaired = &events.events[2].summary;
        assert!(
            unpaired.contains('?') && unpaired.contains("permission_denied"),
            "未配对结束事件显式呈现缺失：{unpaired}"
        );
    }

    /// 内容检索（T319／FR-780）：数据源委托应用命令，同一权限与片段口径。
    #[test]
    fn content_search_delegates_to_app_command() {
        let conn = migrated_conn();
        whcode_store::create_session_with_id(&conn, "S-C", "检索会话", "active", 1_000)
            .expect("创建会话");
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts)
             VALUES ('M-1', 'S-C', 'assistant', '台账视图的检索正文里包含关键词', 8,
                     current_timestamp)",
            [],
        )
        .expect("插入消息");
        let source = StoreViewSource::new(
            std::sync::Arc::new(std::sync::Mutex::new(conn)),
            I18n::default(),
        );
        let hits = source.content_search("检索正文", 10).expect("检索");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, "S-C");
        assert_eq!(hits[0].role, "assistant");
        assert!(hits[0].snippet.contains("检索正文"));

        // 空词：应用命令的显式错误穿透数据源。
        let err = source.content_search("   ", 10).expect_err("空词");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    }

    /// ADR-120 §7：GUI／TUI 共用的 `TuiCommandExecutor` 在会话创建成功后自动触发
    /// `session_start`——已信任 Hook 受限执行并写执行审计（可归因）；证明 GUI／TUI 接线。
    #[test]
    fn tui_executor_dispatches_trusted_session_start_hook() {
        use std::sync::{Arc, Mutex};
        use whcode_app::commands::CommandExecutor;
        let workspace =
            std::env::temp_dir().join(format!("whcode-tui-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&workspace);
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode").join("hooks.json"),
            r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
        )
        .expect("写配置");
        // 文件库：授权清单按工作区路径定位（ADR-135），Hook 分派线程与测试线程共享同一来源。
        let file_conn = duckdb::Connection::open(workspace.join("whcode.duckdb")).expect("打开库");
        whcode_store::apply_migrations(&file_conn).expect("迁移");
        let conn = Arc::new(Mutex::new(file_conn));
        // 持久信任（指纹匹配），使 session_start Hook 进入 ready。
        let registry = whcode_app::hooks::load_workspace_hooks(&workspace).expect("加载");
        let fingerprint = registry.hooks()[0].fingerprint();
        whcode_app::workspace_auth::WorkspaceAuthStore::for_connection(&conn.lock_or_recover())
            .expect("授权句柄")
            .update(|auth| {
                auth.hook_trust
                    .push(whcode_app::workspace_auth::HookTrustEntry {
                        hook_id: "notify".to_string(),
                        fingerprint,
                    });
            })
            .expect("写信任");

        let executor =
            super::TuiCommandExecutor::new(Arc::clone(&conn)).with_workspace(workspace.clone());
        executor
            .execute(whcode_app::FrontendCommand::SessionNew {
                title: "tui 会话".into(),
                model: None,
                now_ms: 1_000,
            })
            .expect("创建会话");

        // z.J.043：Hook 派发改为后台线程异步执行——轮询等待审计行写入（≤10 秒）。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let count = loop {
            let count: i64 = conn
                .lock_or_recover()
                .query_row(
                    "SELECT COUNT(*) FROM audit WHERE target = 'hook:notify' AND id LIKE 'A-hook-run-%'",
                    [],
                    |row| row.get(0),
                )
                .expect("查询审计");
            if count == 1 || std::time::Instant::now() >= deadline {
                break count;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(
            count, 1,
            "GUI／TUI 会话创建应触发 session_start 并写执行审计"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// z.J.043：GUI 侧生命周期 Hook 异步派发——`execute` 不等待慢 Hook（不阻塞调用线程），
    /// 且 Hook 最终完成并写审计。
    #[test]
    fn tui_executor_dispatches_lifecycle_hook_asynchronously() {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        use whcode_app::commands::CommandExecutor;
        let workspace =
            std::env::temp_dir().join(format!("whcode-tui-hook-async-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&workspace);
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        // 慢 Hook：约 2 秒（Windows 用 ping，Unix 用 sleep）。
        #[cfg(target_os = "windows")]
        let slow = "ping -n 3 127.0.0.1 > NUL";
        #[cfg(not(target_os = "windows"))]
        let slow = "sleep 2";
        std::fs::write(
            workspace.join(".whcode").join("hooks.json"),
            format!(r#"{{"hooks":[{{"id":"slow","event":"session_start","command":"{slow}"}}]}}"#),
        )
        .expect("写配置");
        let file_conn = duckdb::Connection::open(workspace.join("whcode.duckdb")).expect("打开库");
        whcode_store::apply_migrations(&file_conn).expect("迁移");
        let conn = Arc::new(Mutex::new(file_conn));
        let registry = whcode_app::hooks::load_workspace_hooks(&workspace).expect("加载");
        let fingerprint = registry.hooks()[0].fingerprint();
        whcode_app::workspace_auth::WorkspaceAuthStore::for_connection(&conn.lock_or_recover())
            .expect("授权句柄")
            .update(|auth| {
                auth.hook_trust
                    .push(whcode_app::workspace_auth::HookTrustEntry {
                        hook_id: "slow".to_string(),
                        fingerprint,
                    });
            })
            .expect("写信任");

        let executor =
            super::TuiCommandExecutor::new(Arc::clone(&conn)).with_workspace(workspace.clone());
        let started = Instant::now();
        executor
            .execute(whcode_app::FrontendCommand::SessionNew {
                title: "tui 异步会话".into(),
                model: None,
                now_ms: 1_000,
            })
            .expect("创建会话");
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "execute 不得同步等待慢 Hook：{elapsed:?}"
        );

        // 慢 Hook 最终完成并写审计（轮询 ≤10 秒）。
        let deadline = Instant::now() + Duration::from_secs(10);
        let count = loop {
            let count: i64 = conn
                .lock_or_recover()
                .query_row(
                    "SELECT COUNT(*) FROM audit WHERE target = 'hook:slow' AND id LIKE 'A-hook-run-%'",
                    [],
                    |row| row.get(0),
                )
                .expect("查询审计");
            if count == 1 || Instant::now() >= deadline {
                break count;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(count, 1, "异步派发的慢 Hook 最终必须写执行审计");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T447／ADR-122 §2.7：TUI 目标摘要追加验证徽标——无验证不加；started＝验证中；
    /// 终态 passed＝验证通过；非 passed＝验证未通过。读失败或无目标不伪造。
    #[test]
    fn goal_summary_appends_verification_badge() {
        let conn = migrated_conn();
        let policy = whcode_app::DefaultPolicy;
        let actor = whcode_app::actor_with_all_capabilities("tui-goal-test");
        let session = whcode_app::new_session(
            &conn,
            &policy,
            &actor,
            whcode_app::NewSession {
                title: "目标会话".to_string(),
                model: None,
                cwd: None,
            },
            1_000,
        )
        .expect("会话")
        .id;
        whcode_store::record_goal(&conn, &session, "完成 G4", "active", "set", "user", None)
            .expect("目标");
        let texts = I18n::default();
        let line = super::goal_summary_line(&conn, &session, &policy, &actor, &texts);
        assert!(line.contains("完成 G4"), "{line}");
        assert!(!line.contains("验证"), "无验证事件不得伪造徽标：{line}");

        whcode_store::record_goal_verification_started(&conn, &session, &session, 1, None)
            .expect("started");
        let line = super::goal_summary_line(&conn, &session, &policy, &actor, &texts);
        assert!(line.contains("验证中"), "{line}");

        whcode_store::record_goal_verification_finished(
            &conn,
            &session,
            &session,
            1,
            "completed",
            true,
            None,
            Some(0),
        )
        .expect("finished");
        let line = super::goal_summary_line(&conn, &session, &policy, &actor, &texts);
        assert!(line.contains("验证通过"), "{line}");
    }

    /// z.G.032：待办分组摘要——进行中计数在顶栏可见（0 不占位）。
    #[test]
    fn goal_summary_counts_in_progress_todos() {
        let conn = migrated_conn();
        let policy = whcode_app::DefaultPolicy;
        let actor = whcode_app::actor_with_all_capabilities("tui-todo-test");
        let session = whcode_app::new_session(
            &conn,
            &policy,
            &actor,
            whcode_app::NewSession {
                title: "待办会话".to_string(),
                model: None,
                cwd: None,
            },
            1_000,
        )
        .expect("会话")
        .id;
        whcode_store::record_goal(&conn, &session, "完成 G4", "active", "set", "user", None)
            .expect("目标");
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id, kind, \
                                 payload_json, ts, persistence_level) \
             VALUES ((SELECT COALESCE(MAX(seq), 0) + 1 FROM events), 'E-TODO', ?, NULL, NULL, NULL, \
                     'TodoUpdated', CAST(? AS JSON)::VARIANT, epoch_ms(2000), 'durable')",
            duckdb::params![
                session,
                r#"{"items":[{"content":"a","status":"completed"},{"content":"b","status":"in_progress"}]}"#
            ],
        )
        .expect("待办事件");
        let texts = I18n::default();
        let line = super::goal_summary_line(&conn, &session, &policy, &actor, &texts);
        assert!(line.contains("待办 1/2"), "{line}");
        assert!(line.contains("进行中 1"), "进行中计数必须可见：{line}");
    }
}
