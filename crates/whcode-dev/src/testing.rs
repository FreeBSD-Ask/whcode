//! 构建工具与测试夹具的临时目录／文件 RAII 守卫（零内部依赖、零外部依赖）。
//!
//! 与 `whcode_platform::testing` 同源设计：离开作用域或 panic 展开时删除临时对象，
//! 避免宿主 TEMP 持续累积。`whcode-dev` 的硬边界禁止依赖内部 crate，
//! 因此在此独立提供等价能力，不引入 `whcode-platform` 依赖。

use std::cell::RefCell;
use std::ops::Deref;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static SEQ: AtomicU64 = AtomicU64::new(1);

struct ThreadCleanup {
    items: Vec<(PathBuf, bool)>,
}

impl Drop for ThreadCleanup {
    fn drop(&mut self) {
        for (path, is_dir) in self.items.drain(..) {
            if is_dir {
                let _cleanup = std::fs::remove_dir_all(&path);
            } else {
                let _cleanup = std::fs::remove_file(&path);
            }
            for attempt in 1..=3u64 {
                if std::fs::symlink_metadata(&path).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20 * attempt));
                if is_dir {
                    let _cleanup = std::fs::remove_dir_all(&path);
                } else {
                    let _cleanup = std::fs::remove_file(&path);
                }
            }
        }
    }
}

thread_local! {
    static CLEANUP: RefCell<ThreadCleanup> = const { RefCell::new(ThreadCleanup { items: Vec::new() }) };
}

fn register(path: &Path, is_dir: bool) {
    CLEANUP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            guard.items.push((path.to_path_buf(), is_dir));
        }
    });
}

/// 唯一临时目录守卫：Drop 时删除整个目录树（含 Windows 句柄释放退避重试）。
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// 返回临时目录路径。
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TempDir {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_dir_all(&self.path);
        for attempt in 1..=4u64 {
            if std::fs::symlink_metadata(&self.path).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25 * attempt));
            let _cleanup = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// 唯一临时文件路径守卫（不创建文件）：Drop 时尽力删除。
#[derive(Debug)]
pub struct TempFile {
    path: PathBuf,
}

impl TempFile {
    /// 返回临时文件路径。
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TempFile {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempFile {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TempFile {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_file(&self.path);
        for attempt in 1..=3u64 {
            if std::fs::symlink_metadata(&self.path).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20 * attempt));
            let _cleanup = std::fs::remove_file(&self.path);
        }
    }
}

fn io_err(message: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
}

fn normalize_prefix(prefix: &str) -> std::io::Result<String> {
    if prefix.is_empty()
        || !prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(io_err(
            "测试临时目录前缀只允许 ASCII 字母数字、连字符与下划线",
        ));
    }
    Ok(if prefix.starts_with("whcode-") {
        prefix.to_string()
    } else {
        format!("whcode-{prefix}")
    })
}

fn root_dir() -> std::io::Result<PathBuf> {
    let root = std::env::var_os("WHCODE_TEST_TMP_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if root
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io_err("测试临时根目录不得包含 .. 分量"));
    }
    std::fs::create_dir_all(&root)?;
    Ok(root)
}

/// 创建唯一临时目录守卫并返回。
///
/// # Errors
///
/// 前缀非法、临时根含 `..` 或目录创建失败时返回错误。
pub fn temp_dir_path(prefix: &str) -> std::io::Result<PathBuf> {
    let normalized = normalize_prefix(prefix)?;
    let root = root_dir()?;
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!("{normalized}-{pid}-{seq}"));
        match std::fs::create_dir(&candidate) {
            Ok(()) => {
                register(&candidate, true);
                return Ok(candidate);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "测试临时目录重试 32 次后仍冲突",
    ))
}

/// 生成唯一临时文件路径（不创建文件），同时登记至线程局部清理簿。
///
/// # Errors
///
/// 前缀或后缀非法、临时根含 `..` 时返回错误。
pub fn temp_file_path(prefix: &str, suffix: &str) -> std::io::Result<PathBuf> {
    if !suffix
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(io_err("测试临时文件后缀只允许 ASCII 字母数字与 . - _"));
    }
    let normalized = normalize_prefix(prefix)?;
    let root = root_dir()?;
    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = root.join(format!("{normalized}-{pid}-{seq}{suffix}"));
    register(&path, false);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_paths_have_expected_prefix_and_suffix() {
        let dir = temp_dir_path("dev-registry").expect("创建登记目录");
        let file = temp_file_path("dev-registry-file", ".json").expect("生成登记文件");
        assert!(dir.is_dir());
        assert!(
            dir.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("whcode-dev-registry-"))
        );
        assert!(file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("whcode-dev-registry-file-") && n.ends_with(".json")));
        std::fs::write(dir.join("x.txt"), b"x").expect("写子文件");
        std::fs::write(&file, b"{}").expect("写文件");
        assert_eq!(
            temp_file_path("bad", "../escape")
                .expect_err("拒绝路径后缀")
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        // 两条路径由线程局部清理簿在本测试线程退出时回收。
    }
}
