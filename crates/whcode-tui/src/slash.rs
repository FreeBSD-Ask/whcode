//! TUI `/` 候选面板（z.M.083／FR-815；上游 `docs/design/v2/tui-slash-command-suggestions.md`）。
//!
//! 目录与过滤规则来自 [`whcode_app::slash`]（四端单一事实源）；本模块只管 TUI 的
//! 瞬态选择状态、可见窗口（最多 [`SLASH_PANEL_MAX_ROWS`] 行）与渲染行。候选面板
//! 不解析、不执行业务语义：Tab 把选中命令回填为 `/name `（不提交），Enter 提交该
//! 命令（由 [`crate::LoopCore`] 经同一 `chat_submit` 路径分派）。
//!
//! 行格式：`> /name  描述`（选中，强调前缀）或 `  /name  描述`（未选中）。分隔用两个
//! 空格而非 `·`／`—`（ADR-041 决策 4：不在新增装饰中使用歧义宽度字形）。

use whcode_app::slash::SlashCommand;
use whcode_domain::i18n::I18n;

/// 候选面板可见行上限（上游：At most six suggestions are visible at once）。
pub(crate) const SLASH_PANEL_MAX_ROWS: usize = 6;

/// `/` 候选的瞬态选择状态：随草稿变化重置，Esc 关闭（草稿不变）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SlashPanel {
    selected: usize,
    dismissed: bool,
}

impl SlashPanel {
    /// 草稿变化或重新进入输入时重置：选中回到首项、解除关闭。
    pub(crate) fn reset(&mut self) {
        self.selected = 0;
        self.dismissed = false;
    }

    /// Esc 关闭面板（草稿不变）。
    pub(crate) fn dismiss(&mut self) {
        self.dismissed = true;
    }

    /// 面板是否已被 Esc 关闭。
    pub(crate) fn is_dismissed(&self) -> bool {
        self.dismissed
    }

    /// 选中下标（钳制到候选范围；空候选返回 0）。
    pub(crate) fn selected(&self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            self.selected.min(len - 1)
        }
    }

    /// 下一个候选（边界回绕）。
    pub(crate) fn next(&mut self, len: usize) {
        if len > 0 {
            self.selected = (self.selected(len) + 1) % len;
        }
    }

    /// 上一个候选（边界回绕）。
    pub(crate) fn previous(&mut self, len: usize) {
        if len > 0 {
            self.selected = (self.selected(len) + len - 1) % len;
        }
    }
}

/// 可见窗口（上游 `visibleSlashCommandWindow` 同口径）：窗口跟随选中项，
/// 返回 `(全局下标, 是否选中)` 的有序列表；空候选或 `max_rows == 0` 时为空。
pub(crate) fn visible_window(
    candidates: &[&'static SlashCommand],
    selected: usize,
    max_rows: usize,
) -> Vec<(usize, bool)> {
    if candidates.is_empty() || max_rows == 0 {
        return Vec::new();
    }
    let selected = selected.min(candidates.len() - 1);
    let visible = max_rows.min(candidates.len());
    let max_start = candidates.len() - visible;
    let start = selected.saturating_sub(visible - 1).min(max_start);
    (start..start + visible)
        .map(|index| (index, index == selected))
        .collect()
}

/// 面板行文本（每个候选一行，顺序同候选）：选中行以 `> ` 开头，其余以 `  ` 开头。
pub(crate) fn panel_lines(
    candidates: &[&'static SlashCommand],
    selected: usize,
    max_rows: usize,
    texts: &I18n,
) -> Vec<String> {
    visible_window(candidates, selected, max_rows)
        .into_iter()
        .map(|(index, is_selected)| {
            let command = candidates[index];
            let marker = if is_selected { "> " } else { "  " };
            format!(
                "{marker}/{name}  {desc}",
                name = command.name,
                desc = texts.resolve(command.description_key)
            )
        })
        .collect()
}

impl super::LoopCore<'_> {
    /// `/` 候选（z.M.083／FR-815）：ChatPrompt 单行输入 + `/` 前缀 + 未进参数时，
    /// 取共享目录（[`whcode_app::slash`]）按前缀过滤；turn 运行中隐藏（上游：busy 隐藏）。
    pub(crate) fn slash_candidates_for(
        &self,
        buffer: &str,
    ) -> Vec<&'static whcode_app::slash::SlashCommand> {
        if self.chat.turn_running {
            return Vec::new();
        }
        let Some(query) = whcode_app::slash::query(buffer) else {
            return Vec::new();
        };
        whcode_app::slash::command_matches(query)
    }

    /// `/` 候选面板按键（z.M.083）：Up／Down 选择（回绕）、Tab 补全不提交（无候选也消费）、
    /// Esc 关闭面板（草稿不变）、Enter 提交选中命令。返回 `true` 表示事件已消费。
    pub(crate) fn handle_slash_key(&mut self, buffer: String, event: super::UiEvent) -> bool {
        let candidates = self.slash_candidates_for(&buffer);
        let visible = !self.slash.is_dismissed() && !candidates.is_empty();
        match event {
            super::UiEvent::Key(_) | super::UiEvent::Backspace => {
                // 草稿变化：重置选择与关闭态，交回普通输入分支。
                self.slash.reset();
                false
            }
            super::UiEvent::Down if visible => {
                self.slash.next(candidates.len());
                self.input_mode = super::InputMode::Text {
                    kind: super::TextKind::ChatPrompt,
                    buffer,
                };
                true
            }
            super::UiEvent::Up if visible => {
                self.slash.previous(candidates.len());
                self.input_mode = super::InputMode::Text {
                    kind: super::TextKind::ChatPrompt,
                    buffer,
                };
                true
            }
            super::UiEvent::Tab => {
                // Tab：有活动候选补全为 `/name `（不提交）；无候选时被消费、保持输入焦点。
                if visible {
                    let selected = self.slash.selected(candidates.len());
                    if let Some(command) = candidates.get(selected) {
                        self.input_mode = super::InputMode::Text {
                            kind: super::TextKind::ChatPrompt,
                            buffer: whcode_app::slash::complete_command(command.name),
                        };
                        self.slash.reset();
                        return true;
                    }
                }
                self.input_mode = super::InputMode::Text {
                    kind: super::TextKind::ChatPrompt,
                    buffer,
                };
                true
            }
            super::UiEvent::Esc if visible => {
                // Esc：关闭候选面板，草稿不变（不退出输入模式）。
                self.slash.dismiss();
                self.status = self.texts.resolve("tui.slash.dismissed").to_string();
                self.input_mode = super::InputMode::Text {
                    kind: super::TextKind::ChatPrompt,
                    buffer,
                };
                true
            }
            super::UiEvent::Enter if visible => {
                // Enter：有活动候选则提交该命令（`/name`），不提交半截查询串。
                let selected = self.slash.selected(candidates.len());
                if let Some(command) = candidates.get(selected) {
                    self.slash.reset();
                    self.input_mode = super::InputMode::Normal;
                    self.chat_submit(&format!("/{}", command.name));
                    return true;
                }
                self.input_mode = super::InputMode::Text {
                    kind: super::TextKind::ChatPrompt,
                    buffer,
                };
                true
            }
            _ => false,
        }
    }

    /// `/` 候选面板行（最多六行，位于 Composer 上方）；未激活时为空。
    pub(crate) fn slash_panel_lines(&self) -> Vec<String> {
        let super::InputMode::Text {
            kind: super::TextKind::ChatPrompt,
            buffer,
        } = &self.input_mode
        else {
            return Vec::new();
        };
        if self.slash.is_dismissed() {
            return Vec::new();
        }
        let candidates = self.slash_candidates_for(buffer);
        if candidates.is_empty() {
            return Vec::new();
        }
        panel_lines(
            &candidates,
            self.slash.selected(candidates.len()),
            SLASH_PANEL_MAX_ROWS,
            self.texts,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{SLASH_PANEL_MAX_ROWS, SlashPanel, panel_lines, visible_window};
    use whcode_app::slash::{SLASH_COMMANDS, command_matches};
    use whcode_domain::i18n::{I18n, LocaleSource};

    #[test]
    fn panel_selection_wraps_at_boundaries() {
        let mut panel = SlashPanel::default();
        panel.next(3);
        assert_eq!(panel.selected(3), 1);
        panel.next(3);
        assert_eq!(panel.selected(3), 2);
        panel.next(3);
        assert_eq!(panel.selected(3), 0, "越过末尾回绕到首项");
        panel.previous(3);
        assert_eq!(panel.selected(3), 2, "越过首项回绕到末项");
        panel.dismiss();
        assert!(panel.is_dismissed());
        panel.reset();
        assert_eq!(panel.selected(3), 0);
        assert!(!panel.is_dismissed());
    }

    #[test]
    fn visible_window_follows_selection_and_caps_rows() {
        let all = command_matches("");
        assert_eq!(all.len(), SLASH_COMMANDS.len());
        let first = visible_window(&all, 0, SLASH_PANEL_MAX_ROWS);
        assert_eq!(first.len(), SLASH_PANEL_MAX_ROWS, "最多六行");
        assert_eq!(first[0], (0, true));
        let last = visible_window(&all, all.len() - 1, SLASH_PANEL_MAX_ROWS);
        assert_eq!(last.len(), SLASH_PANEL_MAX_ROWS);
        assert_eq!(
            last.last().copied(),
            Some((all.len() - 1, true)),
            "窗口跟随选中项"
        );
        assert!(visible_window(&all, 0, 0).is_empty());
    }

    #[test]
    fn panel_lines_mark_selected_command_and_show_description() {
        let texts = I18n::load("zh-CN", LocaleSource::Explicit);
        let all = command_matches("go");
        let lines = panel_lines(&all, 0, SLASH_PANEL_MAX_ROWS, &texts);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("> /goal  "), "选中行带前缀");
        assert!(
            lines[0].contains(texts.resolve("gui.slash.desc.goal")),
            "描述取自本地化目录"
        );
    }
}
