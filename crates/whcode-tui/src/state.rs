//! TUI 逻辑状态与事件处理（tasks.md T024、T082）。
//!
//! 纯逻辑：不触碰终端、不执行 I/O、不访问 `whcode-app`——从而可在无 TTY 环境下断言
//! 退出/尺寸/计数/视图切换语义（V-003 的逻辑层证据）。

use crate::event::UiEvent;
use crate::views::ViewId;

/// 视图环序切换（ADR-102）：`step` 为正前进、为负后退，到端点回绕。
///
/// 让用户不必记忆“数字 ↔ 视图”的映射：`Tab` 逐屏扫过，看到目标停下即可。
/// 映射缺失时退回首视图（`ALL` 非空，实际不可达）。
fn cycle_view(view: ViewId, step: isize) -> ViewId {
    let count = ViewId::ALL.len() as isize;
    let current = ViewId::ALL
        .iter()
        .position(|item| *item == view)
        .unwrap_or(0) as isize;
    let next = (current + step).rem_euclid(count) as usize;
    ViewId::ALL.get(next).copied().unwrap_or(view)
}

/// 最小 TUI 状态（含当前视图选择，T082）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiState {
    quit: bool,
    cols: u16,
    rows: u16,
    keys_seen: usize,
    view: ViewId,
}

impl TuiState {
    /// 以给定初始尺寸创建状态（尚未退出、尚未按键、视图为会话）。
    #[must_use]
    pub const fn new(cols: u16, rows: u16) -> Self {
        Self {
            quit: false,
            cols,
            rows,
            keys_seen: 0,
            view: ViewId::Sessions,
        }
    }

    /// 处理一个事件：`q` 与 Ctrl-C 请求退出；`1`—`9`／`0`／`-` 直达视图、`Tab`／`Shift+Tab`
    /// 顺序切换（ADR-102：不要求用户记忆数字与视图的对应）；`Resize` 更新尺寸；其余字符键
    /// 仅计数（Enter/Esc/Backspace 由写操作模式在 LoopCore 消费，Normal 态落到计数）。
    pub fn handle(&mut self, event: UiEvent) {
        match event {
            UiEvent::Key('q') | UiEvent::CtrlC => self.quit = true,
            UiEvent::Tab => self.view = cycle_view(self.view, 1),
            UiEvent::BackTab => self.view = cycle_view(self.view, -1),
            UiEvent::Key(key) => match ViewId::from_key(key) {
                Some(view) => self.view = view,
                None => self.keys_seen += 1,
            },
            UiEvent::Enter | UiEvent::Esc | UiEvent::Backspace => self.keys_seen += 1,
            UiEvent::PageUp | UiEvent::PageDown => self.keys_seen += 1,
            UiEvent::Up | UiEvent::Down => self.keys_seen += 1,
            UiEvent::Resize { cols, rows } => {
                self.cols = cols;
                self.rows = rows;
            }
        }
    }

    /// 是否已请求退出。
    #[must_use]
    pub const fn quit(&self) -> bool {
        self.quit
    }

    /// 当前列数。
    #[must_use]
    pub const fn cols(&self) -> u16 {
        self.cols
    }

    /// 当前行数。
    #[must_use]
    pub const fn rows(&self) -> u16 {
        self.rows
    }

    /// 已接收的非退出、非导航字符键数量。
    #[must_use]
    pub const fn keys_seen(&self) -> usize {
        self.keys_seen
    }

    /// 当前视图（六视图之一，FR-601）。
    #[must_use]
    pub const fn view(&self) -> ViewId {
        self.view
    }
}

#[cfg(test)]
mod tests {
    use super::TuiState;
    use crate::event::UiEvent;
    use crate::views::ViewId;

    #[test]
    fn key_q_requests_quit() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::Key('q'));
        assert!(state.quit());
        assert_eq!(state.keys_seen(), 0, "退出键不计入普通按键");
    }

    #[test]
    fn ctrl_c_requests_quit() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::CtrlC);
        assert!(state.quit());
        assert_eq!(state.keys_seen(), 0);
    }

    #[test]
    fn resize_updates_dimensions() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::Resize {
            cols: 200,
            rows: 50,
        });
        assert_eq!(state.cols(), 200);
        assert_eq!(state.rows(), 50);
        assert!(!state.quit(), "resize 不应触发退出");
        assert_eq!(state.view(), ViewId::Sessions, "resize 不应改变视图");
    }

    /// ADR-102：Tab 顺序前进、Shift+Tab 后退，到端点回绕；不要求用户记忆数字映射。
    #[test]
    fn tab_cycles_views_in_order_and_wraps() {
        let mut state = TuiState::new(80, 24);
        assert_eq!(state.view(), ViewId::Sessions);
        state.handle(UiEvent::Tab);
        assert_eq!(state.view(), ViewId::Tasks, "Tab 前进一格");
        for _ in 0..(ViewId::ALL.len() - 2) {
            state.handle(UiEvent::Tab);
        }
        assert_eq!(state.view(), ViewId::Chat, "Tab 走到末视图");
        state.handle(UiEvent::Tab);
        assert_eq!(state.view(), ViewId::Sessions, "末视图再 Tab 回绕到首视图");
        state.handle(UiEvent::BackTab);
        assert_eq!(state.view(), ViewId::Chat, "首视图 Shift+Tab 回绕到末视图");
        assert_eq!(state.keys_seen(), 0, "导航键不计入普通按键");
    }

    #[test]
    fn other_keys_only_count_without_quitting() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::Key('a'));
        state.handle(UiEvent::Key('b'));
        assert_eq!(state.keys_seen(), 2);
        assert!(!state.quit());
        assert_eq!((state.cols(), state.rows()), (80, 24), "按键不改变尺寸");
    }

    /// T082／T392：`1`—`9`、`0` 依次切换到十视图，且导航键不计入普通按键计数。
    #[test]
    fn digit_keys_switch_views_in_fixed_order() {
        let keys = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
        let mut state = TuiState::new(80, 24);
        assert_eq!(state.view(), ViewId::Sessions, "默认视图为会话");
        for (view, key) in ViewId::ALL.into_iter().zip(keys) {
            state.handle(UiEvent::Key(key));
            assert_eq!(state.view(), view, "键 {key} 应切换到 {view:?}");
        }
        assert_eq!(state.keys_seen(), 0, "导航键不计入普通按键");
        assert!(!state.quit(), "视图切换不应触发退出");
    }

    /// 非导航键仍是普通按键：计数且不改变视图（`1`—`9`、`0` 都是导航键，
    /// 依次为八视图＋前像＋充分性，T392 扩容）。
    #[test]
    fn non_navigation_digits_do_not_switch_views() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::Key('3'));
        state.handle(UiEvent::Key('a'));
        state.handle(UiEvent::Key('z'));
        assert_eq!(state.view(), ViewId::Context, "仅 3 切换视图");
        assert_eq!(state.keys_seen(), 2, "a 与 z 是普通按键");
    }

    /// 视图切换键：`1`—`6` 为导航键，`7` 起不再计入视图切换。
    #[test]
    fn digit_keys_beyond_view_count_are_plain_keys() {
        let mut state = TuiState::new(80, 24);
        state.handle(UiEvent::Key('6'));
        assert_eq!(state.view(), ViewId::Chat, "6 → 对话");
        assert_eq!(state.keys_seen(), 0, "导航键不计入普通按键");
        state.handle(UiEvent::Key('7'));
        assert_eq!(state.view(), ViewId::Chat, "7 无映射，视图不变");
        assert_eq!(state.keys_seen(), 1, "7 是普通按键");
    }
}
