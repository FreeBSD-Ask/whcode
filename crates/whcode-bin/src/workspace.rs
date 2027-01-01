//! 工作区装配（装配根共用）：数据库打开/初始化、临时目录与 `--workspace` 解析。
//!
//! `serve --web` 与交互式 TUI 共用同一工作区约定（ADR-001）：
//! - 数据库：`<workspace>/whcode.duckdb`（单文件 DuckDB）；
//! - 临时目录：`<workspace>/tmp`（`whcode-platform::paths` 约定），并设为 DuckDB
//!   `temp_directory`；
//! - 迁移：`whcode_store::apply_migrations`（幂等）。
//!
//! **已知限制（诚实标注）**：本机同一工作区同一时刻只允许**一个进程**打开数据库
//! （DuckDB 跨进程写锁；单写者服务属 `crates/whcode-store/src/service.rs`，尚未作为
//! 唯一所有权进程接入）。因此 TUI 与 `serve --web` 不应同时对同一工作区运行；
//! 打开失败时调用方须显式回退（TUI 用空数据源）或报错（serve 退出）。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use duckdb::Connection;
use whcode_domain::{ErrorCode, WhError};

use crate::config::Config;

/// 工作区数据库文件名。
pub(crate) const WORKSPACE_DB_FILE: &str = "whcode.duckdb";

/// 解析有效工作区：`--workspace DIR` 优先，否则配置工作区（`--config` 或 cwd）。
///
/// # Errors
///
/// `--workspace` 缺值返回 `parse_error`。
pub(crate) fn resolve_workspace(args: &[String], config: &Config) -> Result<PathBuf, WhError> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--workspace" {
            let value = iter
                .next()
                .ok_or_else(|| WhError::parse_error("--workspace 缺少目录参数"))?;
            return Ok(PathBuf::from(value));
        }
    }
    Ok(config.workspace_path.clone())
}

/// 工作区数据库路径（`<workspace>/whcode.duckdb`）。
#[must_use]
pub(crate) fn workspace_db_path(workspace: &Path) -> PathBuf {
    workspace.join(WORKSPACE_DB_FILE)
}

/// 打开并初始化工作区数据库（幂等迁移；库参数取自配置；临时目录属工作区）。
///
/// # Errors
///
/// 目录创建、打开（含跨进程锁冲突）或迁移失败时返回 [`WhError`]。
pub(crate) fn open_workspace_db(workspace: &Path, config: &Config) -> Result<Connection, WhError> {
    let db_path = workspace_db_path(workspace);
    let temp_directory = whcode_platform::paths::workspace_temp_dir(workspace);
    fs::create_dir_all(&temp_directory)
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("创建工作区目录失败：{err}")))?;
    // 迁移前备份（P3.4／FR-767／ADR-063）：库文件已存在且版本落后时先复制到
    // `<workspace>/backups/` 并核对 SHA-256；备份失败即返回错误，**不继续迁移**
    // （data-model §5、NFR-103：不得出现“无备份却已升版”的状态）。
    // 必须在主连接之前执行：Windows 上 DuckDB 独占持有库文件，连接期间无法做文件级复制。
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        });
    if let Some(record) =
        whcode_store::pre_migration_backup(&db_path, whcode_store::STORE_SCHEMA_VERSION, now_ms)?
    {
        eprintln!("{}", record.notice());
    }
    let conn = Connection::open(&db_path).map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("打开数据库失败（{}）：{err}", db_path.display()),
        )
    })?;
    // 数据库含全部会话与事件正文：Unix 收紧到 0600（Windows 继承工作区 ACL，
    // ADR-040 同一信任边界）。失败即拒绝启动，不带着过宽权限继续。
    whcode_platform::restrict_private_file(&db_path)?;
    // DuckDB 接受正斜杠路径；单引号按 SQL 字面量规则转义（路径含 `'` 的极端情形）。
    let temp_literal = temp_directory
        .display()
        .to_string()
        .replace('\\', "/")
        .replace('\'', "''");
    // async_threads 默认 64（DuckDB 2.x），是空闲线程膨胀主因（ADR-042）；与 threads 同预算收敛。
    conn.execute_batch(&format!(
        "SET memory_limit = '{}MB'; SET threads = {}; SET async_threads = {}; SET temp_directory = '{}'; \
         SET autoinstall_known_extensions = false; SET autoload_known_extensions = false; \
         SET allow_community_extensions = false; SET allow_extension_repositories = 'forbidden';",
        config.db.memory_limit_mb, config.db.threads, config.db.threads, temp_literal
    ))
    .map_err(|err| {
        WhError::new(
            ErrorCode::InvalidState,
            format!("配置数据库参数失败：{err}"),
        )
    })?;
    whcode_store::apply_migrations(&conn)?;
    // ADR-135：工作区库内的旧授权行不再生效；有旧数据而用户清单为空时提示一次。
    // 提示失败不影响启动（授权判定本身仍 fail closed）。
    if let Ok(rows) = whcode_store::legacy_auth::legacy_authorization_rows(&conn)
        && rows > 0
        && let Ok(store) = whcode_app::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
        && !store.has_any_grant()
    {
        eprintln!(
            "提示：工作区库内有 {rows} 条旧授权记录（Hook 信任／审批规则／权限模式），\
             自 ADR-135 起不再生效。如确属本人设置，请在确认后重新授权\
             （whcode hook trust、设置页审批规则、session permission-mode）。",
        );
    }
    // 恢复协议（FR-410、V-105/V-307）：上次进程可能在“意图—执行—登记”之间中断。
    // 只把不确定记录标为 unknown 并报告，不重放任何副作用（处置由使用者决定）。
    let mut conn = conn;
    let recovery = whcode_store::recover_uncertain(&mut conn)?;
    if !recovery.is_empty() {
        let ids: Vec<&str> = recovery
            .recovered
            .iter()
            .take(5)
            .map(|item| item.id.as_str())
            .collect();
        eprintln!(
            "警告：{} 个工具执行在上次中断时无法判定副作用是否已发生，已标记 unknown（{}）。{}",
            recovery.len(),
            ids.join(", "),
            recovery.next_action
        );
        if recovery.truncated {
            eprintln!("（本次扫描有界，剩余记录将在下次启动继续处理）");
        }
    }
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_resolution_prefers_flag() {
        let config = Config::for_workspace("D:/cfg-ws");
        let args: Vec<String> = ["--workspace", "D:/flag-ws"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            resolve_workspace(&args, &config).expect("解析"),
            PathBuf::from("D:/flag-ws")
        );
        assert_eq!(
            resolve_workspace(&[], &config).expect("缺省"),
            PathBuf::from("D:/cfg-ws")
        );
        let missing: Vec<String> = vec!["--workspace".to_string()];
        assert!(
            resolve_workspace(&missing, &config).is_err(),
            "缺值必须报错"
        );
    }

    #[test]
    fn db_path_uses_workspace_convention() {
        assert_eq!(
            workspace_db_path(Path::new("D:/ws")),
            PathBuf::from("D:/ws").join("whcode.duckdb")
        );
    }

    #[test]
    fn workspace_connection_denies_extension_installs_and_repositories() {
        let dir = whcode_platform::testing::temp_dir_path("whcode-ws-ext").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = fs::remove_dir_all(&dir);
        let config = Config::for_workspace(dir.clone());
        let conn = open_workspace_db(&dir, &config).expect("打开工作区");
        let setting = |name: &str| -> String {
            conn.query_row(
                &format!("SELECT CAST(current_setting('{name}') AS VARCHAR)"),
                [],
                |row| row.get(0),
            )
            .expect("读取设置")
        };
        assert_eq!(setting("autoinstall_known_extensions"), "false");
        assert_eq!(setting("autoload_known_extensions"), "false");
        assert_eq!(setting("allow_community_extensions"), "false");
        assert_eq!(setting("allow_extension_repositories"), "forbidden");
        assert_eq!(
            setting("async_threads"),
            config.db.threads.to_string(),
            "async_threads 必须与 threads 同预算收敛（ADR-042）"
        );
        drop(conn);
        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 打开工作区即执行恢复协议（FR-410）：上一次进程遗留的 running 记录必须变 `unknown`。
    #[test]
    fn opening_workspace_recovers_uncertain_executions() {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-ws-recover").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = fs::remove_dir_all(&dir);
        let config = Config::for_workspace(dir.clone());
        let conn = open_workspace_db(&dir, &config).expect("首次打开");
        whcode_store::record_intent(&conn, "X-1", "C-1", "hash").expect("登记意图");
        whcode_store::mark_running(&conn, "X-1", 1_700_000_000_000).expect("进入执行");
        drop(conn);

        let conn = open_workspace_db(&dir, &config).expect("再次打开");
        let row = whcode_store::load(&conn, "X-1")
            .expect("查询")
            .expect("记录存在");
        assert_eq!(
            row.state,
            whcode_domain::RuntimeExecutionStatus::Unknown,
            "打开工作区必须把中断遗留的执行标为 unknown（不重放副作用）"
        );
        drop(conn);
        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 迁移前自动备份（P3.4／FR-767／ADR-063）：旧库打开时先落一份备份，再完成迁移；
    /// 本测试把库手工回退到的旧版本（v9 形态）。
    const ROLLBACK_TO: u32 = 9;

    /// 同版本重开不再新增副本（不随启动次数增长）。
    #[test]
    fn opening_workspace_backs_up_before_migration_and_only_once() {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-ws-backup").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = fs::remove_dir_all(&dir);
        let config = Config::for_workspace(dir.clone());

        let conn = open_workspace_db(&dir, &config).expect("首次打开");
        // 模拟待迁移旧库：手工回退到 v9 形态——0010 的 ALTER 加列与 0011 的建表不可重复
        // 应用，必须连列、索引与表一起撤销；DuckDB 撤列要求先清掉表上的全部索引，其余索引
        // 撤销后重建，保证重开迁移完成后索引仍然齐全。
        for index in [
            "DROP INDEX IF EXISTS idx_events_origin",
            "DROP INDEX IF EXISTS idx_events_session_seq",
            "DROP INDEX IF EXISTS idx_events_task",
            "DROP INDEX IF EXISTS idx_events_request",
            "DROP INDEX IF EXISTS idx_events_tool_call",
            "DROP INDEX IF EXISTS idx_file_preimages_session",
            // v16（T389）：messages 两列挂在该索引下，撤列前先撤索引。
            "DROP INDEX IF EXISTS idx_messages_session_ts_id",
        ] {
            conn.execute(index, []).expect("撤销 events 索引");
        }
        for column in [
            "ALTER TABLE events DROP COLUMN origin_event_id",
            "ALTER TABLE sessions DROP COLUMN parent_id",
            "ALTER TABLE sessions DROP COLUMN forked_at_seq",
            "ALTER TABLE sessions DROP COLUMN inherited_event_count",
            // v19（T442）：置顶列，保证迁移可重复应用。
            "ALTER TABLE sessions DROP COLUMN pinned",
            "ALTER TABLE sessions DROP COLUMN last_read_seq",
            // v26（T466／FR-836）：会话 cwd 列，回退到 v9 后重放迁移必须能重新加列。
            "ALTER TABLE sessions DROP COLUMN cwd",
            // v51（z.A.001／FR-810）：选区副会话父链列，同理必须可重放。
            "ALTER TABLE sessions DROP COLUMN parent_session_id",
            // v52（z.E.023／FR-816）：usage 锚点缓存命中列，同理必须可重放。
            "ALTER TABLE usage_anchor DROP COLUMN cached_prompt_tokens",
            // v27（z.A.001／FR-810）：事件客户端身份列，同理必须可重放。
            "ALTER TABLE events DROP COLUMN client_id",
            // v16（T389）：工具链路两列与索引一起撤销，保证迁移可重复应用。
            "ALTER TABLE messages DROP COLUMN tool_call_id",
            "ALTER TABLE messages DROP COLUMN tool_calls_json",
        ] {
            conn.execute(column, []).expect("撤销 v10 加列");
        }
        conn.execute("DROP TABLE IF EXISTS file_preimages", [])
            .expect("撤销 v11 建表");
        // v14（P2.4／ADR-084）：interventions 建表＋findings 三列。DuckDB 对挂索引的表
        // 拒绝 ALTER，先撤 idx_findings_status 再 DROP COLUMN，最后按 0012 原定义重建。
        conn.execute("DROP TABLE IF EXISTS interventions", [])
            .expect("撤销 v14 建表");
        conn.execute("DROP SEQUENCE IF EXISTS whcode_intervention_id_seq", [])
            .expect("撤销 v14 序列");
        conn.execute("DROP INDEX IF EXISTS idx_findings_status", [])
            .expect("撤销 v14 前先撤 findings 索引");
        for column in [
            "ALTER TABLE findings DROP COLUMN pattern",
            "ALTER TABLE findings DROP COLUMN recurrence_count",
            "ALTER TABLE findings DROP COLUMN dismiss_reason",
        ] {
            conn.execute(column, []).expect("撤销 v14 加列");
        }
        conn.execute(
            "CREATE INDEX idx_findings_status ON findings(status, created_at, id)",
            [],
        )
        .expect("重建 findings 索引");
        // 0012 建表与序列同样不可重复应用（`CREATE ... IF NOT EXISTS` 幂等，但版本记录
        // 若留在表内会让备份判定认为库已是最新，等于跳过备份）。
        conn.execute("DROP TABLE IF EXISTS findings", [])
            .expect("撤销 v12 建表");
        conn.execute("DROP SEQUENCE IF EXISTS whcode_finding_id_seq", [])
            .expect("撤销 v12 序列");
        // v13 建表（索引随表删除）。
        conn.execute("DROP TABLE IF EXISTS webhook_deliveries", [])
            .expect("撤销 v13 建表");
        // v21（T442）草稿表、v22（T443）布局表、v23/v24（T450）自动化任务表、v25（T449）
        // 信任清单：建表与加列一并撤销。DROP automation_tasks 连 v24 的 prompt 列一起回退，
        // 否则重开迁移会在 0024 的 `ALTER ... ADD COLUMN prompt` 处撞“列已存在”；v25 的
        // `CREATE TABLE hook_trust` 无 IF NOT EXISTS，同样必须先撤。全部用 IF EXISTS，
        // 在尚未含对应迁移的库上为无害空操作。
        for table in [
            "session_drafts",
            "ui_layout",
            "automation_tasks",
            "hook_trust",
            // v50（z.A.005／FR-810）：Prompt Snapshot 表。回退到 v9 后重放迁移必须
            // 能重新建表，故先撤；用 IF EXISTS 保证在旧库上为无害空操作。
            "session_prompt_snapshots",
        ] {
            conn.execute(&format!("DROP TABLE IF EXISTS {table}"), [])
                .expect("撤销 v21/v22/v23/v24/v25/v50 建表");
        }
        for index in [
            "CREATE INDEX idx_events_session_seq ON events(session_id, seq)",
            "CREATE INDEX idx_events_task ON events(task_id)",
            "CREATE INDEX idx_events_request ON events(request_id)",
            "CREATE INDEX idx_events_tool_call ON events(tool_call_id)",
        ] {
            conn.execute(index, []).expect("重建 v9 索引");
        }
        // 版本记录按“回退到 v9”整体删除（不逐版本列举）：新增迁移只需补上面的 DDL 撤销，
        // 漏改这里曾两次让备份被跳过（v12、v13 各一次，2026-11-15）。
        conn.execute(
            &format!("DELETE FROM schema_migrations WHERE version > {ROLLBACK_TO}"),
            [],
        )
        .expect("回退版本记录");
        drop(conn);

        let conn = open_workspace_db(&dir, &config).expect("再次打开");
        let version = whcode_store::schema_version(&conn).expect("读版本");
        drop(conn);
        assert_eq!(
            version,
            whcode_store::STORE_SCHEMA_VERSION,
            "备份后迁移必须完成"
        );

        let backups = dir.join(whcode_store::BACKUP_DIR_NAME);
        let names: Vec<String> = fs::read_dir(&backups)
            .expect("备份目录必须存在")
            .filter_map(|entry| {
                let entry = entry.ok()?;
                Some(entry.file_name().to_string_lossy().to_string())
            })
            .collect();
        assert_eq!(
            names.len(),
            1,
            "落后版本必须产生且只产生一份备份：{names:?}"
        );
        assert!(
            names[0].contains(&format!(".v{ROLLBACK_TO:04}-")),
            "备份文件名须含迁移前版本：{names:?}"
        );

        let conn = open_workspace_db(&dir, &config).expect("第三次打开");
        drop(conn);
        let count = fs::read_dir(&backups).expect("备份目录").count();
        assert_eq!(count, 1, "同版本重开不得新增备份");
        let _cleanup = fs::remove_dir_all(&dir);
    }
}
