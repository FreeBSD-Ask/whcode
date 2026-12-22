//! # 认证、Origin 校验与消息大小限制（T092、§10.2、V-110）
//!
//! - **认证**：`Authorization: Bearer <token>` 头（**token 不经 URL query 传递**，
//!   §10.2）——恒定时间比较防时序侧信道；
//! - **Origin 校验**：WebSocket 升级与跨域请求的 `Origin` 头必须命中允许集
//!   （默认回环来源）；
//! - **消息大小限制**：请求体与 WebSocket 帧的上限（§10.2）。
//!
//! 安全默认值（V-110）：认证未启用时**只允许回环来源**；token 配置不落入日志
//! （§10.1，调用方负责）。
//!
//! 边界：本模块只做判定（纯函数 + 请求检查），不做连接管理（属 [`crate::api`]）。

use whcode_domain::{ErrorCode, WhError};

/// 默认请求体/帧大小上限（字节）。
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// 附件上传路由（`POST /api/attachments`）的请求体上限（T463／ADR-128 §2.5）。
///
/// 单件 5 MiB 经 base64 膨胀约 33%（≈6.7 MiB）再加 JSON 包装余量；**只有该路由**放宽，
/// 其余请求仍按 [`MAX_MESSAGE_BYTES`]。
pub const MAX_ATTACHMENT_UPLOAD_BYTES: usize = 7 * 1024 * 1024 + 128 * 1024;

/// 按路径选请求体上限：附件上传路由用 [`MAX_ATTACHMENT_UPLOAD_BYTES`]，其余用
/// [`MAX_MESSAGE_BYTES`]。查询串不参与判定。
#[must_use]
pub fn message_limit_for_path(path: &str) -> usize {
    if path.split('?').next() == Some("/api/attachments") {
        MAX_ATTACHMENT_UPLOAD_BYTES
    } else {
        MAX_MESSAGE_BYTES
    }
}

/// 按请求体大小与路径判定（[`message_limit_for_path`] 的判定版）。
///
/// # Errors
///
/// 超过对应路径上限时返回 `invalid_state`（不可重试）。
pub fn check_message_size_for_path(path: &str, size: usize) -> Result<(), WhError> {
    let limit = message_limit_for_path(path);
    if size > limit {
        Err(WhError::new(
            ErrorCode::InvalidState,
            format!("消息 {size} 字节超过上限 {limit}（§10.2）"),
        ))
    } else {
        Ok(())
    }
}

/// 默认允许的 Origin（回环来源）。
pub const ALLOWED_ORIGINS: [&str; 2] = ["http://127.0.0.1", "http://localhost"];

fn forbidden(message: String) -> WhError {
    WhError::new(ErrorCode::PermissionDenied, message)
}

/// 恒定时间字符串比较：先各自 SHA-256，再对定长摘要做 constant-time 比较。
///
/// 直接逐字节比较会在长度不同时提前返回（泄露 token 长度），普通循环也可被优化器
/// 重排；摘要化把长度与内容都摊平到定长，`subtle::ConstantTimeEq` 提供编译器屏障
/// （ADR-132）。
fn constant_time_eq(a: &str, b: &str) -> bool {
    use sha2::{Digest as _, Sha256};
    use subtle::ConstantTimeEq as _;
    let a = Sha256::digest(a.as_bytes());
    let b = Sha256::digest(b.as_bytes());
    a.as_slice().ct_eq(b.as_slice()).into()
}

/// 认证检查：`Authorization: Bearer <token>` 头必须与配置 token 一致
/// （恒定时间比较）；**token 不经 URL query**（§10.2——调用方传入的 query 已剥离）。
///
/// # Errors
///
/// 认证启用但头缺失或不匹配时返回 `permission_denied`（不可重试）。
pub fn check_auth(
    auth_enabled: bool,
    expected_token: Option<&str>,
    authorization_header: Option<&str>,
) -> Result<(), WhError> {
    if !auth_enabled {
        return Ok(()); // 仅回环监听时合法（bind 门禁保证，V-110）。
    }
    let Some(token) = expected_token.filter(|token| !token.trim().is_empty()) else {
        return Err(forbidden(
            "认证已启用但未配置 token：拒绝请求（§10.2）".to_string(),
        ));
    };
    let Some(header) = authorization_header else {
        return Err(forbidden(
            "缺少 Authorization 头（Bearer token，§10.2）".to_string(),
        ));
    };
    let Some(bearer) = header.strip_prefix("Bearer ") else {
        return Err(forbidden(
            "Authorization 头须为 Bearer scheme（§10.2）".to_string(),
        ));
    };
    if constant_time_eq(bearer, token) {
        Ok(())
    } else {
        Err(forbidden("token 不匹配（恒定时间比较，§10.2）".to_string()))
    }
}

/// Origin 校验：请求的 `Origin` **存在时必须命中允许集**（按 scheme + host 判定，
/// **端口不参与**——浏览器携带实际端口）；**缺失 `Origin` 一律放行**。
///
/// 允许集的选取（ADR-022 2026-10-25 修订、ADR-040 决策 3）：调用方传入**非空**
/// `allowed_origins` 时始终以它为准（与认证是否启用无关）；只有传入空集时才回落到
/// [`ALLOWED_ORIGINS`]（明文回环默认）。这样 `serve --web` 在 TLS 档位下注入的
/// `https://…` 允许集不会被回环模式忽略——否则 HTTPS 页面的同源与 WebSocket 请求
/// 会因 scheme 不匹配一律 403（与 2026-10-22 记录的全串比较缺陷同类）。
///
/// 缺失放行的依据（ADR-022/ADR-023 修订）：浏览器对**同源 GET 不发送 Origin**，
/// 本机/局域网 CLI 客户端同样没有；在认证模式（Bearer token）下，跨站攻击者无法
/// 携带 `Authorization` 头（自定义头触发预检，本服务不返回 CORS 许可），token 才是
/// 更强的边界。原"认证模式要求 Origin"会让局域网浏览器一律 403（实测缺陷）。
///
/// 威胁模型：拦截**非回环来源网页**对回环服务的跨站请求。跨站浏览器请求必带
/// `Origin: http://恶意站`，host 不在允许集即拒绝；`Origin` 非秘密，按字节比较即可
/// （不要求恒定时间——恒定时间仅用于 token 比较）。
///
/// **DNS rebinding 由 [`check_host`] 承担**（2026-12-20 安全审计）：rebinding 成功后
/// 请求对浏览器是同源，**不发送 `Origin`**，只带攻击者域名的 `Host`；因此 Origin 校验
/// 对这类请求不可见，必须校验 `Host` 是否命中监听地址/回环别名。缺失 `Origin` 的放行
/// 依据仅对“非 rebinding 的同源 GET 与 CLI 客户端”成立。
///
/// # Errors
///
/// Origin 带非允许 host、格式非法时返回 `permission_denied`（不可重试）。
pub fn check_origin(allowed_origins: &[&str], origin: Option<&str>) -> Result<(), WhError> {
    let allowed: &[&str] = if allowed_origins.is_empty() {
        &ALLOWED_ORIGINS
    } else {
        allowed_origins
    };
    let Some(origin) = origin.filter(|origin| !origin.trim().is_empty()) else {
        // 缺失 Origin：同源 GET 与 CLI 客户端均不带；认证模式由 token 兜底（ADR-022/023）。
        return Ok(());
    };
    let origin = origin.trim();
    let Some(origin_key) = origin_scheme_host(origin) else {
        return Err(forbidden(format!("Origin 格式非法：{origin}")));
    };
    if allowed
        .iter()
        .any(|candidate| origin_scheme_host(candidate).as_ref() == Some(&origin_key))
    {
        Ok(())
    } else {
        Err(forbidden(format!(
            "Origin {origin} 不在允许集（§10.2、V-110）"
        )))
    }
}

/// 提取 Origin 的 `(scheme, host)` 键（小写化；端口与路径不参与，ADR-022）。
fn origin_scheme_host(origin: &str) -> Option<(String, String)> {
    let (scheme, rest) = origin.split_once("://")?;
    let authority = rest.split('/').next()?;
    if authority.is_empty() {
        return None;
    }
    // IPv6 字面量：[::1]:8080 → [::1]
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split_once(']').map(|(host, _)| host)?
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
            _ => authority,
        }
    };
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

/// Host 头校验（DNS rebinding 防线，2026-12-20 安全审计）。
///
/// rebinding 成功后的请求对浏览器是**同源**，不发送 `Origin`；攻击者域名的
/// `Host: evil.example:8080` 是唯一可见信号。允许集由调用方按实际监听地址注入
/// （回环别名 + 绑定 IP）。端口不参与匹配；缺失 Host 放行（浏览器与 HTTP/1.1
/// 客户端必带，缺失不构成 rebinding 向量）。
///
/// # Errors
///
/// Host 含 userinfo/控制字符/空白，或 host 不在允许集时返回 `permission_denied`。
pub fn check_host<S: AsRef<str>>(
    allowed_hosts: &[S],
    host_header: Option<&str>,
) -> Result<(), WhError> {
    let Some(host) = host_header.filter(|host| !host.trim().is_empty()) else {
        return Ok(());
    };
    let host = host.trim();
    if host.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err(forbidden(format!("Host 头格式非法：{host}")));
    }
    let Some(host_key) = host_without_port(host) else {
        return Err(forbidden(format!("Host 头格式非法：{host}")));
    };
    if allowed_hosts
        .iter()
        .any(|allowed| allowed.as_ref().eq_ignore_ascii_case(&host_key))
    {
        Ok(())
    } else {
        Err(forbidden(format!(
            "Host {host} 不在允许集：拒绝（DNS rebinding 防线，ADR-022）"
        )))
    }
}

/// 取 Host 的 host 部分（去端口；IPv6 去方括号）。userinfo 或非法端口返回 `None`。
fn host_without_port(authority: &str) -> Option<String> {
    if authority.contains('@') {
        return None;
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, rest) = bracketed.split_once(']')?;
        if !(rest.is_empty()
            || rest
                .strip_prefix(':')
                .is_some_and(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())))
        {
            return None;
        }
        host.to_string()
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
                host.to_string()
            }
            _ => authority.to_string(),
        }
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

/// 消息大小限制（§10.2）。
///
/// # Errors
///
/// 超过 [`MAX_MESSAGE_BYTES`] 时返回 `invalid_state`（不可重试）。
pub fn check_message_size(size: usize) -> Result<(), WhError> {
    if size > MAX_MESSAGE_BYTES {
        Err(WhError::new(
            ErrorCode::InvalidState,
            format!("消息 {size} 字节超过上限 {MAX_MESSAGE_BYTES}（§10.2）"),
        ))
    } else {
        Ok(())
    }
}

/// token 是否出现在 URL query 中（§10.2 禁止——调用方校验用）。
#[must_use]
pub fn token_in_query(url: &str, token: &str) -> bool {
    let Some((_, query)) = url.split_once('?') else {
        return false;
    };
    query.split('&').any(|pair| {
        let Some((_, value)) = pair.split_once('=') else {
            return false;
        };
        value == token
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T463／ADR-128 §2.5：只有附件上传路由放宽体上限，其余路径仍为 1 MiB；
    /// 查询串不参与判定。
    #[test]
    fn attachment_upload_route_gets_its_own_body_limit() {
        assert_eq!(
            message_limit_for_path("/api/attachments"),
            MAX_ATTACHMENT_UPLOAD_BYTES
        );
        assert_eq!(
            message_limit_for_path("/api/attachments?session=S-1"),
            MAX_ATTACHMENT_UPLOAD_BYTES
        );
        assert_eq!(message_limit_for_path("/api/llm/run"), MAX_MESSAGE_BYTES);
        assert_eq!(message_limit_for_path("/"), MAX_MESSAGE_BYTES);
        check_message_size_for_path("/api/attachments", MAX_MESSAGE_BYTES + 1)
            .expect("附件上传路由在放宽上限内必须接受");
        let err = check_message_size_for_path("/api/llm/run", MAX_MESSAGE_BYTES + 1)
            .expect_err("默认路径不得放宽");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        let err = check_message_size_for_path("/api/attachments", MAX_ATTACHMENT_UPLOAD_BYTES + 1)
            .expect_err("上传路由也必须有界");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
    }

    #[test]
    fn auth_requires_bearer_header_when_enabled() {
        // 认证启用：缺头/无 scheme/不匹配均拒绝（§10.2）。
        for header in [None, Some("Basic abc"), Some("Bearer wrong")] {
            let err = check_auth(true, Some("secret"), header).expect_err("必须拒绝");
            assert_eq!(err.code, ErrorCode::PermissionDenied);
            assert!(!err.retryable);
        }
        check_auth(true, Some("secret"), Some("Bearer secret")).expect("匹配放行");
        // 认证未启用：回环监听合法（bind 门禁保证）。
        check_auth(false, None, None).expect("回环放行");
        // 空配置 token：拒绝（认证启用但无 token）。
        check_auth(true, Some("  "), Some("Bearer anything")).expect_err("空 token 拒绝");
    }

    #[test]
    fn origin_must_be_in_allowlist() {
        let err = check_origin(&[], Some("http://evil.example")).expect_err("必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        check_origin(&[], Some("http://127.0.0.1")).expect("回环来源放行");
        check_origin(&["http://10.0.0.5:8080"], Some("http://10.0.0.5:8080"))
            .expect("对外监听的显式允许集");
    }

    /// ADR-022 2026-10-25 修订：非空允许集始终生效（与认证无关）——TLS 回环注入的
    /// `https://` 允许集必须被接受，明文 `http://` 在 TLS 模式下拒绝；空集回落明文回环默认。
    #[test]
    fn non_empty_allowlist_wins_in_both_auth_modes() {
        let https = ["https://127.0.0.1:8443"];
        check_origin(&https, Some("https://127.0.0.1")).expect("TLS 回环 https 来源放行");
        check_origin(&https, Some("https://127.0.0.1:8443")).expect("端口不参与命中");
        let err = check_origin(&https, Some("http://127.0.0.1:8443"))
            .expect_err("TLS 模式下明文 scheme 必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        let err = check_origin(&https, Some("http://127.0.0.1")).expect_err("明文来源必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);

        // 空集：回落到明文回环默认，https 来源不得混入。
        check_origin(&[], Some("http://127.0.0.1:8737")).expect("空集回落明文回环");
        let err = check_origin(&[], Some("https://127.0.0.1"))
            .expect_err("空集不得接受 https 来源（明文档位的允许集）");
        assert_eq!(err.code, ErrorCode::PermissionDenied, "{err}");
        // 缺 Origin 的两种模式语义不变。
        check_origin(&https, None).expect("缺 Origin 放行（ADR-023）");
    }

    /// ADR-022：按 scheme + host 判定（端口不参与）；缺失 Origin 一律放行（认证由 token
    /// 兜底，ADR-023）；恶意 host 一律拒绝（威胁模型不变）。
    #[test]
    fn origin_matching_is_port_agnostic_and_mode_aware() {
        // 真实浏览器携带实际端口——必须放行（修订前全串比较会 403）。
        check_origin(&[], Some("http://127.0.0.1:8737")).expect("端口不参与命中");
        check_origin(&[], Some("http://localhost:3000")).expect("localhost 任意端口");
        check_origin(&ALLOWED_ORIGINS, Some("http://127.0.0.1:8080"))
            .expect("显式允许集同样按 host 命中");

        // 缺失/空白 Origin：均放行（同源 GET 与 CLI 不带 Origin；认证由 token 兜底）。
        check_origin(&[], None).expect("回环模式缺 Origin 放行");
        check_origin(&[], Some("   ")).expect("空白 Origin 视为缺失");
        check_origin(&ALLOWED_ORIGINS, None).expect("认证模式缺 Origin 放行（ADR-023）");

        // 威胁模型：非回环 host 拒绝——含相似前缀/任意端口/大小写伪装。
        for evil in [
            "http://evil.example",
            "http://evil.example:80",
            "http://127.0.0.1.evil.example",
            "http://localhost.evil.example",
            "https://127.0.0.1",
        ] {
            let err = check_origin(&[], Some(evil)).expect_err("非回环 host 必须拒绝");
            assert_eq!(err.code, ErrorCode::PermissionDenied, "{evil}: {err}");
        }
        // 大小写与 IPv6 字面量的键提取（大小写不敏感；IPv6 去括号与端口）。
        check_origin(&[], Some("HTTP://LocalHost:8080")).expect("scheme/host 大小写不敏感");
        check_origin(&["http://[::1]:9000"], Some("http://[::1]")).expect("IPv6 字面量");
        let err = check_origin(&[], Some("not-an-origin")).expect_err("无 scheme 拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied, "{err}");
    }

    #[test]
    fn message_size_is_bounded() {
        check_message_size(0).expect("零字节消息合法");
        check_message_size(MAX_MESSAGE_BYTES).expect("恰好上限的消息合法");
        let err = check_message_size(MAX_MESSAGE_BYTES + 1).expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(!err.retryable);
    }

    #[test]
    fn token_must_not_pass_through_url_query() {
        assert!(
            token_in_query("/api/status?token=secret", "secret"),
            "query 中的 token 必须检出"
        );
        assert!(!token_in_query("/api/status", "secret"));
        assert!(!token_in_query("/api/status?other=1", "secret"));
        // §10.2：正确方式是 Authorization 头。
        check_auth(true, Some("secret"), Some("Bearer secret")).expect("头传递合法");
    }

    #[test]
    fn host_header_must_match_allowlist() {
        let allowed = ["127.0.0.1", "localhost", "::1"];
        for host in [
            Some("127.0.0.1:8080"),
            Some("localhost:8080"),
            Some("LOCALHOST"),
            Some("[::1]:9000"),
        ] {
            check_host(&allowed, host).unwrap_or_else(|err| panic!("{host:?} 应放行：{err}"));
        }
        for host in [
            Some("evil.example:8080"),
            Some("127.0.0.1.evil.example"),
            Some("user@127.0.0.1"),
            Some("127.0.0.1 bad"),
            Some("[::1"),
        ] {
            let err = check_host(&allowed, host).expect_err("非法 Host 必须拒绝");
            assert_eq!(err.code, ErrorCode::PermissionDenied, "Host：{host:?}");
        }
        // 缺失 Host 不构成 rebinding 向量：放行（浏览器与 HTTP/1.1 客户端必带）。
        check_host(&allowed, None).expect("缺失 Host 放行");
        check_host(&allowed, Some("   ")).expect("空白 Host 放行");
    }
}
