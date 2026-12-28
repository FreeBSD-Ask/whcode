//! 工作区 MCP 服务器信任来源（z.C.017／CWE-829；GUI 设置面）。
//!
//! 装配根职责：直接读写用户配置目录的信任清单（`whcode_mcp::trust`），口径与
//! `whcode mcp trust|untrust|status` 一致（绑定 `.whcode/mcp.json` 内容 SHA-256）。
//! 本模块不加载 `.whcode/mcp.json`、不启动服务器、不触库；清单在工作区之外，仓库
//! 不能给自己授权。

use std::path::PathBuf;

use whcode_domain::WhError;
use whcode_gui::{McpTrustSource, McpTrustState};

/// 工作区 MCP 信任来源（用户级信任清单）。
pub(crate) struct WorkspaceMcpTrust {
    /// 工作区根（信任清单按 canonical path 记录，配置哈希相对其读取）。
    workspace: PathBuf,
}

impl WorkspaceMcpTrust {
    /// 以工作区路径构造。
    pub(crate) fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}

impl McpTrustSource for WorkspaceMcpTrust {
    fn mcp_trust_state(&self) -> Result<McpTrustState, WhError> {
        Ok(McpTrustState {
            trusted: whcode_mcp::trust::is_trusted(&self.workspace),
        })
    }

    fn trust_workspace_mcp(&self) -> Result<(), WhError> {
        whcode_mcp::trust::trust(&self.workspace).map(|_| ())
    }

    fn untrust_workspace_mcp(&self) -> Result<bool, WhError> {
        whcode_mcp::trust::untrust(&self.workspace)
    }
}
