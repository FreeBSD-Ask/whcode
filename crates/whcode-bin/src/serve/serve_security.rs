//! 服务安全上下文、审批策略与证书配置（006 SA-002 从 `serve.rs` 按面拆出）。

use super::*;

/// 服务安全配置（认证/Origin 允许集，ADR-023）。
pub(crate) struct ServeSecurity {
    pub(crate) auth_enabled: bool,
    pub(crate) token: Option<String>,
    /// Origin 允许集：`serve_web` 一律按协议注入（TLS → `https`，明文 → `http`）；
    /// 为空时 `security::check_origin` 回落到明文回环默认（ADR-022 2026-10-25 修订）。
    pub(crate) origins: Vec<String>,
    /// Host 允许集（DNS rebinding 防线，2026-12-20 安全审计）：绑定 IP + 回环别名。
    /// 每个请求都先过 [`whcode_web::security::check_host`]，静态资源同样适用。
    pub(crate) hosts: Vec<String>,
    /// FR-625 默认语言（`ui.locale` → `WHCODE_UI_LOCALE` → LANG/LC_ALL → zh-CN）。
    pub(crate) default_locale: String,
    /// FR-612 默认主题（`ui.theme` → `WHCODE_UI_THEME`）。
    pub(crate) default_theme: String,
    /// 证书设置面上下文（`/api/certs/*`，T190）；测试装配为 `None`（未接线语义）。
    pub(crate) certs: Option<ServeCerts>,
    /// LLM 调用上下文（`/api/llm/*`，T167）：剖面 + 工厂 + 取消标记目录。
    /// Arc：turn 工作线程（ADR-058）只捕获本字段，避免 `ServeSecurity` 整体跨线程
    /// （证书探针等字段无须满足 Send/Sync）。
    pub(crate) llm: Arc<ServeLlm>,
    /// 审批面（T257／FR-745）：策略、等待预算与共享应答表。
    pub(crate) approvals: Arc<ServeApprovals>,
    /// Web 写请求幂等台账（T439／FR-810）：同 `commandId` 重放原响应。
    /// `Mutex` 只提供单线程循环内的内部可变性，无跨线程竞争、不新增线程。
    pub(crate) dedup: Mutex<api::CommandLedger>,
    /// 会话级中途投喂队列注册表（z.A.002／FR-808，ADR-100）：turn 工作线程派发时
    /// 注册队列、结束时清理；`POST /api/chat/steer` 按会话取同一队列投喂。`Arc`
    /// 让 turn worker 与路由共用同一注册表，满足跨线程共享（与 `llm`／`approvals` 同口径）。
    pub(crate) steer: whcode_app::steer::SharedSteerRegistry,
}

/// Web 审批面装配：策略在启动时解析一次（配置 → 内置 shell=ask → 本地已存规则），
/// 应答表由 turn 工作线程与循环线程共享（`Mutex` + `Condvar`，不额外建线程）。
pub(crate) struct ServeApprovals {
    pub(crate) policy: whcode_app::approval::ApprovalPolicy,
    pub(crate) wait_ms: u64,
    pub(crate) answers: whcode_app::approval::InteractiveApprovals,
}

/// 证书设置面装配（T190、ADR-040 决策 4）：证书库路径、出站探针与本次会话的重启标记。
///
/// `restart_required` 在入站档位或服务端证书变更后置位；API 读操作只读取，写操作按需置位。
pub(crate) struct ServeCerts {
    pub(crate) paths: CertPaths,
    pub(crate) probe: LlmCertProbe,
    pub(crate) restart_required: AtomicBool,
    /// 本进程实际监听地址（供 `/api/certs/verify` 拒绝“自探本进程”的必然超时）。
    pub(crate) listen: Option<SocketAddr>,
}

impl ServeSecurity {
    /// 回环默认（无认证；仅测试使用）。
    #[cfg(test)]
    pub(crate) fn loopback() -> Self {
        Self {
            auth_enabled: false,
            token: None,
            origins: Vec::new(),
            hosts: super::inbound_tls::host_allowlist(SocketAddr::from(([127, 0, 0, 1], 0))),
            default_locale: "zh-CN".to_string(),
            default_theme: "amoled-night".to_string(),
            certs: None,
            // 测试装配不读环境变量：显式标记未注入剖面（请求返回结构化错误）。
            llm: Arc::new(ServeLlm {
                registry: None,
                registry_error: Some("测试装配未注入 LLM 剖面".to_string()),
                factory: Arc::new(crate::llm_provider::LocalProviderFactory::default()),
                cancel_dir: whcode_app::llm::cancel_dir_from_env(),
                shell: None,
                lsp: None,
                subagents: true,
                mcp_cache: Arc::new(whcode_mcp::ToolCatalogCache::new()),
            }),
            approvals: Arc::new(ServeApprovals {
                // 测试装配默认全 allow：既有用例行为不变；需要审批的用例显式注入策略。
                policy: whcode_app::approval::ApprovalPolicy::default(),
                wait_ms: whcode_app::approval::DEFAULT_APPROVAL_WAIT_MS,
                answers: whcode_app::approval::InteractiveApprovals::new(),
            }),
            dedup: Mutex::new(api::CommandLedger::new()),
            steer: whcode_app::steer::shared(),
        }
    }
}

/// Web 装配的审批策略：内置 `shell = ask` → 配置 → 本地已存规则（后者优先）。
///
/// 单独成函数是为了让“装配期确实启用交互口径”可判定：Web 有四态按钮，因此破坏性
/// 工具默认询问（用户 2026-11-10 决定）；CUI／TUI 仍走默认全 allow，行为不变。
///
/// # Errors
///
/// 配置非法或已存规则非法／超限时返回错误（不静默降级为“无规则”）。
pub(crate) fn serve_approval_policy(
    config: &Config,
    stored: impl IntoIterator<Item = (String, whcode_domain::approval::ApprovalRule)>,
) -> Result<whcode_app::approval::ApprovalPolicy, WhError> {
    config
        .approval
        .to_policy_interactive()?
        .with_stored_rules(stored)
}
