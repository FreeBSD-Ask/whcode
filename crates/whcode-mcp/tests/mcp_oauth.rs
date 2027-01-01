//! MCP OAuth 端到端集成测试（ADR-145）：本机 OAuth 授权服务器 fixture +
//! 授权码流程、令牌持久化与受保护 MCP 连接。

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use whcode_mcp::{
    McpConfig, McpConnectOptions, TokenStore, authorize_interactive, ensure_valid_token,
};

struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Fixture {
    fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定 fixture");
        listener.set_nonblocking(true).expect("非阻塞");
        let addr = listener.local_addr().expect("地址");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        {
                            let _value = stream.set_nonblocking(false);
                        }
                        {
                            let _value = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        }
                        {
                            let _value = handle_request(&mut stream, addr);
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn mcp_url(&self) -> String {
        format!("{}/mcp", self.base())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            {
                let _value = handle.join();
            }
        }
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(query: &str) -> BTreeMap<String, String> {
    let mut pairs = BTreeMap::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        pairs.insert(percent_decode(key), percent_decode(value));
    }
    pairs
}

struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }
    let method = parts[0].to_string();
    let target = parts[1].to_string();
    let mut headers = BTreeMap::new();
    let mut content_length = 0usize;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        if header == "\r\n" || header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.insert(name, value);
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    let path = target
        .split_once('?')
        .map(|(path, _)| path.to_string())
        .unwrap_or(target);
    Some(Request {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes())
}

fn handle_request(stream: &mut TcpStream, addr: SocketAddr) -> std::io::Result<()> {
    let Some(request) = read_request(stream) else {
        return Ok(());
    };
    let base = format!("http://{addr}");
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/.well-known/oauth-protected-resource/mcp")
        | ("GET", "/.well-known/oauth-protected-resource") => {
            let body = serde_json::json!({
                "resource": format!("{base}/mcp"),
                "authorization_servers": [base],
                "bearer_methods_supported": ["header"],
            })
            .to_string();
            write_response(stream, 200, &body)
        }
        ("GET", "/.well-known/oauth-authorization-server") => {
            let body = serde_json::json!({
                "authorization_endpoint": format!("{base}/authorize"),
                "token_endpoint": format!("{base}/token"),
                "registration_endpoint": format!("{base}/register"),
                "code_challenge_methods_supported": ["S256"],
                "scopes_supported": ["mcp:connect"],
            })
            .to_string();
            write_response(stream, 200, &body)
        }
        ("POST", "/register") => {
            let body = serde_json::json!({
                "client_id": "dyn-client",
                "client_secret": "dyn-secret",
                "redirect_uris": [format!("{base}/oauth/callback/mcp/remote")],
            })
            .to_string();
            write_response(stream, 201, &body)
        }
        ("POST", "/token") => {
            let form = parse_query(&request.body);
            let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
            if grant == "client_credentials" {
                let expected = request
                    .headers
                    .get("authorization")
                    .map(String::as_str)
                    .unwrap_or("");
                if expected != "Basic Y2lkOnNlYw==" {
                    return write_response(stream, 401, "{}");
                }
            } else if grant == "authorization_code" {
                let verifier_ok = form
                    .get("code_verifier")
                    .is_some_and(|value| !value.is_empty());
                let client_ok = form.get("client_id").is_some_and(|value| !value.is_empty());
                if !verifier_ok || !client_ok {
                    return write_response(stream, 401, "{}");
                }
            } else if grant != "refresh_token" {
                return write_response(stream, 401, "{}");
            }
            let body = serde_json::json!({
                "access_token": "fixture-access",
                "token_type": "Bearer",
                "expires_in": 3600,
                "refresh_token": "fixture-refresh",
                "scope": "mcp:connect",
            })
            .to_string();
            write_response(stream, 200, &body)
        }
        ("POST", "/mcp") => {
            let auth = request
                .headers
                .get("authorization")
                .map(String::as_str)
                .unwrap_or("");
            if auth != "Bearer fixture-access" {
                return write_response(stream, 401, "{}");
            }
            let value: serde_json::Value =
                serde_json::from_str(&request.body).unwrap_or(serde_json::Value::Null);
            let id = value.get("id").cloned();
            let method = value.get("method").and_then(|m| m.as_str()).unwrap_or("");
            if id.is_none() {
                return write_response(stream, 202, "");
            }
            let result = match method {
                "initialize" => serde_json::json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "oauth-fixture", "version": "0.1.0"},
                }),
                "tools/list" => serde_json::json!({
                    "tools": [{
                        "name": "oauth_tool",
                        "description": "受保护工具",
                        "inputSchema": {"type": "object"},
                    }],
                }),
                _ => serde_json::json!({}),
            };
            let body = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id.unwrap_or(serde_json::Value::Null),
                "result": result,
            })
            .to_string();
            write_response(stream, 200, &body)
        }
        _ => write_response(stream, 404, "{}"),
    }
}

fn workspace_with_oauth(
    url: &str,
    oauth: serde_json::Value,
) -> (std::path::PathBuf, std::path::PathBuf) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let _sequence = NEXT.fetch_add(1, Ordering::SeqCst);
    let root = whcode_platform::testing::temp_dir_path("whcode-mcp-oauth").expect("创建临时目录");
    let dir = root.join("workspace");
    std::fs::create_dir_all(dir.join(".whcode")).expect("建工作区目录");
    let config = serde_json::json!({"servers": [{
        "name": "remote",
        "url": url,
        "args": [],
        "enabled": true,
        "oauth": oauth,
    }]});
    std::fs::write(dir.join(".whcode").join("mcp.json"), config.to_string()).expect("写配置");
    let trust_store = root.join("trusted-workspaces.json");
    whcode_mcp::trust::trust_in(&trust_store, &dir).expect("登记信任");
    (root, trust_store)
}

#[test]
fn authorization_code_flow_stores_token_and_manager_connects() {
    let fixture = Fixture::spawn();
    let url = fixture.mcp_url();
    let (root, trust_store) = workspace_with_oauth(
        &url,
        serde_json::json!({
            "type": "authorization_code",
            "scope": "mcp:connect",
            "clientName": "WHCode",
        }),
    );
    let workspace = root.join("workspace");
    let config = McpConfig::load(&workspace).expect("加载").expect("存在");
    let server = config.servers[0].clone();
    let store = TokenStore::file_only(root.join("config"), &workspace);
    let credential = authorize_interactive(
        &server,
        &store,
        Duration::from_secs(5),
        Duration::from_secs(5),
        Some(&|url| {
            let query = url.split_once('?').map(|(_, query)| query).unwrap_or("");
            let params = parse_query(query);
            let redirect = params.get("redirect_uri").expect("redirect_uri");
            let state = params.get("state").expect("state");
            let rest = redirect.strip_prefix("http://127.0.0.1:").expect("回环");
            let (port, path) = rest.split_once('/').expect("路径");
            let path = format!("/{path}");
            let mut stream = TcpStream::connect(("127.0.0.1", port.parse::<u16>().expect("端口")))
                .expect("连接回调监听");
            let request =
                format!("GET {path}?code=fixture-code&state={state} HTTP/1.1\r\nHost: x\r\n\r\n");
            stream.write_all(request.as_bytes()).expect("投递回调");
        }),
    )
    .expect("授权码流程");
    assert_eq!(credential.access_token, "fixture-access");
    assert_eq!(credential.refresh_token.as_deref(), Some("fixture-refresh"));
    assert!(!format!("{credential:?}").contains("fixture-access"));
    let loaded = store.load(&server).expect("读取").expect("已保存");
    assert_eq!(loaded.access_token, "fixture-access");

    let options = McpConnectOptions {
        token_store: Some(store),
        ..McpConnectOptions::default()
    };
    let manager = whcode_mcp::McpManager::connect_workspace_with_options(
        Some(&workspace),
        Some(&trust_store),
        options,
    )
    .expect("连接");
    assert!(
        manager.connect_errors().is_empty(),
        "{:?}",
        manager.connect_errors()
    );
    let manifest = manager.tool_manifest();
    let names: Vec<&str> = manifest
        .entries
        .iter()
        .filter_map(|entry| entry["function"]["name"].as_str())
        .collect();
    assert!(names.contains(&"mcp__remote__oauth_tool"), "{names:?}");
    drop(manager);
    let _cleanup = std::fs::remove_file(&trust_store);
    let _cleanup = std::fs::remove_dir_all(&root);
}

#[test]
fn client_credentials_token_is_fetched_and_stored() {
    let fixture = Fixture::spawn();
    let url = fixture.mcp_url();
    let (root, trust_store) = workspace_with_oauth(
        &url,
        serde_json::json!({
            "type": "client_credentials",
            "client_id": "cid",
            "client_secret": "sec",
            "scope": "mcp:connect",
        }),
    );
    let workspace = root.join("workspace");
    let config = McpConfig::load(&workspace).expect("加载").expect("存在");
    let server = config.servers[0].clone();
    let store = TokenStore::file_only(root.join("config"), &workspace);
    let credential = ensure_valid_token(
        &server,
        &store,
        Duration::from_secs(5),
        whcode_mcp::oauth_flow::now_ms(),
    )
    .expect("机器凭据流程")
    .expect("取得令牌");
    assert_eq!(credential.access_token, "fixture-access");
    assert_eq!(credential.token_type, "Bearer");
    assert!(!format!("{:?}", server.oauth).contains("\"sec\""));
    let loaded = store.load(&server).expect("读取").expect("已保存");
    assert_eq!(loaded.access_token, "fixture-access");
    let _cleanup = std::fs::remove_file(&trust_store);
    let _cleanup = std::fs::remove_dir_all(&root);
}
