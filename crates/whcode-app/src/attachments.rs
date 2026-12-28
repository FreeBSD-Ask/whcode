//! # Composer 附件到模型请求的管线（T463／FR-833／ADR-128／ADR-129）
//!
//! 四端（GUI／TUI／CUI／Web）把附件以 [`AttachmentSpec`] 交给应用层；本模块负责：
//!
//! 1. 数量、单件字节与总量校验（`media` 常量；超限显式拒绝、不截断）；
//! 2. 图片按魔数分类并编码为 [`ImageAttachment`]（五协议线形状在 `whcode-llm`）；
//! 3. PDF 只判定页数（ADR-129）：超 [`PDF_PAGE_LIMIT`] 页转引用文字并提示分页读取；
//!    解析失败或加密文档显式标注“页数不可读”，不猜页数；
//! 4. 文本／视频／Office／其它不随请求发送，转引用文字提示用工作区工具读取。
//!
//! 边界：本模块不写事件、不写日志（图片字节不进持久层，ADR-128 §2.4）；事件计量由
//! turn 侧按 [`PreparedAttachments`] 的数量与字节数发出。

use std::borrow::Cow;
use std::path::Path;

use serde_json::{Value, json};
use whcode_domain::{ErrorCode, WhError};
use whcode_llm::provider::{ImageAttachment, ImageMediaType, LlmMessage, Role};

use crate::media::{
    AttachmentError, AttachmentKind, ImageKind, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS,
    MAX_TOTAL_ATTACHMENT_BYTES, classify_attachment, read_attachment_bytes,
};

/// PDF 页数上限：超过即转引用文字并提示分页读取（4.2.0 上游口径）。
pub const PDF_PAGE_LIMIT: usize = 10;

/// 附件来源（T463）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentSpec {
    /// 工作区相对路径（GUI／TUI／CUI 来源；应用层读取字节）。
    WorkspaceFile(String),
    /// 已就绪字节（Web 上传；`name` 用于展示与分类）。
    Inline {
        /// 展示名（不含路径语义）。
        name: String,
        /// 原始字节。
        bytes: Vec<u8>,
    },
}

/// 预处理结果：进请求的图片、追加到提示词末尾的引用文字与图片字节计量。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreparedAttachments {
    /// 进 user 消息的图片（保持用户添加顺序）。
    pub images: Vec<ImageAttachment>,
    /// 追加到提示词末尾的引用文字行（不随请求发送的附件）。
    pub references: Vec<String>,
    /// 图片原始字节总和（事件计量用；不含 base64 膨胀）。
    pub image_bytes: usize,
}

impl PreparedAttachments {
    /// 无附件（发送路径与引入附件前逐字节一致）。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.references.is_empty()
    }
}

/// 附件展示元数据（名称与类型；不含字节/内容，z.M.108 已发送行预览落点）。
///
/// 供投影把“本轮发送了哪些附件”挂到用户输入行；字节不进事件（ADR-128 §2.4），
/// 工作区文件按既有读取口径嗅探类型，失败按 `file` 处理（不猜、不伪造）。
#[must_use]
pub fn attachment_items(specs: &[AttachmentSpec], workspace_root: Option<&Path>) -> Vec<Value> {
    specs
        .iter()
        .map(|spec| {
            let (name, bytes): (String, Vec<u8>) = match spec {
                AttachmentSpec::WorkspaceFile(relative) => {
                    let name = Path::new(relative)
                        .file_name()
                        .map(|value| value.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let bytes = workspace_root
                        .and_then(|root| {
                            read_attachment_bytes(root, Path::new(relative), MAX_ATTACHMENT_BYTES)
                                .ok()
                        })
                        .unwrap_or_default();
                    (name, bytes)
                }
                AttachmentSpec::Inline { name, bytes } => (name.clone(), bytes.clone()),
            };
            let kind = match classify_attachment(&name, None, &bytes) {
                AttachmentKind::Image(_) => "image",
                AttachmentKind::Pdf => "pdf",
                AttachmentKind::Text => "text",
                AttachmentKind::Video => "video",
                AttachmentKind::Office => "office",
                AttachmentKind::Other => "file",
            };
            json!({ "name": name, "kind": kind })
        })
        .collect()
}

/// 把引用文字并入提示词；无引用时原样返回（不做多余拼接）。
#[must_use]
pub fn prompt_with_references(prompt: &str, references: &[String]) -> String {
    if references.is_empty() {
        return prompt.to_string();
    }
    let refs_len: usize = references.iter().map(|line| line.len() + 1).sum();
    let mut text = String::with_capacity(prompt.len() + refs_len + 1);
    text.push_str(prompt);
    if !prompt.is_empty() {
        text.push('\n');
    }
    text.push('\n');
    text.push_str(&references.join("\n"));
    text
}

/// 把附件列表转为请求素材：校验 → 读字节 → 分类 → 图片编码／引用文字。
///
/// # Errors
///
/// 数量超过 [`MAX_ATTACHMENTS`]、单件超过 [`MAX_ATTACHMENT_BYTES`]、图片总量超过
/// [`MAX_TOTAL_ATTACHMENT_BYTES`]、路径越界或读取失败时返回 [`AttachmentError`]
/// （整体拒绝，不做部分接受）。
pub fn prepare_attachments(
    workspace_root: Option<&Path>,
    specs: &[AttachmentSpec],
) -> Result<PreparedAttachments, AttachmentError> {
    if specs.len() > MAX_ATTACHMENTS {
        return Err(AttachmentError::TooMany { count: specs.len() });
    }
    let mut prepared = PreparedAttachments::default();
    for (index, spec) in specs.iter().enumerate() {
        let (name, bytes): (&str, Cow<'_, [u8]>) = match spec {
            AttachmentSpec::WorkspaceFile(relative) => {
                let root = workspace_root.ok_or(AttachmentError::ReadFailed)?;
                let bytes = read_attachment_bytes(root, Path::new(relative), MAX_ATTACHMENT_BYTES)?;
                (relative.as_str(), Cow::Owned(bytes))
            }
            AttachmentSpec::Inline { name, bytes } => (name.as_str(), Cow::Borrowed(bytes)),
        };
        // 统一前置校验：Inline 来源没有走读文件的元数据检查，空与超限在此裁决。
        if bytes.is_empty() {
            return Err(AttachmentError::Empty { index });
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(AttachmentError::TooLarge {
                index,
                bytes: bytes.len(),
            });
        }
        match classify_attachment(name, None, &bytes) {
            AttachmentKind::Image(kind) => {
                let total = prepared.image_bytes.saturating_add(bytes.len());
                if total > MAX_TOTAL_ATTACHMENT_BYTES {
                    return Err(AttachmentError::TotalTooLarge { bytes: total });
                }
                prepared.image_bytes = total;
                prepared
                    .images
                    .push(ImageAttachment::from_bytes(media_type(kind), &bytes));
            }
            AttachmentKind::Pdf => prepared.references.push(pdf_reference(name, &bytes)),
            AttachmentKind::Text => prepared
                .references
                .push(unsent_reference(name, "文本／代码")),
            AttachmentKind::Video => prepared.references.push(unsent_reference(name, "视频")),
            AttachmentKind::Office => prepared
                .references
                .push(unsent_reference(name, "Office 文档")),
            AttachmentKind::Other => prepared.references.push(unsent_reference(name, "未知类型")),
        }
    }
    Ok(prepared)
}

/// 校验请求消息的图片位置（ADR-128 §2.3）：只有 user 消息可携带图片。
///
/// # Errors
///
/// assistant／tool／system 消息携带图片时返回 `InvalidState`（显式拒绝，不静默丢弃）。
pub fn validate_message_images(messages: &[LlmMessage]) -> Result<(), WhError> {
    if messages
        .iter()
        .any(|message| message.role != Role::User && !message.images.is_empty())
    {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "附件图片只能随 user 消息发送（工具与 assistant 消息不得携带图片）",
        ));
    }
    Ok(())
}

/// 解码 Web 上传的 base64（T463）：转发 `whcode-llm` 的严格解码器，前端不直接依赖 llm。
///
/// # Errors
///
/// 非法 base64（长度、字符、填充位置、非规范尾部比特）时返回 `ParseError`。
pub fn decode_upload_base64(data: &str) -> Result<Vec<u8>, WhError> {
    whcode_llm::provider::base64_decode(data)
        .map_err(|reason| WhError::parse_error(format!("附件 base64 非法：{reason}")))
}

const fn media_type(kind: ImageKind) -> ImageMediaType {
    match kind {
        ImageKind::Png => ImageMediaType::Png,
        ImageKind::Jpeg => ImageMediaType::Jpeg,
        ImageKind::Webp => ImageMediaType::Webp,
    }
}

/// PDF 页数（ADR-129：只读 page tree；不做文本抽取、不做渲染）。
///
/// 加密文档与解析失败都返回 `None`——调用方按“页数不可读”显式标注，不猜页数。
fn pdf_page_count(bytes: &[u8]) -> Option<usize> {
    let document = lopdf::Document::load_mem(bytes).ok()?;
    if document.is_encrypted() {
        return None;
    }
    Some(document.get_pages().len())
}

fn pdf_reference(name: &str, bytes: &[u8]) -> String {
    match pdf_page_count(bytes) {
        Some(pages) if pages > PDF_PAGE_LIMIT => format!(
            "[附件引用] {name}：PDF 共 {pages} 页，超过 {PDF_PAGE_LIMIT} 页上限，未整份随请求发送；\
             请分页读取（按页码拆分附件，或先提取所需章节文本）。"
        ),
        Some(pages) => format!(
            "[附件引用] {name}：PDF 共 {pages} 页；本应用未内置 PDF 文本抽取，未随请求发送内容\
             （如需引用，请提供文本或按页读取）。"
        ),
        None => format!(
            "[附件引用] {name}：PDF 页数不可读（解析失败或文档加密）；未随请求发送内容，未猜测页数。"
        ),
    }
}

fn unsent_reference(name: &str, label: &str) -> String {
    format!("[附件引用] {name}（{label}）未随请求发送；如需内容请用 read_file 等工作区工具读取。")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bytes.extend_from_slice(&[0u8; 16]);
        bytes
    }

    /// 用 lopdf 自身构造多页 PDF（xref 由写路径生成，避免手算偏移）。
    fn pdf_with_pages(pages: usize) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let mut kids = Vec::new();
        for _ in 0..pages {
            let content_id = document.add_object(Stream::new(dictionary! {}, Vec::new()));
            let page_id = document.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Contents" => content_id,
            });
            kids.push(page_id.into());
        }
        let count = i64::try_from(pages).unwrap_or(i64::MAX);
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => count,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut out = Vec::new();
        document.save_to(&mut out).expect("序列化 PDF");
        out
    }

    fn inline(name: &str, bytes: Vec<u8>) -> AttachmentSpec {
        AttachmentSpec::Inline {
            name: name.to_string(),
            bytes,
        }
    }

    #[test]
    fn png_inline_becomes_encoded_attachment() {
        let bytes = png();
        let prepared = prepare_attachments(None, &[inline("a.png", bytes.clone())]).expect("附件");
        assert_eq!(prepared.images.len(), 1);
        assert_eq!(prepared.images[0].media_type, ImageMediaType::Png);
        assert_eq!(
            prepared.images[0].data_base64.len(),
            bytes.len().div_ceil(3) * 4,
            "base64 长度符合 RFC 4648 上界"
        );
        assert_eq!(prepared.image_bytes, bytes.len());
        assert!(!prepared.is_empty());
    }

    #[test]
    fn eleventh_attachment_is_rejected() {
        let specs: Vec<AttachmentSpec> = (0..=MAX_ATTACHMENTS)
            .map(|i| inline(&format!("{i}.png"), png()))
            .collect();
        let err = prepare_attachments(None, &specs).expect_err("必须拒绝");
        assert_eq!(err.code(), "attachment_too_many");
    }

    #[test]
    fn oversized_inline_is_rejected() {
        let mut bytes = png();
        bytes.resize(MAX_ATTACHMENT_BYTES + 1, 0);
        let err = prepare_attachments(None, &[inline("big.png", bytes)]).expect_err("必须拒绝");
        assert_eq!(err.code(), "attachment_too_large");
    }

    #[test]
    fn total_over_limit_is_rejected() {
        // 5 张各 5 MiB PNG：单件合法、总量 25 MiB 超限。
        let chunk = {
            let mut bytes = png();
            bytes.resize(MAX_ATTACHMENT_BYTES, 0);
            bytes
        };
        let specs: Vec<AttachmentSpec> = (0..5)
            .map(|i| inline(&format!("{i}.png"), chunk.clone()))
            .collect();
        let err = prepare_attachments(None, &specs).expect_err("必须拒绝");
        assert_eq!(err.code(), "attachment_total_too_large");
    }

    #[test]
    fn pdf_within_limit_reports_page_count() {
        let prepared =
            prepare_attachments(None, &[inline("doc.pdf", pdf_with_pages(3))]).expect("附件");
        assert!(prepared.images.is_empty());
        assert_eq!(prepared.references.len(), 1);
        assert!(prepared.references[0].contains("共 3 页"), "必须带可读页数");
        assert!(!prepared.references[0].contains("超过"));
    }

    #[test]
    fn pdf_over_limit_mentions_paging() {
        let prepared = prepare_attachments(
            None,
            &[inline("big.pdf", pdf_with_pages(PDF_PAGE_LIMIT + 1))],
        )
        .expect("附件");
        assert_eq!(prepared.references.len(), 1);
        let text = &prepared.references[0];
        assert!(text.contains("共 11 页"), "页数必须可读");
        assert!(text.contains("超过 10 页上限"), "必须提示分页读取");
    }

    #[test]
    fn unreadable_pdf_does_not_guess_pages() {
        let prepared =
            prepare_attachments(None, &[inline("bad.pdf", b"not a pdf".to_vec())]).expect("附件");
        let text = &prepared.references[0];
        assert!(text.contains("页数不可读"), "必须显式标注不可判定");
        assert!(!text.contains("共"), "不得出现猜测的页数");
    }

    #[test]
    fn text_attachment_becomes_reference_without_content() {
        let prepared = prepare_attachments(None, &[inline("notes.md", b"hello world".to_vec())])
            .expect("附件");
        assert!(prepared.images.is_empty());
        assert!(prepared.references[0].contains("文本／代码"));
        assert!(
            !prepared.references[0].contains("hello"),
            "引用文字不得携带附件内容"
        );
    }

    #[test]
    fn prompt_with_references_appends_only_when_present() {
        assert_eq!(prompt_with_references("hi", &[]), "hi");
        assert_eq!(
            prompt_with_references("hi", &["[附件引用] a.png".to_string()]),
            "hi\n\n[附件引用] a.png"
        );
        assert_eq!(
            prompt_with_references("", &["[附件引用] a.png".to_string()]),
            "\n[附件引用] a.png"
        );
    }

    #[test]
    fn only_user_messages_may_carry_images() {
        let clean = vec![
            LlmMessage::user("hi"),
            LlmMessage {
                role: Role::Tool,
                content: "结果".to_string(),
                tool_call_id: Some("c1".to_string()),
                ..LlmMessage::default()
            },
        ];
        assert!(validate_message_images(&clean).is_ok());
        let dirty = vec![LlmMessage {
            role: Role::Tool,
            content: "结果".to_string(),
            images: vec![ImageAttachment::from_bytes(ImageMediaType::Png, b"x")],
            tool_call_id: Some("c1".to_string()),
            ..LlmMessage::default()
        }];
        let err = validate_message_images(&dirty).expect_err("必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }
}
