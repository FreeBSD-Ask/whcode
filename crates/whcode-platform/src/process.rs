//! 子进程终止策略与执行（FR-409、§10.2）。
//!
//! Windows 需要处理**子进程树**（`taskkill /T`）；BSD（以及类 Unix 平台）需要处理
//! **进程组**、信号与子进程残留（`setpgid` + 向负 PID 发 TERM/KILL）。平台承诺与执行都
//! 收敛在此（NFR-101）：[`configure_child_process_group`] 在 `spawn` 前建组，
//! [`terminate_tree`] 终止整棵树，[`process_exists`] 提供逐 PID 的残留探测。
//!
//! 平台结论边界（ADR-013）：Windows 是唯一验收目标；BSD 侧的运行证据只能由 BSD CI
//! 取得，未取得前不得把编译通过当作平台结论。

use std::fmt;

/// 终止策略：声明一个平台清理子进程的方式与保证边界。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminationPolicy {
    /// 策略是否保证清理整棵子进程树。
    pub kills_tree: bool,
    /// 是否依赖进程组（`killpg` / `setsid`）语义。
    pub uses_process_group: bool,
    /// 平台说明（写入文档与错误消息；不得声称未实现的能力）。
    pub note: &'static str,
}

impl fmt::Display for TerminationPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.note)
    }
}

/// 返回当前 `cfg(target_os)` 对应的终止策略。
///
/// 观测事实（本轮实测）：本项目 Windows 验收环境为 `x86_64-pc-windows-gnullvm`（ADR-073）
/// （rustc 1.100.0、MSVC 14.44.35207、Windows SDK 10.0.26100.0），按 D-01 修订
/// **不使用任何 GNU 工具链**。四大 BSD 的策略声明在对应平台编译时生效；其运行验证属
/// M0/M7（V-004），未验证前 `note` 只描述计划语义，不构成能力承诺。
#[must_use]
pub const fn termination_policy_for() -> TerminationPolicy {
    #[cfg(target_os = "windows")]
    {
        TerminationPolicy {
            kills_tree: true,
            uses_process_group: false,
            note: "Windows：经 Job Object / taskkill /T 终止子进程树；超时与信号路径在 M8 验证",
        }
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        TerminationPolicy {
            kills_tree: true,
            uses_process_group: true,
            note: "BSD：以进程组终止（setpgid(0,0) + kill -s TERM/KILL 到负 PID）；运行证据只能由 BSD CI 取得，未取得前不作平台结论",
        }
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        TerminationPolicy {
            kills_tree: false,
            uses_process_group: true,
            note: "其他 Unix 平台：已实现进程组终止（setpgid + kill 到负 PID），但非验收目标、未取得运行证据，故不承诺清理整棵树",
        }
    }
}

/// 当前宿主是否为 Windows（平台判定集中点，NFR-101）。
///
/// 供需要在**运行期**选择夹具、路径或外部命令、但不应自行写平台条件编译的调用方使用
/// （例如测试：Windows 内建的 `cmd` 在 BSD 不存在，须运行期跳过而不是编译期剔除）。
/// 产品逻辑应优先调用本 crate 的具体能力函数，不要用本函数分支出两套平台实现。
#[must_use]
pub const fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

/// 交互式子进程 shell（ADR-114 管道式终端；无 PTY）：Windows `cmd /Q /K`，
/// 类 Unix 取 `$SHELL`（缺省 `/bin/sh`）。调用方负责接管标准流。
#[must_use]
pub fn interactive_shell_command() -> std::process::Command {
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("cmd");
        command.args(["/Q", "/K"]);
        configure_child_window(&mut command);
        command
    }
    #[cfg(not(target_os = "windows"))]
    {
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
        std::process::Command::new(shell)
    }
}

/// 交互式 shell 的行结束符（ADR-114）：Windows `\r\n`，类 Unix `\n`。
#[must_use]
pub const fn shell_line_ending() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "\r\n"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "\n"
    }
}

/// 平台 Shell 命令构造（cfg 集中于本 crate，NFR-101）：
/// Windows 用 `cmd /C`，类 Unix 用 `sh -c`——测试与其他 crate 经此构造，不自行分支。
#[must_use]
pub fn shell_command(script: &str) -> std::process::Command {
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", script]);
        configure_child_window(&mut command);
        command
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", script]);
        command
    }
}

/// 平台延时命令（超时类用例共用，cfg 集中于本 crate）：Windows 用 `ping` 轮询，
/// 类 Unix 用 `sleep`。
///
/// 秒级粒度，`0` 按 1 秒处理；Windows 的 `ping -n N` 实际墙钟约 `N-1` 秒，
/// 调用方只应把它当作“明显长于被测超时”的延时，不得用于精确计时。
#[must_use]
pub fn sleep_command(seconds: u64) -> std::process::Command {
    let seconds = seconds.max(1);
    #[cfg(target_os = "windows")]
    {
        shell_command(&format!("ping -n {seconds} 127.0.0.1 > NUL"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        shell_command(&format!("sleep {seconds}"))
    }
}

/// 平台延时命令的 shell 文本（与 [`sleep_command`] 同源）：用于需要命令字符串的场景
/// （如把延时命令写入 Hook 配置）。cfg 仍集中于本 crate（NFR-101）。
#[must_use]
pub fn sleep_command_text(seconds: u64) -> String {
    let seconds = seconds.max(1);
    #[cfg(target_os = "windows")]
    {
        format!("ping -n {seconds} 127.0.0.1 > NUL")
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("sleep {seconds}")
    }
}

/// 让即将启动的子进程成为**新进程组的组长**（FR-409、§10.2）。
///
/// Unix 经 `std::os::unix::process::CommandExt::process_group(0)`（std 对 `setpgid(0, 0)`
/// 的封装，不引入 libc 依赖）；此后 [`terminate_tree`] 可用负 PID 向整组发信号，父进程
/// 退出不会让孙进程逃逸。Windows 无进程组语义，子进程树由 `taskkill /T` 处理，
/// 本函数为空操作。
///
/// 调用点：`whcode-runtime` 的 worker 在 `spawn` 之前调用（平台差异只在此 crate，
/// NFR-101）。失效条件：子进程自行 `setsid` 或再次 `setpgid` 脱离后，组终止不再覆盖它。
pub fn configure_child_process_group(command: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        // Windows：零操作；参数绑定保留以表明签名跨平台一致（不是遗漏）。
        let _ = command;
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
}

/// 抑制即将启动的子进程的窗口（Windows 控制台闪窗问题；1.100 起 std 收敛）。
///
/// 背景：验收宿主上 GUI（windows 子系统）主进程 spawn 控制台子进程
/// （`cmd`／`taskkill`／`tasklist`／`powershell`／运行时 shell 与解释器）时，
/// 每次调用都会短暂弹出控制台窗口。本函数按 Win32 口径双保险：
/// `CommandExt::show_window(SW_HIDE)` 设置 STARTUPINFO.wShowWindow（Rust 1.100
/// 稳定，覆盖 GUI 子进程的首窗），并叠加 `CREATE_NO_WINDOW` 创建标志（控制台
/// 子进程不创建控制台窗口，stdio 经管道不受影响）。非 Windows 为空操作，
/// 调用点无需 cfg（平台差异只在此 crate，NFR-101）。
///
/// 调用点：本 crate 内的无头命令与 `whcode-runtime`／`whcode-mcp` 的子进程
/// spawn 之前；交互式前端（TUI/CUI）子进程继承父控制台，不需要调用。
/// 视觉效果（GUI 宿主下无闪窗）属 GUI 验收人工项，见 ADR-069 复审条件。
pub fn configure_child_window(command: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Win32 ShowWindow 的 SW_HIDE；`show_window` 于 Rust 1.100 稳定（ADR-069）。
        const SW_HIDE: u16 = 0;
        // CREATE_NO_WINDOW：控制台子进程不创建控制台窗口（0x08000000）。
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.show_window(SW_HIDE);
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = command;
    }
}

/// 进程组终止的默认宽限：TERM 送达后等待整组退出的上限，超时升级为 KILL。
#[cfg(not(target_os = "windows"))]
const GROUP_TERM_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// 组存活探测的轮询间隔（有界轮询，不创建线程）。
#[cfg(not(target_os = "windows"))]
const GROUP_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// `kill` 的参数：`-s <信号> -- -<PGID>`。
///
/// `--` 必须出现在负 PID 之前，否则 `-1234` 会被 `kill` 当作信号编号或未知选项，
/// 而不是“整个进程组”这一操作数。参数经 `Command::args` 以 argv 直传，不经过 shell，
/// 因而不存在命令拼接与注入面。
#[cfg(not(target_os = "windows"))]
fn kill_group_args(signal: &str, pgid: u32) -> [String; 4] {
    [
        "-s".to_string(),
        signal.to_string(),
        "--".to_string(),
        format!("-{pgid}"),
    ]
}

/// 判定 `kill` 的失败是否只是“目标不存在”（ESRCH）。
///
/// 只把这一情形视为幂等成功；权限（EPERM）、用法错误等其他失败一律向上报告，不猜测。
/// 判据是 `kill` 工具 stderr 的英文措辞——验收环境为 C locale；若被本地化，则按失败上报。
#[cfg(not(target_os = "windows"))]
fn is_no_such_process(stderr: &str) -> bool {
    stderr.to_ascii_lowercase().contains("no such process")
}

/// 向进程组发信号（TERM／KILL／0）。目标不存在时视为幂等成功。
///
/// # Errors
///
/// `kill` 不可用、信号被系统拒绝（权限、用法）时返回 `io_error`，消息附 stderr 尾部。
#[cfg(not(target_os = "windows"))]
fn signal_process_group(pgid: u32, signal: &str) -> Result<(), whcode_domain::WhError> {
    let output = std::process::Command::new("kill")
        .args(kill_group_args(signal, pgid))
        .output()
        .map_err(|err| {
            whcode_domain::WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "无法执行系统 kill（进程组 {pgid} 未被终止）：{err}；\
                     请确认 PATH 包含系统 kill 命令"
                ),
            )
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if is_no_such_process(&stderr) {
        return Ok(());
    }
    Err(whcode_domain::WhError::new(
        whcode_domain::ErrorCode::IoError,
        format!(
            "向进程组 {pgid} 发送 {signal} 失败（退出码 {}，stderr：{stderr}）；\
             请确认该组仍属当前用户会话，或改为逐个 PID 回收",
            output.status.code().unwrap_or(-1)
        ),
    ))
}

/// 进程组是否仍有成员（僵尸进程仍占用该组，故计为存活）。
#[cfg(not(target_os = "windows"))]
fn process_group_alive(pgid: u32) -> bool {
    std::process::Command::new("kill")
        .args(kill_group_args("0", pgid))
        .output()
        .is_ok_and(|output| output.status.success())
}

/// 有界轮询等待整组退出（不创建线程、不预分配缓冲）。
#[cfg(not(target_os = "windows"))]
fn wait_process_group_gone(pgid: u32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if !process_group_alive(pgid) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(GROUP_POLL_INTERVAL);
    }
}

/// 校验可作为进程组目标的 PID。
///
/// `0` 在 `kill` 语义中代表“调用者所在进程组”（会误杀自身所在组），`> i32::MAX`
/// 超出 `pid_t` 可表示范围而必然被 `kill` 拒绝——两者都提前报错并给出有效范围。
#[cfg(not(target_os = "windows"))]
fn ensure_group_target(pid: u32) -> Result<(), whcode_domain::WhError> {
    if pid == 0 || pid > i32::MAX as u32 {
        return Err(whcode_domain::WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "PID {pid} 不能作为进程组目标（有效范围 1..={}）：PID 0 表示调用者自身进程组",
                i32::MAX
            ),
        ));
    }
    Ok(())
}

/// 终止**进程组**：先发 TERM，宽限期内未退出再发 KILL（FR-409、§10.2）。
///
/// Unix：`kill -s TERM/KILL -- -<pid>`，要求调用方启动时已把该进程建成组长
/// （见 [`configure_child_process_group`]）。Windows 无进程组语义，本函数转 `taskkill /T`。
///
/// 幂等：目标进程组已不存在时不报错（“无残留”已是目标状态）；权限、参数等其他失败
/// 返回 `io_error`，消息附 stderr 与可操作建议。KILL 送达即返回——若组内只剩已终止
/// 但尚未被回收的僵尸进程，组仍然“存在”，残留判据属于调用方回收（`wait`）之后的
/// 逐 PID 探测（Check 201）。
///
/// # Errors
///
/// PID 非法、`kill`／`taskkill` 不可用或信号被系统拒绝时返回 `io_error`。
pub fn term_process_group(pid: u32) -> Result<(), whcode_domain::WhError> {
    #[cfg(target_os = "windows")]
    {
        terminate_tree(pid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        ensure_group_target(pid)?;
        signal_process_group(pid, "TERM")?;
        if wait_process_group_gone(pid, GROUP_TERM_GRACE) {
            return Ok(());
        }
        signal_process_group(pid, "KILL")
    }
}

/// 终止子进程树并保留 stderr 尾部（T109、FR-409、§10.2）。
///
/// Windows：`taskkill /T /F /PID`（Job Object 语义的 std 等价路径，ADR-019 同口径
/// 的零依赖决策）；Unix（含 BSD）：按进程组终止，见 [`term_process_group`]——前提是
/// 启动前调用过 [`configure_child_process_group`]。`stderr_tail` 由调用方在终止前读取
/// （worker 已保留尾部）。
///
/// # Errors
///
/// PID 无效、`taskkill`／`kill` 失败时返回 `io_error`（错误含平台说明与 stderr 尾部）。
pub fn terminate_tree(pid: u32) -> Result<(), whcode_domain::WhError> {
    #[cfg(target_os = "windows")]
    {
        // 先挡住无效 PID：下文的“已不存在即成功”不能把无效参数洗成成功。
        if pid == 0 || pid > i32::MAX as u32 {
            return Err(whcode_domain::WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "taskkill 参数非法：PID {pid} 超出有效范围 1..={}（PID 0 表示调用者自身进程组）",
                    i32::MAX
                ),
            ));
        }
        let mut command = std::process::Command::new("taskkill");
        configure_child_window(&mut command);
        let output = command
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .output()
            .map_err(|err| {
                whcode_domain::WhError::new(
                    whcode_domain::ErrorCode::IoError,
                    format!("taskkill 失败：{err}"),
                )
            })?;
        if output.status.success() {
            return Ok(());
        }
        // 幂等（2026-11-15，ARM64 runner 实测）：`taskkill /T` 先杀父进程，再逐个杀子进程；
        // 期间若某子进程自行退出，taskkill 会以 255 报 “There is no running instance of the
        // task.”——目标已不存在即已是目标状态，不能算失败。判定用 `tasklist` 复核，而不是
        // 按错误文本匹配（文本随系统语言变化）。`process_exists` 自身出错时仍报原错误，
        // 不把“查不清”当成“已不存在”。
        if matches!(process_exists(pid), Ok(false)) {
            return Ok(());
        }
        Err(whcode_domain::WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "taskkill 非零退出：{}（stderr 尾部：{}）",
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stderr)
            ),
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        term_process_group(pid)
    }
}

/// 判断进程是否仍存在（Check 201：终止后零残留验证）。
///
/// Windows 经 `tasklist` 查询；Unix（含 BSD）经 `kill -s 0 -- <pid>` 探测：只有明确的
/// “No such process”才判为不存在，权限等其他失败按错误上报——调用方不得把 `Err`
/// 当作“进程不存在”。
///
/// # Errors
///
/// 查询命令不可用、PID 非法或失败原因无法判定时返回 `io_error`。
pub fn process_exists(pid: u32) -> Result<bool, whcode_domain::WhError> {
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("tasklist");
        configure_child_window(&mut command);
        let output = command
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .map_err(|err| {
                whcode_domain::WhError::new(
                    whcode_domain::ErrorCode::IoError,
                    format!("tasklist 不可用：{err}"),
                )
            })?;
        let text = String::from_utf8_lossy(&output.stdout);
        // CSV 首个数据行形如 `"image","1234","Console","1","12,345 K"`；
        // 无匹配时 tasklist 输出本地化提示（无 PID 列）。
        Ok(text.lines().any(|line| {
            line.split(',')
                .nth(1)
                .is_some_and(|field| field.trim_matches('"') == pid.to_string())
        }))
    }
    #[cfg(not(target_os = "windows"))]
    {
        if pid == 0 || pid > i32::MAX as u32 {
            return Err(whcode_domain::WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("PID {pid} 不是有效进程号（有效范围 1..={}）", i32::MAX),
            ));
        }
        let target = pid.to_string();
        let output = std::process::Command::new("kill")
            .args(["-s", "0", "--", target.as_str()])
            .output()
            .map_err(|err| {
                whcode_domain::WhError::new(
                    whcode_domain::ErrorCode::IoError,
                    format!(
                        "无法执行系统 kill 探测进程 {pid}（不视为“不存在”）：{err}；\
                         请确认 PATH 包含系统 kill 命令"
                    ),
                )
            })?;
        if output.status.success() {
            return Ok(true);
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if is_no_such_process(&stderr) {
            return Ok(false);
        }
        Err(whcode_domain::WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!(
                "探测进程 {pid} 失败（退出码 {}，stderr：{stderr}）：\
                 无法区分“不存在”与“无权限”，不猜测",
                output.status.code().unwrap_or(-1)
            ),
        ))
    }
}

/// 列出某进程的**直接**子进程 PID（Check 201：零残留验证）。
///
/// Windows 经 PowerShell `Get-CimInstance Win32_Process` 查询；类 Unix（含 BSD）经
/// `ps -ax -o pid,ppid` 全表枚举后按父 PID 过滤（2026-10-31 用户指令解除 BSD 延后，
/// 此前该路径返回结构化“延后”错误）。返回值可能为空（进程尚无子进程）。
///
/// # Errors
///
/// 查询工具不可用、输出无法解析时返回 `io_error`。
pub fn child_pids(pid: u32) -> Result<Vec<u32>, whcode_domain::WhError> {
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | Select-Object -ExpandProperty ProcessId"
        );
        let mut command = std::process::Command::new("powershell");
        configure_child_window(&mut command);
        let output = command
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|err| {
                whcode_domain::WhError::new(
                    whcode_domain::ErrorCode::IoError,
                    format!("powershell 不可用：{err}"),
                )
            })?;
        if !output.status.success() {
            return Err(whcode_domain::WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "子进程查询失败：{}（stderr 尾部：{}）",
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stderr)
                ),
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut pids: Vec<u32> = text
            .split_whitespace()
            .filter_map(|token| token.trim().parse::<u32>().ok())
            .collect();
        pids.sort_unstable();
        pids.dedup();
        Ok(pids)
    }
    #[cfg(not(target_os = "windows"))]
    {
        // `ps -ax -o pid,ppid`：Linux（procps）与 BSD（FreeBSD/NetBSD/OpenBSD/
        // DragonFly）通用。`-a`+`-x` 全表枚举（含无 tty 进程——FreeBSD 的 `-e` 语义
        // 不同，run 41274057966 实测只开 `-e` 未列出无 tty 子进程）。**不用 `=` 表头
        // 抑制**：run 41290577560 诊断证实 `-o pid=,ppid=` 在 NetBSD 输出畸形单列
        // （首行字面 `,ppid=`、裸 PID 无 PPID、仅 24 行——`=` 抑制逗号列表不被
        // NetBSD 正确处理），故用 `pid,ppid`（带表头行，解析时跳过非数字行）。
        // 表头行 `PID PPID` 解析失败即跳过；数据行 `pid ppid` 顺序无关匹配（等号
        // 形式在部分 ps 实现按内部列序输出，故用“哪个字段等于被查父 PID、另一个
        // 即子 PID”的判据）。解析失败按错误上报，不猜测、不以空表冒充。
        let output = std::process::Command::new("ps")
            .args(["-ax", "-o", "pid,ppid"])
            .output()
            .map_err(|err| {
                whcode_domain::WhError::new(
                    whcode_domain::ErrorCode::IoError,
                    format!("ps 不可用，无法枚举子进程：{err}"),
                )
            })?;
        if !output.status.success() {
            return Err(whcode_domain::WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!(
                    "子进程枚举失败：{}（stderr 尾部：{}）",
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stderr)
                ),
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut pids: Vec<u32> = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let pid_col: u32 = fields.next()?.parse().ok()?;
                let ppid_col: u32 = fields.next()?.parse().ok()?;
                // `-o pid,ppid` 列序固定（POSIX 按指定列输出）：第一列 pid、第二列
                // ppid。只按 **ppid 列** 匹配被查父——不能用“任一字段等于被查父”
                // 的顺序无关判据：对“被查进程自身”那一行（`pid ppid=其父`），
                // `first == pid` 会把**其父进程**误判为子进程（run 41321154622
                // FreeBSD process_cleanup 实证：sh 的父进程被当作孙进程，测试进程
                // 恒“存在”，`wait_until_gone` 假失败）。列序固定则 ppid 列即父。
                if ppid_col == pid { Some(pid_col) } else { None }
            })
            .collect();
        pids.sort_unstable();
        pids.dedup();
        Ok(pids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_matches_target_platform() {
        let policy = termination_policy_for();
        if cfg!(target_os = "windows") {
            assert!(policy.kills_tree);
            assert!(!policy.uses_process_group);
            assert!(policy.note.contains("Windows"));
        } else if cfg!(any(
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        )) {
            assert!(policy.kills_tree && policy.uses_process_group);
        } else {
            assert!(!policy.kills_tree);
        }
    }

    /// T109：Windows 上 taskkill 路径可用（对无效 PID 返回结构化错误不 panic）。
    #[test]
    fn terminate_tree_reports_invalid_pid_as_error() {
        // 本机（Windows）：taskkill 对无效 PID 非零退出 → Err；其他平台：目标校验拒绝。
        let err = terminate_tree(u32::MAX).expect_err("无效 PID 必须返回错误而非 panic");
        assert_eq!(err.code, whcode_domain::ErrorCode::IoError, "{err}");
        if cfg!(target_os = "windows") {
            assert!(err.to_string().contains("taskkill"), "{err}");
        }
    }

    /// Check 201：自进程存在性可查询（其他平台返回“延后”错误而非伪结论）。
    #[test]
    fn process_exists_probes_current_process() {
        match process_exists(std::process::id()) {
            Ok(exists) => assert!(exists, "本进程必须存在"),
            Err(err) => assert!(err.message.contains("延后"), "非实现错误须写明延后：{err}"),
        }
    }

    /// 窗口抑制（ADR-069）：SW_HIDE + CREATE_NO_WINDOW 双保险不得破坏 stdio 管道——
    /// spawn 成功、退出码为零、stdout 仍可完整收集。仅 Windows 编译（其余平台为
    /// 空操作，spawn 路径由进程组与存在性用例覆盖）。
    #[cfg(target_os = "windows")]
    #[test]
    fn configure_child_window_spawn_keeps_piped_output() {
        use std::process::Stdio;

        let mut command = shell_command("echo WHCODE_WINDOW_OK");
        configure_child_window(&mut command);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let output = command
            .spawn()
            .expect("窗口抑制后启动")
            .wait_with_output()
            .expect("收集输出");
        assert!(output.status.success(), "退出码非零");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("WHCODE_WINDOW_OK"),
            "stdout 未经管道返回"
        );
    }

    /// 命令构造：`--` 必须排在负 PID 之前，否则 `-4321` 会被 `kill` 当作信号编号或选项。
    ///
    /// Windows 无 `kill`（走 `taskkill`），该路径在 Windows 编译期剔除。
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn kill_group_args_terminate_option_parsing_before_negative_pid() {
        assert_eq!(kill_group_args("TERM", 4321).join(" "), "-s TERM -- -4321");
        assert_eq!(kill_group_args("KILL", 4321).join(" "), "-s KILL -- -4321");
        assert_eq!(kill_group_args("0", 99).join(" "), "-s 0 -- -99");
    }

    /// 幂等回归（2026-11-15，ARM64 runner 实测 `taskkill` 255）：目标已不存在时，
    /// 终止必须报成功——这正是“整树终止途中子进程自行退出”的真实竞态形态。
    #[test]
    fn terminate_tree_is_idempotent_when_target_already_gone() {
        let mut command = sleep_command(30);
        configure_child_process_group(&mut command);
        let mut child = command.spawn().expect("配置进程组后启动");
        let pid = child.id();
        terminate_tree(pid).expect("首次终止必须成功");
        let _waited = child.wait();
        assert!(
            wait_until_gone(pid, std::time::Duration::from_secs(10)),
            "首次终止后不得残留"
        );
        terminate_tree(pid).expect("目标已不存在时再次终止必须幂等成功");
    }

    /// 进程组目标校验（纯逻辑）：0（调用者自身进程组）与超出 `pid_t` 的值必须被拒绝。
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn process_group_target_rejects_zero_and_overflow() {
        for pid in [0u32, i32::MAX as u32 + 1, u32::MAX] {
            let err = ensure_group_target(pid).expect_err("非法进程组目标必须被拒绝");
            assert_eq!(
                err.code,
                whcode_domain::ErrorCode::IoError,
                "PID {pid}：{err}"
            );
            assert!(
                err.message.contains("不能作为进程组目标"),
                "PID {pid}：{err}"
            );
        }
        ensure_group_target(1).expect("PID 1 是合法数值（是否可信号取决于权限）");
    }

    /// Check 109／201（平台侧）：配置进程组后仍能正常启动，且整树终止后无残留。
    ///
    /// 两个分支在各自平台真实执行：Windows 走 `taskkill /T`，Unix 走 `kill` 到负 PID。
    #[test]
    fn configured_child_is_terminable_and_leaves_no_residue() {
        let mut command = sleep_command(30);
        configure_child_process_group(&mut command);
        let mut child = command.spawn().expect("配置进程组后启动");
        let pid = child.id();
        assert!(
            process_exists(pid).expect("查询子进程"),
            "子进程 {pid} 启动后必须存在（阳性对照）"
        );
        terminate_tree(pid).expect("终止子进程树/组");
        let _waited = child.wait();
        assert!(
            wait_until_gone(pid, std::time::Duration::from_secs(10)),
            "父进程 {pid} 终止后不应存在（残留）"
        );
    }

    /// Check 109／201（BSD 侧）：进程组终止覆盖**孙进程**，整组回收后零残留。
    ///
    /// Windows 由 `tests/stability/test_process_cleanup.rs` 用 `cmd → ping` 真树验证；
    /// 本用例只在 Unix 编译（BSD CI 的 `cargo test -p whcode-platform` 会执行）：
    /// shell 自己打印后台 `sleep` 的 PID，终止进程组后逐 PID 断言父与孙都不存在。
    /// 阳性对照先断言孙进程确实存在，避免“零残留”来自根本没启动。
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn process_group_termination_kills_grandchild_and_leaves_no_residue() {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;

        let mut command = shell_command("sleep 60 & echo $!; wait");
        command.stdout(Stdio::piped());
        configure_child_process_group(&mut command);
        let mut child = command.spawn().expect("启动带孙进程的测试进程");
        let group = child.id();
        let stdout = child.stdout.take().expect("stdout 管道");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("读取孙进程 PID");
        let grandchild: u32 = line.trim().parse().expect("孙进程 PID 必须是整数");
        assert!(
            process_exists(grandchild).expect("查询孙进程"),
            "阳性对照失败：孙进程 {grandchild} 必须存在"
        );
        terminate_tree(group).expect("终止进程组");
        let _waited = child.wait();
        assert!(
            wait_until_gone(group, std::time::Duration::from_secs(10)),
            "进程组组长 {group} 终止后不应存在（残留）"
        );
        assert!(
            wait_until_gone(grandchild, std::time::Duration::from_secs(10)),
            "孙进程 {grandchild} 在整组终止后不应存在（残留）"
        );
    }

    /// 有界轮询直到进程消失；探测失败直接 panic——不得把 `Err` 当作“不存在”。
    fn wait_until_gone(pid: u32, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match process_exists(pid) {
                Ok(false) => return true,
                Ok(true) => {}
                Err(err) => panic!("探测进程 {pid} 失败：{err}"),
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Check 201：子进程枚举能看到刚启动的子进程，终止后消失。
    ///
    /// CI 环境（GitHub Windows runner）PowerShell 启动可达数秒；5 秒延时子进程可能在
    /// 首次枚举完成前已退出。用 30 秒延时并在 30 秒窗口内轮询，避免把“枚举慢”误判为
    /// “未列出子进程”。类 Unix 走 `ps` 全表枚举（2026-10-31 起），枚举失败即失败，
    /// 不再有“延后”跳过路径。
    #[test]
    fn child_pids_lists_spawned_child_and_lifecycle_is_observable() {
        let mut child = sleep_command(30).spawn().expect("启动子进程");
        let pid = child.id();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let pids = loop {
            match child_pids(std::process::id()) {
                Ok(list) => {
                    if list.contains(&pid) {
                        break list;
                    }
                    if std::time::Instant::now() >= deadline {
                        break list;
                    }
                }
                Err(err) => panic!("子进程枚举失败，零残留判据无从成立：{err}"),
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        };
        // 诊断：FreeBSD VM 上 ps 枚举未见子进程（run 41274057966 与 41286535291 同败，
        // 前者用 `ps -eo`、后者用 `ps -ax -o` 均返回 []）。仅失败路径触发；打印原始 ps
        // 输出中与子/父 PID 相关的行、总行数与子进程存活探测，供 CI 日志定位根因。
        // 确认根因后移除本段。
        if !pids.contains(&pid) {
            let test_pid = std::process::id();
            eprintln!(
                "[child_pids-diag] test_pid={test_pid} child_pid={pid} child_pids={pids:?} 存活={:?}",
                process_exists(pid)
            );
            match std::process::Command::new("ps")
                .args(["-ax", "-o", "pid,ppid"])
                .output()
            {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let total = stdout.lines().count();
                    let relevant: Vec<&str> = stdout
                        .lines()
                        .filter(|l| {
                            l.contains(&test_pid.to_string()) || l.contains(&pid.to_string())
                        })
                        .collect();
                    let head: Vec<&str> = stdout.lines().take(3).collect();
                    eprintln!(
                        "[child_pids-diag] ps -ax -o pid=,ppid= 退出={} 总行={total} 首3行={head:?} 相关行：\n{}",
                        o.status.code().unwrap_or(-1),
                        relevant.join("\n")
                    );
                }
                Err(e) => eprintln!("[child_pids-diag] ps 调用失败：{e}"),
            }
        }
        assert!(pids.contains(&pid), "应列出子进程 {pid}：{pids:?}");
        // 防回归（run 41321154622 FreeBSD process_cleanup 教训）：`ps -o pid,ppid`
        // 的顺序无关解析会把“被查进程自身那一行”（`pid=被查父 ppid=其父`）误判为
        // 返回**其父进程**——于是 child_pids(test_pid) 会混入 cargo 主进程 PID，
        // 集成测试把它当“孙进程”检查，恒“存在”而假失败（6650 残留）。此处决定性
        // 断言：Unix 下用 `ps -o ppid=` 取 test 进程的父 PID，child_pids 不得返回它。
        #[cfg(not(target_os = "windows"))]
        {
            let test_pid = std::process::id();
            let pp = std::process::Command::new("ps")
                .args(["-o", "ppid=", "-p", &test_pid.to_string()])
                .output()
                .expect("ps 可取父 PID");
            let parent_pid: u32 = String::from_utf8_lossy(&pp.stdout)
                .split_whitespace()
                .next()
                .and_then(|t| t.parse().ok())
                .expect("ps 父 PID 可解析");
            assert!(
                !pids.contains(&parent_pid),
                "child_pids 不应返回被查进程的父进程 {parent_pid}（旧解析误判根因）：{pids:?}"
            );
        }
        assert!(
            process_exists(pid).expect("查询子进程"),
            "子进程 {pid} 应存在"
        );
        let _killed = child.kill();
        let _waited = child.wait();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut gone = false;
        while std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if !process_exists(pid).unwrap_or(true) {
                gone = true;
                break;
            }
        }
        assert!(gone, "子进程 {pid} 终止后不应存在");
    }
}
