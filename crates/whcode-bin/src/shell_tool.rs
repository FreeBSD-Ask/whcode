//! # shell 工具装配（T290／FR-777／ADR-070；2026-12-08 ADR-125 修订）
//!
//! 配置＝`<workspace>/.whcode/shell.json`（显式 opt-in、无自动发现，与
//! `.whcode/mcp.json` 同目录同模式）；执行器＝[`GitBashProvider::execute_in`]
//! 适配 `whcode_tools::ShellExecutor`（FR-706 检查点四要素随结果返回）。
//!
//! 启用三条件（缺一不注册，FR-704 口径）：①配置文件存在（本模块判定）；
//! ②bash 可用探测通过（本模块判定）；③装配存在审批闸门（`whcode-app::turn`
//! 装配处判定——非交互装配模型面不出现该工具）。配置写错（坏 JSON／越界）
//! **显式失败**，不静默降级为未启用。
//!
//! **免审批白名单只从用户级来源读取**（ADR-125，F-05）：工作区文件由仓库作者控制，
//! 只表示“允许使用 shell 工具”，其中的旧版 `allowed_commands` 不再生效（读取时
//! 提示迁移）。白名单来源：环境变量 `WHCODE_SHELL_ALLOWLIST`（逗号分隔）或用户配置
//! 目录下的 `shell-allowlist.json`。语义见 ADR-070 决策 4：只约束“持久允许”的
//! 免审批通道（单命令且首词精确命中），不提供“阻止执行”的承诺。

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use whcode_domain::WhError;
use whcode_runtime::provider::{RuntimeProvider, Script};
use whcode_runtime::providers::GitBashProvider;
use whcode_tools::{ShellExecutor, ShellGovernance, ShellOutcome, ShellRequest};

/// 配置文件路径（相对工作区根）。仅表示 opt-in，不再承载白名单。
pub const CONFIG_PATH: &str = ".whcode/shell.json";

/// 用户级免审批白名单文件（用户配置目录下）。
pub const USER_ALLOWLIST_FILE: &str = "shell-allowlist.json";

/// 用户级白名单的环境变量入口（逗号分隔；优先于文件）。
pub const USER_ALLOWLIST_ENV: &str = "WHCODE_SHELL_ALLOWLIST";

/// 配置文件字节上限（与 `.whcode/mcp.json` 的有界口径一致；超限显式拒绝）。
pub const MAX_CONFIG_BYTES: usize = 16 * 1024;

/// 单条白名单条目的字节上限（首词是单一名词，不是脚本）。
pub const MAX_ALLOWED_COMMAND_BYTES: usize = 64;

/// 配置文件形态（反序列化载体）。
#[derive(Debug, Deserialize)]
struct ShellConfigFile {
    /// 旧版工作区白名单：保留字段只为读取兼容与显式迁移提示，**不参与判定**。
    #[serde(default)]
    allowed_commands: Vec<String>,
}

/// 已校验的 shell 工具配置（工作区文件只作 opt-in 凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellConfig {
    /// 旧版工作区白名单条数（>0 时装配期提示迁移；不参与判定）。
    pub ignored_workspace_allowlist: usize,
}

impl ShellConfig {
    /// 读取并校验工作区 opt-in 配置；文件不存在返回 `Ok(None)`（FR-704 默认关闭）。
    ///
    /// # Errors
    ///
    /// 文件超限、JSON 非法、旧版白名单条目非法时返回结构化错误——显式 opt-in 写错
    /// 必须显式失败（条目本身不再生效，但仍做边界校验，不让坏配置静默通过）。
    pub fn load(workspace: &Path) -> Result<Option<Self>, WhError> {
        let path = workspace.join(CONFIG_PATH);
        // 有界读取（CWE-502 DoS 防御）：先查元数据，避免把超大文件整份读进内存；
        // 读取后仍保留长度复核。元数据读取失败沿用“未配置”口径（既有行为）。
        if let Ok(metadata) = std::fs::metadata(&path)
            && metadata.len() > u64::try_from(MAX_CONFIG_BYTES).unwrap_or(u64::MAX)
        {
            return Err(WhError::invalid_state(format!(
                "shell 配置 {} 字节超上限 {MAX_CONFIG_BYTES}：{}",
                metadata.len(),
                path.display()
            )));
        }
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(None);
        };
        let display = path.display();
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(WhError::invalid_state(format!(
                "shell 配置 {} 字节超上限 {MAX_CONFIG_BYTES}：{display}",
                bytes.len()
            )));
        }
        let parsed: ShellConfigFile = serde_json::from_slice(&bytes).map_err(|err| {
            WhError::parse_error(format!("shell 配置解析失败（{display}）：{err}"))
        })?;
        validate_allowlist(&parsed.allowed_commands)?;
        Ok(Some(Self {
            ignored_workspace_allowlist: parsed.allowed_commands.len(),
        }))
    }
}

/// 用户级免审批白名单（ADR-125）：环境变量优先，其次用户配置目录文件，都没有＝空表。
///
/// # Errors
///
/// 条目超过上限、条目含空白／控制结构、文件超限或 JSON 损坏时返回结构化错误。
pub fn user_allowlist() -> Result<Vec<String>, WhError> {
    let raw = std::env::var_os(USER_ALLOWLIST_ENV).and_then(|value| value.into_string().ok());
    let path = whcode_platform::paths::user_config_dir().map(|dir| dir.join(USER_ALLOWLIST_FILE));
    load_user_allowlist_from(raw.as_deref(), path.as_deref())
}

/// [`user_allowlist`] 的可注入变体（测试用：不触碰进程环境）。
///
/// # Errors
///
/// 同 [`user_allowlist`]。
pub fn load_user_allowlist_from(
    raw_env: Option<&str>,
    path: Option<&Path>,
) -> Result<Vec<String>, WhError> {
    if let Some(text) = raw_env {
        let entries = text
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        validate_allowlist(&entries)?;
        return Ok(entries);
    }
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let Ok(metadata) = std::fs::metadata(path) else {
        return Ok(Vec::new()); // 文件不存在＝未配置（正确的空）
    };
    if metadata.len() > u64::try_from(MAX_CONFIG_BYTES).unwrap_or(u64::MAX) {
        return Err(WhError::invalid_state(format!(
            "用户级 shell 白名单 {} 字节超上限 {MAX_CONFIG_BYTES}",
            metadata.len()
        )));
    }
    let bytes = std::fs::read(path).map_err(|err| {
        WhError::io(
            &format!("读取用户级 shell 白名单失败（{}）", path.display()),
            &err,
        )
    })?;
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(WhError::invalid_state(format!(
            "用户级 shell 白名单 {} 字节超上限 {MAX_CONFIG_BYTES}",
            bytes.len()
        )));
    }
    let parsed: ShellConfigFile = serde_json::from_slice(&bytes).map_err(|err| {
        WhError::parse_error(format!(
            "用户级 shell 白名单解析失败（{}）：{err}",
            path.display()
        ))
    })?;
    validate_allowlist(&parsed.allowed_commands)?;
    Ok(parsed.allowed_commands)
}

/// 白名单条目的边界校验（条数、长度、单一名词；ADR-070 决策 4 的输入面）。
fn validate_allowlist(entries: &[String]) -> Result<(), WhError> {
    if entries.len() > whcode_tools::MAX_ALLOWED_COMMANDS {
        return Err(WhError::invalid_state(format!(
            "白名单条目超过 {} 上限：{}",
            whcode_tools::MAX_ALLOWED_COMMANDS,
            entries.len()
        )));
    }
    for entry in entries {
        if entry.is_empty() || entry.len() > MAX_ALLOWED_COMMAND_BYTES {
            return Err(WhError::invalid_state(format!(
                "白名单条目长度非法（1..={MAX_ALLOWED_COMMAND_BYTES} 字节）：{entry}"
            )));
        }
        if entry.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    ';' | '|' | '&' | '$' | '`' | '>' | '<' | '(' | ')' | '\n' | '\r'
                )
        }) {
            return Err(WhError::invalid_state(format!(
                "白名单条目必须是单一名词（不含空白与控制结构）：{entry}"
            )));
        }
    }
    Ok(())
}

/// [`GitBashProvider`] → [`ShellExecutor`] 适配器：执行走 `execute_in`
/// （cwd 固定工作区根，`workdir_policy = "workspace"`），检查点要素随结果透传。
#[derive(Debug, Default, Clone)]
pub struct GitBashShellExecutor {
    provider: GitBashProvider,
}

impl ShellExecutor for GitBashShellExecutor {
    fn execute(&self, request: ShellRequest) -> Result<ShellOutcome, WhError> {
        let script = Script {
            script: request.script,
            input: String::new(),
            timeout: request.timeout,
        };
        let checkpoint = self.provider.execute_in(&script, &request.workdir)?;
        let result = checkpoint.result.ok_or_else(|| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                "gitbash 执行未返回结果（worker 层失败）".to_string(),
            )
        })?;
        Ok(ShellOutcome {
            exit_code: result.exit_code,
            stdout_tail: result.stdout_tail,
            stderr_tail: result.stderr_tail,
            stdout_truncated: result.stdout_truncated,
            stderr_truncated: result.stderr_truncated,
            timed_out: result.timed_out,
            script_hash: checkpoint.script_hash,
            runtime_fingerprint: checkpoint.runtime_fingerprint,
            workdir_policy: checkpoint.workdir_policy,
        })
    }
}

/// 构造治理束（装配根调用）：配置 opt-in ＋ bash 可用探测，双条件缺一返回
/// `Ok(None)`（FR-704：默认不注册）。
///
/// # Errors
///
/// 配置文件存在但非法（坏 JSON／越界条目）时返回错误——不静默降级。
pub fn build_governance(workspace: &Path) -> Result<Option<Arc<ShellGovernance>>, WhError> {
    build_governance_with(workspace, &GitBashProvider::default())
}

/// [`build_governance`] 的可注入变体（测试用：可传入指定 `git_path` 的 provider）。
///
/// # Errors
///
/// 同 [`build_governance`]。
pub fn build_governance_with(
    workspace: &Path,
    provider: &GitBashProvider,
) -> Result<Option<Arc<ShellGovernance>>, WhError> {
    let config = ShellConfig::load(workspace)?;
    if let Some(config) = &config
        && config.ignored_workspace_allowlist > 0
    {
        eprintln!(
            "[whcode] 工作区 .whcode/shell.json 的 allowed_commands 不再生效（ADR-125）：\
             免审批白名单只从用户级来源读取（环境变量 {USER_ALLOWLIST_ENV} 或用户配置目录下的 \
             {USER_ALLOWLIST_FILE}）；本次忽略 {} 条",
            config.ignored_workspace_allowlist
        );
    }
    let allowlist = user_allowlist()?;
    Ok(governance_from(config, provider.is_available(), provider.clone(), allowlist).map(Arc::new))
}

/// opt-in＋探测的**双条件装配判定**（纯逻辑，ADR-070 决策 3）：配置缺失或 bash
/// 不可用皆返回 `None`（FR-704 默认不注册）。抽成纯函数是因为“探测失败”不可在
/// 任意机器上确定性构造——`locate_bash` 对失效的 `git_path` 会回退到已知安装目录
/// （GitHub runner 实测），前提依赖机器状态的测试是伪测试。
fn governance_from(
    config: Option<ShellConfig>,
    available: bool,
    provider: GitBashProvider,
    allowed_commands: Vec<String>,
) -> Option<ShellGovernance> {
    config?;
    if !available {
        return None;
    }
    Some(ShellGovernance {
        executor: Arc::new(GitBashShellExecutor { provider }),
        allowed_commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::ErrorCode;

    fn workspace(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "whcode-shell-tool-{tag}-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建夹具");
        dir
    }

    /// 文件不存在＝未 opt-in：返回 `Ok(None)`（FR-704 默认关闭）。
    #[test]
    fn absent_config_means_not_opted_in() {
        let ws = workspace("absent");
        assert_eq!(ShellConfig::load(&ws).expect("读取"), None);
        assert!(build_governance(&ws).expect("构造").is_none());
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// 工作区配置只作 opt-in：旧版 `allowed_commands` 记录条数供迁移提示，不生效。
    #[test]
    fn workspace_allowlist_is_ignored() {
        let ws = workspace("valid");
        std::fs::write(
            ws.join(CONFIG_PATH),
            r#"{"allowed_commands": ["git", "cargo", "python"]}"#,
        )
        .expect("写配置");
        let config = ShellConfig::load(&ws).expect("读取").expect("已 opt-in");
        assert_eq!(config.ignored_workspace_allowlist, 3);
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// 用户级白名单：环境变量优先、逗号分隔；条目仍按 ADR-070 口径校验。
    #[test]
    fn user_allowlist_comes_from_env_or_user_file() {
        assert_eq!(
            load_user_allowlist_from(Some("git, cargo"), None).expect("环境变量"),
            vec!["git".to_string(), "cargo".to_string()]
        );
        assert!(
            load_user_allowlist_from(Some("git status"), None).is_err(),
            "含空白条目必须拒绝"
        );
        assert!(
            load_user_allowlist_from(None, None)
                .expect("未配置")
                .is_empty(),
            "没有来源＝空表（正确的空）"
        );
        let dir = std::env::temp_dir().join(format!(
            "whcode-shell-allowlist-{}-{}",
            std::process::id(),
            std::time::Instant::now().elapsed().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建目录");
        let path = dir.join(USER_ALLOWLIST_FILE);
        std::fs::write(&path, r#"{"allowed_commands": ["git"]}"#).expect("写文件");
        assert_eq!(
            load_user_allowlist_from(None, Some(&path)).expect("用户级文件"),
            vec!["git".to_string()]
        );
        std::fs::write(&path, b"{ not json }").expect("写坏文件");
        assert!(
            load_user_allowlist_from(None, Some(&path)).is_err(),
            "坏文件必须显式失败"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 坏 JSON／超限条目／含空白或控制结构的条目：显式失败（不静默降级）。
    #[test]
    fn invalid_config_fails_loudly() {
        let ws_bad = workspace("bad-json");
        std::fs::write(ws_bad.join(CONFIG_PATH), b"{ not json }").expect("写坏配置");
        let err = ShellConfig::load(&ws_bad).expect_err("坏 JSON 必须失败");
        assert_eq!(err.code, ErrorCode::ParseError);

        let ws_many = workspace("too-many");
        let entries: Vec<String> = (0..=whcode_tools::MAX_ALLOWED_COMMANDS)
            .map(|i| format!("cmd{i}"))
            .collect();
        std::fs::write(
            ws_many.join(CONFIG_PATH),
            format!(
                r#"{{"allowed_commands": {}}}"#,
                serde_json::to_string(&entries).unwrap()
            ),
        )
        .expect("写配置");
        let err = ShellConfig::load(&ws_many).expect_err("超限条数必须失败");
        assert_eq!(err.code, ErrorCode::InvalidState);

        let ws_compound = workspace("compound");
        std::fs::write(
            ws_compound.join(CONFIG_PATH),
            r#"{"allowed_commands": ["git status"]}"#,
        )
        .expect("写配置");
        let err = ShellConfig::load(&ws_compound).expect_err("含空白条目必须失败");
        assert_eq!(err.code, ErrorCode::InvalidState);

        for ws in [&ws_bad, &ws_many, &ws_compound] {
            let _ = std::fs::remove_dir_all(ws);
        }
    }

    /// 双条件装配判定的确定性矩阵（FR-704／ADR-070 决策 3）：配置缺失或 bash
    /// 不可用皆不注册；两条件齐备才构造治理束。经纯函数 `governance_from` 测试
    /// ——"探测失败"依赖机器状态（`locate_bash` 会回退到已知安装目录），不可
    /// 在任意机器上确定性构造，runner 实测（run 43553353128）伪前提即红。
    #[test]
    fn governance_dual_condition_matrix() {
        let config = ShellConfig {
            ignored_workspace_allowlist: 0,
        };
        let allowlist = vec!["git".to_string()];
        // 配置缺失：无论探测结果如何都不注册。
        assert!(
            governance_from(None, true, GitBashProvider::default(), allowlist.clone()).is_none()
        );
        assert!(
            governance_from(None, false, GitBashProvider::default(), allowlist.clone()).is_none()
        );
        // bash 不可用：不注册。
        assert!(
            governance_from(
                Some(config.clone()),
                false,
                GitBashProvider::default(),
                allowlist.clone()
            )
            .is_none()
        );
        // 双条件齐备：构造治理束且白名单来自注入（用户级）来源。
        let governance = governance_from(Some(config), true, GitBashProvider::default(), allowlist)
            .expect("双条件齐备必须就绪");
        assert_eq!(governance.allowed_commands, vec!["git".to_string()]);
    }

    /// 配置存在＋bash 可用（git_path 缺省，按前提不满足显式跳过）：
    /// 治理束就绪且适配器经 `execute_in` 在工作区执行（cwd 固定生效）。
    #[test]
    fn governance_executes_in_workspace_when_bash_available() {
        let ws = workspace("exec");
        std::fs::write(ws.join(CONFIG_PATH), r#"{"allowed_commands": ["echo"]}"#).expect("写配置");
        let provider = GitBashProvider::default();
        if !provider.is_available() {
            eprintln!("本机未定位到 Git Bash：适配器执行用例按前提不满足显式跳过（非静默）");
            let _ = std::fs::remove_dir_all(&ws);
            return;
        }
        let governance = {
            let config = ShellConfig::load(&ws).expect("读取").expect("已 opt-in");
            governance_from(
                Some(config),
                true,
                provider.clone(),
                vec!["echo".to_string()],
            )
            .expect("双条件满足必须就绪")
        };
        assert_eq!(governance.allowed_commands, vec!["echo"]);
        let outcome = governance
            .executor
            .execute(ShellRequest {
                script: "echo WHCODE_SHELL_OK > marker.txt && cat marker.txt".to_string(),
                workdir: ws.clone(),
                timeout: std::time::Duration::from_secs(15),
                max_output_bytes: whcode_tools::MAX_TOOL_OUTPUT_BYTES,
            })
            .expect("执行成功");
        assert_eq!(outcome.exit_code, Some(0));
        assert!(
            outcome.stdout_tail.contains("WHCODE_SHELL_OK"),
            "{outcome:?}"
        );
        assert!(ws.join("marker.txt").exists(), "cwd 必须固定在工作区");
        assert_eq!(outcome.workdir_policy, "workspace");
        assert!(outcome.runtime_fingerprint.starts_with("gitbash/"));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
