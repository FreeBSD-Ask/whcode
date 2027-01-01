//! 测试用 RAII 临时目录／文件守卫与线程局部清理簿。
//!
//! - `TempDir`／`TempFile`：作用域守卫，离开作用域或 panic 展开时立即清理；
//! - `temp_dir_path`／`temp_file_path`：返回 `PathBuf` 的旧夹具低改动入口，
//!   同时登记到**线程局部**清理簿。Rust 测试框架为每条测试创建独立线程，
//!   线程退出时 thread-local 析构保证执行（含 panic 展开），从而无残留；
//!   不使用进程级 static Drop（Rust 不保证其运行）且保持零 `unsafe`。

use std::cell::RefCell;
use std::ffi::OsString;
use std::ops::Deref;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static SEQ: AtomicU64 = AtomicU64::new(1);

struct ThreadCleanup {
    items: Vec<(PathBuf, bool)>,
}

impl ThreadCleanup {
    fn register(&mut self, path: &Path, is_dir: bool) {
        self.items.push((path.to_path_buf(), is_dir));
    }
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
            guard.register(path, is_dir);
        }
    });
}

/// 测试临时目录守卫：创建唯一目录，并在 Drop 时尽力删除整个目录树。
///
/// 目录名统一为 `{whcode-前缀}-{pid}-{seq}`：当传入 `prefix` 不以 `whcode-` 开头时
/// 自动补全该前缀，使意外残留的目录也能被 `clean` 的 `whcode-*` 临时扫描回收。
/// 前缀仅允许 ASCII 字母数字、`-` 与 `_`（因此拒绝路径分隔符、`..`、非 ASCII 与空串）。
/// 本类型不实现 `Clone`，避免多个守卫指向同一目录产生重复删除语义。
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// 在默认临时根目录下创建唯一临时目录。
    ///
    /// 根目录优先取非空环境变量 `WHCODE_TEST_TMP_ROOT`（不得含 `..` 路径分量），
    /// 未设置或为空串时回退到 `std::env::temp_dir()`。最终子目录用 `create_dir`
    /// 原子创建，遇到重名最多重试 32 次。
    pub fn new(prefix: &str) -> std::io::Result<Self> {
        let normalized = normalize_prefix(prefix)?;
        let root = resolve_root(
            std::env::var_os("WHCODE_TEST_TMP_ROOT"),
            std::env::temp_dir(),
        )?;
        create_in_root(&root, &normalized)
    }

    /// 在指定根目录下创建唯一临时目录（不读取环境变量）。
    ///
    /// 根目录不存在时先以 `create_dir_all` 创建；`root` 不得含 `..` 路径分量。
    pub fn new_in(root: &Path, prefix: &str) -> std::io::Result<Self> {
        reject_parent_components(root)?;
        let normalized = normalize_prefix(prefix)?;
        create_in_root(root, &normalized)
    }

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
            // Windows 杀软或句柄释放可能滞后，做有界退避重试；Drop 中绝不 panic。
            std::thread::sleep(Duration::from_millis(25 * attempt));
            let _cleanup = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// 测试临时文件守卫：只登记唯一路径（不创建文件），Drop 时尽力删除。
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

/// 创建唯一临时目录并返回路径，同时登记至线程局部清理簿。
///
/// # Errors
///
/// 前缀非法、临时根含 `..` 或目录创建失败时返回错误。
pub fn temp_dir_path(prefix: &str) -> std::io::Result<PathBuf> {
    let normalized = normalize_prefix(prefix)?;
    let root = resolve_root(
        std::env::var_os("WHCODE_TEST_TMP_ROOT"),
        std::env::temp_dir(),
    )?;
    let path = create_unique_path(&root, &normalized)?;
    register(&path, true);
    Ok(path)
}

/// 返回唯一临时文件路径（不创建文件），同时登记至线程局部清理簿。
/// `suffix` 只允许 ASCII 字母数字、点、连字符与下划线，且不得含路径分量。
///
/// # Errors
///
/// 前缀或后缀非法、临时根含 `..` 时返回错误。
pub fn temp_file_path(prefix: &str, suffix: &str) -> std::io::Result<PathBuf> {
    if !suffix
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(invalid_input(
            "测试临时文件后缀只允许 ASCII 字母数字与 . - _",
        ));
    }
    let normalized = normalize_prefix(prefix)?;
    let root = resolve_root(
        std::env::var_os("WHCODE_TEST_TMP_ROOT"),
        std::env::temp_dir(),
    )?;
    reject_parent_components(&root)?;
    std::fs::create_dir_all(&root)?;
    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = root.join(format!("{normalized}-{pid}-{seq}{suffix}"));
    reject_parent_components(&path)?;
    register(&path, false);
    Ok(path)
}

fn invalid_input(message: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
}

fn has_parent_component(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, Component::ParentDir))
}

fn reject_parent_components(path: &Path) -> std::io::Result<()> {
    if has_parent_component(path) {
        return Err(invalid_input("测试临时目录路径不得包含 .. 分量"));
    }
    Ok(())
}

fn resolve_root(env_root: Option<OsString>, fallback: PathBuf) -> std::io::Result<PathBuf> {
    let root = match env_root.filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => fallback,
    };
    reject_parent_components(&root)?;
    Ok(root)
}

fn normalize_prefix(prefix: &str) -> std::io::Result<String> {
    if prefix.is_empty()
        || !prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(invalid_input(
            "测试临时目录前缀只允许 ASCII 字母数字、连字符与下划线",
        ));
    }
    let normalized = if prefix.starts_with("whcode-") {
        prefix.to_string()
    } else {
        format!("whcode-{prefix}")
    };
    Ok(normalized)
}

fn create_unique_path(root: &Path, normalized_prefix: &str) -> std::io::Result<PathBuf> {
    reject_parent_components(root)?;
    std::fs::create_dir_all(root)?;
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!("{normalized_prefix}-{pid}-{seq}"));
        reject_parent_components(&candidate)?;
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "测试临时目录重试 32 次后仍与既有目录冲突",
    ))
}

fn create_in_root(root: &Path, normalized_prefix: &str) -> std::io::Result<TempDir> {
    Ok(TempDir {
        path: create_unique_path(root, normalized_prefix)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_prefix_is_normalized() {
        let first = TempDir::new("unit").expect("创建第一个临时目录");
        let second = TempDir::new("whcode-unit").expect("创建第二个临时目录");
        assert_ne!(first.path(), second.path());
        let name = first
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .expect("目录名为 UTF-8");
        assert!(name.starts_with("whcode-unit-"), "前缀须归一化：{name}");
        let via_deref: &Path = &first;
        assert_eq!(via_deref, first.path());
    }

    #[test]
    fn drop_removes_nested_content_and_ignores_manual_delete() {
        let captured = {
            let dir = TempDir::new("drop-check").expect("创建临时目录");
            let nested = dir.join("a").join("b");
            std::fs::create_dir_all(&nested).expect("建嵌套目录");
            std::fs::write(nested.join("f.txt"), b"data").expect("写文件");
            dir.to_path_buf()
        };
        assert!(!captured.exists(), "Drop 后嵌套目录树应已删除");

        let manually_removed = TempDir::new("manual-remove").expect("创建临时目录");
        let path = manually_removed.path().to_path_buf();
        std::fs::remove_dir_all(&path).expect("预先手动删除");
        drop(manually_removed);
        assert!(!path.exists());
    }

    #[test]
    fn new_in_uses_explicit_root_and_rejects_parent_components() {
        let outer = TempDir::new("outer").expect("创建外层目录");
        let root = outer.path().join("custom-root");
        {
            let inner = TempDir::new_in(&root, "sub").expect("在指定根目录创建");
            assert_eq!(inner.path().parent(), Some(root.as_path()));
            assert!(inner.path().exists());
        }
        assert!(root.exists(), "new_in 的守卫只清理叶子目录");

        let err = TempDir::new_in(Path::new("outer/../escape"), "sub").expect_err("拒绝 .. 根目录");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        let err = TempDir::new_in(&root, "../escape").expect_err("拒绝含 .. 的前缀");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn invalid_prefixes_are_rejected() {
        for prefix in ["", "..", "a/b", "a\\b", "测试前缀", "bad.prefix"] {
            let err = TempDir::new(prefix).expect_err("非法前缀必须拒绝");
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn resolve_root_handles_env_override_without_mutating_env() {
        let fallback = PathBuf::from("fallback-root");
        assert_eq!(
            resolve_root(None, fallback.clone()).expect("未设置环境变量"),
            fallback
        );
        assert_eq!(
            resolve_root(Some(OsString::from("")), fallback.clone()).expect("空环境变量回退默认值"),
            fallback
        );
        assert_eq!(
            resolve_root(
                Some(OsString::from("custom-tmp-root")),
                PathBuf::from("unused-fallback"),
            )
            .expect("非空环境变量优先"),
            PathBuf::from("custom-tmp-root")
        );
        let err = resolve_root(
            Some(OsString::from("custom/../escape")),
            PathBuf::from("unused-fallback"),
        )
        .expect_err("环境变量根目录含 .. 时拒绝");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn registered_temp_paths_have_expected_prefix_and_suffix() {
        let dir = temp_dir_path("registry-dir").expect("创建登记目录");
        let file = temp_file_path("registry-file", ".json").expect("生成登记文件路径");
        assert!(dir.is_dir());
        assert!(
            dir.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("whcode-registry-dir-"))
        );
        assert!(
            file.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("whcode-registry-file-") && n.ends_with(".json"))
        );
        std::fs::write(dir.join("child.txt"), b"data").expect("写子文件");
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
