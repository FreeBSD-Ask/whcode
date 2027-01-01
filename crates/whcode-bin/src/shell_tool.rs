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
use whcode_domain::time::now_ms;
use whcode_runtime::provider::{RuntimeProvider, Script};
use whcode_runtime::providers::GitBashProvider;
use whcode_tools::{ShellExecutor, ShellGovernance, ShellOutcome, ShellRequest};

/// 配置文件路径（相对工作区根）。仅表示 opt-in，不再承载白名单。
pub(crate) const CONFIG_PATH: &str = ".whcode/shell.json";

/// 用户级免审批白名单文件（用户配置目录下）。
pub(crate) const USER_ALLOWLIST_FILE: &str = "shell-allowlist.json";

/// 用户级白名单的环境变量入口（逗号分隔；优先于文件）。
pub(crate) const USER_ALLOWLIST_ENV: &str = "WHCODE_SHELL_ALLOWLIST";

/// 配置文件字节上限（与 `.whcode/mcp.json` 的有界口径一致；超限显式拒绝）。
pub(crate) const MAX_CONFIG_BYTES: usize = 16 * 1024;

/// 单条白名单条目的字节上限（首词是单一名词，不是脚本）。
pub(crate) const MAX_ALLOWED_COMMAND_BYTES: usize = 64;

/// 配置文件形态（反序列化载体）。
#[derive(Debug, Deserialize)]
struct ShellConfigFile {
    /// 旧版工作区白名单：保留字段只为读取兼容与显式迁移提示，**不参与判定**。
    #[serde(default)]
    allowed_commands: Vec<String>,
}

/// 已校验的 shell 工具配置（工作区文件只作 opt-in 凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShellConfig {
    /// 旧版工作区白名单条数（>0 时装配期提示迁移；不参与判定）。
    pub(crate) ignored_workspace_allowlist: usize,
}

impl ShellConfig {
    /// 读取并校验工作区 opt-in 配置；文件不存在返回 `Ok(None)`（FR-704 默认关闭）。
    ///
    /// # Errors
    ///
    /// 文件超限、JSON 非法、旧版白名单条目非法时返回结构化错误——显式 opt-in 写错
    /// 必须显式失败（条目本身不再生效，但仍做边界校验，不让坏配置静默通过）。
    pub(crate) fn load(workspace: &Path) -> Result<Option<Self>, WhError> {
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
pub(crate) fn user_allowlist() -> Result<Vec<String>, WhError> {
    let raw = std::env::var_os(USER_ALLOWLIST_ENV).and_then(|value| value.into_string().ok());
    let path = whcode_platform::paths::user_config_dir().map(|dir| dir.join(USER_ALLOWLIST_FILE));
    load_user_allowlist_from(raw.as_deref(), path.as_deref())
}

/// [`user_allowlist`] 的可注入变体（测试用：不触碰进程环境）。
///
/// # Errors
///
/// 同 [`user_allowlist`]。
pub(crate) fn load_user_allowlist_from(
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
/// （cwd 固定工作区根，`workdir_policy = "workspace"`），检查点要素随结果透传；
/// 后台任务由进程内有界任务表托管（FR-814／T443）。
#[derive(Debug, Default, Clone)]
pub(crate) struct GitBashShellExecutor {
    provider: GitBashProvider,
    /// 共享后台任务表（克隆间同一份；最后一个持有者析构时全量回收）。
    tasks: Arc<BackgroundTasks>,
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
            terminate_error: result.terminate_error,
            readers_detached: result.readers_detached,
            script_hash: checkpoint.script_hash,
            runtime_fingerprint: checkpoint.runtime_fingerprint,
            workdir_policy: checkpoint.workdir_policy,
        })
    }

    fn supports_background(&self) -> bool {
        true
    }

    fn spawn_background(
        &self,
        request: ShellRequest,
    ) -> Result<whcode_tools::TaskSnapshot, WhError> {
        let bash = whcode_runtime::gitbash::locate_bash(self.provider.git_path.as_deref())
            .ok_or_else(|| {
                WhError::new(
                    whcode_domain::ErrorCode::RuntimeUnavailable,
                    "bash 未定位：无法启动后台任务".to_string(),
                )
            })?;
        let mut tasks = self
            .tasks
            .tasks
            .lock()
            .map_err(|_| WhError::internal("后台任务表锁中毒"))?;
        // 懒回收：刷新状态，超限任务被终止；终态条目按总上限淘汰（保留最近结果）。
        for task in tasks.values_mut() {
            task.refresh();
        }
        let running = tasks
            .values()
            .filter(|task| task.status() == whcode_tools::TaskStatus::Running)
            .count();
        if running >= MAX_BACKGROUND_TASKS {
            return Err(WhError::new(
                whcode_domain::ErrorCode::Backpressure,
                format!("后台任务已达上限 {MAX_BACKGROUND_TASKS}：先停止或等待完成"),
            ));
        }
        if tasks.len() >= MAX_RETAINED_TASKS {
            let terminal: Vec<String> = tasks
                .iter()
                .filter(|(_, task)| task.status() != whcode_tools::TaskStatus::Running)
                .map(|(id, _)| id.clone())
                .collect();
            for id in terminal {
                if tasks.len() < MAX_RETAINED_TASKS {
                    break;
                }
                if let Some(mut task) = tasks.remove(&id) {
                    join_readers_bounded(std::mem::take(&mut task.readers));
                }
            }
        }
        // 与同步执行同一治理链：最小环境、凭据剥离、进程组、窗口抑制。
        let mut command = std::process::Command::new(&bash);
        command
            .arg("-c")
            .arg(&request.script)
            .current_dir(&request.workdir);
        let _ = whcode_runtime::worker::apply_minimal_env(&mut command);
        {
            let _value = whcode_runtime::worker::strip_credentials(&mut command);
        }
        whcode_platform::process::configure_child_process_group(&mut command);
        whcode_platform::process::configure_child_window(&mut command);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("启动后台子进程失败：{err}"),
            )
        })?;
        let stdout = Arc::new(std::sync::Mutex::new(TailBuffer::default()));
        let stderr = Arc::new(std::sync::Mutex::new(TailBuffer::default()));
        let mut readers = Vec::new();
        if let Some(pipe) = child.stdout.take() {
            readers.push(spawn_reader(pipe, Arc::clone(&stdout)));
        }
        if let Some(pipe) = child.stderr.take() {
            readers.push(spawn_reader(pipe, Arc::clone(&stderr)));
        }
        let task_id = format!(
            "BG-{}",
            self.tasks
                .next
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        );
        let started_ms = now_ms();
        let task = BackgroundTask {
            child,
            stdout,
            stderr,
            readers,
            started_ms,
            finished_ms: None,
            exit_code: None,
            stopped: false,
        };
        let snapshot = task.snapshot(&task_id, whcode_tools::MAX_TASK_TAIL_BYTES);
        tasks.insert(task_id, task);
        Ok(snapshot)
    }

    fn task_output(
        &self,
        task_id: &str,
        max_bytes: usize,
    ) -> Result<whcode_tools::TaskSnapshot, WhError> {
        let mut tasks = self
            .tasks
            .tasks
            .lock()
            .map_err(|_| WhError::internal("后台任务表锁中毒"))?;
        let task = tasks.get_mut(task_id).ok_or_else(|| {
            WhError::new(
                whcode_domain::ErrorCode::NotFound,
                format!("后台任务不存在：{task_id}"),
            )
        })?;
        task.refresh();
        Ok(task.snapshot(task_id, max_bytes))
    }

    fn task_stop(&self, task_id: &str) -> Result<whcode_tools::TaskSnapshot, WhError> {
        let readers = {
            let mut tasks = self
                .tasks
                .tasks
                .lock()
                .map_err(|_| WhError::internal("后台任务表锁中毒"))?;
            let task = tasks.get_mut(task_id).ok_or_else(|| {
                WhError::new(
                    whcode_domain::ErrorCode::NotFound,
                    format!("后台任务不存在：{task_id}"),
                )
            })?;
            task.refresh();
            if task.status() == whcode_tools::TaskStatus::Running {
                task.terminate();
                task.stopped = true;
            }
            std::mem::take(&mut task.readers)
        };
        // 管道随进程结束关闭，读线程在锁外有界 join（不阻塞任务表；见函数说明）。
        join_readers_bounded(readers);
        self.task_output(task_id, whcode_tools::MAX_TASK_TAIL_BYTES)
    }

    fn task_list(&self) -> Result<Vec<whcode_tools::TaskSnapshot>, WhError> {
        let mut tasks = self
            .tasks
            .tasks
            .lock()
            .map_err(|_| WhError::internal("后台任务表锁中毒"))?;
        let mut snapshots: Vec<whcode_tools::TaskSnapshot> = tasks
            .iter_mut()
            .map(|(id, task)| {
                task.refresh();
                task.snapshot(id, whcode_tools::MAX_TASK_TAIL_BYTES)
            })
            .collect();
        // 运行中在前，其余按 id（稳定顺序，便于界面扫描）。
        snapshots.sort_by(|left, right| {
            let left_running = left.status == whcode_tools::TaskStatus::Running;
            let right_running = right.status == whcode_tools::TaskStatus::Running;
            right_running
                .cmp(&left_running)
                .then_with(|| left.task_id.cmp(&right.task_id))
        });
        Ok(snapshots)
    }
}

/// 后台任务上限（进程内全局）：与 I/O 并发上限同量级（设计档案 §3.3）。
pub(crate) const MAX_BACKGROUND_TASKS: usize = 4;

/// 终态条目保留上限（总数）：防止长会话里已结束任务无限累积。
pub(crate) const MAX_RETAINED_TASKS: usize = 16;

/// 每任务输出缓冲上限（字节）：超出丢弃最旧字节并标记截断（有界，不随输出增长）。
pub(crate) const MAX_TASK_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// 后台任务总时长上限（毫秒）：查询／停止时惰性判定，超限即杀树。
pub(crate) const MAX_BACKGROUND_TASK_LIFETIME_MS: u64 = 60 * 60 * 1000;

/// 生命周期判定（z.B.008）：运行时长**严格大于**上限才算过期（保持既有语义）。
///
/// 抽成纯函数以便注入时间做边界测试——执行器本身读 `Instant::now`，不引入时钟依赖。
fn lifetime_expired(started_ms: u64, now_ms: u64) -> bool {
    now_ms.saturating_sub(started_ms) > MAX_BACKGROUND_TASK_LIFETIME_MS
}

/// 有界输出环形缓冲（只保留尾部，内存不随输出增长）。
#[derive(Default)]
struct TailBuffer {
    bytes: std::collections::VecDeque<u8>,
    dropped: bool,
}

impl std::fmt::Debug for TailBuffer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TailBuffer")
            .field("len", &self.bytes.len())
            .field("dropped", &self.dropped)
            .finish()
    }
}

impl TailBuffer {
    fn push(&mut self, chunk: &[u8]) {
        for &byte in chunk {
            if self.bytes.len() == MAX_TASK_OUTPUT_BYTES {
                self.bytes.pop_front();
                self.dropped = true;
            }
            self.bytes.push_back(byte);
        }
    }

    /// 尾部 `max_bytes` 字节（UTF-8 有损解码）；返回（文本，是否截断）。
    fn tail(&self, max_bytes: usize) -> (String, bool) {
        let take = self.bytes.len().min(max_bytes);
        let skip = self.bytes.len() - take;
        let bytes: Vec<u8> = self.bytes.iter().skip(skip).copied().collect();
        (
            String::from_utf8_lossy(&bytes).into_owned(),
            self.dropped || skip > 0,
        )
    }
}

/// 单个后台任务：子进程＋有界输出＋读线程（随任务生灭，不常驻）。
#[derive(Debug)]
struct BackgroundTask {
    child: std::process::Child,
    stdout: Arc<std::sync::Mutex<TailBuffer>>,
    stderr: Arc<std::sync::Mutex<TailBuffer>>,
    readers: Vec<std::thread::JoinHandle<()>>,
    started_ms: u64,
    finished_ms: Option<u64>,
    exit_code: Option<i32>,
    stopped: bool,
}

impl BackgroundTask {
    /// 刷新运行状态（`try_wait` 回收已退出进程；不阻塞）。超过总时长上限即杀树。
    fn refresh(&mut self) {
        if self.finished_ms.is_some() {
            return;
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.exit_code = status.code();
                self.finished_ms = Some(now_ms());
            }
            Ok(None) => {
                if lifetime_expired(self.started_ms, now_ms()) {
                    self.terminate();
                }
            }
            Err(_) => self.terminate(),
        }
    }

    /// 终止进程树（平台层；失败退回 `kill`）并回收子进程。
    fn terminate(&mut self) {
        if self.finished_ms.is_some() {
            return;
        }
        if whcode_platform::process::terminate_tree(self.child.id()).is_err() {
            {
                let _value = self.child.kill();
            }
        }
        {
            let _value = self.child.wait();
        }
        self.finished_ms = Some(now_ms());
    }

    fn status(&self) -> whcode_tools::TaskStatus {
        match (self.finished_ms, self.stopped) {
            (None, _) => whcode_tools::TaskStatus::Running,
            (Some(_), true) => whcode_tools::TaskStatus::Stopped,
            (Some(_), false) => whcode_tools::TaskStatus::Exited,
        }
    }

    /// 有界快照：stdout 优先，stderr 用剩余预算，总长不超过 `max_bytes`。
    fn snapshot(&self, task_id: &str, max_bytes: usize) -> whcode_tools::TaskSnapshot {
        let (stdout, stdout_truncated) = self
            .stdout
            .lock()
            .map(|buffer| buffer.tail(max_bytes))
            .unwrap_or_else(|_| (String::new(), true));
        let remaining = max_bytes.saturating_sub(stdout.len()).max(1);
        let (stderr, stderr_truncated) = self
            .stderr
            .lock()
            .map(|buffer| buffer.tail(remaining))
            .unwrap_or_else(|_| (String::new(), true));
        let output_tail = if stderr.is_empty() {
            stdout
        } else {
            format!("{stdout}\n[stderr]\n{stderr}")
        };
        whcode_tools::TaskSnapshot {
            task_id: task_id.to_string(),
            status: self.status(),
            exit_code: self.exit_code,
            output_tail,
            truncated: stdout_truncated || stderr_truncated,
            started_ms: self.started_ms,
            finished_ms: self.finished_ms,
        }
    }
}

/// 进程内后台任务表（有界；`Drop` 全量回收；无每会话常驻线程）。
struct BackgroundTasks {
    tasks: std::sync::Mutex<std::collections::BTreeMap<String, BackgroundTask>>,
    next: std::sync::atomic::AtomicUsize,
}

impl Default for BackgroundTasks {
    fn default() -> Self {
        Self {
            tasks: std::sync::Mutex::new(std::collections::BTreeMap::new()),
            next: std::sync::atomic::AtomicUsize::new(1),
        }
    }
}

impl std::fmt::Debug for BackgroundTasks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackgroundTasks")
            .finish_non_exhaustive()
    }
}

impl Drop for BackgroundTasks {
    fn drop(&mut self) {
        let tasks = self
            .tasks
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for (_, mut task) in std::mem::take(tasks) {
            task.terminate();
            join_readers_bounded(std::mem::take(&mut task.readers));
        }
    }
}

/// 有界等待读线程退出：进程树已终止时通常立即返回。
///
/// Windows 上 Git Bash 的 `sleep` 等孙进程可能脱离 `taskkill /T` 的进程树（MSYS 的
/// 派发模型），并继续持有管道写端直到自然结束；此时无限 join 会把停止操作拖到脚本
/// 结束。超过宽限仍存活的线程**分离**，随管道关闭自行退出（线程数有界：
/// ≤2×任务上限，不常驻）。
fn join_readers_bounded(readers: Vec<std::thread::JoinHandle<()>>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut pending = readers;
    while !pending.is_empty() && std::time::Instant::now() < deadline {
        pending.retain(|reader| !reader.is_finished());
        if pending.is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for reader in pending {
        if reader.is_finished() {
            {
                let _value = reader.join();
            }
        }
        // 未就绪的直接放弃句柄（分离），不阻塞调用方。
    }
}

fn spawn_reader(
    mut pipe: impl std::io::Read + Send + 'static,
    buffer: Arc<std::sync::Mutex<TailBuffer>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if let Ok(mut guard) = buffer.lock() {
                        guard.push(&chunk[..read]);
                    }
                }
            }
        }
    })
}

/// 构造治理束（装配根调用）：配置 opt-in ＋ bash 可用探测，双条件缺一返回
/// `Ok(None)`（FR-704：默认不注册）。
///
/// # Errors
///
/// 配置文件存在但非法（坏 JSON／越界条目）时返回错误——不静默降级。
pub(crate) fn build_governance(workspace: &Path) -> Result<Option<Arc<ShellGovernance>>, WhError> {
    build_governance_with(workspace, &GitBashProvider::default())
}

/// [`build_governance`] 的可注入变体（测试用：可传入指定 `git_path` 的 provider）。
///
/// # Errors
///
/// 同 [`build_governance`]。
pub(crate) fn build_governance_with(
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
        executor: Arc::new(GitBashShellExecutor {
            provider,
            tasks: Arc::new(BackgroundTasks::default()),
        }),
        allowed_commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::ErrorCode;

    fn workspace(_tag: &str) -> std::path::PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-shell-tool").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建夹具");
        dir
    }

    /// 文件不存在＝未 opt-in：返回 `Ok(None)`（FR-704 默认关闭）。
    #[test]
    fn absent_config_means_not_opted_in() {
        let ws = workspace("absent");
        assert_eq!(ShellConfig::load(&ws).expect("读取"), None);
        assert!(build_governance(&ws).expect("构造").is_none());
        let _cleanup = std::fs::remove_dir_all(&ws);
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
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 用户级白名单：环境变量优先、逗号分隔；条目仍按 ADR-070 口径校验。
    #[test]
    fn user_allowlist_comes_from_env_or_user_file() {
        assert_eq!(
            load_user_allowlist_from(Some("git, cargo"), None).expect("环境变量"),
            vec!["git".to_string(), "cargo".to_string()]
        );
        let err =
            load_user_allowlist_from(Some("git status"), None).expect_err("含空白条目必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(
            load_user_allowlist_from(None, None)
                .expect("未配置")
                .is_empty(),
            "没有来源＝空表（正确的空）"
        );
        let dir = whcode_platform::testing::temp_dir_path("whcode-shell-allowlist")
            .expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建目录");
        let path = dir.join(USER_ALLOWLIST_FILE);
        std::fs::write(&path, r#"{"allowed_commands": ["git"]}"#).expect("写文件");
        assert_eq!(
            load_user_allowlist_from(None, Some(&path)).expect("用户级文件"),
            vec!["git".to_string()]
        );
        std::fs::write(&path, b"{ not json }").expect("写坏文件");
        let err = load_user_allowlist_from(None, Some(&path)).expect_err("坏文件必须显式失败");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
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
            let _cleanup = std::fs::remove_dir_all(ws);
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
            let _cleanup = std::fs::remove_dir_all(&ws);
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
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 后台任务：真实进程启动、增量输出可读、停止幂等且终态保持。
    #[test]
    fn background_task_spawns_reads_output_and_stops() {
        let ws = workspace("background");
        std::fs::write(ws.join(CONFIG_PATH), "{}").expect("写配置");
        let Some(governance) = build_governance(&ws).expect("构造") else {
            eprintln!("本机未定位到 Git Bash：后台任务用例按前提不满足显式跳过（非静默）");
            let _cleanup = std::fs::remove_dir_all(&ws);
            return;
        };
        assert!(
            governance.executor.supports_background(),
            "真实适配器必须声明后台能力"
        );
        let started = governance
            .executor
            .spawn_background(ShellRequest {
                script: "printf 'first\\n'; sleep 3; printf 'second\\n'".to_string(),
                workdir: ws.clone(),
                timeout: std::time::Duration::from_secs(30),
                max_output_bytes: whcode_tools::MAX_TOOL_OUTPUT_BYTES,
            })
            .expect("后台启动");
        assert_eq!(started.status, whcode_tools::TaskStatus::Running);
        let mut observed = started.clone();
        for _ in 0..100 {
            observed = governance
                .executor
                .task_output(&started.task_id, whcode_tools::MAX_TASK_TAIL_BYTES)
                .expect("查询");
            if observed.output_tail.contains("first") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            observed.output_tail.contains("first"),
            "增量输出必须可读：{observed:?}"
        );
        assert!(!observed.output_tail.contains("second"), "任务仍在运行");

        let stopped = governance
            .executor
            .task_stop(&started.task_id)
            .expect("停止");
        assert_eq!(stopped.status, whcode_tools::TaskStatus::Stopped);
        let again = governance
            .executor
            .task_stop(&started.task_id)
            .expect("幂等停止");
        assert_eq!(again.status, whcode_tools::TaskStatus::Stopped, "终态保持");
        // 停止必须真的结束进程树：后续输出不得再出现（读线程也未空等到脚本自然结束）。
        assert!(
            !again.output_tail.contains("second"),
            "停止后仍有后续输出，说明进程未被终止：{again:?}"
        );
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 后台任务有界：在途满额后显式 `Backpressure`，未知 id 为 `not_found`。
    #[test]
    fn background_tasks_are_bounded_and_unknown_ids_are_explicit() {
        let ws = workspace("background-bounded");
        std::fs::write(ws.join(CONFIG_PATH), "{}").expect("写配置");
        let Some(governance) = build_governance(&ws).expect("构造") else {
            eprintln!("本机未定位到 Git Bash：后台任务用例按前提不满足显式跳过（非静默）");
            let _cleanup = std::fs::remove_dir_all(&ws);
            return;
        };
        let mut ids = Vec::new();
        for _ in 0..MAX_BACKGROUND_TASKS {
            let snapshot = governance
                .executor
                .spawn_background(ShellRequest {
                    script: "sleep 30".to_string(),
                    workdir: ws.clone(),
                    timeout: std::time::Duration::from_secs(60),
                    max_output_bytes: 4096,
                })
                .expect("容量内启动");
            ids.push(snapshot.task_id);
        }
        let over = governance
            .executor
            .spawn_background(ShellRequest {
                script: "sleep 30".to_string(),
                workdir: ws.clone(),
                timeout: std::time::Duration::from_secs(60),
                max_output_bytes: 4096,
            })
            .expect_err("超限必须拒绝");
        assert_eq!(over.code, ErrorCode::Backpressure);
        let unknown = governance
            .executor
            .task_output("BG-404", 1024)
            .expect_err("未知任务");
        assert_eq!(unknown.code, ErrorCode::NotFound);
        // 列表：全部任务可见，运行中在前；停止后仍在列表里（终态保留）。
        let listed = governance.executor.task_list().expect("任务列表");
        assert_eq!(listed.len(), MAX_BACKGROUND_TASKS);
        assert!(
            listed
                .iter()
                .all(|task| task.status == whcode_tools::TaskStatus::Running),
            "在途任务全部为运行中"
        );
        governance.executor.task_stop(&ids[0]).expect("停止第一个");
        let listed = governance.executor.task_list().expect("任务列表");
        assert_eq!(listed.len(), MAX_BACKGROUND_TASKS, "终态任务保留");
        assert_eq!(
            listed.last().map(|task| task.status),
            Some(whcode_tools::TaskStatus::Stopped),
            "运行中在前、终态在后"
        );
        // 治理束析构即回收全部在途任务（进程内任务表 Drop）。
        drop(governance);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// z.B.008／FR-814：输出缓冲有界（8 MiB），超限丢最旧并显式标记；tail 保留末尾字节。
    #[test]
    fn tail_buffer_is_bounded_and_keeps_the_tail() {
        let mut buffer = TailBuffer {
            bytes: std::collections::VecDeque::new(),
            dropped: false,
        };
        buffer.push(&vec![b'a'; MAX_TASK_OUTPUT_BYTES]);
        assert_eq!(buffer.bytes.len(), MAX_TASK_OUTPUT_BYTES, "达到上限");
        assert!(!buffer.dropped, "未超限不得标记丢弃");

        buffer.push(b"xyz");
        assert_eq!(
            buffer.bytes.len(),
            MAX_TASK_OUTPUT_BYTES,
            "超限后长度不得增长（有界）"
        );
        assert!(buffer.dropped, "超限必须显式标记");
        let (text, truncated) = buffer.tail(3);
        assert_eq!(text, "xyz", "尾部保留最新字节");
        assert!(truncated, "发生丢弃即视为截断");
    }

    /// z.B.008／FR-814：生命周期边界——恰好上限不过期，超出 1ms 即过期。
    #[test]
    fn lifetime_boundary_is_strictly_greater_than_the_cap() {
        let started = 1_000_000;
        assert!(
            !lifetime_expired(started, started + MAX_BACKGROUND_TASK_LIFETIME_MS),
            "恰好上限不得过期（严格大于）"
        );
        assert!(
            lifetime_expired(started, started + MAX_BACKGROUND_TASK_LIFETIME_MS + 1),
            "超过上限 1ms 必须过期"
        );
        // 时钟回拨（now < started）按未过期处理，不得误杀。
        assert!(!lifetime_expired(started, started - 5), "时钟回拨不得误杀");
    }
}
