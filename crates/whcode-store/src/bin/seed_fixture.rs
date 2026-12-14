//! 数据库夹具种子工具（任务书 v3.1 TB-02／TB-03）。
//!
//! 供 `.github/scripts/benchmarks/` 的测量编排调用：数据库写入只由 Rust 完成，Python
//! 不再导入 DuckDB 驱动、不再拼 SQL。所有外部输入经 prepared statement 绑定；批量行由
//! `range()` 生成，SQL 文本不随输入变化。工作区 schema 迁移由调用方先经
//! `whcode db stats --workspace <dir>` 完成。
//!
//! 用法：
//!   `seed_fixture --workspace <dir> --session <id> [--events N] [--tasks N] [--title TEXT]`
//!
//! 退出码：0 成功；非 0 参数错误、数据库缺失或写入失败。成功时输出一行 JSON。

use std::path::PathBuf;

use duckdb::{Connection, params};

/// 单次播种的行数上限：防止误传参数导致无界写入（NFR-215 有界性）。
const MAX_ROWS: i64 = 1_000_000;

struct Args {
    workspace: PathBuf,
    session: String,
    events: i64,
    tasks: i64,
    title: String,
}

fn parse_i64(value: Option<String>, flag: &str) -> Result<i64, String> {
    let raw = value.ok_or_else(|| format!("{flag} 缺少值"))?;
    raw.parse()
        .map_err(|_| format!("{flag} 必须是整数，实际为 {raw:?}"))
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut workspace = None;
    let mut session = None;
    let mut events = 0_i64;
    let mut tasks = 0_i64;
    let mut title = "夹具".to_string();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--workspace" => workspace = args.next().map(PathBuf::from),
            "--session" => session = args.next(),
            "--events" => events = parse_i64(args.next(), "--events")?,
            "--tasks" => tasks = parse_i64(args.next(), "--tasks")?,
            "--title" => title = args.next().ok_or("--title 缺少值")?,
            other => return Err(format!("未知参数：{other}")),
        }
    }
    let workspace = workspace.ok_or("缺少 --workspace")?;
    let session = session.ok_or("缺少 --session")?;
    if session.is_empty() {
        return Err("--session 不得为空".to_string());
    }
    if !(0..=MAX_ROWS).contains(&events) || !(0..=MAX_ROWS).contains(&tasks) {
        return Err(format!("--events/--tasks 必须在 0..={MAX_ROWS} 之间"));
    }
    Ok(Args {
        workspace,
        session,
        events,
        tasks,
        title,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args(std::env::args().skip(1)).map_err(|message| {
        format!(
            "{message}\n用法：seed_fixture --workspace <dir> --session <id> \
             [--events N] [--tasks N] [--title TEXT]"
        )
    })?;
    run(&args)
}

fn run(args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let db = args.workspace.join("whcode.duckdb");
    if !db.is_file() {
        return Err(format!(
            "数据库不存在：{}（请先执行 whcode db stats --workspace <dir>）",
            db.display()
        )
        .into());
    }

    let mut conn = Connection::open(&db)?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO sessions (id,title,created_at,last_active_at,status,stage) \
         VALUES (?, ?, epoch_ms(1), epoch_ms(1), 'active', 'plan')",
        params![args.session.as_str(), args.title.as_str()],
    )?;
    if args.events > 0 {
        tx.execute(
            "INSERT INTO events (seq,id,session_id,kind,payload_json,ts,persistence_level) \
             SELECT i, 'E-' || i, ?, 'StreamingChunk', \
                    CAST(json_object('pad', repeat('x', 64), 'seq', i) AS JSON)::VARIANT, \
                    current_timestamp, 'redacted' \
             FROM range(1, CAST(? AS BIGINT) + 1) AS t(i)",
            params![args.session.as_str(), args.events],
        )?;
    }
    if args.tasks > 0 {
        tx.execute(
            "INSERT INTO tasks (id,session_id,title,stage,status,acceptance_json,retry_count,updated_at) \
             SELECT 'T-' || i, ?, '任务 ' || i, 'plan', 'pending', \
                    CAST('[]' AS JSON)::VARIANT, 0, current_timestamp \
             FROM range(1, CAST(? AS BIGINT) + 1) AS t(i)",
            params![args.session.as_str(), args.tasks],
        )?;
    }
    tx.commit()?;

    println!(
        "{{\"seeded\":true,\"events\":{},\"tasks\":{}}}",
        args.events, args.tasks
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use duckdb::params;

    fn parse(flags: &[&str]) -> Result<Args, String> {
        parse_args(flags.iter().map(|flag| (*flag).to_string()))
    }

    /// 本次测试独占的临时工作区目录。
    fn temp_workspace(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "whcode-seed-fixture-{}-{stamp}-{tag}",
            std::process::id()
        ));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_str = dir.display().to_string();
        assert!(!dir_str.contains(".."), "临时目录路径不得包含 ..");
        let dir = PathBuf::from(dir_str);
        std::fs::create_dir_all(&dir).expect("创建测试工作区");
        dir
    }

    fn workspace_args(workspace: &std::path::Path) -> Args {
        Args {
            workspace: workspace.to_path_buf(),
            session: "S-seed".to_string(),
            events: 0,
            tasks: 0,
            title: "夹具".to_string(),
        }
    }

    /// 建好完整 schema 的工作区数据库，返回数据库路径。
    fn open_migrated(workspace: &std::path::Path) -> PathBuf {
        let db = workspace.join("whcode.duckdb");
        let conn = Connection::open(&db).expect("打开测试库");
        whcode_store::schema::apply_migrations(&conn).expect("应用迁移");
        drop(conn);
        db
    }

    #[test]
    fn parse_defaults_and_accepts_all_flags() {
        let parsed = parse(&["--workspace", "W", "--session", "S-1"]).expect("最小参数");
        assert_eq!(parsed.workspace, PathBuf::from("W"));
        assert_eq!(parsed.session, "S-1");
        assert_eq!((parsed.events, parsed.tasks), (0, 0), "计数默认 0");
        assert_eq!(parsed.title, "夹具", "标题有默认值");

        let parsed = parse(&[
            "--workspace",
            "W",
            "--session",
            "S-2",
            "--events",
            "3",
            "--tasks",
            "2",
            "--title",
            "自定义",
        ])
        .expect("全量参数");
        assert_eq!((parsed.events, parsed.tasks), (3, 2));
        assert_eq!(parsed.title, "自定义");
    }

    #[test]
    fn parse_rejects_missing_values_and_unknown_flags() {
        assert_eq!(parse(&[]).err().expect("缺工作区"), "缺少 --workspace");
        assert_eq!(
            parse(&["--workspace", "W"]).err().expect("缺会话"),
            "缺少 --session"
        );
        assert_eq!(
            parse(&["--workspace", "W", "--session", ""])
                .err()
                .expect("空会话"),
            "--session 不得为空"
        );
        assert_eq!(
            parse(&["--workspace", "W", "--session", "S", "--events"])
                .err()
                .expect("事件缺值"),
            "--events 缺少值"
        );
        assert!(
            parse(&["--workspace", "W", "--session", "S", "--tasks", "x"])
                .err()
                .expect("任务非整数")
                .contains("--tasks 必须是整数"),
            "非整数必须指明参数名"
        );
        assert_eq!(
            parse(&["--workspace", "W", "--session", "S", "--title"])
                .err()
                .expect("标题缺值"),
            "--title 缺少值"
        );
        assert!(
            parse(&["--workspace", "W", "--session", "S", "--bogus"])
                .err()
                .expect("未知参数")
                .contains("未知参数：--bogus"),
            "未知参数必须显式拒绝"
        );
    }

    #[test]
    fn parse_enforces_row_bounds_inclusively() {
        let limit = MAX_ROWS.to_string();
        let at_limit = parse(&["--workspace", "W", "--session", "S", "--events", &limit])
            .expect("上限本身允许");
        assert_eq!(at_limit.events, MAX_ROWS);
        let over = (MAX_ROWS + 1).to_string();
        for bad in ["-1", over.as_str()] {
            let err = parse(&["--workspace", "W", "--session", "S", "--events", bad])
                .err()
                .expect("越界必须拒绝");
            assert!(err.contains("0..="), "消息须写明范围：{err}");
        }
    }

    #[test]
    fn run_reports_missing_database_with_next_step() {
        let workspace = temp_workspace("missing");
        let err = run(&workspace_args(&workspace)).expect_err("数据库缺失必须失败");
        let message = err.to_string();
        assert!(
            message.contains("数据库不存在") && message.contains("whcode db stats"),
            "消息须说明原因与下一步：{message}"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn run_seeds_session_events_and_tasks() {
        let workspace = temp_workspace("seed");
        let db = open_migrated(&workspace);
        let mut args = workspace_args(&workspace);
        args.events = 2;
        args.tasks = 3;
        args.title = "播种".to_string();
        run(&args).expect("播种成功");

        let conn = Connection::open(&db).expect("重开测试库");
        let title: String = conn
            .query_row(
                "SELECT title FROM sessions WHERE id = ?",
                params!["S-seed"],
                |row| row.get(0),
            )
            .expect("会话行");
        assert_eq!(title, "播种");
        let events: i64 = conn
            .query_row(
                "SELECT count(*) FROM events WHERE session_id = ?",
                params!["S-seed"],
                |row| row.get(0),
            )
            .expect("事件计数");
        assert_eq!(events, 2);
        let tasks: i64 = conn
            .query_row(
                "SELECT count(*) FROM tasks WHERE session_id = ?",
                params!["S-seed"],
                |row| row.get(0),
            )
            .expect("任务计数");
        assert_eq!(tasks, 3);
        // 载荷必须是原生 JSON 对象变体（ADR-036 口径），不是文本。
        let non_object: i64 = conn
            .query_row(
                "SELECT count(*) FILTER (WHERE variant_type(payload_json) <> 'OBJECT') FROM events",
                [],
                |row| row.get(0),
            )
            .expect("载荷类型");
        assert_eq!(non_object, 0);
        drop(conn);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn run_with_zero_counts_seeds_only_the_session() {
        let workspace = temp_workspace("zero");
        let db = open_migrated(&workspace);
        run(&workspace_args(&workspace)).expect("零行播种成功");
        let conn = Connection::open(&db).expect("重开测试库");
        let sessions: i64 = conn
            .query_row("SELECT count(*) FROM sessions", [], |row| row.get(0))
            .expect("会话计数");
        let events: i64 = conn
            .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
            .expect("事件计数");
        assert_eq!((sessions, events), (1, 0), "零行：仅会话，事件分支不执行");
        drop(conn);
        let _ = std::fs::remove_dir_all(&workspace);
    }
}
