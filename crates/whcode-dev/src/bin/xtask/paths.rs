//! 门禁工具的路径边界helper（T457）；多个子命令共用同一套 CLI 路径限制口径。
//!
//! 对应 Python 版脚本里的 `_safe_path`（SonarCloud pythonsecurity:S8707）：
//! CLI 传入的路径必须落在基准目录（通常是仓库根）内，越界即失败。

use std::path::{Path, PathBuf};

/// 与 Python `pathlib` 的构造口径一致：`/` 归一为平台分隔符，门禁输出文案因此同形
/// （Windows 上 `--dir D:/dist` 的提示行也写作 `D:\dist`）。
#[must_use]
pub fn native_separators(raw: &str) -> String {
    if std::path::MAIN_SEPARATOR == '/' {
        raw.to_string()
    } else {
        raw.replace('/', std::path::MAIN_SEPARATOR_STR)
    }
}

/// 把 CLI 输入路径限制在 `base` 内（原 `_safe_path`）。
///
/// 已存在的路径按真实路径解析；不存在的路径把最后一个已存在的祖先目录解析后
/// 拼回文件名，保持与基准目录同为规范化形式（Windows 下避免 `\\?\` 前缀不一致）。
///
/// # Errors
///
/// 基准目录无法解析，或输入路径越出基准目录时返回错误文本。
pub fn safe_path(raw: &str, base: &Path) -> Result<PathBuf, String> {
    // 相对路径按基准目录拼接（与 Python `_safe_path` 的 `join(base, raw)` 同口径），
    // 报错文案仍用调用者传入的原样字符串。
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        base.join(raw)
    };
    let resolved = resolve_path(&candidate.to_string_lossy());
    let base_dir = std::fs::canonicalize(base)
        .or_else(|_| std::path::absolute(base))
        .map(strip_verbatim)
        .map_err(|err| format!("无法解析基准目录 {}：{err}", base.display()))?;
    if resolved != base_dir && !resolved.starts_with(&base_dir) {
        return Err(format!(
            "路径越界（必须在 {} 内）：{raw}",
            base_dir.display()
        ));
    }
    Ok(resolved)
}

/// Windows `canonicalize` 返回 `\\?\` 前缀；剥离后与用户传入的书写形式一致，
/// 使门禁输出文案与 Python `os.path.realpath` 的展示同形（UNC 形式同步还原）。
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

fn resolve_path(raw: &str) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(raw) {
        return strip_verbatim(resolved);
    }
    let path = Path::new(raw);
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(file)) if !parent.as_os_str().is_empty() => {
            match std::fs::canonicalize(parent) {
                Ok(parent) => strip_verbatim(parent).join(file),
                Err(_) => std::path::absolute(raw).unwrap_or_else(|_| path.to_path_buf()),
            }
        }
        _ => std::path::absolute(raw).unwrap_or_else(|_| path.to_path_buf()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: OnceLock<AtomicUsize> = OnceLock::new();
        let id = COUNTER
            .get_or_init(|| AtomicUsize::new(0))
            .fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("whcode-paths-{tag}-{id}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    #[test]
    fn safe_path_accepts_inside_and_rejects_escape() {
        let dir = temp_dir("safe");
        let base = dir.join("base");
        std::fs::create_dir_all(&base).expect("建 base");
        assert!(safe_path(&dir.join("base/ok.txt").to_string_lossy(), &base).is_ok());
        let outside = dir.join("outside.txt");
        let error = safe_path(&outside.to_string_lossy(), &base).expect_err("越界应失败");
        assert!(error.contains("路径越界"), "{error}");
    }

    #[test]
    fn native_separators_uses_platform_separator() {
        assert_eq!(
            native_separators("a/b/c"),
            format!(
                "a{}b{}c",
                std::path::MAIN_SEPARATOR,
                std::path::MAIN_SEPARATOR
            )
        );
        assert_eq!(native_separators("plain"), "plain");
    }
}
