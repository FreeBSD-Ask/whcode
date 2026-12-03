//! 工作区文件树数据源（T443／G2 side pane，ADR-102）。
//!
//! GUI 只声明 [`whcode_gui::WorkspaceTree`] 接口、不触碰文件系统（分层门禁）；本模块由
//! 装配根注入。约束：
//! - **懒加载**：每次只读一个目录，不递归扫描工作区；
//! - **有界**：单目录条目上限 `MAX_PER_DIR`，超出标记 `truncated`；
//! - **不跟随符号链接**：链接本身不入列，防止经链接逃出工作区；
//! - **路径校验**：相对目录不得为绝对路径或包含 `..`，规范化后必须仍在工作区根内。

use std::path::{Path, PathBuf};

use whcode_domain::WhError;
use whcode_gui::{FileTreeEntry, FileTreeListing, WorkspaceTree};

/// 单目录条目上限（超出截断并标记，不静默丢弃）。
const MAX_PER_DIR: usize = 200;

/// 工作区文件树：按需读取目录（不建常驻缓存）。
pub struct WorkspaceTreeSource {
    root: PathBuf,
}

impl WorkspaceTreeSource {
    /// 以工作区根构造。
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn resolve(&self, relative: &str) -> Result<PathBuf, WhError> {
        if Path::new(relative).is_absolute()
            || relative.starts_with('/')
            || relative.starts_with('\\')
            || relative.split(['/', '\\']).any(|part| part == "..")
        {
            return Err(WhError::invalid_state("目录路径必须是工作区相对路径"));
        }
        let root = self.root.canonicalize().map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("工作区根不可用：{err}"),
            )
        })?;
        let joined = if relative.is_empty() {
            root.clone()
        } else {
            root.join(relative)
        };
        let resolved = joined.canonicalize().map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("目录不可用：{err}"),
            )
        })?;
        if !resolved.starts_with(&root) {
            return Err(WhError::invalid_state("目录越出工作区根"));
        }
        if !resolved.is_dir() {
            return Err(WhError::invalid_state("目标不是目录"));
        }
        Ok(resolved)
    }
}

impl WorkspaceTree for WorkspaceTreeSource {
    fn entries(&self, relative_dir: &str) -> Result<FileTreeListing, WhError> {
        let dir = self.resolve(relative_dir)?;
        let mut entries: Vec<FileTreeEntry> = Vec::new();
        let mut truncated = false;
        let prefix = relative_dir.trim_matches(['/', '\\']);
        let read = std::fs::read_dir(&dir).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("读取目录失败：{err}"),
            )
        })?;
        for item in read.flatten() {
            if entries.len() >= MAX_PER_DIR {
                truncated = true;
                break;
            }
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            // 不跟随符号链接：链接本身既不入列也不可展开。
            if file_type.is_symlink() {
                continue;
            }
            if !file_type.is_dir() && !file_type.is_file() {
                continue;
            }
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            entries.push(FileTreeEntry {
                name,
                path,
                is_dir: file_type.is_dir(),
            });
        }
        entries.sort_by(|left, right| {
            right
                .is_dir
                .cmp(&left.is_dir)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(FileTreeListing { entries, truncated })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "whcode-tree-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(dir.join("src")).expect("建目录");
        std::fs::write(dir.join("README.md"), "x").expect("写文件");
        std::fs::write(dir.join("src/main.rs"), "fn main(){}").expect("写文件");
        dir
    }

    /// T443：懒加载只读一个目录、目录优先、路径相对；越界与 `..` 显式拒绝。
    #[test]
    fn lists_one_directory_with_bounds() {
        let dir = temp_workspace("list");
        let tree = WorkspaceTreeSource::new(&dir);
        let root = tree.entries("").expect("根目录");
        assert_eq!(root.entries.len(), 2);
        assert!(root.entries[0].is_dir, "目录优先");
        assert_eq!(root.entries[0].path, "src");
        assert!(!root.truncated);
        let src = tree.entries("src").expect("子目录");
        assert_eq!(src.entries[0].path, "src/main.rs");

        let err = tree.entries("../..").expect_err("越界必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        let err = tree.entries("/abs").expect_err("绝对路径必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        let _ = std::fs::remove_dir_all(dir);
    }
}
