//! # 展示边界文本消毒（L-5）
//!
//! 不可信内容（模型输出、工具输出、文件正文、会话标题）进入终端前必须剥离控制序列
//! 字符：ESC 序列可改变终端状态（标题、调色板、剪贴板 OSC 52、光标），属于内容注入面。
//! 保留换行与制表（唯一有排版意义的两类），其余 C0、DEL 与 C1 一律移除。
//!
//! 本函数只做字符级白名单过滤，不解析 ANSI 语法；需要着色的地方由前端自己生成样式，
//! 内容永不携带样式。

/// 剥离终端控制字符（保留 `\n` 与 `\t`）。
///
/// 覆盖：C0（0x00—0x1F，除 0x09／0x0A）、DEL（0x7F）与 C1（0x80—0x9F）。
/// 非字符（如孤立代理项不可能出现在 `&str`）与正常 Unicode 原样保留。
#[must_use]
pub fn strip_terminal_controls(text: &str) -> String {
    text.chars()
        .filter(|ch| {
            !matches!(
                ch,
                '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}'
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_esc_and_c1_but_keeps_layout() {
        let raw = "ok\u{1b}[31m red \u{1b}]52;c;AAAA\u{7}\u{9b}31m\u{0}\ttab\nline";
        let clean = strip_terminal_controls(raw);
        assert_eq!(clean, "ok[31m red ]52;c;AAAA31m\ttab\nline");
        assert!(!clean.contains('\u{1b}'), "{clean:?}");
        assert!(!clean.contains('\u{9b}'), "{clean:?}");
        assert!(clean.contains('\t') && clean.contains('\n'), "{clean:?}");
    }

    #[test]
    fn preserves_unicode_and_plain_text() {
        for text in ["普通中文", "emoji 🙂 保留", ""] {
            assert_eq!(strip_terminal_controls(text), text);
        }
    }
}
