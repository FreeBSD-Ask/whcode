//! GUI 设置面板 Hook 只读状态来源（T445／FR-816）。
//!
//! 装配根职责：读取工作区 `.whcode/hooks.json`（缺失＝无 Hook；超限或非法整体拒绝），
//! 恢复数据库中的持久信任（能力 `hook.trust.read`），再经
//! [`whcode_gui::hook_status_rows`] 生成只读展示行。本模块**只读**：不执行 Hook、
//! 不写库、不把命令正文注入界面。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use duckdb::Connection;
use whcode_app::authz::{Actor, Capability, DefaultPolicy};
use whcode_domain::WhError;
use whcode_gui::{HookStatusRow, HooksSource};

/// 工作区 Hook 只读状态来源（与视图数据源、写执行器共用同一条工作区连接）。
pub(crate) struct WorkspaceHooksSource {
    /// 工作区根（`.whcode/hooks.json` 相对其定位）。
    workspace: PathBuf,
    /// 工作区数据库连接（经互斥锁串行化；装配根唯一连接纪律不变）。
    connection: Arc<Mutex<Connection>>,
    /// 只读调用者：仅授予 `hook.trust.read`，`hooks()` 不做任何写操作。
    actor: Actor,
}

impl WorkspaceHooksSource {
    /// 以工作区路径与共享连接构造。
    pub(crate) fn new(workspace: PathBuf, connection: Arc<Mutex<Connection>>) -> Self {
        Self {
            workspace,
            connection,
            actor: Actor::new("gui-hooks", [Capability::HookTrustRead]),
        }
    }
}

impl HooksSource for WorkspaceHooksSource {
    fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError> {
        // 配置加载：缺失＝正确的空；超过 64 KiB、非法 JSON 或未知事件整体拒绝。
        let mut registry = whcode_app::hooks::load_workspace_hooks(&self.workspace)?;
        // 持久信任恢复：读失败必须显式报错，不得当作“无信任”而静默继续。
        let connection = self.connection.lock().map_err(|_| {
            WhError::invalid_state(
                "工作区数据库连接锁不可用（持有线程已中断），无法读取 Hook 信任清单",
            )
        })?;
        whcode_app::hooks::apply_persisted_trust(
            &connection,
            &DefaultPolicy,
            &self.actor,
            &mut registry,
        )?;
        // 展示行由 GUI 既有函数生成（信任态经 `ready` 判定，不含命令正文）。
        Ok(whcode_gui::hook_status_rows(&registry))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    /// 临时工作区（Drop 清理；不写入仓库）。
    struct TempWorkspace {
        path: PathBuf,
    }

    impl TempWorkspace {
        fn new(tag: &str) -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "whcode-hooks-source-{}-{tag}-{stamp}",
                std::process::id()
            ));
            // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
            let path_checked = path.display().to_string();
            assert!(!path_checked.contains(".."), "临时目录路径不得包含 ..");
            let path = PathBuf::from(path_checked);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("创建测试工作区");
            Self { path }
        }

        fn write_hooks(&self, content: &str) {
            std::fs::create_dir_all(self.path.join(".whcode")).expect("建 .whcode 目录");
            std::fs::write(self.path.join(".whcode").join("hooks.json"), content).expect("写配置");
        }
    }

    impl Drop for TempWorkspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// 已迁移的内存库（信任清单表存在但为空）。
    fn migrated_connection() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn make_source(workspace: &Path, connection: &Arc<Mutex<Connection>>) -> WorkspaceHooksSource {
        WorkspaceHooksSource::new(workspace.to_path_buf(), Arc::clone(connection))
    }

    /// 合法配置显示为待审批；持久信任指纹匹配后显示已信任；空工作区为空；坏 JSON 报错。
    #[test]
    fn hooks_source_reads_config_and_restores_persisted_trust() {
        let workspace = TempWorkspace::new("configured");
        workspace.write_hooks(
            r#"{"hooks":[
                {"id":"fmt","event":"pre_tool","matcher":"write_file","command":"cargo fmt --check"}
            ]}"#,
        );
        let connection = Arc::new(Mutex::new(migrated_connection()));
        let source = make_source(&workspace.path, &connection);

        // 未持久信任：一行、字段正确、待审批（配置本身不构成授权）。
        let rows = source.hooks().expect("读取 Hook 状态");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "fmt");
        assert_eq!(rows[0].event, "pre_tool");
        assert!(!rows[0].trusted, "未持久信任的 Hook 必须显示待审批");

        // 写入与定义指纹匹配的持久信任后：同一来源显示已信任（恢复路径接通）。
        let registry = whcode_app::hooks::load_workspace_hooks(&workspace.path).expect("加载配置");
        let fingerprint = registry.hooks()[0].fingerprint();
        let row = whcode_store::hook_trust::HookTrustRow {
            hook_id: "fmt".to_string(),
            fingerprint,
        };
        {
            let mut guard = connection.lock().expect("连接锁");
            whcode_store::hook_trust::upsert(&mut guard, &row).expect("写信任");
        }
        let rows = source.hooks().expect("读取 Hook 状态");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].trusted, "持久信任必须恢复为已信任");

        // 空工作区（无 hooks.json）：空列表是正确结果，不是缺数据。
        let empty = TempWorkspace::new("empty");
        let empty_connection = Arc::new(Mutex::new(migrated_connection()));
        let empty_source = make_source(&empty.path, &empty_connection);
        assert!(
            empty_source.hooks().expect("读取空工作区").is_empty(),
            "无配置应为空列表"
        );

        // 坏 JSON：整体拒绝并返回可读错误，不伪造空列表。
        let broken = TempWorkspace::new("broken");
        broken.write_hooks("not json");
        let broken_connection = Arc::new(Mutex::new(migrated_connection()));
        let broken_source = make_source(&broken.path, &broken_connection);
        let err = broken_source.hooks().expect_err("坏 JSON 必须显式报错");
        assert!(err.message.contains("解析失败"), "错误须说明配置解析失败");
    }
}
