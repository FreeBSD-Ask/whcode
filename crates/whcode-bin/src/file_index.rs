//! 工作区文件索引（GUI“@ 文件”候选，ADR-102 第六批“仍缺”项收口）。
//!
//! GUI 只声明 [`whcode_gui::FileIndex`] 接口、不触碰文件系统（分层门禁）；遍历在本模块，
//! 由装配根注入。约束：
//! - **有界**：深度与条目数均设上限，避免大仓库拖慢输入响应（项目优先序 1：资源占用）；
//! - **不跟随符号链接**：防止经链接逃出工作区（安全优先序 2）；
//! - **跳过构建与版本控制目录**：`.git`／`target`／`node_modules`／`vendor`／`.whcode`
//!   等，它们的文件不是“@ 文件”的合理候选，且体量最大；
//! - 返回**相对路径**（与提示词里引用的形式一致），匹配为大小写不敏感子串。
//!
//! 另提供只读预览（T446／FR-817）：同一工作区根、路径规范化后必须仍在根内、
//! 只读普通文件、读取有界（超限截断并在结果中标记）、拒绝 NUL 与非 UTF-8 文本。

use std::path::{Path, PathBuf};

use whcode_domain::WhError;
use whcode_gui::{FileIndex, FilePreview, FilePreviewer};
use whcode_runtime::{io_gate, run_bounded};

/// 遍历深度上限（工作区根为 0）。
const MAX_DEPTH: usize = 8;

/// 单次遍历最多收集的条目数（超出即停止，保证输入响应）。
const MAX_ENTRIES: usize = 4_000;

/// 每次返回的最大候选数（GUI 列表有界）。
const MAX_RESULTS: usize = 50;

/// 跳过的目录名（构建产物、版本控制、依赖与内部状态）。
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    "vendor",
    ".whcode",
    "dist",
    "build",
    ".cache",
];

/// 工作区文件索引：按需遍历（不建常驻缓存，避免随工作区增长占用内存）。
pub struct WorkspaceFileIndex {
    root: PathBuf,
}

impl WorkspaceFileIndex {
    /// 以工作区根构造。
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 深度优先收集相对路径（有界）；每个子树独立收集，供并行分片复用。
    fn collect_into(&self, dir: &Path, depth: usize, out: &mut Vec<String>) {
        if depth > MAX_DEPTH || out.len() >= MAX_ENTRIES {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if out.len() >= MAX_ENTRIES {
                return;
            }
            let path = entry.path();
            // `file_type()` 不跟随符号链接：链接本身既不入列也不递归。
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if SKIPPED_DIRS.contains(&name.as_ref()) {
                    continue;
                }
                self.collect_into(&path, depth + 1, out);
            } else if file_type.is_file()
                && let Ok(relative) = path.strip_prefix(&self.root)
            {
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }

    /// 单子树收集（并行任务单元；返回有界相对路径）。
    fn collect_subtree(&self, dir: &Path, depth: usize) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_into(dir, depth, &mut out);
        out
    }

    /// 顶层分片：直接文件与未跳过目录；符号链接不跟随。
    fn top_level(&self) -> (Vec<String>, Vec<PathBuf>) {
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return (files, dirs);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !SKIPPED_DIRS.contains(&name.as_ref()) {
                    dirs.push(path);
                }
            } else if file_type.is_file()
                && let Ok(relative) = path.strip_prefix(&self.root)
            {
                files.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        (files, dirs)
    }
}

impl FileIndex for WorkspaceFileIndex {
    fn files(&self, needle: &str, limit: usize) -> Vec<String> {
        let limit = limit.min(MAX_RESULTS);
        if limit == 0 {
            return Vec::new();
        }
        let (mut all, dirs) = self.top_level();
        if !dirs.is_empty() {
            // FR-826：顶层目录分片并行；共用进程级 I/O 闸门（T455），结果按分片顺序合并。
            let results = run_bounded(dirs, io_gate(), |dir| self.collect_subtree(&dir, 1));
            for (_, mut paths) in results {
                all.append(&mut paths);
            }
        }
        all.truncate(MAX_ENTRIES);
        let needle = needle.trim().to_lowercase();
        let mut matched: Vec<String> = if needle.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|path| path.to_lowercase().contains(&needle))
                .collect()
        };
        // 确定性输出：短路径优先（更可能是用户想要的顶层文件），同长按字典序。
        matched.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        matched.truncate(limit);
        matched
    }
}

/// 工作区文件只读预览（T446／FR-817）。
///
/// 安全与有界口径统一在 [`whcode_app::preview`]：拒绝绝对路径与 `..`；`canonicalize`
/// 后再校验仍以工作区根为前缀（符号链接逃逸同样被拒）；只读普通文件；最多读取
/// `max_bytes`（≤ 硬上限），超限截断并按字符边界回退；含 NUL 或非 UTF-8 视为非文本，
/// 显式报错。本类型只做 GUI trait 适配与系统打开。
pub struct WorkspaceFilePreview {
    root: PathBuf,
}

impl WorkspaceFilePreview {
    /// 以工作区根构造。
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

fn preview_err(message: impl Into<String>) -> WhError {
    WhError::new(whcode_domain::ErrorCode::InvalidState, message.into())
}

impl FilePreviewer for WorkspaceFilePreview {
    fn preview(&self, relative_path: &str, max_bytes: usize) -> Result<FilePreview, WhError> {
        // 路径口径与二进制判定统一在 `whcode_app::preview`（GUI 与 Web 同一实现）。
        let outcome =
            whcode_app::preview::preview_workspace_file(&self.root, relative_path, max_bytes)
                .map_err(|err| preview_err(err.to_string()))?;
        let kind = match outcome.kind {
            whcode_app::preview::PreviewKind::Text => whcode_gui::PreviewKind::Text,
            whcode_app::preview::PreviewKind::Image => whcode_gui::PreviewKind::Image,
            whcode_app::preview::PreviewKind::Document => whcode_gui::PreviewKind::Document,
        };
        Ok(FilePreview {
            path: outcome.path,
            kind,
            content: outcome.content.unwrap_or_default(),
            truncated: outcome.truncated,
        })
    }

    fn open(&self, relative_path: &str) -> Result<(), WhError> {
        whcode_app::preview::open_workspace_file(&self.root, relative_path)
            .map_err(|err| preview_err(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("whcode-fidx-{tag}-{}", std::process::id()));
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).expect("建目录");
        std::fs::create_dir_all(dir.join("target")).expect("建目录");
        std::fs::write(dir.join("README.md"), "x").expect("写文件");
        std::fs::write(dir.join("src").join("main.rs"), "x").expect("写文件");
        std::fs::write(dir.join("target").join("artifact.bin"), "x").expect("写文件");
        dir
    }

    #[test]
    fn matches_substring_case_insensitively_and_skips_build_dirs() {
        let dir = temp_workspace("match");
        let index = WorkspaceFileIndex::new(&dir);
        let hits = index.files("main", 10);
        assert!(hits.contains(&"src/main.rs".to_string()), "{hits:?}");
        assert!(
            hits.iter().all(|p| !p.starts_with("target/")),
            "构建目录须跳过：{hits:?}"
        );
        assert_eq!(index.files("readme", 10), vec!["README.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_needle_lists_files_and_limit_is_bounded() {
        let dir = temp_workspace("limit");
        let index = WorkspaceFileIndex::new(&dir);
        let all = index.files("", 10);
        assert!(all.len() >= 2, "空搜索词应列出文件：{all:?}");
        assert!(index.files("", 0).is_empty(), "limit=0 须返回空");
        assert!(index.files("", 1).len() <= 1, "limit 须生效");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// FR-826／T455：顶层目录分片并行后，合并结果无重复且排序确定。
    #[test]
    fn parallel_subtrees_merge_without_duplicates_and_sort() {
        let dir = temp_workspace("parallel");
        for name in ["alpha", "beta", "gamma"] {
            std::fs::create_dir_all(dir.join(name)).expect("建目录");
            std::fs::write(dir.join(name).join(format!("{name}.rs")), "x").expect("写文件");
        }
        let index = WorkspaceFileIndex::new(&dir);
        let all = index.files("", 20);
        let unique: std::collections::BTreeSet<&String> = all.iter().collect();
        assert_eq!(unique.len(), all.len(), "并行合并不得重复：{all:?}");
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        assert_eq!(all, sorted, "输出必须按短路径优先、同长字典序");
        for expected in ["alpha/alpha.rs", "beta/beta.rs", "gamma/gamma.rs"] {
            assert!(
                all.iter().any(|path| path == expected),
                "缺少 {expected}：{all:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// FR-826／T455：同夹具（同一目录树）串行门限 1 与全局 I/O 闸门的单次测量。
    ///
    /// 只作**本地复现**证据：单次样本不作性能结论，分位数由 Windows perf 通道另行取得。
    /// 断言用宽松上界（10 倍＋1000 ms），只拦灾难性回归，不追求速度证明；
    /// 2026-12-30 审计：原 4 倍＋250 ms 在整仓测试并发负载下偶发触发，放宽以避免环境性假失败，
    /// 仍可捕获数量级回归。
    #[test]
    fn bounded_shards_do_not_regress_against_serial_on_same_fixture() {
        use std::time::Instant;
        use whcode_runtime::ConcurrencyGate;

        let dir = temp_workspace("measure");
        for group in 0..48 {
            let group_dir = dir.join(format!("g{group:02}"));
            std::fs::create_dir_all(&group_dir).expect("建目录");
            for file in 0..100 {
                std::fs::write(group_dir.join(format!("f{file:03}.rs")), "x").expect("写文件");
            }
        }
        let index = WorkspaceFileIndex::new(&dir);
        let (_, shards) = index.top_level();
        assert!(shards.len() >= 8, "夹具分片不足：{}", shards.len());

        // 预热文件缓存；串行在前、并行在后，冷缓存只会惩罚串行，方向安全。
        // 同一夹具重复 3 轮累加，避免毫秒级噪声吞掉差异。
        let _ = run_bounded(shards.clone(), &ConcurrencyGate::new(1), |shard| {
            index.collect_subtree(&shard, 1)
        });
        let mut serial = Vec::new();
        let mut bounded = Vec::new();
        // 取各轮**最小值**：墙钟样本受并行构建/CI 抢占影响，最小值最接近真实成本；
        // 奇数轮交换顺序，抵消“后者吃热缓存”的系统偏差。单次样本仍不作性能结论。
        let mut serial_best = u128::MAX;
        let mut bounded_best = u128::MAX;
        for round in 0..3 {
            let bounded_first = round % 2 == 1;
            if bounded_first {
                let start = Instant::now();
                bounded = run_bounded(shards.clone(), io_gate(), |shard| {
                    index.collect_subtree(&shard, 1)
                });
                bounded_best = bounded_best.min(start.elapsed().as_millis());
            }
            let start = Instant::now();
            serial = run_bounded(shards.clone(), &ConcurrencyGate::new(1), |shard| {
                index.collect_subtree(&shard, 1)
            });
            serial_best = serial_best.min(start.elapsed().as_millis());
            if !bounded_first {
                let start = Instant::now();
                bounded = run_bounded(shards.clone(), io_gate(), |shard| {
                    index.collect_subtree(&shard, 1)
                });
                bounded_best = bounded_best.min(start.elapsed().as_millis());
            }
        }
        let serial_ms = usize::try_from(serial_best).unwrap_or(usize::MAX);
        let bounded_ms = usize::try_from(bounded_best).unwrap_or(usize::MAX);

        assert_eq!(serial.len(), bounded.len(), "分片数必须一致");
        let serial_order: Vec<usize> = serial.iter().map(|(index, _)| *index).collect();
        let bounded_order: Vec<usize> = bounded.iter().map(|(index, _)| *index).collect();
        assert_eq!(serial_order, bounded_order, "顺序重排必须一致");
        eprintln!(
            "同夹具测量（本地单次）：serial={serial_ms}ms bounded={bounded_ms}ms shards={}",
            shards.len()
        );
        assert!(
            bounded_ms <= serial_ms.saturating_mul(10).saturating_add(1000),
            "并行出现灾难性回归：serial={serial_ms}ms bounded={bounded_ms}ms"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T446／FR-817：预览读取有界、路径校验与文本判定。
    #[test]
    fn preview_reads_bounded_text_and_rejects_escape_and_binary() {
        let dir = temp_workspace("preview");
        std::fs::write(dir.join("README.md"), "第一行\n第二行\n").expect("写文本");
        let previewer = WorkspaceFilePreview::new(&dir);

        let preview = previewer.preview("README.md", 1024).expect("正常预览");
        assert_eq!(preview.path, "README.md");
        assert!(preview.content.contains("第一行"));
        assert!(!preview.truncated);

        // 断言预览被拒绝：错误码稳定为适配层的 InvalidState，消息必须指明原因。
        fn expect_rejected(previewer: &WorkspaceFilePreview, path: &str, needle: &str) {
            let err = previewer
                .preview(path, 1024)
                .expect_err("越界、非文件或非文本必须显式拒绝");
            assert_eq!(
                err.code,
                whcode_domain::ErrorCode::InvalidState,
                "{path} 的错误码必须稳定：{err}"
            );
            assert!(
                err.message.contains(needle),
                "{path} 的错误消息必须指明原因（期望包含 {needle:?}）：{err}"
            );
        }

        // 超限截断并标记（按字符边界回退，多字节字符不被截半）。
        let small = previewer.preview("README.md", 4).expect("小上限");
        assert!(small.truncated, "超过上限必须标记截断");
        assert_eq!(small.content, "第", "4 字节上限按字符边界回退到 3 字节");
        assert_eq!(small.content.len(), 3, "多字节字符不得被截半");

        // 路径越界：绝对路径与 `..` 都拒绝。
        let err = previewer
            .preview("C:/Windows/win.ini", 1024)
            .expect_err("绝对路径必须拒绝");
        assert_eq!(
            err.code,
            whcode_domain::ErrorCode::InvalidState,
            "绝对路径的错误码必须稳定：{err}"
        );
        expect_rejected(&previewer, "../outside.txt", "..");
        // 目录与缺失文件：显式错误，不显示空内容。
        expect_rejected(&previewer, "src", "普通文件");
        expect_rejected(&previewer, "missing.txt", "不可访问");

        // 二进制（NUL）与非 UTF-8：按非文本拒绝。
        std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3]).expect("写二进制");
        expect_rejected(&previewer, "blob.bin", "白名单");
        std::fs::write(dir.join("bad.txt"), [0xFFu8, 0xFE, 0xFD]).expect("写非法 UTF-8");
        expect_rejected(&previewer, "bad.txt", "UTF-8");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
