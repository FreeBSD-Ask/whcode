//! 数据库夹具种子工具（任务书 v3.1 TB-02／TB-03）。
//!
//! 供 `.github/scripts/benchmarks/` 的测量编排调用：数据库写入只由 Rust 完成，Python
//! 不再导入 DuckDB 驱动、不再拼 SQL。所有外部输入经 prepared statement 绑定；批量行由
//! `range()` 生成，SQL 文本不随输入变化。工作区 schema 迁移由调用方先经
//! `whcode db stats --workspace <dir>` 完成。
//!
//! 用法：
//!   seed_fixture --workspace <dir> --session <id> [--events N] [--tasks N] [--title TEXT]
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

fn parse_args() -> Result<Args, String> {
    let mut workspace = None;
    let mut session = None;
    let mut events = 0_i64;
    let mut tasks = 0_i64;
    let mut title = "夹具".to_string();
    let mut args = std::env::args().skip(1);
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
    let args = parse_args().map_err(|message| {
        format!(
            "{message}\n用法：seed_fixture --workspace <dir> --session <id> \
             [--events N] [--tasks N] [--title TEXT]"
        )
    })?;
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
