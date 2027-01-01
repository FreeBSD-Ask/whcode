//! serve.rs 测试尾部（TLS 档位、路由与 ADR-058 用例 7—11；从 `mod tests` 拆出，SA-002）。

use super::*;

/// `external` 档位缺材料：拒绝启动且错误含文件路径与上传入口（不静默降级明文）。
#[test]
fn external_mode_without_uploaded_material_is_refused() {
    let dir = TempDir::new("tls-external-missing");
    let paths = CertPaths::for_workspace(&dir.path);
    std::fs::create_dir_all(&paths.dir).expect("创建证书库目录");
    std::fs::write(
        paths.settings(),
        br#"{"schema_version":1,"outbound":"builtin","inbound":"external"}"#,
    )
    .expect("写设置");

    let err = prepare_tls(
        &dir.path,
        InboundMode::External,
        &["localhost".to_string()],
        1_793_000_000_000,
    )
    .expect_err("外部证书缺失必须拒绝启动");
    assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
    assert!(
        err.message.contains("server-cert.pem"),
        "错误必须指明缺失文件：{}",
        err.message
    );
    assert!(
        err.message.contains("--tls off"),
        "错误必须给出显式退路：{}",
        err.message
    );
    assert!(
        err.message.contains("settings/certs"),
        "错误必须给出上传入口：{}",
        err.message
    );
}

/// 默认 `builtin`：初始化即生成材料、可构造配置并给出 64 位十六进制指纹。
#[test]
fn builtin_mode_prepares_material_and_fingerprint() {
    let dir = TempDir::new("tls-builtin");
    let now_ms = 1_793_000_000_000u64;
    let config = prepare_tls(
        &dir.path,
        InboundMode::Builtin,
        &["localhost".to_string()],
        now_ms,
    )
    .expect("默认档位必须可准备好材料")
    .expect("builtin 必须返回服务端配置");
    assert!(Arc::strong_count(&config) >= 1);

    let paths = CertPaths::for_workspace(&dir.path);
    for path in [paths.server_cert(), paths.server_key(), paths.settings()] {
        assert!(path.is_file(), "{} 必须存在", path.display());
    }
    let status = whcode_app::cert::status(&paths, now_ms).expect("读取状态");
    let sha256 = status.inbound.sha256.expect("必须给出证书指纹");
    assert_eq!(sha256.len(), 64, "指纹必须是 64 位十六进制：{sha256}");
    assert!(status.inbound.cert_present && status.inbound.key_present);
}

/// 测试用临时目录（Drop 清理；不写入仓库）。
pub(super) struct TempDir {
    pub(super) path: std::path::PathBuf,
}

impl TempDir {
    pub(super) fn new(_tag: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let _seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let path = whcode_platform::testing::temp_file_path("whcode-serve-tls-", "")
            .expect("创建临时路径");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let path_checked = path.display().to_string();
        if path_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let path = std::path::PathBuf::from(path_checked);
        let _cleanup = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("创建测试目录");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_dir_all(&self.path);
    }
}

// ── ADR-058 §2.8.8 用例 7—11（桩 Provider 剧本驱动）──────────────────────

/// 用例 7—11 的桩工厂：返回 [`StubProvider`] 剧本（不触网、不起常驻线程）。
///
/// `hold` 在 `create` 内睡眠——工厂由 turn 工作线程在**持有连接锁之后**调用，
/// 因此 `hold` 就是确定性的“turn 进行中”窗口（用例 8 的降级探测依赖它）。
struct RelayStubFactory {
    steps: Vec<whcode_llm::provider::StubStep>,
    hold: Duration,
}

impl whcode_app::llm::ProviderFactory for RelayStubFactory {
    fn create(
        &self,
        _profile: &whcode_llm::http::profile::ProviderProfile,
    ) -> Result<Box<dyn whcode_llm::Provider>, whcode_domain::WhError> {
        if !self.hold.is_zero() {
            std::thread::sleep(self.hold);
        }
        Ok(Box::new(StubProvider::with_script(self.steps.clone())))
    }
}

/// 用例 7—11 的接线安全上下文：剖面名 `p` ＋ 剧本工厂。
fn relay_security(steps: Vec<whcode_llm::provider::StubStep>, hold: Duration) -> ServeSecurity {
    let profile: whcode_llm::http::profile::ProviderProfile = serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                "model":"test-model","auth":{"type":"none"}}"#,
    )
    .expect("剖面");
    ServeSecurity {
        llm: Arc::new(crate::llm_provider::ServeLlm {
            registry: Some(
                whcode_app::llm::ProviderRegistry::from_profiles(vec![profile]).expect("注册表"),
            ),
            registry_error: None,
            factory: Arc::new(RelayStubFactory { steps, hold }),
            cancel_dir: whcode_app::llm::cancel_dir_from_env(),
            shell: None,
            lsp: None,
            subagents: true,
            mcp_cache: Arc::new(whcode_mcp::ToolCatalogCache::new()),
        }),
        ..ServeSecurity::loopback()
    }
}

/// 单步剧本：按给定正文逐块流式，终止原因 `stop`。
fn chunk_script(chunks: &[&str]) -> Vec<whcode_llm::provider::StubStep> {
    vec![whcode_llm::provider::StubStep {
        chunks: chunks.iter().map(|chunk| (*chunk).to_string()).collect(),
        finish_reason: "stop".to_string(),
        tool_calls: Vec::new(),
    }]
}

/// 已建会话的内存工作区（两条路径各用一份，避免互相污染）。
fn seeded_session(session: &str, title: &str) -> Connection {
    let conn = migrated_memory_conn();
    whcode_store::create_session_with_id(&conn, session, title, "active", 1_000).expect("创建会话");
    conn
}

/// `/api/llm/run` 的原始请求字节（`Host` 用回环，Origin 语义同既有用例）。
fn llm_run_request(body: &str) -> Vec<u8> {
    raw_request(&format!(
        "POST /api/llm/run HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\n\
             content-length: {}\r\n\r\n{body}",
        body.len()
    ))
}

/// 用例 7／11 的忽略项：时间与耗时随运行时刻、调度与机器负载变化，两条路径不共享
/// 时钟，不可能同值。除此之外的字段必须逐字段一致（I5：只允许增值在 WS 帧）。
const NONDETERMINISTIC_KEYS: [&str; 4] = ["latency_ms", "ts_ms", "duration_ms", "elapsed_ms"];

/// 递归剔除忽略项（信封、事件 payload 共用）。
fn strip_nondeterministic(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for key in NONDETERMINISTIC_KEYS {
                map.remove(key);
            }
            for child in map.values_mut() {
                strip_nondeterministic(child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                strip_nondeterministic(item);
            }
        }
        _ => {}
    }
}

/// 读会话消息（读面与 `/chat`、`/api/llm/conversation` 同源：`conversation_tail`）。
fn conversation_of(conn: &Connection, session: &str) -> Vec<(String, String)> {
    let actor = actor_with_all_capabilities("tester");
    whcode_app::llm::conversation_tail(
        conn,
        &whcode_app::DefaultPolicy,
        &actor,
        session,
        whcode_app::llm::MAX_CONVERSATION_TAIL,
    )
    .expect("读会话尾部")
    .into_iter()
    .map(|entry| (entry.role, entry.content))
    .collect()
}

/// 读事件表（按 seq 升序；只取与确定性无关的时间列之外的字段，`ts` 列不取）。
fn event_rows(conn: &Connection, session: &str) -> Vec<serde_json::Value> {
    let mut statement = conn
        .prepare(
            "SELECT kind, request_id, tool_call_id, CAST(CAST(payload_json AS JSON) AS VARCHAR)
                   FROM events WHERE session_id = ? ORDER BY seq",
        )
        .expect("准备事件查询");
    let rows = statement
        .query_map([session], |row| {
            let payload: String = row.get(3)?;
            let mut payload: serde_json::Value =
                serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null);
            strip_nondeterministic(&mut payload);
            Ok(serde_json::json!({
                "kind": row.get::<_, String>(0)?,
                "request_id": row.get::<_, Option<String>>(1)?,
                "tool_call_id": row.get::<_, Option<String>>(2)?,
                "payload": payload,
            }))
        })
        .expect("查询事件");
    rows.collect::<Result<Vec<_>, _>>().expect("逐行读取")
}

/// 某会话的事件 seq 列表（升序）——用例 9 的“不丢事件”判据取数。
fn session_seqs(conn: &Connection, session: &str) -> Vec<i64> {
    let mut statement = conn
        .prepare("SELECT seq FROM events WHERE session_id = ? ORDER BY seq")
        .expect("准备 seq 查询");
    statement
        .query_map([session], |row| row.get(0))
        .expect("查询 seq")
        .collect::<Result<Vec<_>, _>>()
        .expect("读取 seq")
}

/// 会话的消息序号（`messages.id` 为 `MSG-<seq>`，与事件共用同一序号池）。
fn session_message_seqs(conn: &Connection, session: &str) -> Vec<i64> {
    let mut statement = conn
        .prepare("SELECT id FROM messages WHERE session_id = ? AND id LIKE 'MSG-%'")
        .expect("准备消息序号查询");
    let mut seqs: Vec<i64> = statement
        .query_map([session], |row| {
            let id: String = row.get(0)?;
            Ok(id
                .strip_prefix("MSG-")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or_default())
        })
        .expect("查询消息序号")
        .collect::<Result<Vec<_>, _>>()
        .expect("读取消息序号");
    seqs.sort_unstable();
    seqs
}

/// 拆分 `Phase::Writing` 的原始响应字节（状态行 ＋ 按 `content-length` 截取的体）。
fn split_http_response(bytes: &[u8]) -> (String, Vec<u8>) {
    let end = find_subsequence(bytes, b"\r\n\r\n").expect("响应头不完整");
    let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let length = header_content_length(&bytes[..end]);
    let body = bytes[end + 4..(end + 4 + length).min(bytes.len())].to_vec();
    (head, body)
}

/// 一对已建立的明文连接：（服务端侧连接, 测试侧对端流）。
///
/// 与 [`dummy_client`] 的差别只在保留对端：用例 9 需要从测试线程读服务端写出的帧。
fn client_pair() -> (Client, TcpStream) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定占位连接");
    let addr = listener.local_addr().expect("读取占位端口");
    let peer = TcpStream::connect(addr).expect("连接占位服务端");
    let (stream, _) = listener.accept().expect("接受占位连接");
    stream.set_nonblocking(true).expect("占位连接非阻塞");
    peer.set_read_timeout(Some(Duration::from_millis(100)))
        .expect("对端读超时");
    let peer_addr = stream.peer_addr().expect("占位连接对端地址");
    (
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
            csp: super::super::panels::security_policy(&[]),
        },
        peer,
    )
}

/// 起一个真实服务循环，安全上下文由调用方注入（`spawn_loop_server` 的桩版）。
fn spawn_loop_server_with(security: ServeSecurity) -> TestServer {
    let conn = migrated_memory_conn();
    let server_conn = conn.try_clone().expect("克隆内存库连接");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定随机端口");
    let addr = listener.local_addr().expect("读取端口");
    let actor = actor_with_all_capabilities("test-web");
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
                None,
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

/// 一次阻塞式 HTTP 探测：返回（状态行, 体, 头原文）。
fn http_probe(addr: SocketAddr, request: &str) -> (String, Vec<u8>, String) {
    let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("读超时");
    stream.write_all(request.as_bytes()).expect("写探测请求");
    let (head, body) = read_http_response(&mut stream);
    let status = head.lines().next().unwrap_or("").to_string();
    (status, body, head)
}

/// 归档目录（工作区根下的 `artifacts/turn-ws-relay-2026-11-09`，见该目录 README）。
fn relay_artifact_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("工作区根")
        .join("artifacts/turn-ws-relay-2026-11-09")
}

/// 写一份归档 JSON 并打印路径（只有显式运行的实验用例会走到这里）。
fn write_relay_artifact(name: &str, value: &serde_json::Value) {
    let dir = relay_artifact_dir();
    std::fs::create_dir_all(&dir).expect("创建归档目录");
    let path = dir.join(name);
    std::fs::write(
        &path,
        serde_json::to_string_pretty(value).expect("归档 JSON") + "\n",
    )
    .expect("写归档文件");
    println!("归档已写入 {}", path.display());
}

/// 轮询 `GET /api/sessions` 直到触库路径降级为 503（turn 持锁窗口的确定性判据）。
///
/// 不能靠固定睡眠：单线程服务循环要先接受并解析 `POST /api/llm/run` 才 spawn 工作
/// 线程，固定等待会在“尚未进入 turn”时探测到 200。降级本身就是要断言的信号。
fn wait_until_busy(addr: SocketAddr, deadline: Duration) -> (String, Vec<u8>, String) {
    let end = Instant::now() + deadline;
    loop {
        let probe = http_probe(
            addr,
            "GET /api/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
        );
        if probe.0.split_whitespace().nth(1) == Some("503") {
            return probe;
        }
        assert!(
            Instant::now() < end,
            "turn 持锁窗口内触库路径必须降级为 503，实测：{}",
            probe.0
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 发起第二个 turn，并在**确认受理**后返回连接。
///
/// 并发槽位只有 `MAX_ACTIVE_TURNS` 个：前一个 turn 已流完正文但尚未释放槽位时，
/// 紧接着的 POST 会被 503 拒绝——这不是产品缺陷，而是“窗口内恰好满了”。测试若把
/// 被拒的请求当作“正在持锁”，随后探测 `GET /api/sessions` 会一直 200（没有 turn 在跑），
/// 在慢机器（CI 的 arm64 runner）上表现为假失败。故这里：503 重试；无响应＝已受理
/// （拦截路径在 turn 结束时才回信封）；其他响应视为真实错误。
fn post_turn_until_accepted(addr: SocketAddr, body: &str, deadline: Instant) -> TcpStream {
    loop {
        assert!(
            Instant::now() < deadline,
            "第二个 turn 在预算内未被受理（并发槽位始终未释放？）"
        );
        let mut stream = TcpStream::connect(addr).expect("连接测试服务器");
        stream
            .set_read_timeout(Some(Duration::from_millis(150)))
            .expect("读超时");
        stream
            .write_all(&llm_run_request(body))
            .expect("写第二个 turn 请求");
        let mut probe = [0u8; 32];
        match stream.read(&mut probe) {
            Ok(0) => {}
            Ok(read) => {
                let line = String::from_utf8_lossy(&probe[..read]);
                if line.starts_with("HTTP/1.1 503") {
                    // 槽位未释放：关闭本次连接，稍后重试。
                } else if line.starts_with("HTTP/1.1 200") {
                    return stream;
                } else {
                    panic!("第二个 turn 被拒绝：{line}");
                }
            }
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                // 无响应＝请求已被受理，turn 正在运行（信封在结束时才返回）。
                stream
                    .set_read_timeout(Some(Duration::from_secs(20)))
                    .expect("读超时");
                return stream;
            }
            // EINTR：信号中断读不是失败（FreeBSD 上实测出现，run 43327197256）。
            // 关闭本次探测连接、按预算重试，不把中断当成真实错误。
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => panic!("读取第二个 turn 响应失败：{err}"),
        }
        drop(stream);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// 清理本用例用到的 turn/取消标记（显式取消目录；避免上次异常退出的残留把下一次
/// 运行判成“已有活跃 turn”——残留本身就是测试基建的噪声，不是产品行为）。
fn clear_relay_markers(sessions: &[&str], request_ids: &[&str]) {
    let dir = whcode_app::llm::cancel_dir_from_env();
    for session in sessions {
        let _cleanup = std::fs::remove_file(dir.join(format!("turn-{session}.live")));
    }
    for request_id in request_ids {
        let _cleanup = std::fs::remove_file(dir.join(format!("{request_id}.live")));
        let _cleanup = std::fs::remove_file(dir.join(format!("{request_id}.cancel")));
    }
}

/// 用例 7：拦截路径（WS 逐块 relay）与同步路径逐字段一致。
///
/// 同一剧本（三块正文）在两条入口各跑一遍，比对（a）HTTP 信封、（b）`messages` 读面
/// （与 `/chat` 同源）、（c）`events` 表（`kind`/`request_id`/`tool_call_id`/`payload`，
/// 按 `seq` 升序），并验证逐块 relay 帧拼回的正文与信封 `text` 相同。忽略项只有
/// [`NONDETERMINISTIC_KEYS`]（时间戳与耗时），理由见该常量文档。
#[test]
fn turn_intercept_envelope_matches_sync_path_field_by_field() {
    const SESSION: &str = "S-REL-7";
    let body =
        r#"{"session":"S-REL-7","provider":"p","prompt":"逐块一致性","request_id":"R-REL-7"}"#;
    let raw = llm_run_request(body);
    let request = api::parse_request(&raw).expect("解析请求");
    let actor = actor_with_all_capabilities("tester");
    let security = relay_security(chunk_script(&["甲", "乙", "丙"]), Duration::ZERO);

    // ── 同步路径：api 路由直调 run_turn（serve 未拦截时的口径）──
    let mut sync_conn = seeded_session(SESSION, "同步路径");
    let sync_llm = security.llm.context();
    let no_origins: Vec<&str> = Vec::new();
    let sync_response = api::handle_request_with_llm(
        &mut sync_conn,
        false,
        None,
        &no_origins,
        &request,
        &actor,
        None,
        &security.default_locale,
        None,
        Some(&sync_llm),
        None,
        None,
    );
    assert_eq!(
        sync_response.status,
        200,
        "同步路径必须 200：{}",
        String::from_utf8_lossy(&sync_response.body)
    );
    let sync_value: serde_json::Value =
        serde_json::from_slice(&sync_response.body).expect("信封为 JSON");

    // ── 拦截路径：turn_intercept → TurnPending → drain_turn_pending 收敛信封──
    let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "拦截路径")));
    let slots = turn_slots();
    let TurnIntercept::Pending(mut reply) = turn_intercept(
        &turn_conn,
        &actor,
        &security,
        None,
        &request,
        &slots,
        None,
        &security.steer,
    ) else {
        panic!("LLM 已接线必须转入工作线程拦截");
    };
    let pending = reply.turn_pending.take().expect("通道组");
    let mut initiator = dummy_client();
    initiator.phase = Phase::TurnPending {
        session: pending.session,
        request_id: pending.request_id,
        progress: pending.progress,
        done: pending.done,
        worker: pending.worker,
        dropped: pending.dropped,
    };
    let mut clients = [initiator];
    let mut state = BroadcastState::new();
    // 注册一个“不接 socket”的订阅者：relay 帧留在队列里，供本用例逐帧核对。
    let subscriber = state.register().expect("订阅者");
    let mut progressed = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !matches!(&clients[0].phase, Phase::Writing { .. }) {
        assert!(
            Instant::now() < deadline,
            "拦截路径必须在 30 s 内收敛为响应写出"
        );
        let (subagent_spawn_tx, _subagent_spawn_rx) =
            std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
        drain_turn_pending(
            &mut clients,
            &mut state,
            &mut progressed,
            &subagent_spawn_tx,
        );
        if !matches!(&clients[0].phase, Phase::Writing { .. }) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let Phase::Writing { buf, .. } = &clients[0].phase else {
        unreachable!("上方循环条件已判定为 Writing");
    };
    let (head, intercept_body) = split_http_response(buf);
    assert!(head.starts_with("HTTP/1.1 200"), "拦截路径状态行：{head}");
    let head_content_type = head
        .lines()
        .find_map(|line| line.strip_prefix("content-type: ").map(str::trim));
    assert_eq!(
        sync_response.header("content-type"),
        head_content_type,
        "两条路径的 content-type 必须一致"
    );
    let intercept_value: serde_json::Value =
        serde_json::from_slice(&intercept_body).expect("信封为 JSON");

    // (a) 信封逐字段一致。
    let mut sync_envelope = sync_value.clone();
    let mut intercept_envelope = intercept_value.clone();
    strip_nondeterministic(&mut sync_envelope);
    strip_nondeterministic(&mut intercept_envelope);
    assert_eq!(
        sync_envelope, intercept_envelope,
        "拦截路径与同步路径的信封必须同字段同值（I5）"
    );
    assert_eq!(intercept_value["text"].as_str(), Some("甲乙丙"));

    // (b) messages 与 (c) events 逐字段一致。
    let guard = turn_conn.lock_or_recover();
    let intercept_messages = conversation_of(&guard, SESSION);
    let intercept_events = event_rows(&guard, SESSION);
    drop(guard);
    assert_eq!(
        conversation_of(&sync_conn, SESSION),
        intercept_messages,
        "messages 必须逐字段一致"
    );
    assert_eq!(
        event_rows(&sync_conn, SESSION),
        intercept_events,
        "events 必须逐字段一致（时间列 ts 与 *_ms 已按忽略项剔除）"
    );
    assert!(
        !intercept_events.is_empty(),
        "事件表不得为空（否则一致性断言无意义）"
    );

    // (d) WS 逐块 relay：帧拼回的正文等于同一信封的 text，且带会话与请求标识。
    let mut relayed: Vec<serde_json::Value> = Vec::new();
    while let Some(frame) = state
        .queue_mut(subscriber)
        .and_then(whcode_web::broadcast::ClientQueue::pop)
    {
        // 广播队列里是已编码的 WS 帧（服务端→客户端，不掩码）：先剥帧头再解析。
        let (header_len, total, opcode) =
            try_parse_server_frame(&frame).expect("relay 帧必须是完整的 WS 帧");
        assert_eq!(opcode, 0x1, "relay 帧必须是文本帧（RFC 6455）");
        assert_eq!(total, frame.len(), "单条队列项不得夹带多帧或残余字节");
        relayed.push(serde_json::from_slice(&frame[header_len..total]).expect("relay 帧为 JSON"));
    }
    let chunk_frames: Vec<&serde_json::Value> = relayed
        .iter()
        .filter(|frame| frame["type"] == "llm.chunk")
        .collect();
    assert_eq!(chunk_frames.len(), 3, "三块正文必须逐块下发");
    let relayed_text: String = chunk_frames
        .iter()
        .map(|frame| frame["delta"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        Some(relayed_text.as_str()),
        intercept_value["text"].as_str(),
        "逐块 relay 必须拼回与信封相同的正文"
    );
    for frame in &chunk_frames {
        assert_eq!(frame["session"], SESSION);
        assert_eq!(frame["request_id"], "R-REL-7");
    }
    assert!(
        relayed.iter().all(|frame| frame["type"] != "llm.loss"),
        "本用例无丢帧，不得出现 llm.loss"
    );
}

/// z.A.001／FR-810：普通发送的 Goal 意图走命令面（不启动 turn）；`/compact` 与
/// `/side` 走手动压缩与选区副会话原语（接线完成，返回结构化 JSON）。
#[test]
fn intent_dispatch_routes_non_text_submissions_to_commands() {
    const SESSION: &str = "S-INTENT-1";
    let actor = actor_with_all_capabilities("tester");
    let security = relay_security(
        chunk_script(&["上下文摘要：交付对齐要点与日志结论"]),
        Duration::ZERO,
    );

    let dispatch = |body: &str| -> (u16, serde_json::Value) {
        let raw = llm_run_request(body);
        let request = api::parse_request(&raw).expect("解析请求");
        let mut conn = seeded_session(SESSION, "意图分派");
        // 预置一段可折叠历史（user 锚点 + assistant 回复），让 `/compact` 有可压缩的
        // 中段；其余意图不受影响（Goal 读目标状态、副会话新建子会话）。
        whcode_store::turn::append_turn(
            &mut conn,
            SESSION,
            &[],
            &[
                whcode_store::turn::TurnMessageDraft {
                    role: "user",
                    content: "任务锚点：交付对齐".to_string(),
                    token_count: Some(8),
                    parent_id: None,
                    tool_call_id: None,
                    tool_calls_json: None,
                },
                whcode_store::turn::TurnMessageDraft {
                    role: "assistant",
                    content: "先看日志再动手".to_string(),
                    token_count: Some(8),
                    parent_id: None,
                    tool_call_id: None,
                    tool_calls_json: None,
                },
            ],
        )
        .expect("预置可折叠历史");
        let turn_conn = Arc::new(Mutex::new(conn));
        let TurnIntercept::Command(reply) = turn_intercept(
            &turn_conn,
            &actor,
            &security,
            None,
            &request,
            &turn_slots(),
            None,
            &security.steer,
        ) else {
            panic!("非文本意图必须走命令分派：{body}");
        };
        (
            reply.response.status,
            serde_json::from_slice(&reply.response.body).expect("命令回复为 JSON"),
        )
    };

    let (status, value) = dispatch(&format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"/goal 交付对齐"}}"#
    ));
    assert_eq!(
        status,
        200,
        "Goal 命令必须落命令面：{}",
        String::from_utf8_lossy(value.to_string().as_bytes())
    );
    assert_eq!(value["intent"], "sendGoalCommand");
    assert_eq!(value["goal"]["text"], "交付对齐");

    let (status, value) = dispatch(&format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"/compact"}}"#
    ));
    assert_eq!(
        status,
        200,
        "手动压缩接线后必须成功：{}",
        String::from_utf8_lossy(value.to_string().as_bytes())
    );
    assert!(
        value["applied"].is_string(),
        "压缩必须回执已应用策略：{value}"
    );

    let (status, value) = dispatch(&format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"/side 看看这段"}}"#
    ));
    assert_eq!(
        status,
        200,
        "选区副会话接线后必须成功：{}",
        String::from_utf8_lossy(value.to_string().as_bytes())
    );
    assert_eq!(value["intent"], "createSelectionSideSession");
    assert!(
        value["session_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("S-")),
        "副会话必须返回子会话 ID：{value}"
    );
    assert_eq!(value["parent_session_id"], SESSION);
}

/// z.A.001：编辑重发带回 `editOriginalKind` 时按 4.2.0 兼容规则解析——原消息是
/// Goal、新文本是 bare objective 时保持 Goal（走命令面），不启动纯文本 turn。
#[test]
fn edit_replacement_kind_resolves_from_body_and_keeps_goal() {
    const SESSION: &str = "S-INTENT-2";
    let actor = actor_with_all_capabilities("tester");
    let security = relay_security(chunk_script(&["甲"]), Duration::ZERO);
    let body = format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"继续交付","editOriginalKind":"sendGoalCommand"}}"#
    );
    let raw = llm_run_request(&body);
    let request = api::parse_request(&raw).expect("解析请求");
    let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "编辑意图")));
    let TurnIntercept::Command(reply) = turn_intercept(
        &turn_conn,
        &actor,
        &security,
        None,
        &request,
        &turn_slots(),
        None,
        &security.steer,
    ) else {
        panic!("bare objective 替换 Goal 必须走命令面，不启动纯文本 turn");
    };
    assert_eq!(reply.response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&reply.response.body).expect("JSON");
    assert_eq!(value["intent"], "sendGoalCommand");
    assert_eq!(value["goal"]["text"], "继续交付");
}

/// z.A.001：编辑重发解析为普通文本时正常启动 turn（`TurnStarted` 载荷携带
/// `replacementKind`，投影 v7 据此标记“已编辑”；分派不拦文本意图）。
#[test]
fn edit_replacement_text_starts_turn() {
    const SESSION: &str = "S-INTENT-3";
    let actor = actor_with_all_capabilities("tester");
    let security = relay_security(chunk_script(&["甲"]), Duration::ZERO);
    let body = format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"改过的输入","editOriginalKind":"sendText"}}"#
    );
    let raw = llm_run_request(&body);
    let request = api::parse_request(&raw).expect("解析请求");
    let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "编辑文本")));
    let intercept = turn_intercept(
        &turn_conn,
        &actor,
        &security,
        None,
        &request,
        &turn_slots(),
        None,
        &security.steer,
    );
    assert!(
        matches!(intercept, TurnIntercept::Pending(..)),
        "文本替换意图必须启动 turn（标记进 TurnStarted 载荷）"
    );
}

/// 用例 8：三指标端到端——首帧 delta 延迟、turn 期间三路径响应码、`event_missing == 0`。
///
/// 归档：设 `WHCODE_TURN_WS_RELAY_ARCHIVE=<目录>` 时把原始测量写成
/// `turn-ws-relay-e2e.json`（默认不写，测试不依赖环境变量，亦不污染工作树）；
/// 命令见 `artifacts/turn-ws-relay-2026-11-09/README.md`。
#[test]
fn turn_ws_relay_first_delta_busy_codes_and_event_missing() {
    let steps = chunk_script(&["首", "次", "末"]);
    // 工厂持锁 900 ms：足够完成 turn 期间的降级探测，又短于测试预算。
    let security = relay_security(steps, Duration::from_millis(900));
    clear_relay_markers(&["S-REL-8A", "S-REL-8B"], &["R-REL-8A", "R-REL-8B"]);
    let server = spawn_loop_server_with(security);
    whcode_store::create_session_with_id(&server.conn, "S-REL-8A", "指标", "active", 1_000)
        .expect("创建会话 A");
    whcode_store::create_session_with_id(&server.conn, "S-REL-8B", "取消", "active", 1_001)
        .expect("创建会话 B");
    let mut subscriber = ws_connect(server.addr);

    // ── 指标 (a)：从发起到收到首个 llm.chunk 的毫秒数 ──
    let body_a =
        r#"{"session":"S-REL-8A","provider":"p","prompt":"三指标","request_id":"R-REL-8A"}"#;
    let mut poster = TcpStream::connect(server.addr).expect("连接测试服务器");
    poster
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("读超时");
    let started = Instant::now();
    poster
        .write_all(&llm_run_request(body_a))
        .expect("写 turn 请求");

    // ── 指标 (b)：turn 持锁窗口内的降级清单（ADR-058 §2.3／§3.1）──
    // 判据：触库路径 503；首页返回**未注入业务数据**的外壳 200（静态模板不触库，
    // §3.1 已写明“页面壳与静态资源仍可取”）；`/ws` 握手可达。
    let api = wait_until_busy(server.addr, Duration::from_secs(10));
    let home = http_probe(server.addr, "GET / HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
    let ws_probe = ws_connect(server.addr); // 内部断言 101
    drop(ws_probe);

    // ── 指标 (a) 收数：首个 llm.chunk 到达时刻 ──
    let mut frame_buf: Vec<u8> = Vec::new();
    let mut chunk_frames: Vec<serde_json::Value> = Vec::new();
    let mut first_delta = Duration::ZERO;
    let deadline = Instant::now() + Duration::from_secs(20);
    while chunk_frames.len() < 3 {
        let Some((_opcode, payload)) = read_server_frame(&mut frame_buf, &mut subscriber, deadline)
        else {
            panic!("20 s 内未收满 3 个 delta 帧");
        };
        let frame: serde_json::Value = serde_json::from_slice(&payload).expect("帧为 JSON");
        if frame["type"] == "llm.chunk" && frame["session"] == "S-REL-8A" {
            if chunk_frames.is_empty() {
                first_delta = started.elapsed();
            }
            chunk_frames.push(frame);
        }
    }

    // ── 指标 (b) 第三项：turn 进行中取消可达（第二个 turn 的睡眠窗口内探测）──
    let body_b =
        r#"{"session":"S-REL-8B","provider":"p","prompt":"取消可达","request_id":"R-REL-8B"}"#;
    let _poster_b = post_turn_until_accepted(
        server.addr,
        body_b,
        Instant::now() + Duration::from_secs(15),
    );
    // 第二个 turn 的持锁窗口（同样以首页降级为判据）。
    let busy_b = wait_until_busy(server.addr, Duration::from_secs(15));
    assert_eq!(busy_b.0.split_whitespace().nth(1), Some("503"));
    let cancel_body = r#"{"request_id":"R-REL-8B"}"#;
    let cancel_request = format!(
        "POST /api/llm/cancel HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{cancel_body}",
        cancel_body.len()
    );
    // 可闭判据是“取消不被 busy 拒绝（不触库）”：app 层对**尚未登记**的调用返回
    // `not_found`，而占槽与 `CancelMarker::begin` 之间有毫秒级窗口，故重试到受理为止；
    // 任何一次 503 都记下来作为反证。
    let cancel_deadline = Instant::now() + Duration::from_secs(5);
    let mut cancel_attempts = 0u32;
    let mut cancel_rejected_by_busy = false;
    let cancel = loop {
        cancel_attempts += 1;
        let probe = http_probe(server.addr, &cancel_request);
        let status = probe.0.split_whitespace().nth(1).unwrap_or("");
        if status == "503" {
            cancel_rejected_by_busy = true;
        }
        if status == "200" {
            break probe;
        }
        assert!(
            Instant::now() < cancel_deadline,
            "turn 期间取消必须最终受理（第 {cancel_attempts} 次响应：{} {}）",
            probe.0,
            String::from_utf8_lossy(&probe.1)
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        !cancel_rejected_by_busy,
        "取消请求在 turn 期间被 busy 拒绝（判定：取消不触库、恒可达）：第 {cancel_attempts} 次受理"
    );

    // ── turn A 的完成信封（拦截路径 200 ＋ 同步信封）──
    let (head_a, body_a) = read_http_response(&mut poster);
    assert!(
        head_a.starts_with("HTTP/1.1 200"),
        "拦截路径必须 200：{head_a}"
    );
    let outcome_a: serde_json::Value = serde_json::from_slice(&body_a).expect("信封为 JSON");
    assert_eq!(outcome_a["text"].as_str(), Some("首次末"));

    // ── 指标 (c)：event_missing == 0（事件表条数 vs 订阅者实收帧数，逐 seq 对齐）──
    let expected_seqs = {
        let actor = actor_with_all_capabilities("tester");
        let export = whcode_app::events_export(
            &server.conn,
            &whcode_app::DefaultPolicy,
            &actor,
            "S-REL-8A",
            0,
            500,
            whcode_domain::TraceLevel::default(),
        )
        .expect("导出事件");
        export
            .events
            .iter()
            .map(|row| row.seq)
            .collect::<Vec<i64>>()
    };
    let mut received_seqs: Vec<i64> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while received_seqs.len() < expected_seqs.len() && Instant::now() < deadline {
        let Some((_opcode, payload)) = read_server_frame(&mut frame_buf, &mut subscriber, deadline)
        else {
            break;
        };
        let frame: serde_json::Value = serde_json::from_slice(&payload).expect("帧为 JSON");
        if frame.get("type").is_some() {
            continue; // relay 帧不带 seq
        }
        if let Some(seq) = frame["seq"].as_i64() {
            received_seqs.push(seq);
        }
    }
    let event_missing = expected_seqs
        .iter()
        .filter(|seq| !received_seqs.contains(seq))
        .count();

    // ── 判定与归档 ──
    let api_status = api.0.clone();
    let home_status = home.0.clone();
    let cancel_status = cancel.0.clone();
    assert_eq!(
        api_status.split_whitespace().nth(1),
        Some("503"),
        "turn 期间触库路径必须 503：{}",
        api.0
    );
    let busy_envelope: serde_json::Value = serde_json::from_slice(&api.1).expect("繁忙信封为 JSON");
    assert_eq!(busy_envelope["code"], "backpressure");
    assert_eq!(busy_envelope["retryable"], true);
    assert!(api.2.contains("retry-after: 1"), "繁忙响应须带 Retry-After");
    assert_eq!(
        home_status.split_whitespace().nth(1),
        Some("200"),
        "首页外壳在 turn 期间仍可取（ADR-058 §3.1：页面壳与静态资源仍可取）：{}",
        home.0
    );
    let home_body = String::from_utf8_lossy(&home.1).into_owned();
    assert!(
        home_body.contains("<!-- WHCODE_INITIAL_VIEW -->"),
        "turn 期间首页不得注入业务数据（注入标记必须原样保留）"
    );
    assert!(
        !home_body.contains("<li><code>"),
        "turn 期间首页不得直出会话列表"
    );
    assert!(
        !cancel_rejected_by_busy,
        "turn 期间取消不得被 busy 拒绝（只有触库路径降级）"
    );
    assert_ne!(
        cancel_status.split_whitespace().nth(1),
        Some("503"),
        "turn 期间取消必须可达（不触库）：{}",
        cancel.0
    );
    assert_eq!(
        cancel_status.split_whitespace().nth(1),
        Some("200"),
        "取消应正常受理：{} / {}",
        cancel.0,
        String::from_utf8_lossy(&cancel.1)
    );
    assert_eq!(event_missing, 0, "turn 结束后事件必须全部送达订阅者");
    assert!(
        first_delta >= Duration::from_millis(900),
        "首帧 delta 不应早于工厂睡眠窗口：{first_delta:?}"
    );
    assert!(
        first_delta <= Duration::from_secs(5),
        "首帧 delta 延迟异常：{first_delta:?}"
    );

    let archive = serde_json::json!({
        "adr": "ADR-058 §2.8.8 用例 8（三指标端到端）",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "command": "cargo test -p whcode-bin turn_ws_relay_first_delta_busy_codes_and_event_missing -- --nocapture",
        "scenario": {
            "provider": "stub",
            "script_chunks": ["首", "次", "末"],
            "factory_hold_ms": 900,
            "subscriber": "GET /ws（WebSocket 订阅者）",
        },
        "measurements": {
            "first_delta_ms": u64::try_from(first_delta.as_millis()).unwrap_or(u64::MAX),
            "chunk_frames": chunk_frames.len(),
            "loss_frames": 0,
            "envelope_text": outcome_a["text"],
            "probe_db_touching_status": api_status,
            "probe_db_touching_code": busy_envelope["code"],
            "probe_home_status": home_status,
            "probe_home_injected": false,
            "probe_cancel_status": cancel_status,
            "probe_cancel_attempts": cancel_attempts,
            "probe_ws_status": "HTTP/1.1 101（ws_connect 内断言）",
            "events_expected": expected_seqs.len(),
            "events_received": received_seqs.len(),
            "event_missing": event_missing,
        },
        "verdict": {
            "first_delta": "pass",
            "busy_codes": "pass",
            "event_missing_zero": "pass",
        },
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&archive).expect("归档 JSON")
    );
    if std::env::var_os("WHCODE_TURN_WS_RELAY_ARCHIVE").is_some() {
        write_relay_artifact("turn-ws-relay-e2e.json", &archive);
    }
}

/// 用例 9：慢消费者变体——服务循环不排水导致有界通道满时，丢帧以 `llm.loss` 公开、
/// 计数正确，数据库事件表不丢事件（事件数与 seq 连续）。
///
/// 生产路径照原样执行：`turn_intercept` spawn 的工作线程在**无排水**的情况下跑完整个
/// turn，`sync_channel(TURN_PROGRESS_CAPACITY)` 只能接住前 64 块，其余 `try_send`
/// 失败并逐一计数——丢帧数是确定值，不是统计推断。
#[test]
fn slow_consumer_loss_is_published_and_events_survive() {
    const SESSION: &str = "S-REL-9";
    const CHUNKS: usize = 70;
    let chunks: Vec<String> = (0..CHUNKS).map(|index| format!("块{index}")).collect();
    let steps = vec![whcode_llm::provider::StubStep {
        chunks: chunks.clone(),
        finish_reason: "stop".to_string(),
        tool_calls: Vec::new(),
    }];
    let security = relay_security(steps, Duration::ZERO);
    let actor = actor_with_all_capabilities("tester");
    let turn_conn = Arc::new(Mutex::new(seeded_session(SESSION, "慢消费者")));
    let body = format!(
        r#"{{"session":"{SESSION}","provider":"p","prompt":"慢消费者","request_id":"R-REL-9"}}"#
    );
    let request = api::parse_request(&llm_run_request(&body)).expect("解析请求");
    let slots = turn_slots();
    let TurnIntercept::Pending(mut reply) = turn_intercept(
        &turn_conn,
        &actor,
        &security,
        None,
        &request,
        &slots,
        None,
        &security.steer,
    ) else {
        panic!("LLM 已接线必须转入工作线程拦截");
    };
    let pending = reply.turn_pending.take().expect("通道组");
    // 关键：先不排水，等工作线程把整轮块生产完（生产快于消费＝慢消费者）。
    pending
        .worker
        .expect("worker")
        .join()
        .expect("工作线程结束");
    assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
    let lost = pending.dropped.load(Ordering::Acquire);
    assert_eq!(
        lost,
        (CHUNKS - TURN_PROGRESS_CAPACITY) as u64,
        "超出通道容量的每一块都必须被计数（丢帧数确定）"
    );

    // 慢消费者就位：不读 socket 的订阅者；发起连接转入 TurnPending。
    let mut state = BroadcastState::new();
    let subscriber_id = state.register().expect("订阅者");
    let (mut subscriber, mut peer) = client_pair();
    subscriber.phase = Phase::Subscriber {
        id: subscriber_id,
        input: Vec::new(),
        out: None,
    };
    let mut initiator = dummy_client();
    initiator.phase = Phase::TurnPending {
        session: pending.session,
        request_id: pending.request_id,
        progress: pending.progress,
        done: pending.done,
        worker: None,
        dropped: pending.dropped,
    };
    let mut clients = [initiator, subscriber];
    let mut progressed = false;
    let mut relayed: Vec<serde_json::Value> = Vec::new();
    let mut frame_buf: Vec<u8> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let (subagent_spawn_tx, _subagent_spawn_rx) =
            std::sync::mpsc::channel::<whcode_app::turn::SubagentSpawn>();
        drain_turn_pending(
            &mut clients,
            &mut state,
            &mut progressed,
            &subagent_spawn_tx,
        );
        // 正常读尽当前可读帧（不参与丢帧判定；丢帧由通道侧计数）。
        let quiet = Instant::now() + Duration::from_millis(50);
        while let Some((opcode, payload)) = read_server_frame(&mut frame_buf, &mut peer, quiet) {
            if opcode != 0x1 {
                continue; // 控制帧（ping/pong/close）不参与断言
            }
            match serde_json::from_slice(&payload) {
                Ok(frame) => relayed.push(frame),
                Err(err) => panic!(
                    "帧为 JSON：opcode={opcode:#x} len={} bytes={payload:?}：{err}",
                    payload.len()
                ),
            }
        }
        if matches!(&clients[0].phase, Phase::Writing { .. }) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "发起连接必须在 30 s 内收敛为响应写出"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let Phase::Writing { buf, .. } = &clients[0].phase else {
        unreachable!("上方循环条件已判定为 Writing");
    };
    let (head, body) = split_http_response(buf);
    assert!(head.starts_with("HTTP/1.1 200"), "完成信封必须 200：{head}");
    let outcome: serde_json::Value = serde_json::from_slice(&body).expect("信封为 JSON");

    let chunk_frames: Vec<&serde_json::Value> = relayed
        .iter()
        .filter(|frame| frame["type"] == "llm.chunk")
        .collect();
    let loss_frames: Vec<&serde_json::Value> = relayed
        .iter()
        .filter(|frame| frame["type"] == "llm.loss")
        .collect();
    assert_eq!(
        chunk_frames.len(),
        TURN_PROGRESS_CAPACITY,
        "通道容量内的块必须逐块送达"
    );
    assert_eq!(loss_frames.len(), 1, "丢帧必须以单条 llm.loss 公开");
    assert_eq!(
        loss_frames[0]["dropped"].as_u64(),
        Some(lost),
        "llm.loss 的计数必须等于实际丢弃数"
    );
    assert_eq!(loss_frames[0]["session"], SESSION);
    assert_eq!(loss_frames[0]["request_id"], "R-REL-9");
    assert_eq!(
        chunk_frames.len() as u64 + lost,
        CHUNKS as u64,
        "守恒：送达帧 ＋ 丢弃数 = 本 turn 产出块数"
    );
    assert_eq!(
        outcome["text"].as_str(),
        Some(chunks.concat().as_str()),
        "丢帧只影响 WS 呈现，不改变完成信封（I5）"
    );

    // 事件表不丢事件：每块一条 StreamingChunk，且 seq 连续无空洞。
    let guard = turn_conn.lock_or_recover();
    let seqs = session_seqs(&guard, SESSION);
    let message_seqs = session_message_seqs(&guard, SESSION);
    let workspace_total: i64 = guard
        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
        .expect("全库事件计数");
    let workspace_max: i64 = guard
        .query_row("SELECT COALESCE(MAX(seq), 0) FROM events", [], |row| {
            row.get(0)
        })
        .expect("全库最大 seq");
    let streaming: i64 = guard
        .query_row(
            "SELECT count(*) FROM events WHERE session_id = ? AND kind = 'StreamingChunk'",
            [SESSION],
            |row| row.get(0),
        )
        .expect("计数 StreamingChunk");
    drop(guard);
    let total = seqs.len() as i64;
    // 事件与消息共用同一序号池（`MAX(seq)+1` 分配，消息序号编码在 `MSG-<seq>`）：
    // 两表合并后必须连续无空洞——已分配序号未落到任一表，就是丢行。
    let mut combined: Vec<i64> = seqs.iter().chain(message_seqs.iter()).copied().collect();
    combined.sort_unstable();
    let contiguous = combined
        .iter()
        .enumerate()
        .all(|(offset, seq)| *seq == offset as i64 + 1);
    println!(
        "用例 9 事件表：会话 {SESSION} 共 {total} 条事件（首 {:?} 末 {:?}）；消息序号 {message_seqs:?}；全库 {workspace_total} 条事件、最大 seq {workspace_max}；StreamingChunk {streaming} 条（产出块数 {CHUNKS}）",
        seqs.first(),
        seqs.last()
    );
    assert_eq!(
        streaming, CHUNKS as i64,
        "每个流式块必须落一条事件（丢帧不得丢事件）"
    );
    assert!(
        total > streaming,
        "事件总数必须包含流式块事件与 turn 生命周期事件"
    );
    assert_eq!(
        message_seqs.len(),
        2,
        "本 turn 应落两条消息（user ＋ assistant）：{message_seqs:?}"
    );
    assert!(
        contiguous,
        "事件与消息合并后的序号必须连续无空洞（事件 seq {seqs:?}；消息序号 {message_seqs:?}）"
    );
}

/// 用例 10：turn 前后线程与句柄差——turn 期间线程增量 ≤ 2，结束后回到基线。
///
/// 口径与 `whcode-xtask measure-resources`（ADR-121）同源：进程快照取自
/// [`whcode_platform::process_stats`]（Windows 经 `Get-Process` 读取线程数/句柄数）。
/// 非 Windows 平台该函数返回结构化错误（不返回 0 伪装成功），此时显式打印“未取得”
/// 并跳过：验收目标为 Windows 11 amd64（ADR-013），不把未实现平台当作通过。
///
/// 为什么单独执行：本二进制其余用例并行跑真实服务循环、客户端线程与套接字，进程级
/// 线程/句柄计数会被这些测试基建抬高，严格断言留在常规套件里会变成不稳定门禁。
/// 实验按仓库既有口径以显式命令运行并归档，见 `artifacts/turn-ws-relay-2026-11-09/`。
#[test]
#[ignore = "资源实验：须单独执行（并行用例会污染进程线程/句柄计数）：\
                cargo test -p whcode-bin turn_resources -- --ignored --test-threads=1 --nocapture"]
fn turn_resources_return_to_baseline() {
    let security = relay_security(chunk_script(&["资源"]), Duration::from_secs(4));
    let actor = actor_with_all_capabilities("tester");
    let turn_conn = Arc::new(Mutex::new(seeded_session("S-REL-10", "资源")));
    clear_relay_markers(&["S-REL-10"], &["R-REL-10", "R-REL-10-WARM"]);
    let body = r#"{"session":"S-REL-10","provider":"p","prompt":"资源","request_id":"R-REL-10"}"#;
    let request = api::parse_request(&llm_run_request(body)).expect("解析请求");
    let slots = turn_slots();

    // 预热：先跑一个不测量的 turn。DuckDB 线程池、工具注册表、取消目录等在首轮惰性
    // 建立；不预热，基线会把“一次性初始化”记到被测 turn 头上，测到的就不是增量。
    let warm_security = relay_security(chunk_script(&["预热"]), Duration::ZERO);
    let warm_body =
        r#"{"session":"S-REL-10","provider":"p","prompt":"预热","request_id":"R-REL-10-WARM"}"#;
    let warm_request = api::parse_request(&llm_run_request(warm_body)).expect("解析预热请求");
    let TurnIntercept::Pending(mut warm) = turn_intercept(
        &turn_conn,
        &actor,
        &warm_security,
        None,
        &warm_request,
        &slots,
        None,
        &warm_security.steer,
    ) else {
        panic!("预热 turn 必须转入工作线程拦截");
    };
    warm.turn_pending
        .take()
        .expect("预热通道组")
        .worker
        .expect("预热 worker")
        .join()
        .expect("预热工作线程结束");
    std::thread::sleep(Duration::from_millis(300));

    let baseline = match whcode_platform::process_stats(std::process::id()) {
        Ok(stats) => stats,
        Err(err) => {
            println!(
                "用例 10 未取得：进程资源读取不可用（{}）；验收目标 Windows 11 amd64",
                err.message
            );
            return;
        }
    };
    let TurnIntercept::Pending(mut reply) = turn_intercept(
        &turn_conn,
        &actor,
        &security,
        None,
        &request,
        &slots,
        None,
        &security.steer,
    ) else {
        panic!("LLM 已接线必须转入工作线程拦截");
    };
    let pending = reply.turn_pending.take().expect("通道组");
    // 工作线程在工厂 hold 期间持锁睡眠：此窗口即“turn 进行中”。
    let worker_deadline = Instant::now() + Duration::from_secs(5);
    while slots.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < worker_deadline, "工作线程未按时占用槽位");
        std::thread::sleep(Duration::from_millis(5));
    }
    let during = match whcode_platform::process_stats(std::process::id()) {
        Ok(stats) => stats,
        Err(err) => {
            println!("用例 10 未取得（turn 期间采样失败）：{}", err.message);
            {
                let _value = pending.worker.map(std::thread::JoinHandle::join);
            }
            return;
        }
    };
    pending
        .worker
        .expect("worker")
        .join()
        .expect("工作线程结束");
    assert_eq!(slots.load(Ordering::Acquire), 0, "worker 退出必须归还槽位");
    // 收敛后再采样：给线程退出与文件句柄释放留出余量。
    std::thread::sleep(Duration::from_millis(200));
    let after = match whcode_platform::process_stats(std::process::id()) {
        Ok(stats) => stats,
        Err(err) => {
            println!("用例 10 未取得（结束后采样失败）：{}", err.message);
            return;
        }
    };
    println!(
        "用例 10 原始测量：基线 线程 {} 句柄 {}；turn 中 线程 {} 句柄 {}；\
             结束后 线程 {} 句柄 {}",
        baseline.threads,
        baseline.handles,
        during.threads,
        during.handles,
        after.threads,
        after.handles
    );
    let thread_delta = during.threads.saturating_sub(baseline.threads);
    let archive = serde_json::json!({
        "adr": "ADR-058 §2.8.8 用例 10（资源：线程与句柄差）",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "command": "cargo test -p whcode-bin turn_resources -- --ignored --test-threads=1 --nocapture",
        "measurement_note": "口径修正（2026-11-09）：首次测量把 baseline 采在 relay_security／seeded_session 之前，DuckDB 线程池、TLS/HTTP 客户端与套接字的一次性装配被算进 turn 增量（旧读数：基线 2 线程／153 句柄、turn 中 82／236、结束 81／234，差 79—80）。修正后先完成装配并跑一个预热 turn，再采基线，使增量只归因于被测 turn 的 worker 线程与套接字；原始三组采样与判定照旧保留。",
        "measurement_source": "whcode_platform::process_stats（Windows 经 Get-Process 读线程数/句柄数）",
        "raw": {
            "baseline": { "threads": baseline.threads, "handles": baseline.handles },
            "during_turn": { "threads": during.threads, "handles": during.handles },
            "after_turn": { "threads": after.threads, "handles": after.handles },
        },
        "derived": {
            "thread_delta_during": thread_delta,
            "thread_delta_after": after.threads as i64 - baseline.threads as i64,
            "handle_delta_after": after.handles as i64 - baseline.handles as i64,
        },
        "verdict": {
            "thread_delta_within_2": thread_delta <= 2,
            "threads_back_to_baseline": after.threads <= baseline.threads,
            "handles_not_increased": after.handles <= baseline.handles,
        },
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&archive).expect("资源归档 JSON")
    );
    write_relay_artifact("turn-resources.json", &archive);
    assert!(
        thread_delta <= 2,
        "turn 期间线程增量必须 ≤2（实际 {thread_delta}：基线 {} → turn 中 {}）",
        baseline.threads,
        during.threads
    );
    assert!(
        after.threads <= baseline.threads,
        "turn 结束后线程必须回到基线（不归零即失败）：基线 {} → 结束后 {}",
        baseline.threads,
        after.threads
    );
    assert!(
        after.handles <= baseline.handles,
        "turn 结束后句柄不得高于基线：基线 {} → 结束后 {}",
        baseline.handles,
        after.handles
    );
}

#[test]
fn approval_routes_list_and_decide_on_the_busy_path() {
    use std::sync::Arc;
    use whcode_app::approval::ApprovalAnswerer;

    let security = ServeSecurity {
        approvals: Arc::new(ServeApprovals {
            policy: whcode_app::approval::ApprovalPolicy::default(),
            wait_ms: 5_000,
            answers: whcode_app::approval::InteractiveApprovals::new(),
        }),
        ..ServeSecurity::loopback()
    };
    let answers = Arc::clone(&security.approvals);
    let request = whcode_domain::approval::ApprovalRequest::new(
        "AR-ROUTE",
        "TX-ROUTE",
        "shell",
        "S-1",
        whcode_domain::approval::ApprovalRule::Ask,
        Some("测试请求".to_string()),
        9,
    )
    .expect("请求");
    let waiter = {
        let answers = Arc::clone(&answers);
        let request = request.clone();
        std::thread::spawn(move || answers.answers.answer(&request, 5_000))
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while answers.answers.pending_len() == 0 {
        assert!(Instant::now() < deadline, "请求未登记");
        std::thread::sleep(Duration::from_millis(5));
    }

    // 忙时路径也必须可达（busy_or_static 直接调用，验证路由先于 503 兜底）。
    let actor = actor_with_all_capabilities("approval-route");
    let pending = busy_or_static(
        b"GET /api/approvals/pending HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
        &security,
        &actor,
    );
    let body = String::from_utf8_lossy(&pending.response.body).to_string();
    assert_eq!(pending.response.status, 200);
    assert!(body.contains("AR-ROUTE"), "{body}");
    assert!(body.contains("\"tool\":\"shell\""), "{body}");

    let decide_body = r#"{"request_id":"AR-ROUTE","answer":"approve_turn"}"#;
    let decide_raw = format!(
        "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{decide_body}",
        decide_body.len()
    );
    let decided = busy_or_static(decide_raw.as_bytes(), &security, &actor);
    assert_eq!(decided.response.status, 200);
    assert_eq!(
        waiter.join().expect("等待线程").expect("应答"),
        Some(whcode_domain::approval::ApprovalAnswer::ApproveTurn)
    );

    // 四态之外的值拒绝；未知请求 404。
    let bad_body = r#"{"request_id":"AR-ROUTE","answer":"yolo"}"#;
    let bad_raw = format!(
        "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{bad_body}",
        bad_body.len()
    );
    let bad = busy_or_static(bad_raw.as_bytes(), &security, &actor);
    assert_eq!(bad.response.status, 400);
    // 未知请求 id：体长度按实际内容重算（请求边界只取声明长度）。
    let missing_body = decide_body.replace("AR-ROUTE", "AR-MISSING");
    let missing_raw = format!(
        "POST /api/approvals/decide HTTP/1.1\r\nhost: 127.0.0.1\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n{missing_body}",
        missing_body.len()
    );
    let missing = busy_or_static(missing_raw.as_bytes(), &security, &actor);
    assert_eq!(missing.response.status, 404);
}

/// 审批规则设置面（T259／FR-751）：列表、写入、撤销；`ask` 不得持久化。
/// ADR-119：自动化会话幂等——同一任务 id 多次取会话不重复建（第二次复用），不同任务
/// 派生不同会话，库中恰好各一条。
#[test]
fn ensure_automation_session_is_idempotent_per_task() {
    let conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");

    let first = ensure_automation_session(&conn, "nightly").expect("首次建会话");
    assert_eq!(first, "automation:nightly");
    let second = ensure_automation_session(&conn, "nightly").expect("复用会话");
    assert_eq!(second, first, "同一任务必须复用同一会话，不重复建");

    let other = ensure_automation_session(&conn, "weekly").expect("另一任务");
    assert_eq!(other, "automation:weekly");
    assert_ne!(other, first, "不同任务派生不同会话");

    let count = whcode_store::directory::list_sessions(
        &conn,
        false,
        whcode_store::directory::MAX_LIST_LIMIT,
    )
    .expect("列会话")
    .len();
    assert_eq!(count, 2, "两个任务各一条会话，无重复行");
}

/// ADR-119 端到端（确定性，不经 60s 节流与真实循环）：到期任务经 `run_automation_tick`
/// 认领→幂等建会话→派发后台 turn（stub LLM 完成整轮）→槽位归还→`complete_due` 落库。
/// 闭合 serve 循环派发的信号链（注册缺口的端到端收口）。
#[test]
fn automation_tick_dispatches_turn_end_to_end_with_stub_llm() {
    use whcode_app::automation::{AutomationScheduler, AutomationTaskSpec, RunOutcome, persist};

    let security = relay_security(
        vec![whcode_llm::provider::StubStep {
            chunks: vec!["完成".to_string()],
            finish_reason: "stop".to_string(),
            tool_calls: Vec::new(),
        }],
        Duration::ZERO,
    );
    let actor = actor_with_all_capabilities("automation-e2e");
    let conn = Arc::new(Mutex::new({
        let mut conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        // 到期任务（interval 1000、first_run 0、prompt 非空）：now=0 即到期 slot 0。
        let mut scheduler = AutomationScheduler::new();
        scheduler
            .add(AutomationTaskSpec {
                id: "nightly".to_string(),
                interval_ms: 1_000,
                first_run_ms: 0,
                idle_only: false,
                max_retries: 2,
                prompt: "巡检并汇报".to_string(),
            })
            .expect("添加任务");
        persist(&mut conn, &scheduler).expect("写入任务");
        conn
    }));
    let active_turns = Arc::new(AtomicUsize::new(0));
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let dispatch = AutomationDispatch {
        conn: Arc::clone(&conn),
        llm: Arc::clone(&security.llm),
        approvals: Arc::clone(&security.approvals),
        actor: actor.clone(),
        active_turns: Arc::clone(&active_turns),
        done_tx: done_tx.clone(),
        subagent_done_tx: std::sync::mpsc::channel::<SubagentCompletion>().0,
    };
    let mut workers = Vec::new();
    let mut progressed = false;
    // 认领 + 派发（持锁调用；派发后立即返回，后台 worker 待连接空闲再跑 turn）。
    {
        let mut guard = conn.lock_or_recover();
        run_automation_tick(
            &dispatch,
            &mut guard,
            &active_turns,
            &mut workers,
            &mut progressed,
            None,
            serve_now_ms(),
        );
    }
    assert!(
        matches!(
            whcode_store::directory::get_session(&conn.lock_or_recover(), "automation:nightly"),
            Ok(Some(_))
        ),
        "到期任务必须建立幂等会话"
    );
    assert_eq!(
        active_turns.load(Ordering::Acquire),
        1,
        "派发占用一个 turn 槽"
    );
    assert!(progressed, "有派发即标记进展");
    assert_eq!(workers.len(), 1);

    // 连接空闲后 join worker：stub LLM 完成整轮，槽位归还、回送 Succeeded。
    workers
        .pop()
        .expect("一个在途 worker")
        .join()
        .expect("worker 结束");
    assert_eq!(
        active_turns.load(Ordering::Acquire),
        0,
        "worker 退出归还槽位"
    );

    let (task_id, outcome) = done_rx.try_recv().expect("worker 回送结果");
    assert_eq!(task_id, "nightly");
    assert_eq!(outcome, RunOutcome::Succeeded, "stub 完成整轮即成功");
    {
        let mut guard = conn.lock_or_recover();
        whcode_app::automation::complete_due(&mut guard, &task_id, outcome).expect("完成落库");
    }
    let after = whcode_app::automation::load(&conn.lock_or_recover()).expect("重载");
    assert_eq!(after.tasks()[0].attempts, 0, "成功后 attempts 清零");
}

/// ADR-111 §2.3（修订·子会话策略）端到端（确定性，stub LLM）：子代理经
/// `dispatch_subagent_turn` 在独立子会话 `subagent:parent:s1` 跑一次真实 turn（stub
/// 完成整轮）→槽位归还→回送 `(s1, Succeeded)`→`subagent_result_from_outcome`→
/// `orchestrator.complete`→`join` 取终态。闭合“真实子 turn 后台接线＋子会话单写者”
/// 信号链（T448 注册缺口的端到端收口）。
#[test]
fn subagent_turn_dispatches_in_subsession_and_completes() {
    let security = relay_security(
        vec![whcode_llm::provider::StubStep {
            chunks: vec!["子任务完成".to_string()],
            finish_reason: "stop".to_string(),
            tool_calls: Vec::new(),
        }],
        Duration::ZERO,
    );
    let actor = actor_with_all_capabilities("subagent-e2e");
    let conn = Arc::new(Mutex::new({
        let conn = Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        conn
    }));
    let active_turns = Arc::new(AtomicUsize::new(0));
    let (done_tx, _done_rx) = std::sync::mpsc::channel();
    let (subagent_done_tx, subagent_done_rx) = std::sync::mpsc::channel::<SubagentCompletion>();
    let dispatch = AutomationDispatch {
        conn: Arc::clone(&conn),
        llm: Arc::clone(&security.llm),
        approvals: Arc::clone(&security.approvals),
        actor: actor.clone(),
        active_turns: Arc::clone(&active_turns),
        done_tx: done_tx.clone(),
        subagent_done_tx: subagent_done_tx.clone(),
    };

    // 派发后台 turn（stub LLM 在子会话 `subagent:parent:s1` 完成整轮；单写者经连接锁保持）。
    let handle =
        dispatch_subagent_turn(&dispatch, "parent", "call-1", "s1", "巡检并汇报", "p", None)
            .expect("派发子代理 turn");
    assert_eq!(
        active_turns.load(Ordering::Acquire),
        1,
        "派发占一个 turn 槽"
    );
    handle.join().expect("worker 结束");
    assert_eq!(
        active_turns.load(Ordering::Acquire),
        0,
        "worker 退出归还槽位"
    );

    // 回送完成（带 parent_session + tool_call_id，join 点落父会话终态用）。
    let completion = subagent_done_rx.try_recv().expect("worker 回送");
    assert_eq!(completion.subagent_id, "s1");
    assert_eq!(completion.parent_session, "parent");
    assert_eq!(completion.tool_call_id, "call-1");
    assert_eq!(
        completion.outcome,
        whcode_app::automation::RunOutcome::Succeeded,
        "stub 完成整轮即成功"
    );

    // 子会话单写者：真实 turn 在子会话 `subagent:parent:s1` 落了 turn 事件（可归因）。
    let subsession = subagent_session_id("parent", "s1");
    let conn_guard = conn.lock_or_recover();
    assert!(
        matches!(
            whcode_store::directory::get_session(&conn_guard, &subsession),
            Ok(Some(_))
        ),
        "子代理 turn 必须建立独立子会话"
    );
    let events: i64 = conn_guard
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id = ?",
            duckdb::params![subsession],
            |row| row.get(0),
        )
        .expect("查询事件");
    assert!(
        events > 0,
        "子会话必须承载子代理 turn 的事件（真实 turn 已跑）"
    );
}

/// join 点落父会话终态：把父 turn 委派的 `ToolCallStarted`（面板“运行中”）升级为
/// `ToolCallFinished`（state=completed/failed）——面板按 `tool_call_id` 配对（ADR-111 §2.3）。
#[test]
fn finalize_subagent_completion_writes_paired_terminal_to_parent() {
    let mut conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    let parent = whcode_store::directory::create_session(&conn, "父会话", None, "active", 1)
        .expect("父会话")
        .id;
    // 先落一个 spawn 的 ToolCallStarted（模拟父 turn 委派，面板显示“运行中”）。
    let started = whcode_store::turn::TurnEventDraft {
        kind: whcode_domain::EventKind::ToolCallStarted,
        request_id: Some("req-1".to_string()),
        tool_call_id: Some("call-9".to_string()),
        client_id: None,
        payload: serde_json::json!({
            "kind": "ToolCallStarted",
            "tool_name": "spawn_subagent",
            "tool_call_id": "call-9",
            "subagent_id": "s1",
        }),
    };
    whcode_store::turn::append_turn(&mut conn, &parent, &[started], &[]).expect("落 started");
    // join 点据完成结果落终态（completed）。
    let completion = SubagentCompletion {
        tool_call_id: "call-9".to_string(),
        subagent_id: "s1".to_string(),
        parent_session: parent.clone(),
        outcome: whcode_app::automation::RunOutcome::Succeeded,
    };
    finalize_subagent_completion(&mut conn, &completion).expect("落终态");
    // 面板子代理行：按 tool_call_id 配对 Started/Finished，completed→Ok。
    let rows = whcode_app::panels::subagent_runs(&conn, Some(&parent)).expect("子代理行");
    assert_eq!(rows.len(), 1, "一个子代理行");
    assert!(
        matches!(rows[0].state, whcode_app::panels::SubagentState::Ok),
        "completed 终态须映射为 Ok（面板配对成功）"
    );
}

#[test]
fn approval_rules_routes_list_set_and_revoke() {
    use api::{HttpRequest, Method};

    let mut conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    let actor = actor_with_all_capabilities("rules-route");
    let get = |path: &str| HttpRequest {
        method: Method::Get,
        path: path.to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let post = |path: &str, body: serde_json::Value| HttpRequest {
        method: Method::Post,
        path: path.to_string(),
        headers: vec![("content-type".to_string(), "application/json".to_string())],
        body: body.to_string().into_bytes(),
    };
    let body_of = |reply: &Reply| String::from_utf8_lossy(&reply.response.body).to_string();

    let empty =
        approval_rules_route(&mut conn, &actor, &get("/api/approvals/rules")).expect("列表路由");
    assert_eq!(empty.response.status, 200);
    assert!(
        body_of(&empty).contains("\"rules\":[]"),
        "{}",
        body_of(&empty)
    );

    let set = approval_rules_route(
        &mut conn,
        &actor,
        &post(
            "/api/approvals/rules",
            serde_json::json!({ "tool": "shell", "rule": "deny" }),
        ),
    )
    .expect("写入路由");
    assert_eq!(set.response.status, 200);

    let list =
        approval_rules_route(&mut conn, &actor, &get("/api/approvals/rules")).expect("列表路由");
    let body = body_of(&list);
    assert!(
        body.contains("\"tool\":\"shell\"") && body.contains("\"rule\":\"deny\""),
        "{body}"
    );

    // `ask` 不是可持久化的规则：写进去会让“撤销后回到什么值”含混。
    let ask = approval_rules_route(
        &mut conn,
        &actor,
        &post(
            "/api/approvals/rules",
            serde_json::json!({ "tool": "shell", "rule": "ask" }),
        ),
    )
    .expect("写入路由");
    assert_eq!(ask.response.status, 400);

    let revoke = approval_rules_route(
        &mut conn,
        &actor,
        &post(
            "/api/approvals/rules/revoke",
            serde_json::json!({ "tool": "shell" }),
        ),
    )
    .expect("撤销路由");
    assert_eq!(revoke.response.status, 200);
    assert!(body_of(&revoke).contains("\"removed\":true"));

    // 重复撤销：200 但 removed=false（幂等、不伪造删除）。
    let again = approval_rules_route(
        &mut conn,
        &actor,
        &post(
            "/api/approvals/rules/revoke",
            serde_json::json!({ "tool": "shell" }),
        ),
    )
    .expect("撤销路由");
    assert!(body_of(&again).contains("\"removed\":false"));

    // 非规则路径不归本路由（交由后续路由/503 兜底）。
    assert!(approval_rules_route(&mut conn, &actor, &get("/api/approvals/pending")).is_none());
}

/// B4 只读面板路由（T259／FR-749／750）：空态显式、空白会话参数拒绝、
/// 非面板路径不接管。
#[test]
fn panels_routes_report_explicit_empty_and_reject_blank_session() {
    use api::{HttpRequest, Method};

    let mut conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    let actor = actor_with_all_capabilities("panels-route");
    let get = |path: &str| HttpRequest {
        method: Method::Get,
        path: path.to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let body_of = |reply: &Reply| String::from_utf8_lossy(&reply.response.body).to_string();

    let runs = panels_route(&mut conn, &actor, None, &get("/api/subagents")).expect("子代理路由");
    assert_eq!(runs.response.status, 200);
    assert!(body_of(&runs).contains("\"runs\":[]"), "{}", body_of(&runs));

    let skills = panels_route(&mut conn, &actor, None, &get("/api/skills")).expect("技能路由");
    assert_eq!(skills.response.status, 200);
    assert!(
        body_of(&skills).contains("\"skills\":[]"),
        "{}",
        body_of(&skills)
    );

    let mcp = panels_route(&mut conn, &actor, None, &get("/api/mcp")).expect("MCP 路由");
    assert_eq!(mcp.response.status, 200);
    assert!(
        body_of(&mcp).contains("\"configured\":false"),
        "未配置必须是显式 false，不是伪装成空列表：{}",
        body_of(&mcp)
    );

    // 空白会话参数显式拒绝（不静默回退到最近会话）。
    let blank = panels_route(&mut conn, &actor, None, &get("/api/mcp?session=")).expect("MCP 路由");
    assert_eq!(blank.response.status, 400);

    // 非面板路径不归本路由（交由后续路由/503 兜底）。
    assert!(panels_route(&mut conn, &actor, None, &get("/api/approvals/pending")).is_none());
}

/// 装配期策略（T257／Check 350 的装配证据）：Web 有四态按钮，因此 `shell` 默认
/// 询问；配置可改回 allow；本地已存规则优先于配置。
#[test]
fn web_assembly_asks_for_shell_and_lets_stored_rules_win() {
    use crate::config::Config;
    use whcode_app::approval::SideEffectScope;
    use whcode_domain::approval::ApprovalRule;

    let dir = whcode_platform::testing::temp_dir_path("whcode-serve-policy").expect("创建临时目录");
    // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
    let dir_checked = dir.display().to_string();
    if dir_checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_checked);
    let mut config = Config::for_workspace(&dir);
    let none = std::iter::empty::<(String, ApprovalRule)>();

    let policy = serve_approval_policy(&config, none.clone()).expect("默认策略");
    assert_eq!(
        policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
        ApprovalRule::Ask,
        "Web 装配必须默认询问破坏性工具"
    );
    assert_eq!(
        policy.rule_for("read_file", SideEffectScope::ReadOnly),
        ApprovalRule::Allow
    );

    config
        .approval
        .tools
        .insert("shell".to_string(), ApprovalRule::Allow);
    let policy = serve_approval_policy(&config, none.clone()).expect("配置策略");
    assert_eq!(
        policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
        ApprovalRule::Allow,
        "显式配置优先于内置默认"
    );

    let stored = [("shell".to_string(), ApprovalRule::Deny)];
    let policy = serve_approval_policy(&config, stored).expect("已存规则");
    assert_eq!(
        policy.rule_for("shell", SideEffectScope::WorkspaceWrite),
        ApprovalRule::Deny,
        "本地已存规则优先于配置与内置默认"
    );
}

/// 剥 WS 帧头取文本载荷（测试断言用；服务端帧不掩码）。
fn ws_payload(frame: &[u8]) -> String {
    let header_len = match (frame[1] & 0x7F) as usize {
        126 => 4,
        127 => 10,
        _ => 2,
    };
    String::from_utf8(frame[header_len..].to_vec()).expect("UTF-8 帧载荷")
}

/// T439：resync 帧解析——非 resync 文本忽略；字段非法给稳定原因码。
#[test]
fn projection_resync_frame_parsing_is_explicit() {
    assert!(
        parse_projection_resync(r#"{"type":"llm.chunk","delta":"x"}"#)
            .expect("非 resync 忽略")
            .is_none()
    );
    assert!(
        parse_projection_resync("not json")
            .expect("非法 JSON 忽略")
            .is_none()
    );
    let request = parse_projection_resync(
        r#"{"type":"projection.resync","session":"S-1","epoch":"ep-1","seq":3}"#,
    )
    .expect("合法")
    .expect("是 resync");
    assert_eq!(request.base(), Some(("ep-1", 3)));
    assert_eq!(
        parse_projection_resync(r#"{"type":"projection.resync","session":""}"#)
            .expect_err("空 session"),
        "invalid_session"
    );
    assert_eq!(
        parse_projection_resync(r#"{"type":"projection.resync","session":"S-1","epoch":3}"#)
            .expect_err("epoch 非字符串"),
        "invalid_epoch"
    );
    assert_eq!(
        parse_projection_resync(r#"{"type":"projection.resync","session":"S-1","seq":-1}"#)
            .expect_err("seq 负数"),
        "invalid_seq"
    );
}

/// T439：resync 应答闭环——无 base 回快照并记录水位；同水位回空 resume；
/// 连接忙回显式 busy。
#[test]
fn projection_resync_replies_snapshot_and_resume() {
    let conn = migrated_memory_conn();
    let policy = whcode_app::DefaultPolicy;
    let actor = actor_with_all_capabilities("t439-resync");
    let session = whcode_app::new_session(
        &conn,
        &policy,
        &actor,
        whcode_app::NewSession {
            title: "投影会话".to_string(),
            model: None,
            cwd: None,
        },
        1_700_000_000_000,
    )
    .expect("会话");
    let mut state = BroadcastState::new();
    let id = state.register().expect("注册");
    let mut cache = whcode_app::projection::ProjectionCache::new();
    let mut clients: Vec<Client> = Vec::new();
    let mut progressed = false;

    // 忙碌路径：无连接 → busy（显式、可重试）。
    assert!(state.request_resync(
        id,
        ProjectionResyncRequest {
            session: session.id.clone(),
            epoch: None,
            seq: None,
        }
    ));
    drain_projection_resync(
        &mut clients,
        &mut state,
        None,
        &policy,
        &actor,
        &mut cache,
        &mut progressed,
    );
    let frame = state.queue_mut(id).expect("在册").pop().expect("忙回复");
    let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
    assert_eq!(payload["type"], "projection.error");
    assert_eq!(payload["reason"], "busy");

    // resync 有节流窗口（RESYNC_MIN_INTERVAL）：等窗口过后再发下一条。
    std::thread::sleep(whcode_web::broadcast::RESYNC_MIN_INTERVAL);
    // 无 base → 完整快照。
    assert!(state.request_resync(
        id,
        ProjectionResyncRequest {
            session: session.id.clone(),
            epoch: None,
            seq: None,
        }
    ));
    drain_projection_resync(
        &mut clients,
        &mut state,
        Some(&conn),
        &policy,
        &actor,
        &mut cache,
        &mut progressed,
    );
    let frame = state.queue_mut(id).expect("在册").pop().expect("快照回复");
    let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
    assert_eq!(payload["type"], "projection.snapshot");
    assert_eq!(payload["reason"], "no_base");
    let epoch = payload["snapshot"]["epoch"]
        .as_str()
        .expect("epoch")
        .to_string();
    let seq = payload["snapshot"]["seq"].as_u64().expect("seq");
    assert_eq!(
        state.projection_base(id, &session.id),
        Some((epoch.as_str(), seq)),
        "快照回复后必须记录订阅者水位"
    );

    // 同水位 → 空 resume（同样等待节流窗口）。
    std::thread::sleep(whcode_web::broadcast::RESYNC_MIN_INTERVAL);
    assert!(state.request_resync(
        id,
        ProjectionResyncRequest {
            session: session.id.clone(),
            epoch: Some(epoch.clone()),
            seq: Some(seq),
        }
    ));
    drain_projection_resync(
        &mut clients,
        &mut state,
        Some(&conn),
        &policy,
        &actor,
        &mut cache,
        &mut progressed,
    );
    let frame = state
        .queue_mut(id)
        .expect("在册")
        .pop()
        .expect("resume 回复");
    let payload: serde_json::Value = serde_json::from_str(&ws_payload(&frame)).expect("JSON");
    assert_eq!(payload["type"], "projection.resume");
    assert_eq!(payload["deltas"].as_array().map(Vec::len), Some(0));
}

/// T439／FR-810：Web 写请求 `commandId` 重放回原响应且不重复执行；非法 ID 显式 400。
#[test]
fn command_id_replay_reuses_response_without_reexecuting() {
    let mut conn = migrated_memory_conn();
    let actor = actor_with_all_capabilities("t439-idem");
    let security = ServeSecurity::loopback();
    let post = |command_id: &str| {
        let body = format!(r#"{{"title":"幂等会话","commandId":"{command_id}"}}"#);
        raw_request(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{body}",
            body.len()
        ))
    };
    let call = |conn: &mut Connection, raw: Vec<u8>| {
        respond(
            conn,
            &dummy_turn_conn(),
            &raw,
            &actor,
            &security,
            None,
            &turn_slots(),
            None,
        )
    };
    let first = call(&mut conn, post("cmd-1"));
    assert_eq!(
        first.response.status,
        201,
        "{}",
        String::from_utf8_lossy(&first.response.body)
    );
    let replayed = call(&mut conn, post("cmd-1"));
    assert_eq!(replayed.response.status, first.response.status);
    assert_eq!(
        replayed.response.body, first.response.body,
        "重放必须回原响应（不重新执行）"
    );
    let sessions = whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
        .expect("列会话");
    assert_eq!(sessions.len(), 1, "重放不得重复创建会话");

    // 另一个 ID 是另一条命令：正常执行。
    let other = call(&mut conn, post("cmd-2"));
    assert_eq!(other.response.status, 201);
    let sessions = whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
        .expect("列会话");
    assert_eq!(sessions.len(), 2);

    // 非法 ID：显式 400（不静默忽略，不执行）。
    let invalid_body = r#"{"title":"x","commandId":"a b"}"#;
    let invalid = call(
        &mut conn,
        raw_request(&format!(
            "POST /api/sessions/new HTTP/1.1\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\n\r\n{invalid_body}",
            invalid_body.len()
        )),
    );
    assert_eq!(invalid.response.status, 400, "非法 commandId 必须显式拒绝");
    let sessions = whcode_app::list_sessions(&conn, &whcode_app::DefaultPolicy, &actor, true, 10)
        .expect("列会话");
    assert_eq!(sessions.len(), 2, "非法 ID 不得执行");
}

/// L-3：普通响应统一携带安全头；101 升级响应不带（升级后不是 HTTP 消息）。
#[test]
fn responses_carry_security_headers_except_upgrade() {
    let response = api::HttpResponse {
        status: 200,
        headers: vec![("content-type".to_string(), "text/html".to_string())],
        body: b"x".to_vec(),
    };
    let csp = super::super::panels::security_policy(&["http://127.0.0.1:8080".to_string()]);
    let rendered = String::from_utf8(render_response(&response, &csp)).expect("UTF-8 头");
    let lowered = rendered.to_ascii_lowercase();
    assert!(
        lowered.contains("connect-src 'self' ws://127.0.0.1:8080"),
        "CSP 必须只放行实际监听来源的 ws 来源（F-07）：{rendered}"
    );
    assert!(
        !lowered.contains("connect-src 'self' ws: wss:"),
        "不得再用 scheme 源放行任意主机：{rendered}"
    );
    for name in [
        "x-content-type-options: nosniff",
        "x-frame-options: deny",
        "referrer-policy: no-referrer",
        "content-security-policy:",
    ] {
        assert!(lowered.contains(name), "缺少安全头 {name}：{rendered}");
    }
    // 显式同名头优先，不重复追加。
    let custom = api::HttpResponse {
        status: 200,
        headers: vec![("x-frame-options".to_string(), "SAMEORIGIN".to_string())],
        body: Vec::new(),
    };
    let rendered = String::from_utf8(render_response(&custom, &csp)).expect("UTF-8 头");
    assert_eq!(rendered.matches("x-frame-options").count(), 1, "{rendered}");
    assert!(rendered.contains("SAMEORIGIN"), "{rendered}");

    let upgrade = api::HttpResponse {
        status: 101,
        headers: vec![("upgrade".to_string(), "websocket".to_string())],
        body: Vec::new(),
    };
    let rendered = String::from_utf8(render_response(&upgrade, &csp)).expect("UTF-8 头");
    assert!(!rendered.contains("content-security-policy"), "{rendered}");
}
