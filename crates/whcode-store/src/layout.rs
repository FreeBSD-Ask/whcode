//! # GUI 分屏布局持久化（T443／FR-814）
//!
//! 单行 `ui_layout`：窗格数 1—4、焦点索引、各窗格会话与宽度比例。布局是**界面偏好**，
//! 不进入事件与消息事实源；会话标识只是引用，读取时不校验存在性（会话删除后由前端
//! 过滤并回到空窗格），避免布局读取依赖会话表。
//!
//! 写入不做审计：窗格切换是高频、低风险的组织动作，审计噪声大于价值；读游标与草稿
//! 这类有内容语义的状态另有审计（见 [`crate::purge::set_session_read`] 与
//! [`crate::draft`]）。

use duckdb::{Connection, OptionalExt, params};
use serde::{Deserialize, Serialize};
use whcode_domain::{ErrorCode, WhError};

/// 窗格数上限（1—4，与 whcode 分屏一致）。
pub const MAX_PANES: u8 = 4;
/// 会话标识上限（字符；超出显式拒绝）。
pub const MAX_LAYOUT_SESSION_CHARS: usize = 128;

/// 一次布局快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutRow {
    /// 窗格数（1—4）。
    pub pane_count: u8,
    /// 焦点窗格（0 起，必须小于 `pane_count`）。
    pub focus: u8,
    /// 各窗格会话（长度等于 `pane_count`；`None` 为空窗格）。
    pub sessions: Vec<Option<String>>,
    /// 各窗格宽度比例（长度等于 `pane_count`，正值）。
    pub widths: Vec<f32>,
}

fn db_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::Internal, format!("{context}：{err}"))
}

fn invalid(msg: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, msg)
}

/// 校验布局；不合法显式拒绝（不做静默修正）。
fn validate(layout: &LayoutRow) -> Result<(), WhError> {
    if !(1..=MAX_PANES).contains(&layout.pane_count) {
        return Err(invalid(format!("窗格数必须在 1—{MAX_PANES} 之间")));
    }
    let count = usize::from(layout.pane_count);
    if usize::from(layout.focus) >= count {
        return Err(invalid("焦点索引必须小于窗格数"));
    }
    if layout.sessions.len() != count {
        return Err(invalid("会话清单长度必须等于窗格数"));
    }
    if layout.widths.len() != count {
        return Err(invalid("宽度清单长度必须等于窗格数"));
    }
    for session in layout.sessions.iter().flatten() {
        if session.trim().is_empty() {
            return Err(invalid("窗格会话标识不能为空串"));
        }
        if session.chars().count() > MAX_LAYOUT_SESSION_CHARS {
            return Err(invalid(format!(
                "窗格会话标识超过 {MAX_LAYOUT_SESSION_CHARS} 字符"
            )));
        }
    }
    for width in &layout.widths {
        if !width.is_finite() || *width <= 0.0 {
            return Err(invalid("窗格宽度必须是正有限数"));
        }
    }
    Ok(())
}

/// 保存布局（覆写单行）；调用方负责保证 `layout` 已归一化。
///
/// # Errors
///
/// 布局不合法或数据库写入失败时返回 [`WhError`]。
pub fn save_layout(conn: &mut Connection, layout: &LayoutRow) -> Result<(), WhError> {
    validate(layout)?;
    let sessions = serde_json::to_string(&layout.sessions)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("序列化会话清单：{err}")))?;
    let widths = serde_json::to_string(&layout.widths)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("序列化宽度：{err}")))?;
    let tx = conn
        .transaction()
        .map_err(|err| db_err("开始布局事务", err))?;
    tx.execute("DELETE FROM ui_layout WHERE scope = 'gui'", [])
        .map_err(|err| db_err("覆写布局", err))?;
    tx.execute(
        "INSERT INTO ui_layout (scope, pane_count, focus_index, sessions_json, widths_json)
         VALUES ('gui', ?, ?, CAST(? AS JSON)::VARIANT, CAST(? AS JSON)::VARIANT)",
        params![
            i64::from(layout.pane_count),
            i64::from(layout.focus),
            sessions,
            widths,
        ],
    )
    .map_err(|err| db_err("写入布局", err))?;
    tx.commit().map_err(|err| db_err("提交布局事务", err))?;
    Ok(())
}

/// 读取布局；未保存返回 `None`（首次启动即默认单窗格）。
///
/// # Errors
///
/// 数据库读取、JSON 解析或取值越界时返回 [`WhError`]（不静默回退到默认布局）。
pub fn load_layout(conn: &Connection) -> Result<Option<LayoutRow>, WhError> {
    let raw: Option<(i64, i64, String, String)> = conn
        .query_row(
            "SELECT pane_count, focus_index,
                    CAST(CAST(sessions_json AS JSON) AS VARCHAR),
                    CAST(CAST(widths_json AS JSON) AS VARCHAR)
             FROM ui_layout WHERE scope = 'gui'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|err| db_err("读取布局", err))?;
    let Some((pane_count, focus, sessions, widths)) = raw else {
        return Ok(None);
    };
    let pane_count = u8::try_from(pane_count).map_err(|_| invalid("窗格数越界（持久化值损坏）"))?;
    let focus = u8::try_from(focus).map_err(|_| invalid("焦点索引越界（持久化值损坏）"))?;
    let sessions: Vec<Option<String>> =
        serde_json::from_str(&sessions).map_err(|err| invalid(format!("会话清单损坏：{err}")))?;
    let widths: Vec<f32> =
        serde_json::from_str(&widths).map_err(|err| invalid(format!("宽度清单损坏：{err}")))?;
    let layout = LayoutRow {
        pane_count,
        focus,
        sessions,
        widths,
    };
    validate(&layout)?;
    Ok(Some(layout))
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

    /// T443／FR-814：布局持久、覆写与边界校验；不合法值显式拒绝。
    #[test]
    fn layout_roundtrip_and_bounds() {
        let mut conn = migrated();
        assert!(load_layout(&conn).expect("读取").is_none(), "首次无布局");

        let layout = LayoutRow {
            pane_count: 3,
            focus: 1,
            sessions: vec![Some("S-a".to_string()), None, Some("S-b".to_string())],
            widths: vec![0.4, 0.3, 0.3],
        };
        save_layout(&mut conn, &layout).expect("保存");
        let loaded = load_layout(&conn).expect("读取").expect("存在");
        assert_eq!(loaded, layout);

        let replaced = LayoutRow {
            pane_count: 1,
            focus: 0,
            sessions: vec![None],
            widths: vec![1.0],
        };
        save_layout(&mut conn, &replaced).expect("覆写");
        assert_eq!(
            load_layout(&conn).expect("读取").expect("存在"),
            replaced,
            "单行覆写：旧布局不累积"
        );

        let mut bad = replaced.clone();
        bad.focus = 1;
        assert_eq!(
            validate(&bad).expect_err("焦点越界").code,
            ErrorCode::InvalidState
        );

        let reject = |layout: &LayoutRow, label: &str| {
            let err = validate(layout).expect_err(label);
            assert_eq!(err.code, ErrorCode::InvalidState, "{label}：{err}");
        };
        let mut bad = replaced.clone();
        bad.pane_count = 5;
        reject(&bad, "窗格数超限必须拒绝");
        let mut bad = replaced.clone();
        bad.sessions = vec![Some("S-a".into()), Some("S-b".into())];
        reject(&bad, "清单长度不一致必须拒绝");
        let mut bad = replaced.clone();
        bad.widths = vec![0.0];
        reject(&bad, "非正宽度必须拒绝");
        let mut bad = replaced.clone();
        bad.sessions = vec![Some("  ".into())];
        reject(&bad, "空会话标识必须拒绝");
        let mut bad = replaced;
        bad.sessions = vec![Some("x".repeat(MAX_LAYOUT_SESSION_CHARS + 1))];
        reject(&bad, "超长会话标识必须拒绝");
    }
}
