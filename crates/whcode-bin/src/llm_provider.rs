//! # 真实 LLM Provider 的装配根接线（T167、ADR-031 决策 1）
//!
//! 装配根是**唯一**知道网络依赖的地方：剖面注册表、凭据求值与取消标记目录由
//! `whcode-app::llm` 编排，本模块只提供 [`ProviderFactory`] 实现——把剖面转换成
//! `whcode-llm` 的真实 Provider。
//!
//! 现状（2026-10-25）：
//!
//! - [`whcode_llm::http::client::HttpClient`] 已交付（T163—T166）：阻塞式 `ureq::Agent`、
//!   有界流式读取、chunk 归一、传输快照、时限／重试／取消。
//! - [`LocalProviderFactory::create`] 在 `http` feature 下把剖面交给 `HttpClient`；有工作区
//!   信任材料时经 [`whcode_llm::http::client::tls_config_from_roots`] 注入（ADR-040 出站
//!   档位），`--no-default-features` 下返回结构化 `not_supported`。
//! - 两条路径都不伪造调用成功；真实请求只在 `execute` 时发生。
//!
//! 边界：本模块不做凭据读取（`HttpClient` 经剖面 `auth` 求值），不写日志、不把密钥
//! 放进错误或事件。

use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(not(feature = "http"))]
use serde_json::json;
use whcode_app::cert::{CertPaths, TrustMaterial, ensure_outbound_initialized, trust_material};
use whcode_app::llm::{
    LlmContext, ProviderFactory, ProviderRegistry, cancel_dir_from_env, profiles_path_from_env,
};
use whcode_domain::WhError;
use whcode_domain::sync::MutexExt as _;
use whcode_domain::time::now_ms;
use whcode_llm::Provider;
use whcode_llm::http::profile::ProviderProfile;

/// 装配根的真实 Provider 工厂。
///
/// 工厂由装配根持有并注入应用层；它不缓存连接、不创建线程（每次调用一次性构造，
/// ADR-031 决策 3）。`trust` 为工作区出站信任材料（ADR-040）；`None` 时使用 `ureq`
/// 默认信任根（仅测试与未初始化路径）。
#[derive(Debug, Clone, Default)]
pub(crate) struct LocalProviderFactory {
    trust: Option<TrustMaterial>,
}

impl LocalProviderFactory {
    /// 为工作区构造：确保证书库已初始化并读取出站信任材料。
    ///
    /// # Errors
    ///
    /// 证书库无法初始化或信任材料读失败时返回可操作错误（不静默回落到其他信任源）。
    pub(crate) fn for_workspace(workspace: &Path) -> Result<Self, WhError> {
        let paths = CertPaths::for_workspace(workspace);
        ensure_outbound_initialized(&paths, now_ms())?;
        Ok(Self {
            trust: Some(trust_material(&paths)?),
        })
    }
}

impl ProviderFactory for LocalProviderFactory {
    fn create(&self, profile: &ProviderProfile) -> Result<Box<dyn Provider>, WhError> {
        #[cfg(feature = "http")]
        {
            let tls = match &self.trust {
                Some(material) => {
                    let load = whcode_llm::http::tls::load_roots(
                        material.mode,
                        &material.builtin_pem,
                        &material.extra_pem,
                    )?;
                    Some(whcode_llm::http::client::tls_config_from_roots(
                        &load.roots,
                    )?)
                }
                None => None,
            };
            let client = whcode_llm::http::client::HttpClient::with_tls(profile.clone(), tls)?;
            // FR-730/ADR-050：流式生成重试（首 chunk 前失败才重放；交互优先策略）。
            Ok(whcode_llm::retry::with_stream_retry(
                Box::new(client),
                whcode_llm::retry::StreamRetryPolicy::standard(),
            ))
        }
        #[cfg(not(feature = "http"))]
        {
            let _ = profile;
            Err(WhError::not_supported(
                "该构建未启用 http feature：llm run 不装配真实 Provider（默认离线，不联网）",
            )
            .with_details(json!({
                "surface_id": "llm.run",
                "state": "not_supported",
                "feature": "http",
            })))
        }
    }
}

/// `serve --web` 的 LLM 装配上下文（剖面 + 工厂 + 取消目录）。
///
/// 注册表读取失败时保留可操作原因（`registry_error`），不把“未配置”伪装成
/// “配置为空”——Web 请求会据此返回结构化错误。
pub(crate) struct ServeLlm {
    /// 剖面注册表；`None` 表示未配置或校验失败。
    pub(crate) registry: Option<ProviderRegistry>,
    /// 注册表不可用的原因（不含秘密）。
    pub(crate) registry_error: Option<String>,
    /// 真实 Provider 工厂。
    ///
    /// 以 trait object 持有：生产装配恒为 [`LocalProviderFactory`]，测试可注入
    /// 桩工厂（ADR-058 §2.8.8 用例 7—11 需要确定性剧本）。工厂本身无状态、不建线程。
    pub(crate) factory: Arc<dyn ProviderFactory + Send + Sync>,
    /// 取消标记目录（`WHCODE_LLM_CANCEL_DIR` 或系统临时目录）。
    pub(crate) cancel_dir: PathBuf,
    /// shell 工具治理束（T290／FR-777／ADR-070）：`None`＝未 opt-in 或 bash 不可用
    /// （FR-704 默认关闭）；注册还需审批闸门在场（turn 装配判定）。
    pub(crate) shell: Option<Arc<whcode_tools::ShellGovernance>>,
    /// LSP 查询执行器（P5.3b／FR-783／ADR-078）：`None`＝未配置服务器
    /// （`.whcode/lsp.json` 缺失，FR-704 口径不注册四工具）；配置写错在构造期显式失败。
    pub(crate) lsp: Option<Arc<dyn whcode_tools::LspQueryExecutor>>,
    /// 子代理派发能力（T448／ADR-111 §2.3）：只有 serve 循环会在 turn 边界消费并派发
    /// `subagent_spawns`；其余前端保持 `false`（不向模型暴露 `spawn_subagent`）。
    pub(crate) subagents: bool,
    /// 跨 turn 共享的 MCP 工具目录缓存（ADR-145）。
    pub(crate) mcp_cache: Arc<whcode_mcp::ToolCatalogCache>,
}

impl ServeLlm {
    /// 由环境变量与工作区装配（启动时解析一次；不做网络请求）。
    ///
    /// # Errors
    ///
    /// 出站证书库无法初始化或信任材料不可读时返回可操作错误。
    pub(crate) fn from_env(workspace: &Path) -> Result<Self, WhError> {
        let (registry, registry_error) = match profiles_path_from_env() {
            Ok(path) => match ProviderRegistry::load(&path) {
                Ok(registry) => validated_registry(registry, workspace),
                Err(err) => (None, Some(err.message)),
            },
            Err(err) => {
                // 回落（ADR-102）：工作区根下的 `profiles.json` 也可生效——GUI 的
                // “添加模型”写的就是这个文件，否则加完永远加载不到。
                //
                // ADR-125（F-01）：该文件由仓库作者控制，必须先在用户配置目录显式登记
                // 信任才加载；未登记一律 fail closed，不让仓库自带配置决定端点与凭据来源。
                let fallback = workspace.join(PROFILES_FILE);
                if fallback.is_file() {
                    if whcode_app::workspace_trust::is_trusted(
                        workspace,
                        whcode_app::workspace_trust::TrustKind::Profiles,
                    ) {
                        match ProviderRegistry::load(&fallback) {
                            Ok(registry) => validated_registry(registry, workspace),
                            Err(load_err) => (None, Some(load_err.message)),
                        }
                    } else {
                        (
                            None,
                            Some(format!(
                                "工作区 profiles.json 未信任（ADR-125／CWE-829）：确认其端点与凭据来源后运行 \
                             `whcode trust grant --kind profiles --workspace \"{}\"`；\
                             未登记时该配置不生效（{}）",
                                workspace.display(),
                                err.message
                            )),
                        )
                    }
                } else {
                    (None, Some(err.message))
                }
            }
        };
        Ok(Self {
            registry,
            registry_error,
            factory: Arc::new(LocalProviderFactory::for_workspace(workspace)?),
            cancel_dir: cancel_dir_from_env(),
            // 配置写错时显式失败（不静默降级）；未 opt-in 或 bash 不可用为 None。
            shell: crate::shell_tool::build_governance(workspace)?,
            // 同口径：未配置 `.whcode/lsp.json` 为 None，坏配置构造期报错。
            lsp: crate::lsp_tool::build_executor(workspace)?,
            // 默认不带子代理派发；serve 循环经 [`Self::with_subagents`] 显式启用。
            subagents: false,
            // 进程内跨 turn 共享目录缓存（ADR-145；四重上限由缓存类型约束）。
            mcp_cache: Arc::new(whcode_mcp::ToolCatalogCache::new()),
        })
    }

    /// 启用子代理派发（仅 serve 循环调用：它消费并在 turn 边界派发 `subagent_spawns`）。
    #[must_use]
    pub(crate) fn with_subagents(mut self) -> Self {
        self.subagents = true;
        self
    }

    /// 构造应用层上下文（借用本结构；每次请求即时构造，不长期持有）。
    #[must_use]
    pub(crate) fn context(&self) -> LlmContext<'_> {
        LlmContext {
            registry: self.registry.as_ref(),
            registry_error: self.registry_error.as_deref(),
            factory: &*self.factory,
            cancel_dir: &self.cancel_dir,
            shell: self.shell.clone(),
            lsp: self.lsp.clone(),
            subagents: self.subagents,
            mcp_cache: Some(Arc::clone(&self.mcp_cache)),
        }
    }
}

/// 剖面注册表加载后统一做凭据路径校验（ADR-031 决策 6／ADR-125）。
///
/// 校验失败时**不启用**注册表，把可操作原因放进 `registry_error`（注册表按“未接线”
/// 语义对外，请求期返回同一错误）；不静默丢弃单条剖面。
fn validated_registry(
    registry: ProviderRegistry,
    workspace: &Path,
) -> (Option<ProviderRegistry>, Option<String>) {
    match registry.validate_credential_paths(workspace) {
        Ok(()) => (Some(registry), None),
        Err(err) => (None, Some(err.message)),
    }
}

/// TUI 的 LLM 执行器（T167）：复用 [`ServeLlm`] 装配（剖面 + 工厂 + 取消目录），
/// 经 `whcode_app::llm` 真实编排——与 CUI/Web 同一入口、同一权限与会话校验。
/// 连接与 TUI 写命令执行器共享同一条工作区连接（Check 98 口径：单连接为唯一写路径）。
pub(crate) struct TuiLlmExecutor {
    llm: ServeLlm,
    conn: std::sync::Arc<std::sync::Mutex<duckdb::Connection>>,
    workspace: PathBuf,
    /// 审批配置（T256／FR-745）：GUI 交互面向口径；TUI 的 `run` 不使用。
    approval: crate::config::ApprovalConfig,
    /// 四态审批桥（z.C.013／FR-745）：TUI 事件循环与 turn 线程共享；TUI 的 Chat 流式
    /// turn 经它把审批请求投递到界面卡并等待按键应答。
    approvals: std::sync::Arc<whcode_tui::ApprovalBridge>,
    /// 子代理后台派发（z.F.025／026／028）：TUI／GUI 的 turn 边界提交，worker 有界，
    /// 完成写父会话终态并把 `<task-notification>` 放进通知队列供空闲时自动继续。
    runtime: std::sync::Arc<crate::subagent_runtime::SubagentRuntime>,
}

impl TuiLlmExecutor {
    /// 由环境变量、工作区与共享连接装配（启动时解析一次；不做网络请求）。
    ///
    /// # Errors
    ///
    /// 出站证书库无法初始化或信任材料不可读时返回可操作错误（TUI 以
    /// `llm_executor: None` 降级，不阻断界面）。
    pub(crate) fn from_env(
        workspace: &Path,
        conn: std::sync::Arc<std::sync::Mutex<duckdb::Connection>>,
    ) -> Result<Self, WhError> {
        // 子代理派发（z.F.025／FR-749）：turn 边界消费 `subagent_spawns` 由执行器负责，
        // 工具目录对模型可见；运行时不与主 turn 共用 `ServeLlm` 实例（配置解析无网络，
        // 两个实例互不干扰，避免把 turn 期状态带进后台线程）。
        let runtime_llm = std::sync::Arc::new(ServeLlm::from_env(workspace)?.with_subagents());
        let runtime = std::sync::Arc::new(crate::subagent_runtime::SubagentRuntime::new(
            std::sync::Arc::clone(&conn),
            runtime_llm,
            whcode_app::actor_with_all_capabilities("tui-local"),
            workspace.to_path_buf(),
        ));
        Ok(Self {
            llm: ServeLlm::from_env(workspace)?.with_subagents(),
            conn,
            workspace: workspace.to_path_buf(),
            approval: crate::config::ApprovalConfig::default(),
            approvals: std::sync::Arc::new(whcode_tui::ApprovalBridge::new()),
            runtime,
        })
    }

    /// 取走子代理完成通知（TUI／GUI 事件循环空闲时调用；空＝无新完成）。
    #[must_use]
    pub(crate) fn subagent_notifications(&self) -> Vec<String> {
        self.runtime.take_notifications()
    }

    /// 四态审批桥（z.C.013／FR-745）：装配根取同一实例注入 TUI `RunOptions`，使
    /// 事件循环能读取 turn 线程投递的审批请求并渲染卡。
    #[must_use]
    pub(crate) fn approval_bridge(&self) -> std::sync::Arc<whcode_tui::ApprovalBridge> {
        std::sync::Arc::clone(&self.approvals)
    }

    /// shell 治理束（与 turn 同一实例；side pane 的后台任务视图据此共享任务表）。
    #[must_use]
    pub(crate) fn shell_governance(&self) -> Option<Arc<whcode_tools::ShellGovernance>> {
        self.llm.shell.clone()
    }

    /// 注入审批配置（T256／FR-745）：GUI 的 turn 走交互口径（内置 `shell = ask`）。
    #[must_use]
    pub(crate) fn with_approval(mut self, approval: crate::config::ApprovalConfig) -> Self {
        self.approval = approval;
        self
    }
}

/// 模型目录条目的展示串（T452／FR-823）：能力徽标随模型展示，未声明不加括号（不伪造）。
fn format_catalogue_model(entry: &whcode_app::ModelOption) -> String {
    let mut text = if entry.capabilities.is_empty() {
        entry.id.clone()
    } else {
        format!("{}({})", entry.id, entry.capabilities.join(","))
    };
    // T469／FR-839：已声明思考档位时附默认档位（如 `@high`）；未声明不伪造。
    if let Some(default) = entry
        .thought_level_default
        .as_deref()
        .filter(|_| !entry.thought_levels.is_empty())
        .map(str::trim)
        .filter(|default| !default.is_empty())
    {
        text.push_str(" @");
        text.push_str(default);
    }
    text
}

impl whcode_tui::LlmExecutor for TuiLlmExecutor {
    fn run(&self, session_id: &str, provider: &str, prompt: &str) -> Result<String, WhError> {
        // T466／FR-836：workspace 根由 turn 按会话 cwd 解析；此处传全局根。
        let outcome = whcode_app::turn::run_turn(
            &mut self.conn.lock_or_recover(),
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            &self.llm.context(),
            &whcode_app::turn::TurnRequest {
                session_id: session_id.to_string(),
                provider: provider.to_string(),
                prompt: prompt.to_string(),
                model: None,
                max_tokens: None,
                thinking_level: None,
                request_id: None,
                iterations_limit: None,
                budget_tokens: None,
                workspace_root: Some(self.workspace.clone()),
                depth: 0,
                steer: None,
                attachments: Vec::new(),
                // z.A.001：本机安装身份（进程内单次求值；不可用时匿名）。
                client_id: crate::input_client_store::local_client_id(),
                // 旧同步入口（L/C 键位）无开关面；TUI 对话走 run_streaming。
                tool_search: false,
                replacement_kind: None,
            },
            now_ms(),
        )?;
        // 摘要不带正文（事件与日志不复制模型输出；正文只在本状态行显示）。
        Ok(format!(
            "provider={} model={} chunks={} completed={} truncated={} request_id={}",
            outcome.provider,
            outcome.model,
            outcome.chunks.len(),
            outcome.completed,
            outcome.truncated,
            outcome.request_id,
        ))
    }

    fn cancel(&self, request_id: &str) -> Result<String, WhError> {
        let outcome = whcode_app::llm::cancel(
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            &self.llm.context(),
            request_id,
        )?;
        Ok(format!(
            "request={} state={} effective={}",
            outcome.request_id, outcome.state, outcome.effective
        ))
    }

    /// 模型目录摘要（T392／llm.models）：经应用层同一口径（SessionRead 判权），
    /// 汇总剖面 × 默认模型 × 可选模型清单；未配置剖面为可操作错误。
    fn model_summary(&self) -> Result<String, WhError> {
        let catalogue = whcode_app::llm::model_catalogue(
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            &self.llm.context(),
        )?;
        let parts: Vec<String> = catalogue
            .iter()
            .map(|profile| {
                let models = if profile.models.is_empty() {
                    profile.default_model.clone()
                } else {
                    profile
                        .models
                        .iter()
                        .map(format_catalogue_model)
                        .collect::<Vec<_>>()
                        .join("|")
                };
                format!("{}[{}]:{}", profile.name, profile.protocol, models)
            })
            .collect();
        Ok(parts.join(" · "))
    }
}

impl TuiLlmExecutor {
    /// 剖面名清单（注册表顺序；未配置注册表时为空，GUI 对话视图显示空剖面并提示）。
    #[must_use]
    pub(crate) fn profile_names(&self) -> Vec<String> {
        self.llm
            .registry
            .as_ref()
            .map_or_else(Vec::new, |registry| registry.profile_names())
    }
}

/// GUI 侧适配（ADR-056 Phase 2）：同一执行器实现 GUI 的 [`whcode_gui::GuiLlmExecutor`]。
/// turn 在调用线程运行（GUI 的后台线程）；审计身份 `gui-local`（与 tui-local 同权，
/// 区分来源供审计）；进度回调直通 `run_turn_with_progress`；request_id 由调用方
/// 预生成并前置传入（ADR-087 修订：确定性取消，与 TUI/CUI 同口径）。
impl whcode_gui::GuiLlmExecutor for TuiLlmExecutor {
    fn run_with_progress(
        &self,
        session_id: &str,
        provider: &str,
        model: Option<&str>,
        thinking_level: Option<&str>,
        prompt: &str,
        request_id: &str,
        attachments: &[whcode_app::attachments::AttachmentSpec],
        controls: &whcode_app::turn::TurnControls,
        progress: whcode_app::turn::TurnProgress<'_>,
        observer: Option<whcode_app::turn::TurnObserver<'_>>,
        approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
    ) -> Result<String, WhError> {
        // 审批闸门（T256／FR-745）：交互口径（内置 shell=ask）→ 配置 → 本地已存规则；
        // 审计与“记住规则”直接写 turn 自身的连接（DuckDB 连接不可跨线程共享）。
        let mut guard = self.conn.lock_or_recover();
        // 已存规则来自用户级授权清单（ADR-135），不是工作区库。
        let policy = self
            .approval
            .to_policy_interactive()?
            .with_stored_rules(whcode_app::approval_rules::load_stored_rules(&guard)?)?;
        let mut gate = whcode_app::approval::ApprovalGate::for_store(
            "gui-local".to_string(),
            policy,
            approvals,
            self.approval.wait_ms,
        )
        // yolo 权限模式（ADR-064 修订）：会话状态在连接内读取；读取失败按 ask 处理（fail-safe）。
        .with_yolo(whcode_app::permission_mode_is_yolo(&guard, session_id).unwrap_or(false));
        let outcome = whcode_app::turn::run_turn_with_approval(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("gui-local"),
            &self.llm.context(),
            &whcode_app::turn::TurnRequest {
                session_id: session_id.to_string(),
                provider: provider.to_string(),
                prompt: prompt.to_string(),
                model: model.map(str::to_string),
                max_tokens: None,
                thinking_level: thinking_level.map(str::to_string),
                request_id: Some(request_id.to_string()),
                iterations_limit: None,
                budget_tokens: None,
                workspace_root: Some(self.workspace.clone()),
                depth: 0,
                steer: controls.steer.clone(),
                attachments: attachments.to_vec(),
                // z.A.001：本机安装身份（进程内单次求值；不可用时匿名）。
                client_id: crate::input_client_store::local_client_id(),
                tool_search: controls.tool_search,
                // z.A.001：GUI／TUI 编辑重发不携带替换类型（该面仅 Web 适用）。
                replacement_kind: None,
            },
            Some(progress),
            observer,
            &mut gate,
            now_ms(),
        )?;
        Ok(format!(
            "provider={} model={} chunks={} completed={} truncated={} request_id={}",
            outcome.provider,
            outcome.model,
            outcome.chunks.len(),
            outcome.completed,
            outcome.truncated,
            outcome.request_id,
        ))
    }

    fn cancel(&self, request_id: &str) -> Result<String, WhError> {
        whcode_tui::LlmExecutor::cancel(self, request_id)
    }

    fn profiles(&self) -> Vec<String> {
        self.profile_names()
    }

    fn model_summary(&self) -> Result<String, WhError> {
        let catalogue = whcode_app::llm::model_catalogue(
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("gui-local"),
            &self.llm.context(),
        )?;
        let parts: Vec<String> = catalogue
            .iter()
            .map(|profile| {
                let models = if profile.models.is_empty() {
                    profile.default_model.clone()
                } else {
                    profile
                        .models
                        .iter()
                        .map(format_catalogue_model)
                        .collect::<Vec<_>>()
                        .join("|")
                };
                format!("{}[{}]:{}", profile.name, profile.protocol, models)
            })
            .collect();
        Ok(parts.join(" · "))
    }

    /// 子代理完成通知（z.F.025／FR-819）：GUI 事件循环空闲时取走并自动继续一轮。
    fn subagent_notifications(&self) -> Vec<String> {
        TuiLlmExecutor::subagent_notifications(self)
    }

    /// 子代理并发（z.F.028／FR-826）：GUI composer 徽标读 `(在途, 上限)`。
    fn subagent_concurrency(&self) -> Option<(usize, usize)> {
        Some((self.runtime.in_flight(), self.runtime.max_in_flight()))
    }

    fn model_catalogue(&self) -> Result<Vec<whcode_app::llm::ProfileCatalogue>, WhError> {
        whcode_app::llm::model_catalogue(
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("gui-local"),
            &self.llm.context(),
        )
    }

    fn compact(&self, session_id: &str, provider: &str) -> Result<String, WhError> {
        let mut guard = self.conn.lock_or_recover();
        let context = self.llm.context();
        let outcome = whcode_app::compaction::compact_now(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("gui-local"),
            &context,
            session_id,
            provider,
            None,
            now_ms(),
        )?;
        Ok(format!(
            "已压缩：{}（折叠 {} 条，provider={} model={}）",
            outcome.applied, outcome.folded, outcome.provider, outcome.model
        ))
    }

    fn side_session(&self, parent_session_id: &str, objective: &str) -> Result<String, WhError> {
        let mut guard = self.conn.lock_or_recover();
        let child = whcode_app::session::new_side_session(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("gui-local"),
            parent_session_id,
            objective,
            now_ms(),
        )?;
        Ok(child.id)
    }
}

/// TUI 对话流适配（ADR-087 决策 1）：同一执行器实现 [`whcode_tui::ChatExecutor`]。
/// request_id 由调用方预生成并前置传入（确定性取消）；审批闸门 `tui-local` 经
/// `ApprovalBridge` 把四态审批卡投递到 TUI 事件循环（z.C.013／FR-745），按键应答；
/// 非 TTY 或桥关闭时写类 `ask` 仍按“无人可问”结构化失败（FR-718，fail-closed）。
impl whcode_tui::ChatExecutor for TuiLlmExecutor {
    fn run_streaming(
        &self,
        session_id: &str,
        provider: &str,
        prompt: &str,
        request_id: &str,
        attachments: &[whcode_app::attachments::AttachmentSpec],
        controls: &whcode_app::turn::TurnControls,
        progress: whcode_app::turn::TurnProgress<'_>,
        observer: Option<whcode_app::turn::TurnObserver<'_>>,
    ) -> Result<whcode_tui::ChatOutcome, WhError> {
        let mut guard = self.conn.lock_or_recover();
        // 已存规则来自用户级授权清单（ADR-135），不是工作区库。
        let policy = self
            .approval
            .to_policy_interactive()?
            .with_stored_rules(whcode_app::approval_rules::load_stored_rules(&guard)?)?;
        let mut gate = whcode_app::approval::ApprovalGate::for_store(
            "tui-local".to_string(),
            policy,
            // 四态审批桥（z.C.013／FR-745）：turn 线程经桥投递请求，TUI 事件循环渲染
            // 四态卡并按键应答。
            Some(self.approvals.as_ref() as &dyn whcode_app::approval::ApprovalAnswerer),
            self.approval.wait_ms,
        )
        // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
        .with_yolo(whcode_app::permission_mode_is_yolo(&guard, session_id).unwrap_or(false));
        let outcome = whcode_app::turn::run_turn_with_approval(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            &self.llm.context(),
            &whcode_app::turn::TurnRequest {
                session_id: session_id.to_string(),
                provider: provider.to_string(),
                prompt: prompt.to_string(),
                model: None,
                max_tokens: None,
                thinking_level: None,
                request_id: Some(request_id.to_string()),
                iterations_limit: None,
                budget_tokens: None,
                workspace_root: Some(self.workspace.clone()),
                depth: 0,
                steer: controls.steer.clone(),
                attachments: attachments.to_vec(),
                // z.A.001：本机安装身份（进程内单次求值；不可用时匿名）。
                client_id: crate::input_client_store::local_client_id(),
                tool_search: controls.tool_search,
                // z.A.001：GUI／TUI 编辑重发不携带替换类型（该面仅 Web 适用）。
                replacement_kind: None,
            },
            Some(progress),
            observer,
            &mut gate,
            now_ms(),
        )?;
        // 子代理后台派发（z.F.025／026）：父 turn 结束即提交，槽位有界（默认 2，上限 8）；
        // 完成经父会话终态事件与通知队列回送（界面空闲时自动继续一轮）。
        let _ = self.runtime.submit(outcome.subagent_spawns.clone());
        Ok(whcode_tui::ChatOutcome {
            text: outcome.text,
            summary: format!(
                "provider={} model={} chunks={} completed={} truncated={} request_id={}",
                outcome.provider,
                outcome.model,
                outcome.chunks.len(),
                outcome.completed,
                outcome.truncated,
                outcome.request_id,
            ),
            reason: outcome.termination_reason.clone(),
            completed: outcome.completed,
            truncated: outcome.truncated,
        })
    }

    fn cancel(&self, request_id: &str) -> Result<String, WhError> {
        whcode_tui::LlmExecutor::cancel(self, request_id)
    }

    fn profiles(&self) -> Vec<String> {
        self.profile_names()
    }

    fn compact(&self, session_id: &str, provider: &str) -> Result<String, WhError> {
        let mut guard = self.conn.lock_or_recover();
        let context = self.llm.context();
        let outcome = whcode_app::compaction::compact_now(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            &context,
            session_id,
            provider,
            None,
            now_ms(),
        )?;
        Ok(format!(
            "已压缩：{}（折叠 {} 条，provider={} model={}）",
            outcome.applied, outcome.folded, outcome.provider, outcome.model
        ))
    }

    fn side_session(&self, parent_session_id: &str, objective: &str) -> Result<String, WhError> {
        let mut guard = self.conn.lock_or_recover();
        let child = whcode_app::session::new_side_session(
            &mut guard,
            &whcode_app::DefaultPolicy,
            &whcode_app::actor_with_all_capabilities("tui-local"),
            parent_session_id,
            objective,
            now_ms(),
        )?;
        Ok(child.id)
    }

    /// 子代理完成通知（z.F.025／FR-819）：TUI 事件循环空闲时取走并自动继续一轮。
    fn subagent_notifications(&self) -> Vec<String> {
        TuiLlmExecutor::subagent_notifications(self)
    }

    /// 子代理并发（z.F.028／FR-826）：TUI 顶栏徽标读 `(在途, 上限)`。
    fn subagent_concurrency(&self) -> Option<(usize, usize)> {
        Some((self.runtime.in_flight(), self.runtime.max_in_flight()))
    }
}

/// Phase 2 硬前提的编译期证明：GUI 后台执行要求执行器与数据源可跨线程（Send + Sync）。
#[test]
fn gui_executors_are_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<TuiLlmExecutor>();
    assert_send_sync::<crate::store_source::TuiCommandExecutor>();
    assert_send_sync::<crate::store_source::StoreViewSource>();
}

/// 工作区默认模型配置文件（ADR-102：`WHCODE_LLM_PROFILES` 未设置时的回落）。
pub(crate) const PROFILES_FILE: &str = "profiles.json";

/// 模型配置写面（ADR-102）：把表单草稿追加进 `profiles.json`。
///
/// GUI 只经本类型碰文件（ADR-003）；写入前用加载器同一解析器校验，写临时文件再
/// rename，避免半截 JSON 让下次启动读不到模型。
pub(crate) struct StoreModelEditor {
    path: std::path::PathBuf,
}

impl StoreModelEditor {
    /// 目标文件：`WHCODE_LLM_PROFILES` 指定的路径，否则工作区根的 `profiles.json`。
    #[must_use]
    pub(crate) fn for_workspace(workspace: &std::path::Path) -> Self {
        let path = profiles_path_from_env().unwrap_or_else(|_| workspace.join(PROFILES_FILE));
        Self { path }
    }

    fn load_root(&self) -> Result<serde_json::Value, WhError> {
        if !self.path.exists() {
            return Ok(serde_json::json!({ "profiles": [] }));
        }
        let raw = std::fs::read_to_string(&self.path).map_err(|err| {
            WhError::invalid_state(format!(
                "模型配置文件不可读（{}）：{err}",
                self.path.display()
            ))
        })?;
        let value: serde_json::Value = serde_json::from_str(&raw).map_err(|err| {
            WhError::invalid_state(format!(
                "模型配置文件不是合法 JSON（{}）：{err}",
                self.path.display()
            ))
        })?;
        if value.is_array() {
            return Ok(serde_json::json!({ "profiles": value }));
        }
        Ok(value)
    }
}

impl whcode_gui::ModelEditor for StoreModelEditor {
    fn add(&self, draft: &whcode_gui::ModelDraft) -> Result<String, WhError> {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(WhError::invalid_state("模型名称不能为空"));
        }
        if !whcode_gui::MODEL_PROTOCOLS.contains(&draft.protocol.as_str()) {
            return Err(WhError::invalid_state(format!(
                "未知协议：{}",
                draft.protocol
            )));
        }
        if draft.base_url.trim().is_empty() {
            return Err(WhError::invalid_state("端点不能为空"));
        }
        if draft.model.trim().is_empty() {
            return Err(WhError::invalid_state("模型标识不能为空"));
        }
        let credential = draft.credential_env.trim();
        let auth = match draft.protocol.as_str() {
            "ollama" => serde_json::json!({ "type": "none" }),
            "anthropic" => {
                if credential.is_empty() {
                    return Err(WhError::invalid_state("Anthropic 需要密钥环境变量名"));
                }
                serde_json::json!({
                    "type": "header",
                    "name": "x-api-key",
                    "credential": { "env": credential }
                })
            }
            "gemini" => {
                if credential.is_empty() {
                    return Err(WhError::invalid_state("Gemini 需要密钥环境变量名"));
                }
                serde_json::json!({
                    "type": "query",
                    "name": "key",
                    "credential": { "env": credential }
                })
            }
            _ => {
                if credential.is_empty() {
                    return Err(WhError::invalid_state("该协议需要密钥环境变量名"));
                }
                serde_json::json!({
                    "type": "bearer",
                    "credential": { "env": credential }
                })
            }
        };
        let mut root = self.load_root()?;
        let profiles = root
            .get_mut("profiles")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| WhError::invalid_state("模型配置文件缺少 profiles 数组"))?;
        if profiles
            .iter()
            .any(|item| item.get("name").and_then(serde_json::Value::as_str) == Some(name))
        {
            return Err(WhError::invalid_state(format!("模型名已存在：{name}")));
        }
        profiles.push(serde_json::json!({
            "name": name,
            "protocol": draft.protocol,
            "base_url": draft.base_url.trim(),
            "model": draft.model.trim(),
            "auth": auth,
        }));
        let text = serde_json::to_string_pretty(&root)
            .map_err(|err| WhError::invalid_state(format!("序列化模型配置失败：{err}")))?;
        // 用加载器同一解析器校验（端点合法性、协议字段完整性都在这里）。
        ProviderRegistry::from_json(&text)?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, &text).map_err(|err| {
            WhError::invalid_state(format!("写入临时文件失败（{}）：{err}", tmp.display()))
        })?;
        std::fs::rename(&tmp, &self.path).map_err(|err| {
            WhError::invalid_state(format!(
                "替换模型配置文件失败（{}）：{err}",
                self.path.display()
            ))
        })?;
        Ok(self.path.display().to_string())
    }
}

#[cfg(test)]
mod model_editor_tests {
    use super::*;
    use whcode_domain::ErrorCode;
    use whcode_gui::ModelEditor as _;

    fn draft(name: &str) -> whcode_gui::ModelDraft {
        whcode_gui::ModelDraft {
            name: name.to_string(),
            protocol: "openai".to_string(),
            base_url: "https://api.example.com".to_string(),
            model: "gpt-4o-mini".to_string(),
            credential_env: "TEST_API_KEY".to_string(),
        }
    }

    /// ADR-102：写面把草稿追加进 profiles.json，并且能被加载器同一解析器接受。
    /// 临时目录（Code Scanning 收口：路径字符串不含 ".." 才使用，防遍历注入）。
    fn test_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(name);
        let dir_str = dir.display().to_string();
        if dir_str.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_str);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建目录");
        dir
    }

    #[test]
    fn appends_model_and_rejects_duplicate() {
        let dir = test_dir(format!("whcode-model-editor-{}", std::process::id()).as_str());
        let editor = StoreModelEditor {
            path: dir.join("profiles.json"),
        };
        let saved = editor.add(&draft("local-test")).expect("首次添加应成功");
        let raw = std::fs::read_to_string(&saved).expect("读回配置");
        let has_model = raw.contains("local-test");
        let has_key = raw.contains("TEST_API_KEY");
        assert!(
            has_model && has_key,
            "写回的 profiles.json 应含模型名与密钥键名"
        );
        let _registry = ProviderRegistry::from_json(&raw).expect("写出的配置必须能被加载器接受");
        let err = editor.add(&draft("local-test")).expect_err("重名必须拒绝");
        assert!(err.message.contains("已存在"), "{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// ADR-102：空名／空端点／Ollama 免密钥等校验分支。
    #[test]
    fn rejects_incomplete_drafts() {
        let dir = test_dir(format!("whcode-model-editor-b-{}", std::process::id()).as_str());
        let editor = StoreModelEditor {
            path: dir.join("profiles.json"),
        };
        let mut empty_name = draft("");
        let err = editor.add(&empty_name).expect_err("空名称必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("模型名称"), "{err}");
        empty_name.name = "x".to_string();
        empty_name.base_url = String::new();
        let err = editor.add(&empty_name).expect_err("空端点必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("端点"), "{err}");
        let mut local = draft("ollama-local");
        local.protocol = "ollama".to_string();
        local.base_url = "http://127.0.0.1:11434".to_string();
        local.credential_env = String::new();
        assert_eq!(
            editor.add(&local).expect("Ollama 不应要求密钥变量名"),
            dir.join("profiles.json").display().to_string(),
            "Ollama 剖面也必须落盘到 profiles.json"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "http"))]
    use whcode_domain::ErrorCode;
    use whcode_llm::http::profile::{AuthScheme, Protocol};

    fn profile() -> ProviderProfile {
        ProviderProfile {
            name: "p".to_string(),
            protocol: Protocol::OpenAi,
            base_url: "https://api.example.com".to_string(),
            path: "/v1/chat/completions".to_string(),
            query: Vec::new(),
            model: "m".to_string(),
            models: Vec::new(),
            auth: AuthScheme::None,
            extra_headers: Vec::new(),
            extra_body: serde_json::Value::Null,
            connect_timeout_ms: 1_000,
            read_timeout_ms: 1_000,
            total_timeout_ms: 1_000,
            max_tokens: 32,
        }
    }

    /// 装配路径：`http` 开启时真实构造 Provider（不发起请求）；关闭时结构化
    /// `not_supported`（不联网、不伪造成功）。
    #[test]
    fn factory_builds_provider_or_reports_disabled_feature() {
        #[cfg(feature = "http")]
        {
            let provider = LocalProviderFactory::default()
                .create(&profile())
                .expect("http feature 下应构造真实 Provider");
            assert_eq!(provider.name(), "p");
            assert!(
                provider.is_available(),
                "构造成功即为可用（请求仍只在 execute 时发生）"
            );
        }
        #[cfg(not(feature = "http"))]
        {
            let err = LocalProviderFactory::default()
                .create(&profile())
                .expect_err("未启用 feature 必须结构化失败");
            assert_eq!(err.code, ErrorCode::NotSupported);
            assert!(err.message.contains("http feature"), "{err}");
            assert!(!err.retryable, "装配缺失不可重试（需改配置或交付实现）");
        }
    }

    /// T452／FR-823：能力徽标并入 `llm.models` 展示串；未声明保持纯标识。
    #[test]
    fn catalogue_model_shows_declared_capabilities() {
        let plain = whcode_app::ModelOption {
            id: "m-fast".to_string(),
            label: "快".to_string(),
            capabilities: Vec::new(),
            thought_levels: Vec::new(),
            thought_level_default: None,
        };
        assert_eq!(format_catalogue_model(&plain), "m-fast", "未声明不加括号");

        let declared = whcode_app::ModelOption {
            id: "m-large".to_string(),
            label: "大".to_string(),
            capabilities: vec!["tools".to_string(), "vision".to_string()],
            thought_levels: Vec::new(),
            thought_level_default: None,
        };
        assert_eq!(
            format_catalogue_model(&declared),
            "m-large(tools,vision)",
            "徽标按声明顺序展示"
        );

        let with_levels = whcode_app::ModelOption {
            id: "m-deep".to_string(),
            label: "深".to_string(),
            capabilities: Vec::new(),
            thought_levels: vec![whcode_llm::http::profile::ThoughtLevel {
                value: "high".to_string(),
                label: String::new(),
            }],
            thought_level_default: Some("high".to_string()),
        };
        assert_eq!(
            format_catalogue_model(&with_levels),
            "m-deep @high",
            "已声明档位展示默认档位；未声明不加 @"
        );
        assert_eq!(format_catalogue_model(&plain), "m-fast", "未声明档位不加 @");
    }
}
