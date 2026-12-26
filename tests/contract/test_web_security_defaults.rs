//! Web 安全默认值契约测试（T095、V-110、FR-606）：
//! 默认仅回环绑定；对外监听必须显式开启认证与 Origin 检查，否则拒绝启动；
//! token 不经 URL query；三端（含 Web）权限与错误信封同源（FR-604/602）。

use duckdb::Connection;
use whcode_web::api::{Method, handle_request, parse_request};
use whcode_web::bind::{BindConfig, bind, is_loopback};
use whcode_web::security::{check_auth, check_origin, token_in_query};

fn request(
    method: Method,
    path: &str,
    headers: Vec<(String, String)>,
) -> whcode_web::api::HttpRequest {
    whcode_web::api::HttpRequest {
        method,
        path: path.to_string(),
        headers,
        body: Vec::new(),
    }
}

/// V-110：默认仅回环绑定；对外监听未开认证/Origin → 拒绝启动（FR-606）。
#[test]
fn v110_default_loopback_and_external_requires_auth() {
    assert!(is_loopback(whcode_web::bind::DEFAULT_BIND));
    let listener = bind(&BindConfig::loopback()).expect("默认回环绑定合法");
    assert!(listener.local_addr().expect("地址").ip().is_loopback());

    let external = BindConfig {
        addr: "10.0.0.9:0".to_string(),
        auth_enabled: false,
        origin_check_enabled: false,
    };
    let err = bind(&external).expect_err("V-110：对外监听未开认证必须拒绝启动");
    assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    assert!(!err.retryable);
    assert!(
        err.to_string().contains("FR-606"),
        "错误须援引 FR-606：{err}"
    );
}

/// token 不经 URL query（§10.2）。
#[test]
fn token_never_passes_through_url_query() {
    assert!(token_in_query("/api/status?token=sekret", "sekret"));
    assert!(!token_in_query("/api/status", "sekret"));
    assert!(!token_in_query("/api/status?session=S-1", "sekret"));
    // 正确方式：Authorization 头（恒定时间比较）。
    assert_eq!(
        check_auth(true, Some("sekret"), Some("Bearer sekret")),
        Ok(()),
        "匹配的 Bearer token 必须放行"
    );
    let err =
        check_auth(true, Some("sekret"), Some("Bearer wrong")).expect_err("错误 token 必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);
    assert!(!err.retryable, "token 不匹配不可重试");
    assert!(err.message.contains("token 不匹配"), "{err}");
}

/// Origin 必须命中允许集（§10.2）；回环默认放行。
///
/// 2026-10-22 修订（ADR-022/ADR-023）：命中按 scheme + host（端口不参与——浏览器
/// 携带实际端口）；**缺失 Origin 两种模式均放行**（同源 GET 与 CLI 客户端不带
/// Origin；认证模式由 Bearer token 阻断跨站）。威胁模型不变：非回环 host 一律拒绝。
///
/// 2026-10-25 修订（ADR-022、ADR-040 决策 3）：调用方传入**非空**允许集时始终生效
/// （与认证无关）——TLS 档位注入的 `https://…` 允许集必须被接受。
#[test]
fn origin_checks_apply() {
    // 回环来源：任意端口命中；真实浏览器 Origin 形如 http://127.0.0.1:<port>。
    assert_eq!(check_origin(&[], Some("http://127.0.0.1")), Ok(()));
    assert_eq!(check_origin(&[], Some("http://127.0.0.1:8737")), Ok(()));
    assert_eq!(check_origin(&[], Some("http://localhost:3000")), Ok(()));
    // 非回环来源：一律拒绝（含相似前缀与任意端口），且必须是 permission_denied。
    for origin in ["http://evil.example", "http://127.0.0.1.evil.example"] {
        let err = check_origin(&[], Some(origin)).expect_err("非回环来源必须拒绝");
        assert_eq!(
            err.code,
            whcode_domain::ErrorCode::PermissionDenied,
            "{origin}"
        );
        assert!(!err.retryable, "{origin}");
        assert!(err.message.contains("不在允许集"), "{err}");
    }
    // TLS 档位的 https 允许集：同源 https 放行、明文 http 拒绝（scheme 参与判定）。
    assert_eq!(
        check_origin(&["https://127.0.0.1:8443"], Some("https://127.0.0.1:8443")),
        Ok(())
    );
    let err = check_origin(&["https://127.0.0.1:8443"], Some("http://127.0.0.1:8443"))
        .expect_err("scheme 不符必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);
    // 缺失 Origin：均放行（ADR-022）；跨站由 Bearer 阻断。
    assert_eq!(
        check_origin(&[], None),
        Ok(()),
        "回环模式缺 Origin 放行（ADR-022）"
    );
    assert_eq!(
        check_origin(&whcode_web::security::ALLOWED_ORIGINS, None),
        Ok(()),
        "认证模式缺 Origin 放行（ADR-023）；跨站由 Bearer 阻断"
    );
}

/// 三端（含 Web）权限与错误信封同源（FR-604/602）：Web API 的错误对象
/// 与 CUI 信封同一结构（schema_version + 四字段）。
#[test]
fn web_error_envelope_matches_cui() {
    let mut conn = Connection::open_in_memory().expect("内存库");
    conn.execute_batch(concat!(
        include_str!("../../crates/whcode-store/migrations/0001_initial.sql"),
        include_str!("../../crates/whcode-store/migrations/0002_event_trace_indexes.sql"),
        include_str!("../../crates/whcode-store/migrations/0003_query_indexes.sql"),
        include_str!("../../crates/whcode-store/migrations/0004_session_id_sequence.sql"),
        include_str!("../../crates/whcode-store/migrations/0005_session_stage.sql"),
        include_str!("../../crates/whcode-store/migrations/0006_events_variant.sql"),
        include_str!("../../crates/whcode-store/migrations/0007_json_variant.sql"),
        include_str!("../../crates/whcode-store/migrations/0008_usage_anchor.sql"),
        include_str!("../../crates/whcode-store/migrations/0009_approval_rules.sql"),
        include_str!("../../crates/whcode-store/migrations/0010_session_fork.sql"),
        include_str!("../../crates/whcode-store/migrations/0011_file_preimages.sql"),
        include_str!("../../crates/whcode-store/migrations/0012_findings.sql"),
        include_str!("../../crates/whcode-store/migrations/0013_webhook_deliveries.sql"),
        include_str!("../../crates/whcode-store/migrations/0014_learning_capture.sql"),
        include_str!("../../crates/whcode-store/migrations/0015_coherence_runs.sql"),
        include_str!("../../crates/whcode-store/migrations/0016_messages_tool_linkage.sql"),
        include_str!("../../crates/whcode-store/migrations/0019_sessions_pinned.sql"),
        include_str!("../../crates/whcode-store/migrations/0020_sessions_read_cursor.sql"),
        include_str!("../../crates/whcode-store/migrations/0021_session_drafts.sql"),
        include_str!("../../crates/whcode-store/migrations/0022_gui_layout.sql"),
        // v26（T466／FR-836）：sessions.cwd；读取列包含该列，夹具必须同构。
        include_str!("../../crates/whcode-store/migrations/0026_session_cwd.sql"),
        // v27（z.A.001／FR-810）：events.client_id；同上，读取列包含该列。
        include_str!("../../crates/whcode-store/migrations/0027_events_client_id.sql"),
        // v50（z.A.005／FR-810）：Prompt Snapshot 表（删除会话路径要经过它）。
        include_str!("../../crates/whcode-store/migrations/0050_session_prompt_snapshot.sql"),
        // v51（z.A.001／FR-810）：sessions.parent_session_id；会话查询读该列，夹具必须同构。
        include_str!("../../crates/whcode-store/migrations/0051_session_parent.sql"),
        // v52（z.E.023／FR-816）：usage_anchor.cache_hit 列；会话用量读取须同构。
        include_str!("../../crates/whcode-store/migrations/0052_usage_anchor_cache.sql"),
        // v53（REC-006／005）：用量三事实视图；夹具版本须与真实 schema 连续。
        include_str!("../../crates/whcode-store/migrations/0053_usage_facts.sql"),
    ))
    .expect("迁移");
    let actor = whcode_app::actor_with_all_capabilities("tester");

    // 认证启用 + 缺 Authorization → 403 + permission_denied（与 CUI 同源错误码）。
    let response = handle_request(
        &mut conn,
        true,
        Some("tok"),
        &whcode_web::security::ALLOWED_ORIGINS,
        &request(Method::Get, "/api/sessions", vec![]),
        &actor,
    );
    assert_eq!(response.status, 403);
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(body["schema_version"], whcode_domain::SCHEMA_VERSION);
    for field in ["code", "message", "retryable", "details"] {
        assert!(
            body.get(field).is_some(),
            "错误对象必须含 {field}（FR-602）"
        );
    }
    assert_eq!(body["code"], "permission_denied");

    // CUI 错误信封同源对比。
    let cui_error =
        whcode_cui::output::error_envelope(&whcode_domain::WhError::permission_denied("x"));
    let cui_value = serde_json::to_value(&cui_error).expect("序列化");
    assert_eq!(cui_value["code"], body["code"], "三端错误码同源（FR-604）");
}

/// 请求体有界（§10.2）。
#[test]
fn request_bodies_are_bounded() {
    // 头部合法、声明超限 Content-Length：必须因请求体上限被拒（invalid_state），
    // 而不是因为缺头部终止符被解析错误顺手拒绝。
    let declared = whcode_web::security::MAX_MESSAGE_BYTES + 1;
    let mut oversized =
        format!("POST /api/sessions HTTP/1.1\r\nContent-Length: {declared}\r\n\r\n").into_bytes();
    oversized.resize(oversized.len() + declared, 0);
    let err = parse_request(&oversized).expect_err("超限请求体必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    assert!(err.message.contains("超过上限"), "{err}");
    let bounded = parse_request(b"GET /api/sessions HTTP/1.1\r\n\r\n").expect("有界请求可解析");
    assert_eq!(bounded.method, Method::Get);
}
