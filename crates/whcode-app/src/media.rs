//! # 多模态输入校验（T453／FR-824／ADR-112）
//!
//! 图片附件在进入模型请求前做**闭集**校验：类型由魔数嗅探（不信扩展名）、单件与
//! 总量有界、路径限于工作区。失败结构化（[`AttachmentError`] 稳定码），不 panic、
//! 不静默降级。
//!
//! 边界：本模块只做校验与边界判定，不创建线程、不读网络；真正的附件上传与设备
//! 执行接线尚未取得（登记缺口，见 ADR-112）。

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

use whcode_domain::{ErrorCode, WhError};

/// 单条消息的图片附件数量上限（4.2.0 上游 Composer 上限 10；ADR-112 修订 2026-12-08）。
pub const MAX_ATTACHMENTS: usize = 10;

/// 单张图片字节上限（5 MiB）。
pub const MAX_ATTACHMENT_BYTES: usize = 5 * 1024 * 1024;

/// 单条消息的图片总字节上限（20 MiB）。
pub const MAX_TOTAL_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;

/// 支持的图片类型（闭集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// PNG。
    Png,
    /// JPEG。
    Jpeg,
    /// WebP。
    Webp,
}

impl ImageKind {
    /// MIME 类型。
    #[must_use]
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    /// 规范扩展名。
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

/// 附件校验失败（结构化稳定码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentError {
    /// 空附件。
    Empty {
        /// 附件序号。
        index: usize,
    },
    /// 类型不在闭集（魔数不匹配）。
    UnsupportedType {
        /// 附件序号。
        index: usize,
    },
    /// 单件超过 [`MAX_ATTACHMENT_BYTES`]。
    TooLarge {
        /// 附件序号。
        index: usize,
        /// 实际字节数。
        bytes: usize,
    },
    /// 总量超过 [`MAX_TOTAL_ATTACHMENT_BYTES`]。
    TotalTooLarge {
        /// 实际总字节数。
        bytes: usize,
    },
    /// 数量超过 [`MAX_ATTACHMENTS`]。
    TooMany {
        /// 实际数量。
        count: usize,
    },
    /// 路径越出工作区（含 `..` 或非工作区绝对路径）。
    PathOutsideWorkspace,
    /// 读取失败（不存在、无权限等）。
    ReadFailed,
}

impl AttachmentError {
    /// 稳定错误码（供契约与前端判定）。
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Empty { .. } => "attachment_empty",
            Self::UnsupportedType { .. } => "attachment_unsupported_type",
            Self::TooLarge { .. } => "attachment_too_large",
            Self::TotalTooLarge { .. } => "attachment_total_too_large",
            Self::TooMany { .. } => "attachment_too_many",
            Self::PathOutsideWorkspace => "attachment_path_outside_workspace",
            Self::ReadFailed => "attachment_read_failed",
        }
    }

    /// 转为应用层错误（`parse_error`，不可重试）。
    #[must_use]
    pub fn into_error(self) -> WhError {
        let code = self.code();
        WhError::new(ErrorCode::ParseError, format!("{code}: {self}"))
    }
}

impl fmt::Display for AttachmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty { index } => write!(f, "第 {index} 个附件为空"),
            Self::UnsupportedType { index } => {
                write!(f, "第 {index} 个附件类型不在支持闭集（png／jpeg／webp）")
            }
            Self::TooLarge { index, bytes } => write!(
                f,
                "第 {index} 个附件 {bytes} 字节超过单件上限 {MAX_ATTACHMENT_BYTES} 字节"
            ),
            Self::TotalTooLarge { bytes } => write!(
                f,
                "附件总量 {bytes} 字节超过上限 {MAX_TOTAL_ATTACHMENT_BYTES} 字节"
            ),
            Self::TooMany { count } => {
                write!(f, "附件数量 {count} 超过上限 {MAX_ATTACHMENTS}")
            }
            Self::PathOutsideWorkspace => write!(f, "路径越出工作区"),
            Self::ReadFailed => write!(f, "附件读取失败"),
        }
    }
}

/// 按魔数嗅探图片类型；不在闭集返回 `None`。
#[must_use]
pub fn sniff_image(bytes: &[u8]) -> Option<ImageKind> {
    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.starts_with(&PNG_MAGIC) {
        return Some(ImageKind::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ImageKind::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageKind::Webp);
    }
    None
}

/// 校验单张图片（`index` 从 0 起，仅用于定位失败项）。
///
/// # Errors
///
/// 空、超单件上限或类型不在闭集时返回对应的 [`AttachmentError`]。
pub fn validate_image(index: usize, bytes: &[u8]) -> Result<ImageKind, AttachmentError> {
    if bytes.is_empty() {
        return Err(AttachmentError::Empty { index });
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(AttachmentError::TooLarge {
            index,
            bytes: bytes.len(),
        });
    }
    sniff_image(bytes).ok_or(AttachmentError::UnsupportedType { index })
}

/// 校验一组图片：数量、总量与逐件类型／大小。
///
/// # Errors
///
/// 任一条失败即整体拒绝（不做部分接受），返回首个失败项。
pub fn validate_attachments<'a, I>(images: I) -> Result<Vec<ImageKind>, AttachmentError>
where
    I: IntoIterator<Item = &'a [u8]>,
{
    let mut kinds = Vec::new();
    let mut total = 0usize;
    for bytes in images {
        if kinds.len() >= MAX_ATTACHMENTS {
            return Err(AttachmentError::TooMany {
                count: kinds.len() + 1,
            });
        }
        let index = kinds.len();
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(AttachmentError::TooLarge {
                index,
                bytes: bytes.len(),
            });
        }
        total = total.saturating_add(bytes.len());
        if total > MAX_TOTAL_ATTACHMENT_BYTES {
            return Err(AttachmentError::TotalTooLarge { bytes: total });
        }
        kinds.push(validate_image(index, bytes)?);
    }
    Ok(kinds)
}

/// 附件种类（闭集；决定预览落点）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    /// 图片（魔数嗅探结果）。
    Image(ImageKind),
    /// 文本／代码。
    Text,
    /// PDF。
    Pdf,
    /// 视频。
    Video,
    /// Office／PPTX。
    Office,
    /// 其它（不可预览）。
    Other,
}

/// 附件预览落点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTarget {
    /// 图片预览对话框。
    ImageDialog,
    /// 右侧面板的附件预览 tab。
    SidePane,
    /// 无右侧面板的移动壳：文本、PDF、视频弹窗。
    MobileDialog,
    /// 不可预览（不提供点击语义）。
    None,
}

/// 文本／代码扩展名（小写比较）。
const TEXT_EXTENSIONS: [&str; 32] = [
    "md", "txt", "json", "csv", "yaml", "yml", "toml", "ini", "conf", "log", "xml", "html", "sql",
    "rs", "ts", "tsx", "js", "jsx", "mjs", "py", "sh", "ps1", "go", "java", "c", "h", "cpp", "hpp",
    "rb", "php", "css", "scss",
];
/// Office／PPTX 扩展名（旧版 doc／ppt 不在内，按不可预览处理）。
const OFFICE_EXTENSIONS: [&str; 5] = ["docx", "xlsx", "xls", "xlsm", "pptx"];

fn extension(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase)
}

/// 归一化 Composer 的 MIME（FR-833）。
///
/// `.ts`／`.mts`／`.cts` 既是 TypeScript 源码也是 MPEG-TS 视频扩展名，Chromium 会按
/// 系统类型表给出 `video/*`；这三个扩展名遇到 `video/*` 时丢弃浏览器类型，改按文本／
/// 代码处理（与 `.tsx` 一致）。其它情况原样返回。
#[must_use]
pub fn normalize_composer_mime(name: &str, mime: Option<&str>) -> Option<String> {
    let ext = extension(name);
    if let (Some(ext), Some(mime)) = (ext.as_deref(), mime)
        && matches!(ext, "ts" | "mts" | "cts")
        && mime.starts_with("video/")
    {
        return Some("text/plain".to_string());
    }
    mime.map(str::to_string)
}

/// 按魔数（图片优先）与扩展名／MIME 分类附件（FR-833 的只读判定层）。
#[must_use]
pub fn classify_attachment(name: &str, mime: Option<&str>, bytes: &[u8]) -> AttachmentKind {
    if let Some(kind) = sniff_image(bytes) {
        return AttachmentKind::Image(kind);
    }
    let normalized = normalize_composer_mime(name, mime);
    let mime = normalized.as_deref();
    match extension(name).as_deref() {
        Some("pdf") => return AttachmentKind::Pdf,
        Some("mp4" | "m4v" | "mov" | "webm") => return AttachmentKind::Video,
        Some(ext) if OFFICE_EXTENSIONS.contains(&ext) => return AttachmentKind::Office,
        Some(ext) if TEXT_EXTENSIONS.contains(&ext) => return AttachmentKind::Text,
        _ => {}
    }
    match mime {
        Some("application/pdf") => AttachmentKind::Pdf,
        Some(mime) if mime.starts_with("video/") => AttachmentKind::Video,
        Some(mime) if mime.starts_with("text/") => AttachmentKind::Text,
        Some(mime) if mime.contains("wordprocessingml") || mime.contains("spreadsheetml") => {
            AttachmentKind::Office
        }
        _ => AttachmentKind::Other,
    }
}

/// 预览落点（FR-833）：有右侧面板时统一进 side pane；移动壳只弹文本／PDF／视频，
/// Office 与其它类型没有移动预览。
#[must_use]
pub fn preview_target(kind: AttachmentKind, has_side_pane: bool) -> PreviewTarget {
    match kind {
        AttachmentKind::Image(_) => PreviewTarget::ImageDialog,
        AttachmentKind::Text | AttachmentKind::Pdf | AttachmentKind::Video => {
            if has_side_pane {
                PreviewTarget::SidePane
            } else {
                PreviewTarget::MobileDialog
            }
        }
        AttachmentKind::Office => {
            if has_side_pane {
                PreviewTarget::SidePane
            } else {
                PreviewTarget::None
            }
        }
        AttachmentKind::Other => PreviewTarget::None,
    }
}

/// 校验外部路径落在工作区根内（词法判定：拒绝 `..`、要求绝对路径且以根为前缀）。
///
/// 词法判定不跟随符号链接；需要防链接逃逸时调用方追加 canonicalize 前缀检查
/// （与预览路径同一口径）。此处只保证不因字符串归一化漏洞越界。
///
/// # Errors
///
/// 含 `..`、非绝对路径或不以 `root` 为前缀时返回
/// [`AttachmentError::PathOutsideWorkspace`]。
pub fn validate_workspace_path(root: &Path, candidate: &Path) -> Result<(), AttachmentError> {
    if candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(AttachmentError::PathOutsideWorkspace);
    }
    if !candidate.is_absolute() || !candidate.starts_with(root) {
        return Err(AttachmentError::PathOutsideWorkspace);
    }
    Ok(())
}

/// 读取工作区内附件的字节（T463 上传接线的取证步骤）。
///
/// 路径按工作区词法校验（同 [`validate_workspace_path`]），单件不超过 `max_bytes`：
/// 先看文件元数据，再以 `take(max_bytes + 1)` 兜住读取期间变大的竞态。超限直接报错，
/// **不截断**（截断会静默改变内容）。真正把字节送进模型请求的接线仍未取得。
///
/// # Errors
///
/// 路径越界、文件读取失败或字节数超过上限时返回对应 [`AttachmentError`]。
pub fn read_attachment_bytes(
    root: &Path,
    relative: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, AttachmentError> {
    let candidate = if relative.is_absolute() {
        relative.to_path_buf()
    } else {
        root.join(relative)
    };
    validate_workspace_path(root, &candidate)?;
    // 词法校验不识别链接目标：canonicalize 后再验前缀（与预览路径同一口径）。
    let root_canonical = root
        .canonicalize()
        .map_err(|_| AttachmentError::ReadFailed)?;
    let resolved = candidate
        .canonicalize()
        .map_err(|_| AttachmentError::ReadFailed)?;
    if !resolved.starts_with(&root_canonical) {
        return Err(AttachmentError::PathOutsideWorkspace);
    }
    let file = File::open(&resolved).map_err(|_| AttachmentError::ReadFailed)?;
    let declared = file
        .metadata()
        .map_err(|_| AttachmentError::ReadFailed)?
        .len();
    if declared > max_bytes as u64 {
        return Err(AttachmentError::TooLarge {
            index: 0,
            bytes: usize::try_from(declared).unwrap_or(usize::MAX),
        });
    }
    let mut reader = file.take(max_bytes as u64 + 1);
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|_| AttachmentError::ReadFailed)?;
    if bytes.len() > max_bytes {
        return Err(AttachmentError::TooLarge {
            index: 0,
            bytes: bytes.len(),
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bytes.extend_from_slice(&[0u8; 16]);
        bytes
    }

    fn jpeg() -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0];
        bytes.extend_from_slice(&[0u8; 16]);
        bytes
    }

    fn webp() -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&[0u8; 4]);
        bytes.extend_from_slice(b"WEBP");
        bytes.extend_from_slice(&[0u8; 16]);
        bytes
    }

    #[test]
    fn sniffs_closed_set_and_rejects_unknown_payloads() {
        assert_eq!(sniff_image(&png()), Some(ImageKind::Png));
        assert_eq!(sniff_image(&jpeg()), Some(ImageKind::Jpeg));
        assert_eq!(sniff_image(&webp()), Some(ImageKind::Webp));
        assert_eq!(sniff_image(b"GIF89a"), None, "GIF 不在闭集");
        assert_eq!(sniff_image(&[]), None);
        assert_eq!(ImageKind::Png.mime(), "image/png");
        assert_eq!(ImageKind::Jpeg.extension(), "jpg");
    }

    #[test]
    fn validation_rejects_empty_oversized_and_mismatched_types() {
        assert_eq!(
            validate_image(0, &[]),
            Err(AttachmentError::Empty { index: 0 })
        );
        let oversized = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        assert!(matches!(
            validate_image(1, &oversized),
            Err(AttachmentError::TooLarge { index: 1, .. })
        ));
        assert_eq!(
            validate_image(2, b"not-an-image"),
            Err(AttachmentError::UnsupportedType { index: 2 })
        );
        assert_eq!(validate_image(3, &png()).expect("合法 png"), ImageKind::Png);
    }

    #[test]
    fn group_validation_is_all_or_nothing_and_bounded() {
        let images = [png(), jpeg(), webp()];
        let refs: Vec<&[u8]> = images.iter().map(Vec::as_slice).collect();
        assert_eq!(
            validate_attachments(refs).expect("合法组"),
            vec![ImageKind::Png, ImageKind::Jpeg, ImageKind::Webp]
        );

        let mut too_many = Vec::new();
        for _ in 0..=MAX_ATTACHMENTS {
            too_many.push(png());
        }
        let refs: Vec<&[u8]> = too_many.iter().map(Vec::as_slice).collect();
        assert!(matches!(
            validate_attachments(refs),
            Err(AttachmentError::TooMany { .. })
        ));

        let big = [png(), vec![0u8; MAX_ATTACHMENT_BYTES + 1]];
        let refs: Vec<&[u8]> = big.iter().map(Vec::as_slice).collect();
        assert!(matches!(
            validate_attachments(refs),
            Err(AttachmentError::TooLarge { index: 1, .. })
        ));
    }

    #[test]
    fn total_budget_is_enforced() {
        // 5 张各略大于 4 MiB：单件合法，总量超过 20 MiB。
        let per = MAX_ATTACHMENT_BYTES; // 5 MiB
        let mut images = Vec::new();
        for _ in 0..4 {
            let mut bytes = png();
            bytes.resize(per, 0);
            images.push(bytes);
        }
        let refs: Vec<&[u8]> = images.iter().map(Vec::as_slice).collect();
        // 4×5 MiB = 20 MiB 恰好等于上限，允许。
        assert_eq!(validate_attachments(refs).expect("等于上限").len(), 4);

        let mut over = vec![png(); 5];
        for bytes in &mut over {
            bytes.resize(per, 0);
        }
        let refs: Vec<&[u8]> = over.iter().map(Vec::as_slice).collect();
        assert!(matches!(
            validate_attachments(refs),
            Err(AttachmentError::TotalTooLarge { .. })
        ));
    }

    #[test]
    fn workspace_path_rejects_parent_dir_escape_and_foreign_roots() {
        // 平台无关的绝对路径：用临时目录构造 root 与候选，避免硬编码盘符（`C:/...` 在
        // FreeBSD/Linux 上不是绝对路径，`validate_workspace_path` 会按相对路径拒绝，
        // 使该用例在非 Windows 平台恒红——这是夹具缺陷，不是实现缺陷）。
        let base = std::env::temp_dir();
        let root = base.join("whcode-media-ws-root");
        assert!(
            validate_workspace_path(&root, &root.join("a.png")).is_ok(),
            "工作区内绝对路径必须通过"
        );
        assert_eq!(
            validate_workspace_path(&root, &root.join("..").join("secret.png")),
            Err(AttachmentError::PathOutsideWorkspace)
        );
        assert_eq!(
            validate_workspace_path(&root, &base.join("whcode-media-other").join("a.png")),
            Err(AttachmentError::PathOutsideWorkspace)
        );
        assert_eq!(
            validate_workspace_path(&root, Path::new("a.png")),
            Err(AttachmentError::PathOutsideWorkspace),
            "相对路径必须显式拒绝"
        );
    }

    #[test]
    fn errors_carry_stable_codes_and_do_not_panic() {
        let error = AttachmentError::UnsupportedType { index: 0 };
        assert_eq!(error.code(), "attachment_unsupported_type");
        assert_eq!(error.clone().into_error().code, ErrorCode::ParseError);
        assert!(
            error
                .into_error()
                .to_string()
                .contains("attachment_unsupported_type")
        );
        assert_eq!(
            AttachmentError::TooMany { count: 9 }.code(),
            "attachment_too_many"
        );
    }

    #[test]
    fn classifies_attachment_kinds_by_magic_extension_and_mime() {
        // 魔数优先：扩展名看似文本也按图片处理。
        assert_eq!(
            classify_attachment("a.txt", None, &png()),
            AttachmentKind::Image(ImageKind::Png)
        );
        assert_eq!(
            classify_attachment("doc.pdf", None, b""),
            AttachmentKind::Pdf
        );
        assert_eq!(
            classify_attachment("clip.mp4", None, b""),
            AttachmentKind::Video
        );
        assert_eq!(
            classify_attachment("report.docx", None, b""),
            AttachmentKind::Office
        );
        assert_eq!(
            classify_attachment("notes.md", None, b""),
            AttachmentKind::Text
        );
        assert_eq!(
            classify_attachment("archive.zip", None, b""),
            AttachmentKind::Other,
            "旧版 doc／zip 等不可预览"
        );
        // 无扩展名时用 MIME 兜底。
        assert_eq!(
            classify_attachment("data.bin", Some("application/pdf"), b""),
            AttachmentKind::Pdf
        );
        assert_eq!(
            classify_attachment("data.bin", Some("text/plain"), b""),
            AttachmentKind::Text
        );
    }

    #[test]
    fn normalizes_typescript_extension_over_video_mime() {
        assert_eq!(
            normalize_composer_mime("main.ts", Some("video/mp2t")).as_deref(),
            Some("text/plain"),
            ".ts 遇 video/* 按代码处理"
        );
        assert_eq!(
            normalize_composer_mime("main.mts", Some("video/mp2t")).as_deref(),
            Some("text/plain")
        );
        assert_eq!(
            normalize_composer_mime("main.ts", Some("text/plain")).as_deref(),
            Some("text/plain"),
            "非 video 类型不改写"
        );
        assert_eq!(
            normalize_composer_mime("main.tsx", Some("video/mp2t")).as_deref(),
            Some("video/mp2t"),
            "只处理 ts／mts／cts"
        );
        assert_eq!(
            classify_attachment("main.ts", Some("video/mp2t"), b""),
            AttachmentKind::Text
        );
    }

    #[test]
    fn preview_target_routes_by_kind_and_side_pane() {
        let image = AttachmentKind::Image(ImageKind::Png);
        assert_eq!(preview_target(image, true), PreviewTarget::ImageDialog);
        assert_eq!(preview_target(image, false), PreviewTarget::ImageDialog);
        for kind in [
            AttachmentKind::Text,
            AttachmentKind::Pdf,
            AttachmentKind::Video,
        ] {
            assert_eq!(preview_target(kind, true), PreviewTarget::SidePane);
            assert_eq!(preview_target(kind, false), PreviewTarget::MobileDialog);
        }
        assert_eq!(
            preview_target(AttachmentKind::Office, true),
            PreviewTarget::SidePane
        );
        assert_eq!(
            preview_target(AttachmentKind::Office, false),
            PreviewTarget::None,
            "移动壳没有 Office 预览"
        );
        assert_eq!(
            preview_target(AttachmentKind::Other, true),
            PreviewTarget::None
        );
    }

    #[test]
    fn attachment_count_cap_matches_upstream_4_2() {
        assert_eq!(MAX_ATTACHMENTS, 10, "4.2.0 上游 Composer 上限");
        let ten = vec![png(); MAX_ATTACHMENTS];
        let refs: Vec<&[u8]> = ten.iter().map(Vec::as_slice).collect();
        assert_eq!(
            validate_attachments(refs).expect("10 个合法").len(),
            MAX_ATTACHMENTS
        );
        let eleven = vec![png(); MAX_ATTACHMENTS + 1];
        let refs: Vec<&[u8]> = eleven.iter().map(Vec::as_slice).collect();
        assert!(matches!(
            validate_attachments(refs),
            Err(AttachmentError::TooMany { .. })
        ));
    }

    fn temp_root(_tag: &str) -> std::path::PathBuf {
        let root = whcode_platform::testing::temp_dir_path("whcode-media").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("创建临时根");
        root
    }

    #[test]
    fn attachment_bytes_read_stays_within_workspace() {
        let root = temp_root("read");
        std::fs::create_dir_all(root.join("docs")).expect("子目录");
        std::fs::write(root.join("docs/a.txt"), b"hello").expect("写入");
        let bytes = read_attachment_bytes(&root, Path::new("docs/a.txt"), 16).expect("读取");
        assert_eq!(bytes, b"hello");
        assert_eq!(
            read_attachment_bytes(&root, Path::new("../escape.txt"), 16),
            Err(AttachmentError::PathOutsideWorkspace)
        );
        let outside = std::env::temp_dir().join("whcode-media-outside.txt");
        assert_eq!(
            read_attachment_bytes(&root, &outside, 16),
            Err(AttachmentError::PathOutsideWorkspace)
        );
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn attachment_bytes_reject_oversize_without_truncation() {
        let root = temp_root("oversize");
        std::fs::write(root.join("big.bin"), b"12345").expect("写入");
        assert_eq!(
            read_attachment_bytes(&root, Path::new("big.bin"), 4),
            Err(AttachmentError::TooLarge { index: 0, bytes: 5 })
        );
        // 超限不写回、不截断：源文件仍是 5 字节。
        assert_eq!(
            std::fs::metadata(root.join("big.bin"))
                .expect("元数据")
                .len(),
            5
        );
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_attachment_reports_read_failed() {
        let root = temp_root("missing");
        assert_eq!(
            read_attachment_bytes(&root, Path::new("nope.txt"), 16),
            Err(AttachmentError::ReadFailed)
        );
        let _cleanup = std::fs::remove_dir_all(&root);
    }
}
