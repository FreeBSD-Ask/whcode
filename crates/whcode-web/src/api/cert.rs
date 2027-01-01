//! 证书设置面（FR-626／627、ADR-040 决策 4）：`CertApiContext`、校验辅助与 `/api/certs*` 路由
//! （006 SA-002 从 `api.rs` 按面拆出）。

use std::sync::atomic::{AtomicBool, Ordering};

use whcode_app::cert::{self, CaKind, CertPaths, CertProbe};
use whcode_domain::{CERT_JSON_MAX_BYTES, InboundMode, TlsSettings, TlsStatus, TrustMode, WhError};

use super::*;

/// 证书 API 上下文（T190、ADR-040 决策 4）：由装配根注入，Web 层不自行打开证书库。
///
/// - `paths`：工作区证书库路径；
/// - `probe`：出站连通性校验（实现属装配根——`whcode-web` 保持零网络依赖，ADR-031）；
/// - `restart_required`：本次 `serve --web` 会话的“入站变更需重启”标记；写操作成功且
///   入站档位／服务端证书变化时置位，读操作只读取。
pub struct CertApiContext<'a> {
    /// 工作区证书库路径。
    pub paths: &'a CertPaths,
    /// 出站连通性校验实现。
    pub probe: &'a dyn CertProbe,
    /// 入站变更需重启标记（`Relaxed` 足够：单线程服务循环内读写，无跨线程顺序依赖）。
    pub restart_required: &'a AtomicBool,
    /// 本进程实际监听地址（host 字面量 + 端口）；用于拒绝“自探本进程”的必然超时。
    ///
    /// `serve --web` 为单线程服务：处理校验请求期间无法为另一条连接推进 TLS 握手，
    /// 指向自身的校验必然耗尽预算（2026-10-25 实跑实测）。拒绝并说明原因，比返回
    /// 误导性的 timeout 更可操作（NFR-222）。
    pub listen: Option<(String, u16)>,
}

impl std::fmt::Debug for CertApiContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CertApiContext")
            .field("has_probe", &true)
            .field(
                "restart_required",
                &self
                    .restart_required
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
            .field("listen", &self.listen)
            .finish_non_exhaustive()
    }
}

/// 证书设置面未接线时的统一错误（不以 404 掩盖已登记能力，ADR-032）。
fn cert_not_wired() -> WhError {
    WhError::invalid_state(
        "证书设置面未接线：本次请求未注入证书库上下文（ADR-040 决策 4）；\
         请以 serve --web 启动并确认工作区可写",
    )
}

/// 取证书上下文；未接线返回 [`cert_not_wired`]。
fn require_cert<'ctx, 'a>(
    cert: Option<&'ctx CertApiContext<'a>>,
) -> Result<&'ctx CertApiContext<'a>, WhError> {
    cert.ok_or_else(cert_not_wired)
}

/// 用会话原子标记覆盖状态里的 `restart_required`（读操作不置位，只反映已置位的变更）。
fn apply_restart(mut status: TlsStatus, cert: &CertApiContext<'_>) -> TlsStatus {
    status.restart_required = cert.restart_required.load(Ordering::Relaxed);
    status
}

/// 入站变更（档位或服务端证书）成功后置位重启标记；根证书变更不置位。
fn mark_restart(status: &TlsStatus, cert: &CertApiContext<'_>) {
    if status.restart_required {
        cert.restart_required.store(true, Ordering::Relaxed);
    }
}

/// 状态响应的统一形状（`schema_version` + 完整 `TlsStatus` 字段）。
fn tls_status_response(status: &TlsStatus) -> HttpResponse {
    match serde_json::to_value(status) {
        Ok(value) => HttpResponse::json(200, &value),
        Err(err) => error_response(&WhError::internal(format!(
            "证书状态序列化失败：{err}；请检查状态字段是否可序列化"
        ))),
    }
}

/// 证书写操作的请求体：解析前按 [`CERT_JSON_MAX_BYTES`] 拒绝（ADR-040 决策 1／4）。
///
/// 空体（全为空白）按空对象处理：`POST /api/certs/server/self-signed` 等只有可选
/// `confirm` 的路由允许不带体，仍由各路由校验必需字段。
fn cert_json_body(request: &HttpRequest) -> Result<serde_json::Value, WhError> {
    if request.body.len() > CERT_JSON_MAX_BYTES {
        return Err(WhError::parse_error(format!(
            "证书 API 请求体 {} 字节超过上限 {CERT_JSON_MAX_BYTES} 字节（解析前拒绝）；\
             请裁剪后重试（ADR-040 决策 1 的拒绝阈值）",
            request.body.len()
        )));
    }
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(serde_json::json!({}));
    }
    json_body(request)
}

/// 可选 `confirm`：缺失视为 `false`；出现但不是布尔时显式拒绝（不把字符串当布尔）。
fn optional_confirm(body: &serde_json::Value) -> Result<bool, WhError> {
    match body.get("confirm") {
        None => Ok(false),
        Some(_) => body_bool(body, "confirm"),
    }
}

/// `kind` 稳定字符串 → [`CaKind`]；未知取值返回 `invalid_state`（不回落默认）。
fn parse_ca_kind(value: &str) -> Result<CaKind, WhError> {
    match value {
        "builtin" => Ok(CaKind::Builtin),
        "extra" => Ok(CaKind::Extra),
        other => Err(WhError::invalid_state(format!(
            "未知根证书种类“{other}”；合法取值为 builtin 或 extra"
        ))),
    }
}

/// 请求体字段 `kind`（缺参数可操作报错）。
fn body_ca_kind(body: &serde_json::Value) -> Result<CaKind, WhError> {
    let value = body
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| WhError::invalid_state("缺 kind 参数（builtin／extra）"))?;
    parse_ca_kind(value)
}

/// 探测目标主机校验：非空、无 scheme／userinfo／路径、长度 ≤ 253（端口另用 `port`）。
fn probe_host(raw: &str) -> Result<String, WhError> {
    let host = raw.trim();
    if host.is_empty() {
        return Err(WhError::invalid_state("缺 host 参数（主机名或 IP 字面量）"));
    }
    if host.len() > 253 {
        return Err(WhError::invalid_state(format!(
            "host 长度 {} 超过 DNS 名称上限 253；请改用合法主机名",
            host.len()
        )));
    }
    if host.contains("://") || host.contains('@') || host.contains('/') {
        return Err(WhError::invalid_state(format!(
            "host“{host}”不得包含 ://、@ 或 /；请只给主机名或 IP 字面量，端口用 port 参数"
        )));
    }
    Ok(host.to_string())
}

/// 可选 `port`：缺失默认 443；必须是 1..=65535 的整数。
fn probe_port(body: &serde_json::Value) -> Result<u16, WhError> {
    match body.get("port") {
        None => Ok(443),
        Some(_) => {
            let value = body_i64(body, "port")?;
            u16::try_from(value)
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| {
                    WhError::invalid_state(format!("port 必须在 1..=65535（当前 {value}）"))
                })
        }
    }
}

/// 目标是否就是本进程监听地址（端口相等且主机为上送监听 host 或回环别名）。
///
/// 回环别名只认 `127.0.0.1`、`localhost`、`::1`（含方括号形式）——它们是同一台机器的
/// 同一回环接口；其他主机名不做猜测（可能经 DNS 指向本机，但无法在 Web 层可靠判定）。
fn is_self_probe(host: &str, port: u16, listen: Option<&(String, u16)>) -> bool {
    let Some((listen_host, listen_port)) = listen else {
        return false;
    };
    if port != *listen_port {
        return false;
    }
    let normalize = |value: &str| {
        value
            .trim()
            .trim_matches(|ch| ch == '[' || ch == ']')
            .to_ascii_lowercase()
    };
    let host = normalize(host);
    let listen_host = normalize(listen_host);
    let loopback = |value: &str| matches!(value, "127.0.0.1" | "localhost" | "::1");
    if host == listen_host {
        return true;
    }
    loopback(&host) && loopback(&listen_host)
}

/// 证书设置面路由处理（`(method, route)` 未命中时与拆分前一致：404 文本）。
pub(crate) fn handle_certs(
    conn: &mut Connection,
    actor: &Actor,
    request: &HttpRequest,
    route: &str,
    cert: Option<&CertApiContext<'_>>,
) -> HttpResponse {
    let policy = DefaultPolicy;
    match (request.method, route) {
        // ── 证书库设置（FR-626／627、ADR-040 决策 4；T190） ────────────────
        // 读面判 `settings.cert.read`、写面判 `settings.cert.write`；私钥只进不出
        // （任何响应都不含私钥内容）。写操作的请求体在解析前按 `CERT_JSON_MAX_BYTES` 拒绝。
        (Method::Get, "/api/certs") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let now = now_ms()?;
                let status = cert::status(cert.paths, now)?;
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/modes") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                if body.get("outbound").is_none() && body.get("inbound").is_none() {
                    return Err(WhError::invalid_state(
                        "至少需要 outbound 或 inbound 之一（builtin／system；\
                         builtin／external／off）",
                    ));
                }
                let current = cert::load_settings(cert.paths)?;
                let outbound = match body.get("outbound") {
                    Some(value) => TrustMode::parse(value.as_str().ok_or_else(|| {
                        WhError::parse_error("outbound 必须是字符串 builtin 或 system")
                    })?)?,
                    None => current.outbound,
                };
                let inbound = match body.get("inbound") {
                    Some(value) => InboundMode::parse(value.as_str().ok_or_else(|| {
                        WhError::parse_error("inbound 必须是字符串 builtin、external 或 off")
                    })?)?,
                    None => current.inbound,
                };
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let next = cert::update_settings(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    TlsSettings {
                        outbound,
                        inbound,
                        ..current
                    },
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                Ok(apply_restart(next, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/certs/ca") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let Some(kind) = request.query("kind") else {
                    return Err(WhError::invalid_state("缺 kind 参数（builtin／extra）"));
                };
                let kind = parse_ca_kind(kind.trim())?;
                let report = cert::describe_ca(cert.paths, kind)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "kind": kind.as_str(),
                    "pem": report.pem,
                    "cert_count": report.cert_count,
                    "sha256": report.sha256,
                    "modified": report.modified,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/ca") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let kind = body_ca_kind(&body)?;
                let pem = body
                    .get("pem")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        WhError::invalid_state("缺 pem 参数（字符串；extra 可为空串）")
                    })?;
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let status = cert::write_ca(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    kind,
                    pem,
                    confirm,
                    now,
                )?;
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/ca/reset") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let kind = match body.get("kind") {
                    Some(_) => body_ca_kind(&body)?,
                    None => CaKind::Builtin,
                };
                // `confirm` 接受但不强制：恢复内置资产／清空追加证书不是降档动作
                // （ADR-040 决策 4 只要求入站 off、空内置根与外部私钥确认）。
                let _confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                let status = cert::reset_ca(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    kind,
                    now,
                )?;
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Get, "/api/certs/server") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let now = now_ms()?;
                let status = cert::status(cert.paths, now)?;
                // 无证书材料不是错误：`cert_pem = null`，页面据此提示上传。
                let cert_pem = match cert::read_server_material(cert.paths) {
                    Ok(material) => Some(material.cert_pem),
                    Err(error) => {
                        let present =
                            cert.paths.server_cert().is_file() || cert.paths.server_key().is_file();
                        if present {
                            return Err(error);
                        }
                        None
                    }
                };
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "inbound": status.inbound,
                    "cert_pem": cert_pem,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/server") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let cert_pem = body
                    .get("cert_pem")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| WhError::invalid_state("缺 cert_pem 参数（PEM 证书链）"))?;
                let key_pem = body
                    .get("key_pem")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| WhError::invalid_state("缺 key_pem 参数（未加密 PEM 私钥）"))?;
                let confirm = optional_confirm(&body)?;
                // 先校验再做任何写入：不匹配的证书与私钥不留下半完成状态。
                cert::validate_server_pair(cert_pem, key_pem)?;
                let now = now_ms()?;
                let next = cert::write_server_cert(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    cert_pem,
                    key_pem,
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                let current = cert::load_settings(cert.paths)?;
                let status = if current.inbound == InboundMode::External {
                    next
                } else {
                    cert::update_settings(
                        conn,
                        cert.paths,
                        &policy,
                        actor,
                        &cert::StoreAudit,
                        TlsSettings {
                            inbound: InboundMode::External,
                            ..current
                        },
                        confirm,
                        now,
                    )
                    .map_err(|err| {
                        WhError::new(
                            err.code,
                            format!(
                                "{}；服务端证书材料已保存，但入站档位未切换到 external：\
                                 请重试把 inbound 设为 external（材料无需重新上传）",
                                err.message
                            ),
                        )
                    })?
                };
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/server/self-signed") => {
            let result = (|| -> Result<TlsStatus, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertWrite)?;
                let body = cert_json_body(request)?;
                let confirm = optional_confirm(&body)?;
                let now = now_ms()?;
                // 保留现有 SAN 并合并默认 SAN（`localhost`／`127.0.0.1`／`::1`／本机名）。
                let mut required_sans = cert::status(cert.paths, now)?.inbound.sans;
                for san in cert::default_sans() {
                    if !required_sans.contains(&san) {
                        required_sans.push(san);
                    }
                }
                let next = cert::regenerate_server_cert(
                    conn,
                    cert.paths,
                    &policy,
                    actor,
                    &cert::StoreAudit,
                    &required_sans,
                    confirm,
                    now,
                )?;
                mark_restart(&next, cert);
                let current = cert::load_settings(cert.paths)?;
                let status = if current.inbound == InboundMode::Builtin {
                    next
                } else {
                    cert::update_settings(
                        conn,
                        cert.paths,
                        &policy,
                        actor,
                        &cert::StoreAudit,
                        TlsSettings {
                            inbound: InboundMode::Builtin,
                            ..current
                        },
                        confirm,
                        now,
                    )
                    .map_err(|err| {
                        WhError::new(
                            err.code,
                            format!(
                                "{}；自签证书已重新生成，但入站档位未切换到 builtin：\
                                 请重试把 inbound 设为 builtin",
                                err.message
                            ),
                        )
                    })?
                };
                mark_restart(&status, cert);
                Ok(apply_restart(status, cert))
            })();
            match result {
                Ok(status) => tls_status_response(&status),
                Err(error) => error_response(&error),
            }
        }
        (Method::Post, "/api/certs/verify") => {
            let result = (|| -> Result<serde_json::Value, WhError> {
                let cert = require_cert(cert)?;
                require(&policy, actor, Capability::SettingsCertRead)?;
                let body = cert_json_body(request)?;
                let host = probe_host(body_str(&body, "host")?)?;
                let port = probe_port(&body)?;
                if is_self_probe(&host, port, cert.listen.as_ref()) {
                    return Err(WhError::invalid_state(format!(
                        "不能校验本进程自身的监听地址 {host}:{port}：serve --web 为单线程服务，\
                         校验请求处理期间无法为另一条连接推进 TLS 握手（必然超时）；\
                         请改用另一台主机或另一个服务实例作为校验目标"
                    )));
                }
                // 每次探测重新读取当前信任材料：出站 CA 变更立即生效（无需重启）。
                let material = cert::trust_material(cert.paths)?;
                let report = cert.probe.probe(&host, port, &material)?;
                Ok(serde_json::json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "ok": true,
                    "host": host,
                    "port": port,
                    "subject": report.subject,
                    "sans": report.sans,
                    "not_after": report.not_after,
                    "sha256": report.sha256,
                    "tls_version": report.tls_version,
                }))
            })();
            match result {
                Ok(value) => HttpResponse::json(200, &value),
                Err(error) => error_response(&error),
            }
        }
        _ => HttpResponse::text(404, "not found"),
    }
}
