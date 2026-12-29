//! TUI 终端面板（z.M.062／ADR-115）：与 GUI side pane Terminal 同源的管道式 shell。
//!
//! 端口类型在 `whcode_app::terminal`（装配根注入 [`TerminalHost`]）；本模块只管
//! 面板的瞬态状态与有界缓冲：行数 ≤ [`TERMINAL_BUFFER_LINES`] 且字节 ≤
//! [`TERMINAL_BUFFER_BYTES`]（超限丢最旧并置截断；单行超预算按字符边界截断），
//! 每次排空最多 [`TERMINAL_DRAIN_LINES`] 行。单会话：关闭面板即回收会话。

use std::collections::VecDeque;

use whcode_app::terminal::{TerminalChannel, TerminalEvent, TerminalHost, TerminalSession};

/// 输出缓冲行数上限（与 GUI 同口径，ADR-115）。
pub(crate) const TERMINAL_BUFFER_LINES: usize = 500;
/// 输出缓冲字节上限（ADR-115 不变量：与行数同为上限）。
pub(crate) const TERMINAL_BUFFER_BYTES: usize = 64 * 1024;
/// 单次排空最多交付的行数（与 GUI 渲染上限同口径）。
pub(crate) const TERMINAL_DRAIN_LINES: usize = 200;

/// TUI 终端面板的瞬态状态（单会话；默认未打开）。
#[derive(Default)]
pub(crate) struct TerminalPanel {
    lines: VecDeque<String>,
    bytes: usize,
    truncated: bool,
    exited: bool,
    channel: Option<TerminalChannel>,
    session: Option<Box<dyn TerminalSession>>,
}

impl TerminalPanel {
    /// 面板是否已打开（有会话）。
    pub(crate) fn is_open(&self) -> bool {
        self.channel.is_some()
    }

    /// 打开会话；宿主缺失或启动失败返回可读错误（不伪造成功）。
    pub(crate) fn open(&mut self, host: &dyn TerminalHost) -> Result<(), String> {
        if self.is_open() {
            return Ok(());
        }
        let (channel, sender) = TerminalChannel::pair();
        match host.open(sender) {
            Ok(session) => {
                self.channel = Some(channel);
                self.session = Some(session);
                self.lines.clear();
                self.bytes = 0;
                self.truncated = false;
                self.exited = false;
                Ok(())
            }
            Err(err) => Err(err.to_string()),
        }
    }

    /// 关闭会话并清空缓冲（幂等）。
    pub(crate) fn close(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.close();
        }
        self.channel = None;
        self.lines.clear();
        self.bytes = 0;
        self.truncated = false;
        self.exited = false;
    }

    /// 写入一行；未打开或写入失败返回错误（显式失败，不静默丢弃输入）。
    pub(crate) fn write_line(&mut self, line: &str) -> Result<(), String> {
        let Some(session) = self.session.as_mut() else {
            return Err("终端未打开".to_string());
        };
        session.write_line(line).map_err(|err| err.to_string())
    }

    /// 排空输出（有界：每次最多 [`TERMINAL_DRAIN_LINES`] 行）；有新输出时返回 `true`。
    pub(crate) fn drain(&mut self) -> bool {
        let Some(channel) = self.channel.clone() else {
            return false;
        };
        let mut changed = false;
        for _ in 0..TERMINAL_DRAIN_LINES {
            let Some(event) = channel.try_next() else {
                break;
            };
            self.apply(&event);
            changed = true;
        }
        changed
    }

    /// 追加一条输出事件：行数／字节双上限，超限丢最旧并置截断。
    fn apply(&mut self, event: &TerminalEvent) {
        self.truncated |= event.truncated;
        for line in &event.lines {
            let mut line: &str = line;
            if line.len() > TERMINAL_BUFFER_BYTES {
                let mut end = TERMINAL_BUFFER_BYTES;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                line = &line[..end];
                self.truncated = true;
            }
            self.bytes += line.len();
            self.lines.push_back(line.to_string());
            while self.lines.len() > TERMINAL_BUFFER_LINES || self.bytes > TERMINAL_BUFFER_BYTES {
                if let Some(dropped) = self.lines.pop_front() {
                    self.bytes = self.bytes.saturating_sub(dropped.len());
                }
                self.truncated = true;
            }
        }
        if event.exited {
            self.exited = true;
        }
    }

    /// 缓冲行（渲染取尾部）。
    pub(crate) fn lines(&self) -> &VecDeque<String> {
        &self.lines
    }

    /// 是否已发生截断。
    pub(crate) fn truncated(&self) -> bool {
        self.truncated
    }

    /// 子进程是否已退出。
    pub(crate) fn exited(&self) -> bool {
        self.exited
    }

    /// 缓冲字节数（诊断与测试用）。
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use whcode_domain::WhError;

    struct FakeSession {
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
        sender: Option<whcode_app::terminal::TerminalSender>,
    }

    impl TerminalSession for FakeSession {
        fn write_line(&mut self, line: &str) -> Result<(), WhError> {
            self.written.borrow_mut().push(line.to_string());
            Ok(())
        }
        fn is_running(&mut self) -> bool {
            !self.closed.get()
        }
        fn close(&mut self) {
            self.closed.set(true);
            if let Some(sender) = self.sender.take() {
                sender.close();
            }
        }
    }

    /// 预置事件经发送端送入并记录写入行／关闭状态的宿主。
    struct FakeHost {
        events: Vec<TerminalEvent>,
        written: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<bool>>,
    }

    impl TerminalHost for FakeHost {
        fn open(
            &self,
            output: whcode_app::terminal::TerminalSender,
        ) -> Result<Box<dyn TerminalSession>, WhError> {
            for event in &self.events {
                let _ = output.send(event.clone());
            }
            Ok(Box::new(FakeSession {
                written: Rc::clone(&self.written),
                closed: Rc::clone(&self.closed),
                sender: Some(output),
            }))
        }
    }

    #[test]
    fn panel_opens_writes_drains_and_closes() {
        let written = Rc::new(RefCell::new(Vec::new()));
        let closed = Rc::new(Cell::new(false));
        let host = FakeHost {
            events: vec![TerminalEvent {
                lines: vec!["hello".to_string()],
                truncated: false,
                exited: false,
            }],
            written: Rc::clone(&written),
            closed: Rc::clone(&closed),
        };
        let mut panel = TerminalPanel::default();
        assert!(!panel.is_open());
        panel.open(&host).expect("打开");
        assert!(panel.is_open());
        assert!(panel.drain(), "打开时应排空到 hello");
        assert_eq!(panel.lines().len(), 1);
        panel.write_line("echo ok").expect("写入");
        assert_eq!(written.borrow().as_slice(), ["echo ok"]);
        panel.close();
        assert!(!panel.is_open());
        assert!(panel.lines().is_empty());
        assert!(closed.get(), "关闭面板必须回收会话");
        assert!(panel.write_line("x").is_err(), "关闭后写入显式失败");
    }

    #[test]
    fn panel_caps_lines_and_bytes() {
        let written = Rc::new(RefCell::new(Vec::new()));
        let closed = Rc::new(Cell::new(false));
        let host = FakeHost {
            events: vec![TerminalEvent {
                lines: (0..20)
                    .map(|index| format!("{index:04}{}", "x".repeat(4096 - 4)))
                    .collect(),
                truncated: false,
                exited: true,
            }],
            written,
            closed,
        };
        let mut panel = TerminalPanel::default();
        panel.open(&host).expect("打开");
        assert!(panel.drain());
        assert!(panel.truncated(), "超字节上限必须标记截断");
        let bytes: usize = panel.lines().iter().map(String::len).sum();
        assert!(bytes <= TERMINAL_BUFFER_BYTES, "字节上限：{bytes}");
        assert_eq!(panel.bytes(), bytes, "字节计数与缓冲一致");
        assert_eq!(panel.lines().len(), 16, "64 KiB / 4 KiB = 16 行");
        assert!(panel.exited(), "EOF 事件标记退出");
    }
}
