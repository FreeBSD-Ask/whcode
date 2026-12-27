//! # diff 折叠与二次脱敏（T446／FR-817／ADR-105）
//!
//! 与 TUI／GUI／Web 共用的**纯函数**口径：把 `converge_differences` 产出的
//! [`DiffLine`] 序列按“变更行全部保留、上下文只保留前后若干行”折叠为渲染行，
//! 并对行文本再拦一层脱敏。放在 app 层是为了让 GUI（iced 原生）与 Web（`/api/diff`）
//! 复用**同一实现**，而不是各写一份（T446 登记缺口“Web diff 折叠同语义”）。
//!
//! 边界：纯计算，不触库、不建线程、不引用前端。

use crate::view_source::DiffLine;

/// 折叠时保留的上下文行数（变更行前后各保留该数；行首行尾同样保留）。
pub const DIFF_CONTEXT_KEEP: usize = 3;

/// diff 渲染行（折叠后；T446 G3-04）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffRenderRow {
    /// 实际行（marker ＋ 已脱敏文本）。
    Line {
        /// diff 行标记（`+`／`-`／` `）。
        marker: char,
        /// 已脱敏的正文文本。
        text: String,
    },
    /// 被折叠的连续上下文行数。
    Folded(usize),
}

/// diff 文本脱敏（T446 G3-04）：不减少既有脱敏，只在本层再拦一层。
///
/// 规则保守、确定性，不改动普通文本：`Bearer` 后的值、`sk-` 前缀令牌、以及
/// `token=`／`secret=`／`password=`／`api_key=`／`apikey=`／`authorization=` 的值
/// 统一替换为 `***`；键名与行结构保留（diff 对照仍可读）。
#[must_use]
pub fn redact_diff_text(text: &str) -> String {
    const SECRET_KEYS: [&str; 6] = [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "authorization",
    ];
    let mut out = String::with_capacity(text.len());
    let mut mask_next = false;
    for chunk in text.split_inclusive(char::is_whitespace) {
        let core = chunk.trim_end();
        let tail = &chunk[core.len()..];
        if core.is_empty() {
            out.push_str(chunk);
            continue;
        }
        if mask_next {
            out.push_str("***");
            mask_next = false;
        } else if core == "Bearer" || core == "bearer" {
            out.push_str(core);
            mask_next = true;
        } else if let Some((key, _)) = core.split_once('=') {
            let lower = key.to_ascii_lowercase();
            if SECRET_KEYS.iter().any(|secret| lower.ends_with(secret)) {
                out.push_str(key);
                out.push_str("=***");
            } else {
                out.push_str(core);
            }
        } else if core.starts_with("sk-") && core.len() > 5 {
            out.push_str("sk-***");
        } else if core.starts_with("Bearer") && core.len() > 6 {
            out.push_str("Bearer ***");
        } else {
            out.push_str(core);
        }
        out.push_str(tail);
    }
    out
}

/// 计算折叠后的 diff 行（T446 G3-04）：变更行全部保留；上下文行只保留变更前后
/// [`DIFF_CONTEXT_KEEP`] 行与文件首尾各若干行，其余连续上下文折叠为计数行。
///
/// `expanded=true` 时不折叠（仍脱敏）。
#[must_use]
pub fn fold_diff_lines(lines: &[DiffLine], expanded: bool) -> Vec<DiffRenderRow> {
    let render = |line: &DiffLine| DiffRenderRow::Line {
        marker: line.marker,
        text: redact_diff_text(&line.text),
    };
    if expanded {
        return lines.iter().map(render).collect();
    }
    let mut keep = vec![false; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        if line.marker == ' ' {
            continue;
        }
        let start = index.saturating_sub(DIFF_CONTEXT_KEEP);
        let end = index
            .saturating_add(DIFF_CONTEXT_KEEP)
            .min(lines.len().saturating_sub(1));
        for slot in keep.iter_mut().take(end + 1).skip(start) {
            *slot = true;
        }
    }
    // 首尾各保留若干上下文：全上下文 diff（无 +／-）也有可读内容，不被整段折叠。
    for slot in keep.iter_mut().take(DIFF_CONTEXT_KEEP) {
        *slot = true;
    }
    for slot in keep
        .iter_mut()
        .skip(lines.len().saturating_sub(DIFF_CONTEXT_KEEP))
    {
        *slot = true;
    }
    let mut rows = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if keep[index] {
            rows.push(render(&lines[index]));
            index += 1;
            continue;
        }
        let start = index;
        while index < lines.len() && !keep[index] {
            index += 1;
        }
        let count = index - start;
        // 单行间隙折叠反而妨碍阅读，直接展示。
        if count == 1 {
            rows.push(render(&lines[start]));
        } else {
            rows.push(DiffRenderRow::Folded(count));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(text: &str) -> DiffLine {
        DiffLine {
            marker: ' ',
            text: text.to_string(),
        }
    }

    #[test]
    fn folding_and_redaction_are_explicit() {
        let mut lines = Vec::new();
        for index in 0..10 {
            lines.push(context(&format!("ctx-{index}")));
        }
        lines.push(DiffLine {
            marker: '-',
            text: "old".to_string(),
        });
        lines.push(DiffLine {
            marker: '+',
            text: "new api_key=sk-live-123456 token=abc".to_string(),
        });
        for index in 0..10 {
            lines.push(context(&format!("tail-{index}")));
        }

        let folded = fold_diff_lines(&lines, false);
        assert!(
            folded
                .iter()
                .any(|row| matches!(row, DiffRenderRow::Folded(_)))
        );
        assert_eq!(
            folded
                .iter()
                .filter(|row| matches!(row, DiffRenderRow::Line { marker, .. } if *marker != ' '))
                .count(),
            2,
            "变更行不得被折叠"
        );
        assert!(folded.len() < lines.len(), "折叠必须减少渲染行");
        let kept_context = folded
            .iter()
            .filter(|row| matches!(row, DiffRenderRow::Line { marker, .. } if *marker == ' '))
            .count();
        assert!(kept_context >= DIFF_CONTEXT_KEEP * 2);

        let expanded = fold_diff_lines(&lines, true);
        assert_eq!(expanded.len(), lines.len(), "展开态逐行渲染");
        assert!(
            expanded
                .iter()
                .all(|row| matches!(row, DiffRenderRow::Line { .. })),
            "展开态不得出现折叠行"
        );

        let redacted =
            redact_diff_text("auth: Bearer abc.def password=hunter2 user=alice sk-test-999");
        assert!(redacted.contains("Bearer ***"), "{redacted}");
        assert!(redacted.contains("password=***"), "{redacted}");
        assert!(redacted.contains("sk-***"), "{redacted}");
        assert!(
            redacted.contains("user=alice"),
            "普通文本不得改写：{redacted}"
        );
        assert!(!redacted.contains("hunter2"));
        assert!(!redacted.contains("abc.def"));
    }

    #[test]
    fn single_gap_is_shown_not_folded() {
        // 单一上下文间隙折叠反而妨碍阅读：应直接展示该行。
        let mut lines = vec![context("a")];
        lines.push(DiffLine {
            marker: '+',
            text: "change".to_string(),
        });
        lines.push(context("b"));
        lines.push(DiffLine {
            marker: '+',
            text: "change2".to_string(),
        });
        let folded = fold_diff_lines(&lines, false);
        assert!(
            folded
                .iter()
                .all(|row| matches!(row, DiffRenderRow::Line { .. })),
            "单行间隙不折叠"
        );
    }

    #[test]
    fn empty_diff_folds_to_empty() {
        assert!(fold_diff_lines(&[], false).is_empty());
        assert!(fold_diff_lines(&[], true).is_empty());
    }
}
