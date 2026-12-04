//! # 多模态输入校验（T453／FR-824／ADR-112）
//!
//! 图片附件在进入模型请求前做**闭集**校验：类型由魔数嗅探（不信扩展名）、单件与
//! 总量有界、路径限于工作区。失败结构化（[`AttachmentError`] 稳定码），不 panic、
//! 不静默降级。
//!
//! 边界：本模块只做校验与边界判定，不创建线程、不读网络；真正的附件上传与设备
//! 执行接线尚未取得（登记缺口，见 ADR-112）。

use std::fmt;
use std::path::{Component, Path};

use whcode_domain::{ErrorCode, WhError};

/// 单条消息的图片附件数量上限。
pub const MAX_ATTACHMENTS: usize = 8;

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
    Empty { index: usize },
    /// 类型不在闭集（魔数不匹配）。
    UnsupportedType { index: usize },
    /// 单件超过 [`MAX_ATTACHMENT_BYTES`]。
    TooLarge { index: usize, bytes: usize },
    /// 总量超过 [`MAX_TOTAL_ATTACHMENT_BYTES`]。
    TotalTooLarge { bytes: usize },
    /// 数量超过 [`MAX_ATTACHMENTS`]。
    TooMany { count: usize },
    /// 路径越出工作区（含 `..` 或非工作区绝对路径）。
    PathOutsideWorkspace,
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
}
