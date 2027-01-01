//! 门禁工具的路径边界helper（T457）；多个子命令共用同一套 CLI 路径限制口径。
//!
//! 对应 Python 版脚本里的 `_safe_path`（SonarCloud pythonsecurity:S8707）：
//! CLI 传入的路径必须落在基准目录（通常是仓库根）内，越界即失败。

use std::path::{Path, PathBuf};

/// 与 Python `pathlib` 的构造口径一致：`/` 归一为平台分隔符，门禁输出文案因此同形
/// （Windows 上 `--dir D:/dist` 的提示行也写作 `D:\dist`）。
#[must_use]
pub(crate) fn native_separators(raw: &str) -> String {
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
pub(crate) fn safe_path(raw: &str, base: &Path) -> Result<PathBuf, String> {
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
    // 自底向上找第一个存在的祖先，canonicalize 后拼回剩余段。只解析一级 parent 不够：
    // CI 的 Windows 临时目录常用 8.3 短名（如 `RUNNER~1`），`canonicalize(base)` 会展开为
    // 长名，而未展开的 `target/out` 仍带短名，前缀比较会误判越界（2026-12-05 CI 实测）。
    let mut suffix: Vec<&std::ffi::OsStr> = Vec::new();
    let mut cursor = path;
    loop {
        if let Ok(resolved) = std::fs::canonicalize(cursor) {
            let mut out = strip_verbatim(resolved);
            for part in suffix.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (cursor.parent(), cursor.file_name()) {
            (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => {
                suffix.push(name);
                cursor = parent;
            }
            _ => break,
        }
    }
    std::path::absolute(raw).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(_tag: &str) -> PathBuf {
        static COUNTER: OnceLock<AtomicUsize> = OnceLock::new();
        let _id = COUNTER
            .get_or_init(|| AtomicUsize::new(0))
            .fetch_add(1, Ordering::SeqCst);
        let dir = whcode_dev::testing::temp_dir_path("whcode-paths").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    #[test]
    fn safe_path_accepts_inside_and_rejects_escape() {
        let dir = temp_dir("safe");
        let base = dir.join("base");
        std::fs::create_dir_all(&base).expect("建 base");
        let resolved = safe_path(&dir.join("base/ok.txt").to_string_lossy(), &base);
        let accepted = resolved.expect("基准目录内的路径必须接受");
        assert!(
            accepted.ends_with("ok.txt"),
            "接受时必须保留文件名：{}",
            accepted.display()
        );
        let outside = dir.join("outside.txt");
        let error = safe_path(&outside.to_string_lossy(), &base).expect_err("越界应失败");
        assert!(error.contains("路径越界"), "{error}");
    }

    #[test]
    fn safe_path_resolves_missing_ancestors_inside_base() {
        let dir = temp_dir("deep");
        let base = dir.join("base");
        std::fs::create_dir_all(&base).expect("建 base");
        // a／b／c 均不存在：应沿祖先链解析 base 后拼回，不得因短名展开误判越界。
        let accepted = safe_path("a/b/c/out.json", &base).expect("不存在的后代路径必须接受");
        assert!(
            accepted.ends_with("a/b/c/out.json"),
            "接受时必须保持相对结构：{}",
            accepted.display()
        );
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
