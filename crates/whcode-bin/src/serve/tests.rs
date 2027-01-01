//! serve 模块单元测试（006 SA-002 从 `serve.rs` 的 `mod tests` 迁出；嵌套 `tests_tail` 保持原路径）。

use std::io::{ErrorKind, Read};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use duckdb::{Connection, params};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use whcode_web::ws::accept_key;

use super::automation::*;
use super::event_loop::*;
use super::inbound_tls::*;
use super::panels::*;
use super::pump::*;
use super::routes::*;
use super::serve_security::*;
use super::ssh::*;
use super::state::*;
use super::ws_frames::*;
use super::*;
use crate::tls;
use crate::workspace::WORKSPACE_DB_FILE;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use whcode_app::cert::{CertPaths, load_settings};
use whcode_app::{Actor, actor_with_all_capabilities};
use whcode_domain::{ErrorCode, InboundMode, SCHEMA_VERSION};
use whcode_llm::StubProvider;
use whcode_store::apply_migrations;
use whcode_web::api;

mod tests_tail;
use tests_tail::*;

/// 测试用已接线安全上下文：`registry` 非 `None` 才会走 turn 拦截路径。
fn wired_security(auth_enabled: bool, token: Option<&str>) -> ServeSecurity {
    let profile: whcode_llm::http::profile::ProviderProfile = serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
            "model":"test-model","auth":{"type":"none"}}"#,
    )
    .expect("剖面");
    ServeSecurity {
        auth_enabled,
        token: token.map(str::to_string),
        llm: Arc::new(crate::llm_provider::ServeLlm {
            registry: Some(
                whcode_app::llm::ProviderRegistry::from_profiles(vec![profile]).expect("注册表"),
            ),
            registry_error: None,
            factory: Arc::new(crate::llm_provider::LocalProviderFactory::default()),
            cancel_dir: whcode_app::llm::cancel_dir_from_env(),
            shell: None,
            lsp: None,
            subagents: true,
            mcp_cache: Arc::new(whcode_mcp::ToolCatalogCache::new()),
        }),
        ..ServeSecurity::loopback()
    }
}

/// 测试用 turn 槽位：每个用例一份，避免用例间共享计数。
fn turn_slots() -> Arc<std::sync::atomic::AtomicUsize> {
    Arc::new(std::sync::atomic::AtomicUsize::new(0))
}

/// 测试用 turn 工作线程连接槽（ADR-058）：未接线路径不会 spawn 工作线程，
/// 此处仅为满足 respond 签名；独立内存库避免与用例连接纠缠。
fn dummy_turn_conn() -> Arc<Mutex<Connection>> {
    Arc::new(Mutex::new(Connection::open_in_memory().expect("内存库")))
}

fn migrated_memory_conn() -> Connection {
    let conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    conn
}

fn raw_request(request: &str) -> Vec<u8> {
    request.as_bytes().to_vec()
}

#[test]
fn parse_accepts_ssh_mode_with_bind() {
    let ssh: [String; 3] = ["--ssh".into(), "--bind".into(), "127.0.0.1:2222".into()];
    let cli = ServeCli::parse(&ssh).expect("解析");
    assert!(cli.ssh);
    assert!(!cli.web);
    assert_eq!(cli.bind.as_deref(), Some("127.0.0.1:2222"));
}

/// `serve --ssh` 装配链（fail closed）：工作区没有授权公钥清单时必须报错且错误可操作，
/// 不得静默回退为“无授权”或“全授权”（T096、ADR-030）。
#[test]
fn ssh_assembly_fails_closed_without_authorized_keys() {
    use crate::config::Config;
    let dir = whcode_platform::testing::temp_dir_path("whcode-serve-ssh").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let dir_checked = dir.display().to_string();
    if dir_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_checked);
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时工作区");
    let config = Config::for_workspace(&dir);
    let outcome = serve_ssh(&dir, &config, None);
    let _cleanup = std::fs::remove_dir_all(&dir);
    let err = outcome.expect_err("缺授权清单必须失败");
    assert!(
        err.message.contains("authorized_keys"),
        "错误必须指明缺什么、怎么补：{err}"
    );
}

#[test]
fn parse_requires_exactly_one_mode() {
    let web: [String; 1] = ["--web".into()];
    assert!(ServeCli::parse(&web).expect("解析").web);
    let both: [String; 2] = ["--web".into(), "--ssh".into()];
    let err = ServeCli::parse(&both).expect_err("--web 与 --ssh 只能选其一");
    assert_eq!(err.code, ErrorCode::InvalidState);
    let none: [String; 0] = [];
    assert!(ServeCli::parse(&none).is_err(), "缺模式必须报错");
    let unknown: [String; 1] = ["--port".into()];
    let err = ServeCli::parse(&unknown).expect_err("未知参数必须报错");
    assert!(err.message.contains("--web"), "错误须列出可用参数：{err}");
    // 带值参数解析。
    let with_bind: [String; 2] = ["--web".into(), "--bind".into()];
    assert!(ServeCli::parse(&with_bind).is_err(), "--bind 缺值必须报错");
    // --token-file：缺值报错；有值时解析为路径（ADR-023）。
    let with_token: [String; 2] = ["--web".into(), "--token-file".into()];
    assert!(
        ServeCli::parse(&with_token).is_err(),
        "--token-file 缺值必须报错"
    );
    let token_file: [String; 3] = [
        "--web".into(),
        "--token-file".into(),
        "C:/tmp/token.txt".into(),
    ];
    assert_eq!(
        ServeCli::parse(&token_file).expect("解析").token_file,
        Some(std::path::PathBuf::from("C:/tmp/token.txt"))
    );
}

/// 装配路由：静态资产、API（ADR-022 Origin 语义）、写命令、404 与 WS 握手。
#[test]
fn assembled_routes_serve_static_api_and_ws_handshake() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let security = ServeSecurity::loopback();
    let mut send = |request: &str| {
        respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request(request),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        )
    };

    // 静态资产（GET）。
    let reply = send("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
    assert_eq!(reply.response.status, 200);
    assert_eq!(
        reply.response.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert!(String::from_utf8_lossy(&reply.response.body).contains("WHCode"));
    let reply = send("GET /app.js HTTP/1.1\r\n\r\n");
    assert!(
        reply
            .response
            .header("content-type")
            .is_some_and(|value| value.starts_with("text/javascript"))
    );
    // 带查询串的首页（`/?session=`）必须命中静态路由（回归：曾落 404）。
    let reply = send("GET /?session=S-DEMO-1 HTTP/1.1\r\n\r\n");
    assert_eq!(reply.response.status, 200);
    assert!(String::from_utf8_lossy(&reply.response.body).contains("WHCode"));

    // POST 不属于静态路由 → 404。
    let reply = send("POST / HTTP/1.1\r\n\r\n");
    assert_eq!(reply.response.status, 404);

    // API：回环模式缺 Origin 放行（ADR-022）；数据为空数组（正确的空）。
    let reply = send("GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
    assert_eq!(reply.response.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
    assert_eq!(body["schema_version"], SCHEMA_VERSION);
    assert_eq!(body["sessions"], serde_json::json!([]));

    // 写命令（FR-609）：POST + JSON 体 → 201 创建；随后列表可见。
    let payload = r#"{"title":"装配根写命令"}"#;
    let reply = send(&format!(
        "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
         content-length: {}\r\n\r\n{payload}",
        payload.len()
    ));
    assert_eq!(reply.response.status, 201);
    let body: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
    assert_eq!(body["session"]["title"], "装配根写命令");

    // API：非回环 Origin 拒绝（威胁模型不变）。
    let reply = send("GET /api/sessions HTTP/1.1\r\norigin: http://evil.example\r\n\r\n");
    assert_eq!(reply.response.status, 403);

    // WS：缺 Sec-WebSocket-Key → 400；有 key → 101 + 升级标记（订阅复用）。
    let reply = send("GET /ws HTTP/1.1\r\n\r\n");
    assert_eq!(reply.response.status, 400);
    let reply = send("GET /ws HTTP/1.1\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n");
    assert_eq!(reply.response.status, 101);
    assert!(
        reply.ws_upgrade,
        "握手成功必须标记升级（连接保持进入订阅复用，不再立即关闭）"
    );

    // 未知 API 路径 → 404。
    let reply = send("GET /api/nope HTTP/1.1\r\n\r\n");
    assert_eq!(reply.response.status, 404);
}

/// 无 JS 兜底（Check 229）：首页由服务端直出会话快照，标题必须转义。
#[test]
fn index_page_renders_readonly_snapshot_server_side() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let security = ServeSecurity::loopback();
    let payload = r#"{"title":"<script>alert(1)</script> 只读标题"}"#;
    let create = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{payload}",
            payload.len()
        )),
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(
        create.response.status,
        201,
        "{}",
        String::from_utf8_lossy(&create.response.body)
    );

    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(reply.response.status, 200);
    let body = String::from_utf8_lossy(&reply.response.body).into_owned();
    assert!(body.contains("<noscript>"), "无 JS 时必须有只读快照");
    assert!(body.contains("只读快照"), "快照必须有可读标题");
    assert!(
        body.contains("&lt;script&gt;alert(1)&lt;/script&gt; 只读标题"),
        "数据库文本必须经 HTML 转义"
    );
    assert!(
        !body.contains("<script>alert(1)</script>"),
        "不得把会话标题原样注入 HTML"
    );
}

/// ADR-120 §7：Web 会话创建路由成功后自动触发 `session_start`——已信任 Hook 受限执行
/// 并写执行审计（可归因）；证明 web 路由层接线（`workspace_root` 经装配根注入）。
#[test]
fn web_session_new_route_dispatches_trusted_session_start_hook() {
    let workspace =
        whcode_platform::testing::temp_dir_path("whcode-serve-hook").expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
    std::fs::write(
        workspace.join(".whcode").join("hooks.json"),
        r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
    )
    .expect("写配置");

    // 文件库：授权清单按工作区路径定位（ADR-135），Hook 分派线程与测试线程共享同一来源。
    let mut conn = Connection::open(workspace.join("whcode.duckdb")).expect("打开库");
    whcode_store::apply_migrations(&conn).expect("迁移");
    // 写持久信任（指纹匹配），使 session_start Hook 进入 ready。
    let registry = whcode_app::hooks::load_workspace_hooks(&workspace).expect("加载");
    let fingerprint = registry.hooks()[0].fingerprint();
    whcode_app::workspace_auth::WorkspaceAuthStore::for_connection(&conn)
        .expect("授权句柄")
        .update(|auth| {
            auth.hook_trust
                .push(whcode_app::workspace_auth::HookTrustEntry {
                    hook_id: "notify".to_string(),
                    fingerprint,
                });
        })
        .expect("写信任");

    let actor = actor_with_all_capabilities("tester");
    let payload = r#"{"title":"web 会话"}"#;
    let create = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{payload}",
            payload.len()
        )),
        &actor,
        &ServeSecurity::loopback(),
        Some(&workspace),
        &turn_slots(),
        None,
    );
    assert_eq!(
        create.response.status,
        201,
        "{}",
        String::from_utf8_lossy(&create.response.body)
    );

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE target = 'hook:notify' AND id LIKE 'A-hook-run-%'",
            [],
            |row| row.get(0),
        )
        .expect("查询审计");
    assert_eq!(count, 1, "web 会话创建应触发 session_start 并写执行审计");
    let _cleanup = std::fs::remove_dir_all(&workspace);
}

/// 认证边界（ADR-022）：启用认证时首页不注入业务数据（浏览器导航无法带 Bearer 头）。
#[test]
fn index_page_withholds_snapshot_when_auth_enabled() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let payload = r#"{"title":"认证模式秘密标题"}"#;
    let create = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{payload}",
            payload.len()
        )),
        &actor,
        &ServeSecurity::loopback(),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(create.response.status, 201);

    let authenticated = ServeSecurity {
        auth_enabled: true,
        token: Some("secret-token".to_string()),
        origins: vec!["http://127.0.0.1".to_string()],
        ..ServeSecurity::loopback()
    };
    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
        &actor,
        &authenticated,
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(reply.response.status, 200);
    let body = String::from_utf8_lossy(&reply.response.body).into_owned();
    assert!(
        !body.contains("认证模式秘密标题"),
        "认证模式不得直出会话数据（ADR-022）"
    );
    assert!(body.contains("<noscript>"), "仍需无 JS 说明");
    assert!(body.contains("仅在本机回环模式"), "必须写明快照的提供条件");
    assert!(
        !body.contains("<!-- WHCODE_INITIAL_VIEW -->"),
        "标记必须被替换"
    );
}

/// 安全审计：声明超大的 content-length 不得因 usize 回绕被判为完整请求。
#[test]
fn judge_request_rejects_overflowing_content_length() {
    let mut buf = b"POST /api/x HTTP/1.1\r\ncontent-length: 18446744073709551615\r\n\r\n".to_vec();
    let mut header_end = None;
    let mut content_length = 0;
    let outcome = judge_request(&mut buf, &mut header_end, &mut content_length, 64 * 1024);
    assert!(
        matches!(outcome, RequestOutcome::Oversize),
        "越限必须 400，不得判为完整"
    );
    assert_eq!(content_length, usize::MAX, "解析值原样保留，判定靠饱和加法");

    // 正例：正常长度仍判完整。
    let mut ok = b"POST /api/x HTTP/1.1\r\ncontent-length: 2\r\n\r\n{}".to_vec();
    let mut header_end = None;
    let mut content_length = 0;
    let outcome = judge_request(&mut ok, &mut header_end, &mut content_length, 64 * 1024);
    assert!(matches!(outcome, RequestOutcome::Complete(_)));
}

/// 地址边界（ADR-023）：SSH 与 Web 同口径，公网/通配拒绝启动。
#[test]
fn ssh_bind_policy_allows_loopback_and_lan_only() {
    for ok in [
        "127.0.0.1:0",
        "127.0.0.1:22",
        "192.168.1.5:22",
        "10.0.0.2:22",
    ] {
        ssh::validate_ssh_bind(ok).unwrap_or_else(|err| panic!("{ok} 应允许：{}", err.message));
    }
    for bad in ["0.0.0.0:22", "8.8.8.8:22", "::1:22"] {
        let err = ssh::validate_ssh_bind(bad).expect_err("公网/通配必须拒绝");
        assert!(err.message.contains("局域网"), "{}", err.message);
    }
}

/// 认证边界（ADR-022）：启用认证时证书设置页不直出证书库状态。
#[test]
fn settings_page_withholds_cert_status_when_auth_enabled() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let dir = whcode_platform::testing::temp_dir_path("whcode-serve-settings-auth")
        .expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时工作区");
    let paths = CertPaths::for_workspace(&dir);
    whcode_app::cert::ensure_initialized(&paths, &["127.0.0.1".to_string()], 1_793_000_000_000)
        .expect("初始化证书库");
    let security = ServeSecurity {
        auth_enabled: true,
        token: Some("secret-token".to_string()),
        certs: Some(ServeCerts {
            paths,
            probe: crate::cert_probe::LlmCertProbe,
            restart_required: std::sync::atomic::AtomicBool::new(false),
            listen: None,
        }),
        ..ServeSecurity::loopback()
    };
    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request("GET /settings/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    let _cleanup = std::fs::remove_dir_all(&dir);
    assert_eq!(reply.response.status, 200);
    let body = String::from_utf8_lossy(&reply.response.body).into_owned();
    assert!(body.contains("认证已启用"), "{body}");
    assert!(
        !body.contains("ca-builtin.pem") && !body.contains("server-key.pem"),
        "认证模式不得直出证书库路径：{body}"
    );
}

/// 截断必须显式（信号链完备）：超过上限时写明“可能还有更多”，而不是静默切掉。
#[test]
fn index_page_flags_truncated_snapshot_instead_of_silent_cut() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let security = ServeSecurity::loopback();
    for index in 1..=(INITIAL_SESSION_LIMIT + 1) {
        let payload = format!(r#"{{"title":"会话 {index}"}}"#);
        let create = respond(
            &mut conn,
            &dummy_turn_conn(),
            &raw_request(&format!(
                "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{payload}",
                payload.len()
            )),
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        );
        assert_eq!(
            create.response.status,
            201,
            "第 {index} 个会话创建失败：{}",
            String::from_utf8_lossy(&create.response.body)
        );
    }

    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &raw_request("GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    let body = String::from_utf8_lossy(&reply.response.body).into_owned();
    assert_eq!(
        body.matches("<li><code>").count(),
        INITIAL_SESSION_LIMIT,
        "快照必须严格截到上限"
    );
    assert!(
        body.contains("noscript-truncated"),
        "超限时必须写明列表已截断"
    );
}

#[test]
fn content_length_and_reason_helpers() {
    assert_eq!(
        header_content_length(b"GET / HTTP/1.1\r\ncontent-length: 12\r\n"),
        12
    );
    assert_eq!(
        header_content_length(b"GET / HTTP/1.1\r\nx-other: 1\r\n"),
        0
    );
    assert_eq!(reason(200), "OK");
    assert_eq!(reason(101), "Switching Protocols");
    assert_eq!(reason(418), "");
    assert_eq!(WORKSPACE_DB_FILE, "whcode.duckdb");
    let reply = Reply::plain(whcode_web::api::HttpResponse::text(200, "x"));
    assert!(!reply.ws_upgrade);
}

/// 演示 actor 的能力语义：web-local 全授（单用户本机 harness，与 TUI 同一用户）。
#[test]
fn local_actor_has_read_capabilities() {
    let actor: Actor = actor_with_all_capabilities("web-local");
    assert!(!actor.id.is_empty());
    assert!(!actor.capabilities.is_empty(), "本机用户必须具备能力集合");
}

/// 装配根接线（T190）：`respond` 注入证书上下文后 `/api/certs` 可用；
/// 未接线时返回 `invalid_state`（不伪装成功），且响应始终不含私钥。
#[test]
fn cert_api_is_wired_through_serve_security() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let request = raw_request("GET /api/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");

    // 未接线（测试默认 loopback）：明确 invalid_state。
    let unwired = respond(
        &mut conn,
        &dummy_turn_conn(),
        &request,
        &actor,
        &ServeSecurity::loopback(),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(unwired.response.status, 400);
    let body: serde_json::Value = serde_json::from_slice(&unwired.response.body).expect("JSON");
    assert_eq!(body["code"], "invalid_state");
    assert!(body["message"].as_str().unwrap_or("").contains("未接线"));

    // 接线：临时工作区证书库初始化后 200，状态可见且不含私钥。
    let dir = whcode_platform::testing::temp_dir_path("whcode-serve-cert").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let dir_checked = dir.display().to_string();
    if dir_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_checked);
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时工作区");
    let paths = CertPaths::for_workspace(&dir);
    let sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    whcode_app::cert::ensure_initialized(&paths, &sans, 1_793_000_000_000).expect("初始化证书库");
    let security = ServeSecurity {
        certs: Some(ServeCerts {
            paths,
            probe: crate::cert_probe::LlmCertProbe,
            restart_required: std::sync::atomic::AtomicBool::new(false),
            // 测试不绑定真实监听地址：连通性校验不进入“自探本进程”分支。
            listen: None,
        }),
        ..ServeSecurity::loopback()
    };
    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &request,
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    let _cleanup = std::fs::remove_dir_all(&dir);
    assert_eq!(
        reply.response.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.response.body)
    );
    let body = String::from_utf8_lossy(&reply.response.body);
    assert!(!body.contains("PRIVATE KEY"), "状态响应不得含私钥：{body}");
    let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(value["inbound"]["mode"], "builtin");
}

/// 设置页（T190/FR-627）：`GET /settings/certs` 服务端直出只读摘要——未接线与接线
/// 都返回 200 HTML（不是 404/500 空页），摘要含文件路径与重启标记，且不含私钥；
/// `/settings.js` 作为静态资产可达。
#[test]
fn settings_page_is_served_with_readonly_summary() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("tester");
    let page = raw_request("GET /settings/certs HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");

    // 未接线：明确“未接线”，不渲染成“没有证书”。
    let unwired = respond(
        &mut conn,
        &dummy_turn_conn(),
        &page,
        &actor,
        &ServeSecurity::loopback(),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(unwired.response.status, 200, "设置页不得 404/500 空页");
    assert!(
        unwired
            .response
            .header("content-type")
            .unwrap_or_default()
            .starts_with("text/html")
    );
    assert_eq!(unwired.response.header("cache-control"), Some("no-store"));
    let body = String::from_utf8_lossy(&unwired.response.body);
    assert!(body.contains("<noscript>"), "必须有服务端直出摘要");
    assert!(body.contains("未初始化或未接线"), "{body}");
    assert!(
        body.contains("data-theme=\"amoled-night\""),
        "默认主题必须注入（与首页同机制）：{body}"
    );

    // 接线：摘要含证书库路径与重启标记；任何字段都不含私钥内容。
    let dir =
        whcode_platform::testing::temp_dir_path("whcode-serve-settings").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let dir_checked = dir.display().to_string();
    if dir_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_checked);
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时工作区");
    let paths = CertPaths::for_workspace(&dir);
    let sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    whcode_app::cert::ensure_initialized(&paths, &sans, 1_793_000_000_000).expect("初始化证书库");
    let security = ServeSecurity {
        certs: Some(ServeCerts {
            paths,
            probe: crate::cert_probe::LlmCertProbe,
            restart_required: std::sync::atomic::AtomicBool::new(true),
            listen: None,
        }),
        ..ServeSecurity::loopback()
    };
    let wired = respond(
        &mut conn,
        &dummy_turn_conn(),
        &page,
        &actor,
        &security,
        None,
        &turn_slots(),
        None,
    );
    let _cleanup = std::fs::remove_dir_all(&dir);
    assert_eq!(wired.response.status, 200);
    let body = String::from_utf8_lossy(&wired.response.body);
    assert!(
        body.contains("ca-builtin.pem"),
        "摘要必须给出证书库路径：{body}"
    );
    assert!(
        body.contains("server-cert.pem") && body.contains("server-key.pem"),
        "摘要必须给出入站证书与私钥路径：{body}"
    );
    assert!(
        body.contains("重启后生效：是"),
        "会话内的重启标记必须如实呈现：{body}"
    );
    assert!(!body.contains("PRIVATE KEY"), "页面不得含私钥：{body}");

    // 脚本资产：`/settings.js` 走静态白名单，非空且声明原生 ESM 的 API 路径。
    let script = raw_request("GET /settings.js HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
    let reply = respond(
        &mut conn,
        &dummy_turn_conn(),
        &script,
        &actor,
        &ServeSecurity::loopback(),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(reply.response.status, 200);
    assert!(
        reply
            .response
            .header("content-type")
            .unwrap_or_default()
            .starts_with("text/javascript")
    );
    let body = String::from_utf8_lossy(&reply.response.body);
    assert!(
        body.contains("/api/certs"),
        "设置页脚本必须走受控 API：{body}"
    );
}

/// steer 端点（z.A.002／FR-808，ADR-100）：已登记队列投喂成功并进入同一队列；
/// 无活跃 turn、空文本、满队列一律 `invalid_state` 400（背压，不阻塞、不丢已有）。
#[test]
fn steer_route_accepts_registered_queue_and_backpressures() {
    let security = ServeSecurity::loopback();
    let request = |session: &str, text: &str| {
        let body = format!("{{\"session\":\"{session}\",\"text\":\"{text}\"}}");
        let raw = format!(
            "POST /api/chat/steer HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        api::parse_request(&raw_request(&raw)).expect("解析请求")
    };

    // 无活跃 turn：拒绝，不把投喂当新 turn 的起点。
    let reply = steer_route(&security, &request("S-1", "x"));
    assert_eq!(reply.response.status, 400, "无活跃 turn 必须拒绝");
    let envelope: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
    assert_eq!(envelope["code"], "invalid_state");

    // 登记队列：投喂成功，且进入 turn 侧同一队列（长度证明同一队列）。
    let handle = security.steer.register("S-2");
    let reply = steer_route(&security, &request("S-2", "纠偏"));
    assert_eq!(reply.response.status, 200);
    assert_eq!(handle.len(), 1, "端点与 turn 必须看到同一队列");

    // 空文本：拒绝（与 turn 内 send 同口径），不入队。
    let reply = steer_route(&security, &request("S-2", "   "));
    assert_eq!(reply.response.status, 400, "空文本必须拒绝");
    assert_eq!(handle.len(), 1, "空文本不得入队");

    // 满队列：背压拒绝，已有条目保留（长度不再增长）。
    while handle.len() < whcode_app::turn::STEER_QUEUE_CAPACITY {
        let index = handle.len();
        handle.send(format!("t{index}")).expect("填满队列");
    }
    let reply = steer_route(&security, &request("S-2", "第五"));
    assert_eq!(reply.response.status, 400, "满队列必须背压");
    let envelope: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
    assert_eq!(envelope["code"], "invalid_state");
    assert_eq!(
        handle.len(),
        whcode_app::turn::STEER_QUEUE_CAPACITY,
        "背压不得丢已有条目（满容量保持不变；FIFO 保序见 turn 的 handle 测试）"
    );
}

/// P0 安全回归：turn 拦截会写库并消耗 LLM 凭据，认证与 Origin 必须在拦截之前
/// （ADR-023）。三项断言分别覆盖：缺 Bearer 拒绝、非允许 Origin 拒绝、持合法
/// Bearer 仍走拦截——拒绝路径一律不得 spawn turn（`turn_pending` 为 `None`）。
#[test]
fn llm_run_requires_auth_before_turn_intercept() {
    fn request(extra_header: &str) -> Vec<u8> {
        let body = r#"{"session":"S-ABSENT","provider":"p","prompt":"hi"}"#;
        raw_request(&format!(
            "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\n{extra_header}\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        ))
    }

    let mut conn = migrated_memory_conn();
    let turn_conn = Arc::new(Mutex::new(migrated_memory_conn()));
    let actor = actor_with_all_capabilities("tester");

    // ① 认证启用 + 无 Authorization：拦截之前即拒绝，不产生 turn。
    let denied = respond(
        &mut conn,
        &turn_conn,
        &request(""),
        &actor,
        &wired_security(true, Some("secret")),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(denied.response.status, 403, "缺 Bearer 必须在拦截之前拒绝");
    let envelope: serde_json::Value =
        serde_json::from_slice(&denied.response.body).expect("错误信封为 JSON");
    assert_eq!(envelope["code"], "permission_denied");
    assert!(denied.turn_pending.is_none(), "认证失败不得 spawn turn");

    // ② Origin 不在允许集（DNS rebinding 场景）：同样拒绝且不产生 turn。
    let blocked = respond(
        &mut conn,
        &turn_conn,
        &request("origin: http://evil.example\r\n"),
        &actor,
        &wired_security(false, None),
        None,
        &turn_slots(),
        None,
    );
    assert_eq!(blocked.response.status, 403, "非允许 Origin 必须拒绝");
    assert!(blocked.turn_pending.is_none(), "Origin 拒绝不得 spawn turn");

    // ③ 持合法 Bearer：守卫放行，仍转入 turn 拦截；会话不存在使 worker 快速
    //    失败（不触网），这里 join 掉工作线程以免测试退出时悬挂。
    let mut allowed = respond(
        &mut conn,
        &turn_conn,
        &request("authorization: Bearer secret\r\n"),
        &actor,
        &wired_security(true, Some("secret")),
        None,
        &turn_slots(),
        None,
    );
    assert!(allowed.turn_pending.is_some(), "认证通过必须仍走 turn 拦截");
    if let Some(worker) = allowed
        .turn_pending
        .as_mut()
        .and_then(|pending| pending.worker.take())
    {
        {
            let _value = worker.join();
        }
    }
}

/// M9：delta 帧必须带会话与请求标识；丢帧以 `llm.loss` 公开（不是静默）。
#[test]
fn turn_stream_frames_carry_identity_and_loss() {
    let frames = turn_stream_frames(
        "S-1",
        Some("R-9"),
        &[(0, "你".to_string()), (1, "好".to_string())],
        3,
    );
    assert_eq!(frames.len(), 3);
    let first: serde_json::Value = serde_json::from_slice(&frames[0]).expect("JSON");
    assert_eq!(first["type"], "llm.chunk");
    assert_eq!(first["session"], "S-1");
    assert_eq!(first["request_id"], "R-9");
    assert_eq!(first["index"], 0);
    assert_eq!(first["delta"], "你");
    let loss: serde_json::Value = serde_json::from_slice(&frames[2]).expect("JSON");
    assert_eq!(loss["type"], "llm.loss");
    assert_eq!(loss["dropped"], 3);
    assert_eq!(loss["session"], "S-1");
}

/// M3：槽位已满时必须 503 + `backpressure` + `Retry-After`，且不 spawn 工作线程。
#[test]
fn turn_slot_limit_rejects_with_backpressure() {
    let slots = Arc::new(std::sync::atomic::AtomicUsize::new(MAX_ACTIVE_TURNS));
    let body = r#"{"session":"S-1","provider":"p","prompt":"hi"}"#;
    let raw = raw_request(&format!(
        "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    ));
    let request = api::parse_request(&raw).expect("解析请求");
    let security = wired_security(false, None);
    let intercept = turn_intercept(
        &dummy_turn_conn(),
        &actor_with_all_capabilities("tester"),
        &security,
        None,
        &request,
        &slots,
        None,
        &security.steer,
    );
    match intercept {
        TurnIntercept::Busy(response) => {
            assert_eq!(response.status, 503);
            let envelope: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
            assert_eq!(envelope["code"], "backpressure");
            assert_eq!(envelope["retryable"], true);
            assert!(
                response
                    .headers
                    .iter()
                    .any(|(name, _)| name == "retry-after"),
                "繁忙响应必须带 Retry-After"
            );
        }
        _ => panic!("槽位已满必须拒绝"),
    }
}

/// M3：worker 退出（含失败路径）即归还槽位，计数不泄漏。
#[test]
fn turn_slot_released_when_worker_exits() {
    let slots = turn_slots();
    let body = r#"{"session":"S-ABSENT","provider":"p","prompt":"hi"}"#;
    let raw = raw_request(&format!(
        "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    ));
    let request = api::parse_request(&raw).expect("解析请求");
    let security = wired_security(false, None);
    let reply = turn_intercept(
        &dummy_turn_conn(),
        &actor_with_all_capabilities("tester"),
        &security,
        None,
        &request,
        &slots,
        None,
        &security.steer,
    );
    let TurnIntercept::Pending(mut reply) = reply else {
        panic!("LLM 已接线必须转入工作线程");
    };
    assert_eq!(slots.load(Ordering::Acquire), 1, "spawn 即占槽");
    let pending = reply.turn_pending.take().expect("通道组");
    pending.worker.expect("worker").join().expect("join");
    assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
}

/// M7：完成通道断开（worker panic／发送端先行销毁）→ 结构化失败收敛。
#[test]
fn turn_pending_aborted_channel_converges_to_failure() {
    let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel(4);
    drop(progress_tx);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    drop(done_tx);
    let mut client = dummy_client();
    client.phase = Phase::TurnPending {
        session: "S-1".to_string(),
        request_id: None,
        progress: progress_rx,
        done: done_rx,
        worker: None,
        dropped: Arc::new(AtomicU64::new(0)),
    };
    let mut state = BroadcastState::new();
    let mut progressed = false;
    let mut clients = [client];
    let (subagent_spawn_tx, _subagent_spawn_rx) =
        std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
    drain_turn_pending(
        &mut clients,
        &mut state,
        &mut progressed,
        &subagent_spawn_tx,
    );
    match &clients[0].phase {
        Phase::Writing { buf, .. } => {
            let text = String::from_utf8_lossy(buf);
            assert!(text.contains("500"), "应写 500 信封：{text}");
            assert!(
                text.contains("\"code\":\"internal\""),
                "应给结构化错误：{text}"
            );
        }
        _ => panic!("必须收敛为响应写出，不得悬挂在 TurnPending"),
    }
}

/// M4：turn 期间取消与 WS 握手仍可达（都不触库）；其余请求 503 `backpressure`。
#[test]
fn busy_degrade_keeps_cancel_and_ws_reachable() {
    let security = wired_security(false, None);
    let actor = actor_with_all_capabilities("tester");
    let cancel_body = r#"{"request_id":"R-1"}"#;
    let cancel_raw = raw_request(&format!(
        "POST /api/llm/cancel HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{cancel_body}",
        cancel_body.len()
    ));
    let cancel = busy_or_static(&cancel_raw, &security, &actor);
    assert_ne!(cancel.response.status, 503, "取消在 turn 期间必须可达");
    let ws = busy_or_static(
        &raw_request(
            "GET /ws HTTP/1.1\r\nhost: 127.0.0.1\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        ),
        &security,
        &actor,
    );
    assert!(
        ws.ws_upgrade && ws.response.status == 101,
        "WS 握手在 turn 期间必须可达"
    );
    let other = busy_or_static(
        &raw_request("GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"),
        &security,
        &actor,
    );
    assert_eq!(other.response.status, 503);
    let envelope: serde_json::Value = serde_json::from_slice(&other.response.body).expect("JSON");
    assert_eq!(envelope["code"], "backpressure");
}

// ── 真实 socket 测试（Check 199/209 证据）───────────────────────────────
/// 测试服务器：内存库 + 随机端口。服务器线程与测试线程经 `Connection::try_clone`
/// 共享同一内存库实例（DuckDB 同实例多连接）；起线程属测试基建，生产路径零新增
/// 线程（NFR-211）。
struct TestServer {
    addr: SocketAddr,
    /// 测试侧连接：直接 INSERT 事件驱动广播。
    conn: Connection,
    /// ADR-096：停止标志与线程句柄。Drop 时置位并 join——serve_loop 线程若在
    /// 进程退出时仍运行，会与 DuckDB 静态注册表析构竞争（A2 SIGSEGV 根因）。
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        // 句柄被移交（如 TlsTestServer）时不在此停服，由接收方负责。
        if let Some(handle) = self.handle.take() {
            self.shutdown.store(true, Ordering::Relaxed);
            {
                let _value = handle.join();
            }
        }
    }
}

/// 明文档位测试服务器（`--tls off` 的既有语义回归）。
fn spawn_test_server() -> TestServer {
    spawn_loop_server(None)
}

/// 起一个真实服务循环（测试基建线程；生产路径零新增线程，NFR-211）。
fn spawn_loop_server(tls: Option<Arc<rustls::ServerConfig>>) -> TestServer {
    let conn = migrated_memory_conn();
    let server_conn = conn.try_clone().expect("克隆内存库连接");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定随机端口");
    let addr = listener.local_addr().expect("读取端口");
    let actor = actor_with_all_capabilities("test-web");
    let security = ServeSecurity::loopback();
    let shutdown = Arc::new(AtomicBool::new(false));
    let thread_flag = Arc::clone(&shutdown);
    let handle = std::thread::Builder::new()
        .name("serve-loop-test".into())
        .spawn(move || {
            let _value = serve_loop(
                listener,
                Arc::new(Mutex::new(server_conn)),
                actor,
                security,
                tls,
                None,
                Some(&thread_flag),
            );
        })
        .expect("启动服务器线程");
    TestServer {
        addr,
        conn,
        shutdown,
        handle: Some(handle),
    }
}

/// 测试用自签证书与私钥（运行期生成，不写入仓库、不进日志）。
fn test_material() -> (String, String) {
    let key = rcgen::KeyPair::generate().expect("生成测试私钥");
    let params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).expect("证书参数");
    let cert = params.self_signed(&key).expect("生成测试证书");
    (cert.pem(), key.serialize_pem())
}

/// TLS 测试服务器（服务循环与明文测试共用同一实现，只多一份 `ServerConfig`）。
/// 内嵌 `TestServer` 以复用其 Drop（有序停服）；`Deref` 让 `server.addr`／
/// `server.conn` 的使用点保持不变。
struct TlsTestServer {
    inner: TestServer,
    /// 叶子证书（客户端信任根）。
    cert: CertificateDer<'static>,
}

impl std::ops::Deref for TlsTestServer {
    type Target = TestServer;
    fn deref(&self) -> &TestServer {
        &self.inner
    }
}

fn spawn_tls_test_server() -> TlsTestServer {
    let (cert_pem, key_pem) = test_material();
    let cert = CertificateDer::from_pem_slice(cert_pem.as_bytes()).expect("证书 DER");
    let config = tls::server_config(&cert_pem, &key_pem).expect("TLS 服务端配置");
    TlsTestServer {
        inner: spawn_loop_server(Some(config)),
        cert,
    }
}

/// 构造一个已占位的连接（等价于已接受但尚未泵动的明文连接）。
fn dummy_client() -> Client {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定占位连接");
    let addr = listener.local_addr().expect("读取占位端口");
    let peer = TcpStream::connect(addr).expect("连接占位服务端");
    let (stream, _) = listener.accept().expect("接受占位连接");
    stream.set_nonblocking(true).expect("占位连接非阻塞");
    let peer_addr = stream.peer_addr().expect("占位连接对端地址");
    drop(peer);
    Client {
        io: tls::ConnIo::plain(stream),
        phase: Phase::Reading {
            buf: Vec::with_capacity(4096),
            header_end: None,
            content_length: 0,
        },
        last_active: Instant::now(),
        accepted_at: Instant::now(),
        peer: peer_addr,
        dead: false,
        csp: panels::security_policy(&[]),
    }
}

/// Check 284：并发上限处 TLS 连接直接关闭，不进入等待队列。
///
/// 预填 [`MAX_CLIENTS`] 个占位连接后让 `accept_ready` 接收第 97 条 TLS 连接；
/// 该连接必须被关闭（EOF／RST），客户端列表保持上限，且不产生 503——TLS 握手
/// 尚未完成，无法发送任何 HTTP 响应。
#[test]
fn tls_client_cap_closes_excess_without_queueing() {
    let (cert_pem, key_pem) = test_material();
    let config = tls::server_config(&cert_pem, &key_pem).expect("TLS 服务端配置");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定监听");
    listener.set_nonblocking(true).expect("监听非阻塞");
    let addr = listener.local_addr().expect("读取端口");

    let mut clients: Vec<Client> = (0..MAX_CLIENTS).map(|_| dummy_client()).collect();
    let mut peer = TcpStream::connect(addr).expect("连接第 97 条");
    peer.set_read_timeout(Some(Duration::from_secs(2)))
        .expect("读超时");
    let mut progressed = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while !progressed && Instant::now() < deadline {
        accept_ready(
            &listener,
            &mut clients,
            &mut progressed,
            Some(&config),
            &panels::security_policy(&[]),
        );
        if !progressed {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(progressed, "第 97 条连接必须被 accept 观察到");
    assert_eq!(
        clients.len(),
        MAX_CLIENTS,
        "超限连接不得进入客户端列表（不静默排队）"
    );

    let mut buf = [0u8; 64];
    match peer.read(&mut buf) {
        Ok(0) => {}
        Err(err) if err.kind() == ErrorKind::ConnectionReset => {}
        other => panic!("TLS 超限连接必须直接关闭（EOF／RST），实际 {other:?}"),
    }
}

/// Check 284：HTTP 请求累积超过上限时返回 400，不无界增长缓冲。
#[test]
fn oversized_http_request_is_rejected_without_unbounded_buffer() {
    let server = spawn_test_server();
    let mut stream = TcpStream::connect(server.addr).expect("连接测试服务器");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("读超时");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("写超时");

    let body_len = whcode_web::security::MAX_MESSAGE_BYTES + 32 * 1024;
    let head = format!(
        "POST /api/sessions HTTP/1.1\r\nhost: localhost\r\ncontent-length: {body_len}\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).expect("写请求头");
    // 服务端在累积超过上限后会立即回 400 并关闭；写体可能因提前关闭而失败，
    // 这不是失败判据，响应才是。
    let body = vec![b'x'; body_len];
    {
        let _value = stream.write_all(&body);
    }

    let mut response = Vec::new();
    {
        let _value = stream.read_to_end(&mut response);
    }
    let text = String::from_utf8_lossy(&response);
    assert!(
        text.contains("400"),
        "超过请求上限必须返回 400（实际：{text}）"
    );
}

/// TLS 客户端（阻塞 socket + `StreamOwned`：握手在首次读写时完成）。
struct TlsClient {
    stream: rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
}

fn tls_connect(addr: SocketAddr, cert: &CertificateDer<'static>) -> TlsClient {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.clone()).expect("加入信任根");
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(rustls::DEFAULT_VERSIONS)
    .expect("客户端协议版本")
    .with_root_certificates(roots)
    .with_no_client_auth();
    let session = rustls::ClientConnection::new(
        Arc::new(config),
        ServerName::try_from("localhost").expect("服务器名"),
    )
    .expect("客户端会话");
    let tcp = TcpStream::connect(addr).expect("连接 TLS 测试服务器");
    tcp.set_read_timeout(Some(Duration::from_secs(5)))
        .expect("读超时");
    tcp.set_write_timeout(Some(Duration::from_secs(5)))
        .expect("写超时");
    TlsClient {
        stream: rustls::StreamOwned::new(session, tcp),
    }
}

fn seed_event(conn: &Connection, session_id: &str, seq: i64, payload: &str) {
    conn.execute(
        "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                             kind, payload_json, ts, persistence_level)
         VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
        params![seq, format!("E-{seq}"), session_id, payload],
    )
    .expect("插入事件");
}

/// 建立并完成 WS 握手（RFC 6455 §1.3 示例 key），返回升级后的 socket。
fn ws_connect(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
    stream
        .set_read_timeout(Some(Duration::from_millis(100)))
        .expect("设置读超时");
    // RFC 6455 §1.3 的示例 nonce：公开测试向量，不是凭据。
    let handshake_sample = "dGhlIHNhbXBsZSBub25jZQ==";
    let request = format!(
        "GET /ws HTTP/1.1\r\nhost: {addr}\r\nsec-websocket-key: {handshake_sample}\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("写握手请求");
    let head = read_http_head(&mut stream);
    assert!(head.starts_with("HTTP/1.1 101"), "握手必须 101：{head}");
    assert!(
        head.contains(accept_key(handshake_sample).as_str()),
        "Sec-WebSocket-Accept 必须匹配（RFC 6455 §1.3）"
    );
    stream
}

/// 读取 HTTP 响应头（至 `\r\n\r\n`；上限 5 s）。明文与 TLS 流共用。
fn read_http_head(stream: &mut impl Read) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 512];
    while !buf.ends_with(b"\r\n\r\n") {
        if Instant::now() >= deadline {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => continue, // 读超时（100 ms）→ 回到 deadline 判定
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// 读取完整 HTTP 响应（头 + 按 `content-length` 取体）；明文与 TLS 流共用。
fn read_http_response(stream: &mut impl Read) -> (String, Vec<u8>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 512];
    let mut head_end: Option<usize> = None;
    let mut body_len = 0usize;
    loop {
        if head_end.is_none()
            && let Some(position) = find_subsequence(&buf, b"\r\n\r\n")
        {
            head_end = Some(position + 4);
            body_len = header_content_length(&buf[..position]);
        }
        if let Some(end) = head_end
            && buf.len() >= end + body_len
        {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => continue,
        }
    }
    let end = head_end.unwrap_or(buf.len()).min(buf.len());
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    (head, buf[end..].to_vec())
}

/// 从持久缓冲读出一个服务端帧（不掩码）；缓冲跨调用保留残余字节——一次 read
/// 可能带回多帧，逐帧消费不得丢弃。到 deadline 未齐或对端关闭返回 `None`。
fn read_server_frame(
    buf: &mut Vec<u8>,
    stream: &mut impl Read,
    deadline: Instant,
) -> Option<(u8, Vec<u8>)> {
    let mut chunk = [0u8; 4096];
    loop {
        if let Some((header_len, total, opcode)) = try_parse_server_frame(buf) {
            let payload = buf[header_len..total].to_vec();
            buf.drain(..total);
            return Some((opcode, payload));
        }
        if Instant::now() >= deadline {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => continue, // 读超时（100 ms）→ 回到 deadline 判定
        }
    }
}

/// 尝试从缓冲解析一个完整服务端帧；返回（帧头长，帧总长，opcode）。未齐返回 `None`。
fn try_parse_server_frame(buf: &[u8]) -> Option<(usize, usize, u8)> {
    if buf.len() < 2 {
        return None;
    }
    let opcode = buf[0] & 0x0F;
    let (header_len, payload_len) = match (buf[1] & 0x7F) as usize {
        126 => {
            if buf.len() < 4 {
                return None;
            }
            (4, u16::from_be_bytes([buf[2], buf[3]]) as usize)
        }
        127 => {
            if buf.len() < 10 {
                return None;
            }
            (
                10,
                u64::from_be_bytes([
                    buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
                ]) as usize,
            )
        }
        len7 => (2, len7),
    };
    let total = header_len + payload_len;
    if buf.len() < total {
        return None;
    }
    Some((header_len, total, opcode))
}

/// 同步读 `count` 个文本帧；返回（收到数，最大帧间隔，首帧时延）。
fn drain_frames(
    stream: &mut TcpStream,
    count: usize,
    budget: Duration,
) -> (usize, Duration, Duration) {
    let start = Instant::now();
    let deadline = start + budget;
    let mut buf: Vec<u8> = Vec::new();
    let mut received = 0usize;
    let mut max_interval = Duration::ZERO;
    let mut last_frame = start;
    let mut first_frame = Duration::ZERO;
    while received < count {
        let Some((_opcode, _payload)) = read_server_frame(&mut buf, stream, deadline) else {
            break;
        };
        let now = Instant::now();
        if received == 0 {
            first_frame = now - start;
        } else {
            max_interval = max_interval.max(now - last_frame);
        }
        last_frame = now;
        received += 1;
    }
    (received, max_interval, first_frame)
}

/// 并发读帧线程（测试基建）：读 `count` 个文本帧并记录到达时刻与 `seq`；
/// 返回原 socket 以便复用。budget 内未收满则返回已收到的部分。
fn spawn_frame_reader(
    stream: TcpStream,
    count: usize,
    budget: Duration,
) -> std::thread::JoinHandle<(TcpStream, Vec<(Instant, i64)>)> {
    std::thread::Builder::new()
        .name("ws-frame-reader".into())
        .spawn(move || {
            let mut stream = stream;
            let deadline = Instant::now() + budget;
            let mut buf: Vec<u8> = Vec::new();
            let mut received = Vec::new();
            while received.len() < count && Instant::now() < deadline {
                let Some((opcode, payload)) = read_server_frame(&mut buf, &mut stream, deadline)
                else {
                    break;
                };
                if opcode != 0x1 {
                    continue; // 非文本帧（不应出现）：不计数
                }
                let event: serde_json::Value =
                    serde_json::from_slice(&payload).expect("帧载荷为 JSON");
                received.push((Instant::now(), event["seq"].as_i64().expect("seq 字段")));
            }
            (stream, received)
        })
        .expect("启动读帧线程")
}

/// 探测连接已被服务器关闭（明文/TLS 流共用；读超时视为“仍开放”）。
fn wait_for_close(stream: &mut impl Read, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    let mut probe = [0u8; 4096];
    loop {
        match stream.read(&mut probe) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut =>
            {
                if Instant::now() >= deadline {
                    return false;
                }
            }
            // EINTR 是信号中断，不代表连接已关闭（FreeBSD 实测）。
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(_) => return true,
        }
    }
}

/// 探测连接已被服务器关闭：EOF 或非超时错误；`wait` 内仅超时（连接仍开放）
/// 返回 `false`。
fn connection_closed(stream: &mut TcpStream, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    let mut probe = [0u8; 4096];
    loop {
        match stream.read(&mut probe) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut =>
            {
                if Instant::now() >= deadline {
                    return false;
                }
            }
            // EINTR 是信号中断，不代表连接已关闭（FreeBSD 实测）。
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(_) => return true,
        }
    }
}

/// Check 199/209 正向路径：握手 → 写 3 条事件 → 按 seq 升序收到 3 帧（游标不重复）。
#[test]
fn ws_client_receives_incremental_events() {
    let server = spawn_test_server();
    whcode_store::create_session_with_id(&server.conn, "S-1", "增量", "active", 1_000)
        .expect("创建会话");
    // 握手完成（服务循环已运行、游标已取）后再写事件：广播只发新事件。
    let mut client = ws_connect(server.addr);
    for seq in 1..=3 {
        seed_event(&server.conn, "S-1", seq, &format!(r#"{{"n":{seq}}}"#));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut frame_buf: Vec<u8> = Vec::new();
    let mut seqs = Vec::new();
    for _ in 0..3 {
        let (_, payload) =
            read_server_frame(&mut frame_buf, &mut client, deadline).expect("5 s 内收到帧");
        let event: serde_json::Value = serde_json::from_slice(&payload).expect("帧载荷为 JSON");
        seqs.push(event["seq"].as_i64().expect("seq 字段"));
    }
    assert_eq!(seqs, vec![1, 2, 3], "按工作区 seq 升序，游标推进不重复");
}

/// Check 199：慢客户端存在时，正常客户端的广播延迟无劣化（对比测试）。
///
/// B 握手后停止读；写入 200 条约 8 KiB 载荷的事件（约 1.6 MiB，超过 B 的内核
/// 接收缓冲与 64 帧出站队列之和），断言：A 收满 200 帧、最大帧间隔 ≤ 1 s
/// （广播周期 200 ms × 5 宽松倍数）、第 200 帧在写入完成后 ≤ 2 s 到达
/// （64 帧/批 × 5 批/秒的节奏上限，见 serve 模块文档），且 B 被断开。
/// 基线（无 B）与对比（有 B）的最大帧间隔均以 println! 留证。
#[test]
#[ignore = "需独占执行：并行跑 80+ 用例时正常读帧线程会被调度饥饿，\
            误判为慢客户端；CI 以 --ignored --test-threads=1 单独运行"]
fn slow_client_does_not_delay_other_subscribers() {
    let server = spawn_test_server();
    whcode_store::create_session_with_id(&server.conn, "S-1", "慢客户端", "active", 1_000)
        .expect("创建会话");
    let mut fast = ws_connect(server.addr);

    // 基线：无慢客户端时 20 帧。
    for seq in 1..=20 {
        seed_event(&server.conn, "S-1", seq, r#"{"n":1}"#);
    }
    let (baseline_count, baseline_interval, _) =
        drain_frames(&mut fast, 20, Duration::from_secs(5));
    assert_eq!(baseline_count, 20, "基线 20 帧必须全部到达");
    println!("基线（无慢客户端）：最大帧间隔 {baseline_interval:?}");

    // 慢客户端 B：握手后停止读。
    let mut slow = ws_connect(server.addr);

    // A 由读帧线程持续读取（正常读），不会被内核缓冲或队列积压误判为慢；
    // 200 条 × 约 8 KiB ≈ 1.6 MiB > 内核缓冲 + 64 帧队列：B 必然溢出被断。
    let big = format!(r#"{{"pad":"{}"}}"#, "x".repeat(8192));
    let reader = spawn_frame_reader(fast, 200, Duration::from_secs(20));
    let insert_start = Instant::now();
    for seq in 21..=220 {
        seed_event(&server.conn, "S-1", seq, &big);
        // 事件按 5 ms 间隔写入：测试二进制内 80+ 用例并行，瞬时 200 条突发会让
        // 读帧线程被调度饥饿、把“测试自身没读”误判成“慢客户端拖累”。节流后
        // 正常客户端仍读满 200 帧，慢客户端 B 仍会因 64 帧队列溢出被断开。
        std::thread::sleep(Duration::from_millis(5));
    }
    let insert_elapsed = insert_start.elapsed();
    let insert_done = Instant::now();
    let (_fast, frames) = reader.join().expect("读帧线程完成");
    let max_interval = frames
        .windows(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .max()
        .unwrap_or(Duration::ZERO);
    let tail = frames.last().map_or(Duration::ZERO, |(ts, _)| {
        ts.saturating_duration_since(insert_done)
    });
    println!(
        "有慢客户端 B：写入 200 条耗时 {insert_elapsed:?}；A 最大帧间隔 {max_interval:?}；\
         最后一条事件写入后到第 200 帧到达 {tail:?}"
    );
    assert_eq!(frames.len(), 200, "慢客户端存在时 A 仍须收满 200 帧");
    // 时延上界：广播周期 200 ms × 5（宽松倍数，覆盖 tick 停靠与调度抖动）。
    assert!(
        max_interval <= Duration::from_millis(1000),
        "A 的最大帧间隔 {max_interval:?} 超过 1 s 上界（Check 199）"
    );
    // 尾时延：200 事件 ÷ 64 帧/批 = 4 批 × 200 ms = 800 ms 理论值，取 2.5 倍余量。
    assert!(
        tail <= Duration::from_millis(2000),
        "第 200 帧在写入完成后 {tail:?} 才到达，超过 2 s 上界（Check 199）"
    );
    assert!(
        max_interval <= baseline_interval * 10 + Duration::from_millis(1000),
        "有 B 的最大帧间隔 {max_interval:?} 相对基线 {baseline_interval:?} 出现数量级劣化"
    );

    // B 被断开：读到关闭帧，或连接关闭（读尽残余后 EOF / 重置）。
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut slow_buf: Vec<u8> = Vec::new();
    let mut saw_close = false;
    while let Some((opcode, _payload)) = read_server_frame(&mut slow_buf, &mut slow, deadline) {
        if opcode == 0x8 {
            saw_close = true;
            break;
        }
    }
    assert!(
        saw_close || connection_closed(&mut slow, Duration::from_secs(5)),
        "慢客户端 B 必须被断开（Check 199）"
    );
}

/// Check 209：超限入站帧被拒且不中断其他订阅者。
///
/// C 发送声明 >1 MiB 载荷的掩码文本帧（帧头 + 掩码 + 512 KiB 真实字节分片）——
/// 服务端按帧头立即拒绝（§10.2），不等载荷发满；随后 A 仍能收到后续广播帧。
#[test]
fn oversized_client_frame_is_rejected_without_dropping_subscribers() {
    let server = spawn_test_server();
    whcode_store::create_session_with_id(&server.conn, "S-1", "超限", "active", 1_000)
        .expect("创建会话");
    let mut subscriber = ws_connect(server.addr);
    let mut offender = ws_connect(server.addr);

    let declared = (whcode_web::security::MAX_MESSAGE_BYTES + 1) as u64;
    let mut frame = vec![0x81, 0x80 | 127];
    frame.extend_from_slice(&declared.to_be_bytes());
    frame.extend_from_slice(&[0x01, 0x02, 0x03, 0x04]); // 掩码
    offender.write_all(&frame).expect("写帧头与掩码");
    let chunk = vec![0xAAu8; 64 * 1024];
    for _ in 0..8 {
        if offender.write_all(&chunk).is_err() {
            break; // 服务端已拒绝并断开：剩余分片写失败属预期
        }
    }
    // 拒绝：关闭帧（1009）或连接关闭。
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut offender_buf: Vec<u8> = Vec::new();
    let mut saw_close = false;
    while let Some((opcode, payload)) =
        read_server_frame(&mut offender_buf, &mut offender, deadline)
    {
        if opcode == 0x8 {
            assert_eq!(payload, [0x03, 0xF1], "关闭码应为 1009（Message Too Big）");
            saw_close = true;
            break;
        }
    }
    assert!(
        saw_close || connection_closed(&mut offender, Duration::from_secs(5)),
        "超限发送者必须被拒绝（关闭帧或连接关闭，Check 209）"
    );

    // 其他订阅者不受影响：后续广播照常到达。
    for seq in 1..=2 {
        seed_event(&server.conn, "S-1", seq, &format!(r#"{{"n":{seq}}}"#));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut subscriber_buf: Vec<u8> = Vec::new();
    let (_, payload) =
        read_server_frame(&mut subscriber_buf, &mut subscriber, deadline).expect("订阅者仍收到帧");
    let event: serde_json::Value = serde_json::from_slice(&payload).expect("JSON");
    assert_eq!(
        event["seq"].as_i64(),
        Some(1),
        "订阅者未被超限帧中断（Check 209）"
    );
}

// ── 入站 TLS（T189、ADR-040 决策 3）────────────────────────────────────

/// 参数 > 设置 > 默认（`builtin`）；未知取值报错且不回落默认档位。
#[test]
fn tls_mode_parameter_overrides_settings_and_rejects_unknown_values() {
    assert_eq!(
        resolve_inbound_mode(Some("off"), InboundMode::Builtin).expect("参数覆盖设置"),
        InboundMode::Off
    );
    assert_eq!(
        resolve_inbound_mode(Some("external"), InboundMode::Off).expect("参数覆盖设置"),
        InboundMode::External
    );
    assert_eq!(
        resolve_inbound_mode(Some("builtin"), InboundMode::External).expect("参数覆盖设置"),
        InboundMode::Builtin
    );
    // 未给参数时以设置文件为准；设置缺失时 `load_settings` 返回默认 `builtin`。
    let dir = TempDir::new("tls-precedence");
    let paths = CertPaths::for_workspace(&dir.path);
    assert_eq!(
        resolve_inbound_mode(None, load_settings(&paths).expect("缺失取默认").inbound)
            .expect("设置生效"),
        InboundMode::Builtin,
        "默认档位必须是 builtin（ADR-040 决策 3）"
    );
    std::fs::create_dir_all(&paths.dir).expect("创建证书库目录");
    std::fs::write(
        paths.settings(),
        br#"{"schema_version":1,"outbound":"builtin","inbound":"off"}"#,
    )
    .expect("写设置");
    assert_eq!(
        resolve_inbound_mode(None, load_settings(&paths).expect("读取设置").inbound)
            .expect("设置生效"),
        InboundMode::Off,
        "设置文件覆盖默认档位"
    );

    let err = resolve_inbound_mode(Some("maybe"), InboundMode::Off).expect_err("未知取值必须报错");
    assert_eq!(err.code, ErrorCode::ParseError);
    assert!(err.message.contains("off"), "{}", err.message);
}

/// `--tls` 只适用于 `--web`：`serve --ssh --tls off` 明确报错而不是静默忽略。
#[test]
fn parse_accepts_tls_for_web_and_rejects_it_for_ssh() {
    let web: [String; 3] = ["--web".into(), "--tls".into(), "off".into()];
    let cli = ServeCli::parse(&web).expect("解析");
    assert_eq!(cli.tls.as_deref(), Some("off"));
    assert!(cli.web);

    let missing: [String; 2] = ["--web".into(), "--tls".into()];
    assert!(ServeCli::parse(&missing).is_err(), "--tls 缺值必须报错");

    let ssh: [String; 3] = ["--ssh".into(), "--tls".into(), "off".into()];
    let err = ServeCli::parse(&ssh).expect_err("SSH 不接受 --tls");
    assert_eq!(err.code, ErrorCode::ParseError);
    assert!(err.message.contains("--web"), "{}", err.message);
}

/// Origin 允许集：启用 TLS 为 `https://`，明文为 `http://`；端口语义不变。
#[test]
fn origin_allowlist_uses_tls_scheme() {
    let loopback: SocketAddr = "127.0.0.1:8443".parse().expect("地址");
    assert_eq!(
        origin_allowlist(loopback, true),
        vec!["https://127.0.0.1:8443"]
    );
    assert_eq!(
        origin_allowlist(loopback, false),
        vec!["http://127.0.0.1:8443"]
    );

    let lan: SocketAddr = "192.168.1.10:8443".parse().expect("地址");
    let https = origin_allowlist(lan, true);
    assert_eq!(
        https,
        vec![
            "https://192.168.1.10:8443".to_string(),
            "https://localhost:8443".to_string(),
            "https://127.0.0.1:8443".to_string(),
        ]
    );
    assert!(
        https.iter().all(|origin| origin.starts_with("https://")),
        "TLS 档位下不得保留 http:// 来源：{https:?}"
    );
    assert!(
        origin_allowlist(lan, false)
            .iter()
            .all(|origin| origin.starts_with("http://")),
        "明文档位下来源为 http://"
    );
}

/// TLS 正向路径：`GET /api/sessions` 经受信握手返回 200 与 JSON。
#[test]
fn tls_serves_api_over_verified_handshake() {
    let server = spawn_tls_test_server();
    let mut client = tls_connect(server.addr, &server.cert);
    client
        .stream
        .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .expect("写请求");
    let (head, body) = read_http_response(&mut client.stream);
    assert!(head.starts_with("HTTP/1.1 200"), "响应头：{head}");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("JSON 响应体");
    assert_eq!(json["schema_version"], SCHEMA_VERSION);
    assert_eq!(json["sessions"], serde_json::json!([]));
}

/// TLS 下 WebSocket 升级（101）与双向帧通路（ping→pong、事件广播）均工作。
#[test]
fn tls_websocket_upgrade_and_frame_roundtrip() {
    let server = spawn_tls_test_server();
    whcode_store::create_session_with_id(&server.conn, "S-1", "TLS 订阅", "active", 1_000)
        .expect("创建会话");
    let mut client = tls_connect(server.addr, &server.cert);
    // RFC 6455 §1.3 的示例 nonce：公开测试向量，不是凭据。
    let handshake_sample = "dGhlIHNhbXBsZSBub25jZQ==";
    client
        .stream
        .write_all(
            format!(
                "GET /ws HTTP/1.1\r\nhost: localhost\r\nsec-websocket-key: {handshake_sample}\r\n\r\n"
            )
            .as_bytes(),
        )
        .expect("写握手请求");
    let head = read_http_head(&mut client.stream);
    assert!(head.starts_with("HTTP/1.1 101"), "握手必须 101：{head}");
    assert!(
        head.contains(accept_key(handshake_sample).as_str()),
        "Sec-WebSocket-Accept 必须匹配（ws 协议字节不得改动）：{head}"
    );

    // 客户端发一帧掩码 ping，服务端回 pong（双向明文通路）。
    let mask = [0x01u8, 0x02, 0x03, 0x04];
    let mut ping = vec![0x89u8, 0x80 | 4];
    ping.extend_from_slice(&mask);
    for (index, byte) in b"ping".iter().enumerate() {
        ping.push(byte ^ mask[index % 4]);
    }
    client.stream.write_all(&ping).expect("写 ping 帧");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf: Vec<u8> = Vec::new();
    let mut saw_pong = false;
    while let Some((opcode, payload)) = read_server_frame(&mut buf, &mut client.stream, deadline) {
        if opcode == 0xA {
            assert_eq!(payload, b"ping");
            saw_pong = true;
            break;
        }
    }
    assert!(saw_pong, "TLS 下必须收到 pong（双向通路）");

    // 广播：写一条事件 → 收一帧文本事件。
    seed_event(&server.conn, "S-1", 1, r#"{"n":1}"#);
    let deadline = Instant::now() + Duration::from_secs(5);
    let (opcode, payload) = read_server_frame(&mut buf, &mut client.stream, deadline)
        .expect("TLS 订阅者必须收到广播帧");
    assert_eq!(opcode, 0x1, "广播帧应为文本帧");
    let event: serde_json::Value = serde_json::from_slice(&payload).expect("帧载荷为 JSON");
    assert_eq!(event["seq"].as_i64(), Some(1));
}

/// 10 个客户端并发握手/请求：服务循环单线程有界推进，无死锁、全部 200。
#[test]
fn ten_tls_clients_handshake_and_request_interleaved() {
    let server = spawn_tls_test_server();
    let cert = server.cert.clone();
    let addr = server.addr;
    let mut handles = Vec::new();
    for index in 0..10 {
        let cert = cert.clone();
        handles.push(
            std::thread::Builder::new()
                .name(format!("tls-client-{index}"))
                .spawn(move || {
                    let mut client = tls_connect(addr, &cert);
                    client
                        .stream
                        .write_all(
                            format!(
                                "GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\
                                 x-test-index: {index}\r\n\r\n"
                            )
                            .as_bytes(),
                        )
                        .expect("写请求");
                    let (head, body) = read_http_response(&mut client.stream);
                    assert!(head.starts_with("HTTP/1.1 200"), "第 {index} 个：{head}");
                    let json: serde_json::Value =
                        serde_json::from_slice(&body).expect("JSON 响应体");
                    assert_eq!(json["schema_version"], SCHEMA_VERSION);
                })
                .expect("启动客户端线程"),
        );
    }
    for handle in handles {
        handle.join().expect("客户端线程必须正常结束（无死锁）");
    }
}

/// 分片 ClientHello（逐字节写）在真实服务循环上仍能握手并完成请求。
#[test]
fn fragmented_client_hello_is_accepted_by_serve_loop() {
    let server = spawn_tls_test_server();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(server.cert.clone()).expect("加入信任根");
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(rustls::DEFAULT_VERSIONS)
    .expect("客户端协议版本")
    .with_root_certificates(roots)
    .with_no_client_auth();
    let session = rustls::ClientConnection::new(
        Arc::new(config),
        ServerName::try_from("localhost").expect("服务器名"),
    )
    .expect("客户端会话");
    let mut session = session;
    // 首飞（ClientHello）先取到内存缓冲，随后逐字节写出（真实分片）。
    let mut first: Vec<u8> = Vec::new();
    loop {
        match session.write_tls(&mut first) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => panic!("取 ClientHello 首飞失败：{err}"),
        }
    }
    assert!(!first.is_empty(), "ClientHello 首飞不得为空");
    let mut tcp = TcpStream::connect(server.addr).expect("连接");
    tcp.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("读超时");
    tcp.set_write_timeout(Some(Duration::from_secs(5)))
        .expect("写超时");
    // 每 16 字节小睡 1 ms：保留真实分片，同时把总时长压到高负载下也不会被
    // 调度抖动拉长到撞上服务端空闲上限的量级。
    for (index, byte) in first.iter().enumerate() {
        tcp.write_all(std::slice::from_ref(byte))
            .expect("逐字节写 ClientHello");
        if index % 16 == 15 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let mut stream = rustls::StreamOwned::new(session, tcp);
    stream
        .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .expect("写请求");
    let (head, body) = read_http_response(&mut stream);
    assert!(head.starts_with("HTTP/1.1 200"), "响应头：{head}");
    assert!(!body.is_empty(), "响应体不得为空");
}

/// 非法/超大 ClientHello：连接被关闭，服务循环仍存活（后续 TLS 请求成功）。
#[test]
fn invalid_client_hello_closes_connection_and_server_survives() {
    let server = spawn_tls_test_server();
    let mut raw = TcpStream::connect(server.addr).expect("连接");
    raw.set_read_timeout(Some(Duration::from_millis(200)))
        .expect("读超时");
    let mut garbage = vec![0x16u8, 0x03, 0x01, 0xFF, 0xFF];
    garbage.extend(std::iter::repeat_n(0xAAu8, 64 * 1024));
    {
        let _value = raw.write_all(&garbage);
    }
    assert!(
        wait_for_close(&mut raw, Duration::from_secs(10)),
        "非法握手必须关闭连接（不无限等待）"
    );

    // 服务循环仍存活：新 TLS 客户端可以完成请求。
    let mut client = tls_connect(server.addr, &server.cert);
    client
        .stream
        .write_all(b"GET /api/sessions HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .expect("写请求");
    let (head, _) = read_http_response(&mut client.stream);
    assert!(head.starts_with("HTTP/1.1 200"), "服务循环必须存活：{head}");
}

/// 长时间不完成握手：在既有 5 s 空闲上限内被关闭（无法回 400）。
#[test]
fn tls_handshake_timeout_closes_connection() {
    let server = spawn_tls_test_server();
    let mut raw = TcpStream::connect(server.addr).expect("连接");
    raw.set_read_timeout(Some(Duration::from_millis(200)))
        .expect("读超时");
    // 只发半截 ClientHello 头，随后沉默。
    raw.write_all(&[0x16, 0x03, 0x01, 0x00]).expect("写半截头");
    assert!(
        wait_for_close(&mut raw, Duration::from_secs(9)),
        "握手必须在上限（5 s）附近被终止"
    );
}

/// 启用档位在证书库不可用时拒绝启动（错误列出 `--tls off` 与路径）；`off` 不触碰证书库。
#[test]
fn enabled_modes_refuse_to_start_when_cert_store_unusable() {
    let dir = TempDir::new("tls-unusable");
    std::fs::create_dir_all(dir.path.join(".whcode")).expect("创建 .whcode");
    std::fs::write(dir.path.join(".whcode").join("certs"), b"occupied").expect("占用证书库目录名");

    let err = prepare_tls(
        &dir.path,
        InboundMode::Builtin,
        &["localhost".to_string()],
        1_793_000_000_000,
    )
    .expect_err("证书库不可用必须拒绝启动");
    assert!(
        err.message.contains("--tls off"),
        "错误必须给出显式退路：{}",
        err.message
    );
    assert!(err.message.contains("certs"), "{}", err.message);

    // 明文档位不触碰证书库：同一不可写工作区也能通过。
    assert!(
        prepare_tls(
            &dir.path,
            InboundMode::Off,
            &["localhost".to_string()],
            1_793_000_000_000
        )
        .expect("off 不初始化证书库")
        .is_none()
    );
}

/// z.F.028／FR-826：serve 并发上限解析——缺省／空／非法回落默认，越界钳制 1..=8。
#[test]
fn max_active_turns_from_parses_and_clamps() {
    assert_eq!(max_active_turns_from(None), MAX_ACTIVE_TURNS);
    assert_eq!(max_active_turns_from(Some("")), MAX_ACTIVE_TURNS);
    assert_eq!(max_active_turns_from(Some("abc")), MAX_ACTIVE_TURNS);
    assert_eq!(max_active_turns_from(Some("0")), 1);
    assert_eq!(max_active_turns_from(Some("3")), 3);
    assert_eq!(max_active_turns_from(Some(" 5 ")), 5);
    assert_eq!(max_active_turns_from(Some("99")), 8);
}
