//! Web API 单元测试（006 SA-002 从 `api.rs` 的 `mod tests` 迁出；嵌套 `routes` 保持原路径）。

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use whcode_app::actor_with_all_capabilities;
use whcode_domain::ErrorCode;
use whcode_domain::InboundMode;

const TEST_MIGRATIONS: &str = concat!(
    include_str!("../../../whcode-store/migrations/0001_initial.sql"),
    include_str!("../../../whcode-store/migrations/0002_event_trace_indexes.sql"),
    include_str!("../../../whcode-store/migrations/0003_query_indexes.sql"),
    include_str!("../../../whcode-store/migrations/0004_session_id_sequence.sql"),
    include_str!("../../../whcode-store/migrations/0005_session_stage.sql"),
    include_str!("../../../whcode-store/migrations/0006_events_variant.sql"),
    // 0007：JSON 语义列转 VARIANT（ADR-036）。测试 schema 必须与生产同构，
    // 否则 checkpoints.delta_json 仍是文本列、CAST(... AS JSON)::VARIANT 退化为
    // 结构体文本（2026-11-07 实测）。
    include_str!("../../../whcode-store/migrations/0007_json_variant.sql"),
    // v8—v11：usage 锚点、审批规则、会话分叉、文件前像（与生产 schema 同构，
    // 否则新路由在测试里读不到对应表）。
    include_str!("../../../whcode-store/migrations/0008_usage_anchor.sql"),
    include_str!("../../../whcode-store/migrations/0009_approval_rules.sql"),
    include_str!("../../../whcode-store/migrations/0010_session_fork.sql"),
    include_str!("../../../whcode-store/migrations/0011_file_preimages.sql"),
    // v12—v13：发现台账与 webhook 投递（台账路由要读 findings；schema 必须与生产同构）。
    include_str!("../../../whcode-store/migrations/0012_findings.sql"),
    include_str!("../../../whcode-store/migrations/0013_webhook_deliveries.sql"),
    // v14：学习捕获台账（FR-794／ADR-084：findings 加列＋interventions 建表；
    // 台账路由读 interventions，schema 必须与生产同构）。
    include_str!("../../../whcode-store/migrations/0014_learning_capture.sql"),
    // v15：充分性计算报告（FR-795／ADR-085：`GET /api/coherence` 读 coherence_runs）。
    include_str!("../../../whcode-store/migrations/0015_coherence_runs.sql"),
    // v16（T389）：messages 工具链路两列——MESSAGE_COLUMNS 引用，schema 必须同构。
    include_str!("../../../whcode-store/migrations/0016_messages_tool_linkage.sql"),
    // v19（T442）：sessions.pinned；读取列包含该列，夹具必须同构。
    include_str!("../../../whcode-store/migrations/0019_sessions_pinned.sql"),
    include_str!("../../../whcode-store/migrations/0020_sessions_read_cursor.sql"),
    include_str!("../../../whcode-store/migrations/0021_session_drafts.sql"),
    include_str!("../../../whcode-store/migrations/0022_gui_layout.sql"),
    // v23（T450／FR-821）：automation_tasks；v24 增 prompt 列——自动化只读端点夹具。
    include_str!("../../../whcode-store/migrations/0023_automation_tasks.sql"),
    include_str!("../../../whcode-store/migrations/0024_automation_prompt.sql"),
    // v26（T466／FR-836）：sessions.cwd；读取列包含该列，夹具必须同构。
    include_str!("../../../whcode-store/migrations/0026_session_cwd.sql"),
    include_str!("../../../whcode-store/migrations/0027_events_client_id.sql"),
    // v50（z.A.005／FR-810）：Prompt Snapshot 表。`/api/purge` 的 counts 必报此表，
    // 夹具缺表会让清理端点测试直接失败。
    include_str!("../../../whcode-store/migrations/0050_session_prompt_snapshot.sql"),
    // v51（z.A.001／FR-810）：sessions.parent_session_id；会话查询读该列，夹具必须同构。
    include_str!("../../../whcode-store/migrations/0051_session_parent.sql"),
    // v52（z.E.023／FR-816）：usage_anchor.cached_prompt_tokens；/api/context 读该列。
    include_str!("../../../whcode-store/migrations/0052_usage_anchor_cache.sql"),
    // v53（REC-006／005）：用量三事实视图；用量面板读它，夹具须与真实 schema 连续。
    include_str!("../../../whcode-store/migrations/0053_usage_facts.sql"),
);

fn migrated() -> Connection {
    let conn = Connection::open_in_memory().expect("内存库");
    conn.execute_batch(TEST_MIGRATIONS).expect("迁移");
    conn
}

fn request(method: Method, path: &str, auth: bool) -> HttpRequest {
    let mut headers = vec![("origin".to_string(), "http://127.0.0.1".to_string())];
    if auth {
        headers.push(("authorization".to_string(), "Bearer tok".to_string()));
    }
    HttpRequest {
        method,
        path: path.to_string(),
        headers,
        body: Vec::new(),
    }
}

fn method_with_json(method: Method, path: &str, body: &serde_json::Value) -> HttpRequest {
    let mut request = request(method, path, false);
    request.body = serde_json::to_vec(body).expect("JSON 请求体");
    request
        .headers
        .push(("content-type".to_string(), "application/json".to_string()));
    request
}

/// 任务视图路由（批次 1）：会话范围与工作区级总览均可用（FR-103）。
/// 文本层路由（FR-615）：locale 参数与 Accept-Language；未知 locale 回退 en；RTL 判定。
#[test]
fn i18n_route_serves_entries_and_rtl_flag() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let req = request(Method::Get, "/api/i18n?locale=en", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["locale"], "en");
    assert_eq!(body["rtl"], false);
    assert_eq!(body["entries"]["web.tab.tasks"], "Tasks");
    assert_eq!(body["entries"]["view.sessions"], "Sessions");

    // 阿拉伯语：rtl=true（文本回退 en——未提供阿语目录，不伪造翻译）。
    let req = request(Method::Get, "/api/i18n?locale=ar", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["rtl"], true);

    // Accept-Language 回退（无 locale 参数）。
    let mut req = request(Method::Get, "/api/i18n", false);
    req.headers
        .push(("accept-language".into(), "en-US,en;q=0.9".into()));
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["entries"]["web.conn.connected"], "Connected");
}

/// 模型目录路由（T286／FR-773）：装配根未接线时显式报错（不退化为空清单或 404），
/// 让前端能区分“没有模型目录”与“默认离线”。
#[test]
fn llm_models_route_reports_unwired_explicitly() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let req = request(Method::Get, "/api/llm/models", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(
        response.status, 400,
        "未接线剖面＝invalid_state；不得 404，也不得返回空 profiles"
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["code"], "invalid_state");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|message| message.contains("LLM")),
        "错误须可操作：{body}"
    );
}

/// T394：spec.* 五命令路由——converge 只读计算；validate/next 需工作区根
/// （未注入显式 400）；next 缺体 400；force-advance 正向落审计。
/// T391：fork／switch／events.show／restore 四条新路由的正负路径。
#[test]
fn parity_routes_fork_switch_events_show_restore() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");

    // 建源会话（经既有门面路由）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/sessions/new",
            &serde_json::json!({ "title": "分叉源" }),
        ),
        &actor,
    );
    assert_eq!(response.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    let source = body["session"]["id"]
        .as_str()
        .expect("源会话 ID")
        .to_string();

    // fork：201 + 继承零事件；缺 at_seq 拒绝（参数校验不静默）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/sessions/fork",
            &serde_json::json!({ "session": source, "at_seq": 0 }),
        ),
        &actor,
    );
    assert_eq!(response.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["source_session"], source.as_str());
    assert_eq!(body["inherited_events"], 0);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/sessions/fork",
            &serde_json::json!({ "session": source }),
        ),
        &actor,
    );
    assert_eq!(response.status, 400, "缺 at_seq 必须拒绝");

    // switch：200 有界加载；不存在会话 404。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/sessions/switch",
            &serde_json::json!({ "session": source }),
        ),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["session"]["id"], source.as_str());
    assert_eq!(body["tail_count"], 0);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/sessions/switch",
            &serde_json::json!({ "session": "S-404" }),
        ),
        &actor,
    );
    assert_eq!(response.status, 404);

    // events/show：200 单事件（log_only）；缺 id 400；不存在 404。
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', ?, NULL, NULL, NULL, 'StreamingChunk',
                     CAST('{}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
        duckdb::params![source],
    )
    .expect("播种事件");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/events/show?id=E-1", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["event"]["id"], "E-1");
    assert_eq!(body["state"], "log_only");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/events/show", false),
        &actor,
    );
    assert_eq!(response.status, 400, "缺 id 必须拒绝");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/events/show?id=E-404", false),
        &actor,
    );
    assert_eq!(response.status, 404);

    // restore：预览缺工作区路径显式拒绝；有工作区时无前像 404。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/preimages/restore",
            &serde_json::json!({ "session": source, "exec_id": "TX-1" }),
        ),
        &actor,
    );
    assert_eq!(response.status, 400, "未注入 workspace_root 必须显式拒绝");
    let temp =
        whcode_platform::testing::temp_dir_path("whcode-web-restore-test").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let temp_checked = temp.display().to_string();
    if temp_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let temp = std::path::PathBuf::from(temp_checked);
    let _cleanup = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("临时工作区");
    let response = handle_request_with_llm(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &method_with_json(
            Method::Post,
            "/api/preimages/restore",
            &serde_json::json!({ "session": source, "exec_id": "TX-404" }),
        ),
        &actor,
        None,
        "zh-CN",
        None,
        None,
        Some(&temp),
        None,
    );
    assert_eq!(response.status, 404, "无前像必须 not_found");
    let _cleanup = std::fs::remove_dir_all(&temp);
}

/// 计划模式路由（T287／FR-774／ADR-067）：从未切换＝关闭且 seq 为 null；
/// 用户切换落事件并可读回；缺 session 参数 400、缺失会话 404、缺 active 400。
#[test]
fn plan_route_reports_state_and_user_toggle() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-P', '计划', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");

    let req = request(Method::Get, "/api/plan?session=S-P", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["active"], false, "从未切换＝关闭");
    assert_eq!(body["seq"], serde_json::Value::Null, "正确的空：无状态事件");

    let toggle = method_with_json(
        Method::Post,
        "/api/plan",
        &serde_json::json!({ "session": "S-P", "active": true }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &toggle,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["active"], true);
    assert_eq!(body["seq"], 1);

    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["active"], true, "状态可读回");

    let missing_param = request(Method::Get, "/api/plan", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_param,
        &actor,
    );
    assert_eq!(response.status, 400, "缺 session 参数");

    let missing_session = request(Method::Get, "/api/plan?session=S-404", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_session,
        &actor,
    );
    assert_eq!(response.status, 404, "不存在的会话");

    let missing_active = method_with_json(
        Method::Post,
        "/api/plan",
        &serde_json::json!({ "session": "S-P" }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_active,
        &actor,
    );
    assert_eq!(response.status, 400, "缺 active 字段");
}

/// 对话剪枝路由（T288／FR-775／ADR-068）：从未回退＝两字段 null；非法边界 400；
/// 缺失会话 404；回退后状态可读回。
#[test]
fn permission_mode_route_reports_state_and_user_toggle() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-Y', '权限', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");

    let req = request(Method::Get, "/api/permission-mode?session=S-Y", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["mode"], "ask", "从未切换＝默认 ask");
    assert_eq!(body["seq"], serde_json::Value::Null, "正确的空：无状态事件");

    let toggle = method_with_json(
        Method::Post,
        "/api/permission-mode",
        &serde_json::json!({ "session": "S-Y", "mode": "yolo" }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &toggle,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["mode"], "yolo");
    assert_eq!(body["yolo"], true);
    assert!(body["seq"].is_number(), "切换后有序号");

    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["mode"], "yolo", "状态可读回");

    let missing_param = request(Method::Get, "/api/permission-mode", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_param,
        &actor,
    );
    assert_eq!(response.status, 400, "缺 session 参数");

    let missing_session = request(Method::Get, "/api/permission-mode?session=S-404", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_session,
        &actor,
    );
    assert_eq!(response.status, 404, "不存在的会话");

    let invalid_mode = method_with_json(
        Method::Post,
        "/api/permission-mode",
        &serde_json::json!({ "session": "S-Y", "mode": "auto" }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &invalid_mode,
        &actor,
    );
    assert_eq!(response.status, 400, "非法模式显式拒绝");
}

/// T465／FR-835：工作区 Git 写面——提交缺 confirm 只预览（不审计、不执行）；
/// 未注入工作区根、缺 paths 或非法路径一律 400（不猜测 cwd，不伪造成功）。
#[test]
fn workspace_git_routes_preview_and_reject_bad_input() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest, root: Option<&std::path::Path>| {
        handle_request_with_llm(
            conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            req,
            &actor,
            None,
            "zh-CN",
            None,
            None,
            root,
            None,
        )
    };
    // 未注入工作区根：显式拒绝，不回退到本机同路径。
    let response = call(
        &mut conn,
        &post(
            "/api/workspace/git/commit",
            &serde_json::json!({ "message": "预览" }),
        ),
        None,
    );
    assert_eq!(response.status, 400, "未注入 workspace_root 必须显式拒绝");

    let temp =
        whcode_platform::testing::temp_dir_path("whcode-web-git-test").expect("创建临时目录");
    let temp_checked = temp.display().to_string();
    if temp_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let temp = std::path::PathBuf::from(temp_checked);
    let _cleanup = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("临时工作区");

    // 预览：200、dry_run=true、committed=false，不写审计、不执行 git。
    let response = call(
        &mut conn,
        &post(
            "/api/workspace/git/commit",
            &serde_json::json!({ "message": "  修复预览  " }),
        ),
        Some(&temp),
    );
    assert_eq!(response.status, 200);
    let body = json_of(&response);
    assert_eq!(body["dry_run"], true);
    assert_eq!(body["committed"], false);
    assert_eq!(body["message"], "修复预览", "预览返回校验后的说明");
    let audited: i64 = conn
        .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
        .expect("审计计数");
    assert_eq!(audited, 0, "预览不审计");

    // 空说明：400（与 GUI 同一应用层校验）。
    let response = call(
        &mut conn,
        &post(
            "/api/workspace/git/commit",
            &serde_json::json!({ "message": "   " }),
        ),
        Some(&temp),
    );
    assert_eq!(response.status, 400, "空说明显式拒绝");

    // 暂存缺 paths 与非法路径：400；不写审计。
    for body in [
        serde_json::json!({}),
        serde_json::json!({ "paths": [] }),
        serde_json::json!({ "paths": ["../escape.rs"] }),
        serde_json::json!({ "paths": ["/etc/passwd"] }),
    ] {
        let response = call(
            &mut conn,
            &post("/api/workspace/git/stage", &body),
            Some(&temp),
        );
        assert_eq!(response.status, 400, "非法暂存请求必须拒绝：{body}");
    }
    let audited: i64 = conn
        .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
        .expect("审计计数");
    assert_eq!(audited, 0, "校验失败不得留下审计记录");
}

/// z.M.134／FR-813：`GET /api/workspace/status?path=` 按会话 cwd（工作区内）查询；
/// 缺省查工作区根；越界、不存在目录一律 400（不猜测、不越权探测）。
#[test]
fn workspace_status_path_stays_within_workspace_root() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest, root: Option<&std::path::Path>| {
        handle_request_with_llm(
            conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            req,
            &actor,
            None,
            "zh-CN",
            None,
            None,
            root,
            None,
        )
    };
    let response = call(
        &mut conn,
        &request(Method::Get, "/api/workspace/status", false),
        None,
    );
    assert_eq!(response.status, 400, "未注入 workspace_root 必须显式拒绝");
    let temp =
        whcode_platform::testing::temp_dir_path("whcode-web-status-cwd").expect("创建临时目录");
    std::fs::create_dir_all(temp.join(".whcode/worktrees/3f2a")).expect("建 worktree 目录");
    let temp_checked = temp.display().to_string();
    if temp_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let temp = std::path::PathBuf::from(temp_checked);

    let response = call(
        &mut conn,
        &request(Method::Get, "/api/workspace/status", false),
        Some(&temp),
    );
    assert_eq!(response.status, 200);
    let root_body = json_of(&response);
    assert_eq!(root_body["is_repository"], false, "非 Git 目录显式空态");

    let response = call(
        &mut conn,
        &request(
            Method::Get,
            "/api/workspace/status?path=.whcode/worktrees/3f2a",
            false,
        ),
        Some(&temp),
    );
    // 2027-01-01 FreeBSD 取证（run 53136812695 该请求 500）：分层打印应用层判定，
    // 区分 resolve_workspace_subdir 与 query_status 的失败来源；断言消息带响应体。
    let resolved = whcode_app::workspace::resolve_workspace_subdir(&temp, ".whcode/worktrees/3f2a");
    match &resolved {
        Ok(path) => eprintln!("diag resolve ok: {}", path.display()),
        Err(err) => {
            eprintln!(
                "diag resolve err: code={} message={} retryable={}",
                err.code.as_str(),
                err.message,
                err.retryable
            );
        }
    }
    if let Ok(path) = &resolved {
        match whcode_app::workspace::query_status(path) {
            Ok(status) => eprintln!("diag query ok: root={}", status.root),
            Err(err) => {
                eprintln!(
                    "diag query err: code={} message={} retryable={}",
                    err.code.as_str(),
                    err.message,
                    err.retryable
                );
            }
        }
    }
    assert_eq!(
        response.status,
        200,
        "工作区内 cwd 可查询（响应体：{}）",
        json_of(&response)
    );
    let body = json_of(&response);
    assert_eq!(body["is_repository"], false);
    let root_text = body["root"].as_str().unwrap_or_default();
    assert!(
        root_text.ends_with("3f2a"),
        "root 指向查询的 cwd 目录：{root_text}"
    );

    for bad in [
        "/api/workspace/status?path=..",
        "/api/workspace/status?path=missing-dir",
    ] {
        let response = call(&mut conn, &request(Method::Get, bad, false), Some(&temp));
        assert_eq!(response.status, 400, "越界或不存在路径必须拒绝：{bad}");
    }
}

/// T463／ADR-128：附件上传通道——未接线显式 400；接线后解码 base64 存入暂存；
/// 非法 base64 400；会话不存在 404（不存给不存在的会话）。
#[test]
fn attachment_upload_route_stores_decoded_bytes_or_rejects() {
    use crate::attachments::AttachmentStash;
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-ATT', '附件', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("会话夹具");
    let actor = actor_with_all_capabilities("tester");
    let body = serde_json::json!({
        "session": "S-ATT",
        "name": "a.png",
        "data_base64": "AQID",
    });
    // 未接线（None stash）：显式拒绝，不伪装成功。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &post("/api/attachments", &body),
        &actor,
    );
    assert_eq!(response.status, 400);
    // 接线：200 + attachment_id，暂存持有解码后的 3 字节。
    let mut stash = AttachmentStash::new();
    let response = handle_request_with_llm(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &post("/api/attachments", &body),
        &actor,
        None,
        "zh-CN",
        None,
        None,
        None,
        Some(&mut stash),
    );
    assert_eq!(response.status, 200);
    let value = json_of(&response);
    let attachment_id = value["attachment_id"]
        .as_str()
        .expect("附件 ID")
        .to_string();
    assert_eq!(stash.len(), 1);
    let specs = stash
        .resolve("S-ATT", std::slice::from_ref(&attachment_id))
        .expect("解析");
    assert_eq!(specs.len(), 1);
    // 非法 base64：400，暂存不变。
    let bad = serde_json::json!({
        "session": "S-ATT",
        "name": "b.png",
        "data_base64": "!!",
    });
    let response = handle_request_with_llm(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &post("/api/attachments", &bad),
        &actor,
        None,
        "zh-CN",
        None,
        None,
        None,
        Some(&mut stash),
    );
    assert_eq!(response.status, 400);
    assert_eq!(stash.len(), 1);
    // 会话不存在：400。
    let absent = serde_json::json!({
        "session": "S-NOPE",
        "name": "c.png",
        "data_base64": "AQID",
    });
    let response = handle_request_with_llm(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &post("/api/attachments", &absent),
        &actor,
        None,
        "zh-CN",
        None,
        None,
        None,
        Some(&mut stash),
    );
    assert_eq!(response.status, 404, "会话不存在必须是 not_found");
    assert_eq!(stash.len(), 1);
}

/// T463：`turn_request_from_body` 解析 `attachment_ids`；未接线 stash 显式拒绝。
#[test]
fn turn_request_from_body_resolves_attachment_ids() {
    use crate::attachments::AttachmentStash;
    let mut stash = AttachmentStash::new();
    let id = stash.insert("S-1", "a.png", vec![1, 2, 3]).expect("存入");
    let body = serde_json::json!({
        "session": "S-1",
        "provider": "p",
        "prompt": "hi",
        "attachment_ids": [id],
    });
    let request = turn_request_from_body(&body, None, Some(&stash)).expect("构造");
    assert_eq!(request.attachments.len(), 1);
    let err = turn_request_from_body(&body, None, None).expect_err("未接线必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    let malformed = serde_json::json!({
        "session": "S-1",
        "provider": "p",
        "prompt": "hi",
        "attachment_ids": "att-1",
    });
    let err = turn_request_from_body(&malformed, None, Some(&stash)).expect_err("形状非法必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
}

#[test]
fn chat_edit_route_validates_fields_and_message_id() {
    // 编辑入口（T464／FR-834）：缺字段与非法消息 ID 一律 400；正例由 app／CUI
    // 测试覆盖（同一 `chat_edit_plan` 裁决），路由只做形状与错误映射。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, body: serde_json::Value| {
        handle_request(
            conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &method_with_json(Method::Post, "/api/chat/edit", &body),
            &actor,
        )
    };
    assert_eq!(call(&mut conn, serde_json::json!({})).status, 400);
    assert_eq!(
        call(&mut conn, serde_json::json!({ "session": "S-1" })).status,
        400
    );
    assert_eq!(
        call(
            &mut conn,
            serde_json::json!({ "session": "S-1", "message": "MSG-x" })
        )
        .status,
        400
    );
}

#[test]
fn rewind_route_reports_boundary_and_rejects_invalid_targets() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-W', '剪枝', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");
    for (seq, kind) in [(1, "TurnStarted"), (2, "TurnFinished"), (3, "TurnStarted")] {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, 'S-W', NULL, NULL, NULL, ?, CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
            duckdb::params![seq, format!("EV-{seq}"), kind],
        )
        .expect("事件");
    }

    let req = request(Method::Get, "/api/rewind?session=S-W", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["target_seq"], serde_json::Value::Null, "从未回退");
    assert_eq!(body["rewind_seq"], serde_json::Value::Null);

    let rewind = method_with_json(
        Method::Post,
        "/api/rewind",
        &serde_json::json!({ "session": "S-W", "to_seq": 2 }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &rewind,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["target_seq"], 2);
    assert_eq!(body["rewind_seq"], 4, "回退事件自身占用全局序号 4");

    let invalid = method_with_json(
        Method::Post,
        "/api/rewind",
        &serde_json::json!({ "session": "S-W", "to_seq": 1 }),
    );
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &invalid,
        &actor,
    );
    assert_eq!(response.status, 400, "半截 turn 不是合法边界");

    let missing_param = request(Method::Get, "/api/rewind", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_param,
        &actor,
    );
    assert_eq!(response.status, 400, "缺 session 参数");

    let missing_session = request(Method::Get, "/api/rewind?session=S-404", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &missing_session,
        &actor,
    );
    assert_eq!(response.status, 404, "不存在的会话");
}

#[test]
fn tasks_route_reports_overview() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-T', '任务视图', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");
    let actor = actor_with_all_capabilities("tester");
    let mut req = request(Method::Get, "/api/tasks?session=S-T", false);
    req.headers
        .push(("origin".into(), "http://127.0.0.1".into()));
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["session_id"], "S-T");
    assert_eq!(body["total"], 0, "正确的空：会话存在但无任务");
    assert_eq!(body["active"], serde_json::json!([]));

    // 工作区级（缺 session）：session_id 为 null。
    let req = request(Method::Get, "/api/tasks", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert!(body["session_id"].is_null());
}

#[test]
fn sessions_route_applies_search_sort_and_archive_group() {
    let mut conn = migrated();
    for (id, title) in [("S-1", "Alpha"), ("S-2", "beta"), ("S-3", "Gamma")] {
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, status)
                 VALUES (?, ?, current_timestamp, current_timestamp, 'active')",
            duckdb::params![id, title],
        )
        .expect("创建会话");
    }
    conn.execute("UPDATE sessions SET archived = true WHERE id = 'S-2'", [])
        .expect("归档 beta");
    let actor = actor_with_all_capabilities("tester");
    conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('M-SEARCH', 'S-1', 'user', '讨论 DuckDB 的 WAL', NULL, current_timestamp, NULL)",
            [],
        )
        .expect("插入检索用消息");

    let mut fetch = |route: &str| {
        let req = request(Method::Get, route, false);
        let response = handle_request(
            &mut conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            &req,
            &actor,
        );
        assert_eq!(response.status, 200, "{route}");
        serde_json::from_slice::<serde_json::Value>(&response.body).expect("JSON")
    };

    // 默认：仅活跃，最近活跃排序（同秒 → ID 兜底），归档不出现。
    let body = fetch("/api/sessions");
    let sessions = body["sessions"].as_array().expect("数组");
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|row| row["group"] == "active"));

    // 标题排序 + 含归档：活跃在前、归档在后。
    let body = fetch("/api/sessions?sort=title&group=all");
    let sessions = body["sessions"].as_array().expect("数组");
    assert_eq!(sessions.len(), 3);
    assert_eq!(sessions[0]["title"], "Alpha");
    assert_eq!(sessions[1]["title"], "Gamma");
    assert_eq!(sessions[2]["title"], "beta");
    assert_eq!(sessions[2]["group"], "archived", "归档排在活跃之后");

    // 搜索：标题子串匹配（大小写不敏感）。
    let body = fetch("/api/sessions?q=gam&group=all");
    let sessions = body["sessions"].as_array().expect("数组");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["id"], "S-3");

    // 非法 sort 回落默认、不报错（参数容错口径）。
    let body = fetch("/api/sessions?sort=unknown");
    assert_eq!(body["sessions"].as_array().expect("数组").len(), 2);

    // 分页（T442／G2-06）：total 与分页窗口同源；越界页夹到末页由前端处理。
    let body = fetch("/api/sessions?sort=title&group=all&page=2&page_size=2");
    assert_eq!(body["total"], 3);
    assert_eq!(body["offset"], 2);
    let sessions = body["sessions"].as_array().expect("数组");
    assert_eq!(sessions.len(), 1, "第二页只剩 1 条");
    assert_eq!(sessions[0]["title"], "beta");

    // 内容检索（P3.3／ADR-076）：命中消息正文并带定长片段。
    let body = fetch("/api/search?q=wal");
    assert_eq!(body["count"], 1, "{body}");
    assert_eq!(body["hits"][0]["session_id"], "S-1");
    assert!(
        body["hits"][0]["snippet"]
            .as_str()
            .unwrap_or_default()
            .contains("WAL")
    );
    // ADR-099／T422：ranked 必须存在且为布尔——检索排序方式对调用方可见，
    // 不得把子串回退结果冒充为相关度排序（ranked=true）。
    assert!(
        matches!(body["ranked"], serde_json::Value::Bool(_)),
        "响应须带 ranked 布尔标记：{body}"
    );

    // 缺 q 是参数错误（不静默返回全量）。
    let req = request(Method::Get, "/api/search", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 400);
}

#[test]
fn tasks_route_reports_cards_with_dependencies_and_retries() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-T', '任务面板', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    conn.execute(
        "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-1', 'S-T', '父任务', 'plan', 'completed', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp),
                    ('T-2', 'S-T', '子任务', 'implement', 'running', 'T-1',
                     CAST('[]' AS JSON)::VARIANT, 2, current_timestamp)",
        [],
    )
    .expect("插入任务");
    let actor = actor_with_all_capabilities("tester");
    let req = request(Method::Get, "/api/tasks?session=S-T", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["total"], 2);
    assert_eq!(body["done"], 1);
    assert_eq!(body["truncated"], false);
    let cards = body["tasks"].as_array().expect("卡片数组");
    assert_eq!(cards.len(), 2);
    let child = cards
        .iter()
        .find(|card| card["id"] == "T-2")
        .expect("子任务卡片");
    assert_eq!(child["retry_count"], 2, "重试计数取原行值");
    assert_eq!(child["depends_on"], serde_json::json!(["T-1"]));
    assert_eq!(child["parent_id"], "T-1");
}

#[test]
fn checkpoints_route_reports_summary_and_rollback_degradation() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-C', '检查点', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    conn.execute(
        "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-C', 'S-C', '检查点任务', 'implement', 'running', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp)",
        [],
    )
    .expect("插入任务");
    // ADR-036 写入口径：CAST(? AS JSON)::VARIANT（不经内联字符串转义）。
    conn.execute(
        "INSERT INTO checkpoints (id, task_id, step, delta_json, message_cursor,
                                      artifact_refs_json, ts)
             VALUES ('C-1', 'T-C', 1, CAST(? AS JSON)::VARIANT,
                     NULL, CAST('[]' AS JSON)::VARIANT, current_timestamp)",
        duckdb::params![r#"{"from":"pending","to":"running"}"#],
    )
    .expect("检查点");
    let actor = actor_with_all_capabilities("tester");

    let req = request(Method::Get, "/api/checkpoints?task=T-C", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(
        response.status,
        200,
        "body={}",
        String::from_utf8_lossy(&response.body)
    );
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["task_id"], "T-C");
    assert_eq!(body["truncated"], false);
    assert_eq!(body["rollback"]["supported"], false, "回滚能力显式降级");
    let entries = body["checkpoints"].as_array().expect("数组");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["step"], 1);
    assert!(
        entries[0]["delta_summary"]
            .as_str()
            .expect("摘要")
            .contains("to=running")
    );

    let req = request(Method::Get, "/api/checkpoints", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 400, "缺 task 参数");
    let req = request(Method::Get, "/api/checkpoints?task=T-none", false);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &req,
        &actor,
    );
    assert_eq!(response.status, 404, "任务不存在");
}

#[test]
fn api_routes_reuse_app_services() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', 'API', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");
    let actor = actor_with_all_capabilities("tester");

    // /api/context（FR-622）：预算/来源/截断原因/游标四元组同源（T174）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/context?session=S-1&budget=1024", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["budget_tokens"], 1024);
    assert!(body["items"].is_array());
    assert!(body["sources"].is_array());
    // 缓存命中（z.E.023／FR-816）：无锚点时显式 null（不伪造 0%），读取成功不报错。
    assert!(body["cache_hit"].is_null(), "无锚点时 cache_hit 为 null");
    assert!(body["cache_hit_error"].is_null(), "读取成功不报错");
    conn.execute(
        "INSERT INTO usage_anchor
                 (scope, provider, model, prompt_tokens, completion_tokens, prompt_chars, ts,
                  cached_prompt_tokens)
             VALUES ('last', 'sensenova', '6.8-flash-lite', 200, 20, 800, epoch_ms(1000), 150)",
        [],
    )
    .expect("写入锚点");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/context?session=S-1&budget=1024", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["cache_hit"]["cached_prompt_tokens"], 150);
    assert_eq!(body["cache_hit"]["hit_rate"], 0.75);

    // budget=0 与非整数均拒绝（参数校验不静默）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/context?session=S-1&budget=0", false),
        &actor,
    );
    assert_eq!(response.status, 400);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/context?session=S-1&budget=abc", false),
        &actor,
    );
    assert_eq!(response.status, 400);

    // /api/diff（FR-622）：converge 差异同源；缺 session → invalid_state。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/diff?session=S-1", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["session_id"], "S-1");
    assert!(body["differences"].is_array());
    // T446：缺省折叠（expanded=false），`folded` 为 app 同一口径产出的渲染行。
    assert_eq!(body["expanded"], false);
    assert!(body["folded"].is_array());
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/diff?session=S-1&expanded=1", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let expanded_body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(expanded_body["expanded"], true);
    assert!(expanded_body["folded"].is_array());
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/diff", false),
        &actor,
    );
    assert_eq!(response.status, 400);

    // /api/automation（T450／FR-821）：定时任务只读列表，与 CUI automation list 同口径。
    // 空库返回 count==0（“正确的空”）；插 1 个任务后 count==1 且字段保真（has_prompt 反映 prompt）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/automation?session=S-1", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["count"], 0);
    assert!(body["tasks"].as_array().expect("数组").is_empty());

    // 插 1 个任务后 count==1 且字段保真（has_prompt 反映 prompt）。
    // 直接 INSERT（whcode-web 不依赖 whcode-store，避免为测试新增依赖）。
    conn.execute(
        "INSERT INTO automation_tasks
                (id, interval_ms, first_run_ms, idle_only, max_retries, prompt, enabled,
                 last_slot, attempts)
             VALUES ('nightly', 1000, 1700000000000, TRUE, 3, '巡检', TRUE, 7, 2)",
        [],
    )
    .expect("插入任务");

    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/automation?session=S-1", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["count"], 1);
    let tasks = body["tasks"].as_array().expect("数组");
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["id"], "nightly");
    assert_eq!(tasks[0]["enabled"], true);
    assert_eq!(tasks[0]["interval_ms"], 1_000);
    assert_eq!(tasks[0]["first_run_ms"], 1_700_000_000_000_i64);
    assert_eq!(tasks[0]["idle_only"], true);
    assert_eq!(tasks[0]["max_retries"], 3);
    assert_eq!(tasks[0]["last_slot"], 7);
    assert_eq!(tasks[0]["attempts"], 2);
    assert_eq!(tasks[0]["has_prompt"], true);

    // 缺 session 参数 → invalid_state（与相邻只读端点同口径）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/automation", false),
        &actor,
    );
    assert_eq!(response.status, 400);

    // /api/events/export（FR-205）：JSON 对象与 JSONL 双格式；JSONL 首行为脱敏头。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(
            Method::Get,
            "/api/events/export?session=S-1&format=jsonl",
            false,
        ),
        &actor,
    );
    assert_eq!(response.status, 200);
    let jsonl = String::from_utf8(response.body.clone()).expect("文本");
    let header: serde_json::Value =
        serde_json::from_str(jsonl.lines().next().expect("首行")).expect("JSONL 头");
    assert_eq!(header["trace_level"], "redacted");
    assert_eq!(header["redacted"], true);
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(
            Method::Get,
            "/api/events/export?session=S-1&format=jsonl&limit=0",
            false,
        ),
        &actor,
    );
    assert_eq!(response.status, 400, "limit 越界拒绝");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(
            Method::Get,
            "/api/events/export?session=S-1&format=csv",
            false,
        ),
        &actor,
    );
    assert_eq!(response.status, 400, "未知 format 拒绝");

    // /api/sessions：会话列表。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/sessions", false),
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["sessions"].as_array().expect("清单").len(), 1);

    // /api/events：事件增量。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/events?session=S-1&after=0", false),
        &actor,
    );
    assert_eq!(response.status, 200);
}

#[test]
fn auth_and_origin_are_enforced_on_every_request() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', '安全', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建");
    let actor = actor_with_all_capabilities("tester");

    // 认证启用：缺 Authorization → 403（§10.2）。
    let response = handle_request(
        &mut conn,
        true,
        Some("tok"),
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/sessions", false),
        &actor,
    );
    assert_eq!(response.status, 403);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(
        body["code"], "permission_denied",
        "错误信封与 CUI 同源（FR-602）"
    );

    // 带 token：放行。
    let response = handle_request(
        &mut conn,
        true,
        Some("tok"),
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/sessions", true),
        &actor,
    );
    assert_eq!(response.status, 200);

    // Origin 非法：403。
    let mut evil = request(Method::Get, "/api/sessions", true);
    evil.headers[0] = ("origin".to_string(), "http://evil.example".to_string());
    let response = handle_request(
        &mut conn,
        true,
        Some("tok"),
        &security::ALLOWED_ORIGINS,
        &evil,
        &actor,
    );
    assert_eq!(response.status, 403);
}

#[test]
fn websocket_upgrade_and_unknown_routes() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");

    // /ws 升级：缺 key → 400；带 key → 101 + Sec-WebSocket-Accept（RFC 6455）。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/ws", false),
        &actor,
    );
    assert_eq!(response.status, 400);
    let mut upgrade = request(Method::Get, "/ws", false);
    upgrade.headers.push((
        "sec-websocket-key".to_string(),
        "dGhlIHNhbXBsZSBub25jZQ==".to_string(),
    ));
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &upgrade,
        &actor,
    );
    assert_eq!(response.status, 101);
    assert_eq!(
        response.header("sec-websocket-accept").expect("Accept"),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=",
        "RFC 6455 §1.3 规范示例值"
    );

    // 未知路由：404。
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/nope", false),
        &actor,
    );
    assert_eq!(response.status, 404);
}

#[test]
fn oversized_body_is_rejected_and_requests_parse() {
    // 头部完整、Content-Length 与体长都恰为上限 + 1：只有这样才能证明
    // 拒绝来自大小校验，而不是“缺头部终止符”之类的解析错误。
    let length = security::MAX_MESSAGE_BYTES + 1;
    let mut oversized =
        format!("POST /api/sessions HTTP/1.1\r\ncontent-length: {length}\r\n\r\n").into_bytes();
    oversized.extend(std::iter::repeat_n(0_u8, length));
    let err = parse_request(&oversized).expect_err("体超限必须拒绝（§10.2）");
    assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
    assert!(err.message.contains("上限"), "{err}");
    let parsed = parse_request(b"GET /api/sessions HTTP/1.1\r\norigin: http://127.0.0.1\r\n\r\n")
        .expect("解析");
    assert_eq!(parsed.method, Method::Get);
    assert_eq!(parsed.path, "/api/sessions");
    assert_eq!(parsed.header("Origin"), Some("http://127.0.0.1"));
}

/// F-08：分块传输与重复／非法 Content-Length 一律拒绝；体只取声明长度。
#[test]
fn request_boundaries_are_unambiguous() {
    let chunked = b"POST /api/llm/run HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
    let err = parse_request(chunked).expect_err("分块传输必须拒绝");
    assert!(err.message.contains("Transfer-Encoding"), "{}", err.message);

    let duplicated =
        b"POST /api/llm/run HTTP/1.1\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n{}";
    let err = parse_request(duplicated).expect_err("重复 Content-Length 必须拒绝");
    assert!(err.message.contains("重复"), "{}", err.message);

    let malformed = b"POST /api/llm/run HTTP/1.1\r\nContent-Length: abc\r\n\r\n{}";
    let err = parse_request(malformed).expect_err("非法 Content-Length 必须拒绝");
    assert!(err.message.contains("Content-Length"), "{}", err.message);

    // 只消费声明字节：多出的字节属于流水线请求，不得混入当前体。
    let pipelined =
        b"POST /api/llm/run HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}GET /next HTTP/1.1\r\n\r\n";
    let parsed = parse_request(pipelined).expect("解析");
    assert_eq!(parsed.body, b"{}");
}

/// POST 请求：写命令一律 JSON 体（§8.1）。
fn post(path: &str, body: &serde_json::Value) -> HttpRequest {
    let mut req = request(Method::Post, path, false);
    req.body = serde_json::to_vec(body).expect("序列化");
    req
}

fn json_of(response: &HttpResponse) -> serde_json::Value {
    serde_json::from_slice(&response.body).expect("JSON")
}

/// T442／FR-813 组织态写面：未读游标与草稿；与 GUI 同语义（命令门面）。
#[test]
fn org_state_routes_read_and_draft() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest| {
        handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
    };
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-org', '组织态', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("会话");

    // 未读：读取游标推进后未读清零（同一批迁移夹具已含 0020）。
    let read = call(
        &mut conn,
        &post(
            "/api/sessions/read",
            &serde_json::json!({"session": "S-org", "read": true}),
        ),
    );
    assert_eq!(read.status, 200, "{}", String::from_utf8_lossy(&read.body));
    let body = json_of(&read);
    assert_eq!(body["session"]["unread"], 0);
    assert_eq!(body["session"]["pinned"], false);

    // 草稿：保存、读取、清空；limit 来自常量，响应不回显正文以外的存储细节。
    let save = call(
        &mut conn,
        &post(
            "/api/sessions/draft",
            &serde_json::json!({"session": "S-org", "body": "网页草稿"}),
        ),
    );
    assert_eq!(save.status, 200, "{}", String::from_utf8_lossy(&save.body));
    let body = json_of(&save);
    assert_eq!(body["present"], true);
    assert_eq!(body["limit"], whcode_app::MAX_DRAFT_BYTES);
    let load = call(
        &mut conn,
        &post(
            "/api/sessions/draft/load",
            &serde_json::json!({"session": "S-org"}),
        ),
    );
    assert_eq!(load.status, 200);
    assert_eq!(json_of(&load)["body"], "网页草稿");
    let clear = call(
        &mut conn,
        &post(
            "/api/sessions/draft",
            &serde_json::json!({"session": "S-org", "body": ""}),
        ),
    );
    assert_eq!(clear.status, 200);
    assert_eq!(json_of(&clear)["present"], false);
    let load = call(
        &mut conn,
        &post(
            "/api/sessions/draft/load",
            &serde_json::json!({"session": "S-org"}),
        ),
    );
    assert_eq!(json_of(&load)["present"], false);
}

/// 会话写命令（FR-609）：创建 → 重命名 → 归档 → 删除预览 → 确认删除。
///
/// 破坏性命令默认只预览（`confirm` 缺失），确认后才写库——与 CUI `--dry-run`/`--yes`
/// 同语义（FR-604）；预览阶段数据不变。
#[test]
fn session_write_commands_default_to_preview() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest| {
        handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
    };

    let created = call(
        &mut conn,
        &post(
            "/api/sessions/new",
            &serde_json::json!({"title": "Web 写命令"}),
        ),
    );
    assert_eq!(created.status, 201, "创建成功返回 201");
    let body = json_of(&created);
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["session"]["title"], "Web 写命令");
    let id = body["session"]["id"].as_str().expect("会话 ID").to_string();

    let renamed = call(
        &mut conn,
        &post(
            "/api/sessions/rename",
            &serde_json::json!({"session": id, "title": "改名"}),
        ),
    );
    assert_eq!(renamed.status, 200);
    assert_eq!(json_of(&renamed)["session"]["title"], "改名");

    // 归档预览：dry_run=true、目标状态可见、数据不动。
    let archive_preview = call(
        &mut conn,
        &post(
            "/api/sessions/archive",
            &serde_json::json!({"session": id, "archived": true}),
        ),
    );
    assert_eq!(archive_preview.status, 200);
    let body = json_of(&archive_preview);
    assert_eq!(body["dry_run"], true, "缺 confirm 必须只预览");
    assert_eq!(body["current_archived"], false);
    assert_eq!(body["archived"], true);
    assert_eq!(body["changed"], true);

    let archived = call(
        &mut conn,
        &post(
            "/api/sessions/archive",
            &serde_json::json!({"session": id, "archived": true, "confirm": true}),
        ),
    );
    assert_eq!(archived.status, 200);
    assert_eq!(json_of(&archived)["session"]["archived"], true);

    // 删除预览：dry_run=true 且数据不动。
    let preview = call(
        &mut conn,
        &post("/api/sessions/delete", &serde_json::json!({"session": id})),
    );
    assert_eq!(preview.status, 200);
    let body = json_of(&preview);
    assert_eq!(body["dry_run"], true);
    assert_eq!(body["counts"]["sessions"], 1);
    // 预览不写库：归档会话只在 group=all 的目录中出现，以此核对存在性。
    let listed_ids = |response: &HttpResponse| -> Vec<String> {
        json_of(response)["sessions"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let still_there = call(
        &mut conn,
        &request(Method::Get, "/api/sessions?group=all", false),
    );
    assert_eq!(still_there.status, 200, "预览不得写库");
    assert!(listed_ids(&still_there).contains(&id), "预览不得写库");

    // 确认删除：dry_run=false，会话被删除。
    let deleted = call(
        &mut conn,
        &post(
            "/api/sessions/delete",
            &serde_json::json!({"session": id, "confirm": true}),
        ),
    );
    assert_eq!(deleted.status, 200);
    let body = json_of(&deleted);
    assert_eq!(body["dry_run"], false);
    assert_eq!(body["deleted_sessions"], serde_json::json!([id]));
    let gone = call(
        &mut conn,
        &request(Method::Get, "/api/sessions?group=all", false),
    );
    assert!(!listed_ids(&gone).contains(&id), "确认后会话必须已删除");
}

/// 分享路由测试用临时工作区（pid＋序号唯一；路径不含 `..`）。
fn share_temp_workspace(_tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let _seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = whcode_platform::testing::temp_dir_path("whcode-web-share").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 `..` 才使用（防临时目录遍历注入）。
    let checked = path.display().to_string();
    if checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    std::path::PathBuf::from(checked)
}

fn insert_share_event(conn: &Connection, seq: i64, session_id: &str, payload: &str) {
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT,
                     current_timestamp, 'redacted')",
        duckdb::params![seq, format!("E-{seq}"), session_id, payload],
    )
    .expect("插入分享事件");
}

/// T474／FR-844：预检只读材料，返回计数、降级摘要与确认令牌；材料变化即换令牌。
#[test]
fn share_plan_returns_materials_and_confirmation_without_writing() {
    let conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '分享会话', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    insert_share_event(
        &conn,
        1,
        "S-SHARE",
        r#"{"artifact":"report.md","note":"普通正文"}"#,
    );
    let actor = actor_with_all_capabilities("tester");

    let first = share_plan_response(
        &conn,
        &DefaultPolicy,
        &actor,
        &serde_json::json!({ "session": "S-SHARE" }),
    )
    .expect("预检");
    assert_eq!(first.status, 200);
    let value = json_of(&first);
    assert_eq!(value["dry_run"], true);
    assert_eq!(value["session_id"], "S-SHARE");
    assert_eq!(value["events"], 1);
    assert_eq!(value["tasks"], 0);
    assert_eq!(value["truncated"], false);
    assert_eq!(value["degraded"]["groups"][0]["kind"], "unuploaded_file");
    let token = value["confirmation"]
        .as_str()
        .expect("预检必须返回确认令牌")
        .to_string();
    assert_eq!(token.len(), 64, "令牌为 SHA-256 小写十六进制");

    insert_share_event(&conn, 2, "S-SHARE", r#"{"note":"预检后新增"}"#);
    let second = share_plan_response(
        &conn,
        &DefaultPolicy,
        &actor,
        &serde_json::json!({ "session": "S-SHARE" }),
    )
    .expect("再次预检");
    let value = json_of(&second);
    assert_eq!(value["events"], 2);
    assert_ne!(
        value["confirmation"].as_str(),
        Some(token.as_str()),
        "材料变化必须换令牌"
    );
}

/// T474／FR-844：令牌不符拒绝且不写盘；正确令牌写盘，父目录可创建，包内不写会话 ID。
#[test]
fn share_export_rejects_wrong_confirmation_without_writing() {
    let conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '确认会话', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    insert_share_event(&conn, 1, "S-SHARE", r#"{"note":"第一段"}"#);
    let actor = actor_with_all_capabilities("tester");
    let dir = share_temp_workspace("confirm");
    let plan = share_plan_response(
        &conn,
        &DefaultPolicy,
        &actor,
        &serde_json::json!({ "session": "S-SHARE" }),
    )
    .expect("预检");
    let token = json_of(&plan)["confirmation"]
        .as_str()
        .expect("令牌")
        .to_string();

    let wrong = share_export_response(
        &conn,
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({
            "session": "S-SHARE",
            "out": "share.json",
            "confirmation": "0000000000000000000000000000000000000000000000000000000000000000",
        }),
    )
    .expect_err("错误令牌必须拒绝");
    assert_eq!(wrong.code, ErrorCode::InvalidState);
    assert!(wrong.to_string().contains("重新预检"), "{wrong}");
    assert!(!dir.join("share.json").exists(), "拒绝不得留下半成品");

    let exported = share_export_response(
        &conn,
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({
            "session": "S-SHARE",
            "out": "nested/share.json",
            "confirmation": token,
        }),
    )
    .expect("确认后导出");
    assert_eq!(exported.status, 200);
    let value = json_of(&exported);
    assert_eq!(value["redacted"], true);
    assert_eq!(value["trace_level"], "redacted");
    assert_eq!(value["events"], 1);
    assert_eq!(value["truncated"], false);
    let out = dir.join("nested").join("share.json");
    assert!(out.exists(), "父目录可创建且目标必须落盘");
    let text = std::fs::read_to_string(&out).expect("读分享包");
    assert!(!text.contains("S-SHARE"), "分享包不写会话标识");
    let _cleanup = std::fs::remove_dir_all(&dir);
}

/// T474／FR-844：`out` 缺失、绝对路径、`..` 越界一律拒绝且不写盘。
#[test]
fn share_export_rejects_paths_outside_workspace() {
    let conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '越界会话', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    let actor = actor_with_all_capabilities("tester");
    let dir = share_temp_workspace("escape");
    let plan = share_plan_response(
        &conn,
        &DefaultPolicy,
        &actor,
        &serde_json::json!({ "session": "S-SHARE" }),
    )
    .expect("预检");
    let token = json_of(&plan)["confirmation"]
        .as_str()
        .expect("令牌")
        .to_string();
    let absolute = dir.join("abs.json").display().to_string();

    let missing_out = share_export_response(
        &conn,
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({ "session": "S-SHARE", "confirmation": token }),
    )
    .expect_err("缺 out 必须拒绝");
    assert_eq!(missing_out.code, ErrorCode::InvalidState);

    for out in ["../escape.json", "sub/../escape.json", absolute.as_str()] {
        let err = share_export_response(
            &conn,
            &DefaultPolicy,
            &actor,
            Some(&dir),
            &serde_json::json!({
                "session": "S-SHARE",
                "out": out,
                "confirmation": token,
            }),
        )
        .expect_err("越界路径必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{out}");
        assert!(err.to_string().contains("工作区相对路径"), "{out}: {err}");
    }
    assert!(!dir.join("escape.json").exists(), "越界目标不得落盘");
    assert!(!dir.join("abs.json").exists(), "绝对路径目标不得落盘");

    let no_workspace = share_export_response(
        &conn,
        &DefaultPolicy,
        &actor,
        None,
        &serde_json::json!({
            "session": "S-SHARE",
            "out": "share.json",
            "confirmation": token,
        }),
    )
    .expect_err("未注入工作区根必须拒绝");
    assert_eq!(no_workspace.code, ErrorCode::InvalidState);
    assert!(!dir.join("share.json").exists());
    let _cleanup = std::fs::remove_dir_all(&dir);
}

/// T474／FR-844：撤销预检不删除；令牌不符拒绝；确认后删除；越界路径拒绝。
#[test]
fn share_revoke_previews_then_deletes_only_confirmed_bundle() {
    let conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-SHARE', '撤销会话', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    let actor = actor_with_all_capabilities("tester");
    let dir = share_temp_workspace("revoke");
    let plan = share_plan_response(
        &conn,
        &DefaultPolicy,
        &actor,
        &serde_json::json!({ "session": "S-SHARE" }),
    )
    .expect("预检");
    let export_token = json_of(&plan)["confirmation"]
        .as_str()
        .expect("令牌")
        .to_string();
    let _value = share_export_response(
        &conn,
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({
            "session": "S-SHARE",
            "out": "share.json",
            "confirmation": export_token,
        }),
    )
    .expect("导出");
    let out = dir.join("share.json");
    assert!(out.exists());

    let preview = share_revoke_plan_response(
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({ "path": "share.json" }),
    )
    .expect("撤销预检");
    let revoke_token = json_of(&preview)["confirmation"]
        .as_str()
        .expect("撤销令牌")
        .to_string();
    assert!(out.exists(), "预检不得删除");

    let wrong = share_revoke_response(
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({ "path": "share.json", "confirmation": "0".repeat(64) }),
    )
    .expect_err("令牌不符必须拒绝");
    assert_eq!(wrong.code, ErrorCode::InvalidState);
    assert!(out.exists(), "令牌不符不得删除");

    let outside = share_revoke_plan_response(
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({ "path": "../escape.json" }),
    )
    .expect_err("越界路径必须拒绝");
    assert_eq!(outside.code, ErrorCode::InvalidState);

    let _value = share_revoke_response(
        &DefaultPolicy,
        &actor,
        Some(&dir),
        &serde_json::json!({ "path": "share.json", "confirmation": revoke_token }),
    )
    .expect("确认撤销");
    assert!(!out.exists(), "确认后删除");
    let _cleanup = std::fs::remove_dir_all(&dir);
}

/// 任务写命令（FR-609）：失败任务可重试（retry+1 → ready），也可中止（→ aborted）。
#[test]
fn task_write_commands_retry_and_abort() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-1', '任务写命令', current_timestamp, current_timestamp, 'active')",
        [],
    )
    .expect("创建会话");
    conn.execute(
        "INSERT INTO tasks (id, session_id, title, stage, status, parent_id,
                                acceptance_json, retry_count, updated_at)
             VALUES ('T-1', 'S-1', '失败任务', 'implement', 'failed', NULL,
                     CAST('[]' AS JSON)::VARIANT, 0, current_timestamp)",
        [],
    )
    .expect("创建任务");
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest| {
        handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
    };

    let retried = call(
        &mut conn,
        &post("/api/tasks/retry", &serde_json::json!({"task": "T-1"})),
    );
    assert_eq!(retried.status, 200);
    let body = json_of(&retried);
    assert_eq!(body["task"]["status"], "ready");
    assert_eq!(body["task"]["retry_count"], 1);

    let aborted = call(
        &mut conn,
        &post("/api/tasks/abort", &serde_json::json!({"task": "T-1"})),
    );
    assert_eq!(aborted.status, 200);
    assert_eq!(json_of(&aborted)["task"]["status"], "aborted");

    // 未知任务：404（与 CUI 同一错误码语义）。
    let missing = call(
        &mut conn,
        &post("/api/tasks/abort", &serde_json::json!({"task": "T-404"})),
    );
    assert_eq!(missing.status, 404);
}

/// 清理（FR-204/508/509）：预览不写库；确认后按冻结清单删除；活跃会话受保护。
#[test]
fn purge_preview_then_confirm() {
    let mut conn = migrated();
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, last_active_at, status)
             VALUES ('S-OLD', '旧会话', timestamp '2020-01-01 00:00:00',
                     timestamp '2020-01-01 00:00:00', 'active')",
        [],
    )
    .expect("创建");
    let actor = actor_with_all_capabilities("tester");
    let call = |conn: &mut Connection, req: &HttpRequest| {
        handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, &actor)
    };
    let cutoff = 1_600_000_000_000_i64; // 2020-09：晚于会话活动时间

    let preview = call(
        &mut conn,
        &post("/api/purge", &serde_json::json!({"before_ms": cutoff})),
    );
    assert_eq!(preview.status, 200);
    let body = json_of(&preview);
    assert_eq!(body["dry_run"], true);
    assert_eq!(body["selected_sessions"], serde_json::json!(["S-OLD"]));
    assert_eq!(body["counts"]["sessions"], 1);
    assert_eq!(
        body["counts"].as_object().expect("对象").len(),
        12,
        "十二个表名全报，少报即隐瞒（FR-204）"
    );
    assert_eq!(
        body["counts"]["file_preimages"], 0,
        "前像正文同样在清理清单内"
    );
    assert_eq!(
        body["counts"]["session_prompt_snapshots"], 0,
        "Prompt Snapshot 是会话从属表，必须在清理清单内"
    );

    let executed = call(
        &mut conn,
        &post(
            "/api/purge",
            &serde_json::json!({"before_ms": cutoff, "confirm": true}),
        ),
    );
    assert_eq!(executed.status, 200);
    let body = json_of(&executed);
    assert_eq!(body["dry_run"], false);
    assert_eq!(body["deleted"]["sessions"], 1);
    let listed = call(
        &mut conn,
        &request(Method::Get, "/api/sessions?all=1", false),
    );
    assert_eq!(
        json_of(&listed)["sessions"].as_array().expect("清单").len(),
        0
    );
}

/// 写命令的拒绝语义：缺能力 403；体非 JSON/非对象/字段类型错 400。
#[test]
fn write_routes_reject_bad_bodies_and_missing_capability() {
    let mut conn = migrated();
    let weak = whcode_app::Actor::default();
    let call = |conn: &mut Connection, req: &HttpRequest, actor: &Actor| {
        handle_request(conn, false, None, &security::ALLOWED_ORIGINS, req, actor)
    };

    // 缺能力：permission_denied（不可重试），不写库。
    let denied = call(
        &mut conn,
        &post("/api/sessions/new", &serde_json::json!({"title": "越权"})),
        &weak,
    );
    assert_eq!(denied.status, 403);
    let body = json_of(&denied);
    assert_eq!(body["code"], "permission_denied");
    assert_eq!(body["retryable"], false);

    let actor = actor_with_all_capabilities("tester");
    // 体不是 JSON。
    let mut bad = request(Method::Post, "/api/sessions/new", false);
    bad.body = b"not-json".to_vec();
    assert_eq!(call(&mut conn, &bad, &actor).status, 400);
    // 体是数组而非对象。
    let mut array = request(Method::Post, "/api/sessions/new", false);
    array.body = b"[]".to_vec();
    assert_eq!(call(&mut conn, &array, &actor).status, 400);
    // 缺 title。
    assert_eq!(
        call(
            &mut conn,
            &post("/api/sessions/new", &serde_json::json!({})),
            &actor
        )
        .status,
        400
    );
    // archived 用字符串冒充布尔：显式拒绝，不做猜测。
    assert_eq!(
        call(
            &mut conn,
            &post(
                "/api/sessions/archive",
                &serde_json::json!({"session": "S-1", "archived": "true"}),
            ),
            &actor
        )
        .status,
        400
    );
    // purge 缺 before_ms。
    assert_eq!(
        call(
            &mut conn,
            &post("/api/purge", &serde_json::json!({})),
            &actor
        )
        .status,
        400
    );
}

// ── 证书 API（T190、ADR-040 决策 4） ──────────────────────────────────

use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::time::{SystemTime, UNIX_EPOCH};

/// 证书库初始化时间（固定值：证书生成可复现；状态读取用真实时钟只影响剩余天数）。
const CERT_NOW_MS: u64 = 1_793_000_000_000;

/// 临时工作区（只用于证书库文件；Drop 时递归删除）。
struct CertWorkspace {
    root: PathBuf,
}

impl CertWorkspace {
    fn new(_tag: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let _seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let _stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let root =
            whcode_platform::testing::temp_dir_path("whcode-web-cert").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let root_checked = root.display().to_string();
        if root_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let root = std::path::PathBuf::from(root_checked);
        let _cleanup = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("创建测试工作区");
        Self { root }
    }

    fn paths(&self) -> whcode_app::cert::CertPaths {
        whcode_app::cert::CertPaths::for_workspace(&self.root)
    }
}

impl Drop for CertWorkspace {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_dir_all(&self.root);
    }
}

/// 假探针：不触网；`fail` 时返回注入的超时错误（覆盖失败信封）。
struct FakeProbe {
    fail: bool,
}

impl whcode_app::cert::CertProbe for FakeProbe {
    fn probe(
        &self,
        host: &str,
        port: u16,
        material: &whcode_app::cert::TrustMaterial,
    ) -> Result<whcode_app::cert::ProbeReport, WhError> {
        assert!(
            !material.builtin_pem.is_empty(),
            "探针必须收到当前信任材料（builtin）"
        );
        if self.fail {
            return Err(WhError::new(ErrorCode::Timeout, "注入的握手超时（测试）"));
        }
        Ok(whcode_app::cert::ProbeReport {
            host: host.to_string(),
            port,
            subject: Some("CN=probe.local".to_string()),
            sans: vec!["probe.local".to_string()],
            not_after: Some("2035-01-01T00:00:00Z".to_string()),
            sha256: Some("a".repeat(64)),
            tls_version: Some("TLSv1_3".to_string()),
        })
    }
}

/// 已初始化的证书库 + 内存库 + 探针；`send` 统一走 `handle_request_with_certs`。
struct CertFixture {
    workspace: CertWorkspace,
    conn: Connection,
    restart_required: AtomicBool,
    probe: FakeProbe,
}

impl CertFixture {
    fn new(tag: &str, fail_probe: bool) -> Self {
        let workspace = CertWorkspace::new(tag);
        let sans = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        whcode_app::cert::ensure_initialized(&workspace.paths(), &sans, CERT_NOW_MS)
            .expect("初始化证书库");
        Self {
            workspace,
            conn: migrated(),
            restart_required: AtomicBool::new(false),
            probe: FakeProbe { fail: fail_probe },
        }
    }

    fn paths(&self) -> whcode_app::cert::CertPaths {
        self.workspace.paths()
    }

    fn send(&mut self, request: &HttpRequest, actor: &Actor) -> HttpResponse {
        let paths = self.workspace.paths();
        let context = CertApiContext {
            paths: &paths,
            probe: &self.probe,
            restart_required: &self.restart_required,
            // 测试夹具不模拟监听地址：连通性校验照常走 FakeProbe。
            listen: None,
        };
        handle_request_with_certs(
            &mut self.conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            request,
            actor,
            None,
            "zh-CN",
            Some(&context),
        )
    }

    /// 带自定义 Origin 与允许集的请求（Origin 语义用例）。
    fn send_with_origins(
        &mut self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
        origin: &str,
        allowed: &[&str],
        actor: &Actor,
    ) -> HttpResponse {
        let request = HttpRequest {
            method,
            path: path.to_string(),
            headers: vec![("origin".to_string(), origin.to_string())],
            body: body
                .map(|value| serde_json::to_vec(value).expect("序列化"))
                .unwrap_or_default(),
        };
        let paths = self.workspace.paths();
        let context = CertApiContext {
            paths: &paths,
            probe: &self.probe,
            restart_required: &self.restart_required,
            listen: None,
        };
        handle_request_with_certs(
            &mut self.conn,
            false,
            None,
            allowed,
            &request,
            actor,
            None,
            "zh-CN",
            Some(&context),
        )
    }

    fn get(&mut self, path: &str, actor: &Actor) -> HttpResponse {
        self.send(&request(Method::Get, path, false), actor)
    }

    fn post(&mut self, path: &str, body: &serde_json::Value, actor: &Actor) -> HttpResponse {
        self.send(&post(path, body), actor)
    }
}

fn assert_no_private_key(response: &HttpResponse) {
    let text = String::from_utf8_lossy(&response.body);
    assert!(
        !text.contains("PRIVATE KEY"),
        "任何响应都不得含私钥（ADR-040 决策 1／4）：{text}"
    );
}

/// `GET /api/certs`：状态字段齐全、`restart_required=false`、不含私钥。
#[test]
fn cert_status_reads_without_private_material() {
    let mut fixture = CertFixture::new("status", false);
    let actor = actor_with_all_capabilities("cert-admin");
    let response = fixture.get("/api/certs", &actor);
    assert_eq!(
        response.status,
        200,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    assert_no_private_key(&response);
    let body = json_of(&response);
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["outbound"]["mode"], "builtin");
    assert_eq!(body["outbound"]["source"], "builtin");
    assert!(
        body["outbound"]["builtin"]["cert_count"]
            .as_u64()
            .is_some_and(|count| count > 0),
        "内置副本份数必须可见：{}",
        body["outbound"]["builtin"]["cert_count"]
    );
    assert_eq!(body["outbound"]["builtin"]["modified"], false);
    assert_eq!(body["inbound"]["mode"], "builtin");
    assert_eq!(body["inbound"]["cert_present"], true);
    assert_eq!(body["inbound"]["key_present"], true, "只报告存在性");
    assert_eq!(body["restart_required"], false);
    assert!(
        body["inbound"]["sha256"]
            .as_str()
            .is_some_and(|sha| sha.len() == 64)
    );
}

/// 未接线（`cert = None`）：明确 `invalid_state`，不伪装成功、不以 404 掩盖。
#[test]
fn cert_routes_without_context_report_not_wired() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let response = handle_request(
        &mut conn,
        false,
        None,
        &security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/certs", false),
        &actor,
    );
    assert_eq!(response.status, 400);
    let body = json_of(&response);
    assert_eq!(body["code"], "invalid_state");
    assert!(
        body["message"].as_str().unwrap_or("").contains("未接线"),
        "{body}"
    );
}

/// 能力判定：读能力不得写；写面要么拒绝、要么不落文件。
#[test]
fn cert_writes_require_write_capability() {
    let mut fixture = CertFixture::new("perm", false);
    let reader = Actor::new("cert-reader", [Capability::SettingsCertRead]);
    let response = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "off", "confirm": true}),
        &reader,
    );
    assert_eq!(response.status, 403);
    let body = json_of(&response);
    assert_eq!(body["code"], "permission_denied");
    assert_eq!(body["retryable"], false);
    assert_eq!(
        whcode_app::cert::load_settings(&fixture.paths())
            .expect("读取设置")
            .inbound,
        InboundMode::Builtin,
        "权限拒绝不得改文件"
    );
    assert_eq!(fixture.get("/api/certs", &reader).status, 200, "读面允许");
}

/// TLS 回环：非空 `https` 允许集生效（认证关闭），明文与跨站均拒绝。
#[test]
fn tls_origin_allowlist_is_enforced_without_auth() {
    let mut fixture = CertFixture::new("origin", false);
    let actor = actor_with_all_capabilities("cert-admin");
    let https_origins = ["https://127.0.0.1:8443"];
    let allowed = fixture.send_with_origins(
        Method::Get,
        "/api/certs",
        None,
        "https://127.0.0.1:8443",
        &https_origins,
        &actor,
    );
    assert_eq!(
        allowed.status, 200,
        "TLS 模式 https 回环来源必须放行（ADR-022 2026-10-25 修订）"
    );
    let plain = fixture.send_with_origins(
        Method::Get,
        "/api/certs",
        None,
        "http://127.0.0.1:8443",
        &https_origins,
        &actor,
    );
    assert_eq!(plain.status, 403, "TLS 模式下明文 scheme 必须拒绝");
    let cross_site = fixture.send_with_origins(
        Method::Post,
        "/api/certs/modes",
        Some(&serde_json::json!({"inbound": "off", "confirm": true})),
        "https://evil.example",
        &https_origins,
        &actor,
    );
    assert_eq!(cross_site.status, 403, "跨站写请求必须拒绝");
    assert_eq!(
        json_of(&fixture.get("/api/certs", &actor))["inbound"]["mode"],
        "builtin",
        "跨站请求不得改文件"
    );
}

/// 档位切换、CA 读取／写入／重置与未知 kind／档位的明确错误。
#[test]
fn cert_modes_and_ca_routes_are_bounded_and_explicit() {
    let mut fixture = CertFixture::new("modes-ca", false);
    let actor = actor_with_all_capabilities("cert-admin");

    // 入站 off 未确认 → 400（说明 confirm 语义）；未知档位 → parse_error。
    let denied = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "off"}),
        &actor,
    );
    assert_eq!(denied.status, 400);
    assert!(
        json_of(&denied)["message"]
            .as_str()
            .unwrap_or("")
            .contains("confirm")
    );
    let unknown = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "maybe"}),
        &actor,
    );
    assert_eq!(unknown.status, 400);
    assert_eq!(json_of(&unknown)["code"], "parse_error");
    // 空档位请求 → invalid_state。
    let empty = fixture.post("/api/certs/modes", &serde_json::json!({}), &actor);
    assert_eq!(empty.status, 400);
    assert_eq!(json_of(&empty)["code"], "invalid_state");

    // 确认后执行：入站 off + restart_required = true。
    let off = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "off", "confirm": true}),
        &actor,
    );
    assert_eq!(off.status, 200, "{}", String::from_utf8_lossy(&off.body));
    assert_eq!(json_of(&off)["inbound"]["mode"], "off");
    assert_eq!(json_of(&off)["restart_required"], true);
    fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "builtin"}),
        &actor,
    );

    // CA：追加为空 → 写入一份证书 → 重置回 0；未知 kind 明确 invalid_state。
    let initial = fixture.get("/api/certs/ca?kind=extra", &actor);
    assert_eq!(initial.status, 200);
    assert_eq!(json_of(&initial)["cert_count"], 0);
    assert_no_private_key(&initial);
    let server_pem = whcode_app::cert::read_server_material(&fixture.paths())
        .expect("读取受管材料")
        .cert_pem;
    let written = fixture.post(
        "/api/certs/ca",
        &serde_json::json!({"kind": "extra", "pem": server_pem}),
        &actor,
    );
    assert_eq!(
        written.status,
        200,
        "{}",
        String::from_utf8_lossy(&written.body)
    );
    assert_no_private_key(&written);
    let extra = json_of(&fixture.get("/api/certs/ca?kind=extra", &actor));
    assert_eq!(extra["kind"], "extra");
    assert_eq!(extra["cert_count"], 1);
    assert_eq!(extra["modified"], false, "追加文件没有“已修改”判定");
    assert!(extra["sha256"].as_str().is_some_and(|sha| sha.len() == 64));
    assert!(
        extra["pem"]
            .as_str()
            .is_some_and(|pem| pem.contains("BEGIN CERTIFICATE")),
        "读面返回公开证书 PEM"
    );
    let reset = fixture.post(
        "/api/certs/ca/reset",
        &serde_json::json!({"kind": "extra"}),
        &actor,
    );
    assert_eq!(reset.status, 200);
    assert_eq!(
        json_of(&fixture.get("/api/certs/ca?kind=extra", &actor))["cert_count"],
        0
    );
    let bad_kind = fixture.get("/api/certs/ca?kind=bogus", &actor);
    assert_eq!(bad_kind.status, 400);
    assert_eq!(json_of(&bad_kind)["code"], "invalid_state");
    let missing_kind = fixture.get("/api/certs/ca", &actor);
    assert_eq!(missing_kind.status, 400);
}

/// 服务端材料：公开读面、匹配上传（切 external + 重启标记）、不匹配与未确认拒绝。
#[test]
fn cert_server_routes_publish_public_material_only() {
    let mut fixture = CertFixture::new("server", false);
    let actor = actor_with_all_capabilities("cert-admin");

    let initial = fixture.get("/api/certs/server", &actor);
    assert_eq!(initial.status, 200);
    let body = json_of(&initial);
    assert!(
        body["cert_pem"]
            .as_str()
            .is_some_and(|pem| pem.contains("BEGIN CERTIFICATE")),
        "读面返回公开证书 PEM"
    );
    assert_eq!(body["inbound"]["mode"], "builtin");
    assert_no_private_key(&initial);

    let material = whcode_app::cert::read_server_material(&fixture.paths()).expect("读取受管材料");

    // 未确认 → 400 invalid_state（上传外部私钥属降档）。
    let unconfirmed = fixture.post(
        "/api/certs/server",
        &serde_json::json!({
            "cert_pem": material.cert_pem,
            "key_pem": material.key_pem,
        }),
        &actor,
    );
    assert_eq!(unconfirmed.status, 400);
    assert!(
        json_of(&unconfirmed)["message"]
            .as_str()
            .unwrap_or("")
            .contains("confirm")
    );

    // 匹配材料（本工作区自身）+ 确认 → 200，档位切到 external 并标记重启。
    let uploaded = fixture.post(
        "/api/certs/server",
        &serde_json::json!({
            "cert_pem": material.cert_pem,
            "key_pem": material.key_pem,
            "confirm": true,
        }),
        &actor,
    );
    assert_eq!(
        uploaded.status,
        200,
        "{}",
        String::from_utf8_lossy(&uploaded.body)
    );
    assert_no_private_key(&uploaded);
    let body = json_of(&uploaded);
    assert_eq!(body["inbound"]["mode"], "external");
    assert_eq!(body["restart_required"], true);
    assert!(
        whcode_app::cert::load_settings(&fixture.paths())
            .expect("读取设置")
            .inbound
            == InboundMode::External,
        "上传成功后档位必须切换（不静默留在旧档位）"
    );

    // 不匹配：用另一工作区的证书 + 本工作区私钥 → parse_error，材料不变。
    let other = CertFixture::new("server-other", false);
    let other_material =
        whcode_app::cert::read_server_material(&other.paths()).expect("另一工作区材料");
    let before_cert = std::fs::read(fixture.paths().server_cert()).expect("读取当前证书");
    let mismatch = fixture.post(
        "/api/certs/server",
        &serde_json::json!({
            "cert_pem": other_material.cert_pem,
            "key_pem": material.key_pem,
            "confirm": true,
        }),
        &actor,
    );
    assert_eq!(mismatch.status, 400);
    assert!(
        json_of(&mismatch)["message"]
            .as_str()
            .unwrap_or("")
            .contains("不匹配")
    );
    assert_eq!(
        std::fs::read(fixture.paths().server_cert()).expect("读取"),
        before_cert,
        "不匹配不得改变材料"
    );

    // 重新生成自签：指纹变化、档位回 builtin、SAN 覆盖默认集合。
    let before_sha = json_of(&fixture.get("/api/certs", &actor))["inbound"]["sha256"].clone();
    let regenerated = fixture.post(
        "/api/certs/server/self-signed",
        &serde_json::json!({}),
        &actor,
    );
    assert_eq!(
        regenerated.status,
        200,
        "{}",
        String::from_utf8_lossy(&regenerated.body)
    );
    assert_no_private_key(&regenerated);
    let body = json_of(&regenerated);
    assert_ne!(
        body["inbound"]["sha256"], before_sha,
        "重新生成后指纹必须变化"
    );
    assert_eq!(body["inbound"]["mode"], "builtin");
    assert_eq!(body["restart_required"], true);
    let sans = body["inbound"]["sans"].as_array().expect("SAN 数组");
    for expected in ["localhost", "127.0.0.1", "::1"] {
        assert!(
            sans.iter().any(|value| value == expected),
            "SAN 必须覆盖 {expected}：{sans:?}"
        );
    }

    // 无材料：`cert_pem = null`（不是错误）。
    std::fs::remove_file(fixture.paths().server_cert()).expect("删除证书");
    std::fs::remove_file(fixture.paths().server_key()).expect("删除私钥");
    let missing = fixture.get("/api/certs/server", &actor);
    assert_eq!(missing.status, 200, "无证书不是错误");
    let body = json_of(&missing);
    assert!(body["cert_pem"].is_null());
    assert_eq!(body["inbound"]["cert_present"], false);
    assert_no_private_key(&missing);
}

/// 连通性校验：成功载荷 + 主机／端口校验 + 超时结构化错误。
#[test]
fn cert_verify_reports_probe_result_and_structured_errors() {
    let mut fixture = CertFixture::new("verify", false);
    let actor = actor_with_all_capabilities("cert-admin");

    let ok = fixture.post(
        "/api/certs/verify",
        &serde_json::json!({"host": "probe.local", "port": 8443}),
        &actor,
    );
    assert_eq!(ok.status, 200, "{}", String::from_utf8_lossy(&ok.body));
    let body = json_of(&ok);
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    assert_eq!(body["ok"], true);
    assert_eq!(body["host"], "probe.local");
    assert_eq!(body["port"], 8443);
    assert_eq!(body["subject"], "CN=probe.local");
    assert_eq!(body["tls_version"], "TLSv1_3");
    assert_no_private_key(&ok);

    // 缺省端口 443。
    let default_port = fixture.post(
        "/api/certs/verify",
        &serde_json::json!({"host": "probe.local"}),
        &actor,
    );
    assert_eq!(json_of(&default_port)["port"], 443);

    for (payload, expected) in [
        (
            serde_json::json!({"host": "https://probe.local"}),
            "不得包含",
        ),
        (serde_json::json!({"host": "user@probe.local"}), "不得包含"),
        (serde_json::json!({"host": "probe.local/path"}), "不得包含"),
        (
            serde_json::json!({"host": "probe.local", "port": 0}),
            "1..=65535",
        ),
        (
            serde_json::json!({"host": "probe.local", "port": 70000}),
            "1..=65535",
        ),
    ] {
        let response = fixture.post("/api/certs/verify", &payload, &actor);
        assert_eq!(response.status, 400, "{payload}");
        assert!(
            json_of(&response)["message"]
                .as_str()
                .unwrap_or("")
                .contains(expected),
            "{payload} → 响应消息须包含预期原因"
        );
    }

    // 探针失败：结构化错误信封（不返回 ok:true）。
    let mut failing = CertFixture::new("verify-timeout", true);
    let response = failing.post(
        "/api/certs/verify",
        &serde_json::json!({"host": "probe.local"}),
        &actor,
    );
    assert_eq!(response.status, 500);
    let body = json_of(&response);
    assert_eq!(body["code"], "timeout");
    assert_eq!(body["retryable"], true);
    assert!(body["ok"].is_null(), "错误信封不得携带 ok:true");
}

/// 重启标记：入站变更置位、根证书与读操作不置位，且置位后读面保持可见。
#[test]
fn restart_flag_tracks_inbound_changes_only() {
    let mut fixture = CertFixture::new("restart", false);
    let actor = actor_with_all_capabilities("cert-admin");
    assert_eq!(
        json_of(&fixture.get("/api/certs", &actor))["restart_required"],
        false
    );

    let server_pem = whcode_app::cert::read_server_material(&fixture.paths())
        .expect("读取受管材料")
        .cert_pem;
    let written = fixture.post(
        "/api/certs/ca",
        &serde_json::json!({"kind": "extra", "pem": server_pem}),
        &actor,
    );
    assert_eq!(written.status, 200);
    assert_eq!(
        json_of(&written)["restart_required"],
        false,
        "根证书变更不需要重启"
    );
    assert!(
        !fixture.restart_required.load(Ordering::Relaxed),
        "读操作与根证书写入不置位"
    );

    let off = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "off", "confirm": true}),
        &actor,
    );
    assert_eq!(json_of(&off)["restart_required"], true);
    assert!(fixture.restart_required.load(Ordering::Relaxed));
    assert_eq!(
        json_of(&fixture.get("/api/certs", &actor))["restart_required"],
        true,
        "置位后读面必须持续可见"
    );
}

/// 请求体上限：超出 `CERT_JSON_MAX_BYTES` 在解析前拒绝（不明文解析超限载荷）。
#[test]
fn cert_request_body_is_rejected_before_parsing() {
    let mut fixture = CertFixture::new("limit", false);
    let actor = actor_with_all_capabilities("cert-admin");
    let oversized = HttpRequest {
        method: Method::Post,
        path: "/api/certs/modes".to_string(),
        headers: vec![("origin".to_string(), "http://127.0.0.1".to_string())],
        body: vec![b'x'; whcode_domain::CERT_JSON_MAX_BYTES + 1],
    };
    let response = fixture.send(&oversized, &actor);
    assert_eq!(response.status, 400);
    let body = json_of(&response);
    assert_eq!(body["code"], "parse_error");
    assert!(
        body["message"].as_str().unwrap_or("").contains("上限"),
        "{body}"
    );
    // 上限内的空体按空对象处理（self-signed 只需可选 confirm）。
    let empty = HttpRequest {
        method: Method::Post,
        path: "/api/certs/server/self-signed".to_string(),
        headers: vec![("origin".to_string(), "http://127.0.0.1".to_string())],
        body: Vec::new(),
    };
    assert_eq!(fixture.send(&empty, &actor).status, 200);
}

/// 写审计：成功的证书变更写 `tls_config_change`，detail 不含 PEM 正文。
#[test]
fn cert_writes_are_audited_without_pem_bodies() {
    let mut fixture = CertFixture::new("audit", false);
    let actor = actor_with_all_capabilities("cert-admin");
    let off = fixture.post(
        "/api/certs/modes",
        &serde_json::json!({"inbound": "off", "confirm": true}),
        &actor,
    );
    assert_eq!(off.status, 200);
    let settings_rows: i64 = fixture
        .conn
        .query_row(
            "SELECT count(*) FROM audit WHERE action = 'tls_config_change' \
                 AND target = 'tls:settings'",
            [],
            |row| row.get(0),
        )
        .expect("统计审计");
    assert_eq!(
        settings_rows, 1,
        "档位变更必须写一条 tls_config_change 审计"
    );
    let (detail,): (String,) = fixture
        .conn
        .query_row(
            "SELECT CAST(detail_json AS VARCHAR) FROM audit WHERE target = 'tls:settings'",
            [],
            |row| Ok((row.get(0)?,)),
        )
        .expect("读取审计 detail");
    assert!(
        !detail.contains("PRIVATE KEY"),
        "审计正文不得含私钥：{detail}"
    );
    assert!(!detail.contains("BEGIN CERTIFICATE"), "审计不得含 PEM 正文");
    assert!(
        detail.contains("inbound") && detail.contains("off"),
        "审计须含档位变化：{detail}"
    );
}

#[cfg(test)]
mod routes;
