//! # 工作区库内旧授权数据的识别（ADR-135）
//!
//! `hook_trust`、`approval_rules` 与 `PermissionModeChanged` 事件在 ADR-135 之后
//! **只作审计／导出数据**，不再参与授权判定（授权在用户配置目录的清单里）。
//! 本模块只统计这些旧数据是否存在，供启动时打印一次性迁移提示；不做任何写入。
//!
//! 边界：只读查询（ADR-018：SQL 只在本 crate）。

use duckdb::Connection;

use whcode_domain::{ErrorCode, WhError};

/// 旧授权数据的行数合计（Hook 信任＋审批规则＋权限模式事件）。
///
/// # Errors
///
/// 查询失败返回 `io_error`。
pub fn legacy_authorization_rows(conn: &Connection) -> Result<i64, WhError> {
    conn.query_row(
        "SELECT (SELECT count(*) FROM hook_trust)
              + (SELECT count(*) FROM approval_rules)
              + (SELECT count(*) FROM events WHERE kind = 'PermissionModeChanged')",
        [],
        |row| row.get(0),
    )
    .map_err(|err| WhError::new(ErrorCode::IoError, format!("统计旧授权数据失败：{err}")))
}
