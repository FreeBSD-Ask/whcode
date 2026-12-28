//! `serve --web` 装配（006 SA-002 从 `serve.rs` 按面拆出）。

use super::event_loop::*;
use super::inbound_tls::*;
use super::serve_security::*;
use super::*;

/// 启动 Web 服务：工作区库 → 入站 TLS 材料 → 监听（回环或 RFC1918）→ 单线程多路复用
/// 服务循环。
///
/// 安全边界（ADR-023）：局域网监听必须提供 `--token-file`（认证 + Origin 检查）；
/// 公网/通配地址由 `bind` 层拒绝。入站 TLS 档位优先级为**参数 > 工作区设置 > 默认
/// `builtin`**（ADR-040 决策 3）：启用 TLS 时 Origin 允许集使用 `https` scheme，
/// 材料不可用时拒绝启动，不静默降级明文。
pub(crate) fn serve_web(
    workspace: &Path,
    config: &Config,
    bind_addr: Option<&str>,
    token_file: Option<&Path>,
    tls_param: Option<&str>,
) -> Result<(), WhError> {
    let db_path = workspace::workspace_db_path(workspace);
    // 写命令（FR-609）需要 `&mut Connection`（store 的事务签名）；服务循环本就单线程
    // 顺序处理请求，不存在并发共享（ADR-002）。
    let conn = workspace::open_workspace_db(workspace, config)?;
    let actor = actor_with_all_capabilities("web-local");
    // 审批面（T257／FR-745）：内置 `shell = ask` → 配置 → 本地已存规则（后者优先）。
    // Web 四态按钮已落地，因此这里使用交互口径：破坏性工具默认询问（用户 2026-11-10
    // 决定“仅 shell 默认询问”）。已存规则读失败不得静默降级为“无规则”（那等于放宽
    // 权限），启动即失败。
    // 已存规则来自用户级授权清单（ADR-135），不是工作区库。
    let stored_rules = whcode_app::approval_rules::load_stored_rules(&conn)?;
    let approval_policy = serve_approval_policy(config, stored_rules)?;
    let approvals = Arc::new(ServeApprovals {
        policy: approval_policy,
        wait_ms: config.approval.wait_ms,
        answers: whcode_app::approval::InteractiveApprovals::new(),
    });

    let addr_text = bind_addr
        .unwrap_or(whcode_web::bind::DEFAULT_BIND)
        .to_string();
    let lan = whcode_web::bind::is_lan(&addr_text);
    let token = match token_file {
        Some(path) => {
            // 有界读取（NFR-215）：token 文件只应是短串，超限显式失败。
            let length = fs::metadata(path)
                .map_err(|err| {
                    WhError::new(
                        ErrorCode::IoError,
                        format!("读取 token 文件失败（{}）：{err}", path.display()),
                    )
                })?
                .len();
            if length > 64 * 1024 {
                return Err(WhError::invalid_state(format!(
                    "token 文件超过 64 KiB 上限（{}）：拒绝启动（ADR-023）",
                    path.display()
                )));
            }
            let raw = fs::read_to_string(path).map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("读取 token 文件失败（{}）：{err}", path.display()),
                )
            })?;
            let token = raw.trim().to_string();
            if token.is_empty() {
                return Err(WhError::invalid_state(format!(
                    "token 文件为空（{}）：拒绝启动（ADR-023）",
                    path.display()
                )));
            }
            Some(token)
        }
        None => None,
    };
    if lan && token.is_none() {
        return Err(WhError::invalid_state(
            "局域网监听必须提供 --token-file（ADR-023：认证仅在显式 token 下启用；\
             token 只从文件读取，不经命令行传递）",
        ));
    }
    let auth_enabled = token.is_some();

    // 入站档位（ADR-040 决策 3）：参数 > 设置 > 默认。`--tls` 为按次覆盖，不回写设置；
    // 未给参数时才读设置文件，因此 `--tls off` 不会被损坏的设置文件阻断。
    let now_ms = now_unix_ms();
    let cert_paths = CertPaths::for_workspace(workspace);
    let inbound = match tls_param {
        Some(value) => resolve_inbound_mode(Some(value), InboundMode::default())?,
        None => {
            let settings = load_settings(&cert_paths).map_err(|err| {
                WhError::new(
                    err.code,
                    format!(
                        "{}；证书库设置 {}（请修正该文件，或用 --tls off 显式回到明文 HTTP，\
                         ADR-040 决策 3）",
                        err.message,
                        cert_paths.settings().display()
                    ),
                )
            })?;
            resolve_inbound_mode(None, settings.inbound)?
        }
    };
    let sans = required_sans(bind_addr);
    let tls_config = prepare_tls(workspace, inbound, &sans, now_ms)?;
    let fingerprint = if tls_config.is_some() {
        match cert::status(&cert_paths, now_ms) {
            Ok(status) => status.inbound.sha256,
            Err(err) => {
                eprintln!("证书状态读取失败（不影响启动，指纹记为未取得）：{err}");
                None
            }
        }
    } else {
        None
    };

    let bind_config = BindConfig {
        addr: addr_text,
        auth_enabled,
        origin_check_enabled: auth_enabled,
    };
    let listener = bind(&bind_config)?;
    let addr = listener
        .local_addr()
        .map_err(|err| WhError::new(ErrorCode::IoError, format!("读取监听地址失败：{err}")))?;
    let origins = origin_allowlist(addr, tls_config.is_some());
    let scheme = if tls_config.is_some() {
        "https"
    } else {
        "http"
    };
    if lan {
        println!(
            "WHCode Web 服务：{scheme}://{addr}/（局域网 · 认证启用 · 入站 TLS {}；\
             Ctrl-C 退出；ADR-023／ADR-040）",
            inbound.as_str()
        );
    } else {
        println!(
            "WHCode Web 服务：{scheme}://{addr}/（仅回环 · 入站 TLS {}，Ctrl-C 退出；\
             FR-606：外网地址被 bind 门禁拒绝）",
            inbound.as_str()
        );
    }
    match (&tls_config, fingerprint.as_deref()) {
        (Some(_), Some(sha256)) => println!("入站证书指纹（SHA-256）：{sha256}"),
        (Some(_), None) => {
            println!("入站证书指纹（SHA-256）：未取得（证书状态读取失败，见上方错误）");
        }
        (None, _) => println!(
            "入站 TLS 已关闭（{}）：明文 HTTP，Origin 允许集为 http://（ADR-040 决策 3）",
            inbound.as_str()
        ),
    }
    println!(
        "证书设置页：{scheme}://{addr}/settings/certs（入站档位与证书变更需重启 serve --web 后生效）"
    );
    println!("工作区数据库：{}", db_path.display());
    let security = ServeSecurity {
        auth_enabled,
        token,
        origins,
        hosts: host_allowlist(addr),
        default_locale: config.effective_locale(),
        default_theme: config.effective_theme().as_str().to_string(),
        certs: Some(ServeCerts {
            paths: cert_paths,
            probe: LlmCertProbe,
            restart_required: AtomicBool::new(false),
            listen: Some(addr),
        }),
        // LLM 面（T167）：启动时解析剖面与出站信任（不做网络请求；无剖面即无请求）。
        // Arc：turn 工作线程（ADR-058）跨线程借用，ServeLlm 本体不随安全配置整体跨线程。
        llm: Arc::new(ServeLlm::from_env(workspace)?.with_subagents()),
        approvals,
        dedup: Mutex::new(api::CommandLedger::new()),
        steer: whcode_app::steer::shared(),
    };
    serve_loop(
        listener,
        Arc::new(Mutex::new(conn)),
        actor,
        security,
        tls_config,
        Some(workspace),
        None,
    )
}
