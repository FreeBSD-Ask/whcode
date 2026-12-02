//! # 工作区摘要（T442／G2-03）
//!
//! 文件变更摘要的来源是**前像表**（`file_preimages`）：每次成功写调用在登记前像时
//! 留下改前内容或跳过原因，天然记录“哪些文件被改过”。摘要只取路径与次数，
//! 不含正文——正文仍走前像列表的授权与截断规则。所有读取都按 `SessionRead` 授权。

use duckdb::Connection;
use serde::Serialize;
use whcode_domain::WhError;

use crate::authz::{Actor, Capability, Policy, require};

/// 文件变更摘要（只读视图）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChangeSummary {
    /// 变更文件（相对路径），按最近写入优先，最多 `limit` 条。
    pub files: Vec<String>,
    /// 每条的写入次数，与 `files` 同序。
    pub counts: Vec<i64>,
}

/// 读取会话文件变更摘要（T442／G2-03）；上限固定为 [`whcode_store::MAX_FILE_CHANGE_PATHS`]。
///
/// # Errors
///
/// 权限拒绝、会话不存在或数据库读取失败时返回 [`WhError`]。
pub fn file_change_summary(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    limit: usize,
) -> Result<FileChangeSummary, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let cap = whcode_store::MAX_FILE_CHANGE_PATHS;
    let limit = limit.clamp(1, cap);
    let rows = whcode_store::preimage::file_changes(conn, session_id, limit)?;
    Ok(FileChangeSummary {
        files: rows.iter().map(|row| row.path.clone()).collect(),
        counts: rows.iter().map(|row| row.changes).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewSession;
    use crate::actor_with_all_capabilities;
    use crate::authz::DefaultPolicy;

    /// T442／G2-03：摘要按最近写入优先、只含路径与次数、不含正文。
    #[test]
    fn summary_paths_and_counts_without_content() {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let session = crate::new_session(
            &conn,
            &policy,
            &actor,
            NewSession {
                title: "摘要".to_string(),
                model: None,
            },
            1_000,
        )
        .expect("会话");
        for (path, exec) in [("src/a.rs", "TX-1"), ("src/b.rs", "TX-2")] {
            whcode_store::preimage::record(&conn, &session.id, exec, path, 3, Some("old"), None)
                .expect("前像");
        }
        let summary = file_change_summary(&conn, &policy, &actor, &session.id, 8).expect("摘要");
        assert_eq!(summary.files, vec!["src/b.rs", "src/a.rs"]);
        assert_eq!(summary.counts, vec![1, 1]);
        let clamped = file_change_summary(&conn, &policy, &actor, &session.id, 1).expect("上限");
        assert_eq!(clamped.files, vec!["src/b.rs"]);
        assert!(file_change_summary(&conn, &policy, &actor, "S-missing", 8).is_err());
    }
}
