//! 事件订阅、面板刷新、审批决策与命令面板（palette）视图。

use crate::*;

use iced::keyboard::{Key, key};
use iced::widget::{
    button, column, container, mouse_area, rich_text, row, scrollable, span, stack, text,
    text_input,
};
use iced::{Background, Color, Element, Font, Length, Padding, Subscription, Task, window};
use whcode_app::view_source::ViewId;
use whcode_domain::i18n::is_rtl_locale;

/// 高级面板取数（准备阶段；调用方保证连接锁空闲）。
pub(crate) fn refresh_panels(state: &mut State) {
    state.panels = state.source.panels(state.selected_session().as_deref());
    // ADR-092／FR-800 批 3：证书状态按需读取（不探测网络、不含私钥）。
    // 数据源不支持时保持 None（面板显式提示，不伪造证书状态）。
    state.tls_status = state.source.tls_status().ok();
}

/// 工具卡内联 diff 展开／折叠（T446；按 tool_call_id 定位，未知 id 不改状态）。
/// 只改视图状态、不触库，因此在 turn 冻结门内外都可达。
pub(crate) fn toggle_tool_diff(state: &mut State, tool_call_id: &str) {
    if let Some(card) = state
        .tool_cards
        .iter_mut()
        .find(|card| card.tool_call_id == tool_call_id)
    {
        card.diff_expanded = !card.diff_expanded;
    }
}

/// 工具信号 → 卡片状态（T256／FR-743）。Started 建卡（“运行中”），Finished 落终态、
/// 输出、错误码与实测时长。信号有损：丢掉的 Finished 只留下“运行中”的卡，不伪造完成。
pub(crate) fn apply_tool_signal(state: &mut State, signal: whcode_app::turn::TurnSignal) {
    use whcode_app::turn::TurnSignal;
    match signal {
        TurnSignal::ToolStarted {
            tool_call_id,
            tool_name,
            exec_id,
            ..
        } => {
            if state.tool_cards.len() >= MAX_TOOL_CARDS {
                state.tool_cards.remove(0);
            }
            state.tool_cards.push(ToolCard {
                tool_call_id,
                tool_name,
                exec_id,
                state: None,
                output: None,
                output_text: None,
                error_code: None,
                duration_ms: None,
                diff_expanded: false,
            });
        }
        TurnSignal::ToolFinished {
            tool_call_id,
            exec_id,
            state: term,
            output_value,
            output_text,
            error_code,
            duration_ms,
            ..
        } => {
            let Some(card) = state
                .tool_cards
                .iter_mut()
                .find(|card| card.tool_call_id == tool_call_id)
            else {
                // Started 帧丢失：不为孤立的完成事件伪造工具名。
                return;
            };
            if card.exec_id != exec_id {
                return;
            }
            card.state = Some(term);
            card.output = output_value;
            card.output_text = output_text;
            card.error_code = error_code;
            card.duration_ms = Some(duration_ms);
        }
    }
}

/// 四态决定（T256／FR-745）：把答案交给等待中的 turn 线程；失败显式可见。
pub(crate) fn decide_approval(state: &mut State, answer: whcode_domain::approval::ApprovalAnswer) {
    let (Some(approvals), Some(request)) = (state.approvals.as_ref(), state.approval.as_ref())
    else {
        return;
    };
    let id = request.id.clone();
    match approvals.decide(&id, answer) {
        Ok(()) => {
            state.approval = None;
            state.approval_status = Some(state.texts.resolve("gui.approval.decided").to_string());
        }
        Err(err) => {
            state.approval_status = Some(format!(
                "{}: {err}",
                state.texts.resolve("gui.approval.failed")
            ));
        }
    }
}

/// 对话提交（ADR-056）：同步 `run_turn`——执行期间界面阻塞，与 TUI 同语义。
/// 对话提交（ADR-056 Phase 2）：后台线程执行 `run_turn_with_progress`，界面不冻结。
/// 对话流式缓冲上限（FR-741 有界性；与 turn 单次输出预算 1 MiB 同量级——
/// 达到上限即停止追加，块计数照常，截断点落在字符边界）。
pub(crate) const CHAT_STREAMING_CAP_BYTES: usize = 1024 * 1024;
/// 对话历史拉取条数（≤ `MAX_CONVERSATION_TAIL`；渲染时再按行封顶）。
pub(crate) const CHAT_HISTORY_MAX: usize = 50;
/// 对话历史渲染条数上限（视图有界；仅呈现最近若干条，超出部分省略）。
pub(crate) const CHAT_HISTORY_RENDER: usize = 20;
/// 对话正文渲染行数上限（视图有界；超限以省略行“…”标注）。
pub(crate) const CHAT_RENDER_MAX_LINES: usize = 400;
/// 会话区底部 dock 预留高度（FR-812）：composer 覆盖在滚动视口底部，
/// 正文末尾留出同等高度，滚到底时最后一条消息不被输入卡遮住。
/// 取两行控件＋内边距的保守值；控件尺寸变化时由 GUI 冒烟复核。
pub(crate) const CHAT_DOCK_RESERVE: f32 = 132.0;
/// Changes 浮层的文件行上限（展示有界；总数另注）。
pub(crate) const CHANGES_PANEL_ROWS: usize = 8;
/// Changes 浮层的 Git 行上限。
pub(crate) const CHANGES_GIT_ROWS: usize = 12;
/// 轮次导航 rail 的显示阈值（4.2.0 上游：会话容器 ≥800px 且至少两个可导航 query）。
pub(crate) const RAIL_MIN_WIDTH: f32 = 800.0;
/// rail 的点击热区宽度（山峰峰值）。
pub(crate) const RAIL_HOT_ZONE: f32 = 24.0;
/// 对话滚动区 ID（rail 跳转目标）。
pub(crate) const CHAT_SCROLL_ID: &str = "chat-transcript";

/// 追加流式增量到缓冲（有界：超 `CHAT_STREAMING_CAP_BYTES` 截断并忽略后续）。
pub(crate) fn append_streaming(buffer: &mut String, delta: &str) {
    if buffer.len() >= CHAT_STREAMING_CAP_BYTES {
        return;
    }
    buffer.push_str(delta);
    if buffer.len() > CHAT_STREAMING_CAP_BYTES {
        let mut cut = CHAT_STREAMING_CAP_BYTES;
        while !buffer.is_char_boundary(cut) {
            cut -= 1;
        }
        buffer.truncate(cut);
    }
}

/// FR-741／z.M.087 markdown 扩展集（标题／无序与有序列表／引用块／GFM 表格／代码围栏／
/// 行内码／删除线／http(s) 链接）的行级投影——纯函数可测；不引入第三方渲染器（零新增
/// 依赖、渲染预算可控），扩展集之外的语法按普通文本呈现（显式口径，不伪造完整支持；
/// mermaid 按 LIC-020 登记为有意差异）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MdLineKind {
    Heading,
    Bullet,
    Ordered,
    Quote,
    TableHeader,
    TableRow,
    Text,
    Code,
}

/// 行内段：`mono`＝行内码（等宽）；`link`＝http(s) 链接（原始完整 URL，可点击）；
/// `strike`＝`~~删除线~~`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdSeg {
    pub(crate) mono: bool,
    pub(crate) text: String,
    pub(crate) link: Option<String>,
    pub(crate) strike: bool,
}

impl MdSeg {
    fn plain(mono: bool, text: impl Into<String>) -> Self {
        Self {
            mono,
            text: text.into(),
            link: None,
            strike: false,
        }
    }
}

/// 一行投影：`kind` 决定前缀与字号，`segs` 为行内段（含行内码与链接）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdLine {
    pub(crate) kind: MdLineKind,
    pub(crate) segs: Vec<MdSeg>,
}

/// 链接候选终止字符：空白与尖括号／引号（与 Web `markdown.js` 同规则）。
fn is_link_stop(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\'' | '`')
}

/// 链接尾随标点（与 Web `trimLinkTail` 同规则）。
const LINK_TRAILING: [char; 16] = [
    '.', ',', ';', ':', '!', '?', '。', '，', '；', '：', '！', '？', '、', '）', '》', '」',
];

/// 剥离链接尾部的句读与不配对的右括号。
fn trim_link_tail(raw: &str) -> &str {
    let mut url = raw;
    while let Some(last) = url.chars().last() {
        if LINK_TRAILING.contains(&last) {
            url = &url[..url.len() - last.len_utf8()];
            continue;
        }
        let open = match last {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => break,
        };
        let opens = url.chars().filter(|c| *c == open).count();
        let closes = url.chars().filter(|c| *c == last).count();
        if closes > opens {
            url = &url[..url.len() - last.len_utf8()];
            continue;
        }
        break;
    }
    url
}

/// 文本段切分：把 http(s) 链接切为独立段（普通文本段的 `link` 为 `None`）。
fn split_links(text: &str) -> Vec<MdSeg> {
    let mut segs = Vec::new();
    let mut cursor = 0;
    while cursor < text.len() {
        let rest = &text[cursor..];
        let start_rel = match (rest.find("https://"), rest.find("http://")) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let start = cursor + start_rel;
        let mut end = start;
        for (offset, ch) in text[start..].char_indices() {
            if is_link_stop(ch) {
                break;
            }
            end = start + offset + ch.len_utf8();
        }
        let url = trim_link_tail(&text[start..end]);
        if url.is_empty() {
            cursor = end;
            continue;
        }
        if start > cursor {
            segs.push(MdSeg::plain(false, &text[cursor..start]));
        }
        segs.push(MdSeg {
            mono: false,
            text: url.to_string(),
            link: Some(url.to_string()),
            strike: false,
        });
        cursor = start + url.len();
    }
    if cursor < text.len() {
        segs.push(MdSeg::plain(false, &text[cursor..]));
    }
    segs
}

/// 删除线切分：只识别成对 `~~`（GFM 双波浪线）；未闭合的 `~~` 保持字面。
fn split_strike(text: &str) -> Vec<(bool, &str)> {
    let mut parts = Vec::new();
    let mut cursor = 0usize;
    while cursor < text.len() {
        let Some(open_rel) = text[cursor..].find("~~") else {
            break;
        };
        let open = cursor + open_rel;
        let Some(close_rel) = text[open + 2..].find("~~") else {
            break;
        };
        let close = open + 2 + close_rel;
        if open > cursor {
            parts.push((false, &text[cursor..open]));
        }
        if close > open + 2 {
            parts.push((true, &text[open + 2..close]));
        }
        cursor = close + 2;
    }
    if cursor < text.len() {
        parts.push((false, &text[cursor..]));
    }
    if parts.is_empty() {
        parts.push((false, ""));
    }
    parts
}

/// 行内切分：把 `` `code` `` 段与普通段分开（按反引号配对，奇数段为行内码）；
/// 普通段内再按 `~~` 切删除线并识别 http(s) 链接（行内码内不识别）。
pub(crate) fn split_inline_code(line: &str) -> Vec<MdSeg> {
    let mut parts = Vec::new();
    for (index, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        if index % 2 == 1 {
            parts.push(MdSeg::plain(true, part));
        } else {
            for (strike, chunk) in split_strike(part) {
                for mut seg in split_links(chunk) {
                    seg.strike = strike;
                    parts.push(seg);
                }
            }
        }
    }
    if parts.is_empty() {
        parts.push(MdSeg::plain(false, String::new()));
    }
    parts
}

/// 表格行切分：去掉首尾管道后按单元格切分并去空白；不含管道返回 `None`。
fn split_table_row(raw: &str) -> Option<Vec<&str>> {
    let trimmed = raw.trim();
    if !trimmed.contains('|') {
        return None;
    }
    let body = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let body = body.strip_suffix('|').unwrap_or(body);
    let cells: Vec<&str> = body.split('|').map(str::trim).collect();
    if cells.is_empty() { None } else { Some(cells) }
}

/// 分隔行单元格：`:?-+:?`（对齐冒号可省略，横线至少一条）。
fn is_delimiter_cell(cell: &str) -> bool {
    let core = cell.strip_prefix(':').unwrap_or(cell);
    let core = core.strip_suffix(':').unwrap_or(core);
    !core.is_empty() && core.chars().all(|ch| ch == '-')
}

/// 有序列表标记：最多 9 位数字＋`.`／`)`＋一个空格；返回（含空格的标记，余下正文）。
fn ordered_marker(trimmed: &str) -> Option<(String, &str)> {
    let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = &trimmed[digits..];
    let sep = rest.chars().next()?;
    if !matches!(sep, '.' | ')') {
        return None;
    }
    let after = &rest[sep.len_utf8()..];
    let body = after.strip_prefix(' ')?;
    Some((format!("{}{sep} ", &trimmed[..digits]), body))
}

/// 表格行投影：按表头列数补齐／截断，单元格之间用 ` │ ` 分隔（与 Web 表格单元格同源）。
fn table_row_line(kind: MdLineKind, cells: &[&str], columns: usize) -> MdLine {
    let mut segs = Vec::new();
    for index in 0..columns {
        if index > 0 {
            segs.push(MdSeg::plain(false, " │ "));
        }
        let cell = cells.get(index).copied().unwrap_or("");
        segs.extend(split_inline_code(cell));
    }
    MdLine { kind, segs }
}

/// 把对话正文投影为行列表（FR-741 扩展集；空行产出空 Text 行保结构）。
pub(crate) fn md_project(text: &str) -> Vec<MdLine> {
    let source: Vec<&str> = text.lines().collect();
    let mut lines = Vec::new();
    let mut in_fence = false;
    let mut index = 0usize;
    while index < source.len() {
        let raw = source[index];
        if raw.trim_start().starts_with("```") {
            in_fence = !in_fence;
            index += 1;
            continue;
        }
        if in_fence {
            lines.push(MdLine {
                kind: MdLineKind::Code,
                segs: vec![MdSeg::plain(true, raw)],
            });
            index += 1;
            continue;
        }
        let trimmed = raw.trim_start();
        let header = if index + 1 < source.len() {
            split_table_row(raw)
        } else {
            None
        };
        let delimiter = if header.is_some() {
            split_table_row(source[index + 1])
        } else {
            None
        };
        if let (Some(header), Some(delimiter)) = (header, delimiter)
            && header.len() == delimiter.len()
            && delimiter.iter().all(|cell| is_delimiter_cell(cell))
        {
            let columns = header.len();
            lines.push(table_row_line(MdLineKind::TableHeader, &header, columns));
            index += 2;
            while index < source.len() {
                let row_text = source[index];
                let row_trimmed = row_text.trim_start();
                if row_trimmed.starts_with("```") || !row_trimmed.starts_with('|') {
                    break;
                }
                let Some(cells) = split_table_row(row_text) else {
                    break;
                };
                lines.push(table_row_line(MdLineKind::TableRow, &cells, columns));
                index += 1;
            }
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            lines.push(MdLine {
                kind: MdLineKind::Heading,
                segs: split_inline_code(trimmed[hashes..].trim_start()),
            });
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            lines.push(MdLine {
                kind: MdLineKind::Bullet,
                segs: split_inline_code(rest),
            });
            index += 1;
            continue;
        }
        if let Some((marker, rest)) = ordered_marker(trimmed) {
            let mut segs = vec![MdSeg::plain(false, marker)];
            segs.extend(split_inline_code(rest));
            lines.push(MdLine {
                kind: MdLineKind::Ordered,
                segs,
            });
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            lines.push(MdLine {
                kind: MdLineKind::Quote,
                segs: split_inline_code(rest),
            });
            index += 1;
            continue;
        }
        lines.push(MdLine {
            kind: MdLineKind::Text,
            segs: split_inline_code(raw),
        });
        index += 1;
    }
    lines
}

/// 投影为视图元素（有界：最多 `CHAT_RENDER_MAX_LINES` 行，超限以“…”行标注）。
pub(crate) fn md_elements(text: &str) -> Vec<Element<'static, Message>> {
    let mut elements = Vec::new();
    for line in md_project(text).into_iter().take(CHAT_RENDER_MAX_LINES) {
        let size = scaled_size(match line.kind {
            MdLineKind::Heading => 18.0,
            _ => 14.0,
        });
        let mut spans: Vec<text::Span<'static, String, Font>> = Vec::new();
        if line.kind == MdLineKind::Bullet {
            spans.push(
                span("• ".to_string())
                    .font(font_for(false, false))
                    .size(size),
            );
        }
        if line.kind == MdLineKind::Quote {
            spans.push(
                span("│ ".to_string())
                    .font(font_for(false, false))
                    .size(size),
            );
        }
        if line.segs.is_empty() {
            spans.push(
                span(" ".to_string())
                    .font(font_for(false, false))
                    .size(size),
            );
        }
        let mut links: Vec<String> = Vec::new();
        for seg in line.segs {
            let mut item = span(seg.text).font(font_for(false, seg.mono)).size(size);
            if seg.strike {
                item = item.strikethrough(true);
            }
            if let Some(url) = seg.link {
                links.push(url.clone());
                item = item.link(url).underline(true);
            }
            spans.push(item);
        }
        let rendered: Element<'static, Message> =
            rich_text(spans).on_link_click(Message::OpenLink).into();
        if links.is_empty() {
            elements.push(rendered);
        } else {
            // z.M.135：右键按行兜底（iced 0.14 `rich_text` 不暴露链接右键事件）——
            // 右键含链接的消息行打开链接菜单，列出该行全部链接目标。
            elements.push(
                mouse_area(rendered)
                    .on_right_press(Message::LinkMenuOpen(links))
                    .into(),
            );
        }
    }
    if md_project(text).len() > CHAT_RENDER_MAX_LINES {
        elements.push(rich_line("…", false, FONT_CAPTION));
    }
    elements
}

pub(crate) fn subscription(state: &State) -> Subscription<Message> {
    let events = iced::event::listen_raw(handle_event);
    let mut batch = vec![events];
    // z.M.072：只在拖拽分隔条期间监听指针移动与左键释放（不拖拽时零开销、不发消息）。
    if state.resize_drag.is_some() {
        batch.push(iced::event::listen_with(resize_drag_event));
    }
    // ADR-114：终端输出由读线程唤醒订阅流，不引入定时器或轮询线程。
    if let Some(channel) = state.terminal_channel.as_ref() {
        batch.push(
            Subscription::run_with(channel.clone(), |channel: &TerminalChannel| {
                TerminalStream {
                    channel: channel.clone(),
                }
            })
            .map(Message::TerminalOutput),
        );
    }
    Subscription::batch(batch)
}

/// 拖拽期间的指针事件（z.M.072）：移动更新宽度、左键释放结束拖拽并持久化。
fn resize_drag_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::ResizeMove(position.x))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Message::ResizeEnd)
        }
        _ => None,
    }
}

/// 原始事件 → 消息。`RedrawRequested` 必须返回 `None`（否则会形成无限重绘循环）。
///
/// 字符键统一以 [`Message::Key`] 送入 update——全局快捷键的门控在 update 内按状态裁决
/// （对话视图输入中／操作面板打开时停用，由文本输入控件接管键盘）；`listen_raw` 只收
/// fn 指针，无法闭包捕获状态。
///
/// 命令面板（T444）：带平台主修饰键／Alt 的字符键转成 [`Message::Shortcut`]（不再进
/// [`Message::Key`]）；上下键与回车转成面板导航消息——面板未开时 update 侧忽略，
/// 不干扰输入控件自身的按键处理。
pub(crate) fn handle_event(
    event: iced::Event,
    _status: iced::event::Status,
    window_id: window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
        // T463：系统拖拽落下的文件按工作区根归一后加入附件（越界显式拒绝）。
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::AttachmentDropped(path))
        }
        iced::Event::Window(window::Event::CloseRequested) => Some(Message::WindowClose(window_id)),
        // F6：焦点在窗格间轮转（T443／FR-814）；单窗格时 update 侧忽略。
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: Key::Named(key::Named::F6),
            ..
        }) => Some(Message::FocusNextPane),
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            match key {
                // ADR-102：Tab 环序切换视图（Shift+Tab 反向）；输入态由 update 侧门控拦截。
                Key::Named(key::Named::Tab) => {
                    Some(Message::CycleView(if modifiers.shift() { -1 } else { 1 }))
                }
                Key::Named(key::Named::Escape) => Some(Message::EscapeKey),
                // 面板导航（T444）：面板未开时是 no-op（update 侧门控）。
                Key::Named(key::Named::ArrowUp) => Some(Message::PaletteMove(-1)),
                Key::Named(key::Named::ArrowDown) => Some(Message::PaletteMove(1)),
                Key::Named(key::Named::Enter) => Some(Message::PaletteConfirm),
                Key::Character(character) => {
                    let key = palette::Key::from_char(character.chars().next()?)?;
                    // z.K.123：`Ctrl+T` 始终切到下一个思考档位（不打开菜单）；不依赖
                    // 输入焦点，`update` 侧按运行态与声明档位裁决是否生效。
                    if modifiers.command()
                        && !modifiers.alt()
                        && !modifiers.shift()
                        && key == palette::Key::Char('t')
                    {
                        return Some(Message::CycleThoughtLevel);
                    }
                    if modifiers.command() || modifiers.alt() {
                        Some(Message::Shortcut(palette::Shortcut {
                            primary: modifiers.command(),
                            alt: modifiers.alt(),
                            shift: modifiers.shift(),
                            key,
                        }))
                    } else {
                        Some(Message::Key(character.chars().next()?))
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// 命令效果 → 界面消息（T444／FR-815）。
///
/// 每个效果都落到既有消息：菜单路径怎么写，面板路径就怎么写——权限检查与审计因此
/// 不分叉（写命令仍经 `FrontendCommand` 与执行器门控）。
pub(crate) fn palette_effect_message(effect: palette::Effect) -> Option<Message> {
    match effect {
        palette::Effect::OpenPalette => None,
        palette::Effect::NewSession => Some(Message::OpStart(OpMode::SessionNew)),
        palette::Effect::Settings => Some(Message::TogglePanels),
        palette::Effect::View(id) => ViewId::ALL
            .iter()
            .copied()
            .find(|view| view.as_str() == id)
            .map(Message::SelectView),
        palette::Effect::Refresh => Some(Message::Refresh),
        palette::Effect::CycleTheme => Some(Message::CycleTheme),
        palette::Effect::TogglePlan => Some(Message::PlanToggle),
        palette::Effect::AddModel => Some(Message::OpenModelForm),
        palette::Effect::FilePicker => Some(Message::OpenFilePicker),
        palette::Effect::PreviewPicker => Some(Message::OpenPreviewPicker),
        palette::Effect::EventsExport => Some(Message::OpStart(OpMode::EventsExport)),
        palette::Effect::Quit => Some(Message::PaletteClose),
    }
}

/// 执行面板选中命令（Enter 或点选；`index` 为 `None` 时取键盘选中行）。
pub(crate) fn palette_confirm(state: &mut State, index: Option<usize>) -> Task<Message> {
    let visible = state.palette_visible();
    let entry = index
        .and_then(|index| visible.get(index).cloned())
        .or_else(|| visible.get(state.palette.selected).cloned());
    let Some(entry) = entry else {
        return Task::none();
    };
    if matches!(entry, PaletteEntry::More { .. }) {
        state.palette.expanded = true;
        state.palette.selected = 0;
        return Task::none();
    }
    state.palette.record_history();
    state.palette.close();
    match entry {
        PaletteEntry::Action(action) => {
            let effect = action.effect;
            if effect == palette::Effect::Quit {
                return iced::exit();
            }
            match palette_effect_message(effect) {
                Some(message) => update(state, message),
                None => Task::none(),
            }
        }
        // 任务项：跳到任务视图（同一选中会话的任务已在快照里，不重查）。
        PaletteEntry::Task { .. } => update(state, Message::SelectView(ViewId::Tasks)),
        // 文件项：与 @ mention 同语义，只把路径插入输入框，不读文件、不发模型。
        PaletteEntry::File { path } => {
            if !state.chat_input.is_empty() && !state.chat_input.ends_with(' ') {
                state.chat_input.push(' ');
            }
            state.chat_input.push_str(&format!("@{path} "));
            state.view = ViewId::Chat;
            Task::none()
        }
        PaletteEntry::More { .. } => Task::none(),
    }
}

/// 快捷键派发（T444）：按生效绑定找动作；冲突或未绑定时不执行。
pub(crate) fn palette_shortcut(state: &mut State, shortcut: palette::Shortcut) -> Task<Message> {
    let Some(action) = state.bindings.action_for(shortcut) else {
        // 兼容入口（z.M.127）：primary + P／G（含 primary + Shift + P）路由到命令中心。
        if shortcut.is_compat_palette_open() {
            state.palette.toggle();
            if state.palette.open {
                state.palette_notice = state.palette_conflicts_text();
                return iced::widget::operation::focus(PALETTE_INPUT_ID);
            }
            return Task::none();
        }
        if state
            .bindings
            .conflicts
            .iter()
            .any(|conflict| conflict.shortcut == shortcut)
        {
            state.palette_notice = state.palette_conflicts_text();
        }
        return Task::none();
    };
    let effect = action.effect;
    if effect == palette::Effect::OpenPalette {
        state.palette.toggle();
        if state.palette.open {
            state.palette_notice = state.palette_conflicts_text();
            return iced::widget::operation::focus(PALETTE_INPUT_ID);
        }
        return Task::none();
    }
    state.palette.close();
    if effect == palette::Effect::Quit {
        return iced::exit();
    }
    match palette_effect_message(effect) {
        Some(message) => update(state, message),
        None => Task::none(),
    }
}

// ── 标题栏主菜单（z.M.074／FR-814）──────────────────────────────────────────
// 上游 `docs/ui/windows-titlebar-menu.md` 与 `windows-caption-menu-button.md`：
// 桌面端在标题栏区域提供应用级菜单入口，条目按工作区动作、帮助动作、窗口动作分组。
// 本仓 GUI 为 iced 原生窗口：Windows／Linux 无边框自绘标题栏与窗控（`Inline`，ADR-146），
// 主菜单按钮位于自绘窗控左侧；macOS 保留系统红绿灯，主菜单按钮不与其重叠。

/// 主菜单分组：`(动作 id, 文案键)`。命令面板已有动作沿用其 `Effect` 与执行路径，
/// 主菜单专属动作（`workspace.open`、`window.close`）在 `caption_menu_run` 显式分派——
/// 权限与审计不因入口不同而分叉（写命令仍经同一执行器门控）。
pub(crate) const CAPTION_MENU_GROUPS: [&[(&str, &str)]; 3] = [
    &[
        ("session.new", "gui.sidebar.new_session"),
        ("workspace.open", "gui.caption.open_workspace"),
    ],
    &[
        ("settings.open", "gui.palette.action.settings"),
        ("events.export", "gui.palette.action.events_export"),
    ],
    &[
        ("app.quit", "gui.palette.action.quit"),
        ("window.close", "gui.caption.close_window"),
    ],
];

/// 主菜单按钮（与自绘窗控同列宽同高）：只切换菜单开关。
///
/// 无边框窗口下与三枚窗控同处窗口右上角贴边窗控条，位于其左侧；macOS 系统窗控下仍在顶栏
/// 按钮区渲染。尺寸取 [`CAPTION_BUTTON_WIDTH`]／[`CAPTION_BUTTON_HEIGHT`]，与原生窗控列宽一致。
pub(crate) fn caption_menu_button(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let open = state.caption_menu_open;
    button(
        container(rich_line(
            state.texts.resolve("gui.caption.menu"),
            false,
            FONT_CAPTION,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::Alignment::Center),
    )
    .on_press(Message::CaptionMenuToggle)
    .width(Length::Fixed(CAPTION_BUTTON_WIDTH))
    .height(Length::Fixed(CAPTION_BUTTON_HEIGHT))
    .padding(Padding::ZERO)
    .style(move |_theme, status| {
        control_button_style(
            theme,
            if open {
                Emphasis::Secondary
            } else {
                Emphasis::Ghost
            },
            status,
        )
    })
    .into()
}

/// 主菜单覆盖层：透明背景承接外部点击（关闭），菜单卡片贴右上角。
pub(crate) fn caption_menu_overlay(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let backdrop = mouse_area(
        container(column![])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style::default()),
    )
    .on_press(Message::CaptionMenuClose);
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    for (index, group) in CAPTION_MENU_GROUPS.iter().enumerate() {
        if index > 0 {
            items.push(hairline(theme));
        }
        for (id, label_key) in group.iter() {
            items.push(
                button(rich_line(state.texts.resolve(label_key), false, FONT_SM))
                    .on_press(Message::CaptionMenuRun(id))
                    .width(Length::Fill)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
            );
        }
    }
    let card = container(
        container(column(items).spacing(SPF_0_5))
            .padding(SP_2)
            .style(move |_theme| card_style(theme)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(iced::Alignment::End)
    .align_y(iced::Alignment::Start)
    .padding(Padding::from([56.0, 24.0]));
    stack(vec![backdrop.into(), card.into()])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// 消息链接右键菜单最多列出的链接数（有界；同一条消息行通常 1—2 个链接）。
pub(crate) const MAX_LINK_MENU_LINKS: usize = 4;

/// 消息链接右键菜单覆盖层（z.M.135）：透明背景承接外部点击（关闭），菜单卡片居中。
///
/// 按行兜底：`rich_text` 链接只响应左键，右键落在含链接的消息行上打开本菜单；
/// 每个链接提供“在浏览器中打开”（交系统默认浏览器，ADR-026 不内嵌浏览器）与“复制链接”。
pub(crate) fn link_menu_overlay(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let backdrop = mouse_area(
        container(column![])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style::default()),
    )
    .on_press(Message::LinkMenuClose);
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    items.push(rich_line(
        state.texts.resolve("web.link_menu.label"),
        false,
        FONT_SM,
    ));
    if let Some(links) = state.link_menu.as_ref() {
        for link in links.iter().take(MAX_LINK_MENU_LINKS) {
            let open = button(rich_line(
                state.texts.resolve("web.link_menu.open_browser"),
                false,
                FONT_SM,
            ))
            .on_press(Message::OpenLink(link.clone()))
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
            let copy = button(rich_line(
                state.texts.resolve("web.link_menu.copy"),
                false,
                FONT_SM,
            ))
            .on_press(Message::CopyText(link.clone()))
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
            items.push(
                row(vec![
                    colored_line(link, false, FONT_SM, subtle),
                    open.into(),
                    copy.into(),
                ])
                .spacing(SPF_1_5)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
    }
    let card = container(
        container(column(items).spacing(SPF_0_5))
            .padding(SP_2)
            .style(move |_theme| card_style(theme)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(iced::Alignment::Center)
    .align_y(iced::Alignment::Center)
    .padding(Padding::from([56.0, 24.0]));
    stack(vec![backdrop.into(), card.into()])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// 执行主菜单条目：先关菜单，再走命令面板同一 `Effect` 路径；专属动作显式分派。
pub(crate) fn caption_menu_run(state: &mut State, id: &'static str) -> Task<Message> {
    state.caption_menu_open = false;
    if let Some(action) = palette::action(id) {
        let effect = action.effect;
        if effect == palette::Effect::Quit {
            return update(state, Message::Quit);
        }
        return match palette_effect_message(effect) {
            Some(message) => update(state, message),
            None => Task::none(),
        };
    }
    match id {
        "workspace.open" => update(state, Message::OpenWorkspaceFolder),
        "window.close" => update(state, Message::WindowControlsClose),
        _ => Task::none(),
    }
}

/// 内容检索面板（T319／FR-780）：输入框＋命中列表。与侧栏过滤的分工——过滤只在
/// 已准备的会话目录上做本地子串匹配；这里经数据源命令检索**消息正文**（FR-780），
/// 命中按最新优先、有界（默认 20 条）。输入焦点语义与侧栏过滤一致：数字键在输入框
/// 聚焦时仍会触发全局视图切换（既有行为，本批不改）。
pub(crate) fn content_search_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let input = text_input(
        state.texts.resolve("gui.content.placeholder"),
        state.content_query.as_str(),
    )
    .on_input(Message::ContentSearchChanged)
    .on_submit(Message::ContentSearchSubmit)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    let run = button(rich_line(
        state.texts.resolve("gui.content.run"),
        false,
        FONT_SM,
    ))
    .on_press(Message::ContentSearchSubmit)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    let mut panel = column![row!(input, run).spacing(SPF_1)].spacing(SPF_1);
    if let Some(status) = &state.content_status {
        panel = panel.push(rich_line(status, false, FONT_SM));
    }
    for hit in state.content_hits.iter().take(20) {
        panel = panel.push(rich_line(
            &format!("[{}] {} {}", hit.session_id, hit.role, hit.snippet),
            false,
            FONT_SM,
        ));
    }
    panel.into()
}

/// 命令面板覆盖层（T444／FR-815）：半透明背板（点按关闭）＋居中窄卡片。
///
/// 卡片只承载面板本体；背板承载“点外部关闭”，不吞卡片内的输入与按钮事件
/// （stack 自上而下派发，卡片所在层在上）。
pub(crate) fn palette_overlay(state: &State) -> Element<'_, Message> {
    let backdrop = mouse_area(
        container(column![])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::PaletteClose);
    let card = container(palette_panel(state))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::Alignment::Center)
        .align_y(iced::Alignment::Start)
        .padding(Padding::from([72.0, 0.0]));
    stack(vec![backdrop.into(), card.into()])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// 命令面板本体（T444／FR-815）：搜索框 → 范围 tabs → 窗口化结果列表 → 页脚。
///
/// 结果列表按选中位置开窗（最多 [`PALETTE_MAX_ROWS`] 行）：选中行始终可见，
/// 不依赖滚动条自动滚动；总数 21 行，窗口化足以覆盖全部键盘可达性。
pub(crate) fn palette_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let rtl = is_rtl_locale(&state.texts.locale);
    let input = text_input(
        state.texts.resolve("gui.palette.search"),
        state.palette.query.as_str(),
    )
    .id(PALETTE_INPUT_ID)
    .on_input(Message::PaletteQueryChanged)
    .on_submit(Message::PaletteConfirm)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));

    // 范围 tabs：All ＋ 六来源（来源标签来自文本层；小号胶囊按钮，可横向滚动）。
    let scope_button = |scope: palette::Scope| -> Element<'_, Message> {
        let theme = state.theme;
        let selected = state.palette.scope == scope;
        button(rich_line(
            state.texts.resolve(scope.label_key()),
            false,
            FONT_XS,
        ))
        .on_press(Message::PaletteScope(scope))
        .padding([SP_0_5, SP_1_5])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if selected {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        })
        .into()
    };
    let mut tabs: Vec<Element<'_, Message>> = vec![scope_button(palette::Scope::All)];
    tabs.extend(
        palette::Source::ALL
            .into_iter()
            .map(|source| scope_button(palette::Scope::Source(source))),
    );
    let tabs = scrollable(row(mirrored_order(rtl, tabs)).spacing(SPF_1))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Fill);

    // 结果：按选中位置开窗；每行 = 名称（填充）＋来源＋快捷键。
    let visible = state.palette_visible();
    let len = visible.len();
    let start = if len > PALETTE_MAX_ROWS {
        state
            .palette
            .selected
            .saturating_sub(PALETTE_MAX_ROWS / 2)
            .min(len - PALETTE_MAX_ROWS)
    } else {
        0
    };
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for (offset, entry) in visible
        .iter()
        .enumerate()
        .skip(start)
        .take(PALETTE_MAX_ROWS)
    {
        let selected = offset == state.palette.selected;
        let (label, tag, shortcut) = match entry {
            PaletteEntry::Action(action) => (
                action.display_name(&state.texts),
                action.source_label(&state.texts),
                state
                    .bindings
                    .shortcut_for(action.id)
                    .map(palette::Shortcut::display)
                    .unwrap_or_default(),
            ),
            PaletteEntry::Task { label } => (label.clone(), "#".to_string(), String::new()),
            PaletteEntry::File { path } => (path.clone(), "@".to_string(), String::new()),
            PaletteEntry::More { source } => (
                state.texts.resolve("gui.palette.show_more").to_string(),
                state.texts.resolve(source.label_key()).to_string(),
                String::new(),
            ),
        };
        let theme = state.theme;
        let row_children: Vec<Element<'_, Message>> = vec![
            rich_line(&label, false, FONT_SM),
            colored_line(&tag, false, FONT_XS, control_colors(theme).subtle),
            colored_line(&shortcut, false, FONT_XS, control_colors(theme).subtle),
        ];
        rows.push(
            button(row(mirrored_order(rtl, row_children)).spacing(SPF_2))
                .on_press(Message::PaletteRun(offset))
                .width(Length::Fill)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(
                        theme,
                        if selected {
                            Emphasis::Secondary
                        } else {
                            Emphasis::Ghost
                        },
                        status,
                    )
                })
                .into(),
        );
    }
    if rows.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.palette.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }

    let mut footer: Vec<Element<'_, Message>> = vec![colored_line(
        state.texts.resolve("gui.palette.hint"),
        false,
        FONT_XS,
        control_colors(theme).subtle,
    )];
    if let Some(conflicts) = state.palette_conflicts_text() {
        // 冲突提示只靠文案承载（ADR-041：不引入主题外颜色），不做颜色-only 表达。
        footer.push(colored_line(&conflicts, false, FONT_XS, theme.colors().1));
    }
    if let Some(notice) = state.palette_notice.as_deref() {
        footer.push(colored_line(
            notice,
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
    }

    // 搜索历史（z.M.127）：空查询时显示历史查询胶囊（最多 8 个可见；状态内保留 20 条）。
    let history: Option<Element<'_, Message>> =
        if state.palette.query.trim().is_empty() && !state.palette.history.is_empty() {
            let mut chips: Vec<Element<'_, Message>> = Vec::new();
            for entry in state.palette.history.iter().take(8) {
                let label = entry.clone();
                chips.push(
                    button(rich_line(&label, false, FONT_XS))
                        .on_press(Message::PaletteQueryChanged(entry.clone()))
                        .padding([SP_0_5, SP_1_5])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                );
            }
            Some(row(chips).spacing(SPF_1).wrap().into())
        } else {
            None
        };

    let mut body = column![
        rich_line(state.texts.resolve("gui.palette.title"), false, FONT_LG),
        input,
        tabs,
    ]
    .spacing(SPF_2);
    if let Some(history) = history {
        body = body.push(history);
    }
    body = body
        .push(column(rows).spacing(SPF_0_5))
        .push(column(footer).spacing(SPF_0_5));
    container(body)
        .width(Length::Fixed(PALETTE_WIDTH))
        .padding(SP_3)
        .style(move |_theme| card_style(theme))
        .into()
}
