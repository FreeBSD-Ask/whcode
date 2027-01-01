//! `web-smoke` 门禁：Web 服务端冒烟（FR-603、ADR-023／ADR-040；T457／ADR-116）。
//!
//! 等价目标：`.github/scripts/web-smoke.py`。判据（可归因信号，不用“进程没崩”冒充通过）：
//! 1. `whcode serve --web --bind 127.0.0.1:<端口>` 启动后，`GET /api/chat/projection?session=S`
//!    返回 200 且信封含 `schema_version`（2026-12-26 修订：原探的 `GET /api/status` 已随
//!    ADR-131 退役 `spec.status` 管理面而删除，现返 404；就绪与信封信号改由会话投影承担）；
//! 2. `GET /api/sessions` 返回 200 与 `sessions` 数组（至少一条，即冒烟会话）；
//! 3. `GET /` 返回 HTML（含 `<html` 或 `<!DOCTYPE`）；
//! 4. 停止服务进程后无残留（口径见 ADR-116 §2.4）。
//!
//! 入站默认 TLS（ADR-040）：本门禁按默认档位用 **https** 访问回环地址，信任锚是 serve
//! 启动时在 workspace 内生成的自签 `server-cert.pem`；hostname 与链校验保持开启。证书
//! 内容、指纹与浏览器信任**不**由本门禁证明（归 T192 的真实握手证据），不得把通过当作
//! TLS 配置正确的结论。工作区建在仓库外临时目录，只监听 127.0.0.1。
//!
//! 与 Python 版的实现差异（ADR-116 登记）：
//! - TLS 由 `rustls` 客户端完成（信任锚仅 workspace 证书，不加载系统根、不关闭校验），
//!   HTTP/1.1 请求由本工具拼装（`Connection: close`，读到 EOF 定界），不引入 HTTP 客户端 crate；
//! - 优雅停止判据由“退出码 ∈ {0,1,−15,143}”改为“终止后无残留”：Rust 的 `Child::kill` 在
//!   Unix 下是 SIGKILL，无法由安全 Rust 发出 SIGTERM；该改判只证明可被停止且不残留，
//!   可优雅停止仍由 serve 的 Ctrl-C 路径承担（人工证据）；
//! - 超时与等待上限沿用 Python 版常量（种子 120 s、证书 120 s、就绪 30 s、单请求 2 s）。
//! - 环境变量 `WHCODE_WEB_SMOKE_DEBUG=1` 时打印就绪探测失败原因（默认关闭）。
//!
//! 本子命令是可选特性 `web-smoke`（默认关闭）：构建与调用都需
//! `--features web-smoke`，否则返回 2 并提示（依赖面见 ADR-116 §4）。
//!
//! 用法：
//!   whcode-xtask web-smoke [--exe target/release/whcode.exe] [--json artifacts/web-smoke.json]

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::RootCertStore;
use rustls::client::ClientConnection;
use rustls_pki_types::{CertificateDer, ServerName};

use super::child::{self, Daemon};
use super::json::{self, Json};
use super::paths::safe_path;

const SEED_TIMEOUT: Duration = Duration::from_secs(120);
const CERT_TIMEOUT: Duration = Duration::from_secs(120);
const READY_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
/// 响应体上限：冒烟响应很小，上限只作失控保护。
const MAX_RESPONSE: usize = 4 << 20;

struct CheckResult {
    name: &'static str,
    ok: bool,
    detail: String,
}

struct Response {
    code: u16,
    content_type: String,
    body: Vec<u8>,
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut values = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for character in input.bytes() {
        if character == b'=' {
            break;
        }
        if character.is_ascii_whitespace() {
            continue;
        }
        let Some(index) = TABLE.iter().position(|value| *value == character) else {
            return Err(format!("非法 base64 字符：{}", character as char));
        };
        buffer = (buffer << 6) | index as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            values.push((buffer >> bits) as u8);
        }
    }
    if bits > 0 && (buffer & ((1 << bits) - 1)) != 0 {
        return Err("base64 尾部含非零填充位".to_string());
    }
    Ok(values)
}

/// 读取 workspace 自签证书 PEM 的第一个 CERTIFICATE 段并解出 DER。
fn parse_cert_pem(text: &str) -> Result<Vec<u8>, String> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let start = text
        .find(BEGIN)
        .map(|index| index + BEGIN.len())
        .ok_or_else(|| "PEM 缺少 CERTIFICATE 起始标记".to_string())?;
    let end = text[start..]
        .find(END)
        .ok_or_else(|| "PEM 缺少 CERTIFICATE 结束标记".to_string())?;
    let body: String = text[start..start + end]
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    base64_decode(&body)
}

fn tls_config(cert: &Path) -> Result<rustls::ClientConfig, String> {
    let text = std::fs::read_to_string(cert)
        .map_err(|err| format!("读取服务端证书 {} 失败：{err}", cert.display()))?;
    let der = parse_cert_pem(&text)?;
    let certificate = CertificateDer::from(der);
    let mut roots = RootCertStore::empty();
    roots
        .add(certificate)
        .map_err(|err| format!("加载信任锚失败：{err}"))?;
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|err| format!("TLS 协议版本不可用：{err}"))?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

fn build_request(host: &str, port: u16, target: &str) -> Vec<u8> {
    format!(
        "GET {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nAccept: */*\r\n\r\n"
    )
    .into_bytes()
}

/// 头里的 Content-Length（大小写不敏感）；缺省返回 None，表示按连接关闭定界。
fn content_length(head: &str) -> Option<usize> {
    head.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())
            .flatten()
    })
}

fn parse_response(raw: &[u8]) -> Result<Response, String> {
    let separator = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "响应缺少头/体分隔（HTTP/1.1）".to_string())?;
    let head =
        std::str::from_utf8(&raw[..separator]).map_err(|err| format!("响应头非 UTF-8：{err}"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or("响应缺少状态行")?;
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("状态行无法解析：{status_line}"))?;
    let mut content_type = String::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-type")
        {
            content_type = value.trim().to_string();
        }
    }
    let body = raw[separator + 4..].to_vec();
    if let Some(expected) = content_length(head) {
        // 按连接关闭定界时若头声明了长度，body 必须读满；不足即截断（不得以部分冒充实）。
        if body.len() != expected {
            return Err(format!(
                "响应体被截断：声明 {expected} 字节，实际 {} 字节",
                body.len()
            ));
        }
    }
    Ok(Response {
        code,
        content_type,
        body,
    })
}

fn https_get(
    config: &Arc<rustls::ClientConfig>,
    host: &str,
    port: u16,
    target: &str,
    timeout: Duration,
) -> Result<Response, String> {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    let tcp = TcpStream::connect_timeout(&address, timeout)
        .map_err(|err| format!("连接回环 {address} 失败：{err}"))?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    // `ClientConnection::new` 要求 `'static` 主机名：由 `String` 构造（不回传引用）。
    let server_name = ServerName::try_from(host.to_string())
        .map_err(|err| format!("主机名 {host} 非法：{err}"))?;
    let connection = ClientConnection::new(Arc::clone(config), server_name)
        .map_err(|err| format!("TLS 握手失败：{err}"))?;
    let mut tls = rustls::StreamOwned::new(connection, tcp);
    tls.write_all(&build_request(host, port, target))
        .map_err(|err| format!("请求写入失败：{err}"))?;
    tls.flush().ok();
    let mut raw = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    let deadline = Instant::now() + timeout;
    loop {
        match tls.read(&mut buffer) {
            Ok(0) => break,
            Ok(size) => {
                raw.extend_from_slice(&buffer[..size]);
                if raw.len() > MAX_RESPONSE {
                    return Err("响应体超过上限".to_string());
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err("读取超时".to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            // HTTP/1.1 以 `Connection: close` 定界：服务端发完响应直接关闭 TCP，不发
            // TLS close_notify（RFC 9110 §9.6）。rustls 因此报 unexpected-eof；这属于
            // “响应已按连接关闭定界结束”，不是失败（与 curl 同口径）。
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(format!("响应读取失败：{err}")),
        }
    }
    parse_response(&raw)
}

fn first_text<'a>(value: &'a Json, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(key))
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
}

fn type_name(value: &Json) -> &'static str {
    match value {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

fn envelope_keys_detail(value: &Json) -> String {
    match value {
        Json::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let head: Vec<String> = keys.iter().take(8).map(|key| format!("'{key}'")).collect();
            format!("keys=[{}]", head.join(", "))
        }
        other => type_name(other).to_string(),
    }
}

fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|err| format!("分配回环端口失败：{err}"))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|err| format!("读取回环端口失败：{err}"))
}

fn session_id_from(envelope: &Json) -> Option<String> {
    first_text(envelope, &["session_id", "id"])
        .map(str::to_string)
        .or_else(|| {
            envelope
                .get("data")
                .and_then(|data| data.get("session"))
                .and_then(|session| first_text(session, &["id"]))
                .map(str::to_string)
        })
}

/// 报告文本：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形（2 空格缩进、
/// 数组元素各占一行、末尾换行）。
fn report_json(
    exe: &str,
    bind: &str,
    workspace: &str,
    checks: &[CheckResult],
    failed: usize,
) -> String {
    let mut text = String::from("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!("  \"exe\": \"{}\",\n", json::escape(exe)));
    text.push_str(&format!("  \"bind\": \"{}\",\n", json::escape(bind)));
    text.push_str(&format!(
        "  \"workspace\": \"{}\",\n",
        json::escape(workspace)
    ));
    text.push_str("  \"checks\": [\n");
    for (index, check) in checks.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!(
            "      \"check\": \"{}\",\n",
            json::escape(check.name)
        ));
        text.push_str(&format!(
            "      \"ok\": {},\n",
            if check.ok { "true" } else { "false" }
        ));
        text.push_str(&format!(
            "      \"detail\": \"{}\"\n",
            json::escape(&check.detail)
        ));
        text.push_str("    }");
        text.push_str(if index + 1 == checks.len() {
            "\n"
        } else {
            ",\n"
        });
    }
    text.push_str("  ],\n");
    text.push_str(&format!("  \"failed\": {failed}\n"));
    text.push_str("}\n");
    text
}

fn parse_args(args: &[String]) -> Result<(Option<String>, Option<String>), String> {
    let mut exe: Option<String> = None;
    let mut report: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].clone();
        match flag.as_str() {
            "--exe" | "--json" => {
                index += 1;
                let value = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| format!("{flag} 缺少取值"))?;
                if flag == "--exe" {
                    exe = Some(value);
                } else {
                    report = Some(value);
                }
            }
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    Ok((exe, report))
}

fn fail(message: &str) -> Result<i32, String> {
    eprintln!("{message}");
    Ok(1)
}

pub(crate) fn gate_web_smoke(root: &Path, args: &[String]) -> Result<i32, String> {
    let (exe_arg, report_arg) = parse_args(args)?;
    let exe = safe_path(
        exe_arg.as_deref().unwrap_or("target/release/whcode.exe"),
        root,
    )?;
    if !exe.is_file() {
        return fail(&format!(
            "缺少可执行文件：{}（先 cargo build --release -p whcode-bin）",
            exe.display()
        ));
    }
    let report = safe_path(
        report_arg.as_deref().unwrap_or("artifacts/web-smoke.json"),
        root,
    )?;
    let workspace = child::temp_dir("whcode-web-smoke");
    std::fs::create_dir_all(&workspace)
        .map_err(|err| format!("无法创建工作区 {}：{err}", workspace.display()))?;
    let workspace_arg = workspace.to_string_lossy().into_owned();

    // 先建一个会话：/api/chat/projection 需要 session 参数，且 /api/sessions 至少要有
    // 一条（即本次冒烟会话），否则“空库也 200”会冒充通过。
    let seed = child::run(
        &exe,
        &[
            "--workspace".to_string(),
            workspace_arg.clone(),
            "session".to_string(),
            "new".to_string(),
            "--title".to_string(),
            "冒烟".to_string(),
            "--json".to_string(),
        ],
        SEED_TIMEOUT,
    );
    if let Some(error) = &seed.spawn_error {
        return fail(&format!("创建会话失败（启动）：{error}"));
    }
    if seed.code != Some(0) {
        let output = if seed.stderr.trim().is_empty() {
            seed.stdout.clone()
        } else {
            seed.stderr.clone()
        };
        return fail(&format!(
            "创建会话失败（{}）：{}",
            seed.code
                .map_or_else(|| "terminated".to_string(), |code| code.to_string()),
            output.trim()
        ));
    }
    let envelope = json::parse(&seed.stdout).map_err(|err| format!("会话信封解析失败：{err}"))?;
    let Some(session_id) = session_id_from(&envelope) else {
        return fail(&format!("会话信封缺少 session id：{}", seed.stdout.trim()));
    };

    let port = free_port()?;
    let host = "127.0.0.1";
    let bind = format!("{host}:{port}");
    let serve_args = vec![
        "serve".to_string(),
        "--web".to_string(),
        "--bind".to_string(),
        bind.clone(),
        "--workspace".to_string(),
        workspace_arg.clone(),
    ];
    let mut serve = Daemon::spawn(&exe, &serve_args)?;

    // 信任锚是 serve 启动时生成在 workspace 内的自签证书；hostname 与链校验保持开启。
    let cert = workspace.join(".whcode/certs/server-cert.pem");
    let cert_deadline = Instant::now() + CERT_TIMEOUT;
    while Instant::now() < cert_deadline {
        if cert.is_file() {
            break;
        }
        if serve.poll().is_some() {
            let (out, err) = serve.drain();
            let output = if err.trim().is_empty() { out } else { err };
            return fail(&format!("serve 提前退出：{}", output.trim()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !cert.is_file() {
        return fail(&format!(
            "{CERT_TIMEOUT:?} 内未找到服务端自签证书：{}",
            cert.display()
        ));
    }
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = Arc::new(tls_config(&cert)?);

    let mut checks: Vec<CheckResult> = Vec::new();
    let target = format!("/api/chat/projection?session={session_id}");
    let projection_response;
    let ready_deadline = Instant::now() + READY_TIMEOUT;
    loop {
        match https_get(&config, host, port, &target, REQUEST_TIMEOUT) {
            Ok(response) if response.code == 200 => {
                projection_response = Some(response);
                break;
            }
            // 非 200 也要留痕：`/api/status` 退役后旧口径在此表现为持续 404，
            // 只有“就绪超时”一条结论无法定位是路由不存在还是服务未起。
            Ok(response) => {
                if std::env::var_os("WHCODE_WEB_SMOKE_DEBUG").is_some() {
                    eprintln!("[debug] 就绪探测非 200：{}", response.code);
                }
            }
            Err(err) => {
                if std::env::var_os("WHCODE_WEB_SMOKE_DEBUG").is_some() {
                    eprintln!("[debug] 就绪探测失败：{err}");
                }
            }
        }
        if serve.poll().is_some() {
            let (out, err) = serve.drain();
            let output = if err.trim().is_empty() { out } else { err };
            return fail(&format!("服务进程提前退出：{}", output.trim()));
        }
        if Instant::now() >= ready_deadline {
            return fail(&format!("{READY_TIMEOUT:?} 内 /api/chat/projection 未就绪"));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let projection = projection_response.expect("就绪循环仅在 200 时跳出");
    checks.push(CheckResult {
        name: "api_projection_http",
        ok: projection.code == 200,
        detail: format!("{} {}", projection.code, projection.content_type),
    });

    let payload = json::parse(&String::from_utf8_lossy(&projection.body))
        .map_err(|err| format!("投影信封解析失败：{err}"))?;
    // 信封须同时满足“含 schema_version”与“session_id 就是冒烟会话”：只验前者时，
    // 任意返回 200 JSON 的路由都能冒充就绪（旧 `/api/status` 404 即由此漏判）。
    let envelope_ok = matches!(&payload, Json::Object(_) if payload.get("schema_version").is_some())
        && first_text(&payload, &["session_id"]) == Some(session_id.as_str());
    checks.push(CheckResult {
        name: "api_projection_envelope",
        ok: envelope_ok,
        detail: envelope_keys_detail(&payload),
    });

    let sessions = https_get(&config, host, port, "/api/sessions", REQUEST_TIMEOUT);
    let sessions_response = sessions?;
    let sessions_payload = if sessions_response.code == 200 {
        json::parse(&String::from_utf8_lossy(&sessions_response.body)).ok()
    } else {
        None
    };
    let sessions_ok = sessions_response.code == 200
        && matches!(
            &sessions_payload,
            Some(Json::Object(map))
                if map.get("sessions").and_then(Json::as_array).is_some_and(|items| !items.is_empty())
        );
    checks.push(CheckResult {
        name: "api_sessions_json",
        ok: sessions_ok,
        detail: format!(
            "{} {}",
            sessions_response.code, sessions_response.content_type
        ),
    });

    let index_response = https_get(&config, host, port, "/", REQUEST_TIMEOUT)?;
    let lowered = String::from_utf8_lossy(&index_response.body).to_lowercase();
    let html = lowered.contains("<html") || lowered.contains("<!doctype");
    checks.push(CheckResult {
        name: "index_html",
        ok: index_response.code == 200 && html,
        detail: format!(
            "{} {} bytes={}",
            index_response.code,
            index_response.content_type,
            index_response.body.len()
        ),
    });

    // 优雅停止判据（ADR-116 §2.4）：终止后无残留即可；可优雅停止由 Ctrl-C 路径承担。
    let (stopped, label) = serve.stop();
    checks.push(CheckResult {
        name: "graceful_shutdown",
        ok: stopped,
        detail: format!("exit={label}"),
    });

    let failed = checks.iter().filter(|check| !check.ok).count();
    let exe_text = exe.to_string_lossy().into_owned();
    let text = report_json(&exe_text, &bind, &workspace_arg, &checks, failed);
    if let Some(parent) = report.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("无法创建报告目录 {}：{err}", parent.display()))?;
    }
    std::fs::write(&report, text).map_err(|err| format!("{}：{err}", report.display()))?;
    for check in &checks {
        println!(
            "{} {}: {}",
            if check.ok { "PASS" } else { "FAIL" },
            check.name,
            check.detail
        );
    }
    println!("报告：{}", report.display());
    Ok(if failed == 0 { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_standard_alphabet() {
        assert_eq!(
            base64_decode("SGVsbG8sIHdvcmxkIQ==").unwrap(),
            b"Hello, world!"
        );
        assert_eq!(base64_decode("YWJj").unwrap(), b"abc");
        assert_eq!(base64_decode("YWJjZA==").unwrap(), b"abcd");
        assert_eq!(base64_decode("YQ==\n").unwrap(), b"a");
        assert!(base64_decode("YW*J").is_err());
        assert!(base64_decode("YW====").is_err());
    }

    #[test]
    fn cert_pem_extracts_first_block() {
        let pem = "-----BEGIN CERTIFICATE-----\nSGVsbG8sIHdvcmxkIQ==\n-----END CERTIFICATE-----\n";
        assert_eq!(parse_cert_pem(pem).unwrap(), b"Hello, world!");
        let error = parse_cert_pem("no markers here").expect_err("无 PEM 标记必须拒绝");
        assert!(error.contains("起始标记"), "{error}");
        let error = parse_cert_pem("-----BEGIN CERTIFICATE-----\nYW*J\n-----END CERTIFICATE-----")
            .expect_err("非法 base64 必须拒绝");
        assert!(error.contains("非法 base64"), "{error}");
    }

    #[test]
    fn parse_response_reads_status_headers_and_body() {
        let raw =
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"schema_version\":1}";
        let parsed = parse_response(raw).expect("解析");
        assert_eq!(parsed.code, 200);
        assert_eq!(parsed.content_type, "application/json");
        assert_eq!(parsed.body, b"{\"schema_version\":1}");
        let lower = b"HTTP/1.1 404 not found\r\ncontent-type: text/plain\r\n\r\nmissing";
        let parsed = parse_response(lower).expect("解析");
        assert_eq!(parsed.code, 404);
        assert_eq!(parsed.content_type, "text/plain");
        assert!(parse_response(b"not http at all").is_err());
        assert!(parse_response(b"HTTP/1.1 200\r\n").is_err());
    }

    #[test]
    fn request_uses_close_and_host_headers() {
        let request = String::from_utf8(build_request(
            "127.0.0.1",
            8080,
            "/api/chat/projection?session=S-1",
        ))
        .expect("utf8");
        assert_eq!(
            request,
            "GET /api/chat/projection?session=S-1 HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nConnection: close\r\nAccept: */*\r\n\r\n"
        );
    }

    #[test]
    fn envelope_keys_detail_matches_python_shape() {
        let value = json::parse(r#"{"b":1,"a":"x","c":[]}"#).expect("解析");
        assert_eq!(envelope_keys_detail(&value), "keys=['a', 'b', 'c']");
        assert_eq!(envelope_keys_detail(&json::parse("[]").unwrap()), "list");
        assert_eq!(
            envelope_keys_detail(&json::parse("null").unwrap()),
            "NoneType"
        );
        let many = json::parse(r#"{"h":1,"g":1,"f":1,"e":1,"d":1,"c":1,"b":1,"a":1,"z":1}"#)
            .expect("解析");
        assert_eq!(
            envelope_keys_detail(&many).len(),
            "keys=['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h']".len()
        );
    }

    #[test]
    fn session_id_from_reads_three_envelope_shapes() {
        assert_eq!(
            session_id_from(&json::parse(r#"{"session_id":"s1"}"#).unwrap()),
            Some("s1".to_string())
        );
        assert_eq!(
            session_id_from(&json::parse(r#"{"id":"s2"}"#).unwrap()),
            Some("s2".to_string())
        );
        assert_eq!(
            session_id_from(&json::parse(r#"{"data":{"session":{"id":"s3"}}}"#).unwrap()),
            Some("s3".to_string())
        );
        assert_eq!(
            session_id_from(&json::parse(r#"{"other":1}"#).unwrap()),
            None
        );
    }

    #[test]
    fn report_json_matches_python_shape() {
        let checks = [
            CheckResult {
                name: "api_status_http",
                ok: true,
                detail: "200 application/json".to_string(),
            },
            CheckResult {
                name: "index_html",
                ok: false,
                detail: "404 text/plain bytes=7".to_string(),
            },
        ];
        let text = report_json("C:/x/whcode.exe", "127.0.0.1:8080", "C:/tmp/ws", &checks, 1);
        assert!(text.starts_with("{\n  \"schema_version\": 1,\n  \"exe\": \"C:/x/whcode.exe\",\n"));
        assert!(text.contains("  \"bind\": \"127.0.0.1:8080\",\n"));
        assert!(text.contains("    \"check\": \"api_status_http\",\n      \"ok\": true,\n"));
        assert!(text.ends_with("  \"failed\": 1\n}\n"));
        assert!(!text.contains("manual_gaps"));
    }
}
