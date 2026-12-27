//! # 上下文预算视图（T062、FR-108）
//!
//! 暴露预算视图：当前预算、装入来源、截断原因。本模块是 CUI 对应用服务的**展示
//! 包装**（前端禁止触库，ADR-003/005）；clap 命令树属 M5（T084），此处交付 JSON
//! 视图函数（`schema_version` 信封，T085 接线）。

use duckdb::Connection;
use serde_json::json;
use whcode_app::{Actor, Policy};
use whcode_domain::SCHEMA_VERSION;

/// 预算视图（FR-108：当前预算、装入来源、截断原因）。
///
/// # Errors
///
/// 权限拒绝或存储失败时返回 [`whcode_domain::WhError`]。
pub fn budget_view(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    budget_tokens: usize,
) -> Result<serde_json::Value, whcode_domain::WhError> {
    let window = whcode_app::load_context(conn, policy, actor, session_id, budget_tokens)?;
    // 缓存命中（z.E.023／FR-816）：最近一次成功请求的实测锚点（单行）。读取失败与“未报告”
    // 分开：cache_hit_error 显式给出，cache_hit 为 null 或字段为 null（缺省不伪造 0%）。
    let (cache_hit, cache_hit_error) = match whcode_app::panels::usage_anchor(conn) {
        Ok(view) => (
            view.map(|view| {
                json!({
                    "provider": view.provider,
                    "model": view.model,
                    "prompt_tokens": view.prompt_tokens,
                    "cached_prompt_tokens": view.cached_prompt_tokens,
                    "hit_rate": view.cache_hit_rate,
                })
            }),
            None,
        ),
        Err(error) => (None, Some(error.to_string())),
    };
    // 用量事实（REC-006／005）：会话级合计（只读投影，事实源 events）。读取失败与
    // “无用量”分开：usage_error 显式给出，usage 为零合计（不伪造、不报假错）。
    let (usage, usage_error) = match whcode_app::usage::totals(conn, policy, actor, session_id) {
        Ok(view) => (
            Some(json!({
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
    Ok(json!({
        "schema_version": SCHEMA_VERSION,
        "session_id": session_id,
        "budget_tokens": budget_tokens,
        "consumed_budget": window.consumed_budget,
        "items": window.items.len(),
        "sources": window.sources,
        "truncated_reason": window.truncated_reason,
        "cache_hit": cache_hit,
        "cache_hit_error": cache_hit_error,
        "usage": usage,
        "usage_error": usage_error,
        "next_cursor": window.next_cursor.as_ref().map(|cursor| {
            json!({ "ts_us": cursor.ts_us, "id": cursor.id })
        }),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_MIGRATIONS;
    use duckdb::{Connection, params};
    use whcode_app::{DefaultPolicy, actor_with_all_capabilities};

    #[test]
    fn budget_view_reports_budget_sources_and_truncation_reason() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(TEST_MIGRATIONS).expect("迁移");
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', '预算视图', current_timestamp, current_timestamp, 'active')",
            [],
        )
        .expect("创建");
        for index in 0..10 {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, ?, 'user', ?, 100, current_timestamp, NULL)",
                params![format!("M-{index}"), "S-1", format!("ref-{index}")],
            )
            .expect("插入消息");
        }
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");

        let view = budget_view(&conn, &policy, &actor, "S-1", 350).expect("预算视图");
        assert_eq!(view["schema_version"], SCHEMA_VERSION);
        assert_eq!(view["budget_tokens"], 350);
        assert_eq!(view["consumed_budget"], 300);
        assert_eq!(view["items"], 3);
        assert_eq!(view["sources"], serde_json::json!(["messages"]));
        assert_eq!(
            view["truncated_reason"], "budget_exhausted",
            "截断原因必须可查（FR-108）"
        );
        assert_eq!(view["next_cursor"]["id"], "M-2");
        // 缓存命中（z.E.023／FR-816）：无锚点显空（cache_hit 为 null，不伪造 0%）。
        assert!(
            view["cache_hit"].is_null(),
            "无锚点时 cache_hit 必须为 null"
        );
        assert!(view["cache_hit_error"].is_null(), "读取成功不应报错");
        // 用量合计（REC-006／005）：无事件时为零合计而非 null，读取失败才给 usage_error。
        assert_eq!(view["usage"]["turns"], 0, "无事件时用量合计为零");
        assert_eq!(view["usage"]["input_tokens"], 0);
        assert!(view["usage_error"].is_null(), "读取成功不应报错");

        // 有锚点时按实测值给出命中率（前端测试直接落表，不依赖 whcode-store 依赖）。
        conn.execute(
            "INSERT INTO usage_anchor
                 (scope, provider, model, prompt_tokens, completion_tokens, prompt_chars, ts,
                  cached_prompt_tokens)
             VALUES ('last', 'sensenova', 'sensenova-6.8-flash-lite', 200, 20, 800,
                     epoch_ms(1700000000000), 150)",
            [],
        )
        .expect("写入锚点");
        let view = budget_view(&conn, &policy, &actor, "S-1", 350).expect("预算视图");
        assert_eq!(view["cache_hit"]["cached_prompt_tokens"], 150);
        assert_eq!(view["cache_hit"]["hit_rate"], 0.75);
    }
}
