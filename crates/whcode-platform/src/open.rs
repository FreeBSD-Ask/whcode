//! 系统打开文件与外部链接（T446 G3-03：Office/PDF/图片等以系统默认应用打开；
//! z.M.135／FR-812：外部 http/https 链接交系统默认浏览器）。
//!
//! 桌面 GUI 不内嵌任何浏览器引擎（ADR-026 铁律）：二进制类文件（PDF/Office/图片）
//! 的“预览”委托操作系统默认应用，本模块只负责构造跨平台启动命令。平台差异
//! 全部收敛在此（`cfg(target_os)` 只出现于本 crate）。
//!
//! # 边界
//! - 调用方（`whcode-app::preview`）已做完路径规范化、越界与白名单校验；
//! - 命令以 `spawn`（非 `output`）异步拉起，进程生命周期由系统接管（RAII：子进程
//!   句柄在 spawn 后即释放，不等待退出）；
//! - [`open_url`] 只接受 `http://`／`https://`，拒绝其他 scheme、空白与控制字符。

use std::io;
use std::path::Path;

/// 平台打开命令（纯函数，便于测试与审计；执行见 [`open_path`] 与 [`open_url`]）。
#[must_use]
pub fn open_command(path: &Path) -> (String, Vec<String>) {
    open_target(&path.to_string_lossy())
}

/// 目标参数直传（路径与 URL 共用；不经 shell 二次解释）。
fn open_target(target: &str) -> (String, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        // `explorer.exe <target>`：直接传参数，不经 cmd.exe 解释——`cmd /C start`
        // 会对引号内的 `%VAR%`、`^` 等做二次展开（安全审计 2026-12-20）。
        // explorer 对成功也常返回非零退出码，调用方只 spawn、不判退出码。
        ("explorer.exe".to_string(), vec![target.to_string()])
    }
    #[cfg(not(target_os = "windows"))]
    {
        ("xdg-open".to_string(), vec![target.to_string()])
    }
}

/// 拉起了子进程即返回（生命周期由系统接管）。
fn spawn_target(target: &str) -> io::Result<()> {
    let (program, args) = open_target(target);
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
}

/// 以系统默认应用打开文件。
///
/// # Errors
///
/// 平台无对应打开程序或进程启动失败时返回 [`io::Error`]。
pub fn open_path(path: &Path) -> io::Result<()> {
    let (program, args) = open_command(path);
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
}

/// 以系统默认浏览器打开外部链接（只接受 `http://`／`https://`）。
///
/// # Errors
///
/// URL 不是 http/https、含空白或控制字符时返回 [`io::ErrorKind::InvalidInput`]；
/// 平台无对应打开程序或进程启动失败时返回 [`io::Error`]。
pub fn open_url(url: &str) -> io::Result<()> {
    let allowed = url.starts_with("http://") || url.starts_with("https://");
    if !allowed {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "只允许 http/https 链接",
        ));
    }
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "链接含非法字符",
        ));
    }
    spawn_target(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_is_whitelisted_program_and_passes_path_as_argument() {
        let path = Path::new("C:\\docs\\报告.pdf");
        let (program, args) = open_command(path);
        #[cfg(target_os = "windows")]
        {
            // 不经 cmd.exe：路径作为独立参数，`%VAR%`／`^` 不会被二次解释。
            assert_eq!(program, "explorer.exe");
            assert_eq!(args, vec!["C:\\docs\\报告.pdf"]);
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert_eq!(program, "xdg-open");
            assert_eq!(args, vec!["C:\\docs\\报告.pdf"]);
        }
    }

    /// z.M.135／FR-812：只接受 http/https scheme，其他一律拒绝且不拉起进程。
    #[test]
    fn open_url_rejects_non_http_schemes() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com/a",
            "data:text/html,<script>alert(1)</script>",
            "mailto:a@example.com",
            "",
        ] {
            let err = open_url(url).expect_err("非 http/https 必须拒绝");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{url}");
        }
    }

    /// z.M.135／FR-812：空白与控制字符不进入启动参数。
    #[test]
    fn open_url_rejects_whitespace_and_control() {
        for url in [
            "https://example.com/a b",
            "https://example.com/\n",
            "https://example.com/\u{0000}",
            "http://example.com/\t",
        ] {
            let err = open_url(url).expect_err("含空白或控制字符必须拒绝");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{url}");
        }
    }

    /// z.M.135／FR-812：URL 作为独立参数直传（不经 shell，含查询与片段原样保留）。
    #[test]
    fn open_target_passes_url_verbatim() {
        let url = "https://example.com/path?a=1&b=2#frag";
        let (program, args) = open_target(url);
        #[cfg(target_os = "windows")]
        assert_eq!(program, "explorer.exe");
        #[cfg(not(target_os = "windows"))]
        assert_eq!(program, "xdg-open");
        assert_eq!(args, vec![url]);
    }
}
