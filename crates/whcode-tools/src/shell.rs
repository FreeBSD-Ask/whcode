//! # shell 工具（T290／FR-777／ADR-070：模型可执行命令）
//!
//! 工具本体与执行器抽象在本 crate；真正的进程执行由装配根注入
//! [`ShellExecutor`] 实现（本 crate 不依赖 `whcode-runtime`，分层不变）。
//! 治理三层全部复用既有基建：
//!
//! 1. **审批**：`SideEffectScope::ProcessSpawn` ＋ 交互装配的 per-tool `Ask` 种子
//!    （人看到完整命令文本再决定）；"持久允许"只对白名单命中的单命令生效
//!    （降级逻辑在 `whcode-app` 审批层，本 crate 只提供匹配纯函数）。
//! 2. **白名单**：bash 图灵完备，任意脚本的命令白名单不可判定（`;`／`&&`／`$()`
//!    可绕过首词匹配）——因此白名单**只约束免审批通道**：单命令（无控制结构）
//!    且首词命中才可能免审批，其余一切脚本每次都必须询问（ADR-070 决策 4）。
//! 3. **资源界**：超时（缺省 30 s、上限 600 s）、请求体积上限、输出尾部截断，
//!    全部由执行器实现承担（装配根适配 `whcode-runtime` 的受控执行）。
//!
//! 威胁模型（模型诱导执行／PATH 劫持／凭据外泄等 T1—T10 与残余风险）见
//! `docs/adr/ADR-070-shell-tool-threat-model.md`。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use whcode_domain::{ErrorCode, WhError};

use crate::registry::{
    DEFAULT_TOOL_TIMEOUT_MS, MAX_TOOL_TIMEOUT_MS, ParamType, SideEffectScope, Tool, ToolDescriptor,
    ToolOutput, ToolParameter, bound_output, validate_arguments,
};

/// 工具稳定名（审批 per-tool 种子与配置均引用此名）。
pub const SHELL_TOOL: &str = "shell";

/// 后台任务输出查询工具的稳定名（FR-814／T443）。
pub const TASK_OUTPUT_TOOL: &str = "task_output";

/// 后台任务停止工具的稳定名（FR-814／T443）。
pub const TASK_STOP_TOOL: &str = "task_stop";

/// 单次任务尾读上限（字节；上游同为 8 KiB 尾窗）。
pub const MAX_TASK_TAIL_BYTES: usize = 8192;

/// 脚本文本上限（64 KiB）：bash 脚本远小于此即不可维护，超限显式拒绝。
pub const SHELL_MAX_SCRIPT_BYTES: usize = 64 * 1024;

/// 白名单条目上限（条数）：显式 opt-in 的免审批清单必须保持可读可审计。
pub const MAX_ALLOWED_COMMANDS: usize = 32;

/// 执行请求（由工具构造，执行器实现消费）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellRequest {
    /// 脚本文本（argv 直传 `bash -c`，不经二次 shell 拼接）。
    pub script: String,
    /// 工作目录（工作区根；cwd 是锚点不是监狱，见 ADR-070 威胁模型 T6）。
    pub workdir: PathBuf,
    /// 超时（到期由执行器终止进程树）。
    pub timeout: Duration,
    /// 单流输出上限（字节；超出截断并标记，R-05）。
    pub max_output_bytes: usize,
}

/// 执行结果（退出码、有界输出尾部、显式标记与 FR-706 检查点要素）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutcome {
    /// 退出码（超时终止时为 `None`——超时路径在工具层映射 `ToolTimeout` 错误）。
    pub exit_code: Option<i32>,
    /// stdout 尾部（已截断至上限）。
    pub stdout_tail: String,
    /// stderr 尾部（已截断至上限）。
    pub stderr_tail: String,
    /// stdout 是否发生截断（R-05：截断必须显式标记）。
    pub stdout_truncated: bool,
    /// stderr 是否发生截断。
    pub stderr_truncated: bool,
    /// 是否超时被终止（由执行器杀树；工具层据此映射 `ToolTimeout`）。
    pub timed_out: bool,
    /// 终止进程树失败的原因（`None` = 未尝试或成功）；失败时不得声称“已回收”。
    pub terminate_error: Option<String>,
    /// 输出读取线程是否在宽限后仍未退出（管道被孙进程持有）。
    pub readers_detached: bool,
    /// 脚本哈希（FR-706 检查点：可复核"执行过什么"）。
    pub script_hash: String,
    /// 运行时指纹（FR-706 检查点：`gitbash/<bash 版本摘要>`）。
    pub runtime_fingerprint: String,
    /// 工作目录策略（FR-706 检查点：shell 工具恒为 `workspace`）。
    pub workdir_policy: String,
}

/// 后台任务状态（终态单向：`running` → `exited`／`stopped`／`failed`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    /// 运行中。
    Running,
    /// 正常退出（带退出码）。
    Exited,
    /// 被显式停止（进程树已回收）。
    Stopped,
    /// 启动或读取失败。
    Failed,
}

impl TaskStatus {
    /// 稳定名（事件与工具输出共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }

    /// 是否终态（终态快照保留，供停止后查询）。
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// 后台任务快照（有界；**不含命令行全文**，避免把脚本内容带进事件与日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSnapshot {
    /// 任务稳定 id（装配根分配，进程内唯一）。
    pub task_id: String,
    /// 当前状态。
    pub status: TaskStatus,
    /// 退出码（仅 `exited`／`failed` 可能有值）。
    pub exit_code: Option<i32>,
    /// 输出尾部（≤ 查询上限；stdout 与 stderr 合并或分列由执行器决定）。
    pub output_tail: String,
    /// 输出尾部是否被截断。
    pub truncated: bool,
    /// 启动时刻（Unix 毫秒）。
    pub started_ms: u64,
    /// 结束时刻（Unix 毫秒；运行中为 `None`）。
    pub finished_ms: Option<u64>,
}

/// 执行器抽象：装配根提供实现（`whcode-bin` 适配 `GitBashProvider::execute_in`）。
pub trait ShellExecutor: Send + Sync {
    /// 执行一段脚本。实现必须：受控子进程（超时杀树）、有界输出、最小环境、
    /// 凭据剥离、进程组与窗口抑制——即 `whcode-runtime::worker` 的治理口径。
    ///
    /// # Errors
    ///
    /// bash 不可用、启动失败或执行器内部错误时返回归一化错误；脚本超时**不**在此
    /// 报错（返回 `timed_out = true` 的结果，由工具层映射 `ToolTimeout`）。
    fn execute(&self, request: ShellRequest) -> Result<ShellOutcome, WhError>;

    /// 是否支持后台任务（决定 `task_output`／`task_stop` 是否注册）；
    /// 默认不支持，未实现的执行器显式失败而不是静默丢任务。
    fn supports_background(&self) -> bool {
        false
    }

    /// 启动后台任务并返回运行中的快照。
    ///
    /// # Errors
    ///
    /// 执行器不支持后台任务、并发上限已满（`backpressure`）或启动失败时返回错误。
    fn spawn_background(&self, _request: ShellRequest) -> Result<TaskSnapshot, WhError> {
        Err(background_unsupported())
    }

    /// 读取任务快照（有界尾读；`max_bytes` 由调用方钳制）。
    ///
    /// # Errors
    ///
    /// 执行器不支持、任务 id 未知或读取失败时返回错误。
    fn task_output(&self, task_id: &str, max_bytes: usize) -> Result<TaskSnapshot, WhError> {
        let _ = (task_id, max_bytes);
        Err(background_unsupported())
    }

    /// 停止任务并返回终态快照（幂等：终态后重复调用返回同一终态）。
    ///
    /// # Errors
    ///
    /// 执行器不支持、任务 id 未知或终止失败时返回错误。
    fn task_stop(&self, task_id: &str) -> Result<TaskSnapshot, WhError> {
        let _ = task_id;
        Err(background_unsupported())
    }

    /// 列出全部任务快照（运行中在前，其后按 id；每项尾部有界）。
    ///
    /// 供前端任务视图使用（不经模型工具暴露）；默认不支持。
    ///
    /// # Errors
    ///
    /// 执行器不支持或读取失败时返回错误。
    fn task_list(&self) -> Result<Vec<TaskSnapshot>, WhError> {
        Err(background_unsupported())
    }
}

fn background_unsupported() -> WhError {
    WhError::new(
        ErrorCode::RuntimeUnavailable,
        "该执行器不支持后台任务（shell 后台执行未接线）".to_string(),
    )
}

/// shell 工具的治理束（装配根构造）：执行器 ＋ 免审批白名单。
pub struct ShellGovernance {
    /// 注入的执行器。
    pub executor: Arc<dyn ShellExecutor>,
    /// 免审批白名单（首词精确匹配；默认空＝一切脚本每次询问）。
    pub allowed_commands: Vec<String>,
}

impl std::fmt::Debug for ShellGovernance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellGovernance")
            .field("executor", &"<dyn ShellExecutor>")
            .field("allowed_commands", &self.allowed_commands)
            .finish()
    }
}

impl ShellGovernance {
    /// 判定本次调用参数是否命中免审批白名单（供审批层降级规则使用）。
    #[must_use]
    pub fn allows(&self, arguments: &Value) -> bool {
        arguments
            .get("script")
            .and_then(Value::as_str)
            .is_some_and(|script| whitelist_allows(&self.allowed_commands, script))
    }
}

/// 白名单匹配（ADR-070 决策 4）：仅当脚本是**单命令**（不含任何 shell 控制结构）
/// 且首词精确命中白名单时返回 `true`。复合脚本恒为 `false`——首词匹配对图灵完备
/// 的脚本不可判定，白名单不提供"阻止执行"的承诺（那是审批与沙箱的职责）。
#[must_use]
pub fn whitelist_allows(allowed: &[String], script: &str) -> bool {
    let Some(first) = single_command_first_word(script) else {
        return false;
    };
    if !allowed.iter().any(|entry| entry == first) {
        return false;
    }
    !launches_nested_program(script, first)
}

/// 首词命中白名单也不足以免审批：部分程序可用参数启动任意子程序
/// （`git -c core.pager=calc.exe log`、`bash -c …`、`python -c …`）。
///
/// 按程序族拒绝“程序启动选项”；包装类命令（`env`／`xargs`／`timeout` 等）
/// 只要带参数就视为启动子程序。这是对 ADR-070 决策 4 的收窄：白名单只对
/// “不借参数启动他者”的单命令生效（2026-12-20 安全审计）。
fn launches_nested_program(script: &str, program: &str) -> bool {
    let tokens: Vec<&str> = script.split_whitespace().skip(1).collect();
    match program {
        "git" => tokens.iter().any(|token| {
            token.starts_with("--config-env")
                || token.starts_with("--exec-path")
                || token.starts_with("--upload-pack")
                || token.starts_with("--receive-pack")
                || *token == "-p"
                || *token == "--pager"
                || (*token != "--" && token.starts_with("-c"))
        }),
        "bash" | "sh" | "zsh" | "dash" | "ksh" => tokens
            .iter()
            .any(|token| *token != "--" && token.starts_with('-') && token.contains('c')),
        "python" | "python3" | "py" => tokens
            .iter()
            .any(|token| *token == "-c" || *token == "-m" || token.starts_with("-c")),
        "perl" => tokens.contains(&"-e") || tokens.contains(&"-E"),
        "ruby" => tokens.contains(&"-e"),
        "node" | "nodejs" => tokens.iter().any(|token| {
            matches!(
                *token,
                "-e" | "--eval" | "-p" | "--print" | "-r" | "--require"
            )
        }),
        "env" | "xargs" | "nohup" | "timeout" | "stdbuf" | "setsid" | "nice" | "ionice"
        | "chrt" | "command" => !tokens.is_empty(),
        _ => false,
    }
}

/// 提取"单命令"的首词；含控制结构（`;`、管道、重定向、命令替换、括号、换行）时
/// 返回 `None`——这些字符使"首词"失去命令身份意义。
fn single_command_first_word(script: &str) -> Option<&str> {
    if script.chars().any(|c| {
        matches!(
            c,
            ';' | '|' | '&' | '$' | '`' | '\n' | '\r' | '>' | '<' | '(' | ')'
        )
    }) {
        return None;
    }
    let trimmed = script.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.split_whitespace().next()
}

/// shell 工具（bash 脚本执行；治理束注入）。
#[derive(Debug)]
pub struct Shell {
    governance: Arc<ShellGovernance>,
}

impl Shell {
    /// 由治理束构造（装配根调用；`whcode-app` 经 `registry_with_shell` 注册）。
    #[must_use]
    pub fn new(governance: Arc<ShellGovernance>) -> Self {
        Self { governance }
    }

    /// 解析并钳制超时参数：缺省 [`DEFAULT_TOOL_TIMEOUT_MS`]，上限
    /// [`MAX_TOOL_TIMEOUT_MS`]（越界收口不拒绝）。
    fn timeout_from(arguments: &Value) -> Result<Duration, WhError> {
        let requested = match arguments.get("timeout_ms") {
            None | Some(Value::Null) => DEFAULT_TOOL_TIMEOUT_MS,
            Some(value) => value.as_u64().ok_or_else(|| {
                WhError::invalid_state("参数 timeout_ms 必须为非负整数（毫秒）".to_string())
            })?,
        };
        Ok(Duration::from_millis(requested.min(MAX_TOOL_TIMEOUT_MS)))
    }

    fn run(
        &self,
        workspace: &std::path::Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let script = arguments
            .get("script")
            .and_then(Value::as_str)
            .ok_or_else(|| WhError::invalid_state("参数 script 必须为字符串".to_string()))?;
        if script.len() > SHELL_MAX_SCRIPT_BYTES {
            return Err(WhError::invalid_state(format!(
                "脚本体量 {len} 字节超上限 {SHELL_MAX_SCRIPT_BYTES}（R-05 有界：拒绝而非截断）",
                len = script.len()
            )));
        }
        let timeout = Self::timeout_from(arguments)?;
        // 后台模式（FR-814／T443）：立即返回任务 id，turn 不再等待；输出经
        // task_output 有界尾读，task_stop 停止（会话关闭时由注册表统一回收）。
        // 后台任务不受本 turn 的 deadline 约束（它按设计要活过 turn），只受自身超时上限约束。
        if arguments
            .get("run_in_background")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let snapshot = self.governance.executor.spawn_background(ShellRequest {
                script: script.to_string(),
                workdir: workspace.to_path_buf(),
                timeout,
                max_output_bytes: crate::MAX_TOOL_OUTPUT_BYTES,
            })?;
            return Ok(ToolOutput::text(
                format!(
                    "后台任务已启动：{id}\n状态：{status}\n用 {TASK_OUTPUT_TOOL} 查询输出，\
                     {TASK_STOP_TOOL} 停止；会话关闭时自动回收。",
                    id = snapshot.task_id,
                    status = snapshot.status.as_str(),
                ),
                false,
            ));
        }
        // deadline（T267/FR-757）与脚本超时取较小者：到期由执行器杀树并映射
        // `ToolTimeout`（"停止等待并标记"成为可判定事实）。
        let timeout = match deadline {
            None => timeout,
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(WhError::new(
                        ErrorCode::ToolTimeout,
                        "脚本执行截止时间已过（未启动子进程）".to_string(),
                    ));
                }
                timeout.min(remaining)
            }
        };
        let request = ShellRequest {
            script: script.to_string(),
            workdir: workspace.to_path_buf(),
            timeout,
            max_output_bytes: crate::MAX_TOOL_OUTPUT_BYTES,
        };
        let outcome = self.governance.executor.execute(request)?;
        if outcome.timed_out {
            let tree = match &outcome.terminate_error {
                Some(err) => format!("进程树回收失败：{err}"),
                None => "进程树已回收".to_string(),
            };
            let readers = if outcome.readers_detached {
                "；输出读取线程未在宽限内退出（管道被孙进程持有）"
            } else {
                ""
            };
            return Err(WhError::new(
                ErrorCode::ToolTimeout,
                format!(
                    "脚本超时被终止（{tree}{readers}）；stderr 尾部：{}",
                    outcome.stderr_tail
                ),
            ));
        }
        let exit = outcome
            .exit_code
            .map_or_else(|| "无（被终止）".to_string(), |code| code.to_string());
        let content = format!(
            "退出码：{exit}\n脚本哈希：{hash}\n运行时：{fp}（workdir_policy={policy}）\n\
             [stdout{stdout_mark}]\n{stdout}\n[stderr{stderr_mark}]\n{stderr}",
            hash = outcome.script_hash,
            fp = outcome.runtime_fingerprint,
            policy = outcome.workdir_policy,
            stdout_mark = if outcome.stdout_truncated {
                "（已截断）"
            } else {
                ""
            },
            stdout = outcome.stdout_tail,
            stderr_mark = if outcome.stderr_truncated {
                "（已截断）"
            } else {
                ""
            },
            stderr = outcome.stderr_tail,
        );
        // 截断标记取并集：worker 层流截断（R-05）或正文超 64 KiB 上限（bound_output）。
        let bounded = bound_output(content);
        Ok(ToolOutput::text(
            bounded.content,
            bounded.truncated || outcome.stdout_truncated || outcome.stderr_truncated,
        ))
    }
}

impl Shell {
    /// 目录投影用的静态描述（不依赖治理束与执行器；shell 描述恒同）。
    #[must_use]
    pub fn descriptor_meta() -> ToolDescriptor {
        ToolDescriptor {
            name: SHELL_TOOL,
            description: "在工作区根目录以 bash 执行一段脚本文本；每次调用须经审批（持久允许\
              仅对白名单命中的单命令生效），超时与输出有界；脚本副作用不进前像恢复\
              （ADR-068 决策 7）",
            parameters: vec![
                ToolParameter {
                    name: "script",
                    kind: ParamType::String,
                    required: true,
                    description: "完整 bash 脚本文本（argv 直传 `bash -c`，不经二次拼接）",
                },
                ToolParameter {
                    name: "timeout_ms",
                    kind: ParamType::Integer,
                    required: false,
                    description: "超时毫秒；缺省 30000，上限 600000",
                },
                ToolParameter {
                    name: "run_in_background",
                    kind: ParamType::Boolean,
                    required: false,
                    description: "为 true 时立即返回后台任务 id（用 task_output 查询、\
                                  task_stop 停止），不等待命令结束",
                },
            ],
            side_effect_scope: SideEffectScope::ProcessSpawn,
            timeout_ms: Some(MAX_TOOL_TIMEOUT_MS),
            output_schema: None,
        }
    }
}

impl Tool for Shell {
    fn descriptor(&self) -> ToolDescriptor {
        Self::descriptor_meta()
    }

    fn execute(
        &self,
        workspace: &std::path::Path,
        arguments: &Value,
    ) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, None)
    }

    fn execute_with_deadline(
        &self,
        workspace: &std::path::Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, deadline)
    }
}

/// 单次尾读上限：缺省 [`MAX_TASK_TAIL_BYTES`]，显式值必须 >0 且被钳到上限
/// （有界读取，不接受用户放大）。
fn tail_limit(arguments: &Value) -> Result<usize, WhError> {
    match arguments.get("max_bytes") {
        None | Some(Value::Null) => Ok(MAX_TASK_TAIL_BYTES),
        Some(value) => {
            let requested = value.as_u64().ok_or_else(|| {
                WhError::invalid_state("参数 max_bytes 必须为非负整数（字节）".to_string())
            })?;
            if requested == 0 {
                return Err(WhError::invalid_state(
                    "参数 max_bytes 必须大于 0".to_string(),
                ));
            }
            Ok(usize::try_from(requested)
                .unwrap_or(MAX_TASK_TAIL_BYTES)
                .min(MAX_TASK_TAIL_BYTES))
        }
    }
}

/// 任务快照的可读文本（状态／退出码／有界尾部；不含命令行全文）。
fn render_task_snapshot(snapshot: &TaskSnapshot) -> String {
    let exit = snapshot
        .exit_code
        .map(|code| format!("（退出码 {code}）"))
        .unwrap_or_default();
    format!(
        "任务：{id}\n状态：{status}{exit}\n[输出尾部{mark}]\n{tail}",
        id = snapshot.task_id,
        status = snapshot.status.as_str(),
        mark = if snapshot.truncated {
            "（已截断）"
        } else {
            ""
        },
        tail = snapshot.output_tail,
    )
}

/// 后台任务输出查询工具（FR-814／T443）：只读有界尾读。
#[derive(Debug)]
pub struct TaskOutput {
    governance: Arc<ShellGovernance>,
}

impl TaskOutput {
    /// 由治理束构造（装配根在后台能力可用时注册）。
    #[must_use]
    pub fn new(governance: Arc<ShellGovernance>) -> Self {
        Self { governance }
    }

    /// 目录投影用的静态描述（不依赖治理束）。
    #[must_use]
    pub fn descriptor_meta() -> ToolDescriptor {
        ToolDescriptor {
            name: TASK_OUTPUT_TOOL,
            description: "查询后台 shell 任务的输出尾部与状态（有界 8 KiB；不含命令行全文）",
            parameters: vec![
                ToolParameter {
                    name: "task_id",
                    kind: ParamType::String,
                    required: true,
                    description: "后台任务 id（shell 的 run_in_background 返回）",
                },
                ToolParameter {
                    name: "max_bytes",
                    kind: ParamType::Integer,
                    required: false,
                    description: "尾读上限字节；缺省并最多 8192",
                },
            ],
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: Some(DEFAULT_TOOL_TIMEOUT_MS),
            output_schema: None,
        }
    }
}

impl Tool for TaskOutput {
    fn descriptor(&self) -> ToolDescriptor {
        Self::descriptor_meta()
    }

    fn execute(
        &self,
        _workspace: &std::path::Path,
        arguments: &Value,
    ) -> Result<ToolOutput, WhError> {
        validate_arguments(&self.descriptor(), arguments)?;
        let task_id = arguments
            .get("task_id")
            .and_then(Value::as_str)
            .ok_or_else(|| WhError::invalid_state("参数 task_id 必须为字符串".to_string()))?;
        let snapshot = self
            .governance
            .executor
            .task_output(task_id, tail_limit(arguments)?)?;
        let truncated = snapshot.truncated;
        Ok(ToolOutput::text(render_task_snapshot(&snapshot), truncated))
    }
}

/// 后台任务停止工具（FR-814／T443）：幂等，终态后返回终态快照。
#[derive(Debug)]
pub struct TaskStop {
    governance: Arc<ShellGovernance>,
}

impl TaskStop {
    /// 由治理束构造（装配根在后台能力可用时注册）。
    #[must_use]
    pub fn new(governance: Arc<ShellGovernance>) -> Self {
        Self { governance }
    }

    /// 目录投影用的静态描述（不依赖治理束）。
    #[must_use]
    pub fn descriptor_meta() -> ToolDescriptor {
        ToolDescriptor {
            name: TASK_STOP_TOOL,
            description: "停止后台 shell 任务并回收其进程树（幂等；终态后返回终态快照）",
            parameters: vec![ToolParameter {
                name: "task_id",
                kind: ParamType::String,
                required: true,
                description: "后台任务 id（shell 的 run_in_background 返回）",
            }],
            side_effect_scope: SideEffectScope::ProcessSpawn,
            timeout_ms: Some(DEFAULT_TOOL_TIMEOUT_MS),
            output_schema: None,
        }
    }
}

impl Tool for TaskStop {
    fn descriptor(&self) -> ToolDescriptor {
        Self::descriptor_meta()
    }

    fn execute(
        &self,
        _workspace: &std::path::Path,
        arguments: &Value,
    ) -> Result<ToolOutput, WhError> {
        validate_arguments(&self.descriptor(), arguments)?;
        let task_id = arguments
            .get("task_id")
            .and_then(Value::as_str)
            .ok_or_else(|| WhError::invalid_state("参数 task_id 必须为字符串".to_string()))?;
        let snapshot = self.governance.executor.task_stop(task_id)?;
        let truncated = snapshot.truncated;
        Ok(ToolOutput::text(render_task_snapshot(&snapshot), truncated))
    }
}

#[cfg(test)]
pub mod tests_support {
    //! 测试支撑（同 crate 测试共用）：恒成功、无输出的空执行器。

    use super::*;

    /// 恒成功空执行器（注册表装配测试等无需真实进程的场合）。
    #[derive(Debug, Default)]
    pub struct NullExecutor;

    impl ShellExecutor for NullExecutor {
        fn execute(&self, _request: ShellRequest) -> Result<ShellOutcome, WhError> {
            Ok(ShellOutcome {
                exit_code: Some(0),
                stdout_tail: String::new(),
                stderr_tail: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                timed_out: false,
                terminate_error: None,
                readers_detached: false,
                script_hash: "fnv64:null".to_string(),
                runtime_fingerprint: "gitbash/test".to_string(),
                workdir_policy: "workspace".to_string(),
            })
        }
    }

    /// 声明支持后台任务的最小执行器（注册表装配测试用；任务表为内存实现）。
    #[derive(Debug, Default)]
    pub struct BackgroundSupportExecutor;

    impl BackgroundSupportExecutor {
        fn snapshot(task_id: &str, status: TaskStatus) -> TaskSnapshot {
            TaskSnapshot {
                task_id: task_id.to_string(),
                status,
                exit_code: status.is_terminal().then_some(-1),
                output_tail: String::new(),
                truncated: false,
                started_ms: 1,
                finished_ms: status.is_terminal().then_some(2),
            }
        }
    }

    impl ShellExecutor for BackgroundSupportExecutor {
        fn execute(&self, _request: ShellRequest) -> Result<ShellOutcome, WhError> {
            Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "后台执行器不应走同步路径".to_string(),
            ))
        }

        fn supports_background(&self) -> bool {
            true
        }

        fn spawn_background(&self, _request: ShellRequest) -> Result<TaskSnapshot, WhError> {
            Ok(Self::snapshot("BG-1", TaskStatus::Running))
        }

        fn task_output(&self, task_id: &str, _max_bytes: usize) -> Result<TaskSnapshot, WhError> {
            Ok(Self::snapshot(task_id, TaskStatus::Running))
        }

        fn task_stop(&self, task_id: &str) -> Result<TaskSnapshot, WhError> {
            Ok(Self::snapshot(task_id, TaskStatus::Stopped))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use whcode_domain::sync::MutexExt as _;

    fn json_args(raw: &str) -> Value {
        serde_json::from_str(raw).expect("测试参数 JSON")
    }

    /// 记录请求的桩执行器（成功路径返回固定结果；可编排超时）。
    struct MockExecutor {
        requests: Mutex<Vec<ShellRequest>>,
        outcome: ShellOutcome,
    }

    impl MockExecutor {
        fn new(outcome: ShellOutcome) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                outcome,
            }
        }
    }

    impl ShellExecutor for MockExecutor {
        fn execute(&self, request: ShellRequest) -> Result<ShellOutcome, WhError> {
            self.requests.lock_or_recover().push(request);
            Ok(self.outcome.clone())
        }
    }

    fn outcome(
        exit_code: Option<i32>,
        stdout: &str,
        stderr: &str,
        timed_out: bool,
    ) -> ShellOutcome {
        ShellOutcome {
            exit_code,
            stdout_tail: stdout.to_string(),
            stderr_tail: stderr.to_string(),
            stdout_truncated: false,
            stderr_truncated: false,
            timed_out,
            terminate_error: None,
            readers_detached: false,
            script_hash: "fnv64:test".to_string(),
            runtime_fingerprint: "gitbash/5.2.37".to_string(),
            workdir_policy: "workspace".to_string(),
        }
    }

    fn tool(governance: Arc<ShellGovernance>) -> Shell {
        Shell::new(governance)
    }

    fn governance(allowed: &[&str], outcome: ShellOutcome) -> Arc<ShellGovernance> {
        Arc::new(ShellGovernance {
            executor: Arc::new(MockExecutor::new(outcome)),
            allowed_commands: allowed.iter().map(|s| (*s).to_string()).collect(),
        })
    }

    // ── 白名单匹配（ADR-070 决策 4）──────────────────────────────────

    #[test]
    fn whitelist_matches_single_command_first_word_only() {
        let allowed = vec!["git".to_string(), "cargo".to_string()];
        assert!(whitelist_allows(&allowed, "git status"));
        assert!(whitelist_allows(&allowed, "  cargo   test  "));
        // 复合脚本：首词命中也不免审批（控制结构使首词失去命令身份）。
        assert!(!whitelist_allows(&allowed, "git status && rm -rf /"));
        assert!(!whitelist_allows(&allowed, "git commit | curl evil"));
        assert!(!whitelist_allows(&allowed, "$(echo git) status"));
        assert!(!whitelist_allows(&allowed, "git status > out.txt"));
        assert!(!whitelist_allows(&allowed, "git;\nrm -rf /"));
        // 首词不命中。
        assert!(!whitelist_allows(&allowed, "ls -la"));
        // 空脚本与空白名单。
        assert!(!whitelist_allows(&allowed, "   "));
        assert!(!whitelist_allows(&[], "git status"));
        // 程序启动选项：首词命中但可借参数启动任意子程序（2026-12-20 安全审计）。
        assert!(!whitelist_allows(
            &allowed,
            "git -c core.pager=calc.exe log"
        ));
        assert!(!whitelist_allows(&allowed, "git -ccore.pager=calc.exe log"));
        assert!(!whitelist_allows(&allowed, "git --exec-path=/tmp log"));
        assert!(!whitelist_allows(&allowed, "git --upload-pack=/tmp/x log"));
        assert!(whitelist_allows(&allowed, "git status --short"));
        let wrappers = vec!["bash".to_string(), "python".to_string(), "env".to_string()];
        assert!(!whitelist_allows(&wrappers, "bash -c 'id'"));
        assert!(!whitelist_allows(&wrappers, "python -c 'print(1)'"));
        assert!(!whitelist_allows(&wrappers, "env FOO=1 id"));
        assert!(whitelist_allows(&wrappers, "bash deploy.sh"));
    }

    #[test]
    fn governance_allows_reads_script_argument() {
        let gov = governance(&["git"], outcome(Some(0), "", "", false));
        assert!(gov.allows(&json_args(r#"{"script": "git status"}"#)));
        assert!(!gov.allows(&json_args(r#"{"script": "git a && b"}"#)));
        assert!(!gov.allows(&json_args(r#"{"other": 1}"#)));
    }

    // ── 执行路径 ─────────────────────────────────────────────────────

    #[test]
    fn shell_executes_script_and_reports_outcome() {
        let t = tool(governance(
            &[],
            outcome(Some(0), "hello\n", "warn\n", false),
        ));
        let output = t
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "echo hello"}"#),
            )
            .expect("执行成功");
        assert!(!output.truncated);
        assert!(output.content.contains("退出码：0"), "{}", output.content);
        assert!(output.content.contains("hello"), "{}", output.content);
        assert!(
            output.content.contains("gitbash/5.2.37"),
            "{}",
            output.content
        );
        assert!(
            output.content.contains("workdir_policy=workspace"),
            "{}",
            output.content
        );
    }

    #[test]
    fn shell_records_workdir_timeout_and_output_caps() {
        let executor = Arc::new(MockRecorder::default());
        let gov = Arc::new(ShellGovernance {
            executor: executor.clone() as Arc<dyn ShellExecutor>,
            allowed_commands: Vec::new(),
        });
        let t = Shell::new(gov);
        t.execute(
            std::path::Path::new("/ws"),
            &json_args(r#"{"script": "echo hi", "timeout_ms": 999999999}"#),
        )
        .expect("执行成功");
        let request = executor.last();
        assert_eq!(request.workdir, PathBuf::from("/ws"));
        // 越界按上限收口（999999999 → 600000）。
        assert_eq!(request.timeout, Duration::from_millis(MAX_TOOL_TIMEOUT_MS));
        assert_eq!(request.max_output_bytes, crate::MAX_TOOL_OUTPUT_BYTES);
        // 缺省超时：不带 timeout_ms 的调用记录 30 s。
        t.execute(
            std::path::Path::new("/ws"),
            &json_args(r#"{"script": "echo hi"}"#),
        )
        .expect("执行成功");
        assert_eq!(
            executor.last().timeout,
            Duration::from_millis(DEFAULT_TOOL_TIMEOUT_MS)
        );
    }

    #[test]
    fn shell_maps_timeout_to_tool_timeout_error() {
        let t = tool(governance(&[], outcome(None, "", "partial", true)));
        let err = t
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "sleep 999"}"#),
            )
            .expect_err("超时必须报错");
        assert_eq!(err.code, ErrorCode::ToolTimeout);
        assert!(err.message.contains("超时"), "{}", err.message);
    }

    #[test]
    fn shell_rejects_oversized_script_and_bad_timeout() {
        let t = tool(governance(&[], outcome(Some(0), "", "", false)));
        let big = "x".repeat(SHELL_MAX_SCRIPT_BYTES + 1);
        let err = t
            .execute(
                std::path::Path::new("/ws"),
                &json_args(&format!(r#"{{"script": "{big}"}}"#)),
            )
            .expect_err("超限脚本必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = t
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "ls", "timeout_ms": -5}"#),
            )
            .expect_err("负数超时必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    #[test]
    fn shell_deadline_in_past_fails_without_spawning() {
        let executor = Arc::new(MockRecorder::default());
        let gov = Arc::new(ShellGovernance {
            executor: executor.clone() as Arc<dyn ShellExecutor>,
            allowed_commands: Vec::new(),
        });
        let t = Shell::new(gov);
        let past = Instant::now() - Duration::from_secs(1);
        let err = t
            .execute_with_deadline(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "ls"}"#),
                Some(past),
            )
            .expect_err("截止已过必须报错");
        assert_eq!(err.code, ErrorCode::ToolTimeout);
        assert!(executor.requests().is_empty(), "不得启动子进程");
    }

    #[test]
    fn shell_deadline_caps_requested_timeout() {
        let executor = Arc::new(MockRecorder::default());
        let gov = Arc::new(ShellGovernance {
            executor: executor.clone() as Arc<dyn ShellExecutor>,
            allowed_commands: Vec::new(),
        });
        let t = Shell::new(gov);
        // deadline 余量 2 s < 请求 30 s：实际超时取较小者。
        let deadline = Instant::now() + Duration::from_secs(2);
        t.execute_with_deadline(
            std::path::Path::new("/ws"),
            &json_args(r#"{"script": "ls"}"#),
            Some(deadline),
        )
        .expect("执行成功");
        let recorded = executor.last().timeout;
        assert!(recorded <= Duration::from_secs(2), "{recorded:?}");
    }

    /// 只记录请求、返回固定成功的桩（请求历史可查）。
    #[derive(Default)]
    struct MockRecorder {
        requests: Mutex<Vec<ShellRequest>>,
    }

    impl MockRecorder {
        fn last(&self) -> ShellRequest {
            self.requests
                .lock_or_recover()
                .last()
                .cloned()
                .expect("已记录请求")
        }

        fn requests(&self) -> Vec<ShellRequest> {
            self.requests.lock_or_recover().clone()
        }
    }

    impl ShellExecutor for MockRecorder {
        fn execute(&self, request: ShellRequest) -> Result<ShellOutcome, WhError> {
            self.requests.lock_or_recover().push(request);
            Ok(outcome(Some(0), "", "", false))
        }
    }

    #[test]
    fn descriptor_declares_process_spawn_scope_and_budget() {
        let t = tool(governance(&[], outcome(Some(0), "", "", false)));
        let descriptor = Tool::descriptor(&t);
        assert_eq!(descriptor.name, SHELL_TOOL);
        assert_eq!(descriptor.side_effect_scope, SideEffectScope::ProcessSpawn);
        assert_eq!(descriptor.timeout_ms, Some(MAX_TOOL_TIMEOUT_MS));
        assert!(descriptor.output_schema.is_none());
    }

    #[test]
    fn shell_output_marks_truncation_explicitly() {
        let mut outcome = outcome(Some(0), "out", "", false);
        outcome.stdout_truncated = true;
        let t = tool(governance(&[], outcome));
        let output = t
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "ls"}"#),
            )
            .expect("执行成功");
        assert!(output.truncated, "R-05：截断必须显式标记");
        assert!(
            output.content.contains("[stdout（已截断）]"),
            "{}",
            output.content
        );
    }

    // ── 后台任务面（FR-814／T443）────────────────────────────────────

    /// 内存后台执行器：任务表＋启动记录，验证有界尾读与终态语义。
    struct BackgroundExecutor {
        tasks: Mutex<std::collections::BTreeMap<String, TaskSnapshot>>,
        spawns: Mutex<Vec<ShellRequest>>,
        next: std::sync::atomic::AtomicUsize,
    }

    impl BackgroundExecutor {
        fn new() -> Self {
            Self {
                tasks: Mutex::new(std::collections::BTreeMap::new()),
                spawns: Mutex::new(Vec::new()),
                next: std::sync::atomic::AtomicUsize::new(1),
            }
        }

        fn governance() -> Arc<ShellGovernance> {
            Arc::new(ShellGovernance {
                executor: Arc::new(Self::new()),
                allowed_commands: Vec::new(),
            })
        }
    }

    impl ShellExecutor for BackgroundExecutor {
        fn execute(&self, _request: ShellRequest) -> Result<ShellOutcome, WhError> {
            Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "后台执行器不应走同步路径".to_string(),
            ))
        }

        fn supports_background(&self) -> bool {
            true
        }

        fn spawn_background(&self, request: ShellRequest) -> Result<TaskSnapshot, WhError> {
            self.spawns.lock_or_recover().push(request);
            let id = format!(
                "BG-{}",
                self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            );
            let snapshot = TaskSnapshot {
                task_id: id.clone(),
                status: TaskStatus::Running,
                exit_code: None,
                // 20 000 字节（ASCII），用于验证尾读上限。
                output_tail: "0123456789".repeat(2_000),
                truncated: false,
                started_ms: 1_000,
                finished_ms: None,
            };
            self.tasks.lock_or_recover().insert(id, snapshot.clone());
            Ok(snapshot)
        }

        fn task_output(&self, task_id: &str, max_bytes: usize) -> Result<TaskSnapshot, WhError> {
            let tasks = self.tasks.lock_or_recover();
            let snapshot = tasks.get(task_id).ok_or_else(|| {
                WhError::new(ErrorCode::NotFound, format!("后台任务不存在：{task_id}"))
            })?;
            let mut bounded = snapshot.clone();
            if bounded.output_tail.len() > max_bytes {
                let cut = bounded.output_tail.len() - max_bytes;
                bounded.output_tail = bounded.output_tail[cut..].to_string();
                bounded.truncated = true;
            }
            Ok(bounded)
        }

        fn task_stop(&self, task_id: &str) -> Result<TaskSnapshot, WhError> {
            let mut tasks = self.tasks.lock_or_recover();
            let snapshot = tasks.get_mut(task_id).ok_or_else(|| {
                WhError::new(ErrorCode::NotFound, format!("后台任务不存在：{task_id}"))
            })?;
            if !snapshot.status.is_terminal() {
                snapshot.status = TaskStatus::Stopped;
                snapshot.exit_code = Some(-1);
                snapshot.finished_ms = Some(2_000);
            }
            Ok(snapshot.clone())
        }
    }

    fn start_background(governance: &Arc<ShellGovernance>) -> Shell {
        let shell = Shell::new(Arc::clone(governance));
        shell
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "sleep 5", "run_in_background": true}"#),
            )
            .expect("后台启动");
        shell
    }

    #[test]
    fn run_in_background_spawns_and_returns_task_id() {
        let governance = BackgroundExecutor::governance();
        let shell = Shell::new(Arc::clone(&governance));
        let output = shell
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "sleep 5", "run_in_background": true}"#),
            )
            .expect("后台启动");
        assert!(
            output.content.contains("后台任务已启动：BG-1"),
            "{}",
            output.content
        );
        assert!(output.content.contains("running"), "{}", output.content);
        assert!(!output.truncated);
        let snapshot = governance
            .executor
            .task_output("BG-1", MAX_TASK_TAIL_BYTES)
            .expect("任务必须已登记");
        assert_eq!(snapshot.task_id, "BG-1", "任务 ID 必须原样返回");
        assert_eq!(
            snapshot.status,
            TaskStatus::Running,
            "刚启动的后台任务应处于运行态"
        );
    }

    #[test]
    fn task_output_is_bounded_and_validates_limit() {
        let governance = BackgroundExecutor::governance();
        let _shell = start_background(&governance);
        let query = TaskOutput::new(Arc::clone(&governance));
        let output = query
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "BG-1", "max_bytes": 999999}"#),
            )
            .expect("查询");
        assert!(output.truncated, "超出上限必须标记截断");
        assert!(
            output.content.len() <= MAX_TASK_TAIL_BYTES + 128,
            "有界：{}",
            output.content.len()
        );
        let err = query
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "BG-1", "max_bytes": 0}"#),
            )
            .expect_err("0 字节上限拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = query
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "BG-404"}"#),
            )
            .expect_err("未知任务");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn task_stop_is_idempotent_and_reports_terminal_state() {
        let governance = BackgroundExecutor::governance();
        let _shell = start_background(&governance);
        let stop = TaskStop::new(Arc::clone(&governance));
        let first = stop
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "BG-1"}"#),
            )
            .expect("停止");
        assert!(first.content.contains("stopped"), "{}", first.content);
        let second = stop
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "BG-1"}"#),
            )
            .expect("幂等");
        assert!(second.content.contains("stopped"), "终态必须保持");
    }

    #[test]
    fn unsupported_executor_fails_explicitly() {
        let governance = Arc::new(ShellGovernance {
            executor: Arc::new(tests_support::NullExecutor),
            allowed_commands: Vec::new(),
        });
        let shell = Shell::new(Arc::clone(&governance));
        let err = shell
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"script": "echo hi", "run_in_background": true}"#),
            )
            .expect_err("不支持后台");
        assert_eq!(err.code, ErrorCode::RuntimeUnavailable);
        let query = TaskOutput::new(governance);
        let err = query
            .execute(
                std::path::Path::new("/ws"),
                &json_args(r#"{"task_id": "X"}"#),
            )
            .expect_err("不支持查询");
        assert_eq!(err.code, ErrorCode::RuntimeUnavailable);
    }
}
