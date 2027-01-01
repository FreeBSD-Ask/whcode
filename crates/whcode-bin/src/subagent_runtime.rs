//! # 前端共用的子代理后台派发（z.F.025／026／028／FR-749／819／826）
//!
//! serve 守护循环在 turn 边界派发 `TurnOutcome::subagent_spawns`；TUI／GUI／CUI 的 turn
//! 走各自执行器，没有守护循环可挂。本模块把“有界槽位 → 子会话 turn → 终态回写父会话 →
//! 完成通知”抽成 `SubagentRuntime`，供三个前端执行器共用（子会话命名与终态事件形状
//! 复用 `serve` 的同一组原语，避免两套事实）。
//!
//! 边界：
//!
//! - **有界**：在途子代理 ≤ `max_in_flight`（默认 2，上限 8）；槽位满时不排队，直接把
//!   该派生意图落为 `failed` 终态（显式失败，不伪造成功、不无界累积，NFR-215）；
//! - **无每会话常驻线程**：worker 仅在派发期间存在，退出即释放槽位（RAII）；
//! - **fail-closed 审批**：子代理 turn 不带交互应答者——写类 `ask` 按“无人可问”失败，
//!   yolo／已存规则照常生效（与后台语义一致）；
//! - **唤醒通知**：完成（含失败）把一行 `<task-notification>` 放进有界通知队列，由界面
//!   空闲时取走并自动继续一轮；队列有界（超限丢最旧——通知是提示信号，终态事件才是事实）。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use duckdb::Connection;
use whcode_app::Actor;
use whcode_app::approval::ApprovalPolicy;
use whcode_app::turn::SubagentSpawn;
use whcode_domain::WhError;
use whcode_domain::approval::ApprovalRule;
use whcode_domain::sync::MutexExt as _;

/// 默认并发上限（run 级缺省值）。
pub(crate) const MAX_IN_FLIGHT_DEFAULT: usize = 2;

/// 并发上限的天花板（与全局有界执行器 `min(核数, 8)` 同口径）。
pub(crate) const MAX_IN_FLIGHT_CEILING: usize = 8;

/// 通知队列容量（有界；超出丢最旧）。
pub(crate) const NOTIFICATION_CAP: usize = 32;

/// 并发上限环境变量（装配期解析一次；非法值回落默认）。
pub(crate) const MAX_IN_FLIGHT_ENV: &str = "WHCODE_SUBAGENT_MAX_IN_FLIGHT";

/// 解析并发上限：钳制到 `1..=MAX_IN_FLIGHT_CEILING`；空／非法回落默认（不静默接受越界值）。
#[must_use]
pub(crate) fn max_in_flight_from(raw: Option<&str>) -> usize {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return MAX_IN_FLIGHT_DEFAULT;
    };
    match raw.parse::<usize>() {
        Ok(value) => value.clamp(1, MAX_IN_FLIGHT_CEILING),
        Err(_) => MAX_IN_FLIGHT_DEFAULT,
    }
}

/// 唤醒提示行（机器面向；含子代理 id、终态与子会话 id，供模型据 session 读回结果）。
#[must_use]
pub(crate) fn notification_line(subagent_id: &str, child_session: &str, state: &str) -> String {
    format!(
        "<task-notification> subagent {subagent_id} finished ({state}); child session: {child_session}. Read its result and continue."
    )
}

/// 子代理后台派发运行时（前端执行器共享；`Send + Sync`）。
pub(crate) struct SubagentRuntime {
    conn: Arc<Mutex<Connection>>,
    llm: Arc<crate::llm_provider::ServeLlm>,
    actor: Actor,
    workspace_root: PathBuf,
    max_in_flight: usize,
    in_flight: Arc<AtomicUsize>,
    notifications: Arc<Mutex<VecDeque<String>>>,
    workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl SubagentRuntime {
    /// 装配（并发上限取自 [`MAX_IN_FLIGHT_ENV`]，越界钳制到 `1..=8`）。
    #[must_use]
    pub(crate) fn new(
        conn: Arc<Mutex<Connection>>,
        llm: Arc<crate::llm_provider::ServeLlm>,
        actor: Actor,
        workspace_root: PathBuf,
    ) -> Self {
        let raw = std::env::var(MAX_IN_FLIGHT_ENV).ok();
        Self {
            conn,
            llm,
            actor,
            workspace_root,
            max_in_flight: max_in_flight_from(raw.as_deref()),
            in_flight: Arc::new(AtomicUsize::new(0)),
            notifications: Arc::new(Mutex::new(VecDeque::new())),
            workers: Mutex::new(Vec::new()),
        }
    }

    /// 提交派生意图：有空槽即派发；槽位满的把该意图落为显式 `failed` 终态。
    /// 返回实际派发数（其余已按失败收口，不排队、不累积）。
    pub(crate) fn submit(&self, spawns: Vec<SubagentSpawn>) -> usize {
        let mut dispatched = 0;
        for spawn in spawns {
            if self.try_acquire() {
                self.spawn_worker(spawn);
                dispatched += 1;
            } else {
                // 并发已满：仍要落终态，否则父会话的“运行中”会永远悬着。
                self.finalize_failed(&spawn);
            }
        }
        dispatched
    }

    /// 取走唤醒通知（有界队列；界面空闲时调用并自动继续一轮）。
    pub(crate) fn take_notifications(&self) -> Vec<String> {
        let mut queue = self.notifications.lock_or_recover();
        queue.drain(..).collect()
    }

    /// 等待在途子代理全部结束（测试收口用；有界超时，超时返回 `false`）。
    #[cfg(test)]
    #[must_use]
    fn wait_idle(&self, timeout: std::time::Duration) -> bool {
        let started = std::time::Instant::now();
        loop {
            if self.in_flight() == 0 {
                return true;
            }
            if started.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            let mut workers = self.workers.lock_or_recover();
            let mut index = 0;
            while index < workers.len() {
                if workers[index].is_finished() {
                    {
                        let _value = workers.swap_remove(index).join();
                    }
                } else {
                    index += 1;
                }
            }
        }
    }

    /// 当前在途子代理数（z.F.028 在途计数徽标与测试共用）。
    #[must_use]
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    /// 并发上限（装配期由 `WHCODE_SUBAGENT_MAX_IN_FLIGHT` 解析并钳制；z.F.028 徽标用）。
    #[must_use]
    pub(crate) fn max_in_flight(&self) -> usize {
        self.max_in_flight
    }

    fn try_acquire(&self) -> bool {
        let mut current = self.in_flight.load(Ordering::Acquire);
        loop {
            if current >= self.max_in_flight {
                return false;
            }
            match self.in_flight.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(observed) => current = observed,
            }
        }
    }

    fn push_notification(&self, line: String) {
        let mut queue = self.notifications.lock_or_recover();
        if queue.len() >= NOTIFICATION_CAP {
            queue.pop_front();
        }
        queue.push_back(line);
    }

    fn finalize_failed(&self, spawn: &SubagentSpawn) {
        let mut conn = self.conn.lock_or_recover();
        if write_terminal(&mut conn, spawn, "failed").is_err() {
            // 同上：只写静态原因，不插值子代理／子会话标识。
            eprintln!("子代理终态落父会话失败");
        }
        let child = crate::serve::subagent_session_id(&spawn.parent_session, &spawn.subagent_id);
        self.push_notification(notification_line(&spawn.subagent_id, &child, "failed"));
    }

    fn spawn_worker(&self, spawn: SubagentSpawn) {
        let conn = Arc::clone(&self.conn);
        let llm = Arc::clone(&self.llm);
        let actor = self.actor.clone();
        let workspace_root = self.workspace_root.clone();
        let slot = Arc::clone(&self.in_flight);
        let notifications = Arc::clone(&self.notifications);
        let fallback = spawn.clone();
        let worker = std::thread::Builder::new()
            .name("frontend-subagent-worker".to_string())
            .spawn(move || {
                struct SlotGuard(Arc<AtomicUsize>);
                impl Drop for SlotGuard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                let _slot = SlotGuard(slot);
                let child_session =
                    crate::serve::subagent_session_id(&spawn.parent_session, &spawn.subagent_id);
                let state =
                    run_subagent_turn(&conn, &llm, &actor, &workspace_root, &spawn, &child_session);
                let mut guard = conn.lock_or_recover();
                if write_terminal(&mut guard, &spawn, state).is_err() {
                    // 文案只写静态原因：插值子会话标识与错误正文会被判为明文落日志
                    //（AGENTS §5.2，Code Scanning rust/cleartext-logging）。
                    eprintln!("子代理终态落父会话失败");
                }
                drop(guard);
                let mut queue = notifications.lock_or_recover();
                if queue.len() >= NOTIFICATION_CAP {
                    queue.pop_front();
                }
                queue.push_back(notification_line(&spawn.subagent_id, &child_session, state));
            });
        match worker {
            Ok(handle) => self.workers.lock_or_recover().push(handle),
            Err(err) => {
                self.in_flight.fetch_sub(1, Ordering::AcqRel);
                eprintln!("子代理工作线程启动失败：{err}");
                self.finalize_failed(&fallback);
            }
        }
    }
}

fn run_subagent_turn(
    conn: &Arc<Mutex<Connection>>,
    llm: &Arc<crate::llm_provider::ServeLlm>,
    actor: &Actor,
    workspace_root: &std::path::Path,
    spawn: &SubagentSpawn,
    child_session: &str,
) -> &'static str {
    let mut connection = match conn.lock() {
        Ok(guard) => guard,
        Err(_) => return "failed",
    };
    if crate::serve::ensure_subagent_session(&connection, &spawn.parent_session, &spawn.subagent_id)
        .is_err()
    {
        return "failed";
    }
    let request_id = Some(whcode_app::llm::generate_request_id(
        child_session,
        &spawn.provider,
        &spawn.prompt,
        crate::serve::serve_now_ms(),
    ));
    let request = whcode_app::turn::TurnRequest {
        session_id: child_session.to_string(),
        provider: spawn.provider.clone(),
        prompt: spawn.prompt.clone(),
        model: None,
        max_tokens: None,
        thinking_level: None,
        request_id,
        iterations_limit: spawn.iterations_limit,
        budget_tokens: None,
        workspace_root: Some(workspace_root.to_path_buf()),
        depth: 1,
        steer: None,
        attachments: Vec::new(),
        client_id: None,
        tool_search: false,
        replacement_kind: None,
    };
    let context = llm.context();
    // 读放行、写询问；无交互应答者 ⇒ 写类 ask 按“无人可问”失败（fail-closed）。
    let policy = ApprovalPolicy::new(ApprovalRule::Allow, ApprovalRule::Ask);
    let mut gate = whcode_app::approval::ApprovalGate::for_store(actor.id.clone(), policy, None, 0)
        .with_yolo(
            whcode_app::permission_mode_is_yolo(&connection, &request.session_id).unwrap_or(false),
        );
    match whcode_app::turn::run_turn_with_approval(
        &mut connection,
        &whcode_app::DefaultPolicy,
        actor,
        &context,
        &request,
        None,
        None,
        &mut gate,
        crate::serve::serve_now_ms(),
    ) {
        Ok(_) => "completed",
        Err(_) => "failed",
    }
}

pub(crate) fn write_terminal(
    conn: &mut Connection,
    spawn: &SubagentSpawn,
    state: &str,
) -> Result<(), WhError> {
    let event = whcode_store::turn::TurnEventDraft {
        kind: whcode_domain::EventKind::ToolCallFinished,
        request_id: Some(spawn.subagent_id.clone()),
        tool_call_id: Some(spawn.tool_call_id.clone()),
        client_id: None,
        payload: serde_json::json!({
            "kind": whcode_domain::EventKind::ToolCallFinished.as_str(),
            "request_id": spawn.subagent_id.as_str(),
            "tool_call_id": spawn.tool_call_id.as_str(),
            "tool_name": "spawn_subagent",
            "state": state,
            "subagent_id": spawn.subagent_id.as_str(),
        }),
    };
    whcode_store::turn::append_turn(conn, &spawn.parent_session, &[event], &[])
        .map(|_| ())
        .map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("子代理终态落父会话失败：{err}"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use whcode_app::actor_with_all_capabilities;
    use whcode_domain::sync::MutexExt;

    fn migrated() -> duckdb::Connection {
        let conn = duckdb::Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn spawn_intent(parent: &str, id: &str) -> SubagentSpawn {
        SubagentSpawn {
            parent_session: parent.to_string(),
            parent_request_id: "req-1".to_string(),
            tool_call_id: format!("call-{id}"),
            subagent_id: id.to_string(),
            prompt: "做一件事".to_string(),
            provider: "missing-profile".to_string(),
            workspace_root: None,
            iterations_limit: None,
        }
    }

    #[test]
    fn failed_turn_writes_terminal_event_and_notification() {
        // 无剖面即无请求（ADR-031）：子 turn 结构化失败，终态落父会话、通知入队。
        let conn = migrated();
        let conn = Arc::new(Mutex::new(conn));
        {
            let guard = conn.lock_or_recover();
            guard
                .execute(
                    "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status, stage)
                     VALUES ('S-P', '父', epoch_ms(1000), epoch_ms(1000), NULL, FALSE, 'active', 'implement')",
                    [],
                )
                .expect("建父会话");
        }
        let workspace =
            whcode_platform::testing::temp_dir_path("whcode-subagent").expect("创建临时目录");
        std::fs::create_dir_all(&workspace).expect("工作区");
        let runtime = SubagentRuntime::new(
            Arc::clone(&conn),
            Arc::new(crate::llm_provider::ServeLlm::from_env(&workspace).expect("装配")),
            actor_with_all_capabilities("tui-local"),
            workspace.clone(),
        );
        let dispatched = runtime.submit(vec![spawn_intent("S-P", "a1")]);
        assert_eq!(dispatched, 1, "有空槽即派发");
        assert!(runtime.wait_idle(Duration::from_secs(5)), "5 秒内收口");
        assert_eq!(
            runtime.in_flight(),
            0,
            "worker 退出后槽位释放（RAII，含 panic）"
        );
        let guard = conn.lock_or_recover();
        let state: String = guard
            .query_row(
                "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
                 WHERE kind = 'ToolCallFinished' AND session_id = 'S-P'
                 ORDER BY seq DESC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .expect("终态事件");
        assert!(
            state.contains("\"failed\""),
            "无剖面按失败收口，不伪造成功：{state}"
        );
        let notes = runtime.take_notifications();
        assert_eq!(notes.len(), 1, "完成即通知（含失败）");
        assert!(notes[0].contains("a1"));
        std::fs::remove_dir_all(&workspace).ok();
    }

    #[test]
    fn max_in_flight_is_clamped_and_defaulted() {
        assert_eq!(max_in_flight_from(None), MAX_IN_FLIGHT_DEFAULT);
        assert_eq!(max_in_flight_from(Some("")), MAX_IN_FLIGHT_DEFAULT);
        assert_eq!(max_in_flight_from(Some("abc")), MAX_IN_FLIGHT_DEFAULT);
        assert_eq!(max_in_flight_from(Some("0")), 1, "越界钳到下限");
        assert_eq!(max_in_flight_from(Some("3")), 3);
        assert_eq!(max_in_flight_from(Some("99")), MAX_IN_FLIGHT_CEILING);
    }

    #[test]
    fn notification_line_names_subagent_and_child() {
        let line = notification_line("a1", "subagent:S-1:a1", "completed");
        assert!(line.starts_with("<task-notification>"));
        assert!(line.contains("a1"));
        assert!(line.contains("subagent:S-1:a1"));
        assert!(line.contains("completed"));
    }
}
