//! 管道式终端宿主（ADR-115／T443）：标准进程管道，无 PTY。
//!
//! GUI 只声明 [`whcode_gui::TerminalHost`]，本模块由装配根注入。约束（ADR-115）：
//! - 单会话上限 1；stdout／stderr 各一个读线程，最多 2 个；
//! - 输出经有界同步通道（容量 16）交付，慢消费者形成背压；
//! - 关闭即 `kill`＋`wait`，不持久化输出、不写事件与审计；
//! - 不支持 PTY 与 ANSI 屏幕（交互式 TUI 程序明确不可用）。

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use whcode_domain::{ErrorCode, WhError};
use whcode_gui::{TerminalEvent, TerminalHost, TerminalSender, TerminalSession};

/// 管道式终端宿主。
pub(crate) struct PipeTerminalHost {
    root: PathBuf,
}

impl PipeTerminalHost {
    /// 以工作区根作为 shell 的初始目录。
    #[must_use]
    pub(crate) fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl TerminalHost for PipeTerminalHost {
    fn open(&self, output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError> {
        let mut command = whcode_platform::interactive_shell_command();
        command
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("启动 shell 失败：{err}")))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        // 两个读线程共享“剩余流数”：最后一个 EOF 的线程交付 exited=true 并关闭通道。
        let remaining = Arc::new(AtomicUsize::new(2));
        if let Some(stdout) = stdout {
            spawn_reader(stdout, output.clone(), remaining.clone());
        }
        if let Some(stderr) = stderr {
            spawn_reader(stderr, output.clone(), remaining);
        }
        Ok(Box::new(PipeTerminalSession {
            child,
            stdin,
            output,
        }))
    }
}

/// 读线程：逐行发送（短命令即时可见），EOF 时递减剩余流数；最后一个负责
/// `exited` 与 `close`。
fn spawn_reader<R: std::io::Read + Send + 'static>(
    stream: R,
    output: TerminalSender,
    remaining: Arc<AtomicUsize>,
) {
    std::thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if !output.send(TerminalEvent {
                lines: vec![line],
                truncated: false,
                exited: false,
            }) {
                return;
            }
        }
        if remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _ = output.send(TerminalEvent {
                lines: Vec::new(),
                truncated: false,
                exited: true,
            });
            output.close();
        }
    });
}

struct PipeTerminalSession {
    child: Child,
    stdin: Option<ChildStdin>,
    output: TerminalSender,
}

impl TerminalSession for PipeTerminalSession {
    fn write_line(&mut self, line: &str) -> Result<(), WhError> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(WhError::new(ErrorCode::InvalidState, "终端输入不可用"));
        };
        let mut payload = String::with_capacity(line.len() + 2);
        payload.push_str(line);
        payload.push_str(whcode_platform::shell_line_ending());
        stdin
            .write_all(payload.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|err| WhError::new(ErrorCode::IoError, format!("写入终端失败：{err}")))
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn close(&mut self) {
        {
            let _value = self.child.kill();
        }
        {
            let _value = self.child.wait();
        }
        self.stdin = None;
        self.output.close();
    }
}

impl Drop for PipeTerminalSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// ADR-115：真实 shell 执行 `echo` 并回传输出；关闭后进程回收。
    #[test]
    fn pipe_terminal_runs_command_and_closes() {
        let dir = std::env::temp_dir();
        let host = PipeTerminalHost::new(dir);
        let (channel, sender) = whcode_gui::TerminalChannel::pair();
        let mut session = host.open(sender).expect("启动 shell");
        session
            .write_line("echo whcode-terminal-ok")
            .expect("写入命令");
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut text = String::new();
        while Instant::now() < deadline {
            while let Some(event) = channel.try_next() {
                for line in event.lines {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
            if text.contains("whcode-terminal-ok") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(text.contains("whcode-terminal-ok"), "实际输出：{text}");
        session.close();
        assert!(!session.is_running(), "关闭后子进程必须回收");
    }
}
