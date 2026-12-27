//! # 会话级 Prompt Snapshot（z.A.005／FR-810）
//!
//! 存储原语在 [`whcode_store::prompt_snapshot`]；本模块负责与 LLM 消息的转换、
//! 适用性判定与读取失败的安全降级（读取失败按“无快照”处理，不阻断会话恢复）。
//!
//! ## 冻结什么、不冻结什么
//!
//! 4.2.0 基线 z.A.005 的设计口径
//! 只冻结**静态** system 段，理由是供应商提示缓存按请求前缀逐字节匹配：静态段在版本
//! 升级后变化会让老会话的缓存整体失效，因此必须记住发出去的字节。
//!
//! 与之相对，以下内容**每轮都可能不同**，冻结它们等于把过期状态永久写进模型上下文：
//!
//! - MCP 服务器连接失败公告（含服务器名与错误文本，且连接结果每轮不同）；
//! - MCP 服务器 instructions（外部内容，随服务器变化）；
//! - 计划模式引导（会话状态可变）；
//! - 计划模式状态读取失败的告示（错误文本含内部细节）。
//!
//! 因此调用方必须把“静态前缀”与“动态公告”分开传入：快照只存静态前缀，
//! 动态公告每轮重新构建并追加在快照之后（4.2.0 基线 z.A.005 的
//! “announcements still use the fresh build result”）。

use whcode_llm::provider::{LlmMessage, Role};
use whcode_store::prompt_snapshot as store;

/// 快照正文的字节上限（与存储层同口径；见 `whcode_store::prompt_snapshot`）。
pub use whcode_store::prompt_snapshot::MAX_SNAPSHOT_BYTES;

/// 序列化用的块形状（只含 role 与正文；工具调用与图片不属 system 前缀）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct PromptSnapshotBlock {
    role: String,
    content: String,
}

/// 已加载的 Prompt Snapshot。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSnapshot {
    /// 记录快照时的剖面名（对应上游的 `providerId`）。
    pub provider: String,
    /// 记录快照时的模型 ID（对应上游的 `modelId`）。
    pub model: String,
    /// 冻结的静态 system 段。
    pub system: Vec<LlmMessage>,
}

fn system_message(content: String) -> LlmMessage {
    LlmMessage {
        role: Role::System,
        content,
        images: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

/// 读取会话的 Prompt Snapshot。
///
/// 读取失败与内容不可解析都返回 `Ok(None)`：按上游口径，**快照是缓存提示，
/// 不是数据事实**，读不到就当作没有，绝不能阻断会话恢复。但两种情况必须区分
/// 于诊断输出（见 `describe_load_failure`），否则“正确的无快照”与
/// “读取失败的假无快照”会混为一谈。
pub fn load_prompt_snapshot(
    conn: &duckdb::Connection,
    session_id: &str,
) -> Result<Option<PromptSnapshot>, whcode_domain::WhError> {
    let row = match store::load_prompt_snapshot(conn, session_id) {
        Ok(Some(row)) => row,
        Ok(None) => return Ok(None),
        Err(err) => {
            // 不阻断 turn，但要留下可诊断的痕迹：静默吞错会让“快照从未生效”
            // 永远无法从日志里发现。
            whcode_domain::diagnostics::emit(
                "app",
                &format!("Prompt Snapshot 读取失败（本轮按无快照处理）：{err}"),
            );
            return Ok(None);
        }
    };
    let blocks: Vec<PromptSnapshotBlock> = match serde_json::from_str(&row.system_json) {
        Ok(blocks) => blocks,
        Err(err) => {
            whcode_domain::diagnostics::emit(
                "app",
                &format!("Prompt Snapshot 内容不可解析（本轮按无快照处理）：{err}"),
            );
            return Ok(None);
        }
    };
    let system = blocks
        .into_iter()
        .map(|block| system_message(block.content))
        .collect();
    Ok(Some(PromptSnapshot {
        provider: row.provider,
        model: row.model,
        system,
    }))
}

/// 适用性：剖面名与模型 ID 均匹配（对应上游“只比 providerId 与 modelId”）。
///
/// 思考档位不参与比较（上游明确排除）；模型覆盖（临时模型）天然不匹配。
#[must_use]
pub fn applies(snapshot: &PromptSnapshot, provider: &str, model: &str) -> bool {
    snapshot.provider == provider && snapshot.model == model
}

/// 覆写会话的 Prompt Snapshot。只接受静态 system 段。
///
/// # Errors
///
/// 序列化失败、正文超上限或存储失败时返回错误；调用方按“写失败不影响本轮请求”
/// 处理（上游口径：写失败记告警，请求继续）。
pub fn save_prompt_snapshot(
    conn: &mut duckdb::Connection,
    session_id: &str,
    provider: &str,
    model: &str,
    system: &[LlmMessage],
) -> Result<(), whcode_domain::WhError> {
    let blocks: Vec<PromptSnapshotBlock> = system
        .iter()
        .filter(|message| message.role == Role::System)
        .map(|message| PromptSnapshotBlock {
            role: "system".to_string(),
            content: message.content.clone(),
        })
        .collect();
    let json = serde_json::to_string(&blocks).map_err(|err| {
        whcode_domain::WhError::new(
            whcode_domain::ErrorCode::Internal,
            format!("Prompt Snapshot 序列化失败：{err}"),
        )
    })?;
    store::save_prompt_snapshot(conn, session_id, provider, model, &json)
}

/// 清除会话的 Prompt Snapshot（compaction 成功后调用）。
///
/// 清除失败不向上传播：compaction 已成功落库，快照清理是次要动作（上游口径：
/// 两次写入之间崩溃只留下旧快照，下次 compaction 再清）。但必须留诊断。
pub fn clear_prompt_snapshot(conn: &mut duckdb::Connection, session_id: &str) {
    match store::clear_prompt_snapshot(conn, session_id) {
        Ok(true) => {}
        Ok(false) => {}
        Err(err) => {
            whcode_domain::diagnostics::emit(
                "app",
                &format!("Prompt Snapshot 清除失败（下次 compaction 会重试）：{err}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: Role, content: &str) -> LlmMessage {
        LlmMessage {
            role,
            content: content.to_string(),
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    #[test]
    fn applies_requires_both_provider_and_model() {
        let snapshot = PromptSnapshot {
            provider: "p".to_string(),
            model: "m".to_string(),
            system: vec![message(Role::System, "s")],
        };
        assert!(applies(&snapshot, "p", "m"), "同名同模型必须适用");
        assert!(!applies(&snapshot, "p2", "m"), "换剖面即不适用");
        assert!(!applies(&snapshot, "p", "m2"), "换模型即不适用");
    }

    #[test]
    fn save_keeps_only_system_roles() {
        let mut conn = duckdb::Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let session =
            whcode_store::create_session(&conn, "ps-app", None, "active", 1_000).expect("创建");

        let system = vec![
            message(Role::System, "static-a"),
            message(Role::User, "should-be-dropped"),
            message(Role::System, "static-b"),
        ];
        save_prompt_snapshot(&mut conn, &session.id, "p", "m", &system).expect("保存");

        let loaded = load_prompt_snapshot(&conn, &session.id)
            .expect("读取")
            .expect("存在");
        assert_eq!(loaded.provider, "p");
        assert_eq!(loaded.model, "m");
        assert_eq!(loaded.system.len(), 2, "非 system 消息不得进入快照");
        assert_eq!(loaded.system[0].content, "static-a");
        assert_eq!(loaded.system[1].content, "static-b");
        assert!(
            loaded
                .system
                .iter()
                .all(|message| message.role == Role::System)
        );

        clear_prompt_snapshot(&mut conn, &session.id);
        assert!(
            load_prompt_snapshot(&conn, &session.id)
                .expect("读取")
                .is_none(),
            "清除后必须回到无快照"
        );
    }

    #[test]
    fn missing_session_reports_none_without_blocking() {
        let conn = duckdb::Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        // 会话不存在：读取返回 Ok(None)（不阻断），而不是错误。
        assert!(
            load_prompt_snapshot(&conn, "S-nope")
                .expect("读取")
                .is_none(),
            "缺失会话按无快照处理"
        );
    }
}
