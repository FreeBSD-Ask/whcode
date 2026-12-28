//! `serve --ssh` 装配与绑定校验（006 SA-002 从 `serve.rs` 按面拆出）。

use super::*;

/// `serve --ssh` 装配（T096—T098、ADR-030）：工作区库 → SSH 状态目录（主机密钥/
/// 授权清单）→ 单写者执行器 → russh 监听。默认仅回环（`127.0.0.1:0`，OS 分配端口，
/// 启动时打印实际地址）；`--bind` 显式指定。`--token-file` 不适用于 SSH（认证是公钥）。
pub(crate) fn serve_ssh(
    workspace: &Path,
    config: &Config,
    bind_addr: Option<&str>,
) -> Result<(), WhError> {
    let bind = bind_addr.unwrap_or(whcode_ssh::server::DEFAULT_BIND_ADDR);
    validate_ssh_bind(bind)?;
    let connection = workspace::open_workspace_db(workspace, config)?;
    let params = whcode_ssh::server::SshServeParams {
        workspace_dir: workspace.to_path_buf(),
        connection,
        bind: bind.to_string(),
        // M7 默认装配：只读能力 + 无 Shell（FR-608 安全默认；显式授权属配置面，见 ADR-030）。
        config: whcode_ssh::server::SshServerConfig::default(),
    };
    whcode_ssh::server::serve_ssh_blocking(params)
}

/// SSH 监听地址边界（与 Web 同口径，ADR-023）：仅回环或 RFC1918 私网；公网/通配拒绝。
///
/// SSH 始终是公钥认证，故局域网监听无需额外的认证开关。
pub(crate) fn validate_ssh_bind(bind: &str) -> Result<(), WhError> {
    if whcode_web::bind::is_loopback(bind) || whcode_web::bind::is_lan(bind) {
        return Ok(());
    }
    Err(WhError::new(
        ErrorCode::InvalidState,
        format!("SSH 绑定 {bind} 不在局域网范围（仅回环或 RFC1918 私网，ADR-023）：拒绝启动"),
    ))
}
