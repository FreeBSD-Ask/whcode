//! 系统打开文件（T446 G3-03：Office/PDF/图片等以系统默认应用打开）。
//!
//! 桌面 GUI 不内嵌任何浏览器引擎（ADR-026 铁律）：二进制类文件（PDF/Office/图片）
//! 的“预览”委托操作系统默认应用，本模块只负责构造跨平台启动命令。平台差异
//! 全部收敛在此（`cfg(target_os)` 只出现于本 crate）。
//!
//! # 边界
//! - 调用方（`whcode-app::preview`）已做完路径规范化、越界与白名单校验；
//! - 命令以 `spawn`（非 `output`）异步拉起，进程生命周期由系统接管（RAII：子进程
//!   句柄在 spawn 后即释放，不等待退出）。

use std::io;
use std::path::Path;

/// 平台打开命令（纯函数，便于测试与审计；执行见 [`open_path`]）。
#[must_use]
pub fn open_command(path: &Path) -> (String, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        // `explorer.exe <path>`：直接传参数，不经 cmd.exe 解释——`cmd /C start`
        // 会对引号内的 `%VAR%`、`^` 等做二次展开（安全审计 2026-12-20）。
        // explorer 对成功也常返回非零退出码，调用方只 spawn、不判退出码。
        (
            "explorer.exe".to_string(),
            vec![path.to_string_lossy().into_owned()],
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            "xdg-open".to_string(),
            vec![path.to_string_lossy().into_owned()],
        )
    }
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
}
