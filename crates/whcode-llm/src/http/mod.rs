//! # 真实 LLM HTTP 传输层（FR-201／FR-203／FR-206／FR-616、NFR-215、ADR-031）
//!
//! 当前交付：有界流帧解码（[`frames`]）、五协议适配器（[`protocols`]）、剖面／凭据模型
//! （[`profile`]）、解码结果到 chunk 流的归一（[`chunks`]，T164），以及仅 `http` feature
//! 打开的阻塞式客户端（[`client`]，T163—T166；`llm run` 的装配属 T167）。
//! `http` feature 默认关闭，网络依赖只在装配根打开时进入编译图。
//! `tls`（仅 `http` feature）做操作系统的出站信任装配与只握手校验（T188、ADR-040 决策 2）。

pub mod chunks;
#[cfg(feature = "http")]
pub mod client;
pub mod errors;
pub mod frames;
pub mod option_map;
pub mod profile;
pub mod protocols;
#[cfg(feature = "http")]
pub mod tls;
/// 出站 webhook POST（P6.4／FR-788／ADR-079）：三分类结果，不重试、不跟随重定向。
#[cfg(feature = "http")]
pub mod webhook;

/// 是否回环明文端点（`http://` 且主机为回环名／地址）。
///
/// 回环明文请求不得交给环境代理：否则 `HTTP_PROXY` 会看到带凭据的请求。
/// 只看字面主机、不做 DNS：无法判定时保持默认（使用环境代理），不误关合法代理。
#[cfg(feature = "http")]
pub(crate) fn loopback_plaintext(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_else(|| authority.split(':').next().unwrap_or_default());
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

#[cfg(all(test, feature = "http"))]
mod tests {
    use super::loopback_plaintext;

    /// 只对回环明文端点关闭代理；https、外部主机与无法判定者保持默认。
    #[test]
    fn loopback_plaintext_matches_only_loopback_http() {
        for hit in [
            "http://127.0.0.1:8080/v1",
            "http://localhost",
            "http://[::1]:11434/api",
        ] {
            assert!(loopback_plaintext(hit), "{hit}");
        }
        for miss in [
            "https://127.0.0.1:8443",
            "http://evil.example:80",
            "http://127.0.0.1@evil.example/",
            "http://192.168.1.2:8080",
        ] {
            assert!(!loopback_plaintext(miss), "{miss}");
        }
    }
}
