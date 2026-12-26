//! # 用量事实（REC-006／005；对位上游 `model_usage`／`turn_usage`／`tool_usage`）
//!
//! 三个关系是**只读视图**（迁移 `0053_usage_facts.sql`），事实源是 `events`：
//!
//! | 视图 | 事实源事件 | 粒度 |
//! |---|---|---|
//! | `model_usage` | `RequestStarted` ＋ `RequestCompleted`／`RequestFailed` | 每次模型请求（request_id＋iteration） |
//! | `tool_usage` | `ToolCallStarted` ＋ `ToolCallFinished` | 每次工具调用（tool_call_id） |
//! | `turn_usage` | `TurnStarted`／`TurnFinished` ＋ 上面两视图 | 每个 turn |
//!
//! ## 口径与边界
//!
//! - **不物化**：视图即时投影，没有写通点、没有第二事实源，因此不存在“事件与用量不一致”
//!   的状态；替代物化表的条件见迁移文件头注释（测量证明读取不可接受时升级）。
//! - **不伪造**：事件未记录的列（上游的 `cost_estimate`／`reasoning_tokens` 等）不在投影中；
//!   token 缺省为 0 只表示“该请求没有上报”，不表示“用量为零”。
//! - **未闭合可见**：只有 `RequestStarted` 的请求投影为 `started`，只有 `TurnStarted` 的
//!   turn 投影为 `interrupted`——缺失终态是事实，不是错误。
//! - **有界**：所有列表查询的 `limit` 被钳制到 [`MAX_USAGE_ROWS`]；`limit == 0` 取上限，
//!   不返回无界结果。
//! - 不负责权限与展示；聚合只在本模块内完成（SQL 只在 store，ADR-018）。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError};

/// 单次列表查询的行数上限（有界；超出钳制，不截断静默）。
pub const MAX_USAGE_ROWS: usize = 200;

/// 一个 turn 的用量聚合（与 `turn_usage` 视图一一对应）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnUsage {
    /// 会话 ID。
    pub session_id: String,
    /// turn 标识（事件 payload 的 `turn_id`）。
    pub turn_id: String,
    /// 状态：`completed`／`error`／`interrupted`（无 `TurnFinished`）。
    pub status: String,
    /// 终止原因（`TurnFinished.termination_reason`；未闭合为 `None`）。
    pub termination_reason: Option<String>,
    /// 迭代次数（`TurnFinished.iterations`；未闭合为 `None`）。
    pub iterations: Option<i64>,
    /// 模型请求数（含 `failed`／`started`）。
    pub model_request_count: i64,
    /// 工具调用数。
    pub tool_call_count: i64,
    /// 输入 token 合计（`prompt_tokens`）。
    pub input_tokens: i64,
    /// 输出 token 合计（`completion_tokens`）。
    pub output_tokens: i64,
    /// 缓存命中 token 合计。
    pub cached_prompt_tokens: i64,
    /// turn 开始时间（Unix 微秒）。
    pub started_at_us: i64,
    /// turn 结束时间（Unix 微秒；未闭合为 `None`）。
    pub completed_at_us: Option<i64>,
}

/// 会话级用量合计（`SUM` over `turn_usage`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageTotals {
    /// turn 数（含未闭合）。
    pub turns: i64,
    /// 模型请求合计。
    pub model_requests: i64,
    /// 工具调用合计。
    pub tool_calls: i64,
    /// 输入 token 合计。
    pub input_tokens: i64,
    /// 输出 token 合计。
    pub output_tokens: i64,
    /// 缓存命中 token 合计。
    pub cached_prompt_tokens: i64,
}

/// 一次模型请求的用量（与 `model_usage` 视图一一对应）。
#[derive(Debug, Clone, PartialEq)]
pub struct ModelUsage {
    /// 逻辑请求 ID（同一 turn 的每次模型调用一个）。
    pub request_id: String,
    /// 迭代序号。
    pub iteration: i64,
    /// 启动该请求的 turn；历史事件可能缺失。
    pub turn_id: Option<String>,
    /// 供应商名。
    pub provider: Option<String>,
    /// 模型 ID。
    pub model: Option<String>,
    /// 协议名。
    pub protocol: Option<String>,
    /// 状态：`completed`／`failed`／`started`。
    pub status: String,
    /// 输入 token（缺省 0＝未上报）。
    pub prompt_tokens: i64,
    /// 输出 token（缺省 0＝未上报）。
    pub completion_tokens: i64,
    /// 缓存命中 token。
    pub cached_prompt_tokens: i64,
    /// 请求耗时（毫秒；`usage.latency_ms`）。
    pub latency_ms: Option<i64>,
    /// 结束原因（`RequestCompleted.finish_reason`）。
    pub finish_reason: Option<String>,
    /// 开始时间（Unix 微秒）。
    pub started_at_us: i64,
    /// 结束时间（Unix 微秒；未终态为 `None`）。
    pub completed_at_us: Option<i64>,
}

/// 一次工具调用的用量（与 `tool_usage` 视图一一对应）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUsage {
    /// 工具调用 ID。
    pub tool_call_id: String,
    /// 会话 ID。
    pub session_id: String,
    /// 所属 turn。
    pub turn_id: Option<String>,
    /// 触发该调用的模型请求。
    pub request_id: Option<String>,
    /// 迭代序号。
    pub iteration: Option<i64>,
    /// 工具名。
    pub tool_name: String,
    /// 终态（`ToolCallFinished.state`；未闭合为 `None`）。
    pub state: Option<String>,
    /// 副作用面（`ToolCallFinished.side_effect`）。
    pub side_effect: Option<String>,
    /// 执行耗时（毫秒）。
    pub duration_ms: Option<i64>,
    /// 开始时间（Unix 微秒）。
    pub started_at_us: i64,
    /// 结束时间（Unix 微秒）。
    pub finished_at_us: Option<i64>,
}

fn db_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::IoError, format!("{context}失败：{err}"))
}

/// 钳制列表行数：`0` 取上限，超限钳到上限（有界，不隐藏）。
fn clamp_limit(limit: usize) -> i64 {
    if limit == 0 || limit > MAX_USAGE_ROWS {
        i64::try_from(MAX_USAGE_ROWS).unwrap_or(i64::MAX)
    } else {
        i64::try_from(limit).unwrap_or(i64::MAX)
    }
}

/// 读取会话的 turn 用量（按开始时间倒序，有界）。
///
/// 会话不存在时返回**空列表**——调用方应先以 `session_exists` 区分“会话不存在”与
/// “会话无用量”，不得把两者都当作正确的空。
///
/// # Errors
///
/// 查询失败返回 `io_error`（消息含上下文与游标，不含事件正文）。
pub fn load_turn_usage(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<TurnUsage>, WhError> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id, turn_id, status, termination_reason, iterations,
                    model_request_count, tool_call_count, input_tokens, output_tokens,
                    cached_prompt_tokens, epoch_us(started_at),
                    CASE WHEN completed_at IS NULL THEN NULL ELSE epoch_us(completed_at) END
             FROM turn_usage WHERE session_id = ?
             ORDER BY started_at DESC, turn_id DESC LIMIT ?",
        )
        .map_err(|err| db_err("准备 turn 用量查询", err))?;
    let rows = stmt
        .query_map(params![session_id, clamp_limit(limit)], |row| {
            Ok(TurnUsage {
                session_id: row.get(0)?,
                turn_id: row.get(1)?,
                status: row.get(2)?,
                termination_reason: row.get(3)?,
                iterations: row.get(4)?,
                model_request_count: row.get(5)?,
                tool_call_count: row.get(6)?,
                input_tokens: row.get(7)?,
                output_tokens: row.get(8)?,
                cached_prompt_tokens: row.get(9)?,
                started_at_us: row.get(10)?,
                completed_at_us: row.get(11)?,
            })
        })
        .map_err(|err| db_err("查询 turn 用量", err))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| db_err("读取 turn 用量行", err))?);
    }
    Ok(out)
}

/// 读取会话的用量合计；无行时返回全零（不是错误）。
///
/// # Errors
///
/// 查询失败返回 `io_error`。
pub fn load_usage_totals(conn: &Connection, session_id: &str) -> Result<UsageTotals, WhError> {
    let totals = conn
        .query_row(
            "SELECT count(*), COALESCE(sum(model_request_count), 0),
                    COALESCE(sum(tool_call_count), 0), COALESCE(sum(input_tokens), 0),
                    COALESCE(sum(output_tokens), 0), COALESCE(sum(cached_prompt_tokens), 0)
             FROM turn_usage WHERE session_id = ?",
            params![session_id],
            |row| {
                Ok(UsageTotals {
                    turns: row.get(0)?,
                    model_requests: row.get(1)?,
                    tool_calls: row.get(2)?,
                    input_tokens: row.get(3)?,
                    output_tokens: row.get(4)?,
                    cached_prompt_tokens: row.get(5)?,
                })
            },
        )
        .map_err(|err| db_err("聚合会话用量", err))?;
    Ok(totals)
}

/// 读取会话的模型请求用量（按开始时间倒序，有界）。
///
/// # Errors
///
/// 查询失败返回 `io_error`。
pub fn load_model_usage(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<ModelUsage>, WhError> {
    let mut stmt = conn
        .prepare(
            "SELECT request_id, iteration, turn_id, provider, model, protocol, status,
                    prompt_tokens, completion_tokens, cached_prompt_tokens, latency_ms,
                    finish_reason, epoch_us(started_at),
                    CASE WHEN completed_at IS NULL THEN NULL ELSE epoch_us(completed_at) END
             FROM model_usage WHERE session_id = ?
             ORDER BY started_at DESC, request_id DESC, iteration DESC LIMIT ?",
        )
        .map_err(|err| db_err("准备模型用量查询", err))?;
    let rows = stmt
        .query_map(params![session_id, clamp_limit(limit)], |row| {
            Ok(ModelUsage {
                request_id: row.get(0)?,
                iteration: row.get(1)?,
                turn_id: row.get(2)?,
                provider: row.get(3)?,
                model: row.get(4)?,
                protocol: row.get(5)?,
                status: row.get(6)?,
                prompt_tokens: row.get(7)?,
                completion_tokens: row.get(8)?,
                cached_prompt_tokens: row.get(9)?,
                latency_ms: row.get(10)?,
                finish_reason: row.get(11)?,
                started_at_us: row.get(12)?,
                completed_at_us: row.get(13)?,
            })
        })
        .map_err(|err| db_err("查询模型用量", err))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| db_err("读取模型用量行", err))?);
    }
    Ok(out)
}

/// 读取会话的工具调用用量（按开始时间倒序，有界）。
///
/// # Errors
///
/// 查询失败返回 `io_error`。
pub fn load_tool_usage(
    conn: &Connection,
    session_id: &str,
    limit: usize,
) -> Result<Vec<ToolUsage>, WhError> {
    let mut stmt = conn
        .prepare(
            "SELECT tool_call_id, session_id, turn_id, request_id, iteration, tool_name,
                    state, side_effect, duration_ms, epoch_us(started_at),
                    CASE WHEN finished_at IS NULL THEN NULL ELSE epoch_us(finished_at) END
             FROM tool_usage WHERE session_id = ?
             ORDER BY started_at DESC, tool_call_id DESC LIMIT ?",
        )
        .map_err(|err| db_err("准备工具用量查询", err))?;
    let rows = stmt
        .query_map(params![session_id, clamp_limit(limit)], |row| {
            Ok(ToolUsage {
                tool_call_id: row.get(0)?,
                session_id: row.get(1)?,
                turn_id: row.get(2)?,
                request_id: row.get(3)?,
                iteration: row.get(4)?,
                tool_name: row.get(5)?,
                state: row.get(6)?,
                side_effect: row.get(7)?,
                duration_ms: row.get(8)?,
                started_at_us: row.get(9)?,
                finished_at_us: row.get(10)?,
            })
        })
        .map_err(|err| db_err("查询工具用量", err))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| db_err("读取工具用量行", err))?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::apply_migrations;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn insert_session(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES (?, ?, current_timestamp, current_timestamp, 'active')",
            params![id, format!("会话 {id}")],
        )
        .expect("插入会话");
    }

    /// 插入一条事件（测试夹具）。
    #[expect(
        clippy::too_many_arguments,
        reason = "测试夹具按事件列平铺参数，拆结构体会让每条事件更难读"
    )]
    fn insert_event(
        conn: &Connection,
        seq: i64,
        session: &str,
        request: Option<&str>,
        tool_call: Option<&str>,
        kind: &str,
        payload: serde_json::Value,
        ts_us: i64,
    ) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, request_id, tool_call_id, kind,
                                 payload_json, ts, persistence_level)
             VALUES (?, ?, ?, ?, ?, ?, CAST(? AS JSON)::VARIANT, make_timestamp(?), 'redacted')",
            params![
                seq,
                format!("EV-{seq}"),
                session,
                request,
                tool_call,
                kind,
                payload.to_string(),
                ts_us
            ],
        )
        .expect("插入事件");
    }

    /// 一次完整 turn：TurnStarted → RequestStarted/Completed → ToolCallStarted/Finished
    /// → TurnFinished。
    fn seed_complete_turn(conn: &Connection, session: &str, turn: &str) {
        insert_session(conn, session);
        let base = 1_700_000_000_000_000_i64;
        insert_event(
            conn,
            1,
            session,
            None,
            None,
            "TurnStarted",
            serde_json::json!({"kind": "TurnStarted", "turn_id": turn, "depth": 0}),
            base,
        );
        insert_event(
            conn,
            2,
            session,
            Some("R-1"),
            None,
            "RequestStarted",
            serde_json::json!({
                "kind": "RequestStarted", "turn_id": turn, "request_id": "R-1",
                "iteration": 1, "provider": "p", "model": "m", "protocol": "openai",
            }),
            base + 1_000,
        );
        insert_event(
            conn,
            3,
            session,
            Some("R-1"),
            None,
            "RequestCompleted",
            serde_json::json!({
                "kind": "RequestCompleted", "turn_id": turn, "request_id": "R-1",
                "iteration": 1, "finish_reason": "stop",
                "usage": {"prompt_tokens": 100, "completion_tokens": 20,
                          "cached_prompt_tokens": 5, "latency_ms": 900},
            }),
            base + 1_901_000,
        );
        insert_event(
            conn,
            4,
            session,
            Some("R-1"),
            Some("C-1"),
            "ToolCallStarted",
            serde_json::json!({
                "kind": "ToolCallStarted", "turn_id": turn, "request_id": "R-1",
                "tool_call_id": "C-1", "tool_name": "read_file", "iteration": 1,
            }),
            base + 2_000_000,
        );
        insert_event(
            conn,
            5,
            session,
            Some("R-1"),
            Some("C-1"),
            "ToolCallFinished",
            serde_json::json!({
                "kind": "ToolCallFinished", "turn_id": turn, "request_id": "R-1",
                "tool_call_id": "C-1", "state": "completed",
                "side_effect": "read_only", "duration_ms": 12,
            }),
            base + 2_012_000,
        );
        insert_event(
            conn,
            6,
            session,
            None,
            None,
            "TurnFinished",
            serde_json::json!({
                "kind": "TurnFinished", "turn_id": turn, "request_id": "R-1",
                "termination_reason": "model_finished", "iterations": 1,
            }),
            base + 3_000_000,
        );
    }

    #[test]
    fn views_extract_complete_turn_facts() {
        let conn = migrated();
        seed_complete_turn(&conn, "S-1", "T-1");

        let turns = load_turn_usage(&conn, "S-1", 10).expect("turn 用量");
        assert_eq!(turns.len(), 1);
        let turn = &turns[0];
        assert_eq!(turn.turn_id, "T-1");
        assert_eq!(turn.status, "completed");
        assert_eq!(turn.termination_reason.as_deref(), Some("model_finished"));
        assert_eq!(turn.iterations, Some(1));
        assert_eq!(turn.model_request_count, 1);
        assert_eq!(turn.tool_call_count, 1);
        assert_eq!(turn.input_tokens, 100);
        assert_eq!(turn.output_tokens, 20);
        assert_eq!(turn.cached_prompt_tokens, 5);
        assert!(turn.completed_at_us.is_some());

        let models = load_model_usage(&conn, "S-1", 10).expect("模型用量");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].status, "completed");
        assert_eq!(models[0].provider.as_deref(), Some("p"));
        assert_eq!(models[0].model.as_deref(), Some("m"));
        assert_eq!(models[0].prompt_tokens, 100);
        assert_eq!(models[0].latency_ms, Some(900));
        assert_eq!(models[0].finish_reason.as_deref(), Some("stop"));

        let tools = load_tool_usage(&conn, "S-1", 10).expect("工具用量");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].tool_name, "read_file");
        assert_eq!(tools[0].state.as_deref(), Some("completed"));
        assert_eq!(tools[0].duration_ms, Some(12));

        let totals = load_usage_totals(&conn, "S-1").expect("合计");
        assert_eq!(totals.turns, 1);
        assert_eq!(totals.model_requests, 1);
        assert_eq!(totals.tool_calls, 1);
        assert_eq!(totals.input_tokens, 100);
        assert_eq!(totals.output_tokens, 20);
        assert_eq!(totals.cached_prompt_tokens, 5);
    }

    #[test]
    fn failed_and_unfinished_requests_stay_visible() {
        let conn = migrated();
        insert_session(&conn, "S-2");
        insert_event(
            &conn,
            1,
            "S-2",
            None,
            None,
            "TurnStarted",
            serde_json::json!({"kind": "TurnStarted", "turn_id": "T-2"}),
            1_000,
        );
        insert_event(
            &conn,
            2,
            "S-2",
            Some("R-F"),
            None,
            "RequestStarted",
            serde_json::json!({"kind": "RequestStarted", "turn_id": "T-2",
                               "request_id": "R-F", "iteration": 1}),
            2_000,
        );
        insert_event(
            &conn,
            3,
            "S-2",
            Some("R-F"),
            None,
            "RequestFailed",
            serde_json::json!({"kind": "RequestFailed", "turn_id": "T-2",
                               "request_id": "R-F", "iteration": 1, "truncated": false}),
            3_000,
        );
        insert_event(
            &conn,
            4,
            "S-2",
            Some("R-U"),
            None,
            "RequestStarted",
            serde_json::json!({"kind": "RequestStarted", "turn_id": "T-2",
                               "request_id": "R-U", "iteration": 2}),
            4_000,
        );

        let models = load_model_usage(&conn, "S-2", 10).expect("模型用量");
        assert_eq!(models.len(), 2);
        let failed = models
            .iter()
            .find(|row| row.request_id == "R-F")
            .expect("失败请求");
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.prompt_tokens, 0, "未上报不等于有数值，缺省为 0");
        let started = models
            .iter()
            .find(|row| row.request_id == "R-U")
            .expect("未闭合请求");
        assert_eq!(started.status, "started");
        assert!(started.completed_at_us.is_none());

        let turns = load_turn_usage(&conn, "S-2", 10).expect("turn 用量");
        assert_eq!(turns.len(), 1, "无 TurnFinished 的 turn 仍须可见");
        assert_eq!(turns[0].status, "interrupted");
        assert_eq!(turns[0].model_request_count, 2);
    }

    #[test]
    fn turn_error_status_from_termination_reason() {
        let conn = migrated();
        insert_session(&conn, "S-3");
        insert_event(
            &conn,
            1,
            "S-3",
            None,
            None,
            "TurnStarted",
            serde_json::json!({"kind": "TurnStarted", "turn_id": "T-3"}),
            1_000,
        );
        insert_event(
            &conn,
            2,
            "S-3",
            None,
            None,
            "TurnFinished",
            serde_json::json!({"kind": "TurnFinished", "turn_id": "T-3",
                               "termination_reason": "error", "iterations": 2}),
            2_000,
        );
        let turns = load_turn_usage(&conn, "S-3", 10).expect("turn 用量");
        assert_eq!(turns[0].status, "error");
        assert_eq!(turns[0].iterations, Some(2));
        assert_eq!(turns[0].model_request_count, 0);
    }

    #[test]
    fn empty_session_totals_are_zero_not_error() {
        let conn = migrated();
        insert_session(&conn, "S-4");
        let totals = load_usage_totals(&conn, "S-4").expect("合计");
        assert_eq!(totals, UsageTotals::default());
        assert!(
            load_turn_usage(&conn, "S-4", 10)
                .expect("turn 用量")
                .is_empty()
        );
        assert!(
            load_model_usage(&conn, "S-4", 10)
                .expect("模型用量")
                .is_empty()
        );
        assert!(
            load_tool_usage(&conn, "S-4", 10)
                .expect("工具用量")
                .is_empty()
        );
    }

    #[test]
    fn limit_is_clamped_and_ordered_desc() {
        assert_eq!(clamp_limit(0), i64::try_from(MAX_USAGE_ROWS).unwrap());
        assert_eq!(clamp_limit(5), 5);
        assert_eq!(
            clamp_limit(MAX_USAGE_ROWS + 100),
            i64::try_from(MAX_USAGE_ROWS).unwrap()
        );

        let conn = migrated();
        insert_session(&conn, "S-5");
        for (index, turn) in ["T-A", "T-B", "T-C"].iter().enumerate() {
            let seq = i64::try_from(index).unwrap() * 2 + 1;
            let ts = 1_000 + i64::try_from(index).unwrap() * 10_000;
            insert_event(
                &conn,
                seq,
                "S-5",
                None,
                None,
                "TurnStarted",
                serde_json::json!({"kind": "TurnStarted", "turn_id": turn}),
                ts,
            );
            insert_event(
                &conn,
                seq + 1,
                "S-5",
                None,
                None,
                "TurnFinished",
                serde_json::json!({"kind": "TurnFinished", "turn_id": turn,
                                   "termination_reason": "model_finished", "iterations": 1}),
                ts + 5_000,
            );
        }
        let turns = load_turn_usage(&conn, "S-5", 2).expect("turn 用量");
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].turn_id, "T-C", "按开始时间倒序");
        assert_eq!(turns[1].turn_id, "T-B");
    }
}
