//! Web 路由行为测试（从 `api.rs` 的 `mod tests` 拆出，SA-002）。
//!
//! 覆盖：对话尾部与投影重同步、用量、请求体 `commandId` 与幂等台账、目标路由、
//! `HttpRequest` 调试脱敏。共享 `mod tests` 的夹具（`migrated`／`method_with_json` 等）。

use super::*;

/// T251：对话尾部路由——缺参数显式报错；未知会话 `not_found`（JSON 信封与
/// CUI 同源，不把不存在的会话伪装成“正确的空”）。
#[test]
fn chat_tail_route_rejects_missing_and_unknown_session() {
    let mut conn = migrated();
    let call = |conn: &mut Connection, path: &str| {
        handle_request(
            conn,
            false,
            None,
            &[],
            &HttpRequest {
                method: Method::Get,
                path: path.to_string(),
                headers: Vec::new(),
                body: Vec::new(),
            },
            &actor_with_all_capabilities("t251"),
        )
    };
    let missing = call(&mut conn, "/api/chat/tail");
    assert_eq!(missing.status, 400, "缺 session 参数必须显式报错");
    let unknown = call(&mut conn, "/api/chat/tail?session=S-NOPE");
    assert_eq!(unknown.status, 404, "未知会话必须 not_found");
    let body = String::from_utf8(unknown.body).expect("UTF-8 信封");
    assert!(body.contains("not_found"), "信封错误码必须可见：{body}");
    let projection_missing = call(&mut conn, "/api/chat/projection");
    assert_eq!(
        projection_missing.status, 400,
        "投影缺 session 必须显式报错"
    );
    let projection_unknown = call(&mut conn, "/api/chat/projection?session=S-NOPE");
    assert_eq!(projection_unknown.status, 404, "投影未知会话必须 not_found");
}

/// T439／FR-810：重同步端点——缺 base／epoch 不同／base 超前回快照（带原因码），
/// 同水位回空 resume；缺参数与未知会话保持既有显式错误。
#[test]
fn usage_endpoint_returns_totals_and_turns() {
    fn seed(conn: &Connection, seq: i64, session: &str, kind: &str, payload: &str, ts: i64) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, kind, payload_json, ts,
                                 persistence_level)
             VALUES (?, ?, ?, ?, CAST(? AS JSON)::VARIANT, make_timestamp(?), 'redacted')",
            duckdb::params![seq, format!("EV-{seq}"), session, kind, payload, ts],
        )
        .expect("插入事件");
    }

    let mut conn = migrated();
    let actor = actor_with_all_capabilities("rec006-usage");
    let create = handle_request(
        &mut conn,
        false,
        None,
        &[],
        &method_with_json(
            Method::Post,
            "/api/sessions/new",
            &serde_json::json!({ "title": "用量会话" }),
        ),
        &actor,
    );
    assert_eq!(create.status, 201);
    let created: serde_json::Value = serde_json::from_slice(&create.body).expect("会话 JSON 信封");
    let session = created["session"]["id"]
        .as_str()
        .expect("会话 ID")
        .to_string();

    seed(
        &conn,
        1,
        &session,
        "TurnStarted",
        r#"{"kind":"TurnStarted","turn_id":"T-1"}"#,
        1_000,
    );
    seed(
        &conn,
        2,
        &session,
        "RequestStarted",
        r#"{"kind":"RequestStarted","turn_id":"T-1","request_id":"R-1","iteration":1}"#,
        2_000,
    );
    seed(
        &conn,
        3,
        &session,
        "RequestCompleted",
        r#"{"kind":"RequestCompleted","turn_id":"T-1","request_id":"R-1","iteration":1,"usage":{"prompt_tokens":7,"completion_tokens":3}}"#,
        3_000,
    );
    seed(
        &conn,
        4,
        &session,
        "TurnFinished",
        r#"{"kind":"TurnFinished","turn_id":"T-1","termination_reason":"model_finished","iterations":1}"#,
        4_000,
    );

    let response = handle_request(
        &mut conn,
        false,
        None,
        &[],
        &HttpRequest {
            method: Method::Get,
            path: format!("/api/usage?session={session}"),
            headers: Vec::new(),
            body: Vec::new(),
        },
        &actor,
    );
    assert_eq!(response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("用量 JSON");
    assert_eq!(body["totals"]["turns"], 1);
    assert_eq!(body["totals"]["model_requests"], 1);
    assert_eq!(body["totals"]["input_tokens"], 7);
    assert_eq!(body["totals"]["output_tokens"], 3);
    assert_eq!(body["turns"][0]["turn_id"], "T-1");
    assert_eq!(body["turns"][0]["status"], "completed");

    // 缺 session 参数：显式错误，不得以零报告冒充。
    let missing = handle_request(
        &mut conn,
        false,
        None,
        &[],
        &HttpRequest {
            method: Method::Get,
            path: "/api/usage".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        },
        &actor,
    );
    assert_ne!(missing.status, 200, "缺 session 参数必须报错");
}

#[test]
fn projection_resync_returns_snapshot_or_resume_by_base() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("t439-resync");
    let create = handle_request(
        &mut conn,
        false,
        None,
        &[],
        &method_with_json(
            Method::Post,
            "/api/sessions/new",
            &serde_json::json!({ "title": "重同步会话" }),
        ),
        &actor,
    );
    assert_eq!(create.status, 201);
    let created: serde_json::Value = serde_json::from_slice(&create.body).expect("会话 JSON 信封");
    let session = created["session"]["id"]
        .as_str()
        .expect("会话 ID")
        .to_string();

    let call = |conn: &mut Connection, path: &str| {
        handle_request(
            conn,
            false,
            None,
            &[],
            &HttpRequest {
                method: Method::Get,
                path: path.to_string(),
                headers: Vec::new(),
                body: Vec::new(),
            },
            &actor_with_all_capabilities("t439-resync"),
        )
    };
    let snapshot = call(
        &mut conn,
        &format!("/api/chat/projection?session={session}"),
    );
    assert_eq!(snapshot.status, 200);
    let snapshot: serde_json::Value = serde_json::from_slice(&snapshot.body).expect("投影 JSON");
    let epoch = snapshot["epoch"].as_str().expect("epoch").to_string();
    let seq = snapshot["seq"].as_u64().expect("seq");
    assert!(!epoch.is_empty());

    // 同水位：空 resume（不需要传快照）。
    let resume = call(
        &mut conn,
        &format!("/api/chat/projection/resync?session={session}&epoch={epoch}&seq={seq}"),
    );
    assert_eq!(resume.status, 200);
    let resume: serde_json::Value = serde_json::from_slice(&resume.body).expect("resync JSON");
    assert_eq!(resume["mode"], "resume");
    assert_eq!(resume["deltas"].as_array().map(Vec::len), Some(0));

    // 无 base：快照 + no_base。
    let no_base = call(
        &mut conn,
        &format!("/api/chat/projection/resync?session={session}"),
    );
    let no_base: serde_json::Value = serde_json::from_slice(&no_base.body).expect("resync JSON");
    assert_eq!(no_base["mode"], "snapshot");
    assert_eq!(no_base["reason"], "no_base");
    assert!(no_base["snapshot"]["rows"].is_array());

    // epoch 不同：快照 + epoch_mismatch。
    let other_epoch = call(
        &mut conn,
        &format!("/api/chat/projection/resync?session={session}&epoch=ep-other&seq=0"),
    );
    let other_epoch: serde_json::Value =
        serde_json::from_slice(&other_epoch.body).expect("resync JSON");
    assert_eq!(other_epoch["reason"], "epoch_mismatch");

    // base 超前：不信任客户端水位，回快照。
    let ahead = call(
        &mut conn,
        &format!(
            "/api/chat/projection/resync?session={session}&epoch={epoch}&seq={}",
            seq + 1
        ),
    );
    let ahead: serde_json::Value = serde_json::from_slice(&ahead.body).expect("resync JSON");
    assert_eq!(ahead["mode"], "snapshot");
    assert_eq!(ahead["reason"], "base_ahead");

    // 非法 seq：显式 parse_error，不当作 0 处理。
    let invalid = call(
        &mut conn,
        &format!("/api/chat/projection/resync?session={session}&epoch={epoch}&seq=abc"),
    );
    assert_eq!(invalid.status, 400);
}

/// T439／FR-810：请求体 `commandId` 提取——缺字段非 JSON 为 `None`；非法值显式报错。
#[test]
fn command_id_extraction_is_explicit() {
    assert_eq!(request_command_id(b"").expect("空体"), None);
    assert_eq!(
        request_command_id(br#"{"title":"x"}"#).expect("无 commandId"),
        None
    );
    assert_eq!(
        request_command_id(br#"{"title":"x","commandId":"cmd-1"}"#).expect("合法"),
        Some("cmd-1".to_string())
    );
    let err = request_command_id(br#"{"commandId":3}"#).expect_err("非字符串必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
    let err = request_command_id(br#"{"commandId":"a b"}"#).expect_err("空白必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
}

/// T439／FR-810：幂等响应台账——只记 2xx（调用方判定）、同 ID 覆盖、容量有界。
#[test]
fn command_ledger_is_bounded_and_replays() {
    let mut ledger = CommandLedger::new();
    assert!(ledger.is_empty());
    ledger.record(
        "cmd-1",
        HttpResponse::json(201, &serde_json::json!({"n": 1})),
    );
    let cached = ledger.get("cmd-1").expect("命中");
    assert_eq!(cached.status, 201);
    // 同 ID 覆盖为最新响应。
    ledger.record(
        "cmd-2",
        HttpResponse::json(200, &serde_json::json!({"n": 2})),
    );
    ledger.record(
        "cmd-1",
        HttpResponse::json(200, &serde_json::json!({"n": 3})),
    );
    assert_eq!(ledger.get("cmd-1").map(|r| r.status), Some(200));
    for index in 0..(MAX_COMMAND_RESPONSES + 5) {
        ledger.record(
            &format!("cmd-extra-{index}"),
            HttpResponse::json(200, &serde_json::json!({})),
        );
    }
    assert!(ledger.len() <= MAX_COMMAND_RESPONSES, "台账必须有界");
    assert!(ledger.get("cmd-1").is_none(), "最旧记录被淘汰");
}

/// 有界性（NFR-215）：超单条上限不记账；总量超预算淘汰最旧。
#[test]
fn command_ledger_bounds_cached_bytes() {
    let mut ledger = CommandLedger::new();
    ledger.record(
        "too-big",
        HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: vec![0u8; MAX_COMMAND_RESPONSE_BYTES + 1],
        },
    );
    assert!(ledger.get("too-big").is_none(), "超单条上限不记账");

    for index in 0..(MAX_COMMAND_RESPONSE_TOTAL_BYTES / MAX_COMMAND_RESPONSE_BYTES + 2) {
        ledger.record(
            &format!("cmd-bytes-{index}"),
            HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: vec![0u8; MAX_COMMAND_RESPONSE_BYTES],
            },
        );
    }
    assert!(
        ledger.cached_bytes() <= MAX_COMMAND_RESPONSE_TOTAL_BYTES,
        "缓存字节必须有界"
    );
}

/// T447／FR-818：`GET/POST /api/goal` 读、设置／替换、恢复；未知 action、缺
/// session／text 显式拒绝；从未设置时 `goal` 为 null（正确的空）。
#[test]
fn goal_routes_set_read_resume_and_reject_bad_input() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("tester");
    let session = whcode_app::new_session(
        &conn,
        &whcode_app::DefaultPolicy,
        &actor,
        whcode_app::NewSession {
            title: "目标会话".to_string(),
            model: None,
            cwd: None,
        },
        1_700_000_000_000,
    )
    .expect("会话")
    .id;
    let call = |conn: &mut Connection, request: &HttpRequest| {
        handle_request(
            conn,
            false,
            None,
            &security::ALLOWED_ORIGINS,
            request,
            &actor,
        )
    };

    let response = call(
        &mut conn,
        &request(Method::Get, &format!("/api/goal?session={session}"), false),
    );
    assert_eq!(response.status, 200);
    let body = json_of(&response);
    assert!(body["goal"].is_null(), "从未设置必须是正确的空");

    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({ "session": session, "text": "完成 G4" }),
        ),
    );
    assert_eq!(response.status, 200);
    let body = json_of(&response);
    assert_eq!(body["goal"]["text"], "完成 G4");
    assert_eq!(body["goal"]["status"], "active");

    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({ "session": session, "action": "resume" }),
        ),
    );
    assert_eq!(response.status, 200, "恢复既有目标");

    // 随目标设验证命令 / 单独设改 / 立即验证在未注入 shell 治理时显式拒绝。
    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({
                "session": session,
                "text": "完成 G4",
                "verify": "cargo test"
            }),
        ),
    );
    assert_eq!(response.status, 200);
    let body = json_of(&response);
    assert_eq!(body["goal"]["verify"], "cargo test");

    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({
                "session": session,
                "action": "verify-command",
                "command": "cargo test --all"
            }),
        ),
    );
    assert_eq!(response.status, 200);
    let body = json_of(&response);
    assert_eq!(body["goal"]["verify"], "cargo test --all");
    assert_eq!(body["goal"]["text"], "完成 G4", "改命令不改目标文本");

    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({ "session": session, "action": "verify" }),
        ),
    );
    assert_eq!(response.status, 400, "未启用 shell 治理时验证不可用");
    assert!(
        json_of(&response)["message"]
            .as_str()
            .is_some_and(|message| message.contains("验证不可用")),
        "错误须可操作"
    );

    // 未知 action、缺 session、缺 text 都显式拒绝。
    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({ "session": session, "action": "pause" }),
        ),
    );
    assert_eq!(response.status, 400);
    let response = call(&mut conn, &request(Method::Get, "/api/goal", false));
    assert_eq!(response.status, 400);
    let response = call(
        &mut conn,
        &method_with_json(
            Method::Post,
            "/api/goal",
            &serde_json::json!({ "session": session }),
        ),
    );
    assert_eq!(response.status, 400);
}

/// 安全审计 2026-12-20：Debug 不得输出头值与请求体（可能含凭据）。
#[test]
fn http_request_debug_omits_header_values_and_body() {
    let request = HttpRequest {
        method: Method::Post,
        path: "/api/x".to_string(),
        headers: vec![
            (
                "authorization".to_string(),
                "Bearer secret-value".to_string(),
            ),
            ("content-type".to_string(), "application/json".to_string()),
        ],
        body: b"secret-body".to_vec(),
    };
    let debug = format!("{request:?}");
    assert!(debug.contains("authorization"), "头名可保留：{debug}");
    assert!(!debug.contains("secret-value"), "头值不得输出：{debug}");
    assert!(!debug.contains("secret-body"), "请求体不得输出：{debug}");
    assert!(debug.contains("body_len"), "{debug}");
}
