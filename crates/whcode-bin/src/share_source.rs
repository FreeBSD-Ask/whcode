//! GUI 会话分享来源（T474／FR-844）。
//!
//! 预检与确认导出都走 `whcode_app::share`；装配根只负责两件事：
//! 1. 把用户给出的**工作区相对路径**解析到工作区内（拒绝绝对路径、`..`、根／盘符前缀）；
//! 2. 在导出前创建父目录，且目标已存在由 app 层拒绝（不覆盖）。
//!
//! 连接与工作区根由装配根持有；GUI 只展示预检结果并回传确认令牌。

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use duckdb::Connection;
use whcode_app::share::{ShareExport, SharePlan, ShareRevoke, ShareRevokePlan};
use whcode_domain::WhError;
use whcode_gui::ShareSource;

/// 工作区内的分享来源。
pub(crate) struct WorkspaceShareSource {
    workspace: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl WorkspaceShareSource {
    /// 构造来源（同一工作区连接，不新开连接）。
    #[must_use]
    pub(crate) fn new(workspace: PathBuf, conn: Arc<Mutex<Connection>>) -> Self {
        Self { workspace, conn }
    }

    /// 相对路径 → 工作区内绝对路径；越界与绝对路径拒绝。
    fn resolve_out(&self, out: &str) -> Result<PathBuf, WhError> {
        let candidate = Path::new(out.trim());
        if candidate.as_os_str().is_empty() {
            return Err(WhError::invalid_state("分享导出路径不得为空"));
        }
        if candidate.is_absolute()
            || candidate.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(WhError::invalid_state(
                "分享导出路径必须是工作区相对路径（拒绝绝对路径与 ..）",
            ));
        }
        let root = std::fs::canonicalize(&self.workspace)
            .map_err(|err| WhError::invalid_state(format!("工作区根不可访问：{err}")))?;
        let resolved = root.join(candidate);
        if !resolved.starts_with(&root) {
            return Err(WhError::invalid_state("分享导出路径越出工作区根（拒绝）"));
        }
        Ok(resolved)
    }
}

impl ShareSource for WorkspaceShareSource {
    fn plan(&self, session_id: &str) -> Result<SharePlan, WhError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| WhError::invalid_state("store 连接锁中毒"))?;
        let actor = whcode_app::actor_with_all_capabilities("gui-local");
        whcode_app::share::plan_session(&conn, &whcode_app::DefaultPolicy, &actor, session_id)
    }

    fn export(
        &self,
        session_id: &str,
        out: &str,
        confirmation: &str,
    ) -> Result<ShareExport, WhError> {
        let path = self.resolve_out(out)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| WhError::invalid_state(format!("创建分享导出目录失败：{err}")))?;
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| WhError::invalid_state("store 连接锁中毒"))?;
        let actor = whcode_app::actor_with_all_capabilities("gui-local");
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        whcode_app::share::export_session_confirmed(
            &conn,
            &whcode_app::DefaultPolicy,
            &actor,
            session_id,
            &path,
            now_ms,
            confirmation,
        )
    }

    fn plan_revoke(&self, out: &str) -> Result<ShareRevokePlan, WhError> {
        let path = self.resolve_out(out)?;
        let actor = whcode_app::actor_with_all_capabilities("gui-local");
        whcode_app::share::plan_revoke(&whcode_app::DefaultPolicy, &actor, &path)
    }

    fn revoke(&self, out: &str, confirmation: &str) -> Result<ShareRevoke, WhError> {
        let path = self.resolve_out(out)?;
        let actor = whcode_app::actor_with_all_capabilities("gui-local");
        whcode_app::share::revoke_export_confirmed(
            &whcode_app::DefaultPolicy,
            &actor,
            &path,
            confirmation,
        )
    }
}
