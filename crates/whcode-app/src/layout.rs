//! # GUI 分屏布局门面（T443／FR-814）
//!
//! 布局是本地界面偏好：保存与读取都走应用门面，存储原语在 `whcode-store::layout`。
//! 权限沿用 `SessionRead`（读自己的界面状态，不改变会话内容）；写入不审计（见存储层
//! 模块说明）。

use duckdb::Connection;
use serde::{Deserialize, Serialize};
use whcode_domain::{ErrorCode, WhError};

use crate::authz::{Actor, Capability, Policy, require};

/// 分屏布局视图（前端形状）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuiLayout {
    /// 窗格数（1—4）。
    pub pane_count: u8,
    /// 焦点窗格（0 起）。
    pub focus: u8,
    /// 各窗格会话（长度等于 `pane_count`）。
    pub sessions: Vec<Option<String>>,
    /// 各窗格宽度比例（长度等于 `pane_count`）。
    pub widths: Vec<f32>,
}

impl From<whcode_store::LayoutRow> for GuiLayout {
    fn from(row: whcode_store::LayoutRow) -> Self {
        Self {
            pane_count: row.pane_count,
            focus: row.focus,
            sessions: row.sessions,
            widths: row.widths,
        }
    }
}

impl From<&GuiLayout> for whcode_store::LayoutRow {
    fn from(view: &GuiLayout) -> Self {
        Self {
            pane_count: view.pane_count,
            focus: view.focus,
            sessions: view.sessions.clone(),
            widths: view.widths.clone(),
        }
    }
}

fn invalid(msg: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, msg)
}

/// 保存布局。
///
/// # Errors
///
/// 权限拒绝、布局不合法或存储失败时返回 [`WhError`]。
pub fn save_gui_layout(
    conn: &mut Connection,
    policy: &dyn Policy,
    actor: &Actor,
    layout: &GuiLayout,
) -> Result<(), WhError> {
    require(policy, actor, Capability::SessionRead)?;
    whcode_store::save_layout(conn, &whcode_store::LayoutRow::from(layout))
}

/// 读取布局；未保存返回 `None`。
///
/// # Errors
///
/// 权限拒绝、持久化值损坏或存储读取失败时返回 [`WhError`]。
pub fn load_gui_layout(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
) -> Result<Option<GuiLayout>, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    whcode_store::load_layout(conn).map(|row| row.map(GuiLayout::from))
}

/// 归一化窗格宽度：拒绝非正数，按总和缩放到 1（布局保存前的唯一修正点）。
///
/// # Errors
///
/// 宽度数量与窗格数不一致、含非有限或非正值时返回 [`WhError`]。
pub fn normalize_widths(widths: &[f32], pane_count: u8) -> Result<Vec<f32>, WhError> {
    if widths.len() != usize::from(pane_count) {
        return Err(invalid("宽度数量必须等于窗格数"));
    }
    let mut clean = Vec::with_capacity(widths.len());
    for width in widths {
        if !width.is_finite() || *width <= 0.0 {
            return Err(invalid("窗格宽度必须是正有限数"));
        }
        clean.push(*width);
    }
    let total: f32 = clean.iter().sum();
    if total <= 0.0 {
        return Err(invalid("窗格宽度总和必须为正"));
    }
    Ok(clean.into_iter().map(|width| width / total).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor_with_all_capabilities;
    use crate::authz::DefaultPolicy;

    /// T443／FR-814：布局经门面保存与读取；宽度归一化有界且失败显式。
    #[test]
    fn layout_facade_roundtrip() {
        let mut conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        assert!(
            load_gui_layout(&conn, &policy, &actor)
                .expect("读取")
                .is_none()
        );
        let layout = GuiLayout {
            pane_count: 2,
            focus: 1,
            sessions: vec![Some("S-1".into()), None],
            widths: vec![0.5, 0.5],
        };
        save_gui_layout(&mut conn, &policy, &actor, &layout).expect("保存");
        assert_eq!(
            load_gui_layout(&conn, &policy, &actor)
                .expect("读取")
                .expect("存在"),
            layout
        );
        assert_eq!(
            normalize_widths(&[2.0, 2.0], 2).expect("归一化"),
            vec![0.5, 0.5]
        );
        assert!(normalize_widths(&[0.0, 1.0], 2).is_err(), "零宽度必须拒绝");
        assert!(normalize_widths(&[1.0], 2).is_err(), "数量不符必须拒绝");
        let weak = Actor::default();
        assert!(
            load_gui_layout(&conn, &policy, &weak).is_err(),
            "缺能力必须拒绝"
        );
    }
}
