//! 工作区文件只读预览与系统打开（T446 G3-03／FR-817）。
//!
//! GUI 与 Web 同一口径：路径规范化、越界拒绝、扩展名白名单、大小上限都在本模块——
//! 前端（`whcode-gui`／`whcode-web`）只请求与展示，不自行遍历或读取文件系统（分层门禁）。
//!
//! # 口径（正负和解）
//! - **正面**：文本类（代码与配置）以有界文本返回；Office/PDF/图片等二进制类返回
//!   类型与元数据，并委托系统默认应用打开——桌面端不内嵌 WebView（ADR-026）；
//! - **负面**：绝对路径、`..`、符号链接逃逸、非白名单扩展名、超过硬上限一律显式报错，
//!   绝不伪造“空内容”；
//! - **代价**：二进制内容不在本进程内渲染（不引入解析依赖，保持体积与攻击面收敛）。

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use whcode_domain::{ErrorCode, WhError};
use whcode_platform::open;

use serde::Serialize;

/// 单次预览允许的最大字节数（读取硬上限：请求上限取小值，超出截断并在结果中标记；
/// 展示层由前端再截断，此处只保证读取有界）。
pub const PREVIEW_MAX_READ_BYTES: usize = 256 * 1024;

/// 预览类型（与展示方式对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    /// 文本：直接展示有界内容。
    Text,
    /// 图片：系统打开（不内嵌渲染）。
    Image,
    /// Office/PDF 等文档：系统打开（不内嵌渲染）。
    Document,
}

impl PreviewKind {
    /// 稳定标识（Web JSON 契约用）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Document => "document",
        }
    }
}

/// 可预览扩展名白名单（小写，不含点）。未知类型显式拒绝，不猜测。
const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "md",
    "markdown",
    "rst",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonl",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "env",
    "properties",
    "xml",
    "html",
    "htm",
    "css",
    "scss",
    "less",
    "js",
    "mjs",
    "cjs",
    "ts",
    "tsx",
    "jsx",
    "rs",
    "py",
    "c",
    "h",
    "cpp",
    "hpp",
    "cc",
    "hh",
    "go",
    "java",
    "kt",
    "rb",
    "php",
    "sh",
    "bash",
    "zsh",
    "fish",
    "ps1",
    "bat",
    "cmd",
    "sql",
    "graphql",
    "proto",
    "swift",
    "m",
    "mm",
    "r",
    "pl",
    "lua",
    "vim",
    "dockerfile",
    "makefile",
    "gitignore",
    "lock",
    "diff",
    "patch",
    "tex",
    "srt",
    "vtt",
    "po",
    "pot",
];

/// 图片扩展名（系统打开）。
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "svg",
];

/// 文档扩展名（Office/PDF；系统打开）。
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "pages",
    "numbers", "key",
];

/// 按扩展名判定预览类型；不在白名单返回 `None`。
#[must_use]
pub fn classify_extension(extension: &str) -> Option<PreviewKind> {
    let lower = extension.to_ascii_lowercase();
    if TEXT_EXTENSIONS.contains(&lower.as_str()) {
        Some(PreviewKind::Text)
    } else if IMAGE_EXTENSIONS.contains(&lower.as_str()) {
        Some(PreviewKind::Image)
    } else if DOCUMENT_EXTENSIONS.contains(&lower.as_str()) {
        Some(PreviewKind::Document)
    } else {
        None
    }
}

/// 一次预览结果（有界）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviewOutcome {
    /// 规范化后的工作区相对路径（展示用）。
    pub path: String,
    /// 预览类型。
    pub kind: PreviewKind,
    /// 文件字节数。
    pub size_bytes: u64,
    /// 文本内容（仅 `Text` 类型；非 UTF-8 已在装配根拒绝）。
    pub content: Option<String>,
    /// 是否因大小上限截断。
    pub truncated: bool,
}

fn preview_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 校验相对路径并解析到工作区内规范化的绝对路径。
fn resolve_within(workspace_root: &Path, relative_path: &str) -> Result<PathBuf, WhError> {
    let trimmed = relative_path.trim();
    if trimmed.is_empty() {
        return Err(preview_err("预览路径不得为空"));
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        return Err(preview_err("路径必须是工作区相对路径（拒绝绝对路径）"));
    }
    if candidate.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(preview_err("路径不得包含 ..／根／盘符前缀"));
    }
    let joined = workspace_root.join(candidate);
    let canonical = std::fs::canonicalize(&joined)
        .map_err(|err| preview_err(format!("文件不可访问：{err}")))?;
    let canonical_root =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    if !canonical.starts_with(&canonical_root) {
        return Err(preview_err("路径越出工作区根（拒绝）"));
    }
    Ok(canonical)
}

/// 扩展名（小写）。
fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
}

/// 工作区文件只读预览（T446 G3-03）。
///
/// 路径口径与 `WorkspaceFilePreview`（GUI 既有文本预览）一致：拒绝绝对路径与 `..`，
/// `canonicalize` 后再校验仍以工作区根为前缀（符号链接逃逸同样被拒），只读普通文件，
/// 最多读取 `max_bytes`（≤ 硬上限）。文本类型要求 UTF-8；二进制类型返回类型与元数据，
/// 内容留空（由系统打开，见 [`open_workspace_file`]）。
///
/// # Errors
///
/// 路径越界、文件不存在、非白名单类型、超过硬上限或非 UTF-8 文本时返回可操作错误。
pub fn preview_workspace_file(
    workspace_root: &Path,
    relative_path: &str,
    max_bytes: usize,
) -> Result<PreviewOutcome, WhError> {
    let canonical = resolve_within(workspace_root, relative_path)?;
    let metadata = std::fs::metadata(&canonical)
        .map_err(|err| preview_err(format!("读取文件元数据失败：{err}")))?;
    if !metadata.is_file() {
        return Err(preview_err("预览目标必须是普通文件"));
    }
    let size_bytes = metadata.len();
    let extension =
        extension_of(&canonical).ok_or_else(|| preview_err("文件缺少扩展名，不在预览白名单"))?;
    let kind = classify_extension(&extension)
        .ok_or_else(|| preview_err(format!("扩展名 .{extension} 不在预览白名单")))?;
    let display = canonical
        .strip_prefix(
            std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf()),
        )
        .unwrap_or(&canonical)
        .to_string_lossy()
        .replace('\\', "/");
    if kind != PreviewKind::Text {
        return Ok(PreviewOutcome {
            path: display,
            kind,
            size_bytes,
            content: None,
            truncated: false,
        });
    }
    let requested = max_bytes.clamp(1, PREVIEW_MAX_READ_BYTES);
    let file = std::fs::File::open(&canonical)
        .map_err(|err| preview_err(format!("打开预览文件失败：{err}")))?;
    let mut buf = Vec::with_capacity(requested.saturating_add(1));
    file.take(u64::try_from(requested.saturating_add(1)).unwrap_or(u64::MAX))
        .read_to_end(&mut buf)
        .map_err(|err| preview_err(format!("读取预览文件失败：{err}")))?;
    let truncated = buf.len() > requested;
    if truncated {
        buf.truncate(requested);
        while !buf.is_empty() && std::str::from_utf8(&buf).is_err() {
            buf.pop();
        }
    }
    if buf.contains(&0) {
        return Err(preview_err("文件含 NUL 字节，按二进制文件拒绝"));
    }
    let content =
        String::from_utf8(buf).map_err(|_| preview_err("文件不是 UTF-8 文本（按文本预览拒绝）"))?;
    Ok(PreviewOutcome {
        path: display,
        kind,
        size_bytes,
        content: Some(content),
        truncated,
    })
}

/// 以系统默认应用打开工作区文件（T446 G3-03；白名单类型，桌面无 WebView）。
///
/// # Errors
///
/// 路径越界、非白名单类型或系统打开失败时返回可操作错误。
pub fn open_workspace_file(workspace_root: &Path, relative_path: &str) -> Result<(), WhError> {
    let canonical = resolve_within(workspace_root, relative_path)?;
    let metadata = std::fs::metadata(&canonical)
        .map_err(|err| preview_err(format!("读取文件元数据失败：{err}")))?;
    if !metadata.is_file() {
        return Err(preview_err("打开目标必须是普通文件"));
    }
    let extension =
        extension_of(&canonical).ok_or_else(|| preview_err("文件缺少扩展名，不在打开白名单"))?;
    if classify_extension(&extension).is_none() {
        return Err(preview_err(format!("扩展名 .{extension} 不在打开白名单")));
    }
    open::open_path(&canonical).map_err(|err| preview_err(format!("系统打开失败：{err}")))
}

/// 以系统默认浏览器打开外部 http/https 链接（z.M.135／FR-812；ADR-026 不内嵌浏览器）。
///
/// # Errors
///
/// 非 http/https、含空白或控制字符或系统打开失败时返回可操作错误。
pub fn open_external_link(url: &str) -> Result<(), WhError> {
    open::open_url(url).map_err(|err| preview_err(format!("系统打开失败：{err}")))
}

/// 在系统默认文件管理器中打开工作区根目录（z.M.074／FR-814）。
///
/// # Errors
///
/// 路径不存在、不是目录或系统打开失败时返回可操作错误。
pub fn open_workspace_root(root: &Path) -> Result<(), WhError> {
    let metadata = std::fs::metadata(root)
        .map_err(|err| preview_err(format!("读取工作区元数据失败：{err}")))?;
    if !metadata.is_dir() {
        return Err(preview_err("工作区根必须是目录"));
    }
    open::open_path(root).map_err(|err| preview_err(format!("系统打开失败：{err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(_tag: &str) -> std::path::PathBuf {
        let dir = whcode_platform::testing::temp_dir_path("whcode-preview").expect("创建临时目录");
        let checked = dir.display().to_string();
        if checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = PathBuf::from(checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        dir
    }

    #[test]
    fn classify_extension_covers_whitelist_and_rejects_unknown() {
        assert_eq!(classify_extension("RS"), Some(PreviewKind::Text));
        assert_eq!(classify_extension("png"), Some(PreviewKind::Image));
        assert_eq!(classify_extension("PDF"), Some(PreviewKind::Document));
        assert_eq!(classify_extension("exe"), None);
    }

    #[test]
    fn preview_reads_text_within_cap_and_rejects_bad_paths() {
        let workspace = temp_workspace("read");
        std::fs::write(workspace.join("note.rs"), "fn main() {}\n").expect("写文本");
        let outcome = preview_workspace_file(&workspace, "note.rs", 1024).expect("文本预览");
        assert_eq!(outcome.kind, PreviewKind::Text);
        assert_eq!(outcome.content.as_deref(), Some("fn main() {}\n"));
        assert!(!outcome.truncated);
        let err = preview_workspace_file(&workspace, "../escape.txt", 1024)
            .expect_err("父目录逃逸必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("不得包含"),
            "逃逸路径必须报告路径组件拒绝：{}",
            err.message
        );
        let err =
            preview_workspace_file(&workspace, "missing.txt", 1024).expect_err("缺失文件必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("不可访问"),
            "缺失文件必须报告不可访问：{}",
            err.message
        );
        // 文件必须存在：否则先报“不可访问”，扩展名白名单根本不会被执行。
        std::fs::write(workspace.join("note.exe"), [1u8, 2, 3]).expect("写白名单外文件");
        let err = preview_workspace_file(&workspace, "note.exe", 1024)
            .expect_err("白名单外扩展名必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.message.contains("白名单"),
            "白名单外扩展名必须报告原因：{}",
            err.message
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn preview_binary_returns_kind_without_content() {
        let workspace = temp_workspace("binary");
        std::fs::write(workspace.join("slide.pptx"), [1u8, 2, 3]).expect("写二进制");
        let outcome = preview_workspace_file(&workspace, "slide.pptx", 1024).expect("二进制预览");
        assert_eq!(outcome.kind, PreviewKind::Document);
        assert_eq!(outcome.content, None);
        assert_eq!(outcome.size_bytes, 3);
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn preview_text_truncates_at_cap() {
        let workspace = temp_workspace("trunc");
        let big = "x".repeat(2048);
        std::fs::write(workspace.join("big.txt"), big).expect("写大文本");
        let outcome = preview_workspace_file(&workspace, "big.txt", 64).expect("截断预览");
        assert_eq!(outcome.kind, PreviewKind::Text);
        assert_eq!(outcome.content.as_deref().map(str::len), Some(64));
        assert!(outcome.truncated);
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    /// T473／FR-843：HTML 按文本源码预览（不渲染、不内嵌浏览器壳）。
    #[test]
    fn html_previews_as_source_text_without_rendering() {
        let workspace = temp_workspace("html");
        std::fs::write(workspace.join("page.html"), "<h1>hi</h1>\n").expect("写 HTML");
        let outcome = preview_workspace_file(&workspace, "page.html", 1024).expect("HTML 预览");
        assert_eq!(outcome.kind, PreviewKind::Text, "HTML 不进入渲染路径");
        assert_eq!(outcome.content.as_deref(), Some("<h1>hi</h1>\n"));
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn kinds_have_stable_identifiers() {
        assert_eq!(PreviewKind::Text.as_str(), "text");
        assert_eq!(PreviewKind::Image.as_str(), "image");
        assert_eq!(PreviewKind::Document.as_str(), "document");
    }

    #[test]
    fn truncation_keeps_content_valid_utf8() {
        let workspace = temp_workspace("utf8-boundary");
        // 第 4 字节落在多字节字符中间：截断后必须回退到完整字符边界。
        std::fs::write(workspace.join("text.txt"), "aaaé").expect("写文本");
        let outcome = preview_workspace_file(&workspace, "text.txt", 4).expect("截断预览");
        assert!(outcome.truncated);
        assert_eq!(
            outcome.content.as_deref(),
            Some("aaa"),
            "截断不得留下半个 UTF-8 字符"
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn preview_rejects_invalid_targets() {
        let workspace = temp_workspace("rejects");
        std::fs::write(workspace.join("nul.txt"), [b'a', 0, b'b']).expect("写含 NUL 文本");
        std::fs::write(workspace.join("latin.txt"), [0xff, 0xfe, 0x41]).expect("写非 UTF-8");
        std::fs::write(workspace.join("noext"), b"x").expect("写无扩展名");
        std::fs::write(workspace.join("tool.exe"), b"MZ").expect("写未知类型");
        std::fs::create_dir_all(workspace.join("dir.md")).expect("建同名目录");
        for (path, what) in [
            ("", "空路径"),
            ("   ", "空白路径"),
            ("/abs.md", "绝对路径"),
            ("../escape.md", "父目录"),
            ("a/../b.md", "中间父目录"),
            ("missing.md", "不存在"),
            ("dir.md", "目录"),
            ("noext", "缺扩展名"),
            ("tool.exe", "非白名单"),
            ("nul.txt", "含 NUL"),
            ("latin.txt", "非 UTF-8"),
        ] {
            assert_eq!(
                preview_workspace_file(&workspace, path, 1024)
                    .expect_err(what)
                    .code,
                ErrorCode::InvalidState,
                "{what} 必须拒绝"
            );
        }
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn open_rejects_invalid_targets_before_launching() {
        // 只覆盖“启动系统应用之前”的拒绝分支：合法目标会真的拉起系统程序，不在测试内触发。
        let workspace = temp_workspace("open-rejects");
        std::fs::write(workspace.join("noext"), b"x").expect("写无扩展名");
        std::fs::write(workspace.join("tool.exe"), b"MZ").expect("写未知类型");
        std::fs::create_dir_all(workspace.join("dir.pdf")).expect("建同名目录");
        for (path, what) in [
            ("", "空路径"),
            ("missing.pdf", "不存在"),
            ("dir.pdf", "目录"),
            ("noext", "缺扩展名"),
            ("tool.exe", "非白名单"),
        ] {
            assert_eq!(
                open_workspace_file(&workspace, path).expect_err(what).code,
                ErrorCode::InvalidState,
                "{what} 必须拒绝"
            );
        }
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }

    /// z.M.135／FR-812：外部链接只允许 http/https；拒绝分支不拉起系统程序。
    #[test]
    fn open_external_link_rejects_non_http_targets_before_launching() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://example.com/a b",
        ] {
            let err = open_external_link(url).expect_err("非法链接必须拒绝");
            assert_eq!(err.code, ErrorCode::InvalidState, "{url}");
        }
    }

    /// z.M.074／FR-814：工作区根打开只接受存在的目录；拒绝分支不拉起系统程序。
    #[test]
    fn open_workspace_root_rejects_missing_and_file_targets() {
        let workspace = temp_workspace("open-root");
        let file = workspace.join("file.txt");
        std::fs::write(&file, b"x").expect("写文件");
        let missing = workspace.join("missing-dir");
        for (path, what) in [(&missing, "不存在"), (&file, "不是目录")] {
            let err = open_workspace_root(path).expect_err(what);
            assert_eq!(err.code, ErrorCode::InvalidState, "{what} 必须拒绝");
        }
        let _cleanup = std::fs::remove_dir_all(&workspace);
    }
}
