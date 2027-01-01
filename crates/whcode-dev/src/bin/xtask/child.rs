//! 子进程执行与超时回收（T457 共用件；`tui-smoke`／`web-smoke` 复用）。
//!
//! 判定逻辑在调用方，本模块只负责“启动、限时、回收、取流”。stdin 一律接
//! `/dev/null`：冒烟判定不依赖交互输入，接 null 让本地与 CI（无 TTY）行为一致。
//! 超时按 `try_wait` 轮询实现（25 ms 粒度），超时即 `kill`＋回收，不留孤儿进程
//! （资源铁律：RAII 回收，无无界累积）。
//!
//! 两根管道在等待之前先交给读取线程：子进程输出超过管道容量时不会阻塞在写端。
//! 2026-12-04 CI 实测：`tar -tf` 列出 llvm-mingw 归档的数千成员，旧实现先等退出再读流，
//! 管道塞满后 tar 永久阻塞，600 s 预算被耗尽（codeql analyze-rust 因此判红）。

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// 一次子进程调用的结果。
pub(crate) struct Outcome {
    /// 正常退出码；被信号终止时为 `None`。
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    /// 仅 `web-smoke`（会话种子失败诊断）读取，故随同一特性编译。不用条件属性改写 allow：
    /// 分层门禁把该属性名一律视为平台条件写法（NFR-101）。
    #[cfg(feature = "web-smoke")]
    pub(crate) stderr: String,
    /// 超时（未能在上限内退出）。
    pub(crate) timed_out: bool,
    /// 启动失败（可执行文件缺失、权限等）时的原因。
    pub(crate) spawn_error: Option<String>,
}

/// 启动 `exe` 运行 `args`，最多等待 `timeout`；超时即终止并回收。
#[must_use]
pub(crate) fn run(exe: &Path, args: &[String], timeout: Duration) -> Outcome {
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
    // 先接管两根管道再等待：子进程写满管道时不会被阻塞（tar -tf 大列表曾把 600 s 预算
    // 耗成超时）。读取线程有界：保留前 MAX_STREAM 字节，其余读后丢弃，既不无界增长也不
    // 让写端死等。读取线程随本次调用创建、随 join 回收（多为 2 个，无常驻线程）。
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out_reader = out_pipe.map(|mut pipe| std::thread::spawn(move || drain_bounded(&mut pipe)));
    let err_reader = err_pipe.map(|mut pipe| std::thread::spawn(move || drain_bounded(&mut pipe)));
    let (code, timed_out, spawn_error) = match wait_with_timeout(&mut child, timeout) {
        Ok(code) => (code, false, None),
        Err(err) if err == TIMEOUT => {
            terminate(&mut child);
            (None, true, None)
        }
        Err(err) => {
            terminate(&mut child);
            (None, false, Some(err))
        }
    };
    let stdout = out_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    #[cfg(feature = "web-smoke")]
    let stderr = err_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    #[cfg(not(feature = "web-smoke"))]
    {
        let _err_reader = err_reader;
    }
    Outcome {
        code,
        stdout,
        #[cfg(feature = "web-smoke")]
        stderr,
        timed_out,
        spawn_error,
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
    let _killed = child.kill();
    let _waited = child.wait();
}

/// 持续读取一根管道直到 EOF：保留前 `MAX_STREAM` 字节，超出部分读后丢弃
/// （写端不因管道容量受限而阻塞，内存仍受上限约束）。无效 UTF-8 按替换字符保留。
fn drain_bounded(pipe: &mut impl Read) -> String {
    let limit = MAX_STREAM as usize;
    let mut kept: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(read) => {
                let room = limit.saturating_sub(kept.len());
                if room > 0 {
                    kept.extend_from_slice(&buf[..read.min(room)]);
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// 单条流读取上限：冒烟输出很小，上限只作失控保护。
const MAX_STREAM: u64 = 4 << 20;

/// 长驻进程句柄（供 `web-smoke` 轮询 `serve` 并在结束时回收）。
#[cfg(feature = "web-smoke")]
pub(crate) struct Daemon {
    child: Child,
}

#[cfg(feature = "web-smoke")]
impl Daemon {
    /// 启动一个长驻子进程，stdout／stderr 各一根管道。
    pub(crate) fn spawn(exe: &Path, args: &[String]) -> Result<Self, String> {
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
    pub(crate) fn poll(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }

    /// 已退出时取回 stdout／stderr 文本；未退出返回空串。
    pub(crate) fn drain(&mut self) -> (String, String) {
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
    pub(crate) fn stop(&mut self) -> (bool, String) {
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
pub(crate) fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 失败路径回归：子进程输出超过管道容量时不得死等（2026-12-04 codeql analyze-rust
    /// 因 `tar -tf` 列表塞满管道、旧实现先等退出再读流而 600 s 超时判红）。
    ///
    /// 用真实 tar 归档复现：1200 条长名成员 → 列表约 150 KB，超过 Windows／Unix 的管道
    /// 容量。修复前本用例会在 30 s 超时后 `timed_out = true` 而失败；修复后正常退出。
    #[test]
    fn large_child_output_does_not_deadlock() {
        let dir = temp_dir("child-pipe");
        std::fs::create_dir_all(&dir).expect("创建临时目录");
        for index in 0..1200 {
            let name = format!("{index:04}-{}.txt", "a".repeat(120));
            std::fs::write(dir.join(name), b"x").expect("写成员文件");
        }
        let archive = dir.join("listing.tar");
        let tar = crate::setup_windows_llvm::system_tar();
        let created = run(
            &tar,
            &[
                "-cf".to_string(),
                archive.display().to_string(),
                "-C".to_string(),
                dir.display().to_string(),
                ".".to_string(),
            ],
            Duration::from_secs(60),
        );
        assert_eq!(created.code, Some(0), "创建归档失败：{}", created.stdout);

        let listed = run(
            &tar,
            &["-tf".to_string(), archive.display().to_string()],
            Duration::from_secs(30),
        );
        assert!(!listed.timed_out, "大输出不得因管道塞满而超时");
        assert_eq!(listed.code, Some(0), "列成员失败：{}", listed.stdout);
        assert!(
            listed.stdout.len() > 64 * 1024,
            "列表应超过管道容量（防测试空转）：{} 字节",
            listed.stdout.len()
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }
}
