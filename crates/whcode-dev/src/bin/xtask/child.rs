//! 子进程执行与超时回收（T457 共用件；`tui-smoke`／`web-smoke` 复用）。
//!
//! 判定逻辑在调用方，本模块只负责“启动、限时、回收、取流”。stdin 一律接
//! `/dev/null`：冒烟判定不依赖交互输入，接 null 让本地与 CI（无 TTY）行为一致。
//! 超时按 `try_wait` 轮询实现（25 ms 粒度），超时即 `kill`＋回收，不留孤儿进程
//! （资源铁律：RAII 回收，无无界累积）。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// 一次子进程调用的结果。
pub struct Outcome {
    /// 正常退出码；被信号终止时为 `None`。
    pub code: Option<i32>,
    pub stdout: String,
    /// 仅 `web-smoke`（会话种子失败诊断）读取，故随同一特性编译。不用条件属性改写 allow：
    /// 分层门禁把该属性名一律视为平台条件写法（NFR-101）。
    #[cfg(feature = "web-smoke")]
    pub stderr: String,
    /// 超时（未能在上限内退出）。
    pub timed_out: bool,
    /// 启动失败（可执行文件缺失、权限等）时的原因。
    pub spawn_error: Option<String>,
}

/// 启动 `exe` 运行 `args`，最多等待 `timeout`；超时即终止并回收。
#[must_use]
pub fn run(exe: &Path, args: &[String], timeout: Duration) -> Outcome {
    let mut child = match Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return Outcome {
                code: None,
                stdout: String::new(),
                #[cfg(feature = "web-smoke")]
                stderr: String::new(),
                timed_out: false,
                spawn_error: Some(err.to_string()),
            };
        }
    };
    match wait_with_timeout(&mut child, timeout) {
        Ok(code) => collect(child, code, false, None),
        Err(err) if err == TIMEOUT => {
            terminate(&mut child);
            collect(child, None, true, None)
        }
        Err(err) => {
            terminate(&mut child);
            collect(child, None, false, Some(err))
        }
    }
}

const TIMEOUT: &str = "__timeout__";

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<Option<i32>, String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code()),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    return Err(TIMEOUT.to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => return Err(format!("等待进程失败：{err}")),
        }
    }
}

/// SIGKILL 等价终止并回收（`Child::kill` 在 Unix 下为 SIGKILL，在 Windows 下为
/// `TerminateProcess`）；调用方须自行说明“可停止且无残留”这一口径（ADR-116 §2.4）。
fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn collect(
    mut child: Child,
    code: Option<i32>,
    timed_out: bool,
    spawn_error: Option<String>,
) -> Outcome {
    let mut stdout = String::new();
    if let Some(handle) = child.stdout.as_mut() {
        let mut limited = handle.by_ref().take(MAX_STREAM);
        let _ = limited.read_to_string(&mut stdout);
    }
    #[cfg(feature = "web-smoke")]
    let stderr = {
        let mut text = String::new();
        if let Some(handle) = child.stderr.as_mut() {
            let _ = handle.by_ref().take(MAX_STREAM).read_to_string(&mut text);
        }
        text
    };
    Outcome {
        code,
        stdout,
        #[cfg(feature = "web-smoke")]
        stderr,
        timed_out,
        spawn_error,
    }
}

/// 单条流读取上限：冒烟输出很小，上限只作失控保护。
const MAX_STREAM: u64 = 4 << 20;

/// 长驻进程句柄（供 `web-smoke` 轮询 `serve` 并在结束时回收）。
#[cfg(feature = "web-smoke")]
pub struct Daemon {
    child: Child,
}

#[cfg(feature = "web-smoke")]
impl Daemon {
    /// 启动一个长驻子进程，stdout／stderr 各一根管道。
    pub fn spawn(exe: &Path, args: &[String]) -> Result<Self, String> {
        let child = Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("启动 {} 失败：{err}", exe.display()))?;
        Ok(Self { child })
    }

    /// 非阻塞查询：已退出返回 `Some(code)`（信号终止为 `None`），仍在运行返回 `None`。
    pub fn poll(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }

    /// 已退出时取回 stdout／stderr 文本；未退出返回空串。
    pub fn drain(&mut self) -> (String, String) {
        let mut stdout = String::new();
        let mut stderr = String::new();
        if let Some(handle) = self.child.stdout.as_mut() {
            let _ = handle.read_to_string(&mut stdout);
        }
        if let Some(handle) = self.child.stderr.as_mut() {
            let _ = handle.read_to_string(&mut stderr);
        }
        (stdout, stderr)
    }

    /// 终止并回收；返回“是否已退出”与可观测的退出形态。
    pub fn stop(&mut self) -> (bool, String) {
        let was_running = self.poll().is_none();
        if was_running {
            terminate(&mut self.child);
        }
        let code = self.child.wait().ok().and_then(|status| status.code());
        (true, exit_label(code))
    }
}

#[cfg(feature = "web-smoke")]
fn exit_label(code: Option<i32>) -> String {
    code.map_or_else(|| "terminated".to_string(), |code| code.to_string())
}

/// 生成 `prefix-<pid>-<纳秒>` 形态的临时工作目录（不自动删除；按仓库 §7.2 由
/// 清理工具回收 `whcode-*` 残留）。
pub fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}
