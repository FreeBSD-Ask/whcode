//! 对话正文 markdown 最小集（z.M.077／FR-812；与 GUI `md_project` 和 Web `markdown.js`
//! 同规则）：标题 1—6、无序列表、代码围栏、行内码、http／https 链接；其余语法按普通
//! 文本呈现。TUI 只做显示投影，不改写正文；流式帧每帧从当前完整 `text` 重新投影，
//! 不维护第二份正文或逐词 reveal 队列（结束态与投影行文本一致）。

use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

/// 单行 markdown 结构（与 GUI `MdLineKind`／Web `projectMarkdown` 的 kind 同名）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MdLineKind {
    /// 普通文本行（空行也产出空文本行，保持结构）。
    Text,
    /// 1—6 级标题。
    Heading,
    /// 无序列表项。
    Bullet,
    /// 围栏代码块内容行。
    Code,
}

/// 行内段：行内码、普通文本或 http／https 链接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdSeg {
    /// 是否行内码（反引号配对）。
    pub mono: bool,
    /// 显示文本（链接段与 URL 相同）。
    pub text: String,
    /// http／https 链接目标（普通段为 `None`）。
    pub link: Option<String>,
}

/// 单行投影结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdLine {
    /// 行类型。
    pub kind: MdLineKind,
    /// 行内段列表。
    pub segs: Vec<MdSeg>,
}

fn plain(mono: bool, text: &str) -> MdSeg {
    MdSeg {
        mono,
        text: text.to_string(),
        link: None,
    }
}

/// 链接终止字符（与 GUI／Web 同规则）。
fn is_link_stop(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\'' | '`')
}

/// 链接尾随标点（与 GUI／Web 同规则）。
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
            segs.push(plain(false, &text[cursor..start]));
        }
        segs.push(MdSeg {
            mono: false,
            text: url.to_string(),
            link: Some(url.to_string()),
        });
        cursor = start + url.len();
    }
    if cursor < text.len() {
        segs.push(plain(false, &text[cursor..]));
    }
    segs
}

/// 行内切分：把反引号配对为行内码，普通段再切 http(s) 链接。
fn split_inline_code(line: &str) -> Vec<MdSeg> {
    let mut parts = Vec::new();
    for (index, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        if index % 2 == 1 {
            parts.push(plain(true, part));
        } else {
            parts.extend(split_links(part));
        }
    }
    if parts.is_empty() {
        parts.push(plain(false, ""));
    }
    parts
}

/// 把对话正文投影为行列表（空行产出空 Text 行保结构；与 GUI `md_project` 同规则）。
#[must_use]
pub fn project(text: &str) -> Vec<MdLine> {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for raw in text.lines() {
        if raw.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            lines.push(MdLine {
                kind: MdLineKind::Code,
                segs: vec![plain(true, raw)],
            });
            continue;
        }
        let trimmed = raw.trim_start();
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            lines.push(MdLine {
                kind: MdLineKind::Heading,
                segs: split_inline_code(trimmed[hashes..].trim_start()),
            });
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
            continue;
        }
        lines.push(MdLine {
            kind: MdLineKind::Text,
            segs: split_inline_code(raw),
        });
    }
    lines
}

/// 把一行 markdown 渲染为终端带样式段（base 为终端基础样式；标题加粗、代码变暗、
/// 链接下划线、列表加显式“• ”前缀）。
#[must_use]
pub fn render_spans(line: &MdLine, base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    if line.kind == MdLineKind::Bullet {
        spans.push(Span::styled("• ".to_string(), base));
    }
    let line_style = match line.kind {
        MdLineKind::Heading => base.add_modifier(Modifier::BOLD),
        MdLineKind::Code => base.add_modifier(Modifier::DIM),
        MdLineKind::Text | MdLineKind::Bullet => base,
    };
    if line.segs.is_empty() {
        spans.push(Span::styled(" ".to_string(), line_style));
    }
    for seg in &line.segs {
        let mut style = line_style;
        if seg.mono {
            style = style.add_modifier(Modifier::DIM);
        }
        if seg.link.is_some() {
            style = style.add_modifier(Modifier::UNDERLINED);
        }
        spans.push(Span::styled(seg.text.clone(), style));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_covers_minimal_markdown_set() {
        let lines = project(
            "# 标题\n\n- 项目一\n* 项目二\n```\nlet x = 1;\n```\n行内 `code` 与 https://example.com/a?x=1#f。",
        );
        assert_eq!(lines[0].kind, MdLineKind::Heading);
        assert_eq!(lines[0].segs[0].text, "标题");
        assert_eq!(lines[1].kind, MdLineKind::Text, "空行保留结构");
        assert_eq!(lines[1].segs[0].text, "");
        assert_eq!(lines[2].kind, MdLineKind::Bullet);
        assert_eq!(lines[2].segs[0].text, "项目一");
        assert_eq!(lines[3].kind, MdLineKind::Bullet);
        assert_eq!(lines[3].segs[0].text, "项目二");
        assert_eq!(lines[4].kind, MdLineKind::Code);
        assert_eq!(lines[4].segs[0].text, "let x = 1;");
        assert!(lines[4].segs[0].mono);
        let last = &lines[5];
        assert_eq!(last.kind, MdLineKind::Text);
        assert_eq!(last.segs[0].text, "行内 ");
        assert!(last.segs[1].mono);
        assert_eq!(last.segs[1].text, "code");
        assert_eq!(last.segs[2].text, " 与 ");
        assert_eq!(
            last.segs[3].link.as_deref(),
            Some("https://example.com/a?x=1#f"),
            "尾随句号不属于链接"
        );
        assert_eq!(last.segs[4].text, "。");
    }

    #[test]
    fn unknown_syntax_and_links_inside_code_stay_plain() {
        let lines = project(
            "### 三级\n####### 不是标题\n1. 有序列表\n`https://in.code`\n```\nhttps://in.fence/x\n```",
        );
        assert_eq!(lines[0].kind, MdLineKind::Heading);
        assert_eq!(lines[1].kind, MdLineKind::Text, "7 个 # 不是标题");
        assert_eq!(lines[2].kind, MdLineKind::Text, "有序列表按普通文本");
        assert_eq!(lines[3].segs[0].text, "https://in.code");
        assert!(lines[3].segs[0].mono, "行内码内不识别链接");
        assert_eq!(lines[4].kind, MdLineKind::Code);
        assert!(lines[4].segs[0].mono, "围栏内不识别链接");
    }

    #[test]
    fn streaming_prefix_projects_deterministically_and_final_matches() {
        let full = "## 流式\n- 第一项\n- 第二项\n正文 `x`";
        let mut accumulated = String::new();
        let mut last = Vec::new();
        for chunk in ["## 流", "式\n- 第一", "项\n- 第二项\n正文 `x`"] {
            accumulated.push_str(chunk);
            last = project(&accumulated);
        }
        assert_eq!(last, project(full), "逐块追加的最终投影与全文一致");
        assert_eq!(last[0].kind, MdLineKind::Heading);
        assert_eq!(last[1].kind, MdLineKind::Bullet);
    }

    #[test]
    fn render_spans_marks_heading_code_and_links() {
        let base = Style::default();
        let heading = render_spans(
            &MdLine {
                kind: MdLineKind::Heading,
                segs: vec![plain(false, "标题")],
            },
            base,
        );
        assert!(
            heading[0].style.add_modifier.contains(Modifier::BOLD),
            "标题必须加粗"
        );
        let bullet = render_spans(
            &MdLine {
                kind: MdLineKind::Bullet,
                segs: vec![plain(false, "项")],
            },
            base,
        );
        assert_eq!(bullet[0].content.as_ref(), "• ");
        let link = render_spans(
            &MdLine {
                kind: MdLineKind::Text,
                segs: vec![MdSeg {
                    mono: false,
                    text: "https://example.com".to_string(),
                    link: Some("https://example.com".to_string()),
                }],
            },
            base,
        );
        assert!(
            link[0].style.add_modifier.contains(Modifier::UNDERLINED),
            "链接必须下划线"
        );
    }

    #[test]
    fn chat_row_lines_expands_assistant_and_caps_lines() {
        use crate::{ChatRow, chat_row_lines};
        use whcode_domain::i18n::I18n;
        let texts = I18n::default();
        let base = Style::default();
        let assistant = ChatRow::Assistant {
            text: "# 标题\n- 项\n正文".to_string(),
        };
        let lines = chat_row_lines(&assistant, &texts, base, "");
        assert_eq!(lines.len(), 3, "assistant markdown 展开为多行");
        let user = ChatRow::User {
            text: "你好".to_string(),
        };
        let lines = chat_row_lines(&user, &texts, base, " …");
        assert_eq!(lines.len(), 1, "非 assistant 行保持单行");
        let long = ChatRow::Assistant {
            text: (0..500)
                .map(|index| format!("行{index}"))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        let lines = chat_row_lines(&long, &texts, base, "");
        assert_eq!(lines.len(), 400, "超限行数有界");
    }
}
