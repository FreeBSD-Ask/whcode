//! 入站 TLS 档位、监听地址与 SAN／Origin／Host 白名单（006 SA-002 从 `serve.rs` 按面拆出）。

use super::*;

/// 有效入站档位：`--tls` 参数 > 工作区设置 > 默认 `builtin`（ADR-040 决策 3）。
///
/// # Errors
///
/// `--tls` 取值不是 `builtin`／`external`／`off` 时返回 `parse_error`，不回落默认档位。
pub(crate) fn resolve_inbound_mode(
    param: Option<&str>,
    settings: InboundMode,
) -> Result<InboundMode, WhError> {
    match param {
        Some(value) => InboundMode::parse(value),
        None => Ok(settings),
    }
}

/// 入站自签证书必须覆盖的 SAN：`localhost`、`127.0.0.1`、`::1`、本机名，以及 `--bind`
/// 为 IP 字面量时的该 IP（ADR-040 决策 3）。默认项补齐与去重由 `whcode-app::cert` 负责。
pub(crate) fn required_sans(bind_addr: Option<&str>) -> Vec<String> {
    let mut sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    if let Some(name) = whcode_platform::hostname() {
        sans.push(name);
    }
    let host = bind_addr.unwrap_or(whcode_web::bind::DEFAULT_BIND);
    if let Ok(socket) = host.parse::<SocketAddr>() {
        sans.push(socket.ip().to_string());
    } else if let Ok(ip) = host.parse::<IpAddr>() {
        sans.push(ip.to_string());
    }
    sans
}

/// Origin 允许集：启用 TLS 时 scheme 为 `https`，`--tls off` 为 `http`（ADR-040 决策 3）。
///
/// host 与端口语义不变：端口不参与匹配（`whcode-web::security::origin_scheme_host`），
/// 非回环监听额外允许 `localhost` 与 `127.0.0.1`（ADR-022）。
pub(crate) fn origin_allowlist(addr: SocketAddr, tls_enabled: bool) -> Vec<String> {
    let scheme = if tls_enabled { "https" } else { "http" };
    let mut origins = vec![format!("{scheme}://{addr}")];
    if !addr.ip().is_loopback() {
        origins.push(format!("{scheme}://localhost:{}", addr.port()));
        origins.push(format!("{scheme}://127.0.0.1:{}", addr.port()));
    }
    origins
}

/// Host 允许集（DNS rebinding 防线）：绑定 IP + 回环别名；端口不参与匹配。
///
/// 回环监听允许 `localhost`／`127.0.0.1`／`::1`；非回环监听允许绑定 IP 与本机
/// 回环别名（与 [`origin_allowlist`] 同口径）。不含机器名与任意域名：rebinding
/// 的 `Host` 是攻击者域名，必须落在允许集之外。
pub(crate) fn host_allowlist(addr: SocketAddr) -> Vec<String> {
    let mut hosts = vec![
        addr.ip().to_string(),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    hosts.sort();
    hosts.dedup();
    hosts
}

/// 按入站档位准备 TLS 服务端配置。
///
/// `off` 返回 `None` 且**不触碰证书库**（只读工作区不因无关写入被阻断）；`builtin`／
/// `external` 初始化证书库并读取受管材料，任一失败即拒绝启动——错误列出证书库路径与
/// `--tls off`，不静默降级明文（ADR-040 决策 3）。
///
/// # Errors
///
/// 证书库不可写、设置损坏、证书材料缺失／超限、或证书与私钥不可用时返回 [`WhError`]。
pub(crate) fn prepare_tls(
    workspace: &Path,
    inbound: InboundMode,
    required_sans: &[String],
    now_ms: u64,
) -> Result<Option<Arc<ServerConfig>>, WhError> {
    if inbound == InboundMode::Off {
        return Ok(None);
    }
    let paths = CertPaths::for_workspace(workspace);
    let report = ensure_initialized(&paths, required_sans, now_ms).map_err(|err| {
        WhError::new(
            err.code,
            format!(
                "{}；证书库目录 {}（可删除该目录重建，或用 --tls off 显式回到明文 HTTP，\
                 ADR-040 决策 3）",
                err.message,
                paths.dir.display()
            ),
        )
    })?;
    for note in &report.notes {
        println!("证书库：{note}");
    }
    let material = read_server_material(&paths).map_err(|err| {
        WhError::new(
            err.code,
            format!(
                "{}（入站档位 {} 必须有证书材料；--tls off 为显式退路）",
                err.message,
                inbound.as_str()
            ),
        )
    })?;
    let config = tls::server_config(&material.cert_pem, &material.key_pem).map_err(|err| {
        WhError::new(
            err.code,
            format!("{}；证书库目录 {}", err.message, paths.dir.display()),
        )
    })?;
    Ok(Some(config))
}

/// 当前 Unix 毫秒（证书有效期判定与审计时间戳）。
pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
