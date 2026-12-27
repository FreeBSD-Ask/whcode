//! # 用量只读视图（REC-006／005 增量二）
//!
//! 把 `whcode-store` 的三个用量视图（`model_usage`／`tool_usage`／`turn_usage`）聚合成
//! 前端可直接渲染的形状。四端（Web／GUI／TUI／CUI）只消费本模块，不各自拼 SQL
//! （ADR-018：SQL 只在 store）；本模块只做映射与有界参数，不做权限判定。
//!
//! 口径：数据是**只读投影**（事实源 `events`），本模块不写库、不缓存；`limit` 由
//! store 侧钳制（`MAX_USAGE_ROWS = 200`，`0` 取上限）。

use duckdb::Connection;
use whcode_domain::WhError;
use whcode_store::TurnUsage;

use crate::authz::require;
use crate::{Actor, Capability, Policy};

/// 默认返回的 turn 行数（面板首屏）。
pub const DEFAULT_USAGE_TURNS: usize = 20;

/// 会话用量合计（前端字段名与 JSON 一致，snake_case）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageTotalsView {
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

/// 单个 turn 的用量行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageTurnView {
    /// turn 标识。
    pub turn_id: String,
    /// `completed`／`error`／`interrupted`。
    pub status: String,
    /// 终止原因（未闭合为 `None`）。
    pub termination_reason: Option<String>,
    /// 迭代次数。
    pub iterations: Option<i64>,
    /// 模型请求数。
    pub model_requests: i64,
    /// 工具调用数。
    pub tool_calls: i64,
    /// 输入 token。
    pub input_tokens: i64,
    /// 输出 token。
    pub output_tokens: i64,
    /// 缓存命中 token。
    pub cached_prompt_tokens: i64,
    /// 开始时间（Unix 微秒）。
    pub started_at_us: i64,
    /// 结束时间（Unix 微秒；未闭合为 `None`）。
    pub completed_at_us: Option<i64>,
}

/// 一次用量查询的完整结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    /// 会话 ID（回显，便于前端防串台）。
    pub session_id: String,
    /// 合计。
    pub totals: UsageTotalsView,
    /// 最近 turn（按开始时间倒序，有界）。
    pub turns: Vec<UsageTurnView>,
}

fn map_turn(turn: TurnUsage) -> UsageTurnView {
    UsageTurnView {
        turn_id: turn.turn_id,
        status: turn.status,
        termination_reason: turn.termination_reason,
        iterations: turn.iterations,
        model_requests: turn.model_request_count,
        tool_calls: turn.tool_call_count,
        input_tokens: turn.input_tokens,
        output_tokens: turn.output_tokens,
        cached_prompt_tokens: turn.cached_prompt_tokens,
        started_at_us: turn.started_at_us,
        completed_at_us: turn.completed_at_us,
    }
}

/// 读取会话用量合计（上下文视图等只需合计的调用方使用）。
///
/// 与 `load_context` 同口径：先要求 [`Capability::SessionRead`]——只读数据也必须过
/// 权限判定，不得因“只是统计”而旁路（0 信任）。
///
/// # Errors
///
/// 权限拒绝返回 `permission_denied`；查询失败返回 `io_error`（不含事件正文）。
pub fn totals(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
) -> Result<UsageTotalsView, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let totals = whcode_store::load_usage_totals(conn, session_id)?;
    Ok(UsageTotalsView {
        turns: totals.turns,
        model_requests: totals.model_requests,
        tool_calls: totals.tool_calls,
        input_tokens: totals.input_tokens,
        output_tokens: totals.output_tokens,
        cached_prompt_tokens: totals.cached_prompt_tokens,
    })
}

/// 读取会话用量报告（合计＋最近 turn，有界）。
///
/// 会话不存在时返回空报告（合计为零、turns 为空）——调用方若需区分“会话不存在”
/// 与“会话无用量”，应先经 `whcode_store::overview::session_exists` 判定。
///
/// # Errors
///
/// 查询失败返回 `io_error`（不含事件正文）。
pub fn usage_report(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    limit: usize,
) -> Result<UsageReport, WhError> {
    let UsageTotalsView {
        turns,
        model_requests,
        tool_calls,
        input_tokens,
        output_tokens,
        cached_prompt_tokens,
    } = totals(conn, policy, actor, session_id)?;
    let rows = whcode_store::load_turn_usage(conn, session_id, limit)?;
    Ok(UsageReport {
        session_id: session_id.to_string(),
        totals: UsageTotalsView {
            turns,
            model_requests,
            tool_calls,
            input_tokens,
            output_tokens,
            cached_prompt_tokens,
        },
        turns: rows.into_iter().map(map_turn).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use duckdb::params;

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存数据库");
        whcode_store::apply_migrations(&conn).expect("迁移");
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

    fn insert_event(
        conn: &Connection,
        seq: i64,
        session: &str,
        kind: &str,
        payload: &str,
        ts: i64,
    ) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, ?, CAST(? AS JSON)::VARIANT, make_timestamp(?), 'redacted')",
            params![seq, format!("EV-{seq}"), session, kind, payload, ts],
        )
        .expect("插入事件");
    }

    #[test]
    fn report_maps_totals_and_turns() {
        let conn = migrated();
        insert_session(&conn, "S-1");
        insert_event(
            &conn,
            1,
            "S-1",
            "TurnStarted",
            r#"{"kind":"TurnStarted","turn_id":"T-1"}"#,
            1_000,
        );
        insert_event(
            &conn,
            2,
            "S-1",
            "RequestStarted",
            r#"{"kind":"RequestStarted","turn_id":"T-1","request_id":"R-1","iteration":1}"#,
            2_000,
        );
        insert_event(
            &conn,
            3,
            "S-1",
            "RequestCompleted",
            r#"{"kind":"RequestCompleted","turn_id":"T-1","request_id":"R-1","iteration":1,"usage":{"prompt_tokens":10,"completion_tokens":4,"cached_prompt_tokens":1,"latency_ms":5}}"#,
            3_000,
        );
        insert_event(
            &conn,
            4,
            "S-1",
            "TurnFinished",
            r#"{"kind":"TurnFinished","turn_id":"T-1","termination_reason":"model_finished","iterations":1}"#,
            4_000,
        );
        let policy = crate::DefaultPolicy;
        let actor = crate::actor_with_all_capabilities("usage-test");
        let report = usage_report(&conn, &policy, &actor, "S-1", 10).expect("报告");
        assert_eq!(report.session_id, "S-1");
        assert_eq!(report.totals.turns, 1);
        assert_eq!(report.totals.model_requests, 1);
        assert_eq!(report.totals.input_tokens, 10);
        assert_eq!(report.totals.output_tokens, 4);
        assert_eq!(report.turns.len(), 1);
        assert_eq!(report.turns[0].turn_id, "T-1");
        assert_eq!(report.turns[0].status, "completed");
        assert_eq!(report.turns[0].model_requests, 1);
    }

    #[test]
    fn unknown_session_is_empty_report_not_error() {
        let conn = migrated();
        let policy = crate::DefaultPolicy;
        let actor = crate::actor_with_all_capabilities("usage-test");
        let report = usage_report(&conn, &policy, &actor, "S-none", 10).expect("报告");
        assert_eq!(report.totals, UsageTotalsView::default());
        assert!(report.turns.is_empty());
        assert_eq!(
            totals(&conn, &policy, &actor, "S-none").expect("合计"),
            UsageTotalsView::default()
        );
    }

    #[test]
    fn usage_reads_require_session_read_capability() {
        let conn = migrated();
        let policy = crate::DefaultPolicy;
        let weak = crate::Actor::new("weak", []);
        assert!(
            totals(&conn, &policy, &weak, "S-1").is_err(),
            "只读用量也必须过 SessionRead 判定（不得因只是统计而旁路）"
        );
        assert!(usage_report(&conn, &policy, &weak, "S-1", 10).is_err());
    }
}
