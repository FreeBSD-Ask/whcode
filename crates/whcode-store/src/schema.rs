//! # 存储 schema 与版本化迁移（T032、T033）
//!
//! 正式表与 `data-model.md` §1 一一对应（含 v19—v23 的组织态、分屏与自动化追加表）。
//! 迁移是**唯一**建表入口；其他模块不得自行
//! `CREATE TABLE` 正式表。迁移在一个事务内执行：SQL 失败时不写入 `schema_migrations`，
//! 数据库不会被标记为新版本（NFR-103、§7.4）。
//!
//! 边界：本模块只接受 [`duckdb::Connection`]，不打开连接、不选择路径；连接生命周期由
//! 调用方（`whcode-bin` 或测试夹具）管理。

use duckdb::{Connection, params};
use whcode_domain::{ErrorCode, WhError, hash::Fnv1a64};

/// 当前正式 schema 版本。
///
/// v2 补齐事件追溯索引（`request_id` / `tool_call_id`，data-model.md §3、FR-204）；
/// v3 补齐消息游标索引 `(session_id, ts, id)` 与任务阶段索引 `(session_id, stage)`；
/// v4 增加会话 ID 序列（`whcode_session_id_seq`，M2/T046 会话命令的自动编号）；
/// v5 会话增加 SDD 阶段列（`sessions.stage`，M4/T068—T081 状态机持久化）；
/// v6 把 `events.payload_json` 由 TEXT 改为 VARIANT（ADR-034，JSON 文本显式转换后复制）；
/// v7 把其余 6 个 JSON 语义列改为 VARIANT（ADR-036：`tasks.acceptance_json`、
/// `stage_artifacts.refs_json`、`session_overview.by_stage_json`、`checkpoints.delta_json`、
/// `checkpoints.artifact_refs_json`、`audit.detail_json`）；
/// v8 增加 usage 锚点单行表（FR-758／T268／ADR-060 项 E：最近一次成功请求的实测 usage，
/// 供预算判断校准；只存一条）；
/// v9 增加工具级审批规则表（T256／T257／FR-745：只存 allow／deny，撤销即删除）；
/// v10 增加会话分叉谱系与事件复制幂等键（T282／FR-769／ADR-065：
/// `sessions.parent_id`／`forked_at_seq`／`inherited_event_count`，
/// `events.origin_event_id` 与 `(session_id, origin_event_id)` 唯一索引）；
/// v11 增加文件前像表（T289／FR-776／ADR-068：每次成功的写调用登记改前内容或跳过原因，
/// 有界保留）；
/// v12 增加评审发现台账（P2.2／FR-786／ADR-080：发现四要件、状态机与修复乐观锁）；
/// v13 增加 webhook 幂等投递表（P6.4／FR-788／ADR-079：幂等键＋去重记录＋有界重试状态）；
/// v14 增加发现复发归因与干预台账（P2.4／FR-794／ADR-084：模式、复发计数、封闭原因码）；
/// v15 增加任务充分性计算报告表（FR-795／ADR-085：阶段、结论、逐条计数与反例明细）；
/// v16 增加 messages 工具链路两列（T389／FR-797）；
/// v19 增加会话置顶组织态列（T442／FR-813：`sessions.pinned`，可空列由读取层兜底）；
/// v20 增加会话未读读取游标（T442／FR-813：`sessions.last_read_seq`，未读＝seq 大于游标的事件数）；
/// v21 增加会话草稿表（T442／FR-813：每会话至多一行，正文上限由存储层校验）；
/// v22 增加 GUI 分屏布局表（T443／FR-814：单行，窗格数 1—4 与焦点／会话／宽度）；
/// v23 增加自动化任务表（T450／FR-821），v24 增其 `prompt` 列（ADR-117）；
/// v25 增加 Hook 信任清单（T449／FR-820／ADR-114 修订）；
/// v26 增加会话 cwd 列（T466／FR-836：worktree 只是会话 cwd，NULL＝项目主目录）；
/// v27 增加事件客户端安装身份列（z.A.001／FR-810：`events.client_id`，可空；
/// 投影据此派生 `activeInputClientId`）；
/// v50 增加会话级 Prompt Snapshot 表（z.A.005／FR-810：每个会话至多一行冻结的
/// 领先 system 消息与适用模型；编号按 004 plan.md §5 的迁移号分段——004 新增面从
/// 0050 起，每域一段——所以 v28—v49 不连续是**有意**的预留，不是断号缺陷）；
/// v51 增加会话父链列（z.A.001／FR-810：`sessions.parent_session_id`，选区副会话
/// 指向父会话；可空，不建外键）；
/// v52 增加 usage 锚点缓存命中列（z.E.023／FR-816）；
/// v53 增加用量三事实视图（REC-006／005：`model_usage`／`tool_usage`／`turn_usage`
/// 为**只读视图**，事实源是 `events`；不计数 [`TABLE_COUNT`]，不随导出迁移）。
///
/// 运行时启用状态（T395／FR-701—710／ADR-089）复用 `0001_initial.sql` 里的
/// `runtime_state` 骨架表，不新增迁移、不提升版本：口径为“适配既有表结构”，
/// 而非新的 schema 演进。
pub const STORE_SCHEMA_VERSION: u32 = 53;

/// 正式表数量（含 `schema_migrations`）；只读视图（如 v53 的用量三视图）不计入。
pub const TABLE_COUNT: usize = 27;

/// 迁移文件数（`schema_migrations` 表的预期行数）。迁移号不连续（0027 后直接 0050），
/// 记录数不等于 [`STORE_SCHEMA_VERSION`]；测试与诊断应以此为准。
#[must_use]
pub fn migration_count() -> i64 {
    i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX)
}

const MIGRATION_0001: &str = include_str!("../migrations/0001_initial.sql");
const MIGRATION_0002: &str = include_str!("../migrations/0002_event_trace_indexes.sql");
const MIGRATION_0003: &str = include_str!("../migrations/0003_query_indexes.sql");
const MIGRATION_0004: &str = include_str!("../migrations/0004_session_id_sequence.sql");
const MIGRATION_0005: &str = include_str!("../migrations/0005_session_stage.sql");
const MIGRATION_0006: &str = include_str!("../migrations/0006_events_variant.sql");
const MIGRATION_0007: &str = include_str!("../migrations/0007_json_variant.sql");
const MIGRATION_0008: &str = include_str!("../migrations/0008_usage_anchor.sql");
const MIGRATION_0009: &str = include_str!("../migrations/0009_approval_rules.sql");
const MIGRATION_0010: &str = include_str!("../migrations/0010_session_fork.sql");
const MIGRATION_0011: &str = include_str!("../migrations/0011_file_preimages.sql");
const MIGRATION_0012: &str = include_str!("../migrations/0012_findings.sql");
const MIGRATION_0013: &str = include_str!("../migrations/0013_webhook_deliveries.sql");
const MIGRATION_0014: &str = include_str!("../migrations/0014_learning_capture.sql");
const MIGRATION_0015: &str = include_str!("../migrations/0015_coherence_runs.sql");
const MIGRATION_0016: &str = include_str!("../migrations/0016_messages_tool_linkage.sql");
const MIGRATION_0017: &str = include_str!("../migrations/0017_fts_index_meta.sql");
const MIGRATION_0018: &str = include_str!("../migrations/0018_fts_tokenizer_refresh.sql");
const MIGRATION_0019: &str = include_str!("../migrations/0019_sessions_pinned.sql");
const MIGRATION_0020: &str = include_str!("../migrations/0020_sessions_read_cursor.sql");
const MIGRATION_0021: &str = include_str!("../migrations/0021_session_drafts.sql");
const MIGRATION_0022: &str = include_str!("../migrations/0022_gui_layout.sql");
const MIGRATION_0023: &str = include_str!("../migrations/0023_automation_tasks.sql");
const MIGRATION_0024: &str = include_str!("../migrations/0024_automation_prompt.sql");
const MIGRATION_0025: &str = include_str!("../migrations/0025_hook_trust.sql");
/// v26：会话 cwd（T466／FR-836：worktree 只是会话 cwd；NULL＝项目主目录）。
const MIGRATION_0026: &str = include_str!("../migrations/0026_session_cwd.sql");
/// v27：事件客户端安装身份（z.A.001／FR-810；可空，历史行为 NULL）。
const MIGRATION_0027: &str = include_str!("../migrations/0027_events_client_id.sql");
/// v50：会话级 Prompt Snapshot（z.A.005／FR-810；无行＝无快照）。
/// 编号跳跃见 [`STORE_SCHEMA_VERSION`] 的说明（004 迁移号分段）。
const MIGRATION_0050: &str = include_str!("../migrations/0050_session_prompt_snapshot.sql");
const MIGRATION_0051: &str = include_str!("../migrations/0051_session_parent.sql");
/// v52：usage 锚点补 `cached_prompt_tokens`（z.E.023／FR-816；可空＝缺省显式）。
const MIGRATION_0052: &str = include_str!("../migrations/0052_usage_anchor_cache.sql");
/// v53：用量三事实视图（REC-006／005；只读视图，事实源为 `events`）。
const MIGRATION_0053: &str = include_str!("../migrations/0053_usage_facts.sql");

/// 版本化迁移清单；新增版本时追加，不修改历史 SQL。
const MIGRATIONS: &[(u32, &str)] = &[
    (1, MIGRATION_0001),
    (2, MIGRATION_0002),
    (3, MIGRATION_0003),
    (4, MIGRATION_0004),
    (5, MIGRATION_0005),
    (6, MIGRATION_0006),
    (7, MIGRATION_0007),
    (8, MIGRATION_0008),
    (9, MIGRATION_0009),
    (10, MIGRATION_0010),
    (11, MIGRATION_0011),
    (12, MIGRATION_0012),
    (13, MIGRATION_0013),
    (14, MIGRATION_0014),
    (15, MIGRATION_0015),
    (16, MIGRATION_0016),
    (17, MIGRATION_0017),
    (18, MIGRATION_0018),
    (19, MIGRATION_0019),
    (20, MIGRATION_0020),
    (21, MIGRATION_0021),
    (22, MIGRATION_0022),
    (23, MIGRATION_0023),
    (24, MIGRATION_0024),
    (25, MIGRATION_0025),
    (26, MIGRATION_0026),
    (27, MIGRATION_0027),
    (50, MIGRATION_0050),
    (51, MIGRATION_0051),
    (52, MIGRATION_0052),
    (53, MIGRATION_0053),
];

fn store_err(context: &str, err: duckdb::Error) -> WhError {
    WhError::new(ErrorCode::IoError, format!("schema {context} 失败：{err}"))
}

/// 迁移 SQL 的稳定校验和（FNV-1a 64 位；用于检测脚本漂移，不作密码学用途）。
#[must_use]
pub fn checksum(sql: &str) -> String {
    let mut hash = Fnv1a64::new();
    hash.update(sql.as_bytes());
    hash.finish_label()
}

/// 读取已应用的最大 schema 版本；无表或无记录时为 0。
pub fn schema_version(conn: &Connection) -> Result<u32, WhError> {
    let version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(|err| store_err("读取版本", err))?;
    u32::try_from(version).map_err(|_| {
        WhError::new(
            ErrorCode::IoError,
            format!("schema 版本超出 u32 范围：{version}"),
        )
    })
}

/// 应用全部未执行的迁移，返回最终版本。
///
/// 幂等：已应用的版本跳过；重复调用不会重复插入 `schema_migrations`。
pub fn apply_migrations(conn: &Connection) -> Result<u32, WhError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             version    BIGINT PRIMARY KEY,
             applied_at TIMESTAMP NOT NULL,
             checksum   TEXT NOT NULL
         )",
    )
    .map_err(|err| store_err("创建迁移表", err))?;

    let current = schema_version(conn)?;
    for (version, sql) in MIGRATIONS {
        if *version <= current {
            // 已应用版本必须复验校验和：脚本漂移或库被改写时 fail closed，
            // 不能假设 catalog 与源码一致（2026-12-20 安全审计）。
            verify_applied(conn, *version, sql)?;
            continue;
        }
        apply_one(conn, *version, sql)?;
    }
    schema_version(conn)
}

/// 复验一条已应用迁移的校验和；不一致返回 `invalid_state` 并列出两个值。
fn verify_applied(conn: &Connection, version: u32, sql: &str) -> Result<(), WhError> {
    let (rows, stored): (i64, String) = conn
        .query_row(
            "SELECT count(*), COALESCE(max(checksum), '')
             FROM schema_migrations WHERE version = ?",
            params![version],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|err| store_err("复验迁移校验和", err))?;
    if rows == 0 {
        return Ok(());
    }
    let expected = checksum(sql);
    if stored != expected {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            format!(
                "迁移 v{version} 校验和不符：库内 {stored}，源码 {expected}；\
                 拒绝在漂移的 schema 上继续（请核对迁移脚本或从备份恢复）"
            ),
        ));
    }
    Ok(())
}

fn apply_one(conn: &Connection, version: u32, sql: &str) -> Result<(), WhError> {
    conn.execute_batch("BEGIN TRANSACTION")
        .map_err(|err| store_err("开始迁移事务", err))?;

    let result = (|| -> duckdb::Result<()> {
        conn.execute_batch(sql)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at, checksum)
             VALUES (?, current_timestamp, ?)",
            params![version, checksum(sql)],
        )?;
        Ok(())
    })();

    match result {
        Ok(()) => conn
            .execute_batch("COMMIT")
            .map_err(|err| store_err("提交迁移事务", err)),
        Err(err) => {
            let _rollback = conn.execute_batch("ROLLBACK");
            Err(store_err(&format!("应用迁移 v{version}"), err))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_count(conn: &Connection) -> i64 {
        conn.query_row(
            "SELECT count(*) FROM information_schema.tables
             WHERE table_schema = 'main' AND table_type = 'BASE TABLE'",
            [],
            |row| row.get(0),
        )
        .expect("统计表数量")
    }

    #[test]
    fn creates_all_tables_and_is_idempotent() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        assert_eq!(
            apply_migrations(&conn).expect("首次迁移"),
            STORE_SCHEMA_VERSION
        );
        assert_eq!(table_count(&conn), TABLE_COUNT as i64);

        assert_eq!(
            apply_migrations(&conn).expect("重复迁移"),
            STORE_SCHEMA_VERSION
        );
        assert_eq!(table_count(&conn), TABLE_COUNT as i64);

        let rows: i64 = conn
            .query_row("SELECT count(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .expect("迁移行数");
        assert_eq!(
            rows,
            i64::try_from(MIGRATIONS.len()).expect("迁移数量可转换"),
            "重复应用不得重复写入迁移记录；每个版本恰一行"
        );
    }

    #[test]
    fn failed_migration_does_not_mark_version() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("首次迁移");

        let err = apply_one(&conn, 99, "CREATE TABLE broken (").expect_err("语法错误必须失败");
        assert!(err.to_string().contains("迁移"), "错误须带迁移上下文");

        assert_eq!(schema_version(&conn).expect("版本"), STORE_SCHEMA_VERSION);
        let broken: i64 = conn
            .query_row(
                "SELECT count(*) FROM information_schema.tables
                 WHERE table_schema = 'main' AND table_name = 'broken'",
                [],
                |row| row.get(0),
            )
            .expect("查询 broken");
        assert_eq!(broken, 0, "失败迁移必须回滚建表");
    }

    #[test]
    fn checksum_is_stable_and_versioned() {
        assert_eq!(checksum(MIGRATION_0001), checksum(MIGRATION_0001));
        assert_eq!(checksum(MIGRATION_0002), checksum(MIGRATION_0002));
        assert_eq!(checksum(MIGRATION_0003), checksum(MIGRATION_0003));
        assert!(checksum(MIGRATION_0001).starts_with("fnv1a64:"));
        assert!(checksum(MIGRATION_0002).starts_with("fnv1a64:"));
        assert!(checksum(MIGRATION_0003).starts_with("fnv1a64:"));
        assert_eq!(
            MIGRATIONS.last().map(|(version, _)| *version),
            Some(STORE_SCHEMA_VERSION)
        );
    }

    #[test]
    fn events_table_has_expected_columns() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        let columns: i64 = conn
            .query_row(
                "SELECT count(*) FROM information_schema.columns
                 WHERE table_name = 'events'
                   AND column_name IN ('seq','id','session_id','task_id','request_id',
                                       'tool_call_id','client_id','kind','payload_json','ts',
                                       'persistence_level')",
                [],
                |row| row.get(0),
            )
            .expect("查询列");
        assert_eq!(columns, 11);
    }

    #[test]
    fn events_payload_column_is_variant() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        let data_type: String = conn
            .query_row(
                "SELECT data_type FROM information_schema.columns
                 WHERE table_schema = 'main' AND table_name = 'events'
                   AND column_name = 'payload_json'",
                [],
                |row| row.get(0),
            )
            .expect("查询 payload_json 列类型");
        assert_eq!(
            data_type, "VARIANT",
            "v6 起事件载荷必须是原生 VARIANT，而非 VARCHAR 变体"
        );
    }

    #[test]
    fn json_columns_are_variant_and_text_columns_stay_text() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        let expected = [
            ("tasks", "acceptance_json"),
            ("stage_artifacts", "refs_json"),
            ("session_overview", "by_stage_json"),
            ("checkpoints", "delta_json"),
            ("checkpoints", "artifact_refs_json"),
            ("audit", "detail_json"),
        ];
        for (table, column) in expected {
            let data_type: String = conn
                .query_row(
                    "SELECT data_type FROM information_schema.columns
                     WHERE table_schema = 'main' AND table_name = ? AND column_name = ?",
                    params![table, column],
                    |row| row.get(0),
                )
                .unwrap_or_else(|err| panic!("查询 {table}.{column} 列类型失败：{err}"));
            assert_eq!(
                data_type, "VARIANT",
                "{table}.{column} 在 v7 起必须是原生 VARIANT"
            );
        }
        let text_type: String = conn
            .query_row(
                "SELECT data_type FROM information_schema.columns
                 WHERE table_schema = 'main' AND table_name = 'stage_artifacts'
                   AND column_name = 'content'",
                [],
                |row| row.get(0),
            )
            .expect("查询 content 列类型");
        assert_eq!(
            text_type, "VARCHAR",
            "stage_artifacts.content 是任意文本，不得转为 VARIANT（ADR-036 边界）"
        );
    }

    #[test]
    fn event_payloads_are_object_variants() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("迁移");
        conn.execute(
            "INSERT INTO events
                 (seq, id, session_id, task_id, request_id, tool_call_id, kind,
                  payload_json, ts, persistence_level)
             VALUES (1, 'E-1', 'S-1', NULL, NULL, NULL, 'RequestStarted',
                     CAST(? AS JSON)::VARIANT, current_timestamp, 'metadata')",
            params![r#"{"request_id":"R-1"}"#],
        )
        .expect("写入事件");
        let (non_object, kind): (i64, String) = conn
            .query_row(
                "SELECT count(*) FILTER (WHERE variant_type(payload_json) <> 'OBJECT'),
                        max(variant_type(payload_json))
                 FROM events",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("查询事件载荷变体类型");
        assert_eq!(
            (non_object, kind.as_str()),
            (0, "OBJECT"),
            "全部事件载荷必须是原生 JSON 对象变体；非对象即为写入链路缺陷"
        );
    }

    #[test]
    fn migration_versions_are_strictly_increasing() {
        let versions: Vec<u32> = MIGRATIONS.iter().map(|(version, _)| *version).collect();
        assert!(
            versions.windows(2).all(|pair| pair[0] < pair[1]),
            "迁移版本必须严格递增：{versions:?}"
        );
        assert_eq!(
            versions.last().copied(),
            Some(STORE_SCHEMA_VERSION),
            "当前版本必须等于最后一条迁移"
        );
    }

    /// 安全审计 2026-12-20：已应用迁移的校验和被篡改或脚本漂移时必须 fail closed。
    #[test]
    fn applied_migration_checksum_drift_is_rejected() {
        let conn = Connection::open_in_memory().expect("内存数据库");
        apply_migrations(&conn).expect("首次迁移");
        conn.execute(
            "UPDATE schema_migrations SET checksum = 'fnv1a64:0000000000000000'
             WHERE version = 1",
            [],
        )
        .expect("篡改校验和");
        let err = apply_migrations(&conn).expect_err("漂移必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("v1"), "{}", err.message);
    }
}
