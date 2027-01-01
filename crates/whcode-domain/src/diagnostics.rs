//! 统一库层诊断通道（SA-008）：库 crate 的降级诊断唯一出口。
//!
//! 口径（`docs/guides/production-panic-allowlist.md`）：
//! - 库层（`whcode-app`／`whcode-ssh`／`whcode-web`／`whcode-lsp`／`whcode-platform` 等）的
//!   降级诊断经本模块 [`emit`] 输出到 stderr，业务模块不再直接调用 `eprintln!`；装配根与
//!   开发工具（`whcode-bin`／`whcode-dev`）的用户输出不适用本条。
//! - `scope` 是静态子系统名（`app`／`ssh`／`web`／`lsp`／`platform`），不插值会话标识、
//!   路径或凭据；`message` 只承载可操作的静态说明与已脱敏的错误文案（与 AGENTS.md §5.2
//!   同口径）。
//! - 输出经可失败的 `write!` 而非 `eprintln!`（后者在 stderr 写失败时 panic），写入失败
//!   静默忽略，不中断主流程。
//! - 单条消息按字符数截断到 [`MAX_DIAGNOSTIC_CHARS`]，避免长输出撑爆终端或日志。

use std::io::Write;

/// 单条诊断消息的最大字符数（超出截断并追加省略号）。
pub const MAX_DIAGNOSTIC_CHARS: usize = 2048;

/// 输出一条库层诊断到 stderr（`whcode[<scope>]: <message>`）。
///
/// 写入失败（例如 stderr 已关闭）不影响主流程。
pub fn emit(scope: &str, message: &str) {
    let line = render_line(scope, message);
    // 绑定到带下划线的局部变量：显式表达“丢弃写入结果”，避免 `let _ =` 触发
    // `let_underscore_drop`（ADR-149 §2.3）；写入失败仍静默忽略。
    let _stderr_write = writeln!(std::io::stderr().lock(), "{line}");
}

/// 渲染单行诊断文本（`whcode[<scope>]: <message>`，超长按字符截断）。
fn render_line(scope: &str, message: &str) -> String {
    let mut out = format!("whcode[{scope}]: ");
    if message.chars().count() > MAX_DIAGNOSTIC_CHARS {
        out.extend(message.chars().take(MAX_DIAGNOSTIC_CHARS));
        out.push('…');
    } else {
        out.push_str(message);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_line_prefixes_scope_and_keeps_message() {
        let line = render_line("app", "快照写入失败（本轮照常请求）");
        assert_eq!(line, "whcode[app]: 快照写入失败（本轮照常请求）");
    }

    #[test]
    fn render_line_truncates_long_multibyte_message_on_char_boundary() {
        let long = "字".repeat(MAX_DIAGNOSTIC_CHARS + 5);
        let line = render_line("ssh", &long);
        assert!(line.ends_with('…'));
        assert_eq!(
            line.chars().filter(|ch| *ch == '字').count(),
            MAX_DIAGNOSTIC_CHARS
        );
    }

    #[test]
    fn render_line_keeps_exact_limit_without_ellipsis() {
        let exact = "a".repeat(MAX_DIAGNOSTIC_CHARS);
        let line = render_line("web", &exact);
        assert!(!line.ends_with('…'));
        assert_eq!(line.len(), "whcode[web]: ".len() + MAX_DIAGNOSTIC_CHARS);
    }
}
