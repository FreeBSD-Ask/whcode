//! CUI 命令调度（批次 2）：`whcode <command>` → 应用服务/存储 → 稳定输出与退出码。
//!
//! 分层与职责：
//! - 解析：`whcode_cui::cli`（clap 树，T084/ADR-019）；
//! - 执行：权限判定经 `whcode-app`（FR-604），维护命令经 `whcode-store`（SQL 只在 store，
//!   ADR-018）；本模块**只做装配**，不写 SQL；
//! - 输出：`--json` 统一信封（`schema_version` + `data`；contracts/cui-cli.md §3）；
//!   错误对象四字段写 stderr；退出码用 `whcode_cui::output` 的稳定映射（0/2/10…99）。
//!
//! 会话定位：契约 §1 要求显式 `--session`/`--task`——**不设隐式"当前会话"**，
//! 避免脚本路径依赖隐藏状态。
//!
//! 已接线命令随批次翻转（`events show`＝T390、spec 门禁命令＝T394、runtime 四命令＝T395、
//! `session switch/share/fork/restore/rewind/plan` 与 `db checkpoint/restore` 随各自批次）。
//! **当前无“已声明未接线”命令**；`not_supported`（退出码 55，FR-620、ADR-032）机制保留为
//! tripwire——命令映射面若在本端为预留或不适用，details 由登记表（`whcode_app::surface`）
//! 驱动：`surface_id`、本端状态与里程碑/理由码；不静默成功、不伪装成 404 语义；
//! `serve`/`doctor` 由主入口处理。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use duckdb::Connection;
use serde_json::{Value, json};
use whcode_app::surface::{FrontendId, Support};
use whcode_app::tool_call::{TOOL_STARTED, describe};
use whcode_app::{Actor, DefaultPolicy, actor_with_all_capabilities};
use whcode_cui::cli::{
    AutomationCommand, Command, ContextCommand, DbCommand, EventsCommand, FontCommand, HookCommand,
    LlmCommand, McpCommand, ParseOutcome, RemoteCommand, RulesCommand, SessionCommand,
    SlashCommand, SubagentCommand, TaskCommand, TrustCommand, TrustKindArg, WebhookCommand,
    parse_outcome,
};
use whcode_cui::format::Styler;
use whcode_cui::output::{EXIT_USAGE, error_envelope, error_exit_code, success_envelope};
use whcode_domain::i18n::{I18n, detect_locale};
use whcode_domain::time::now_ms;
use whcode_domain::{ErrorCode, TraceLevel, WhError};
use whcode_store::{PurgeCriteria, PurgeProtection};

use std::io::IsTerminal;

use crate::config::Config;
use crate::workspace;

/// 单次 CUI 命令的最大事件条数（与 store 分页上限一致）。
const EVENTS_PAGE_LIMIT: usize = 1000;

/// 上下文展示预算（token 数；与 TUI 上下文视图 `store_source::CONTEXT_DISPLAY_BUDGET`
/// 同口径 4096——`context budget` 缺省 `--budget` 时使用）。
const CONTEXT_DISPLAY_BUDGET: usize = 4096;

/// 人类可读输出的排版风格：强调按终端检测，方向随会话语言（FR-766／T279）。
///
/// 阿拉伯语／乌尔都语等 RTL 语言的记录与表格按镜像排版；`--json` 信封路径不经过
/// 本函数，不受影响。
fn human_styler(texts: &I18n) -> Styler {
    Styler::detect().with_locale(&texts.locale)
}

/// `whcode <command>` 入口：解析 → 执行 → 输出（返回进程退出码）。
pub fn dispatch(args: &[String]) -> ExitCode {
    exit_code(dispatch_code(args))
}

/// `whcode sdk`（T294／FR-778／ADR-071）：装配网关并进入 stdio 服务循环。
fn sdk_exit(workspace: &Path) -> i32 {
    use std::sync::{Arc, Mutex};
    use whcode_cui::output::{EXIT_SUCCESS, error_exit_code};
    let config = config_for(workspace);
    let conn = match open_db(workspace, &config) {
        Ok(conn) => Arc::new(Mutex::new(conn)),
        Err(err) => {
            eprintln!("SDK 装配失败（工作区连接）：{err}");
            return error_exit_code(&err);
        }
    };
    let llm = match crate::llm_provider::ServeLlm::from_env(workspace) {
        Ok(llm) => Arc::new(llm),
        Err(err) => {
            eprintln!("SDK 装配失败（LLM 剖面）：{err}");
            return error_exit_code(&err);
        }
    };
    let gateway = crate::sdk::AppSdkGateway {
        conn,
        llm,
        policy: Arc::new(policy()),
        actor: local_actor(),
        workspace: workspace.to_path_buf(),
    };
    let mut source = crate::sdk::StdioSource::default();
    let sink = Box::new(crate::sdk::StdioSink);
    match crate::sdk::run_sdk_server(
        Arc::new(gateway),
        crate::sdk::OUT_CHANNEL_CAPACITY,
        &mut source,
        sink,
    ) {
        Ok(()) => {
            eprintln!("SDK 会话结束（stdin EOF）");
            EXIT_SUCCESS
        }
        Err(err) => {
            eprintln!("SDK 服务异常退出：{err}");
            error_exit_code(&err)
        }
    }
}

/// ACP automation-only 服务端装配（ADR-081）：与 `sdk_exit` 同构——工作区连接、
/// LLM 剖面、顶层配置（审批规则表口径）注入网关，stdio 承载协议。
fn acp_exit(workspace: &Path, provider: Option<&str>) -> i32 {
    use std::sync::{Arc, Mutex};
    let config = config_for(workspace);
    let conn = match open_db(workspace, &config) {
        Ok(conn) => Arc::new(Mutex::new(conn)),
        Err(err) => {
            eprintln!("ACP 装配失败（工作区连接）：{err}");
            return error_exit_code(&err);
        }
    };
    let llm = match crate::llm_provider::ServeLlm::from_env(workspace) {
        Ok(llm) => Arc::new(llm),
        Err(err) => {
            eprintln!("ACP 装配失败（LLM 剖面）：{err}");
            return error_exit_code(&err);
        }
    };
    let gateway = crate::acp::AppAcpGateway {
        conn,
        llm,
        config: config.clone(),
        workspace: workspace.to_path_buf(),
    };
    let mut source = crate::sdk::StdioSource::default();
    let sink = Box::new(crate::sdk::StdioSink);
    match crate::acp::run_acp_server(
        Arc::new(gateway),
        provider.map(str::to_string),
        &mut source,
        sink,
    ) {
        Ok(()) => {
            eprintln!("ACP 会话结束（stdin EOF）");
            whcode_cui::output::EXIT_SUCCESS
        }
        Err(err) => {
            eprintln!("ACP 服务异常退出：{err}");
            error_exit_code(&err)
        }
    }
}

/// 调度实现（返回 i32 退出码，供测试直接断言稳定码表）。
fn dispatch_code(args: &[String]) -> i32 {
    // 显式语言必须先于解析确定：`--help` 的渲染发生在 clap 内部（FR-615）。
    let explicit_lang = match whcode_cui::cli::prescan_lang(args) {
        Ok(lang) => lang,
        Err(message) => {
            eprintln!("{message}");
            return EXIT_USAGE;
        }
    };
    // 文本层（FR-615）：显式 --lang → 环境检测（LANG/LC_ALL）→ 默认 zh-CN；
    // PO 覆盖内建；数据字段不翻译。
    let (locale, locale_source) = detect_locale(explicit_lang.as_deref());
    let texts = crate::load_texts(&locale, locale_source);
    let argv = std::iter::once("whcode".to_string()).chain(args.iter().cloned());
    let cli = match parse_outcome(argv, Some(&texts)) {
        ParseOutcome::Command(cli) => *cli,
        ParseOutcome::Display(text) => {
            print!("{text}");
            return 0;
        }
        ParseOutcome::Usage(text) => {
            eprint!("{text}");
            return EXIT_USAGE;
        }
    };
    let json_mode = cli.json;
    let workspace = cli
        .workspace
        .as_deref()
        .map_or_else(default_workspace, PathBuf::from);
    // 出站信任库（ADR-040 决策 2、T191）：与 TUI／GUI 同一装配口径——失败只告警、不阻断
    // 命令执行；真正的失败会在 LLM 调用时以“无信任根”报出，不在装配阶段伪装成功。
    crate::ensure_outbound_trust(&workspace, "CUI");
    // SDK（T294／FR-778／ADR-071）：长驻 stdio 服务，不走 (Value, human) 形状——
    // 帧由服务端直写 stdout，人读摘要走 stderr；退出码 0＝优雅关闭。
    if let Command::Sdk = cli.command {
        return sdk_exit(&workspace);
    }
    if let Command::Acp { provider } = &cli.command {
        return acp_exit(&workspace, provider.as_deref());
    }
    match execute(&cli.command, &workspace, &texts) {
        Ok((data, human)) => {
            if json_mode {
                match serde_json::to_string_pretty(&success_envelope(data)) {
                    Ok(text) => println!("{text}"),
                    Err(err) => {
                        eprintln!("输出序列化失败：{err}");
                        return 99;
                    }
                }
            } else {
                println!("{human}");
            }
            0
        }
        Err(err) => {
            if json_mode {
                match serde_json::to_string_pretty(&error_envelope(&err)) {
                    Ok(text) => eprintln!("{text}"),
                    Err(_) => eprintln!("错误 [{}] {}", err.code.as_str(), err.message),
                }
            } else {
                eprintln!("错误 [{}] {}", err.code.as_str(), err.message);
            }
            error_exit_code(&err)
        }
    }
}

fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// 默认工作区：cwd（与 `Config::for_workspace` 的约定一致）。
fn default_workspace() -> PathBuf {
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // Code Scanning 收口：防止 cwd 含父目录引用被当作可写工作区（路径遍历注入）。
    // 用 Component::ParentDir 而非字符串 contains("..")，避免误杀 "my..dir" 这类合法目录名。
    if dir
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return PathBuf::from(".");
    }
    dir
}

fn config_for(workspace: &Path) -> Config {
    Config::for_workspace(workspace)
}

fn open_db(workspace: &Path, config: &Config) -> Result<Connection, WhError> {
    workspace::open_workspace_db(workspace, config)
}

fn policy() -> DefaultPolicy {
    DefaultPolicy
}

fn local_actor() -> Actor {
    actor_with_all_capabilities("cui-local")
}

/// 破坏性命令的确认语义：默认 dry-run；`--yes` 执行；两者同时给出为用法错误。
fn confirm_flags(dry_run: bool, yes: bool) -> Result<bool, WhError> {
    if dry_run && yes {
        return Err(WhError::invalid_state(
            "--dry-run 与 --yes 互斥：预览或执行，二选一（§8.1）",
        ));
    }
    Ok(!yes)
}

/// 执行一条命令：返回 (JSON 数据, 人类可读文本)。
fn execute(command: &Command, workspace: &Path, texts: &I18n) -> Result<(Value, String), WhError> {
    // FR-619／FR-620：先登记后接线——命令所映射的登记面若在本端为预留或不适用，
    // 统一在此返回 not_supported（退出码 55），不在各命令实现里各写一份拒绝。
    // 本轮预留面已清零；机制保留为 tripwire，新增预留面自动获得同一语义。
    let surface_id = whcode_cui::surface_map::surface_of(command);
    if let Some(entry) = whcode_app::surface::find(surface_id) {
        match entry.support(whcode_app::surface::FrontendId::Cui) {
            whcode_app::surface::Support::Reserved { milestone } => {
                return Err(not_supported(
                    surface_id,
                    &format!("{surface_id} 在 CUI 端预留（里程碑 {milestone}）"),
                ));
            }
            whcode_app::surface::Support::NotApplicable => {
                return Err(not_supported(
                    surface_id,
                    &format!("{surface_id} 在 CUI 端不适用"),
                ));
            }
            _ => {}
        }
    }
    let config = config_for(workspace);
    let actor = local_actor();
    let policy = policy();
    let now = now_ms();
    match command {
        Command::Session { command } => {
            session_command(command, workspace, &config, &policy, &actor, now, texts)
        }
        // MCP 工作区信任（2026-11-28，CWE-829）：纯本地文件操作，不打开数据库。
        Command::Mcp { command } => mcp_command(command, workspace),
        // 工作区配置信任（ADR-125）：纯本地文件操作，不打开数据库。
        Command::Trust { command } => trust_command(command, workspace),
        // Hook 信任（T449／FR-820／ADR-114 修订）：工作区配置 + 工作区库信任清单。
        Command::Hook { command } => {
            hook_command(command, workspace, &config, &policy, &actor, now, texts)
        }
        // 定时任务只读视图（T450／FR-821）：列出工作区库中的自动化任务及其运行态。
        Command::Automation { command } => {
            automation_command(command, workspace, &config, &policy, &actor)
        }
        // 子代理内置模型覆盖（T470／FR-840）：用户级配置目录，不打开数据库。
        Command::Subagent { command } => subagent_command(command, texts),
        // 远程项目注册表（T467／ADR-127）：用户级配置目录，不打开数据库、不连接远端。
        Command::Remote { command } => remote_command(command, texts),
        // webhook（P6.4／FR-788／ADR-079）：显式投递，无后台循环。
        Command::Webhook { command } => webhook_command(command, workspace, &policy, &actor, texts),
        // SDK（T294／ADR-071）在 dispatch_code 拦截直跑（长驻 stdio 服务，不走
        // (Value, human) 形状）；本臂仅为穷尽性兜底，正常流程不可达。
        Command::Sdk => Err(WhError::invalid_state(
            "sdk 由调度层拦截直跑（长驻 stdio 服务），不经命令形状".to_string(),
        )),
        Command::Acp { .. } => Err(WhError::invalid_state(
            "acp 由调度层拦截直跑（长驻 stdio 服务），不经命令形状".to_string(),
        )),
        Command::Task { command } => {
            task_command(command, workspace, &config, &policy, &actor, now, texts)
        }
        Command::Context { command } => {
            context_command(command, workspace, &config, &policy, &actor, texts)
        }
        Command::Events { command } => {
            events_command(command, workspace, &config, &policy, &actor, texts)
        }
        Command::Db { command } => {
            db_command(command, workspace, &config, &policy, &actor, now, texts)
        }
        // llm run／cancel（T167）：经 `whcode_app::llm` 真实编排（权限、会话、剖面、
        // 凭据与取消），装配根只注入 Provider 工厂与取消目录（ADR-031 决策 1）。
        Command::Llm { command } => llm_command(command, workspace, &config, &policy, &actor),
        Command::Font { command } => font_command(command, texts),
        // 斜杠命令目录（z.M.083／FR-815）：与 GUI／TUI／Web 的 `/` 候选面板同源，只读。
        Command::Slash { command } => slash_command(command, texts),
        Command::Serve { .. } => Err(not_wired(
            "serve 由主入口装配：使用 `whcode serve --web [--bind …] [--workspace …]`",
        )),
        Command::Doctor { .. } => Err(not_wired(
            "doctor 由主入口处理：使用 `whcode doctor [--json]`",
        )),
    }
}

/// 差异渲染行转文本（z.B.009／FR-817）：与 TUI `ViewId::Diff` 的 `render_lines` 同口径——
/// 变更行 `{marker}{text}`，折叠行提示“…”＋行数与说明。
fn diff_view_lines(rows: &[whcode_app::diff_fold::DiffRenderRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            whcode_app::diff_fold::DiffRenderRow::Line { marker, text } => {
                format!("{marker}{text}")
            }
            whcode_app::diff_fold::DiffRenderRow::Folded(count) => {
                format!("… {count} 行上下文已折叠（diff 数据未变，可展开查看）")
            }
        })
        .collect()
}

/// 走错入口的兜底（`serve`/`doctor` 在登记表 CUI 端为已实现，主入口已处理）：
/// 语义是“入口装配错误”而非“该端不提供”，故保持 `invalid_state`，
/// 不与 `not_supported`（退出码 55）混用。
fn not_wired(message: &str) -> WhError {
    WhError::new(
        ErrorCode::InvalidState,
        format!("未实现：{message}（显式失败，不静默成功）"),
    )
}

/// 统一“该端未提供”错误（FR-620、ADR-032；contracts/cui-cli.md §2 退出码 55）。
///
/// details 由登记表驱动（不在本处硬编码第二份状态清单）：`surface_id` 为登记
/// SurfaceId，`state` 取登记表 CUI 端状态码，预留附 `milestone`、排除附 `reason_code`。
fn not_supported(surface_id: &str, message: &str) -> WhError {
    WhError::not_supported(format!("未实现：{message}（显式失败，不静默成功）"))
        .with_details(registry_details(surface_id))
}

/// 由登记表构造 `not_supported` 详情：surface_id + CUI 端状态 + 里程碑/理由码。
fn registry_details(surface_id: &str) -> Value {
    let Some(entry) = whcode_app::surface::find(surface_id) else {
        // 未登记面：不伪造状态码（缺 state 即装配错误信号，由测试拦截）。
        return json!({ "surface_id": surface_id });
    };
    let support = entry.support(FrontendId::Cui);
    let mut details = json!({
        "surface_id": surface_id,
        "state": support.state_code(),
    });
    match support {
        Support::Reserved { milestone } => {
            details["milestone"] = json!(milestone);
        }
        Support::Excluded { reason } => {
            details["reason_code"] = json!(reason.as_str());
        }
        _ => {}
    }
    details
}

/// `llm run`／`llm cancel`（T167、FR-201—208、ADR-031）。
///
/// 剖面来自 `WHCODE_LLM_PROFILES`（仓库外 JSON），凭据由剖面 `auth` 声明（环境变量或
/// 仓库外文件）；两者都不进入输出、事件与日志。真实 Provider 由装配根工厂注入——
/// 客户端未就绪时返回结构化错误，不伪造成功（T163）。
fn llm_command(
    command: &LlmCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
) -> Result<(Value, String), WhError> {
    let factory = crate::llm_provider::LocalProviderFactory::for_workspace(workspace)?;
    let cancel_dir = whcode_app::llm::cancel_dir_from_env();
    // CUI 与 ServeLlm 走同一凭据路径校验（ADR-031 决策 6／ADR-125 F-01）：
    // `CredentialRef::File` 必须是仓库外绝对路径且不含 `..`，否则不接线。
    let (registry, registry_error) = match whcode_app::llm::ProviderRegistry::from_env() {
        Ok(registry) => match registry.validate_credential_paths(workspace) {
            Ok(()) => (Some(registry), None),
            Err(err) => (None, Some(err.message)),
        },
        Err(err) => (None, Some(err.message)),
    };
    // shell 治理束（T290／ADR-070）：未 opt-in 或 bash 不可用为 None；配置写错显式失败。
    let shell = crate::shell_tool::build_governance(workspace)?;
    // LSP 执行器（P5.3b／ADR-078）：未配置 `.whcode/lsp.json` 为 None；坏配置显式失败。
    let lsp = crate::lsp_tool::build_executor(workspace)?;
    let mcp_cache = std::sync::Arc::new(whcode_mcp::ToolCatalogCache::new());
    let context = whcode_app::llm::LlmContext {
        // 子代理（z.F.025／FR-749）：CUI 一次进程内同步 join（见 `llm run` 的派发块）。
        subagents: true,
        registry: registry.as_ref(),
        registry_error: registry_error.as_deref(),
        factory: &factory,
        cancel_dir: &cancel_dir,
        shell,
        lsp,
        mcp_cache: Some(mcp_cache),
    };
    match command {
        LlmCommand::Run {
            session,
            provider,
            prompt,
            model,
            max_tokens,
            thinking_level,
            request_id,
            trace_level,
            approve,
            tool_search,
            attach,
        } => {
            // 追踪级别是显式输入：未知取值直接拒绝，不静默回落到默认档。
            let trace_level = parse_trace_level(trace_level)?;
            let mut conn = open_db(workspace, config)?;
            // ── 逐次显式授权（ADR-090）：`--approve` 授权范围 → 审批闸门 Allow，
            // 未授权写类 Ask→无应答者 fail-closed（默认拒绝不变）；shell 额外受
            // `.whcode/shell.json` 白名单闸门组合约束；闸门审计照常落表。
            let mut granted_write = false;
            let mut granted_process = false;
            for scope in approve {
                // 缺省时 clap 的 default_value 产生空串项——空项＝未授权，跳过。
                let scope = scope.trim();
                if scope.is_empty() {
                    continue;
                }
                match scope {
                    "workspace-write" => granted_write = true,
                    "process" => granted_process = true,
                    other => {
                        return Err(WhError::invalid_state(format!(
                            "未知授权范围：{other}（允许 workspace-write／process）"
                        )));
                    }
                }
            }
            // ── 四端写姿态统一（ADR-090 修订，用户裁定：CUI 默认闸门＋审计）──
            // 闸门恒建（规则默认 Allow——执行行为不变，写调用审计从此落表）；
            // stored rules 照常叠加（用户配置的 ask 规则在 CUI 生效）；`--approve`
            // 为操作者逐次宣告——在 stored 之后应用（操作者即应答者，覆盖 ask）；
            // shell 仍受白名单闸门组合约束。plan 退出与破坏性内置 ask 不变。
            let tool_registry = whcode_tools::ToolRegistry::new();
            let mut approval_policy = whcode_app::ApprovalPolicy::new(
                whcode_domain::approval::ApprovalRule::Allow,
                whcode_domain::approval::ApprovalRule::Allow,
            )
            .with_builtin_destructive_ask()
            // 已存规则来自用户级授权清单（ADR-135），不是工作区库。
            .with_stored_rules(whcode_app::approval_rules::load_stored_rules(&conn)?)?;
            if granted_write {
                for descriptor in tool_registry.descriptors() {
                    if descriptor.side_effect_scope == whcode_tools::SideEffectScope::WorkspaceWrite
                    {
                        approval_policy = approval_policy.with_tool_rule(
                            descriptor.name,
                            whcode_domain::approval::ApprovalRule::Allow,
                        )?;
                    }
                }
            }
            if granted_process {
                approval_policy = approval_policy
                    .with_tool_rule("shell", whcode_domain::approval::ApprovalRule::Allow)?;
            }
            // 四态交互审批（z.C.013／FR-745／FR-754）：TTY 上以行式提示给出四态选择；
            // 非 TTY（脚本、测试、管道）不注入应答者，写类 ask 仍按“无人可问”
            // 结构化失败（fail-closed 不变）。
            let interactive = std::io::stdin().is_terminal();
            let cui_approvals = CuiApprovals;
            let answerer: Option<&dyn whcode_app::approval::ApprovalAnswerer> = if interactive {
                Some(&cui_approvals)
            } else {
                None
            };
            let wait_ms = if interactive {
                whcode_app::approval::DEFAULT_APPROVAL_WAIT_MS
            } else {
                1_000
            };
            let mut gate = whcode_app::approval::ApprovalGate::for_store(
                "cui-local",
                approval_policy,
                answerer,
                wait_ms,
            )
            // yolo 权限模式（ADR-064 修订）：读取失败按 ask 处理（fail-safe）。
            .with_yolo(whcode_app::permission_mode_is_yolo(&conn, session).unwrap_or(false));
            let request = whcode_app::turn::TurnRequest {
                session_id: session.clone(),
                provider: provider.clone(),
                prompt: prompt.clone(),
                model: model.clone(),
                max_tokens: *max_tokens,
                thinking_level: thinking_level.clone(),
                request_id: request_id.clone(),
                iterations_limit: None,
                budget_tokens: None,
                // T466／FR-836：workspace 根由 turn 按会话 cwd 解析；此处传全局根。
                workspace_root: Some(workspace.to_path_buf()),
                depth: 0,
                steer: None,
                // 附件（T463／ADR-128）：工作区相对路径；字节读取、上限与 PDF 页数
                // 判定都在应用层（`whcode_app::attachments`）。
                attachments: attach
                    .iter()
                    .map(|path| {
                        whcode_app::attachments::AttachmentSpec::WorkspaceFile(path.clone())
                    })
                    .collect(),
                // z.A.001：本机安装身份（进程内单次求值；不可用时匿名）。
                client_id: crate::input_client_store::local_client_id(),
                // z.B.012：显式开关，缺省关（默认不改变上下文预算）。
                tool_search: *tool_search,
                // z.A.001：CUI 不做编辑重发，来源缺席。
                replacement_kind: None,
            };
            let now = now_ms();
            // 四端写姿态统一：CUI 恒走带闸门路径（执行不变，审计从此落表）。
            let outcome = whcode_app::turn::run_turn_with_approval(
                &mut conn, policy, actor, &context, &request, None, None, &mut gate, now,
            )?;
            // 子代理（z.F.025／026／FR-749／819）：CUI 是**一次性命令**——退出前同步 join
            // 子代理 turn（无空闲唤醒的常驻循环，登记为 CUI 形态差异）；子 turn 自身
            // depth=1，不再递归派生；写类 ask 无应答者 ⇒ fail-closed。
            let mut subagents: Vec<String> = Vec::new();
            for spawn in &outcome.subagent_spawns {
                let child =
                    crate::serve::subagent_session_id(&spawn.parent_session, &spawn.subagent_id);
                let state = match crate::serve::ensure_subagent_session(
                    &conn,
                    &spawn.parent_session,
                    &spawn.subagent_id,
                ) {
                    Ok(_) => {
                        let sub_request = whcode_app::turn::TurnRequest {
                            session_id: child.clone(),
                            provider: spawn.provider.clone(),
                            prompt: spawn.prompt.clone(),
                            model: None,
                            max_tokens: None,
                            thinking_level: None,
                            request_id: None,
                            iterations_limit: spawn.iterations_limit,
                            budget_tokens: None,
                            workspace_root: Some(workspace.to_path_buf()),
                            depth: 1,
                            steer: None,
                            attachments: Vec::new(),
                            client_id: None,
                            tool_search: false,
                            replacement_kind: None,
                        };
                        let mut sub_gate = whcode_app::approval::ApprovalGate::for_store(
                            actor.id.clone(),
                            whcode_app::approval::ApprovalPolicy::new(
                                whcode_domain::approval::ApprovalRule::Allow,
                                whcode_domain::approval::ApprovalRule::Ask,
                            ),
                            None,
                            0,
                        );
                        match whcode_app::turn::run_turn_with_approval(
                            &mut conn,
                            policy,
                            actor,
                            &context,
                            &sub_request,
                            None,
                            None,
                            &mut sub_gate,
                            now_ms(),
                        ) {
                            Ok(_) => "completed",
                            Err(_) => "failed",
                        }
                    }
                    Err(_) => "failed",
                };
                if crate::subagent_runtime::write_terminal(&mut conn, spawn, state).is_err() {
                    // 只写静态原因：插值子代理标识与错误正文会被判为明文落日志（AGENTS §5.2）。
                    eprintln!("子代理终态落父会话失败");
                }
                subagents.push(format!("{} {state} ({child})", spawn.subagent_id));
            }
            let mut value = serde_json::to_value(&outcome)
                .map_err(|err| WhError::internal(format!("LLM 结果序列化失败：{err}")))?;
            value["subagents"] = json!(subagents);
            value["trace_level"] = json!(trace_level.as_str());
            // 人读输出：正文 + 稳定键值摘要（数据字段不翻译，FR-615 口径）。
            let human = format!(
                "{}\nprovider={} model={} protocol={} chunks={} completed={} truncated={} \
                 integrity_gaps={} finish_reason={}\nrequest_id={}",
                outcome.text,
                outcome.provider,
                outcome.model,
                outcome.protocol,
                outcome.chunks.len(),
                outcome.completed,
                outcome.truncated,
                outcome.integrity_gaps,
                outcome.finish_reason.as_deref().unwrap_or("none"),
                outcome.request_id,
            );
            Ok((value, human))
        }
        LlmCommand::Cancel { request } => {
            let outcome = whcode_app::llm::cancel(policy, actor, &context, request)?;
            let value = serde_json::to_value(&outcome)
                .map_err(|err| WhError::internal(format!("取消失败结果序列化失败：{err}")))?;
            let human = format!(
                "request={} state={} effective={}",
                outcome.request_id, outcome.state, outcome.effective
            );
            Ok((value, human))
        }
        LlmCommand::Compact {
            session,
            provider,
            model,
        } => {
            // 手动压缩（z.A.001／FR-810）：与 Web 意图分派同一应用原语，三事件 manual=true，
            // 摘要失败回退结构折叠，无可折叠中段显式报错（不伪造成功）。
            let mut conn = open_db(workspace, config)?;
            let outcome = whcode_app::compaction::compact_now(
                &mut conn,
                policy,
                actor,
                &context,
                session,
                provider,
                model.as_deref(),
                whcode_domain::time::now_ms(),
            )?;
            let value = serde_json::json!({
                "session": session,
                "request_id": outcome.request_id,
                "applied": outcome.applied,
                "summary": outcome.summary,
                "folded": outcome.folded,
                "provider": outcome.provider,
                "model": outcome.model,
            });
            let human = format!(
                "session={session} applied={} folded={} provider={} model={}",
                outcome.applied, outcome.folded, outcome.provider, outcome.model
            );
            Ok((value, human))
        }
        LlmCommand::Side { session, objective } => {
            // 选区副会话（z.A.001／FR-810）：父链落 sessions.parent_session_id（迁移 v51），
            // 选区正文作为副会话首条用户消息。
            let mut conn = open_db(workspace, config)?;
            let child = whcode_app::session::new_side_session(
                &mut conn,
                policy,
                actor,
                session,
                objective,
                whcode_domain::time::now_ms(),
            )?;
            let value = serde_json::json!({
                "session_id": child.id,
                "parent_session_id": session,
                "title": child.title,
            });
            let human = format!("session_id={} parent_session_id={session}", child.id);
            Ok((value, human))
        }
        LlmCommand::Rules { command } => match command {
            RulesCommand::List => {
                // 审批规则列表（z.C.014／FR-751）：与 Web `/api/approvals/rules`、
                // GUI 设置页同源（`whcode_app::approval_rules::list_rules`）。
                let conn = open_db(workspace, config)?;
                let rules = whcode_app::approval_rules::list_rules(&conn, policy, actor)?;
                let value = serde_json::json!({
                    "rules": rules
                        .iter()
                        .map(|row| serde_json::json!({
                            "tool": row.tool,
                            "rule": row.rule.as_str(),
                        }))
                        .collect::<Vec<_>>(),
                });
                let human = format!("审批规则 {} 条", rules.len());
                Ok((value, human))
            }
            RulesCommand::Revoke { tool } => {
                // 撤销一条规则（z.C.014）：写 PermissionChange 审计后删用户级清单与库行。
                let conn = open_db(workspace, config)?;
                let removed = whcode_app::approval_rules::revoke_rule(
                    &conn,
                    policy,
                    actor,
                    tool,
                    whcode_domain::time::now_ms(),
                )?;
                let value = serde_json::json!({ "tool": tool, "revoked": removed });
                let human = format!(
                    "撤销 {tool}：{}",
                    if removed { "已删除" } else { "无此规则" }
                );
                Ok((value, human))
            }
        },
    }
}

/// 追踪级别解析（`off`／`metadata`／`redacted`／`full`；未知值显式失败）。
fn parse_trace_level(value: &str) -> Result<TraceLevel, WhError> {
    match value {
        "off" => Ok(TraceLevel::Off),
        "metadata" => Ok(TraceLevel::Metadata),
        "redacted" => Ok(TraceLevel::Redacted),
        "full" => Ok(TraceLevel::Full),
        other => Err(WhError::parse_error(format!(
            "未知追踪级别“{other}”；合法取值：off/metadata/redacted/full（不得静默回落）"
        ))),
    }
}

/// `context` 命令（FR-105/108；T173）：预算视图与 TUI 上下文视图同源
/// （`whcode_app::load_context`），缺省预算用展示默认口径。
fn context_command(
    command: &ContextCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    let ContextCommand::Budget { session, budget } = command;
    let budget = budget.unwrap_or(CONTEXT_DISPLAY_BUDGET);
    let conn = open_db(workspace, config)?;
    // 缺会话 → NotFound（既有语义，FR-622“正确的空”）：先经应用服务确认会话存在，
    // 不把“会话不存在”伪装成空的预算窗口。
    whcode_app::show_session(&conn, policy, actor, session)?;
    let value = whcode_cui::context_cmd::budget_view(&conn, policy, actor, session, budget)?;
    let styler = human_styler(texts);
    let title = texts.resolve_fmt("cui.record.session", &[("session", session)]);
    let none = texts.resolve("summary.none");
    let budget_tokens = value["budget_tokens"].to_string();
    let consumed = value["consumed_budget"].to_string();
    let items = value["items"].to_string();
    let truncated = value["truncated_reason"].as_str().unwrap_or(none);
    let cursor = value["next_cursor"]["id"].as_str().unwrap_or(none);
    // 缓存命中（z.E.023／FR-816）：读失败／未报告显式区分（缺省不伪造 0%）；字段名与
    // JSON 一致，值列放百分比（缓存文案已按语言本地化）。
    let cache_hit = if value["cache_hit_error"].is_string() {
        value["cache_hit_error"]
            .as_str()
            .unwrap_or(none)
            .to_string()
    } else if let Some(rate) = value["cache_hit"]["hit_rate"].as_f64() {
        let cached = value["cache_hit"]["cached_prompt_tokens"]
            .as_u64()
            .unwrap_or(0);
        let prompt = value["cache_hit"]["prompt_tokens"].as_u64().unwrap_or(0);
        format!("{:.1}% ({cached}/{prompt})", rate * 100.0)
    } else {
        none.to_string()
    };
    let human = styler.record(
        Some(&title),
        &[
            (texts.resolve("cui.record.budget"), budget_tokens.as_str()),
            (texts.resolve("cui.record.used"), consumed.as_str()),
            (texts.resolve("cui.record.items"), items.as_str()),
            (texts.resolve("cui.record.truncated"), truncated),
            (texts.resolve("cui.record.cursor"), cursor),
            ("cache_hit", cache_hit.as_str()),
        ],
    );
    Ok((value, human))
}

/// `mcp trust|untrust|status|auth`（2026-11-28／2026-12-29，ADR-145）。
///
/// 工作区 `.whcode/mcp.json` 由仓库作者控制；信任决策写在用户配置目录，不在工作区内。
/// 信任命令只读写信任清单，不加载配置、不启动服务器、不打开数据库；`auth` 命令读取
/// 已配置服务器的 OAuth 配置，登录流程不会输出令牌值。
fn mcp_command(command: &McpCommand, workspace: &Path) -> Result<(Value, String), WhError> {
    let target = match command {
        McpCommand::Trust { workspace: arg }
        | McpCommand::Untrust { workspace: arg }
        | McpCommand::Status { workspace: arg }
        | McpCommand::AuthLogin { workspace: arg, .. }
        | McpCommand::AuthStatus { workspace: arg, .. }
        | McpCommand::AuthClear { workspace: arg, .. } => match arg {
            Some(dir) => PathBuf::from(dir),
            None => workspace.to_path_buf(),
        },
    };
    // trust／auth login 需要工作区存在；untrust/status/auth status/clear 允许目标已删除或
    // 移动，由信任层按词法绝对路径移除旧条目，避免同路径复用后自动信任。
    let canonical = match command {
        McpCommand::Trust { .. } | McpCommand::AuthLogin { .. } => {
            target.canonicalize().map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("工作区路径无法规范化：{}：{err}", target.display()),
                )
            })?
        }
        McpCommand::Untrust { .. }
        | McpCommand::Status { .. }
        | McpCommand::AuthStatus { .. }
        | McpCommand::AuthClear { .. } => target.clone(),
    };
    let shown = whcode_platform::paths::display_path(&canonical);
    match command {
        McpCommand::Trust { .. } => {
            let store = whcode_mcp::trust::trust(&canonical)?;
            Ok((
                json!({
                    "trusted": true,
                    "workspace": shown.display().to_string(),
                    "store": store.display().to_string(),
                }),
                format!(
                    "已信任工作区：{}\n信任清单：{}\n配置内容未变化时，下一轮起允许该工作区的 .whcode/mcp.json 启动服务器；配置变化需重新登记。",
                    shown.display(),
                    store.display()
                ),
            ))
        }
        McpCommand::Untrust { .. } => {
            let removed = whcode_mcp::trust::untrust(&canonical)?;
            Ok((
                json!({
                    "trusted": false,
                    "workspace": shown.display().to_string(),
                    "removed": removed,
                }),
                if removed {
                    format!("已撤销信任：{}", shown.display())
                } else {
                    format!("工作区本来就不在信任清单：{}", shown.display())
                },
            ))
        }
        McpCommand::Status { .. } => {
            // 布尔屏障：只暴露“是否允许”，不把信任判定命名为敏感词根（§5.2 CodeQL 命名启发式）。
            let allowed = whcode_mcp::trust::is_trusted(&canonical);
            let store = whcode_mcp::trust::trust_file_path().ok();
            Ok((
                json!({
                    "trusted": allowed,
                    "workspace": shown.display().to_string(),
                    "store": store.as_ref().map(|path| path.display().to_string()),
                }),
                if allowed {
                    format!("已信任：{}", shown.display())
                } else {
                    format!(
                        "未信任：{}；确认其 .whcode/mcp.json 可信后运行 \
                         `whcode mcp trust --workspace \"{}\"`",
                        shown.display(),
                        shown.display()
                    )
                },
            ))
        }
        McpCommand::AuthLogin { server, .. } => {
            let (configured, store) = mcp_auth_context(&canonical, server)?;
            let backend = store.backend_label();
            let credential = match configured.oauth.as_ref() {
                Some(whcode_mcp::OAuthConfig::ClientCredentials { .. }) => {
                    whcode_mcp::ensure_valid_token(
                        &configured,
                        &store,
                        whcode_mcp::DEFAULT_OAUTH_TIMEOUT,
                        whcode_mcp::oauth_flow::now_ms(),
                    )?
                    .ok_or_else(|| WhError::runtime_unavailable("机器凭据 OAuth 未能取得令牌"))?
                }
                Some(whcode_mcp::OAuthConfig::AuthorizationCode { .. }) => {
                    whcode_mcp::authorize_interactive(
                        &configured,
                        &store,
                        whcode_mcp::DEFAULT_OAUTH_TIMEOUT,
                        whcode_mcp::INTERACTIVE_WAIT_TIMEOUT,
                        Some(&|url| {
                            eprintln!("请在浏览器打开以下 URL 完成 MCP OAuth 授权：\n{url}");
                        }),
                    )?
                }
                None => {
                    return Err(WhError::invalid_state(format!(
                        "MCP 服务器 {server} 未配置 oauth"
                    )));
                }
            };
            Ok((
                json!({
                    "server": server,
                    "authorized": true,
                    "backend": backend,
                    "expires_at_ms": credential.expires_at_ms,
                }),
                format!("已保存 MCP OAuth 授权：{}（后端 {}）", server, backend),
            ))
        }
        McpCommand::AuthStatus { server, .. } => {
            let (configured, store) = mcp_auth_context(&canonical, server)?;
            let backend = store.backend_label();
            let credential = store.load(&configured)?;
            let now = whcode_mcp::oauth_flow::now_ms();
            let has_token = credential.is_some();
            let expired = credential
                .as_ref()
                .is_some_and(|credential| credential.is_expired(now));
            Ok((
                json!({
                    "server": server,
                    "oauth_configured": true,
                    "has_token": has_token,
                    "expired": expired,
                    "backend": backend,
                }),
                if has_token {
                    format!(
                        "MCP OAuth 状态：{} 已有令牌（后端 {}，已过期：{}）",
                        server, backend, expired
                    )
                } else {
                    format!(
                        "MCP OAuth 状态：{} 尚未授权；运行 `whcode mcp auth login --server {}`",
                        server, server
                    )
                },
            ))
        }
        McpCommand::AuthClear { server, .. } => {
            let (configured, store) = mcp_auth_context(&canonical, server)?;
            let removed = store.delete(&configured)?;
            Ok((
                json!({
                    "server": server,
                    "removed": removed,
                }),
                if removed {
                    format!("已撤销 MCP OAuth 令牌：{}", server)
                } else {
                    format!("MCP OAuth 暂无令牌：{}", server)
                },
            ))
        }
    }
}

/// 读取指定服务器的 OAuth 配置与工作区令牌存储；仅 auth 子命令使用。
fn mcp_auth_context(
    workspace: &Path,
    server_name: &str,
) -> Result<(whcode_mcp::McpServerConfig, whcode_mcp::TokenStore), WhError> {
    let canonical = workspace.canonicalize().map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("工作区路径无法规范化：{}：{err}", workspace.display()),
        )
    })?;
    let config = whcode_mcp::McpConfig::load(&canonical)?
        .ok_or_else(|| WhError::invalid_state("工作区未配置 .whcode/mcp.json"))?;
    let configured = config
        .servers
        .into_iter()
        .find(|server| server.name == server_name)
        .ok_or_else(|| WhError::invalid_state(format!("MCP 服务器不存在：{server_name}")))?;
    if configured.oauth.is_none() {
        return Err(WhError::invalid_state(format!(
            "MCP 服务器 {server_name} 未配置 oauth"
        )));
    }
    let store = whcode_mcp::TokenStore::for_workspace(&canonical, true)?;
    Ok((configured, store))
}

/// `trust grant|revoke|status`（ADR-125，2026-12-08）。
///
/// 工作区 `profiles.json`／`.whcode/lsp.json`／`.whcode/webhooks.json`／
/// `.whcode/shell.json` 由仓库作者控制；信任清单写在用户配置目录，不在工作区内。
/// 该命令只读写信任清单，不解析被信任配置、不启动进程、不打开数据库。
fn trust_command(command: &TrustCommand, workspace: &Path) -> Result<(Value, String), WhError> {
    let (kind, target) = match command {
        TrustCommand::Grant {
            kind,
            workspace: arg,
        }
        | TrustCommand::Revoke {
            kind,
            workspace: arg,
        } => (*kind, arg),
        TrustCommand::Status {
            kind: _,
            workspace: arg,
        } => (TrustKindArg::Profiles, arg),
    };
    let target = match target {
        Some(dir) => PathBuf::from(dir),
        None => workspace.to_path_buf(),
    };
    // grant 需要工作区存在；revoke/status 允许目标已删除/移动，由信任层按词法
    // 绝对路径移除旧条目，避免同路径复用后自动信任。
    let canonical = match command {
        TrustCommand::Grant { .. } => target.canonicalize().map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("工作区路径无法规范化：{}：{err}", target.display()),
            )
        })?,
        TrustCommand::Revoke { .. } | TrustCommand::Status { .. } => target.clone(),
    };
    let shown = whcode_platform::paths::display_path(&canonical);
    let store = whcode_app::workspace_trust::trust_file_path().ok();
    match command {
        TrustCommand::Grant { .. } => {
            let store = whcode_app::workspace_trust::trust(&canonical, kind.kind())?;
            Ok((
                json!({
                    "trusted": true,
                    "kind": kind.kind().as_str(),
                    "workspace": shown.display().to_string(),
                    "store": store.display().to_string(),
                }),
                format!(
                    "已信任工作区配置：{}（{}）\n信任清单：{}\n配置内容未变化时生效；内容变化需重新登记。",
                    shown.display(),
                    kind.kind().as_str(),
                    store.display()
                ),
            ))
        }
        TrustCommand::Revoke { .. } => {
            let removed = whcode_app::workspace_trust::untrust(&canonical, kind.kind())?;
            Ok((
                json!({
                    "trusted": false,
                    "kind": kind.kind().as_str(),
                    "workspace": shown.display().to_string(),
                    "removed": removed,
                }),
                if removed {
                    format!(
                        "已撤销信任：{}（{}）",
                        shown.display(),
                        kind.kind().as_str()
                    )
                } else {
                    format!(
                        "工作区本来就不在信任清单：{}（{}）",
                        shown.display(),
                        kind.kind().as_str()
                    )
                },
            ))
        }
        TrustCommand::Status { kind, .. } => {
            let rows: Vec<(whcode_app::workspace_trust::TrustKind, bool)> = match kind {
                Some(kind) => vec![(
                    kind.kind(),
                    whcode_app::workspace_trust::is_trusted(&canonical, kind.kind()),
                )],
                None => whcode_app::workspace_trust::status(&canonical),
            };
            // 布尔屏障：只暴露“是否允许”，不把信任判定命名为敏感词根（§5.2 命名启发式）。
            let values: Vec<Value> = rows
                .iter()
                .map(|(kind, allowed)| json!({ "kind": kind.as_str(), "trusted": allowed }))
                .collect();
            let human = rows
                .iter()
                .map(|(kind, allowed)| {
                    format!(
                        "{}：{}",
                        kind.as_str(),
                        if *allowed { "已信任" } else { "未信任" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok((
                json!({
                    "workspace": shown.display().to_string(),
                    "store": store.as_ref().map(|path| path.display().to_string()),
                    "kinds": values,
                }),
                format!(
                    "工作区：{}\n{}\n登记：whcode trust grant --kind <profiles|lsp|webhooks|shell> --workspace \"{}\"",
                    shown.display(),
                    human,
                    shown.display()
                ),
            ))
        }
    }
}

/// Hook 信任命令（T449／FR-820／ADR-114 修订）。
///
/// 信任绑定定义指纹（id＋event＋matcher＋command 的 SHA-256）：配置改动后指纹失配、
/// 回到待审批；清单存工作区库并由 `whcode-app::hooks` 写审计。
fn hook_command(
    command: &HookCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    now_ms: u64,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    let target = match command {
        HookCommand::List { workspace: arg }
        | HookCommand::Trust { workspace: arg, .. }
        | HookCommand::Revoke { workspace: arg, .. }
        | HookCommand::Run { workspace: arg, .. } => match arg {
            Some(dir) => PathBuf::from(dir),
            None => workspace.to_path_buf(),
        },
    };
    let canonical = target.canonicalize().map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("工作区路径无法规范化：{}：{err}", target.display()),
        )
    })?;
    let shown = whcode_platform::paths::display_path(&canonical);
    let mut conn = open_db(&canonical, config)?;
    let mut registry = whcode_app::hooks::load_workspace_hooks(&canonical)?;
    let restored = whcode_app::hooks::apply_persisted_trust(&conn, policy, actor, &mut registry)?;
    match command {
        HookCommand::List { .. } => {
            // 计数与状态直接从登记表取 bool（`is_trusted` 是 bool 屏障）；不把“信任与否”
            // 先写成同名局部变量再进格式化文本——CodeQL 的敏感命名启发式会把
            // `trusted` 词根当作凭据派生值，使整个返回值污染并波及调用方输出（§5.2）。
            let specs = registry.hooks();
            let total = specs.len();
            let approved = specs
                .iter()
                .filter(|hook| registry.is_trusted(&hook.id))
                .count();
            let pending = total - approved;
            let hooks: Vec<Value> = specs
                .iter()
                .map(|hook| {
                    json!({
                        "id": hook.id,
                        "event": hook.event.as_str(),
                        "matcher": hook.matcher,
                        "command": hook.command,
                        "trusted": registry.is_trusted(&hook.id),
                        "script_unbound": hook.script_unbound(),
                    })
                })
                .collect();
            let mut human = format!(
                "Hook：{total} 个（已信任 {approved}／待审批 {pending}，本次恢复信任 {restored} 条）"
            );
            if total == 0 {
                human.push_str("\n（无 Hook；在 .whcode/hooks.json 登记后重新查看）");
            }
            for (spec, hook) in specs.iter().zip(&hooks) {
                let state = if registry.is_trusted(&spec.id) {
                    "trusted"
                } else {
                    "pending"
                };
                human.push_str(&format!(
                    "\n  [{state}] {} · {} · matcher={} · {}",
                    hook["id"].as_str().unwrap_or(""),
                    hook["event"].as_str().unwrap_or(""),
                    hook["matcher"].as_str().unwrap_or("*"),
                    hook["command"].as_str().unwrap_or(""),
                ));
                if spec.script_unbound() {
                    human.push_str("\n    ");
                    human.push_str(texts.resolve("gui.settings.hooks.script_unbound"));
                    human.push_str("\n    ");
                    human.push_str(texts.resolve("hook.script_unbound.advice"));
                }
            }
            Ok((
                json!({
                    "workspace": shown.display().to_string(),
                    "restored": restored,
                    "trusted": approved,
                    "pending": pending,
                    "hooks": hooks,
                }),
                human,
            ))
        }
        HookCommand::Trust { id, .. } => {
            whcode_app::hooks::trust_persisted(
                &mut conn,
                policy,
                actor,
                &mut registry,
                id,
                now_ms,
            )?;
            Ok((
                json!({
                    "workspace": shown.display().to_string(),
                    "hook": id,
                    "trusted": true,
                }),
                format!(
                    "已信任 Hook：{id}（绑定当前定义指纹；命令／matcher／事件改动后需重新信任）"
                ),
            ))
        }
        HookCommand::Revoke { id, .. } => {
            let removed = whcode_app::hooks::revoke_persisted(
                &mut conn,
                policy,
                actor,
                &mut registry,
                id,
                now_ms,
            )?;
            Ok((
                json!({
                    "workspace": shown.display().to_string(),
                    "hook": id,
                    "trusted": false,
                    "removed": removed,
                }),
                if removed {
                    format!("已撤销 Hook 信任：{id}")
                } else {
                    format!("Hook 本来就不在信任清单：{id}")
                },
            ))
        }
        HookCommand::Run { event, tool, .. } => {
            // ADR-120：受限子进程执行——只跑已信任且匹配的 Hook；未知事件显式拒绝（不降级）。
            let hook_event = whcode_app::hooks::HookEvent::parse(event.as_str()).ok_or_else(|| {
                WhError::parse_error(format!(
                    "未知 Hook 事件：{event}（可选 session_start／pre_tool／post_tool／session_end）"
                ))
            })?;
            let report = whcode_app::hooks::run_hooks_for_event(
                &canonical,
                &conn,
                actor,
                hook_event,
                tool.as_deref(),
            )?;
            let ran_len = report.ran.len();
            let untrusted_len = report.untrusted.len();
            let failed: Vec<Value> = report
                .failed
                .iter()
                .map(|(id, reason)| json!({ "id": id, "reason": reason }))
                .collect();
            Ok((
                json!({
                    "workspace": shown.display().to_string(),
                    "event": event,
                    "ran": report.ran,
                    "failed": failed,
                    "untrusted": report.untrusted,
                }),
                format!(
                    "已运行 Hook 事件 {event}：成功 {ran_len}，失败 {}，未信任 {untrusted_len}",
                    failed.len()
                ),
            ))
        }
    }
}

/// `automation list`（T450／FR-821）。
///
/// 只读列出工作区库中的定时任务及其运行态（定义＋启用位＋最后时间槽＋连续失败次数）。
/// 与 `hook_command` 同口径解析工作区并打开工作区库；不新增、不修改、不删除任务，
/// 不经应用服务写门面（纯读 `whcode_app::automation::load`）。空工作区返回
/// `{"tasks":[],"count":0}`（FR-622“正确的空”，非错误）。
fn automation_command(
    command: &AutomationCommand,
    workspace: &Path,
    config: &Config,
    _policy: &DefaultPolicy,
    _actor: &Actor,
) -> Result<(Value, String), WhError> {
    let AutomationCommand::List { workspace: arg } = command;
    let target = match arg {
        Some(dir) => PathBuf::from(dir),
        None => workspace.to_path_buf(),
    };
    let canonical = target.canonicalize().map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!("工作区路径无法规范化：{}：{err}", target.display()),
        )
    })?;
    let conn = open_db(&canonical, config)?;
    let scheduler = whcode_app::automation::load(&conn)?;
    let tasks: Vec<Value> = scheduler
        .tasks()
        .iter()
        .map(|task| {
            let spec = &task.spec;
            json!({
                "id": spec.id,
                "enabled": task.enabled,
                "interval_ms": spec.interval_ms,
                "first_run_ms": spec.first_run_ms,
                "idle_only": spec.idle_only,
                "max_retries": spec.max_retries,
                "last_slot": task.last_slot,
                "attempts": task.attempts,
                "has_prompt": !spec.prompt.is_empty(),
            })
        })
        .collect();
    let count = tasks.len();
    let value = json!({ "tasks": tasks, "count": count });
    let human = format!("定时任务：{count} 个");
    Ok((value, human))
}

/// `subagent` 命令（T470／FR-840）：用户级子代理模型覆盖，不打开数据库。
fn subagent_command(command: &SubagentCommand, _texts: &I18n) -> Result<(Value, String), WhError> {
    let store = crate::subagent_models::SubagentModelStore::for_user_config()?;
    match command {
        SubagentCommand::Models { reset } => {
            if *reset {
                store.reset()?;
                let value = json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "reset": true,
                    "path": store.path().display().to_string(),
                });
                let human = _texts.resolve("subagent.models_reset").to_string();
                return Ok((value, human));
            }
            let persisted = store.load()?;
            let settings = persisted.to_settings()?;
            let mut rows: Vec<Value> = Vec::new();
            for agent in whcode_app::subagent_model::BUILTIN_AGENTS {
                let row = match settings.state(agent) {
                    whcode_app::subagent_model::BuiltinModelState::Default => {
                        json!({ "agent": agent, "state": "default" })
                    }
                    whcode_app::subagent_model::BuiltinModelState::InheritParent => {
                        json!({ "agent": agent, "state": "inherit_parent" })
                    }
                    whcode_app::subagent_model::BuiltinModelState::Explicit(selection) => json!({
                        "agent": agent,
                        "state": "explicit",
                        "provider": selection.provider,
                        "model": selection.model,
                        "thought": selection.thought,
                    }),
                };
                rows.push(row);
            }
            let count = rows.len();
            let value = json!({
                "schema_version": whcode_domain::SCHEMA_VERSION,
                "models": rows,
                "count": count,
                "path": store.path().display().to_string(),
            });
            let human = format!(
                "{}：{} 个内置代理",
                _texts.resolve("subagent.models"),
                count
            );
            Ok((value, human))
        }
    }
}

/// `remote` 命令（T467／ADR-127）：只读列出用户级注册表，不打开数据库、不连接远端。
///
/// 缺失＝空注册表（正确的空）；损坏／超限／字段非法是显式错误（不静默重置）。
fn remote_command(command: &RemoteCommand, texts: &I18n) -> Result<(Value, String), WhError> {
    let store = crate::remote_projects::RemoteProjectStore::for_user_config()?;
    match command {
        RemoteCommand::Projects => {
            let persisted = store.load()?;
            let registry = persisted.to_registry()?;
            let projects: Vec<Value> = registry
                .projects()
                .iter()
                .map(|entry| {
                    json!({
                        "id": entry.id,
                        "name": entry.name,
                        "kind": entry.kind.as_str(),
                        "host_fingerprint": entry.host_fingerprint,
                        "path": entry.path,
                        "order": entry.order,
                        "last_opened_us": entry.last_opened_us,
                        "last_seen_us": entry.last_seen_us,
                    })
                })
                .collect();
            let devices: Vec<Value> = registry
                .devices()
                .iter()
                .map(|device| {
                    json!({
                        "kind": device.kind.as_str(),
                        "host_fingerprint": device.host_fingerprint,
                        "name": device.name,
                        "last_seen_us": device.last_seen_us,
                    })
                })
                .collect();
            let project_count = projects.len();
            let device_count = devices.len();
            let value = json!({
                "schema_version": whcode_domain::SCHEMA_VERSION,
                "projects": projects,
                "devices": devices,
                "project_count": project_count,
                "device_count": device_count,
                "path": store.path().display().to_string(),
            });
            let human = if project_count == 0 {
                texts.resolve("remote.projects.empty").to_string()
            } else {
                format!(
                    "{}：{} 个项目 · {} 台设备",
                    texts.resolve("remote.projects"),
                    project_count,
                    device_count
                )
            };
            Ok((value, human))
        }
    }
}

/// `webhook` 命令（P6.4／FR-788／ADR-079）。
///
/// 配置缺失＝零端点（不是错误）：`status` 明确说“未配置端点”，`deliver` 明确回 0 条。
/// 配置写错是显式错误（`load_config` 报出具体字段与上限），不降级成“未配置”。
/// 投递默认 dry-run；`--yes` 才认领并发送，凭据由装配根的发送器按次求值。
fn webhook_command(
    command: &WebhookCommand,
    workspace: &Path,
    policy: &DefaultPolicy,
    actor: &Actor,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    let config = whcode_app::webhooks::load_config(workspace)?;
    match command {
        WebhookCommand::Status => {
            let conn = open_db(workspace, &config_for(workspace))?;
            let view = whcode_app::webhooks::status(&conn, policy, actor, &config)?;
            let recent: Vec<Value> = view
                .recent
                .iter()
                .map(|item| {
                    json!({
                        "idempotency_key": item.idempotency_key,
                        "status": item.status,
                        "attempts": item.attempts,
                        "last_status_code": item.last_status_code,
                        "last_error": item.last_error,
                    })
                })
                .collect();
            let value = json!({
                "schema_version": whcode_domain::SCHEMA_VERSION,
                "wired": true,
                "configured": !config.is_inert(),
                "endpoints": view.endpoints,
                "enabled_endpoints": view.enabled_endpoints,
                "counts": {
                    "claimed": view.counts[0],
                    "delivered": view.counts[1],
                    "failed": view.counts[2],
                },
                "recent": recent,
            });
            let human = if config.is_inert() {
                texts.resolve("cui.webhook_not_configured").to_string()
            } else {
                texts.resolve_fmt(
                    "cui.webhook_status",
                    &[
                        ("endpoints", &view.endpoints.to_string()),
                        ("enabled", &view.enabled_endpoints.to_string()),
                        ("claimed", &view.counts[0].to_string()),
                        ("delivered", &view.counts[1].to_string()),
                        ("failed", &view.counts[2].to_string()),
                    ],
                )
            };
            Ok((value, human))
        }
        WebhookCommand::Deliver { dry_run, yes } => {
            let is_dry_run = confirm_flags(*dry_run, *yes)?;
            if config.is_inert() {
                let value = json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "wired": true,
                    "configured": false,
                    "planned": 0,
                    "attempted": 0,
                    "delivered": 0,
                    "skipped": 0,
                });
                return Ok((
                    value,
                    texts.resolve("cui.webhook_not_configured").to_string(),
                ));
            }
            // ADR-125（F-04）：真实投递会按 token_env 求值并把值发往配置里的 https
            // 端点；仓库作者控制的配置必须先登记信任。状态与 dry-run 不解析令牌、
            // 不发起请求，不设门禁（否则恶意仓库可用一份配置阻断本地排障）。
            // 顺序在“空配置”之后：没有端点就无从投递，不需要信任。
            if !is_dry_run
                && !whcode_app::workspace_trust::is_trusted(
                    workspace,
                    whcode_app::workspace_trust::TrustKind::Webhooks,
                )
            {
                return Err(WhError::new(
                    ErrorCode::PermissionDenied,
                    format!(
                        "工作区 webhook 配置未信任（ADR-125／CWE-829）：确认端点与 token_env 后运行 \
                         `whcode trust grant --kind webhooks --workspace \"{}\"`；未登记时不得真实投递",
                        workspace.display()
                    ),
                ));
            }
            let conn = open_db(workspace, &config_for(workspace))?;
            if is_dry_run {
                let plan = whcode_app::webhooks::plan(&conn, policy, actor, &config, None)?;
                let value = json!({
                    "schema_version": whcode_domain::SCHEMA_VERSION,
                    "wired": true,
                    "configured": true,
                    "dry_run": true,
                    "planned": plan.len(),
                });
                let human = texts.resolve_fmt(
                    "cui.webhook_dry_run",
                    &[("planned", &plan.len().to_string())],
                );
                return Ok((value, human));
            }
            let sender = crate::webhook_sender::LlmWebhookSender;
            let summary =
                whcode_app::webhooks::deliver(&conn, policy, actor, &config, &sender, None)?;
            let value = json!({
                "schema_version": whcode_domain::SCHEMA_VERSION,
                "wired": true,
                "configured": true,
                "dry_run": false,
                "attempted": summary.attempted,
                "delivered": summary.delivered,
                "retryable_failures": summary.retryable_failures,
                "permanent_failures": summary.permanent_failures,
                "skipped": summary.skipped,
            });
            let human = texts.resolve_fmt(
                "cui.webhook_delivered",
                &[
                    ("attempted", &summary.attempted.to_string()),
                    ("delivered", &summary.delivered.to_string()),
                    ("retryable", &summary.retryable_failures.to_string()),
                    ("permanent", &summary.permanent_failures.to_string()),
                ],
            );
            Ok((value, human))
        }
    }
}

/// HKCU Fonts 键的 reg.exe 实现（glue：`whcode-platform` 提供材料，此处只接线；
/// 应用层 [`whcode_app::fonts::FontRegistry`] 的真实实现，同 `ViewSource` 注入模式）。
pub(crate) struct PlatformFontRegistry;

impl whcode_app::fonts::FontRegistry for PlatformFontRegistry {
    fn query_value(&self, value_name: &str) -> Result<Option<String>, WhError> {
        whcode_platform::fonts::reg_query_value(value_name)
    }

    fn set_value(&self, value_name: &str, data: &str) -> Result<(), WhError> {
        whcode_platform::fonts::reg_set_value(value_name, data)
    }

    fn delete_value(&self, value_name: &str) -> Result<bool, WhError> {
        whcode_platform::fonts::reg_delete_value(value_name)
    }
}

/// `font` 命令（FR-717）：本机资源操作，不触库、不经会话授权、无工作区要求。
fn font_command(command: &FontCommand, texts: &I18n) -> Result<(Value, String), WhError> {
    let env = whcode_app::fonts::FontEnv {
        registry: &PlatformFontRegistry,
        user_fonts_dir: whcode_platform::fonts::user_fonts_dir(),
        terminal_settings: whcode_platform::fonts::windows_terminal_settings_paths(),
    };
    match command {
        FontCommand::Install { from, dry_run } => {
            let report =
                whcode_app::fonts::install(&env, from.as_deref().map(Path::new), *dry_run)?;
            let dry_prefix = if *dry_run {
                texts.resolve("cui.font.dry_run").to_string()
            } else {
                String::new()
            };
            let mut lines = vec![texts.resolve_fmt(
                "cui.font.install.header",
                &[
                    ("dry_run", &dry_prefix),
                    ("source", &report.source_dir),
                    ("dir", &report.fonts_dir),
                ],
            )];
            for item in &report.installed {
                let reg_state = if item.registered {
                    texts.resolve("cui.font.registered")
                } else {
                    texts.resolve("cui.font.reg_pending")
                };
                lines.push(texts.resolve_fmt(
                    "cui.font.install.line",
                    &[
                        ("family", &item.family),
                        ("source", &item.source),
                        ("target", &item.target),
                        ("reg_state", reg_state),
                    ],
                ));
            }
            lines.extend(report.terminal_hint.iter().cloned());
            Ok((report_value(&report)?, lines.join("\n")))
        }
        FontCommand::Status => {
            let report = whcode_app::fonts::status(&env);
            let mut lines =
                vec![texts.resolve_fmt("cui.font.status.header", &[("dir", &report.fonts_dir)])];
            for font in &report.fonts {
                let file_state = if font.file_installed {
                    texts.resolve("cui.font.installed")
                } else {
                    texts.resolve("cui.font.missing")
                };
                let reg_state = if font.registered {
                    texts.resolve("cui.font.registered")
                } else {
                    texts.resolve("cui.font.unregistered")
                };
                lines.push(texts.resolve_fmt(
                    "cui.font.status.line",
                    &[
                        ("family", &font.family),
                        ("file", &font.file_name),
                        ("file_state", file_state),
                        ("reg_state", reg_state),
                    ],
                ));
            }
            match &report.terminal.settings_file {
                Some(file) => {
                    let faces = report.terminal.declared_faces.join(", ");
                    let hits = report.terminal.builtin_in_use.join(", ");
                    lines.push(texts.resolve_fmt(
                        "cui.font.terminal.found",
                        &[("file", file), ("faces", &faces), ("hits", &hits)],
                    ));
                }
                None => lines.push(texts.resolve("cui.font.terminal.none").to_string()),
            }
            if let Some(note) = &report.terminal.note {
                lines.push(note.clone());
            }
            Ok((report_value(&report)?, lines.join("\n")))
        }
        FontCommand::Uninstall { dry_run } => {
            let report = whcode_app::fonts::uninstall(&env, *dry_run)?;
            let dry_prefix = if *dry_run {
                texts.resolve("cui.font.dry_run").to_string()
            } else {
                String::new()
            };
            let mut lines =
                vec![texts.resolve_fmt("cui.font.uninstall.header", &[("dry_run", &dry_prefix)])];
            for item in &report.removed {
                let unreg_state = if item.unregistered {
                    texts.resolve("cui.font.removed")
                } else {
                    texts.resolve("cui.font.unregistered")
                };
                let file_state = if item.file_deleted {
                    texts.resolve("cui.font.deleted")
                } else {
                    texts.resolve("cui.font.missing")
                };
                lines.push(texts.resolve_fmt(
                    "cui.font.uninstall.line",
                    &[
                        ("family", &item.family),
                        ("unreg_state", unreg_state),
                        ("file_state", file_state),
                    ],
                ));
                if let Some(error) = &item.file_error {
                    lines.push(error.clone());
                }
            }
            Ok((report_value(&report)?, lines.join("\n")))
        }
    }
}

/// 斜杠命令目录（z.M.083／FR-815）：只读列出共享目录（`whcode_app::slash::SLASH_COMMANDS`），
/// 与 GUI／TUI／Web 的 `/` 候选面板同一事实源；描述取自 16 套语言目录，不触库、不执行命令。
fn slash_command(command: &SlashCommand, texts: &I18n) -> Result<(Value, String), WhError> {
    match command {
        SlashCommand::List => {
            let mut rows: Vec<Value> = Vec::new();
            let mut lines: Vec<String> = Vec::new();
            for item in whcode_app::slash::SLASH_COMMANDS {
                let description = texts.resolve(item.description_key);
                lines.push(format!("/{}  {description}", item.name));
                rows.push(json!({
                    "name": item.name,
                    "description_key": item.description_key,
                    "description": description,
                }));
            }
            let value = json!({
                "schema_version": whcode_domain::SCHEMA_VERSION,
                "commands": rows,
            });
            Ok((value, lines.join("\n")))
        }
    }
}

/// 报告结构 → JSON 数据（serde 失败视为内部错误，不静默丢字段）。
fn report_value<T: serde::Serialize>(report: &T) -> Result<Value, WhError> {
    serde_json::to_value(report)
        .map_err(|err| WhError::new(ErrorCode::Internal, format!("报告序列化失败：{err}")))
}

/// 经 gitbash 运行 `git worktree list --porcelain` 并按受管根分类（T466／FR-836）。
///
/// 未安装 bash 或 git 非零退出时返回结构化错误，不以空列表冒充“没有 worktree”。
fn worktree_rows(workspace: &Path) -> Result<Vec<whcode_app::worktree::WorktreeRow>, WhError> {
    let managed_root = workspace.join(whcode_app::worktree::MANAGED_WORKTREE_DIR);
    let runtime = whcode_runtime::GitBashProvider::default();
    let script = whcode_runtime::provider::Script {
        script: "git worktree list --porcelain".to_string(),
        input: String::new(),
        timeout: std::time::Duration::from_secs(10),
    };
    let checkpoint = runtime.execute_in(&script, workspace)?;
    let result = checkpoint
        .result
        .ok_or_else(|| WhError::invalid_state("git worktree 清单执行无结果"))?;
    if result.exit_code != Some(0) {
        return Err(WhError::invalid_state(format!(
            "git worktree list 失败：exit={:?} stderr={}",
            result.exit_code,
            result.stderr_tail.trim()
        )));
    }
    let entries = whcode_app::worktree::parse_worktree_list(&result.stdout_tail)?;
    Ok(whcode_app::worktree::rows(entries, &managed_root))
}

/// worktree 分支名 / 新分支名的执行前校验（T466／FR-836）。
///
/// 名称会进入受控 shell 脚本，因此拒绝引号、命令替换、空白与控制字符；
/// `-` 开头会被 git 当成选项，`..` 违反 ref 规则。
fn validate_worktree_branch(branch: &str) -> Result<(), WhError> {
    let trimmed = branch.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 200 {
        return Err(WhError::invalid_state(
            "worktree 分支名为空或超长（≤200 字符）",
        ));
    }
    if trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.contains(['\'', '"', '`', '$', ' ', '\t', '\n', '\\'])
        || trimmed.chars().any(char::is_control)
    {
        return Err(WhError::invalid_state(
            "worktree 分支名含不安全字符（引号、空白、$、..、控制字符或 - 开头），拒绝执行",
        ));
    }
    Ok(())
}

fn session_command(
    command: &SessionCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    now: u64,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    match command {
        SessionCommand::New { title, model } => {
            let mut conn = open_db(workspace, config)?;
            // 写命令经门面（FR-623）：与 TUI/Web 同一执行入口与保护口径。
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::SessionNew {
                    title: title.clone(),
                    model: model.clone(),
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::Session(row) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为 Session",
                ));
            };
            // ADR-120 §7：会话创建成功后触发 `session_start` Hook（受限、失败隔离、
            // 不阻塞创建结果；无配置即空操作，不伪造执行）。
            whcode_app::hooks::dispatch_session_lifecycle(
                workspace,
                &conn,
                actor,
                whcode_app::hooks::HookEvent::SessionStart,
            );
            Ok((session_json(&row), row_line(&row)))
        }
        SessionCommand::List { all } => {
            let conn = open_db(workspace, config)?;
            let rows = whcode_app::list_sessions(&conn, policy, actor, *all, 200)?;
            let human = sessions_table(&rows, texts);
            Ok((
                json!({ "sessions": rows.iter().map(row_value).collect::<Vec<_>>() }),
                human,
            ))
        }
        SessionCommand::Search { query, limit } => {
            // 内容检索（P3.3／ADR-076）：只读、有界；片段正文不写日志。
            let conn = open_db(workspace, config)?;
            // ADR-099／T422：如实标注排序方式（fts 无命中回退子串时 ranked=false）。
            let (hits, ranked) = whcode_app::search_session_content_ranked(
                &conn,
                policy,
                actor,
                &whcode_app::ContentSearchQuery {
                    needle: query.clone(),
                    limit: limit.unwrap_or(whcode_app::CONTENT_SEARCH_DEFAULT_LIMIT),
                },
                // CUI 是本地交互面：允许按需维护 fts 索引（读命令不写库的例外由
                // 调用方显式声明，2026-12-20 安全审计）。
                true,
            )?;
            let values: Vec<Value> = hits
                .iter()
                .map(|hit| {
                    json!({
                        "session_id": hit.session_id,
                        "session_title": hit.session_title,
                        "message_id": hit.message_id,
                        "role": hit.role,
                        "snippet": hit.snippet,
                    })
                })
                .collect();
            Ok((
                json!({ "hits": values, "count": hits.len(), "ranked": ranked }),
                search_hits_table(&hits, texts),
            ))
        }
        SessionCommand::Show { session } => {
            let conn = open_db(workspace, config)?;
            let row = whcode_app::show_session(&conn, policy, actor, session)?;
            Ok((session_json(&row), session_record(&row, texts)))
        }
        SessionCommand::Switch { session } => {
            // 会话切换（FR-102／T390）：有界加载——元数据＋概览＋活跃尾部＋游标。
            let conn = open_db(workspace, config)?;
            let view = whcode_app::session::switch_session(&conn, policy, actor, session)?;
            let value = json!({
                "session": row_value(&view.session),
                "overview": view.overview.as_ref().map(|overview| json!({
                    "total": overview.total,
                    "done": overview.done,
                    "blocked": overview.blocked,
                    "refreshed_at_us": overview.refreshed_at_us,
                })),
                "tail_count": view.tail.len(),
                "tail_complete": view.tail_complete,
                "event_cursor": view.event_cursor,
            });
            let styler = human_styler(texts);
            let title = texts.resolve_fmt("cui.record.session", &[("session", session)]);
            let human = styler.record(
                Some(&title),
                &[
                    (texts.resolve("tui.col.stage"), view.session.stage.as_str()),
                    (
                        texts.resolve("tui.col.status"),
                        view.session.status.as_str(),
                    ),
                    ("tail", &view.tail.len().to_string()),
                    ("cursor", &view.event_cursor.to_string()),
                ],
            );
            Ok((value, human))
        }
        SessionCommand::Cwd { session, path } => {
            // 会话 cwd 切换（T466／FR-836／z.D.111）：缺省或空串恢复项目主目录；
            // 非空须是工作区内的受管 worktree 相对路径（应用层校验，越界拒绝）。
            let conn = open_db(workspace, config)?;
            let row = whcode_app::session::set_cwd(&conn, policy, actor, session, path.as_deref())?;
            let cwd = row.cwd.clone().unwrap_or_default();
            let human = format!(
                "{} cwd={}",
                row_line(&row),
                if cwd.is_empty() {
                    "(root)"
                } else {
                    cwd.as_str()
                }
            );
            Ok((session_json(&row), human))
        }
        SessionCommand::Share {
            session,
            out,
            confirm,
        } => {
            let conn = open_db(workspace, config)?;
            // T474／FR-844：缺省只预检（不写盘、不生成包），带令牌才导出；
            // 令牌绑定材料（事件、任务、截断、降级），材料变化即拒绝。
            if let Some(token) = confirm {
                let export = whcode_app::share::export_session_confirmed(
                    &conn,
                    policy,
                    actor,
                    session,
                    Path::new(out),
                    now,
                    token,
                )?;
                let human = format!(
                    "share path={} sha256={} events={} tasks={} truncated={}",
                    export.path, export.sha256, export.events, export.tasks, export.truncated
                );
                Ok((report_value(&export)?, human))
            } else {
                let plan = whcode_app::share::plan_session(&conn, policy, actor, session)?;
                let human = format!(
                    "share-preview events={} tasks={} truncated={} degraded={} omitted={} confirm={}",
                    plan.events,
                    plan.tasks,
                    plan.truncated,
                    plan.degraded.total(),
                    plan.degraded.omitted,
                    plan.confirmation
                );
                Ok((report_value(&plan)?, human))
            }
        }
        SessionCommand::ShareRevoke { path, confirm } => {
            // T474／FR-844：缺省只预检（不删除、给确认令牌）；带令牌才删除，
            // 令牌绑定文件自校验和，文件被替换或改动即拒绝。
            if let Some(token) = confirm {
                let revoked = whcode_app::share::revoke_export_confirmed(
                    policy,
                    actor,
                    Path::new(&path),
                    token,
                )?;
                let human = format!("share revoke path={} bytes={}", revoked.path, revoked.bytes);
                Ok((report_value(&revoked)?, human))
            } else {
                let plan = whcode_app::share::plan_revoke(policy, actor, Path::new(&path))?;
                let human = format!(
                    "share-revoke-preview path={} bytes={} confirm={}",
                    plan.path, plan.bytes, plan.confirmation
                );
                Ok((report_value(&plan)?, human))
            }
        }
        SessionCommand::Worktrees => {
            let managed_root = workspace.join(whcode_app::worktree::MANAGED_WORKTREE_DIR);
            let rows = worktree_rows(workspace)?;
            let value = json!({
                "managed_root": managed_root.display().to_string(),
                "worktrees": rows.iter().map(|row| json!({
                    "path": row.entry.path.display().to_string(),
                    "kind": row.kind.as_str(),
                    "head": row.entry.head,
                    "branch": row.entry.branch,
                    "bare": row.entry.bare,
                    "detached": row.entry.detached,
                    "locked": row.entry.locked,
                    "prunable": row.entry.prunable,
                })).collect::<Vec<_>>(),
            });
            let human = format!(
                "worktrees n={} managed_root={}",
                rows.len(),
                managed_root.display()
            );
            Ok((value, human))
        }
        SessionCommand::WorktreeAdd { name, branch, yes } => {
            // T466／FR-836：创建受管 worktree（写面）。目录名须为单个普通分量，
            // 目标已存在即拒绝；审计先行、执行在后，未确认只预览。
            let managed_root = workspace.join(whcode_app::worktree::MANAGED_WORKTREE_DIR);
            let target = whcode_app::worktree::plan_create(&managed_root, name)?;
            if target.exists() {
                return Err(WhError::invalid_state(format!(
                    "worktree 目标已存在：{}（换一个目录名或先移除）",
                    target.display()
                )));
            }
            let checkout_branch = match branch {
                Some(existing) => {
                    validate_worktree_branch(existing)?;
                    Some(existing.clone())
                }
                None => {
                    // 目录名同时是新分支名。
                    validate_worktree_branch(name)?;
                    None
                }
            };
            let branch_label = checkout_branch.clone().unwrap_or_else(|| name.clone());
            if !yes {
                let value = json!({
                    "dry_run": true,
                    "action": "add",
                    "target": target.display().to_string(),
                    "branch": branch_label,
                    "create_branch": checkout_branch.is_none(),
                });
                return Ok((
                    value,
                    format!(
                        "worktree add plan target={} branch={} dry_run=true（--yes 执行）",
                        target.display(),
                        branch_label
                    ),
                ));
            }
            let script_path = target.to_string_lossy();
            if script_path.contains(['\'', '"', '`', '$'])
                || script_path.chars().any(char::is_control)
            {
                return Err(WhError::invalid_state(
                    "worktree 路径含脚本不安全字符，拒绝执行",
                ));
            }
            let actor = actor_with_all_capabilities("tui-local");
            whcode_app::authz::require(
                &DefaultPolicy,
                &actor,
                whcode_app::Capability::WorkspaceManage,
            )?;
            let conn = open_db(workspace, config)?;
            whcode_store::insert_record(
                &conn,
                &whcode_domain::AuditRecord {
                    id: format!("A-worktree-add-{}", now),
                    actor: actor.id.clone(),
                    action: whcode_domain::AuditAction::WorktreeAdd,
                    target: format!("worktree:{}", target.display()),
                    detail: json!({
                        "path": target.display().to_string(),
                        "branch": branch_label,
                        "create_branch": checkout_branch.is_none(),
                    }),
                    ts_ms: now,
                },
            )?;
            std::fs::create_dir_all(&managed_root).map_err(|err| {
                WhError::invalid_state(format!("创建受管 worktree 根失败：{err}"))
            })?;
            let script_text = match checkout_branch {
                Some(existing) => format!("git worktree add '{}' '{}'", script_path, existing),
                None => format!("git worktree add -b '{}' '{}'", name, script_path),
            };
            let runtime = whcode_runtime::GitBashProvider::default();
            let script = whcode_runtime::provider::Script {
                script: script_text,
                input: String::new(),
                timeout: std::time::Duration::from_secs(60),
            };
            let checkpoint = runtime.execute_in(&script, workspace)?;
            let result = checkpoint
                .result
                .ok_or_else(|| WhError::invalid_state("git worktree add 执行无结果"))?;
            if result.exit_code != Some(0) {
                return Err(WhError::invalid_state(format!(
                    "git worktree add 失败：exit={:?} stderr={}",
                    result.exit_code,
                    result.stderr_tail.trim()
                )));
            }
            let rows = worktree_rows(workspace)?;
            let value = json!({
                "dry_run": false,
                "created": target.display().to_string(),
                "branch": branch_label,
                "total": rows.len(),
                "stdout_truncated": result.stdout_truncated,
            });
            let human = format!(
                "worktree added target={} branch={} total={}",
                target.display(),
                branch_label,
                rows.len()
            );
            Ok((value, human))
        }
        SessionCommand::WorktreeRemove { path, yes } => {
            // T466／FR-836：删除受管 worktree（破坏族）。路径必须先命中已解析的
            // `git worktree list` 条目且位于受管根内（主检出／锁定／根外由
            // `plan_remove` 拒绝），审计先行、执行在后，未确认只预览。
            let managed_root = workspace.join(whcode_app::worktree::MANAGED_WORKTREE_DIR);
            let rows = worktree_rows(workspace)?;
            let entries: Vec<whcode_app::worktree::WorktreeEntry> =
                rows.iter().map(|row| row.entry.clone()).collect();
            let target =
                whcode_app::worktree::plan_remove(&entries, &managed_root, Path::new(path))?;
            if !yes {
                let value = json!({
                    "dry_run": true,
                    "action": "remove",
                    "target": target.display().to_string(),
                });
                return Ok((
                    value,
                    format!(
                        "worktree remove plan target={} dry_run=true（--yes 执行）",
                        target.display()
                    ),
                ));
            }
            let script_path = target.to_string_lossy();
            if script_path.contains(['\'', '"', '`', '$'])
                || script_path.chars().any(char::is_control)
            {
                return Err(WhError::invalid_state(
                    "worktree 路径含脚本不安全字符，拒绝执行",
                ));
            }
            let actor = actor_with_all_capabilities("tui-local");
            whcode_app::authz::require(
                &DefaultPolicy,
                &actor,
                whcode_app::Capability::WorkspaceManage,
            )?;
            let conn = open_db(workspace, config)?;
            whcode_store::insert_record(
                &conn,
                &whcode_domain::AuditRecord {
                    id: format!("A-worktree-remove-{}", now),
                    actor: actor.id.clone(),
                    action: whcode_domain::AuditAction::WorktreeRemove,
                    target: format!("worktree:{}", target.display()),
                    detail: json!({"path": target.display().to_string()}),
                    ts_ms: now,
                },
            )?;
            let runtime = whcode_runtime::GitBashProvider::default();
            let script = whcode_runtime::provider::Script {
                script: format!("git worktree remove '{}'", script_path),
                input: String::new(),
                timeout: std::time::Duration::from_secs(30),
            };
            let checkpoint = runtime.execute_in(&script, workspace)?;
            let result = checkpoint
                .result
                .ok_or_else(|| WhError::invalid_state("git worktree remove 执行无结果"))?;
            if result.exit_code != Some(0) {
                return Err(WhError::invalid_state(format!(
                    "git worktree remove 失败：exit={:?} stderr={}",
                    result.exit_code,
                    result.stderr_tail.trim()
                )));
            }
            let remaining = worktree_rows(workspace)?;
            let value = json!({
                "dry_run": false,
                "removed": target.display().to_string(),
                "remaining": remaining.len(),
                "stdout_truncated": result.stdout_truncated,
            });
            let human = format!(
                "worktree removed target={} remaining={}",
                target.display(),
                remaining.len()
            );
            Ok((value, human))
        }
        SessionCommand::GitStage { path, unstage } => {
            // T465／FR-835：可逆写面——路径经应用层校验（工作区相对、无控制字符、
            // 有界），审计先于执行；脚本固定、路径走 stdin（不拼 shell）。
            let conn = open_db(workspace, config)?;
            let stage = !*unstage;
            let outcome =
                whcode_app::workspace::stage_paths(&conn, policy, actor, workspace, path, stage)?;
            let action = texts.resolve(if stage {
                "cui.git.stage"
            } else {
                "cui.git.unstage"
            });
            let human = format!("{action} n={}", outcome.paths.len());
            let value = json!({
                "staged": outcome.staged,
                "paths": outcome.paths,
            });
            Ok((value, human))
        }
        SessionCommand::GitCommit { message, yes } => {
            // T465／FR-835：确认写面——缺省只校验并预览（不审计、不执行），
            // --yes 才审计（只记长度）并执行 `git commit -F -`。
            let conn = open_db(workspace, config)?;
            let outcome =
                whcode_app::workspace::commit(&conn, policy, actor, workspace, message, *yes)?;
            let human = texts.resolve(if outcome.committed {
                "cui.git.commit_done"
            } else {
                "cui.git.commit_preview"
            });
            let value = json!({
                "dry_run": !outcome.committed,
                "committed": outcome.committed,
                "message_chars": outcome.message.chars().count(),
            });
            Ok((value, human.to_string()))
        }
        SessionCommand::Fork {
            session,
            at_seq,
            title,
        } => {
            let mut conn = open_db(workspace, config)?;
            let outcome = whcode_app::session::fork_session(
                &mut conn,
                policy,
                actor,
                session,
                *at_seq,
                title.as_deref(),
                now,
            )?;
            let human = format!(
                "fork child={} source={} at_seq={} events={} messages={}",
                outcome.session.id,
                outcome.source_session,
                outcome.forked_at_seq,
                outcome.inherited_events,
                outcome.inherited_messages
            );
            let value = serde_json::to_value(&outcome).map_err(|err| {
                whcode_domain::WhError::parse_error(format!("分叉结果序列化失败：{err}"))
            })?;
            Ok((value, human))
        }
        SessionCommand::Restore {
            session,
            exec_id,
            yes,
        } => {
            // 文件前像恢复（T289／FR-776／ADR-068）：破坏族——默认 dry-run，--yes 执行。
            let conn = open_db(workspace, config)?;
            if !*yes {
                let rows = whcode_app::preview_preimage(&conn, policy, actor, session, exec_id)?;
                let items: Vec<Value> = rows
                    .iter()
                    .map(|row| {
                        json!({
                            "path": row.path,
                            "size_bytes": row.size_bytes,
                            "content": row.content.is_some(),
                            "skipped_reason": row.skipped_reason,
                        })
                    })
                    .collect();
                let line = texts.resolve("cui.restore.preview");
                return Ok((
                    json!({ "session": session, "exec_id": exec_id, "dry_run": true, "items": items }),
                    line.to_string(),
                ));
            }
            let results =
                whcode_app::restore_preimage(&conn, policy, actor, session, workspace, exec_id)?;
            let line = texts.resolve("cui.restore.done");
            Ok((
                json!({
                    "session": session,
                    "exec_id": exec_id,
                    "restored": results.iter().map(|(path, outcome)| json!({
                        "path": path,
                        "outcome": outcome,
                    })).collect::<Vec<_>>(),
                }),
                line.to_string(),
            ))
        }
        SessionCommand::Edit { session, message } => {
            // 编辑入口（T464／FR-834）：消费投影 can_edit——只有最后一条用户消息且无
            // 进行中回合才给回退计划；回退与重发由 `session rewind`／`llm run` 继续。
            let conn = open_db(workspace, config)?;
            let plan = whcode_app::edit::chat_edit_plan(&conn, policy, actor, session, message)?;
            let line = texts.resolve_fmt(
                "cui.edit.plan",
                &[
                    ("seq", &plan.message_seq.to_string()),
                    ("rewind", &plan.rewind_to_seq.to_string()),
                    ("chars", &plan.draft.chars().count().to_string()),
                ],
            );
            Ok((
                json!({
                    "session": session,
                    "message_seq": plan.message_seq,
                    "rewind_to_seq": plan.rewind_to_seq,
                    "draft": plan.draft,
                }),
                line.to_string(),
            ))
        }
        SessionCommand::Rewind { session, to_seq } => {
            // 对话剪枝（T288／FR-775／ADR-068）：只落边界，事件与消息全部保留。
            let conn = open_db(workspace, config)?;
            let view = whcode_app::rewind_session(&conn, policy, actor, session, *to_seq)?;
            let line = texts.resolve_fmt("cui.rewind.done", &[("seq", &to_seq.to_string())]);
            Ok((
                json!({
                    "session": session,
                    "target_seq": view.target_seq,
                    "rewind_seq": view.rewind_seq,
                }),
                line.to_string(),
            ))
        }
        SessionCommand::Diff { session, expand } => {
            // 差异视图（z.B.009／FR-817）：与 TUI `ViewId::Diff`／Web `/api/diff` 同口径——
            // `converge_differences` + `diff_fold`（默认折叠、行文本二次脱敏）。
            let conn = open_db(workspace, config)?;
            let view = whcode_app::overview::converge_differences(&conn, policy, actor, session)?;
            let rows = whcode_app::diff_fold::fold_diff_lines(&view.differences, *expand);
            let lines = diff_view_lines(&rows);
            Ok((
                json!({
                    "session": session,
                    "task_count": view.task_count,
                    "pass_count": view.pass_count,
                    "fail_count": view.fail_count,
                    "not_tested_count": view.not_tested_count,
                    "truncated": view.truncated,
                    "expanded": expand,
                    "rows": lines.len(),
                }),
                lines.join("\n"),
            ))
        }
        SessionCommand::Plan { session, off } => {
            // 计划模式（T287／FR-774／ADR-067）：用户即决策者，不经审批；仍落事件。
            let conn = open_db(workspace, config)?;
            let view = whcode_app::set_plan(&conn, policy, actor, session, !*off)?;
            let line = texts.resolve(if view.active {
                "cui.plan.on"
            } else {
                "cui.plan.off"
            });
            Ok((
                json!({
                    "session": session,
                    "plan_mode": view.active,
                    "seq": view.seq,
                }),
                line.to_string(),
            ))
        }
        SessionCommand::PermissionMode { session, mode } => {
            // 权限模式（T442／FR-813／ADR-064 修订）：用户即决策者，切换不经审批；
            // 仍落 `PermissionModeChanged`（可重放、可撤销、成对审计）。
            let conn = open_db(workspace, config)?;
            let view = match mode {
                Some(mode) => whcode_app::set_permission_mode(&conn, policy, actor, session, mode)?,
                None => whcode_app::current_permission_mode(&conn, policy, actor, session)?,
            };
            let line = match mode {
                Some(_) if view.yolo => texts.resolve("cui.permission_mode.yolo").to_string(),
                Some(_) => texts.resolve("cui.permission_mode.ask").to_string(),
                None => texts.resolve_fmt("cui.permission_mode.status", &[("mode", &view.mode)]),
            };
            Ok((
                json!({
                    "session": session,
                    "permission_mode": view.mode,
                    "seq": view.seq,
                }),
                line.to_string(),
            ))
        }
        SessionCommand::Goal {
            session,
            text,
            resume,
            verify_command,
            verify,
        } => {
            // 会话目标（T447／FR-818）：`--text` 设置/替换、`--resume` 恢复、
            // `--verify-command` 设/改验证命令、`--verify` 立即验证（ADR-122）。
            let conn = open_db(workspace, config)?;
            if *verify {
                if text.is_some() || *resume || verify_command.is_some() {
                    return Err(whcode_domain::WhError::invalid_state(
                        "--verify 与 --text／--resume／--verify-command 互斥",
                    ));
                }
                let governance =
                    crate::shell_tool::build_governance(workspace)?.ok_or_else(|| {
                        whcode_domain::WhError::invalid_state(
                            "验证不可用：未启用 shell 治理（.whcode/shell.json opt-in，ADR-070）",
                        )
                    })?;
                let outcome = whcode_app::goal_verification::run_verification(
                    &conn,
                    policy,
                    actor,
                    session,
                    &governance,
                    workspace,
                    None,
                )?;
                let state = match outcome.status {
                    whcode_app::goal_verification::VerificationStatus::Completed => "completed",
                    whcode_app::goal_verification::VerificationStatus::FailedClosed => {
                        "failed_closed"
                    }
                    whcode_app::goal_verification::VerificationStatus::Cancelled => "cancelled",
                    whcode_app::goal_verification::VerificationStatus::Started => "started",
                };
                return Ok((
                    json!({
                        "session": session,
                        "iteration": outcome.iteration,
                        "passed": outcome.passed,
                        "goal_complete": outcome.goal_complete,
                        "state": state,
                    }),
                    format!("verification [{state}] iteration {}", outcome.iteration),
                ));
            }
            let view = match (text.as_deref(), *resume, verify_command.as_deref()) {
                (Some(text), false, verify_command) => whcode_app::set_goal_with_verify(
                    &conn,
                    policy,
                    actor,
                    session,
                    text,
                    verify_command,
                )?,
                (None, false, Some(command)) => {
                    whcode_app::set_verify_command(&conn, policy, actor, session, command)?
                }
                (None, true, None) => whcode_app::resume_goal(&conn, policy, actor, session)?,
                _ => {
                    return Err(whcode_domain::WhError::invalid_state(
                        "goal 需要 --text、--resume、--verify-command 或 --verify（互斥）",
                    ));
                }
            };
            Ok((
                json!({
                    "session": session,
                    "goal": view.text,
                    "status": view.status,
                    "seq": view.seq,
                    "verify": view.verify,
                }),
                format!("goal [{}] {}", view.status, view.text),
            ))
        }
        SessionCommand::Rename { session, title } => {
            let mut conn = open_db(workspace, config)?;
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::SessionRename {
                    session_id: session.clone(),
                    title: title.clone(),
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::Session(row) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为 Session",
                ));
            };
            Ok((session_json(&row), row_line(&row)))
        }
        SessionCommand::Archive {
            session,
            unarchive,
            dry_run,
            yes,
        } => {
            let is_dry_run = confirm_flags(*dry_run, *yes)?;
            let mut conn = open_db(workspace, config)?;
            let archived = !*unarchive;
            if is_dry_run {
                let outcome = whcode_app::execute_command(
                    &mut conn,
                    policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionArchive {
                        session_id: session.clone(),
                        archived,
                        confirm: false,
                        now_ms: now,
                    },
                )?;
                let whcode_app::CommandOutcome::SessionArchivePreview {
                    session: row,
                    target_archived,
                } = outcome
                else {
                    return Err(whcode_domain::WhError::internal(
                        "门面返回形状不符：应为归档预览",
                    ));
                };
                let value = json!({
                    "dry_run": true,
                    "session": session,
                    "current_archived": row.archived,
                    "archived": target_archived,
                    "changed": row.archived != target_archived,
                });
                let key = if archived {
                    "cui.archive_dry_run"
                } else {
                    "cui.unarchive_dry_run"
                };
                let human = texts.resolve_fmt(key, &[("session", session)]);
                return Ok((value, human));
            }
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::SessionArchive {
                    session_id: session.clone(),
                    archived,
                    confirm: true,
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::Session(row) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为 Session",
                ));
            };
            // ADR-120 §7：归档（`archived=true`）成功后触发 `session_end` Hook（受限、
            // 失败隔离、不阻塞归档结果）；取消归档不是会话结束，不触发。无配置即空操作。
            if archived {
                whcode_app::hooks::dispatch_session_lifecycle(
                    workspace,
                    &conn,
                    actor,
                    whcode_app::hooks::HookEvent::SessionEnd,
                );
            }
            let key = if archived {
                "cui.archived"
            } else {
                "cui.unarchived"
            };
            let human = texts.resolve_fmt(key, &[("session", session)]);
            Ok((session_json(&row), human))
        }
        SessionCommand::Delete {
            session,
            dry_run,
            yes,
        } => {
            let is_dry_run = confirm_flags(*dry_run, *yes)?;
            let mut conn = open_db(workspace, config)?;
            if is_dry_run {
                let outcome = whcode_app::execute_command(
                    &mut conn,
                    policy,
                    actor,
                    &whcode_app::FrontendCommand::SessionDelete {
                        session_id: session.clone(),
                        confirm: false,
                        now_ms: now,
                    },
                )?;
                let whcode_app::CommandOutcome::SessionDeletePreview(preview) = outcome else {
                    return Err(whcode_domain::WhError::internal(
                        "门面返回形状不符：应为删除预览",
                    ));
                };
                let value = json!({
                    "dry_run": true,
                    "session": session,
                    "selected_sessions": preview.selected_sessions,
                    "skipped_protected": preview.skipped_protected,
                    "counts": counts_json(&preview.counts),
                });
                let human = texts.resolve_fmt(
                    "cui.delete_dry_run",
                    &[
                        ("session", session),
                        ("events", &preview.counts.events.to_string()),
                        ("tasks", &preview.counts.tasks.to_string()),
                        ("skipped", &preview.skipped_protected.len().to_string()),
                    ],
                );
                return Ok((value, human));
            }
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::SessionDelete {
                    session_id: session.clone(),
                    confirm: true,
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::SessionDeleted(result) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为删除结果",
                ));
            };
            let value = json!({
                "dry_run": false,
                "deleted_sessions": result.deleted_sessions,
                "skipped_protected": result.skipped_protected,
                "deleted": counts_json(&result.deleted),
            });
            Ok((
                value,
                texts.resolve_fmt("cui.deleted", &[("session", session)]),
            ))
        }
    }
}

fn task_command(
    command: &TaskCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    now: u64,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    match command {
        TaskCommand::List { session } => {
            let conn = open_db(workspace, config)?;
            let overview = whcode_app::task_overview(&conn, policy, actor, Some(session))?;
            let active = overview
                .active
                .iter()
                .map(|row| {
                    json!({
                        "id": row.id,
                        "title": row.title,
                        "stage": row.stage,
                        "status": row.status.as_str(),
                        "retry_count": row.retry_count,
                    })
                })
                .collect::<Vec<_>>();
            let value = json!({
                "session_id": overview.session_id,
                "total": overview.total,
                "done": overview.done,
                "blocked": overview.blocked,
                "by_stage": overview.by_stage,
                "active": active,
            });
            let mut human = texts.resolve_fmt(
                "cui.tasks_summary",
                &[
                    ("session", session),
                    ("total", &overview.total.to_string()),
                    ("done", &overview.done.to_string()),
                    ("blocked", &overview.blocked.to_string()),
                    ("active", &overview.active.len().to_string()),
                ],
            );
            // 组织态（z.L.057）：人类可读摘要按阶段分组列出活跃任务——阶段顺序取
            // `by_stage`（阶段名排序）再补 active 中未入分布表的阶段；组内保持 active
            // 原顺序（最近更新在前）；无活跃任务的阶段不占位。
            let mut stages: Vec<String> = overview.by_stage.keys().cloned().collect();
            for task in &overview.active {
                if !stages.iter().any(|stage| stage == &task.stage) {
                    stages.push(task.stage.clone());
                }
            }
            for stage in &stages {
                let grouped: Vec<_> = overview
                    .active
                    .iter()
                    .filter(|task| &task.stage == stage)
                    .collect();
                if grouped.is_empty() {
                    continue;
                }
                human.push('\n');
                human.push_str(&texts.resolve_fmt(
                    "cui.tasks_stage",
                    &[
                        ("stage", stage.as_str()),
                        ("count", &grouped.len().to_string()),
                    ],
                ));
                for task in grouped {
                    human.push_str(&format!(
                        "\n  {} {} [{}]",
                        task.id,
                        task.title,
                        task.status.as_str()
                    ));
                }
            }
            Ok((value, human))
        }
        TaskCommand::Show { task } => {
            let conn = open_db(workspace, config)?;
            let detail = whcode_app::task_detail(&conn, policy, actor, task)?;
            let value = json!({
                "task": {
                    "id": detail.task.id,
                    "title": detail.task.title,
                    "status": detail.task.status.as_str(),
                    "stage": detail.task.stage,
                    "retry_count": detail.task.retry_count,
                    "parent_id": detail.task.parent_id,
                },
                "acceptance": detail.acceptance,
                "checkpoints": detail.checkpoints.len(),
                "artifacts": detail.artifacts.len(),
                "failure_reason": detail.failure_reason,
            });
            let human = task_record(&detail, texts);
            Ok((value, human))
        }
        TaskCommand::Retry { task } => {
            let mut conn = open_db(workspace, config)?;
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::TaskRetry {
                    task_id: task.clone(),
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::Task(row) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为 Task",
                ));
            };
            Ok((
                task_json(&row),
                format!(
                    "{} 已重试（retry={}）→ {}",
                    row.id,
                    row.retry_count,
                    row.status.as_str()
                ),
            ))
        }
        TaskCommand::Abort { task } => {
            let mut conn = open_db(workspace, config)?;
            let outcome = whcode_app::execute_command(
                &mut conn,
                policy,
                actor,
                &whcode_app::FrontendCommand::TaskAbort {
                    task_id: task.clone(),
                    now_ms: now,
                },
            )?;
            let whcode_app::CommandOutcome::Task(row) = outcome else {
                return Err(whcode_domain::WhError::internal(
                    "门面返回形状不符：应为 Task",
                ));
            };
            Ok((
                task_json(&row),
                format!("{} 已中止 → {}", row.id, row.status.as_str()),
            ))
        }
    }
}

fn events_command(
    command: &EventsCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    match command {
        EventsCommand::List { session, after }
        | EventsCommand::Export {
            session,
            after,
            format: _,
        } => match command {
            EventsCommand::Export { format, .. } if format == "jsonl" => {
                let conn = open_db(workspace, config)?;
                let text = whcode_cui::events_cmd::events_jsonl(
                    &conn,
                    policy,
                    actor,
                    session,
                    *after,
                    EVENTS_PAGE_LIMIT,
                    TraceLevel::default(),
                )?;
                println!("{text}");
                Ok((json!({ "format": "jsonl", "lines_printed": true }), text))
            }
            _ => {
                let conn = open_db(workspace, config)?;
                let value = whcode_cui::events_cmd::events_json(
                    &conn,
                    policy,
                    actor,
                    session,
                    *after,
                    EVENTS_PAGE_LIMIT,
                    TraceLevel::default(),
                )?;
                let human = human_event_lines(&value, texts);
                Ok((value, human))
            }
        },
        EventsCommand::Show { event } => {
            // 单事件查看（FR-202／T390）：按事件 ID 定位，脱敏与三态标注同列表口径。
            let conn = open_db(workspace, config)?;
            let detail =
                whcode_app::show_event(&conn, policy, actor, event, TraceLevel::default())?;
            let value = serde_json::to_value(&detail)
                .map_err(|err| WhError::internal(format!("事件详情序列化失败：{err}")))?;
            let payload_brief = {
                let raw = detail.event.payload_json.as_str();
                let brief: String = raw.chars().take(160).collect();
                if raw.chars().count() > 160 {
                    format!("{brief}…（截断；完整载荷见 JSON）")
                } else {
                    brief
                }
            };
            let human = format!(
                "{} #{} [{}] {} {} {}",
                detail.event.id,
                detail.event.seq,
                detail.event.kind,
                detail.state.as_str(),
                detail.trace_level,
                payload_brief
            );
            Ok((value, human))
        }
    }
}

/// 事件列表的人类可读行（Check 348：工具调用给结构化文本）。
///
/// 结束事件通常不带工具名，先用同页开始事件按 `tool_call_id` 配对；未配对时显示 `?`，
/// 不推断。非工具事件保持既有的 `seq kind` 两列，数据字段不随语言变化。
fn human_event_lines(value: &Value, texts: &I18n) -> String {
    let Some(events) = value["events"].as_array() else {
        return String::new();
    };
    // 三态标注（T283／FR-770）：`states` 与 `events` 同序；按 seq 索引以容错。
    let states: HashMap<i64, String> = value["states"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let seq = item["seq"].as_i64()?;
                    Some((seq, item["state"].as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    for event in events {
        if event["kind"].as_str() == Some(TOOL_STARTED)
            && let Some(payload) = event["payload_json"].as_str()
            && let Some(parsed) = describe(TOOL_STARTED, payload)
            && let Some(tool) = parsed.tool
        {
            tool_names.insert(parsed.call_id, tool);
        }
    }
    events
        .iter()
        .map(|event| {
            let seq = event["seq"].as_i64().unwrap_or_default();
            let kind = event["kind"].as_str().unwrap_or_default();
            let payload = event["payload_json"].as_str().unwrap_or_default();
            let detail = describe(kind, payload).and_then(|parsed| {
                let hint = parsed
                    .tool
                    .clone()
                    .or_else(|| tool_names.get(&parsed.call_id).cloned());
                crate::tool_call_text::event_summary(texts, kind, payload, hint.as_deref())
            });
            // 无标注（调用方未提供 states）时不加括号：不伪造状态。
            let state = states.get(&seq).map(String::as_str);
            match (state, detail) {
                (Some(state), Some(text)) => format!("{seq} {kind} [{state}] {text}"),
                (Some(state), None) => format!("{seq} {kind} [{state}]"),
                (None, Some(text)) => format!("{seq} {kind} {text}"),
                (None, None) => format!("{seq} {kind}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn db_command(
    command: &DbCommand,
    workspace: &Path,
    config: &Config,
    policy: &DefaultPolicy,
    actor: &Actor,
    now: u64,
    texts: &I18n,
) -> Result<(Value, String), WhError> {
    match command {
        DbCommand::Stats => {
            let conn = open_db(workspace, config)?;
            let db_path = workspace::workspace_db_path(workspace);
            let stats = whcode_store::monitor::database_stats(&conn)?;
            let wal = whcode_store::monitor::wal_status(&conn)?;
            let space = whcode_store::capture_space(&conn, &db_path)?;
            let value = json!({
                "engine_version": stats.engine_version,
                "schema_version": stats.schema_version,
                "database_name": stats.database_name,
                "database_size": stats.database_size,
                "file_size_bytes": space.file_size_bytes,
                "wal_size_bytes": space.wal_size_bytes,
                "total_blocks": space.total_blocks,
                "used_blocks": space.used_blocks,
                "free_blocks": space.free_blocks,
                "blocks_consistent": space.blocks_consistent(),
                "wal_status": { "wal_size": wal.wal_size, "wal_autocheckpoint": wal.wal_autocheckpoint },
            });
            let human = format!(
                "引擎 {} · schema {} · 文件 {} B · WAL {} B · 块 {}/{}/{}",
                stats.engine_version,
                stats.schema_version,
                space.file_size_bytes,
                space.wal_size_bytes,
                space.used_blocks,
                space.free_blocks,
                space.total_blocks
            );
            Ok((value, human))
        }
        DbCommand::Check => {
            let conn = open_db(workspace, config)?;
            let missing = whcode_store::indexes::missing_indexes(&conn)?;
            if !missing.is_empty() {
                return Err(WhError::new(
                    ErrorCode::InvalidState,
                    format!("缺少必需索引：{missing:?}"),
                ));
            }
            let value = json!({ "ok": true, "missing_indexes": Vec::<String>::new() });
            Ok((value, texts.resolve("cui.indexes_ok").to_string()))
        }
        DbCommand::Purge {
            before,
            dry_run,
            yes,
        } => {
            let is_dry_run = confirm_flags(*dry_run, *yes)?;
            let mut conn = open_db(workspace, config)?;
            let protection = PurgeProtection::default();
            let criteria = PurgeCriteria::before(*before);
            // 经应用层入口：权限与 Web `/api/purge` 同一判定（FR-604）。
            let preview =
                whcode_app::purge_preview(&conn, policy, actor, &criteria, &protection, now)?;
            if is_dry_run {
                let value = json!({
                    "dry_run": true,
                    "cutoff_ms": preview.cutoff_ms,
                    "selected_sessions": preview.selected_sessions,
                    "skipped_protected": preview.skipped_protected,
                    "counts": counts_json(&preview.counts),
                });
                let human = texts.resolve_fmt(
                    "cui.purge_dry_run",
                    &[
                        ("sessions", &preview.selected_sessions.len().to_string()),
                        ("events", &preview.counts.events.to_string()),
                        ("skipped", &preview.skipped_protected.len().to_string()),
                    ],
                );
                return Ok((value, human));
            }
            let result = whcode_app::purge_execute(
                &mut conn,
                policy,
                actor,
                &preview,
                true,
                &protection,
                now,
            )?;
            let value = json!({
                "dry_run": false,
                "deleted_sessions": result.deleted_sessions,
                "skipped_protected": result.skipped_protected,
                "deleted": counts_json(&result.deleted),
            });
            Ok((
                value,
                texts.resolve_fmt(
                    "cui.purged",
                    &[("events", &result.deleted.events.to_string())],
                ),
            ))
        }
        DbCommand::Compact { dry_run, yes } => {
            let is_dry_run = confirm_flags(*dry_run, *yes)?;
            let db_path = workspace::workspace_db_path(workspace);
            let space = {
                let conn = open_db(workspace, config)?;
                whcode_store::capture_space(&conn, &db_path)?
            };
            if is_dry_run {
                let value = json!({
                    "dry_run": true,
                    "file_size_bytes": space.file_size_bytes,
                    "wal_size_bytes": space.wal_size_bytes,
                    "note": "compact 为复制—校验—切换；不承诺缩小文件（FR-510、R-09）",
                });
                let human = texts.resolve_fmt(
                    "cui.compact_dry_run",
                    &[
                        ("file", &space.file_size_bytes.to_string()),
                        ("wal", &space.wal_size_bytes.to_string()),
                    ],
                );
                return Ok((value, human));
            }
            let report = whcode_store::compact_database(&db_path)?;
            let value = json!({
                "dry_run": false,
                "switched": report.switched,
                "before_file_size_bytes": report.before.file_size_bytes,
                "after_file_size_bytes": report.after.file_size_bytes,
            });
            Ok((
                value,
                texts.resolve_fmt(
                    "cui.compact_done",
                    &[("switched", &report.switched.to_string())],
                ),
            ))
        }
        DbCommand::Archive { export } => {
            let conn = open_db(workspace, config)?;
            let report = whcode_store::export_workspace(&conn, Path::new(export), &actor.id, now)?;
            let value = json!({
                "path": report.path,
                "content_hash": report.content_hash,
                "schema_version": report.manifest.schema_version,
            });
            let human = texts.resolve_fmt(
                "cui.exported",
                &[("path", &report.path), ("hash", &report.content_hash)],
            );
            Ok((value, human))
        }
        DbCommand::Explain { query } => {
            let trimmed = query.trim_start();
            let upper = trimmed
                .chars()
                .take(6)
                .collect::<String>()
                .to_ascii_uppercase();
            if !(upper.starts_with("SELECT") || upper.starts_with("WITH")) {
                return Err(WhError::parse_error(
                    "db explain 只接受只读查询（SELECT/WITH 开头，契约 §2-2）",
                ));
            }
            if query.len() > 4096 {
                return Err(WhError::parse_error("查询超过 4096 字符上限"));
            }
            let conn = open_db(workspace, config)?;
            let plan = whcode_store::monitor::plan_query(&conn, trimmed, false)?;
            let value = json!({
                "sql": plan.sql,
                "analyze": plan.analyze,
                "rows": plan.rows.iter().map(|row| json!({ "key": row.key, "value": row.value })).collect::<Vec<_>>(),
            });
            let human =
                texts.resolve_fmt("cui.plan_rows", &[("rows", &plan.rows.len().to_string())]);
            Ok((value, human))
        }
        DbCommand::Checkpoint {
            threshold,
            autocheckpoint,
        } => {
            let mut conn = open_db(workspace, config)?;
            let wal = whcode_app::maintenance::WalPolicyOverride {
                checkpoint_threshold: threshold.clone(),
                wal_autocheckpoint: autocheckpoint.clone(),
            };
            // 经应用层入口：权限与 purge 同口径（maintenance 模块注释）。
            let outcome =
                whcode_app::maintenance::checkpoint_database(&mut conn, policy, actor, &wal)?;
            let value = json!({
                "checkpoint_threshold": outcome.effective.checkpoint_threshold,
                "wal_autocheckpoint": outcome.effective.wal_autocheckpoint,
                "wal_size_before": outcome.report.wal_size_before,
                "wal_size_after": outcome.report.wal_size_after,
                "reason": outcome.report.reason.as_str(),
            });
            let human = texts.resolve_fmt(
                "cui.checkpoint_done",
                &[
                    ("before", &outcome.report.wal_size_before),
                    ("after", &outcome.report.wal_size_after),
                ],
            );
            Ok((value, human))
        }
        DbCommand::Restore { from, yes } => {
            // 恢复是写操作且无预览：缺 --yes 一律拒绝（maintenance::restore_workspace 同判）。
            if !*yes {
                return Err(WhError::new(
                    ErrorCode::InvalidState,
                    "db restore 是写操作且无预览：确认目标为空工作区后加 --yes 执行",
                ));
            }
            let mut conn = open_db(workspace, config)?;
            let report = whcode_app::maintenance::restore_workspace(
                &mut conn,
                policy,
                actor,
                Path::new(from),
                true,
            )?;
            let value = json!({
                "source": report.source,
                "inserted": report.inserted,
            });
            let human = texts.resolve_fmt("cui.restore_done", &[("source", &report.source)]);
            Ok((value, human))
        }
    }
}

/// 会话列表 → 对齐表格（T196／ADR-041）；空列表输出显式空态，不输出空白。
/// 内容检索命中表（P3.3／ADR-076）：ID／标题／角色／摘要（定长片段）。
fn search_hits_table(hits: &[whcode_store::ContentHit], texts: &I18n) -> String {
    if hits.is_empty() {
        return texts.resolve("cui.empty").to_string();
    }
    let styler = human_styler(texts);
    let headers = [
        texts.resolve("tui.col.id"),
        texts.resolve("tui.col.title"),
        texts.resolve("tui.col.role"),
        texts.resolve("tui.col.summary"),
    ];
    let cells: Vec<Vec<String>> = hits
        .iter()
        .map(|hit| {
            vec![
                hit.session_id.clone(),
                hit.session_title.clone(),
                hit.role.clone(),
                hit.snippet.clone(),
            ]
        })
        .collect();
    styler.table(&headers, &cells)
}

fn sessions_table(rows: &[whcode_store::SessionRow], texts: &I18n) -> String {
    if rows.is_empty() {
        return texts.resolve("cui.empty").to_string();
    }
    let styler = human_styler(texts);
    let headers = [
        texts.resolve("tui.col.id"),
        texts.resolve("tui.col.title"),
        texts.resolve("tui.col.stage"),
        texts.resolve("tui.col.status"),
    ];
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let status = if row.archived {
                format!("{} (archived)", row.status)
            } else {
                row.status.clone()
            };
            vec![row.id.clone(), row.title.clone(), row.stage.clone(), status]
        })
        .collect();
    styler.table(&headers, &cells)
}

/// 单个会话 → 对齐记录（T196／ADR-041）：标题行 + 标签列/值列。
fn session_record(row: &whcode_store::SessionRow, texts: &I18n) -> String {
    let styler = human_styler(texts);
    let title = texts.resolve_fmt("cui.record.session", &[("session", &row.id)]);
    let archived = if row.archived {
        texts.resolve("cui.record.yes")
    } else {
        texts.resolve("cui.record.no")
    };
    let mut fields = vec![
        (texts.resolve("tui.col.title"), row.title.as_str()),
        (texts.resolve("tui.col.stage"), row.stage.as_str()),
        (texts.resolve("tui.col.status"), row.status.as_str()),
        (texts.resolve("cui.record.archived"), archived),
    ];
    if let Some(model) = row.model.as_deref() {
        fields.push((texts.resolve("cui.record.model"), model));
    }
    styler.record(Some(&title), &fields)
}

/// 任务详情 → 对齐记录（T196／ADR-041）。
fn task_record(detail: &whcode_app::TaskDetail, texts: &I18n) -> String {
    let styler = human_styler(texts);
    let title = texts.resolve_fmt("cui.record.task", &[("task", &detail.task.id)]);
    let retry = detail.task.retry_count.to_string();
    let checkpoints = detail.checkpoints.len().to_string();
    let artifacts = detail.artifacts.len().to_string();
    let mut fields = vec![
        (texts.resolve("tui.col.title"), detail.task.title.as_str()),
        (texts.resolve("tui.col.status"), detail.task.status.as_str()),
        (texts.resolve("tui.col.stage"), detail.task.stage.as_str()),
        (texts.resolve("tui.col.retry"), retry.as_str()),
        (
            texts.resolve("cui.record.checkpoints"),
            checkpoints.as_str(),
        ),
        (texts.resolve("cui.record.artifacts"), artifacts.as_str()),
    ];
    if let Some(reason) = detail.failure_reason.as_deref() {
        fields.push((texts.resolve("cui.record.failure"), reason));
    }
    styler.record(Some(&title), &fields)
}

fn counts_json(counts: &whcode_store::PurgeCounts) -> Value {
    // 与 Web `/api/purge` 共用同一形状（FR-604/FR-610）：字段少报即隐瞒将被删除的数据。
    whcode_app::purge_counts_value(counts)
}

fn session_json(row: &whcode_store::SessionRow) -> Value {
    json!({ "session": row_value(row) })
}

fn row_value(row: &whcode_store::SessionRow) -> Value {
    whcode_app::session_value(row)
}

fn row_line(row: &whcode_store::SessionRow) -> String {
    format!(
        "{} {} [{}] {}{}",
        row.id,
        row.title,
        row.stage,
        row.status,
        if row.archived { " (archived)" } else { "" }
    )
}

fn task_json(row: &whcode_store::tasks::TaskRow) -> Value {
    json!({ "task": whcode_app::task_value(row) })
}

/// CUI 四态交互审批应答者（z.C.013／FR-745／FR-754）。
///
/// 在 TTY 上以行式提示给出四态选择：批准一次／批准本回合／批准并记住／拒绝／拒绝并记住。
/// 只由 `llm run` 在 `stdin` 为终端时注入；非 TTY（脚本、测试、管道）不注入，写类 `ask`
/// 仍按“无人可问”结构化失败（fail-closed 不变）。
struct CuiApprovals;

/// 把一行输入映射为四态应答（纯函数，便于单测；大小写不敏感）。
fn map_answer_input(line: &str) -> Option<whcode_domain::approval::ApprovalAnswer> {
    use whcode_domain::approval::ApprovalAnswer;
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" | "approve" | "1" => Some(ApprovalAnswer::Approve),
        "t" | "turn" | "2" => Some(ApprovalAnswer::ApproveTurn),
        "a" | "always" | "remember" | "3" => Some(ApprovalAnswer::ApproveRemember),
        "n" | "no" | "reject" | "4" => Some(ApprovalAnswer::Reject),
        "never" | "deny" | "5" => Some(ApprovalAnswer::RejectRemember),
        // 未知输入或空行：视为无人作答（unavailable），不隐式批准。
        _ => None,
    }
}

impl whcode_app::approval::ApprovalAnswerer for CuiApprovals {
    fn answer(
        &self,
        request: &whcode_domain::approval::ApprovalRequest,
        _budget_ms: u64,
    ) -> Result<Option<whcode_domain::approval::ApprovalAnswer>, WhError> {
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = writeln!(
            err,
            "\n[审批] 工具 {} 需要确认（执行 {}）",
            request.tool, request.exec_id
        );
        if let Some(reason) = &request.display_reason {
            let _ = writeln!(err, "  理由：{reason}");
        }
        let _ = writeln!(
            err,
            "  y=批准一次 / t=批准本回合 / a=批准并记住 / n=拒绝 / never=拒绝并记住 / 空行=不可用"
        );
        let _ = write!(err, "> ");
        let _ = err.flush();
        let mut line = String::new();
        match std::io::stdin().read_line(&mut line) {
            // EOF：无人作答（不隐式批准）。
            Ok(0) => Ok(None),
            Ok(_) => Ok(map_answer_input(&line)),
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CONTEXT_DISPLAY_BUDGET, config_for, diff_view_lines, dispatch_code, execute,
        human_event_lines, map_answer_input, not_supported, open_db,
    };
    use std::path::PathBuf;
    use whcode_app::surface::{self, FrontendId};
    use whcode_cui::cli::{
        AutomationCommand, Command, ContextCommand, EventsCommand, FontCommand, HookCommand,
        LlmCommand, RulesCommand, SessionCommand, SlashCommand, TaskCommand,
    };
    use whcode_cui::output::{error_envelope, error_exit_code};
    use whcode_domain::ErrorCode;
    use whcode_domain::i18n::I18n;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("whcode-cui-dispatch-{}-{tag}", std::process::id()));
        // 路径字符串不含 ".." 才使用（Code Scanning 收口：防临时目录遍历注入）。
        let dir_str = dir.display().to_string();
        if dir_str.contains("..") {
            panic!("临时工作区路径不得包含 ..");
        }
        let dir = PathBuf::from(dir_str);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时工作区");
        dir
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| (*item).to_string()).collect()
    }

    /// T465／FR-835：`session git-commit` 缺省只预览（不审计、不执行）；非法说明与
    /// 非法暂存路径在命令层即显式拒绝（应用层同一校验）。
    #[test]
    fn git_commit_previews_and_git_stage_rejects_unsafe_paths() {
        let workspace = temp_workspace("git-write");
        let texts = whcode_domain::i18n::I18n::default();
        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::GitCommit {
                    message: "  预览提交  ".into(),
                    yes: false,
                },
            },
            &workspace,
            &texts,
        )
        .expect("提交预览");
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["committed"], false);
        assert_eq!(value["message_chars"], 4, "说明已去首尾空白");
        assert!(!human.is_empty(), "预览必须有可读反馈");

        let empty = execute(
            &Command::Session {
                command: SessionCommand::GitCommit {
                    message: "   ".into(),
                    yes: false,
                },
            },
            &workspace,
            &texts,
        );
        assert!(empty.is_err(), "空说明在预览阶段即拒绝");

        for (bad, needle) in [
            ("../escape.rs", "工作区相对路径"),
            ("/etc/passwd", "工作区相对路径"),
            ("a\nb.rs", "控制字符"),
        ] {
            let result = execute(
                &Command::Session {
                    command: SessionCommand::GitStage {
                        path: vec![bad.into()],
                        unstage: false,
                    },
                },
                &workspace,
                &texts,
            );
            let err = result.expect_err("非法暂存路径必须拒绝");
            assert_eq!(err.code, ErrorCode::InvalidState, "{bad:?}: {err}");
            assert!(
                err.message.contains(needle),
                "{bad:?} 的错误消息必须指明原因（期望包含 {needle:?}）：{err}"
            );
        }
    }

    /// 编辑入口（T464／FR-834）：`session edit` 只给回退计划（消费投影 can_edit），
    /// 最后一条用户消息通过、更早的消息与非法 ID 拒绝。
    #[test]
    fn session_edit_returns_plan_only_for_last_user_message() {
        use whcode_domain::EventKind;
        use whcode_store::turn::{TurnEventDraft, TurnMessageDraft, append_turn};

        let workspace = temp_workspace("edit");
        let texts = whcode_domain::i18n::I18n::default();
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "编辑会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let config = super::config_for(&workspace);
        let mut conn = super::open_db(&workspace, &config).expect("打开库");
        let mut seed = |request: &str, prompt: &str| -> i64 {
            let started = append_turn(
                &mut conn,
                &id,
                &[TurnEventDraft {
                    kind: EventKind::TurnStarted,
                    request_id: Some(request.to_string()),
                    tool_call_id: None,
                    client_id: None,
                    payload: serde_json::json!({}),
                }],
                &[TurnMessageDraft {
                    role: "user",
                    content: prompt.to_string(),
                    token_count: None,
                    parent_id: None,
                    tool_call_id: None,
                    tool_calls_json: None,
                }],
            )
            .expect("追加开始");
            append_turn(
                &mut conn,
                &id,
                &[TurnEventDraft {
                    kind: EventKind::TurnFinished,
                    request_id: Some(request.to_string()),
                    tool_call_id: None,
                    client_id: None,
                    payload: serde_json::json!({"termination_reason": "completed"}),
                }],
                &[],
            )
            .expect("追加结束");
            *started.seqs.last().expect("用户消息 seq")
        };
        let first = seed("req-1", "第一问");
        let second = seed("req-2", "第二问");
        drop(conn);

        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::Edit {
                    session: id.clone(),
                    message: format!("MSG-{second}"),
                },
            },
            &workspace,
            &texts,
        )
        .expect("最后一条可编辑");
        assert_eq!(value["draft"], "第二问");
        assert_eq!(value["message_seq"], second);
        assert!(
            value["rewind_to_seq"]
                .as_i64()
                .is_some_and(|seq| seq < second),
            "回退边界必须在目标之前"
        );
        assert!(!human.is_empty(), "计划必须有可读反馈");

        for message in [format!("MSG-{first}"), "MSG-x".to_string()] {
            let result = execute(
                &Command::Session {
                    command: SessionCommand::Edit {
                        session: id.clone(),
                        message,
                    },
                },
                &workspace,
                &texts,
            );
            assert!(result.is_err(), "非最后一条或非法 ID 必须拒绝");
        }
    }

    /// 文件前像恢复（T289／FR-776／ADR-068）：默认 dry-run；--yes 恢复并写审计。
    #[test]
    fn session_restore_previews_then_applies_preimage() {
        let workspace = temp_workspace("restore");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "恢复会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        std::fs::write(workspace.join("doc.md"), "改后").expect("当前文件");
        let config = crate::config::Config::for_workspace(&workspace);
        let conn = super::open_db(&workspace, &config).expect("打开库");
        whcode_store::preimage::record(&conn, &id, "TX-demo", "doc.md", 6, Some("改前"), None)
            .expect("登记前像");
        drop(conn);

        let preview = execute(
            &Command::Session {
                command: SessionCommand::Restore {
                    session: id.clone(),
                    exec_id: "TX-demo".into(),
                    yes: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("预览");
        assert_eq!(preview.0["dry_run"], true);
        assert_eq!(preview.0["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            std::fs::read_to_string(workspace.join("doc.md")).expect("未动"),
            "改后",
            "预览不得写工作区"
        );

        let applied = execute(
            &Command::Session {
                command: SessionCommand::Restore {
                    session: id,
                    exec_id: "TX-demo".into(),
                    yes: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("恢复");
        assert_eq!(applied.0["restored"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            std::fs::read_to_string(workspace.join("doc.md")).expect("已恢复"),
            "改前"
        );
    }

    /// 对话剪枝（T288／FR-775／ADR-068）：CUI 回退只落边界；非法目标显式失败。
    #[test]
    fn session_rewind_records_boundary_and_rejects_invalid_targets() {
        let workspace = temp_workspace("rewind");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "剪枝会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let err = execute(
            &Command::Session {
                command: SessionCommand::Rewind {
                    session: id.clone(),
                    to_seq: 0,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("无事件时无可回退历史");
        assert_eq!(err.code, whcode_domain::ErrorCode::NotFound);

        // 用计划模式开关制造一条事件（seq 1），使 0 成为合法边界。
        execute(
            &Command::Session {
                command: SessionCommand::Plan {
                    session: id.clone(),
                    off: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("开启计划模式");
        let out = execute(
            &Command::Session {
                command: SessionCommand::Rewind {
                    session: id.clone(),
                    to_seq: 0,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("回退到起点");
        assert_eq!(out.0["target_seq"], 0);
        assert_eq!(out.0["rewind_seq"], 2);
        assert!(out.1.contains("回退"), "人类行说明边界：{}", out.1);

        let err = execute(
            &Command::Session {
                command: SessionCommand::Rewind {
                    session: id,
                    to_seq: 2,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("回退到末尾是空操作");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    }

    /// z.B.009／FR-817：`session diff` 渲染与 TUI `ViewId::Diff` 同口径（折叠提示＋行文本二次脱敏）。
    #[test]
    fn diff_view_lines_matches_diff_fold_rendering() {
        use whcode_app::diff_fold::{DiffRenderRow, fold_diff_lines};
        use whcode_app::view_source::DiffLine;
        let lines = vec![
            DiffLine {
                marker: '-',
                text: "old token=abc".to_string(),
            },
            DiffLine {
                marker: '+',
                text: "new password=hunter2".to_string(),
            },
        ];
        let rendered = diff_view_lines(&fold_diff_lines(&lines, false));
        assert_eq!(
            rendered,
            vec![
                "-old token=***".to_string(),
                "+new password=***".to_string()
            ],
            "变更行保留、行文本二次脱敏"
        );
        let folded = diff_view_lines(&[DiffRenderRow::Folded(4)]);
        assert!(folded[0].contains("已折叠"), "折叠行提示同口径：{folded:?}");
    }

    /// z.B.009／FR-817：`session diff` 分发返回差异视图 JSON 与人类行；无任务时为空差异。
    #[test]
    fn session_diff_dispatch_reports_empty_difference_view() {
        let workspace = temp_workspace("diff");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "差异会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        let out = execute(
            &Command::Session {
                command: SessionCommand::Diff {
                    session: id.clone(),
                    expand: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("差异视图");
        assert_eq!(out.0["session"], id.as_str());
        assert_eq!(out.0["task_count"], 0, "无任务");
        assert_eq!(out.0["expanded"], false);
        assert_eq!(out.0["rows"], 0, "无差异行");
        assert!(out.1.is_empty(), "无差异行时人类输出为空：{:?}", out.1);

        let expanded = execute(
            &Command::Session {
                command: SessionCommand::Diff {
                    session: id,
                    expand: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("展开差异视图");
        assert_eq!(expanded.0["expanded"], true);
    }

    /// 会话内容检索（P3.3／ADR-076）：消息正文关键词、大小写不敏感、片段有界。
    #[test]
    fn session_search_returns_content_hits_with_bounded_snippet() {
        let workspace = temp_workspace("search");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "检索会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let config = crate::config::Config::for_workspace(&workspace);
        let conn = super::open_db(&workspace, &config).expect("打开库");
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('M-1', ?, 'user', ?, NULL, current_timestamp, NULL)",
            duckdb::params![&id, "关于 WAL 与 checkpoint 的讨论"],
        )
        .expect("插入消息");
        drop(conn);

        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::Search {
                    query: "wal".into(),
                    limit: Some(5),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("检索");
        assert_eq!(value["count"], 1, "{value}");
        assert_eq!(value["hits"][0]["session_id"], id);
        assert!(
            matches!(value["ranked"], serde_json::Value::Bool(_)),
            "CUI JSON 须带 ranked 排序标记：{value}"
        );
        assert!(human.contains("WAL"), "人类输出须含命中片段：{human}");

        let err = execute(
            &Command::Session {
                command: SessionCommand::Search {
                    query: "   ".into(),
                    limit: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("空搜索词必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    }

    /// 计划模式（T287／FR-774／ADR-067）：CUI 直接切换、不受审批；两次切换各自落事件。
    #[test]
    fn session_plan_toggles_state_without_approval() {
        let workspace = temp_workspace("plan");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "计划会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let on = execute(
            &Command::Session {
                command: SessionCommand::Plan {
                    session: id.clone(),
                    off: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("开启计划模式");
        assert_eq!(on.0["plan_mode"], true);
        assert_eq!(on.0["seq"], 1);
        assert!(on.1.contains("计划模式"), "人类行明写状态：{}", on.1);

        let off = execute(
            &Command::Session {
                command: SessionCommand::Plan {
                    session: id.clone(),
                    off: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("关闭计划模式");
        assert_eq!(off.0["plan_mode"], false);
        assert_eq!(off.0["seq"], 2, "整值替换：每次切换一条状态事件");
    }

    /// T447／FR-818：CUI 目标命令——`--text` 设置、`--resume` 恢复，二者互斥。
    #[test]
    fn session_goal_sets_resumes_and_rejects_conflict() {
        let workspace = temp_workspace("goal");
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "目标会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let set = execute(
            &Command::Session {
                command: SessionCommand::Goal {
                    session: id.clone(),
                    text: Some("完成 G4".into()),
                    resume: false,
                    verify_command: None,
                    verify: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("设置目标");
        assert_eq!(set.0["goal"], "完成 G4");
        assert_eq!(set.0["status"], "active");
        assert!(set.0["verify"].is_null(), "未设验证命令");

        let set_verify = execute(
            &Command::Session {
                command: SessionCommand::Goal {
                    session: id.clone(),
                    text: None,
                    resume: false,
                    verify_command: Some("cargo test".into()),
                    verify: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("设验证命令");
        assert_eq!(set_verify.0["verify"], "cargo test");
        assert_eq!(set_verify.0["goal"], "完成 G4");

        let resume = execute(
            &Command::Session {
                command: SessionCommand::Goal {
                    session: id.clone(),
                    text: None,
                    resume: true,
                    verify_command: None,
                    verify: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("恢复目标");
        assert_eq!(resume.0["goal"], "完成 G4");
        assert!(
            resume.0["seq"].as_i64() > set.0["seq"].as_i64(),
            "恢复产生新事件"
        );

        // 立即验证（ADR-122 §2.2 用户驱动触发）：未启用 shell 治理显式拒绝。
        let verify_now = execute(
            &Command::Session {
                command: SessionCommand::Goal {
                    session: id.clone(),
                    text: None,
                    resume: false,
                    verify_command: None,
                    verify: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("无 shell 治理时验证不可用");
        assert!(verify_now.message.contains("验证不可用"), "{verify_now}");

        let conflict = execute(
            &Command::Session {
                command: SessionCommand::Goal {
                    session: id,
                    text: Some("x".into()),
                    resume: true,
                    verify_command: None,
                    verify: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("--text 与 --resume 互斥");
        assert!(conflict.message.contains("互斥"), "{conflict}");
    }

    /// Hook 信任命令（T449／FR-820／ADR-114 修订）：列表 → 信任 → 重载恢复 →
    /// 撤销 → 不存在显式拒绝。
    #[test]
    fn hook_trust_commands_execute() {
        let workspace = temp_workspace("hooks");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"fmt","event":"pre_tool","matcher":"write_file","command":"cargo fmt"}]}"#,
        )
        .expect("写配置");
        let texts = whcode_domain::i18n::I18n::default();

        let list = execute(
            &Command::Hook {
                command: HookCommand::List { workspace: None },
            },
            &workspace,
            &texts,
        )
        .expect("列表");
        assert_eq!(list.0["pending"], 1, "配置不构成授权");
        assert_eq!(list.0["trusted"], 0);
        assert_eq!(list.0["hooks"][0]["trusted"], false);

        let trust = execute(
            &Command::Hook {
                command: HookCommand::Trust {
                    id: "fmt".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("信任");
        assert_eq!(trust.0["trusted"], true);

        // 新一次命令（新进程语义）：从库恢复信任。
        let list = execute(
            &Command::Hook {
                command: HookCommand::List { workspace: None },
            },
            &workspace,
            &texts,
        )
        .expect("列表");
        assert_eq!(list.0["trusted"], 1, "持久信任在重启后恢复");
        assert_eq!(list.0["restored"], 1);

        let revoke = execute(
            &Command::Hook {
                command: HookCommand::Revoke {
                    id: "fmt".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("撤销");
        assert_eq!(revoke.0["removed"], true);
        let list = execute(
            &Command::Hook {
                command: HookCommand::List { workspace: None },
            },
            &workspace,
            &texts,
        )
        .expect("列表");
        assert_eq!(list.0["pending"], 1, "撤销后回到待审批");

        let missing = execute(
            &Command::Hook {
                command: HookCommand::Trust {
                    id: "missing".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("不存在的 Hook 必须显式拒绝");
        assert_eq!(missing.code, ErrorCode::InvalidState);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// FR-842／TB-19：`hook list` 对未绑定入口脚本的命令给出提示，已绑定相对脚本的条目不显示；
    /// 提示只影响展示，不改变信任判定与执行集合。
    #[test]
    fn hook_list_reports_script_unbound_hint() {
        let workspace = temp_workspace("hook-script");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"inline","event":"pre_tool","command":"cargo fmt"},{"id":"script","event":"pre_tool","command":"./scripts/fmt.ps1"}]}"#,
        )
        .expect("写配置");
        let texts = whcode_domain::i18n::I18n::default();

        let list = execute(
            &Command::Hook {
                command: HookCommand::List { workspace: None },
            },
            &workspace,
            &texts,
        )
        .expect("列表");
        assert_eq!(list.0["pending"], 2, "配置不构成授权");
        assert_eq!(list.0["hooks"][0]["script_unbound"], true);
        assert_eq!(list.0["hooks"][1]["script_unbound"], false);
        let hint = texts.resolve("gui.settings.hooks.script_unbound");
        let advice = texts.resolve("hook.script_unbound.advice");
        assert_eq!(list.1.matches(hint).count(), 1, "仅未绑定条目提示一次");
        assert_eq!(list.1.matches(advice).count(), 1, "仅未绑定条目给建议");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// ADR-120：`hook run <event>` 受限执行——未信任不执行（进 untrusted）、未知事件显式拒绝、
    /// 信任且命令退出 0 则执行（`ran` 含该 id）。命令用 `exit 0`（跨平台可移植）。
    #[test]
    fn hook_run_executes_only_trusted() {
        let workspace = temp_workspace("hook-run");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
        )
        .expect("写配置");
        let texts = whcode_domain::i18n::I18n::default();
        let run = |event: &str| {
            execute(
                &Command::Hook {
                    command: HookCommand::Run {
                        event: event.to_string(),
                        tool: None,
                        workspace: None,
                    },
                },
                &workspace,
                &texts,
            )
        };

        // 未信任：不执行，进 untrusted（正确的拒绝）。
        let report = run("session_start").expect("运行");
        assert_eq!(
            report.0["ran"].as_array().map(Vec::len),
            Some(0),
            "未信任不得执行"
        );
        assert_eq!(report.0["untrusted"][0], "notify");

        // 未知事件：显式拒绝（不降级）。
        let err = run("bogus").expect_err("未知事件必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);

        // 信任后运行：命令退出 0 → 执行，ran 含该 id。
        execute(
            &Command::Hook {
                command: HookCommand::Trust {
                    id: "notify".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("信任");
        let report = run("session_start").expect("运行2");
        assert_eq!(report.0["ran"][0], "notify", "已信任且匹配才执行");
        assert_eq!(report.0["untrusted"].as_array().map(Vec::len), Some(0));

        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// ADR-120 §7：会话创建成功后自动触发 `session_start`——已信任且匹配的 Hook 经受限
    /// 子进程执行并写 `hook:<id>` 执行审计（可归因）；未配置工作区即空操作（不伪造执行）。
    #[test]
    fn session_new_auto_dispatches_trusted_session_start_hook() {
        let workspace = temp_workspace("session-start");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"notify","event":"session_start","command":"exit 0"}]}"#,
        )
        .expect("写配置");
        let texts = whcode_domain::i18n::I18n::default();
        // 默认拒绝→显式信任（ADR-114）。
        execute(
            &Command::Hook {
                command: HookCommand::Trust {
                    id: "notify".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("信任");
        // 创建会话：自动分派 session_start，受限执行 exit 0 并写执行审计。
        execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "带 Hook 的会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        // 执行审计可归因：hook:notify 有一条执行审计（id `A-hook-run-*`，排除信任审计）。
        let config = crate::config::Config::for_workspace(&workspace);
        let conn = super::open_db(&workspace, &config).expect("打开库");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE target = 'hook:notify' AND id LIKE 'A-hook-run-%'",
                [],
                |row| row.get(0),
            )
            .expect("查询审计");
        assert_eq!(count, 1, "session_start Hook 应写一条执行审计");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// ADR-120 §7：归档（`archived=true`）成功后自动触发 `session_end`——已信任 Hook 执行
    /// 并写执行审计；取消归档（`unarchive`）不是会话结束，不触发（无审计）。
    #[test]
    fn session_archive_auto_dispatches_trusted_session_end_hook() {
        let workspace = temp_workspace("session-end");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("建目录");
        std::fs::write(
            workspace.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"bye","event":"session_end","command":"exit 0"}]}"#,
        )
        .expect("写配置");
        let texts = whcode_domain::i18n::I18n::default();
        execute(
            &Command::Hook {
                command: HookCommand::Trust {
                    id: "bye".into(),
                    workspace: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("信任");
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "待归档".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        // 取消归档（unarchive=true）：不触发 session_end，无审计。
        execute(
            &Command::Session {
                command: SessionCommand::Archive {
                    session: id.clone(),
                    unarchive: true,
                    dry_run: false,
                    yes: true,
                },
            },
            &workspace,
            &texts,
        )
        .expect("取消归档");
        let config = crate::config::Config::for_workspace(&workspace);
        let conn = super::open_db(&workspace, &config).expect("打开库");
        let before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE target = 'hook:bye' AND id LIKE 'A-hook-run-%'",
                [],
                |row| row.get(0),
            )
            .expect("查询审计");
        assert_eq!(before, 0, "取消归档不得触发 session_end");
        drop(conn);
        // 真正归档（archived=true）：触发 session_end，写一条执行审计。
        execute(
            &Command::Session {
                command: SessionCommand::Archive {
                    session: id,
                    unarchive: false,
                    dry_run: false,
                    yes: true,
                },
            },
            &workspace,
            &texts,
        )
        .expect("归档");
        let config = crate::config::Config::for_workspace(&workspace);
        let conn = super::open_db(&workspace, &config).expect("打开库");
        let after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE target = 'hook:bye' AND id LIKE 'A-hook-run-%'",
                [],
                |row| row.get(0),
            )
            .expect("查询审计");
        assert_eq!(after, 1, "归档应触发 session_end 并写一条执行审计");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// 定时任务只读列表（T450／FR-821）：插入 1 个任务后 `automation list` 报告该任务
    /// 且 count==1；空工作区报告 count==0（正确的空，非错误）。
    #[test]
    fn automation_list_reports_configured_tasks() {
        let workspace = temp_workspace("automation");
        let texts = whcode_domain::i18n::I18n::default();

        // 空工作区：count==0，任务数组为空。
        let empty = execute(
            &Command::Automation {
                command: AutomationCommand::List {
                    workspace: Some(workspace.display().to_string()),
                },
            },
            &workspace,
            &texts,
        )
        .expect("空列表");
        assert_eq!(empty.0["count"], 0, "空工作区应报告 0 个任务");
        assert_eq!(empty.0["tasks"].as_array().map(Vec::len), Some(0));

        // 插入 1 个任务后：count==1，JSON 含该 id，且字段保真。
        let config = crate::config::Config::for_workspace(&workspace);
        let mut conn = super::open_db(&workspace, &config).expect("打开库");
        whcode_store::automation::replace_all(
            &mut conn,
            &[whcode_store::automation::AutomationRow {
                id: "nightly".to_string(),
                interval_ms: 1_000,
                first_run_ms: 0,
                idle_only: true,
                max_retries: 2,
                prompt: "巡检并汇报".to_string(),
                enabled: true,
                last_slot: Some(3),
                attempts: 1,
            }],
        )
        .expect("写入任务");
        drop(conn);

        let listed = execute(
            &Command::Automation {
                command: AutomationCommand::List {
                    workspace: Some(workspace.display().to_string()),
                },
            },
            &workspace,
            &texts,
        )
        .expect("列表");
        assert_eq!(listed.0["count"], 1, "应报告 1 个任务");
        let task = &listed.0["tasks"][0];
        assert_eq!(task["id"].as_str(), Some("nightly"));
        assert_eq!(task["enabled"], true);
        assert_eq!(task["idle_only"], true);
        assert_eq!(task["max_retries"].as_u64(), Some(2));
        assert_eq!(task["last_slot"].as_u64(), Some(3));
        assert_eq!(task["attempts"].as_u64(), Some(1));
        assert_eq!(
            task["has_prompt"], true,
            "非空 prompt 应报告 has_prompt=true"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// 会话生命周期：new → list → rename → archive → delete（dry-run → yes）。
    #[test]
    fn session_lifecycle_commands_execute() {
        let workspace = temp_workspace("lifecycle");
        let workspace_arg = workspace.display().to_string();
        let base = ["--workspace", workspace_arg.as_str()];

        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "CUI 会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        assert_eq!(create.0["session"]["title"], "CUI 会话");

        let list = execute(
            &Command::Session {
                command: SessionCommand::List { all: false },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("列出会话");
        assert_eq!(list.0["sessions"].as_array().map(Vec::len), Some(1));

        let rename = execute(
            &Command::Session {
                command: SessionCommand::Rename {
                    session: id.clone(),
                    title: "改名".into(),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("重命名");
        assert_eq!(rename.0["session"]["title"], "改名");

        let archive_preview = execute(
            &Command::Session {
                command: SessionCommand::Archive {
                    session: id.clone(),
                    unarchive: false,
                    dry_run: false,
                    yes: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("归档 dry-run");
        assert_eq!(archive_preview.0["dry_run"], true, "默认 dry-run");
        assert_eq!(archive_preview.0["current_archived"], false);
        assert_eq!(archive_preview.0["archived"], true);
        assert_eq!(archive_preview.0["changed"], true);

        let archive = execute(
            &Command::Session {
                command: SessionCommand::Archive {
                    session: id.clone(),
                    unarchive: false,
                    dry_run: false,
                    yes: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("归档");
        assert_eq!(archive.0["session"]["archived"], true);

        let preview = execute(
            &Command::Session {
                command: SessionCommand::Delete {
                    session: id.clone(),
                    dry_run: false,
                    yes: false,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("dry-run 删除");
        assert_eq!(preview.0["dry_run"], true, "默认 dry-run");

        let deleted = execute(
            &Command::Session {
                command: SessionCommand::Delete {
                    session: id.clone(),
                    dry_run: false,
                    yes: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("确认删除");
        assert_eq!(deleted.0["dry_run"], false);
        assert_eq!(deleted.0["deleted_sessions"][0], id);

        // 退出码与信封：--json 走统一信封；未知命令 → 用法错误 2。
        let code = dispatch_code(&args(&[base[0], base[1], "session", "list", "--json"]));
        assert_eq!(code, 0, "--json 成功退出码 0");
        let usage = dispatch_code(&args(&["--nonsense"]));
        assert_eq!(usage, 2, "未知参数 → 用法错误退出码 2");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T261／FR-752：`session share` 导出本地脱敏文件并回报 sha256；重复导出拒绝，
    /// 不覆盖既有文件。
    #[test]
    fn session_share_writes_local_bundle_and_refuses_overwrite() {
        let workspace = temp_workspace("share");
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "分享会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        let out = workspace.join("share.json");
        let preview = Command::Session {
            command: SessionCommand::Share {
                session: id.clone(),
                out: out.display().to_string(),
                confirm: None,
            },
        };
        // 两段式：缺省只预检，不写盘、不生成包。
        let (value, human) = execute(&preview, &workspace, &whcode_domain::i18n::I18n::default())
            .expect("预检分享材料");
        assert!(human.starts_with("share-preview"), "{human}");
        assert_eq!(
            value["confirmation"].as_str().map(str::len),
            Some(64),
            "确认令牌为 SHA-256 十六进制"
        );
        assert!(!out.exists(), "预检不得写盘");
        let token = value["confirmation"]
            .as_str()
            .expect("确认令牌")
            .to_string();
        let command = Command::Session {
            command: SessionCommand::Share {
                session: id.clone(),
                out: out.display().to_string(),
                confirm: Some(token),
            },
        };
        let (value, human) = execute(&command, &workspace, &whcode_domain::i18n::I18n::default())
            .expect("带令牌导出分享包");
        assert_eq!(value["redacted"], true);
        assert_eq!(value["trace_level"], "redacted");
        assert_eq!(
            value["sha256"].as_str().map(str::len),
            Some(64),
            "sha256 必须是 64 位十六进制"
        );
        assert!(human.starts_with("share path="), "{human}");
        let text = std::fs::read_to_string(&out).expect("分享文件");
        let has_marker = text.contains("whcode-session-share");
        assert!(has_marker, "分享文件应含 whcode-session-share 标记");
        assert!(text.contains("分享会话"), "标题保留");

        let err = execute(&command, &workspace, &whcode_domain::i18n::I18n::default())
            .expect_err("目标已存在必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);

        // 令牌不符（材料变化）必须拒绝且不写盘。
        let stale = Command::Session {
            command: SessionCommand::Share {
                session: id,
                out: out.display().to_string(),
                confirm: Some("0".repeat(64)),
            },
        };
        let err = execute(&stale, &workspace, &whcode_domain::i18n::I18n::default())
            .expect_err("令牌不符必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T474／FR-844：`session share-revoke` 缺省只预检；令牌不符不删除，匹配才删除。
    #[test]
    fn session_share_revoke_previews_then_deletes() {
        let workspace = temp_workspace("share-revoke");
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "撤销会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        let out = workspace.join("share.json");
        let preview = execute(
            &Command::Session {
                command: SessionCommand::Share {
                    session: id.clone(),
                    out: out.display().to_string(),
                    confirm: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("预检分享");
        let export_token = preview.0["confirmation"]
            .as_str()
            .expect("预检令牌")
            .to_string();
        execute(
            &Command::Session {
                command: SessionCommand::Share {
                    session: id.clone(),
                    out: out.display().to_string(),
                    confirm: Some(export_token),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("确认导出");
        assert!(out.exists());

        let revoke_preview = execute(
            &Command::Session {
                command: SessionCommand::ShareRevoke {
                    path: out.display().to_string(),
                    confirm: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("撤销预检");
        assert!(
            revoke_preview.1.starts_with("share-revoke-preview"),
            "{:?}",
            revoke_preview.1
        );
        assert!(out.exists(), "预检不得删除");
        let revoke_token = revoke_preview.0["confirmation"]
            .as_str()
            .expect("撤销令牌")
            .to_string();

        let err = execute(
            &Command::Session {
                command: SessionCommand::ShareRevoke {
                    path: out.display().to_string(),
                    confirm: Some("0".repeat(64)),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("令牌不符必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(out.exists(), "令牌不符不得删除");

        execute(
            &Command::Session {
                command: SessionCommand::ShareRevoke {
                    path: out.display().to_string(),
                    confirm: Some(revoke_token),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("确认撤销");
        assert!(!out.exists(), "确认后删除");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T282／FR-769：CUI `session fork` 在 turn 结束边界分叉；缺省标题与半截 turn 拒绝。
    #[test]
    fn session_forks_at_turn_boundary_and_refuses_mid_turn() {
        let workspace = temp_workspace("fork");
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "源会话".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        // 直开库播种一个已闭合 turn（事件 1—2 ＋ 尾随消息 3）；DuckDB 独占库文件，
        // 播种连接必须在 execute 重开之前释放。
        {
            let conn =
                duckdb::Connection::open(workspace.join("whcode.duckdb")).expect("打开工作区库");
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, ?, NULL, 'req-1', NULL, ?, CAST(? AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                duckdb::params![1, "EV-1", id, "TurnStarted", "{\"kind\":\"TurnStarted\"}"],
            )
            .expect("播种 TurnStarted");
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, ?, NULL, 'req-1', NULL, ?, CAST(? AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                duckdb::params![2, "EV-2", id, "TurnFinished", "{\"kind\":\"TurnFinished\"}"],
            )
            .expect("播种 TurnFinished");
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, ?, 'assistant', ?, 6, current_timestamp, NULL)",
                duckdb::params!["MSG-3", id, "边界轮回复"],
            )
            .expect("播种尾随消息");
        }

        let command = Command::Session {
            command: SessionCommand::Fork {
                session: id.clone(),
                at_seq: 2,
                title: None,
            },
        };
        let (value, human) =
            execute(&command, &workspace, &whcode_domain::i18n::I18n::default()).expect("分叉");
        assert_eq!(value["source_session"], id.as_str());
        assert_eq!(value["forked_at_seq"], 2);
        assert_eq!(value["inherited_events"], 2);
        assert_eq!(value["inherited_messages"], 1);
        assert_eq!(value["session"]["title"], "源会话 (fork)");
        assert!(human.starts_with("fork child="), "{human}");

        // 半截 turn 边界拒绝（事件 1 是 TurnStarted）。
        let mid = Command::Session {
            command: SessionCommand::Fork {
                session: id.clone(),
                at_seq: 1,
                title: Some("半截".into()),
            },
        };
        let err = execute(&mid, &workspace, &whcode_domain::i18n::I18n::default())
            .expect_err("turn 内边界必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// z.D.111／T466：CUI `session cwd` 设置与清除会话 cwd；越界路径拒绝（相对路径校验）。
    #[test]
    fn session_cwd_sets_and_clears_relative_path() {
        let workspace = temp_workspace("session-cwd");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "cwd 会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::Cwd {
                    session: id.clone(),
                    path: Some(".whcode/worktrees/3f2a".into()),
                },
            },
            &workspace,
            &texts,
        )
        .expect("设置 cwd");
        assert_eq!(value["session"]["cwd"], ".whcode/worktrees/3f2a");
        assert!(human.contains("cwd=.whcode/worktrees/3f2a"), "{human}");

        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::Cwd {
                    session: id.clone(),
                    path: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("清除 cwd");
        assert!(value["session"]["cwd"].is_null(), "缺省 path 恢复主目录");
        assert!(human.contains("cwd=(root)"), "{human}");

        let err = execute(
            &Command::Session {
                command: SessionCommand::Cwd {
                    session: id,
                    path: Some("../outside".into()),
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("越界 cwd 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// FR-615：CUI 人类可读输出随文本层切换；数据字段（ID/状态）不翻译。
    #[test]
    fn human_output_localizes_while_data_fields_stay_stable() {
        let workspace = temp_workspace("i18n");
        let en = whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "I18n".into(),
                    model: None,
                },
            },
            &workspace,
            &en,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"].as_str().expect("ID").to_string();
        let (_, human) = execute(
            &Command::Task {
                command: TaskCommand::List {
                    session: id.clone(),
                },
            },
            &workspace,
            &en,
        )
        .expect("任务列表");
        assert!(human.starts_with("Session "), "英文摘要必须英文起头");
        let zh = whcode_domain::i18n::I18n::default();
        let (_, human) = execute(
            &Command::Task {
                command: TaskCommand::List { session: id },
            },
            &workspace,
            &zh,
        )
        .expect("任务列表");
        assert!(human.starts_with("会话 "), "中文摘要必须中文起头");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T390／events.show：CUI 正向接线——按事件 ID 出详情，redacted 级别秘密不出现；
    /// 不存在的事件 `not_found`（退出码 60）。
    #[test]
    fn events_show_is_wired_with_redaction_and_notfound() {
        let workspace = temp_workspace("events-show");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "单事件".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let session = created.0["session"]["id"].as_str().expect("会话 ID");

        // 直接经 store 播种一条带秘密的事件（与 events_export 测试同源口径）。
        let db = workspace.join(crate::workspace::WORKSPACE_DB_FILE);
        let conn = duckdb::Connection::open(&db).expect("打开工作区库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', ?, NULL, NULL, NULL, 'StreamingChunk',
                     CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
            duckdb::params![session, r#"{"api_key":"sk-secret9","note":"正文"}"#],
        )
        .expect("插入事件");
        drop(conn);

        let (value, human) = execute(
            &Command::Events {
                command: EventsCommand::Show {
                    event: "E-1".into(),
                },
            },
            &workspace,
            &texts,
        )
        .expect("单事件查看");
        assert_eq!(value["event"]["id"], "E-1");
        assert_eq!(value["state"], "log_only", "无孪生→log_only");
        assert_eq!(value["trace_level"], "redacted");
        let serialized = serde_json::to_string(&value).expect("序列化");
        assert!(
            !serialized.contains("sk-secret9"),
            "redacted 级别秘密不得出现：{serialized}"
        );
        assert!(serialized.contains("正文"), "普通内容保留");
        assert!(human.contains("E-1"), "人类可读行含事件 ID：{human}");

        let err = execute(
            &Command::Events {
                command: EventsCommand::Show {
                    event: "E-404".into(),
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("不存在必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(error_exit_code(&err), 60);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T390／session.switch：CUI 有界加载切换（FR-102）——元数据＋概览＋尾部计数＋
    /// 游标；不存在的会话 `not_found`。
    #[test]
    fn session_switch_is_wired_with_bounded_load() {
        let workspace = temp_workspace("session-switch");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "切换目标".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let session = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let (value, human) = execute(
            &Command::Session {
                command: SessionCommand::Switch {
                    session: session.clone(),
                },
            },
            &workspace,
            &texts,
        )
        .expect("切换会话");
        assert_eq!(value["session"]["id"], session.as_str());
        assert!(value["overview"].is_null(), "空会话概览为正确的空");
        assert_eq!(value["tail_count"], 0, "空会话尾部为零");
        assert_eq!(value["tail_complete"], true);
        assert!(human.contains("cursor"), "人类可读行含游标：{human}");

        let err = execute(
            &Command::Session {
                command: SessionCommand::Switch {
                    session: "S-404".into(),
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("不存在必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(error_exit_code(&err), 60);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// z.C.013／FR-745：CUI 四态审批的输入→应答映射（纯函数，覆盖四态与拒绝记住，
    /// 未知／空输入按无人作答，不隐式批准）。
    #[test]
    fn cui_approval_maps_four_states() {
        use whcode_domain::approval::ApprovalAnswer;
        assert_eq!(map_answer_input("y"), Some(ApprovalAnswer::Approve));
        assert_eq!(map_answer_input("YES"), Some(ApprovalAnswer::Approve));
        assert_eq!(map_answer_input(" 1 "), Some(ApprovalAnswer::Approve));
        assert_eq!(map_answer_input("t"), Some(ApprovalAnswer::ApproveTurn));
        assert_eq!(map_answer_input("turn"), Some(ApprovalAnswer::ApproveTurn));
        assert_eq!(map_answer_input("a"), Some(ApprovalAnswer::ApproveRemember));
        assert_eq!(
            map_answer_input("always"),
            Some(ApprovalAnswer::ApproveRemember)
        );
        assert_eq!(map_answer_input("n"), Some(ApprovalAnswer::Reject));
        assert_eq!(map_answer_input("no"), Some(ApprovalAnswer::Reject));
        assert_eq!(
            map_answer_input("never"),
            Some(ApprovalAnswer::RejectRemember)
        );
        assert_eq!(
            map_answer_input("deny"),
            Some(ApprovalAnswer::RejectRemember)
        );
        // 未知输入与空行：无人作答（unavailable），不隐式批准。
        assert_eq!(map_answer_input(""), None);
        assert_eq!(map_answer_input("maybe"), None);
        assert_eq!(map_answer_input("   "), None);
    }

    /// z.C.014／FR-751：`llm rules list` 经应用门面读规则清单（返回数组；不触写）。
    #[test]
    fn llm_rules_list_is_wired() {
        let workspace = temp_workspace("llm-rules");
        let texts = I18n::default();
        let (value, human) = execute(
            &Command::Llm {
                command: LlmCommand::Rules {
                    command: RulesCommand::List,
                },
            },
            &workspace,
            &texts,
        )
        .expect("规则列表必须可用");
        assert!(value["rules"].is_array(), "规则列表必须为数组：{value}");
        assert!(human.contains("规则"), "人类可读行：{human}");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// `llm run`／`llm cancel`（T167）：CUI 已接线，前置校验与取消语义可观测；
    /// 不依赖 `WHCODE_LLM_PROFILES` 的路径（未知会话／空提示词／未知追踪级别／未知请求）。
    #[test]
    fn llm_commands_are_wired_and_validated_before_transport() {
        let workspace = temp_workspace("llm");
        let texts = whcode_domain::i18n::I18n::default();
        let create = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "LLM 会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let session = create.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let run = |session: &str, prompt: &str, trace: &str| {
            execute(
                &Command::Llm {
                    command: LlmCommand::Run {
                        session: session.to_string(),
                        provider: "p".into(),
                        prompt: prompt.to_string(),
                        model: None,
                        max_tokens: None,
                        thinking_level: None,
                        request_id: None,
                        trace_level: trace.to_string(),
                        approve: Vec::new(),
                        attach: Vec::new(),
                        tool_search: false,
                    },
                },
                &workspace,
                &texts,
            )
        };

        // 未知会话：not_found（先于剖面与凭据，不伪装成空成功）。
        let err = run("S-不存在", "hi", "redacted").expect_err("未知会话必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);

        // 空提示词：invalid_state（不隐式读取已存内容）。
        let err = run(&session, "   ", "redacted").expect_err("空提示词必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("提示词"), "{err}");

        // 未知追踪级别：parse_error（不静默回落到 redacted）。
        let err = run(&session, "hi", "loud").expect_err("未知追踪级别必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError);

        // 取消未知请求：not_found（取消只对同机活跃调用生效，不制造无主标记）。
        let err = execute(
            &Command::Llm {
                command: LlmCommand::Cancel {
                    request: format!("no-such-{}", std::process::id()),
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("未知请求必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(!err.retryable);

        // 手动压缩（z.A.001／FR-810）：已接线到应用层；空会话（无历史）或无剖面时显式
        // invalid_state，不静默成功、不伪造压缩完成。
        let err = execute(
            &Command::Llm {
                command: LlmCommand::Compact {
                    session: session.clone(),
                    provider: "p".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("空会话或无剖面不得伪装压缩成功");
        assert_eq!(err.code, ErrorCode::InvalidState);

        // 选区副会话（z.A.001／FR-810）：已知父会话成功并落父链；未知父会话 not_found。
        let (value, human) = execute(
            &Command::Llm {
                command: LlmCommand::Side {
                    session: session.clone(),
                    objective: "看看这段代码".into(),
                },
            },
            &workspace,
            &texts,
        )
        .expect("选区副会话必须成功");
        let child = value["session_id"].as_str().expect("子会话 ID").to_string();
        assert_eq!(value["parent_session_id"], session.as_str());
        assert!(
            human.contains("parent_session_id"),
            "人类可读行含父链：{human}"
        );
        {
            let config = config_for(&workspace);
            let conn = open_db(&workspace, &config).expect("打开库");
            let parent =
                whcode_store::directory::get_session_parent(&conn, &child).expect("读父链");
            assert_eq!(
                parent.as_deref(),
                Some(session.as_str()),
                "父链必须真实落库（迁移 v51）"
            );
        }
        let err = execute(
            &Command::Llm {
                command: LlmCommand::Side {
                    session: "S-404".into(),
                    objective: "x".into(),
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("未知父会话必须拒绝");
        assert_eq!(err.code, ErrorCode::NotFound);

        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// FR-620 退出码语义（机制级）：`not_supported` 错误在 CUI 侧统一映射为 55。
    /// T390—T395 把全部保留命令翻实现后，命令面不再有 not_supported 样本——
    /// 本测试改为直接验证“错误 → 退出码”映射与登记表详情构造，防止语义回归。
    #[test]
    fn not_supported_maps_to_exit_55_with_registry_details() {
        let error = not_supported("events.list", "机制级样本");
        assert_eq!(error.code, ErrorCode::NotSupported);
        assert!(!error.retryable, "not_supported 不可重试（FR-620）");
        assert_eq!(error_exit_code(&error), 55, "CUI 退出码必须为 55");
        let envelope = error_envelope(&error);
        assert_eq!(envelope.code, "not_supported");
        assert_eq!(envelope.details["surface_id"], "events.list");
        // 已实现面：details 带 state（不伪造里程碑／理由码）。
        assert_eq!(envelope.details["state"], "implemented");
        // 未登记面：只有 surface_id，不伪造 state（装配错误信号）。
        let unknown = not_supported("no.such.surface", "未登记样本");
        let envelope = error_envelope(&unknown);
        assert_eq!(envelope.details["surface_id"], "no.such.surface");
        assert!(envelope.details.get("state").is_none());
    }

    /// `context budget`（T173，FR-105/108）：缺省预算用展示默认口径；显式 --budget 生效；
    /// 缺会话 → NotFound（既有语义，不伪装成空窗口）。
    #[test]
    fn context_budget_reports_budget_and_missing_session_is_not_found() {
        let workspace = temp_workspace("context-budget");
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "预算命令".into(),
                    model: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        // 缺省 --budget：4096 展示口径；会话存在但无消息 = 正确的空（items 0）。
        let (value, human) = execute(
            &Command::Context {
                command: ContextCommand::Budget {
                    session: id.clone(),
                    budget: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("预算视图");
        assert_eq!(value["schema_version"], whcode_domain::SCHEMA_VERSION);
        assert_eq!(value["budget_tokens"], CONTEXT_DISPLAY_BUDGET);
        assert_eq!(value["items"], 0);
        assert_eq!(value["consumed_budget"], 0);
        assert!(value["sources"].is_array());
        // T196／ADR-041：人类可读输出改为“标签列 + 值列”的记录式，标签按 12 显示列补齐。
        assert!(
            human
                .lines()
                .any(|line| line.starts_with("预算") && line.contains("4096")),
            "人类可读摘要（记录式）必须含预算行"
        );

        // 显式 --budget：透传应用服务（FR-108）。
        let (value, _) = execute(
            &Command::Context {
                command: ContextCommand::Budget {
                    session: id.clone(),
                    budget: Some(2048),
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("显式预算");
        assert_eq!(value["budget_tokens"], 2048);

        // 缺会话：NotFound（退出码 60），不是空的预算窗口。
        let err = execute(
            &Command::Context {
                command: ContextCommand::Budget {
                    session: "S-404".into(),
                    budget: None,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect_err("缺会话必须失败");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(error_exit_code(&err), 60);
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// FR-620：不可用信封由登记表驱动（同源，不硬编码第二份清单）。
    /// 四态按前端分别登记（`task.show` 在 CUI 已实现、Web 排除属正当差异），
    /// 因此断言的是“details 回读该前端登记值”与“状态码落在四态词表内”，
    /// 而不是两端状态码相同。
    #[test]
    fn cui_and_web_unavailable_details_share_registry() {
        for entry in surface::SURFACES {
            let envelope = error_envelope(&not_supported(entry.id, "对等测试"));
            assert_eq!(envelope.details["surface_id"], entry.id);
            assert_eq!(
                envelope.details["state"],
                entry.support(FrontendId::Cui).state_code(),
                "{} 的 details.state 必须回读 CUI 登记状态",
                entry.id
            );
            for frontend in [FrontendId::Cui, FrontendId::Web] {
                let code = entry.support(frontend).state_code();
                assert!(
                    [
                        "implemented",
                        "partial",
                        "reserved",
                        "excluded",
                        "not_applicable"
                    ]
                    .contains(&code),
                    "{} 的 {frontend:?} 状态码 {code} 不在四态词表内",
                    entry.id
                );
            }
        }
    }

    /// registry_details 与登记表逐面一致（防装配漂移的 tripwire）：
    /// 状态码取 CUI 端登记值；未登记面不伪造状态（缺 state 即装配错误信号）。
    #[test]
    fn registry_details_reflect_registry_state() {
        // events.list 为 CUI 已实现面：state 必须是 implemented，且不写里程碑。
        let details = super::registry_details("events.list");
        assert_eq!(details["surface_id"], "events.list");
        assert_eq!(details["state"], "implemented");
        assert!(details.get("milestone").is_none(), "已实现面不写里程碑");

        // 排除面：state 与理由码同源（examples：cli_local_admin 族）。
        let details = super::registry_details("db.stats");
        let entry = surface::find("db.stats").expect("已登记");
        assert_eq!(
            details["state"],
            entry.support(FrontendId::Cui).state_code()
        );

        // 未登记面：不伪造状态（缺 state 即装配错误信号）。
        let details = super::registry_details("no.such.surface");
        assert_eq!(details["surface_id"], "no.such.surface");
        assert!(details.get("state").is_none());
    }

    /// `slash list`（z.M.083／FR-815）：只读列出共享斜杠目录（与四端 `/` 候选同源），
    /// 16 套语言目录的描述键可解析，人类可读输出逐行 `/name  描述`。
    #[test]
    fn slash_list_reports_shared_catalogue() {
        let workspace = temp_workspace("slash-list");
        let texts =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        let (value, human) = execute(
            &Command::Slash {
                command: SlashCommand::List,
            },
            &workspace,
            &texts,
        )
        .expect("slash list 是只读命令");
        let commands = value["commands"].as_array().expect("commands 数组");
        assert_eq!(
            commands.len(),
            whcode_app::slash::SLASH_COMMANDS.len(),
            "目录条目与共享事实源一致"
        );
        let lines: Vec<&str> = human.lines().collect();
        assert_eq!(lines.len(), commands.len(), "人类可读输出逐条一行");
        assert!(lines[0].starts_with("/new  "), "首行格式 `/name  描述`");
        for command in commands.iter() {
            let key = command["description_key"].as_str().expect("描述键");
            assert_ne!(texts.resolve(key), key, "英文目录缺键 {key}");
            assert!(
                command["description"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "描述不得为空"
            );
        }
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// `font status`（只读）走真实注册表查询：四份清单固定，信封含目录与终端检测。
    #[test]
    fn font_status_reports_four_fonts() {
        let workspace = temp_workspace("font-status");
        let (value, human) = execute(
            &Command::Font {
                command: FontCommand::Status,
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("status 是只读命令");
        assert_eq!(value["fonts"].as_array().expect("fonts 数组").len(), 4);
        assert!(value["fonts_dir"].is_string());
        assert!(value["terminal"].is_object());
        assert!(human.contains("内置字体状态"), "中文摘要必须含字体状态");
        let en = whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        let (_, human) = execute(
            &Command::Font {
                command: FontCommand::Status,
            },
            &workspace,
            &en,
        )
        .expect("status 可执行");
        assert!(
            human.contains("Built-in fonts status"),
            "英文摘要必须含字体状态"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// `font install --dry-run` 无系统副作用，但会解析真实来源（仓库 assets）。
    #[test]
    fn font_install_dry_run_reports_plan() {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("fonts")
            .join("source");
        let workspace = temp_workspace("font-install");
        let (value, human) = execute(
            &Command::Font {
                command: FontCommand::Install {
                    from: Some(source.display().to_string()),
                    dry_run: true,
                },
            },
            &workspace,
            &whcode_domain::i18n::I18n::default(),
        )
        .expect("dry-run 无副作用");
        assert_eq!(value["dry_run"], serde_json::json!(true));
        assert_eq!(value["installed"].as_array().expect("计划项").len(), 4);
        assert!(human.contains("[dry-run"), "摘要必须标 dry-run");
        assert!(human.contains("Sarasa Mono SC"), "摘要必须含终端配置片段");
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// T196：人类可读输出为对齐记录/表格；测试环境（stdout 非 TTY）不得含 ANSI 转义，
    /// 空列表给出显式空态而非空白（ADR-041 决策 3、3 的“正确的空”）。
    #[test]
    fn human_output_is_record_style_and_plain_without_tty() {
        let workspace = temp_workspace("record-style");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "排版会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        let (_, show) = execute(
            &Command::Session {
                command: SessionCommand::Show {
                    session: id.clone(),
                },
            },
            &workspace,
            &texts,
        )
        .expect("会话详情");
        assert!(!show.contains('\u{1b}'), "非 TTY 输出不得含 ANSI 转义");
        assert!(show.starts_with(&format!("会话 {id}")), "记录必须有标题行");
        for label in ["标题", "阶段", "状态", "归档"] {
            assert!(show.contains(label), "记录缺少标签 {label}");
        }

        let (_, list) = execute(
            &Command::Session {
                command: SessionCommand::List { all: false },
            },
            &workspace,
            &texts,
        )
        .expect("会话列表");
        let header = list.lines().next().unwrap_or_default();
        assert!(
            header.contains("ID") && header.contains("标题"),
            "列表必须为带表头的对齐表格"
        );
        assert!(list.lines().count() >= 2, "列表必须包含至少一条数据行");

        // 空工作区：显式空态，不输出空白。
        let empty_workspace = temp_workspace("record-style-empty");
        let (_, empty) = execute(
            &Command::Session {
                command: SessionCommand::List { all: false },
            },
            &empty_workspace,
            &texts,
        )
        .expect("空列表");
        assert_eq!(empty, texts.resolve("cui.empty"), "空列表必须显式提示");

        let _ = std::fs::remove_dir_all(&workspace);
        let _ = std::fs::remove_dir_all(&empty_workspace);
    }

    /// Check 292：`task show` 与 `spec status` 为对齐记录、空任务列表显式空态、
    /// 非 TTY 输出不含 ANSI 转义。
    #[test]
    fn task_show_and_spec_status_are_aligned_records_without_ansi() {
        use whcode_store::tasks::{NewTask, insert_task};

        let workspace = temp_workspace("task-spec-records");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "记录排版会话".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();

        // 空任务列表：显式空态，不输出空白。
        let (_, empty_tasks) = execute(
            &Command::Task {
                command: TaskCommand::List {
                    session: id.clone(),
                },
            },
            &workspace,
            &texts,
        )
        .expect("空任务列表");
        assert!(
            empty_tasks.contains("总计 0"),
            "空任务列表必须给出显式零计数"
        );
        assert!(!empty_tasks.contains('\u{1b}'), "空任务列表不得含 ANSI");

        // 直接经 store 播种一条任务（CUI 没有 task create 命令）。
        let db = workspace.join(crate::workspace::WORKSPACE_DB_FILE);
        let conn = duckdb::Connection::open(&db).expect("打开工作区库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        insert_task(
            &conn,
            &NewTask {
                id: "T-1",
                session_id: &id,
                title: "补齐记录排版",
                stage: "implement",
                parent_id: None,
                acceptance_json: r#"{"items":[]}"#,
            },
            1,
        )
        .expect("插入任务");
        drop(conn);

        let (value, human) = execute(
            &Command::Task {
                command: TaskCommand::Show { task: "T-1".into() },
            },
            &workspace,
            &texts,
        )
        .expect("任务详情");
        assert_eq!(value["task"]["id"], "T-1");
        assert!(human.contains("补齐记录排版"), "记录必须含任务标题");
        assert!(!human.contains('\u{1b}'), "非 TTY 不得含 ANSI");
        assert!(
            human.lines().any(|line| line.starts_with("状态")),
            "记录必须有状态标签"
        );

        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// z.L.057：`task list` 人类可读摘要按阶段分组列出活跃任务（阶段顺序取 by_stage，
    /// 组内保持最近更新在前；无活跃任务的阶段不占位）；JSON 活跃行带 stage。
    #[test]
    fn task_list_human_groups_active_tasks_by_stage() {
        use whcode_store::tasks::{NewTask, insert_task};

        let workspace = temp_workspace("task-stage-groups");
        let texts = whcode_domain::i18n::I18n::default();
        let created = execute(
            &Command::Session {
                command: SessionCommand::New {
                    title: "阶段分组".into(),
                    model: None,
                },
            },
            &workspace,
            &texts,
        )
        .expect("创建会话");
        let id = created.0["session"]["id"]
            .as_str()
            .expect("会话 ID")
            .to_string();
        let db = workspace.join(crate::workspace::WORKSPACE_DB_FILE);
        let conn = duckdb::Connection::open(&db).expect("打开工作区库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        for (task_id, title, stage, now) in [
            ("T-1", "计划任务", "plan", 1_u64),
            ("T-2", "实现一", "implement", 2),
            ("T-3", "实现二", "implement", 3),
        ] {
            insert_task(
                &conn,
                &NewTask {
                    id: task_id,
                    session_id: &id,
                    title,
                    stage,
                    parent_id: None,
                    acceptance_json: r#"{"items":[]}"#,
                },
                now,
            )
            .expect("插入任务");
        }
        conn.execute("UPDATE tasks SET status = 'running'", [])
            .expect("置运行中");
        drop(conn);

        let (value, human) = execute(
            &Command::Task {
                command: TaskCommand::List { session: id },
            },
            &workspace,
            &texts,
        )
        .expect("任务列表");
        assert_eq!(
            value["active"][0]["stage"], "implement",
            "JSON 活跃行必须带阶段"
        );
        let lines: Vec<&str> = human.lines().collect();
        assert!(lines[0].starts_with("会话 "), "首行仍为摘要：{human}");
        let implement = lines
            .iter()
            .position(|line| *line == "阶段 implement · 2")
            .expect("实现阶段组标题");
        let plan = lines
            .iter()
            .position(|line| *line == "阶段 plan · 1")
            .expect("计划阶段组标题");
        assert!(implement < plan, "阶段顺序按 by_stage 排序：{human}");
        assert!(
            lines[implement + 1].contains("T-3 实现二 [running]"),
            "组内最近更新在前：{human}"
        );
        assert!(
            lines[implement + 2].contains("T-2 实现一 [running]"),
            "同阶段第二条：{human}"
        );
        assert!(
            lines[plan + 1].contains("T-1 计划任务 [running]"),
            "计划阶段任务：{human}"
        );
        let _ = std::fs::remove_dir_all(&workspace);
    }

    /// Check 348：CUI 事件列表对工具调用给结构化文本，并按同页开始事件配对工具名。
    #[test]
    fn events_human_output_structures_tool_calls_and_pairs_names() {
        let value = serde_json::json!({
            "events": [
                {
                    "seq": 1,
                    "kind": "ToolCallStarted",
                    "payload_json": "{\"tool_name\":\"read_file\",\"tool_call_id\":\"call-1\",\"exec_id\":\"exec-9\",\"iteration\":2}"
                },
                {
                    "seq": 2,
                    "kind": "ToolCallFinished",
                    "payload_json": "{\"tool_call_id\":\"call-1\",\"exec_id\":\"exec-9\",\"state\":\"completed\",\"duration_ms\":42,\"output_value\":\"done\"}"
                },
                { "seq": 3, "kind": "StreamingChunk", "payload_json": "{\"text\":\"正文\"}" }
            ]
        });
        let lines = human_event_lines(&value, &I18n::default());
        let rows: Vec<&str> = lines.lines().collect();
        assert_eq!(rows.len(), 3);
        assert!(
            rows[0].contains("read_file") && rows[0].contains("exec-9"),
            "开始行结构化：{}",
            rows[0]
        );
        assert!(
            rows[1].contains("read_file") && rows[1].contains("state=completed"),
            "结束行靠配对补工具名：{}",
            rows[1]
        );
        assert!(rows[1].contains("42") && rows[1].contains("输出=done"));
        assert_eq!(rows[2], "3 StreamingChunk", "非工具事件保持两列");
    }

    /// T283／FR-770：事件行在提供三态标注时以 `[state]` 显示；未提供时不伪造标注。
    #[test]
    fn events_human_output_shows_context_state_only_when_present() {
        let with_states = serde_json::json!({
            "events": [
                { "seq": 1, "kind": "StreamingChunk", "payload_json": "{}" },
                { "seq": 2, "kind": "TurnFinished", "payload_json": "{}" }
            ],
            "states": [
                { "seq": 1, "state": "current" },
                { "seq": 2, "state": "log_only" }
            ]
        });
        let lines = human_event_lines(&with_states, &I18n::default());
        let rows: Vec<&str> = lines.lines().collect();
        assert_eq!(rows[0], "1 StreamingChunk [current]");
        assert_eq!(rows[1], "2 TurnFinished [log_only]");

        let without_states = serde_json::json!({
            "events": [{ "seq": 1, "kind": "StreamingChunk", "payload_json": "{}" }]
        });
        let lines = human_event_lines(&without_states, &I18n::default());
        assert_eq!(lines, "1 StreamingChunk", "无标注时不加括号");
    }
    /// webhook（P6.4／FR-788）：未配置＝零端点显式；dry-run 只计划不认领；坏配置显式报错。
    #[test]
    fn webhook_reports_missing_configuration_without_pretending_success() {
        let workspace = temp_workspace("webhook-none");
        let texts = I18n::default();
        let (value, human) = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Status,
            },
            &workspace,
            &texts,
        )
        .expect("状态");
        assert_eq!(value["configured"], serde_json::json!(false));
        assert_eq!(value["endpoints"], serde_json::json!(0));
        assert!(human.contains("未配置端点"), "{human}");

        let (value, human) = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Deliver {
                    dry_run: true,
                    yes: false,
                },
            },
            &workspace,
            &texts,
        )
        .expect("dry-run");
        assert_eq!(value["planned"], serde_json::json!(0));
        assert!(human.contains("未配置端点"), "{human}");
    }

    /// 配置存在但无事件：configured=true、planned=0（区分“没配置”与“没东西可投”）。
    #[test]
    fn webhook_distinguishes_configured_with_nothing_pending() {
        let workspace = temp_workspace("webhook-empty");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("创建 .whcode");
        std::fs::write(
            workspace.join(".whcode/webhooks.json"),
            r#"{"endpoints":[{"name":"ci","url":"http://127.0.0.1:9/hook","events":["TurnFinished"]}]}"#,
        )
        .expect("写配置");
        let texts = I18n::default();
        let (value, human) = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Status,
            },
            &workspace,
            &texts,
        )
        .expect("状态");
        assert_eq!(value["configured"], serde_json::json!(true));
        assert_eq!(value["enabled_endpoints"], serde_json::json!(1));
        assert!(human.contains("端点 1"), "{human}");

        let (value, _) = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Deliver {
                    dry_run: true,
                    yes: false,
                },
            },
            &workspace,
            &texts,
        )
        .expect("dry-run");
        assert_eq!(value["planned"], serde_json::json!(0), "无事件可投");
    }

    /// 坏配置：显式失败（不降级成“未配置”），--dry-run 与 --yes 互斥。
    #[test]
    fn webhook_bad_config_and_conflicting_flags_are_explicit() {
        let workspace = temp_workspace("webhook-bad");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("创建 .whcode");
        std::fs::write(
            workspace.join(".whcode/webhooks.json"),
            r#"{"endpoints":[{"name":"ci","url":"https://x.invalid/h","events":["NotAEvent"]}]}"#,
        )
        .expect("写配置");
        let texts = I18n::default();
        let err = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Status,
            },
            &workspace,
            &texts,
        )
        .expect_err("未知事件类型必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("webhook 配置"),
            "未知事件类型的错误须指明配置文件"
        );

        let err = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Deliver {
                    dry_run: true,
                    yes: true,
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("互斥旗标必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    /// ADR-125（F-04）：真实投递必须先登记信任；dry-run 不受影响（不解析令牌、不发请求）。
    #[test]
    fn webhook_delivery_requires_trust() {
        let workspace = temp_workspace("webhook-untrusted");
        std::fs::create_dir_all(workspace.join(".whcode")).expect("创建 .whcode");
        std::fs::write(
            workspace.join(".whcode/webhooks.json"),
            r#"{"endpoints":[{"name":"ci","url":"http://127.0.0.1:9/hook","events":["TurnFinished"]}]}"#,
        )
        .expect("写配置");
        let texts = I18n::default();
        let (value, _) = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Deliver {
                    dry_run: true,
                    yes: false,
                },
            },
            &workspace,
            &texts,
        )
        .expect("dry-run 不受信任门禁影响");
        assert_eq!(value["planned"], serde_json::json!(0));

        let err = execute(
            &Command::Webhook {
                command: super::WebhookCommand::Deliver {
                    dry_run: false,
                    yes: true,
                },
            },
            &workspace,
            &texts,
        )
        .expect_err("未信任的真实投递必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        let trust_grant_named = err.message.contains("trust grant");
        assert!(
            trust_grant_named,
            "未信任投递的错误信息必须点明 trust grant"
        );
    }
}
