//! # 反馈包、诊断导出与更新确认（T454／FR-825／ADR-113）
//!
//! 只做**语义与边界**：诊断行逐条脱敏、条数与字节有界、预览可读、导出显式且不覆盖；
//! 更新检查默认关闭，只有显式启用后 `require_consent` 才放行，且从不自动下载或安装。
//! 不联网、不创建线程；上传通道与更新后端尚未接线（登记缺口，见 ADR-113）。
//!
//! 关键口径：
//! - **默认脱敏**：`api_key`／`token`／`secret`／`password`／`authorization`／
//!   `credential` 键与 `sk-` 前缀、`Bearer` 后续词一律换 `[REDACTED]`；
//! - **有界**：诊断行 ≤ [`MAX_FEEDBACK_LINES`]，每行 ≤ [`MAX_FEEDBACK_LINE_CHARS`]，
//!   整包 ≤ [`MAX_FEEDBACK_BYTES`]；超限裁尾并标记 `truncated`，不静默放大；
//! - **可预览**：导出前返回已脱敏的预览，用户看到的就是将写入的内容；
//! - **可取消**：不调用 [`FeedbackBundle::write`] 即不落盘、不上传（无上传路径）；
//! - **更新默认关闭**：`UpdatePreference` 初值关闭，显式 `set_enabled(true)` 才放行。

use std::path::Path;

use serde::Serialize;

use whcode_domain::{ErrorCode, WhError};

/// 反馈包类型标识。
pub const FEEDBACK_KIND: &str = "whcode-feedback";

/// 反馈包 schema 版本。
pub const FEEDBACK_SCHEMA_VERSION: u32 = 1;

/// 诊断行数上限。
pub const MAX_FEEDBACK_LINES: usize = 200;

/// 单行字符上限（按 Unicode 标量截断）。
pub const MAX_FEEDBACK_LINE_CHARS: usize = 200;

/// 整包字节上限（64 KiB）。
pub const MAX_FEEDBACK_BYTES: usize = 64 * 1024;

/// 版本／平台字段字符上限（保证清单本身有界）。
const MAX_META_CHARS: usize = 64;

/// 敏感键词根（小写子串匹配）。
const SECRET_KEYS: [&str; 6] = [
    "api_key",
    "apikey",
    "token",
    "secret",
    "password",
    "credential",
];

/// 一条诊断（键＋值，均为单行文本）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticLine {
    /// 诊断名（如 `rustc`、`duckdb`）。
    pub name: String,
    /// 诊断值（脱敏后）。
    pub value: String,
}

/// 构建输入（调用方只提供事实，不提供会话正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackInput {
    /// 应用版本。
    pub app_version: String,
    /// 平台标识（如 `windows-amd64`）。
    pub platform: String,
    /// schema 版本。
    pub schema_version: i64,
    /// 诊断行（未脱敏原文；构建时统一脱敏）。
    pub diagnostics: Vec<DiagnosticLine>,
}

/// 导出前预览（内容已脱敏，可展示给用户确认）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackPreview {
    /// 包类型。
    pub kind: &'static str,
    /// 是否已脱敏（固定 `true`）。
    pub redacted: bool,
    /// 追踪级别（固定 `redacted`）。
    pub trace_level: &'static str,
    /// 条目数（清单 4 项＋诊断行）。
    pub entries: usize,
    /// 将写入的字节数。
    pub bytes: usize,
    /// 是否因上限裁掉尾部诊断。
    pub truncated: bool,
    /// 已脱敏的诊断行。
    pub diagnostics: Vec<DiagnosticLine>,
}

/// 反馈包（已序列化、已脱敏）。
#[derive(Debug, Clone)]
pub struct FeedbackBundle {
    output: Vec<u8>,
    preview: FeedbackPreview,
}

/// 导出结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackExport {
    /// 写入路径。
    pub path: String,
    /// 字节数。
    pub bytes: usize,
    /// 条目数。
    pub entries: usize,
    /// 是否截断。
    pub truncated: bool,
    /// 是否已脱敏（固定 `true`）。
    pub redacted: bool,
    /// 追踪级别。
    pub trace_level: &'static str,
}

/// 脱敏一行诊断文本：敏感键值、`sk-` 前缀、`Bearer` 后续词、私钥标记。
///
/// 词法归一为单空格分隔；专有名词大小写不保留（诊断用途，不要求原样）。
#[must_use]
pub fn redact_text(input: &str) -> String {
    let upper = input.to_ascii_uppercase();
    if upper.contains("PRIVATE KEY") || (upper.contains("BEGIN") && upper.contains("PRIVATE")) {
        return "[REDACTED]".to_string();
    }
    let mut out: Vec<String> = Vec::new();
    let mut skip_bearer_value = false;
    for token in input.split_whitespace() {
        if skip_bearer_value {
            out.push("[REDACTED]".to_string());
            skip_bearer_value = false;
            continue;
        }
        if token.eq_ignore_ascii_case("bearer") {
            out.push(token.to_string());
            skip_bearer_value = true;
            continue;
        }
        if token.starts_with("sk-") && token.len() > 3 {
            out.push("[REDACTED]".to_string());
            continue;
        }
        match token.split_once('=') {
            Some((key, _value)) if is_secret_key(key) => {
                out.push(format!("{key}=[REDACTED]"));
                continue;
            }
            _ => {}
        }
        out.push(token.to_string());
    }
    let joined = out.join(" ");
    truncate_chars(&joined, MAX_FEEDBACK_LINE_CHARS)
}

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|secret| lower.contains(secret)) || lower.contains("authorization")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect()
}

fn sanitize_meta(text: &str) -> String {
    truncate_chars(&redact_text(text), MAX_META_CHARS)
}

impl FeedbackBundle {
    /// 构建反馈包：逐行脱敏、按条数与字节上限裁尾，返回预览可先给用户确认。
    ///
    /// # Errors
    ///
    /// 序列化失败返回 [`WhError`]（`internal`）。
    pub fn build(input: FeedbackInput) -> Result<Self, WhError> {
        let source_count = input.diagnostics.len();
        let mut truncated = source_count > MAX_FEEDBACK_LINES;
        let mut diagnostics: Vec<DiagnosticLine> = input
            .diagnostics
            .into_iter()
            .take(MAX_FEEDBACK_LINES)
            .map(|line| DiagnosticLine {
                name: redact_text(&line.name),
                value: redact_text(&line.value),
            })
            .collect();

        loop {
            let manifest = serde_json::json!({
                "kind": FEEDBACK_KIND,
                "feedback_schema_version": FEEDBACK_SCHEMA_VERSION,
                "schema_version": input.schema_version,
                "app_version": sanitize_meta(&input.app_version),
                "platform": sanitize_meta(&input.platform),
                "trace_level": "redacted",
                "redacted": true,
                "diagnostics": &diagnostics,
            });
            let bytes = serde_json::to_vec_pretty(&manifest).map_err(|err| {
                WhError::new(ErrorCode::Internal, format!("反馈包序列化失败：{err}"))
            })?;
            if bytes.len() <= MAX_FEEDBACK_BYTES {
                let preview = FeedbackPreview {
                    kind: FEEDBACK_KIND,
                    redacted: true,
                    trace_level: "redacted",
                    entries: 4 + diagnostics.len(),
                    bytes: bytes.len(),
                    truncated,
                    diagnostics: diagnostics.clone(),
                };
                return Ok(Self {
                    output: bytes,
                    preview,
                });
            }
            if diagnostics.pop().is_none() {
                return Err(WhError::new(
                    ErrorCode::Internal,
                    format!("反馈包清单超过上限 {MAX_FEEDBACK_BYTES} 字节"),
                ));
            }
            truncated = true;
        }
    }

    /// 已脱敏预览（内容即将写入的包）。
    #[must_use]
    pub fn preview(&self) -> &FeedbackPreview {
        &self.preview
    }

    /// 写入目标文件（不覆盖；显式调用才落盘）。
    ///
    /// # Errors
    ///
    /// 路径为空、目标已存在或写入失败时返回 [`WhError`]。
    pub fn write(&self, out: &Path) -> Result<FeedbackExport, WhError> {
        if out.as_os_str().is_empty() {
            return Err(WhError::invalid_state("反馈包导出必须给出目标文件路径"));
        }
        if out.exists() {
            return Err(WhError::invalid_state(format!(
                "目标文件已存在：{}（不覆盖；换一个路径或先移除）",
                out.display()
            )));
        }
        crate::cert::atomic_write(out, &self.output)?;
        Ok(FeedbackExport {
            path: out.display().to_string(),
            bytes: self.output.len(),
            entries: self.preview.entries,
            truncated: self.preview.truncated,
            redacted: true,
            trace_level: "redacted",
        })
    }
}

/// 更新检查偏好（默认关闭；从不自动下载或安装）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdatePreference {
    enabled: bool,
}

impl Default for UpdatePreference {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdatePreference {
    /// 默认关闭。
    #[must_use]
    pub const fn new() -> Self {
        Self { enabled: false }
    }

    /// 是否启用更新检查。
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        self.enabled
    }

    /// 显式启用／关闭（用户动作，可撤销）。
    pub const fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// 更新检查前确认；关闭时返回 `update_disabled`（不可重试）。
    ///
    /// # Errors
    ///
    /// 未显式启用时返回 [`WhError`]（`invalid_state`）。
    pub fn require_consent(self) -> Result<(), WhError> {
        if self.enabled {
            return Ok(());
        }
        Err(WhError::invalid_state(
            "update_disabled: 更新检查默认关闭；显式启用后才可检查",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, value: &str) -> DiagnosticLine {
        DiagnosticLine {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("whcode-feedback-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("临时目录");
        path
    }

    #[test]
    fn redaction_covers_keys_prefixes_and_bearer() {
        let text = redact_text("api_key=sk-live-1 token=abc password=p@ss note=ok");
        assert!(!text.contains("sk-live-1"));
        assert!(!text.contains("abc"));
        assert!(!text.contains("p@ss"));
        assert!(text.contains("note=ok"), "普通键保留");
        let bearer = redact_text("Authorization: Bearer eyJhbGciOi");
        assert!(!bearer.contains("eyJhbGciOi"));
        assert!(bearer.contains("Bearer"));
        assert!(!redact_text("sk-secret").contains("sk-secret"));
        assert!(!redact_text("-----BEGIN PRIVATE KEY").contains("PRIVATE"));
    }

    #[test]
    fn bundle_is_redacted_bounded_and_previewable() {
        let input = FeedbackInput {
            app_version: "0.1.0".to_string(),
            platform: "windows-amd64".to_string(),
            schema_version: 22,
            diagnostics: vec![
                line("api_key", "sk-live-1"),
                line("rustc", "1.100.0"),
                line("note", &"x".repeat(400)),
            ],
        };
        let bundle = FeedbackBundle::build(input).expect("构建");
        let preview = bundle.preview();
        assert!(preview.redacted);
        assert_eq!(preview.trace_level, "redacted");
        assert!(!preview.truncated);
        let rendered = serde_json::to_string(preview).expect("预览序列化");
        assert!(!rendered.contains("sk-live-1"), "预览不得含凭据");
        assert!(rendered.contains("[REDACTED]"));
        // 长值按字符上限截断。
        assert_eq!(
            preview.diagnostics[2].value.chars().count(),
            MAX_FEEDBACK_LINE_CHARS
        );
        assert!(preview.bytes <= MAX_FEEDBACK_BYTES);
    }

    #[test]
    fn line_count_is_capped_and_truncation_marked() {
        let diagnostics: Vec<DiagnosticLine> = (0..MAX_FEEDBACK_LINES + 10)
            .map(|index| line(&format!("d{index}"), "value"))
            .collect();
        let bundle = FeedbackBundle::build(FeedbackInput {
            app_version: "0.1.0".to_string(),
            platform: "windows-amd64".to_string(),
            schema_version: 22,
            diagnostics,
        })
        .expect("构建");
        assert_eq!(bundle.preview().diagnostics.len(), MAX_FEEDBACK_LINES);
        assert!(bundle.preview().truncated, "超过条数上限必须标记截断");
    }

    #[test]
    fn byte_budget_drops_tail_and_stays_bounded() {
        let diagnostics: Vec<DiagnosticLine> = (0..MAX_FEEDBACK_LINES)
            .map(|index| {
                // 长键＋长值撑到整包超过 64 KiB，验证裁尾路径。
                line(
                    &format!("{}{index}", "n".repeat(MAX_FEEDBACK_LINE_CHARS)),
                    &"y".repeat(MAX_FEEDBACK_LINE_CHARS),
                )
            })
            .collect();
        let bundle = FeedbackBundle::build(FeedbackInput {
            app_version: "0.1.0".to_string(),
            platform: "windows-amd64".to_string(),
            schema_version: 22,
            diagnostics,
        })
        .expect("构建");
        assert!(bundle.preview().bytes <= MAX_FEEDBACK_BYTES);
        assert!(bundle.preview().truncated, "字节超限裁尾必须标记");
        assert!(bundle.preview().diagnostics.len() < MAX_FEEDBACK_LINES);
    }

    #[test]
    fn write_is_explicit_refuses_overwrite_and_cancel_leaves_nothing() {
        let dir = temp_dir("write");
        let bundle = FeedbackBundle::build(FeedbackInput {
            app_version: "0.1.0".to_string(),
            platform: "windows-amd64".to_string(),
            schema_version: 22,
            diagnostics: vec![line("session", "S-1")],
        })
        .expect("构建");
        let out = dir.join("feedback.json");

        // 取消：不调用 write，不落盘。
        assert!(!out.exists(), "未导出前不得有文件");

        let exported = bundle.write(&out).expect("导出");
        assert!(out.exists());
        assert!(exported.redacted);
        assert_eq!(exported.bytes, bundle.preview().bytes);

        let again = bundle.write(&out).expect_err("不覆盖");
        assert_eq!(again.code, ErrorCode::InvalidState);
        assert!(again.to_string().contains("不覆盖"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_is_disabled_by_default_and_requires_explicit_consent() {
        let mut preference = UpdatePreference::new();
        assert!(!preference.is_enabled());
        let error = preference.require_consent().expect_err("默认关闭");
        assert_eq!(error.code, ErrorCode::InvalidState);
        assert!(error.to_string().contains("update_disabled"));

        preference.set_enabled(true);
        assert!(preference.require_consent().is_ok(), "显式启用后放行");
        preference.set_enabled(false);
        assert!(preference.require_consent().is_err(), "撤销后立即回到拒绝");
    }
}
