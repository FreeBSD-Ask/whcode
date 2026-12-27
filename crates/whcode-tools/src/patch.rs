//! # unified diff 应用器（REC-003 增量二）
//!
//! `apply_patch` 把一份完整 unified diff 应用到工作区内的**既有**文本文件：
//! 解析（[`parse_patch`]）与应用（[`ApplyPatch`]）分离，应用在内存中完成，全部文件
//! 全部 hunk 成功后才统一写盘——**全有或全无**：任一文件任一 hunk 失败即整体拒绝，
//! 不写任何文件（写盘阶段的 IO 失败无法跨文件原子，见 [`ApplyPatch`] 的限制说明）。
//!
//! ## 支持的形态（严格子集）
//!
//! - 文件头 `--- a/<path>` 紧跟 `+++ b/<path>`，两路径规范化后必须相同；
//! - hunk 头 `@@ -old_start,old_len +new_start,new_len @@`（长度缺省为 1，`@@` 后可带
//!   章节说明）；
//! - hunk 行首只允许空格（上下文）、`-`（删除）、`+`（新增）；`\ No newline at end of
//!   file` 可接受并忽略；
//! - hunk 声明的旧行数必须等于上下文行＋删除行、新行数等于上下文行＋新增行，
//!   不一致即解析失败（不猜）。
//!
//! ## 明确不支持（显式拒绝，不静默忽略）
//!
//! - `--- /dev/null`／`+++ /dev/null`：v1 不新建、不删除文件；
//! - 绝对路径、`..` 逃逸、盘符：路径经 [`resolve_in_workspace`] 绑定到工作区；
//! - git 扩展头（`diff --git`、`index`、`rename from/to` 等）：只接受规范
//!   `---`／`+++`／`@@` 形态，未知行一律解析失败；
//! - 同一文件在一个 patch 中重复出现：拒绝（避免对中间结果二次应用产生歧义）。
//!
//! ## 有界与保真
//!
//! - patch 正文 ≤ [`MAX_PATCH_BYTES`]（超出显式拒绝，不截断）；目标文件 ≤ 1 MiB
//!   （[`crate::builtins::MAX_READ_BYTES`]）且必须是合法 UTF-8（非法 UTF-8 拒绝，
//!   不做有损改写）；
//! - 行匹配按**行内容逐字节**比较（不含行终止符），因此 LF 补丁可直接用于 CRLF 文件；
//! - 未变动的行保留各自原换行符，新增行沿用文件的主导换行风格（`\r\n` 或 `\n`），
//!   写回不改动原文件的换行形态；原文件末行缺换行符时，其后新增的行会让该行补上
//!   主导终止符（`\ No newline at end of file` 标记被忽略，不承诺保留“末行无换行”）；
//! - hunk 定位以声明起始行为中心、在 ±[`MAX_HUNK_DRIFT`] 行内向外查找逐字节一致的
//!   上下文块（容忍先前 hunk 造成的行号漂移与 patch 生成后的文件前部改动）；
//!   找不到即拒绝，不猜测位置。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use whcode_domain::WhError;

use crate::builtins::MAX_READ_BYTES;
use crate::paths::{ensure_within_workspace, resolve_in_workspace};
use crate::registry::{
    ParamType, SideEffectScope, Tool, ToolDescriptor, ToolOutput, ToolParameter, bound_output,
    validate_arguments,
};

/// 工具稳定名（装配、审批与事件落点共用）。
pub const APPLY_PATCH_TOOL: &str = "apply_patch";

/// 单次 patch 正文上限（256 KiB；超出显式拒绝，不截断）。
pub const MAX_PATCH_BYTES: usize = 256 * 1024;

/// hunk 定位的漂移半径：以声明起始行为中心，向前后各查这么多行。
pub const MAX_HUNK_DRIFT: usize = 100;

/// 错误文案里回显的补丁行预览字符上限（错误信息必须有界）。
const PREVIEW_CHARS: usize = 60;

fn invalid(message: impl Into<String>) -> WhError {
    WhError::invalid_state(message.into())
}

fn parse_error(message: impl Into<String>) -> WhError {
    WhError::parse_error(message.into())
}

/// 有界预览（用于错误信息；不回显整行）。
fn preview(line: &str) -> String {
    let mut out: String = line.chars().take(PREVIEW_CHARS).collect();
    if line.chars().count() > PREVIEW_CHARS {
        out.push('…');
    }
    out
}

/// hunk 内一行的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkLineKind {
    /// 上下文行（新旧文件共有）。
    Context,
    /// 删除行（只在旧文件）。
    Removed,
    /// 新增行（只在新文件）。
    Added,
}

/// hunk 内的一行（`text` 不含行终止符）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HunkLine {
    /// 行角色。
    pub kind: HunkLineKind,
    /// 行内容（不含 `\n`／`\r\n`）。
    pub text: String,
}

/// 单个 hunk（行号均为 1 基；长度为 0 表示纯插入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// 旧文件起始行号（`old_len = 0` 时为插入位置的前一行）。
    pub old_start: usize,
    /// 旧文件行数（＝上下文行＋删除行）。
    pub old_len: usize,
    /// 新文件起始行号。
    pub new_start: usize,
    /// 新文件行数（＝上下文行＋新增行）。
    pub new_len: usize,
    /// hunk 行序列。
    pub lines: Vec<HunkLine>,
}

/// 单个文件的补丁段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePatch {
    /// 规范化后的工作区相对路径（`/` 分隔）。
    pub path: String,
    /// 该文件的全部 hunk（按 patch 中顺序）。
    pub hunks: Vec<Hunk>,
}

/// 解析一份完整 unified diff（严格子集，见模块文档）。
///
/// # Errors
///
/// 超过 [`MAX_PATCH_BYTES`] 返回 [`whcode_domain::ErrorCode::InvalidState`]（有界性拒绝）；
/// 空 patch、文件头/路径/hunk 头不合法、行数声明与实际不一致、`/dev/null`、同一文件
/// 重复出现时返回 [`whcode_domain::ErrorCode::ParseError`]。
pub fn parse_patch(patch: &str) -> Result<Vec<FilePatch>, WhError> {
    if patch.len() > MAX_PATCH_BYTES {
        return Err(invalid(format!(
            "patch 为 {} 字节，超过 {MAX_PATCH_BYTES} 字节上限：拒绝（不截断）",
            patch.len()
        )));
    }
    if patch.trim().is_empty() {
        return Err(parse_error("空 patch：没有可应用的文件补丁"));
    }
    let lines = patch_lines(patch);
    let mut files: Vec<FilePatch> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let Some(raw) = line.strip_prefix("--- ") else {
            return Err(parse_error(format!(
                "第 {} 行应为文件头 --- a/<path>：{}",
                index + 1,
                preview(line)
            )));
        };
        let old_path = normalize_patch_path(raw, "---", "a/")?;
        index += 1;
        let Some(next) = lines.get(index) else {
            return Err(parse_error(format!(
                "文件头 --- {old_path} 后缺少 +++ b/<path> 行"
            )));
        };
        let Some(raw) = next.strip_prefix("+++ ") else {
            return Err(parse_error(format!(
                "第 {} 行应为文件头 +++ b/<path>：{}",
                index + 1,
                preview(next)
            )));
        };
        let new_path = normalize_patch_path(raw, "+++", "b/")?;
        if old_path != new_path {
            return Err(parse_error(format!(
                "--- 与 +++ 路径不一致（{old_path} ≠ {new_path}）：拒绝猜测目标文件"
            )));
        }
        if files.iter().any(|file| file.path == old_path) {
            return Err(parse_error(format!(
                "同一文件 {old_path} 在 patch 中出现多次：拒绝（应用顺序会产生歧义）"
            )));
        }
        index += 1;
        let mut hunks: Vec<Hunk> = Vec::new();
        while index < lines.len() && !lines[index].starts_with("--- ") {
            if !lines[index].starts_with("@@ ") {
                return Err(parse_error(format!(
                    "第 {} 行应为 hunk 头 @@ -a,b +c,d @@：{}",
                    index + 1,
                    preview(lines[index])
                )));
            }
            let (hunk, consumed) = parse_hunk(&lines, index)?;
            hunks.push(hunk);
            index += consumed;
        }
        if hunks.is_empty() {
            return Err(parse_error(format!(
                "文件 {old_path} 没有任何 hunk：空文件段拒绝"
            )));
        }
        files.push(FilePatch {
            path: old_path,
            hunks,
        });
    }
    if files.is_empty() {
        return Err(parse_error("空 patch：没有可应用的文件补丁"));
    }
    Ok(files)
}

/// 拆分为补丁行：去掉行终止符，并把 CRLF 补丁的 `\r` 一并去掉（补丁与文件换行风格解耦）。
fn patch_lines(patch: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = patch
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if patch.ends_with('\n') && lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// 规范化补丁路径：要求 `a/`（`---`）或 `b/`（`+++`）前缀，拒绝 `/dev/null`、空段、
/// `..`、盘符与空路径；`\` 统一为 `/`；`\t` 之后视为时间戳并丢弃。
fn normalize_patch_path(raw: &str, marker: &str, prefix: &str) -> Result<String, WhError> {
    let field = raw.split('\t').next().unwrap_or("").trim_end();
    // 先统一分隔符再查前缀：`a\src\x` 与 `a/src/x` 等价（Windows 手写补丁可直接用）。
    let field = field.replace('\\', "/");
    if field == "/dev/null" {
        return Err(parse_error(format!(
            "{marker} /dev/null：v1 不支持新建或删除文件"
        )));
    }
    let Some(path) = field.strip_prefix(prefix) else {
        return Err(parse_error(format!(
            "{marker} 行须为 {prefix}<工作区相对路径>：{}",
            preview(&field)
        )));
    };
    let mut segments: Vec<&str> = Vec::new();
    for (position, segment) in path.split('/').enumerate() {
        match segment {
            "" => {
                return Err(parse_error(format!(
                    "{marker} 路径含空段（首尾或连续 /）：{}",
                    preview(&field)
                )));
            }
            "." => {}
            ".." => {
                return Err(parse_error(format!(
                    "{marker} 路径含 .. 分量（工作区逃逸）：{}",
                    preview(&field)
                )));
            }
            other => {
                if position == 0 && other.len() == 2 && other.ends_with(':') {
                    return Err(parse_error(format!(
                        "{marker} 路径含盘符（须为工作区相对路径）：{}",
                        preview(&field)
                    )));
                }
                segments.push(other);
            }
        }
    }
    if segments.is_empty() {
        return Err(parse_error(format!("{marker} 路径为空")));
    }
    Ok(segments.join("/"))
}

/// 解析一个 hunk（从 `lines[start]` 的 hunk 头开始），返回 hunk 与消耗的行数。
fn parse_hunk(lines: &[&str], start: usize) -> Result<(Hunk, usize), WhError> {
    let header = lines[start];
    let (old_start, old_len, new_start, new_len) = parse_hunk_header(header, start + 1)?;
    let mut index = start + 1;
    let mut consumed = 1usize;
    let mut old_seen = 0usize;
    let mut new_seen = 0usize;
    let mut body: Vec<HunkLine> = Vec::new();
    while old_seen < old_len || new_seen < new_len {
        let Some(line) = lines.get(index) else {
            return Err(parse_error(format!(
                "第 {} 个 hunk 行数不足：声明 -{old_len} +{new_len}，实际 -{old_seen} +{new_seen}（不猜测）",
                start + 1
            )));
        };
        if line.starts_with('\\') {
            // `\ No newline at end of file`：接受并忽略（不计入行数）。
            index += 1;
            consumed += 1;
            continue;
        }
        let mut chars = line.chars();
        let Some(marker) = chars.next() else {
            return Err(parse_error(format!(
                "第 {} 个 hunk 内出现空行：行首必须是空格、- 或 +",
                start + 1
            )));
        };
        let kind = match marker {
            ' ' => Some(HunkLineKind::Context),
            '-' => Some(HunkLineKind::Removed),
            '+' => Some(HunkLineKind::Added),
            _ => None,
        };
        let Some(kind) = kind else {
            return Err(parse_error(format!(
                "第 {} 个 hunk 内无法识别的行（第 {} 行，行首须为空格、- 或 +）：{}",
                start + 1,
                index + 1,
                preview(line)
            )));
        };
        match kind {
            HunkLineKind::Context => {
                old_seen += 1;
                new_seen += 1;
            }
            HunkLineKind::Removed => old_seen += 1,
            HunkLineKind::Added => new_seen += 1,
        }
        if old_seen > old_len || new_seen > new_len {
            return Err(parse_error(format!(
                "第 {} 个 hunk 行数与头声明不符：声明 -{old_len} +{new_len}，实际已超出（不猜测）",
                start + 1
            )));
        }
        body.push(HunkLine {
            kind,
            text: chars.as_str().to_string(),
        });
        index += 1;
        consumed += 1;
    }
    // 行数满足后，尾随的 `\ No newline` 标记属于本 hunk（不计行数）。
    while index < lines.len() && lines.get(index).is_some_and(|line| line.starts_with('\\')) {
        index += 1;
        consumed += 1;
    }
    if body.is_empty() {
        return Err(parse_error(format!(
            "第 {} 个 hunk 为空（-0,0 +0,0）：无意义，拒绝",
            start + 1
        )));
    }
    Ok((
        Hunk {
            old_start,
            old_len,
            new_start,
            new_len,
            lines: body,
        },
        consumed,
    ))
}

/// 解析 `@@ -old_start,old_len +new_start,new_len @@`（长度缺省为 1）。
fn parse_hunk_header(line: &str, lineno: usize) -> Result<(usize, usize, usize, usize), WhError> {
    let Some(rest) = line.strip_prefix("@@ ") else {
        return Err(parse_error(format!(
            "第 {lineno} 行应为 hunk 头 @@ -a,b +c,d @@：{}",
            preview(line)
        )));
    };
    let Some((ranges, _heading)) = rest.split_once(" @@") else {
        return Err(parse_error(format!(
            "hunk 头缺少结尾 @@（第 {lineno} 行）：{}",
            preview(line)
        )));
    };
    let mut tokens = ranges.split_whitespace();
    let (Some(old), Some(new), None) = (tokens.next(), tokens.next(), tokens.next()) else {
        return Err(parse_error(format!(
            "hunk 头须恰好包含 -旧 与 +新 两段（第 {lineno} 行）：{}",
            preview(line)
        )));
    };
    let (old_start, old_len) = parse_range(old, '-', lineno)?;
    let (new_start, new_len) = parse_range(new, '+', lineno)?;
    Ok((old_start, old_len, new_start, new_len))
}

/// 解析 hunk 头的单段 `-start[,len]`（长度缺省 1；长度非零时起始行号须 ≥ 1）。
fn parse_range(token: &str, sign: char, lineno: usize) -> Result<(usize, usize), WhError> {
    let Some(body) = token.strip_prefix(sign) else {
        return Err(parse_error(format!(
            "hunk 头第 {lineno} 行缺少 {sign} 段：{}",
            preview(token)
        )));
    };
    let (start_raw, len_raw) = match body.split_once(',') {
        Some((start_raw, len_raw)) => (start_raw, Some(len_raw)),
        None => (body, None),
    };
    let start: usize = start_raw.parse().map_err(|_| {
        parse_error(format!(
            "hunk 头起始行号不是非负整数（第 {lineno} 行）：{}",
            preview(token)
        ))
    })?;
    let length: usize = match len_raw {
        Some(raw) => raw.parse().map_err(|_| {
            parse_error(format!(
                "hunk 头行数不是非负整数（第 {lineno} 行）：{}",
                preview(token)
            ))
        })?,
        None => 1,
    };
    if length > 0 && start == 0 {
        return Err(parse_error(format!(
            "hunk 头长度非零时起始行号须 ≥ 1（第 {lineno} 行）：{}",
            preview(token)
        )));
    }
    Ok((start, length))
}

/// 源文件的一行：`text` 不含行终止符，`eol` 保留原样（`\r\n`／`\n`／空串＝末行无换行）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceLine {
    text: String,
    eol: String,
}

/// 按行拆分文本并保留每行自己的行终止符。
fn split_lines(text: &str) -> Vec<SourceLine> {
    let bytes = text.as_bytes();
    let mut lines: Vec<SourceLine> = Vec::new();
    let mut start = 0usize;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'\n' {
            continue;
        }
        let mut end = index;
        let eol = if end > start && bytes[end - 1] == b'\r' {
            end -= 1;
            "\r\n"
        } else {
            "\n"
        };
        lines.push(SourceLine {
            text: text[start..end].to_string(),
            eol: eol.to_string(),
        });
        start = index + 1;
    }
    if start < bytes.len() {
        lines.push(SourceLine {
            text: text[start..].to_string(),
            eol: String::new(),
        });
    }
    lines
}

/// 文件的主导换行风格：新增行使用；CRLF 行数不少于 LF 行数时取 CRLF，否则 LF。
fn dominant_eol(lines: &[SourceLine]) -> &'static str {
    let crlf = lines.iter().filter(|line| line.eol == "\r\n").count();
    let lf = lines.iter().filter(|line| line.eol == "\n").count();
    if crlf > 0 && crlf >= lf { "\r\n" } else { "\n" }
}

/// 拼接行序列（内容＋各自行终止符）。
fn join_lines(lines: &[SourceLine]) -> String {
    let capacity = lines
        .iter()
        .map(|line| line.text.len() + line.eol.len())
        .sum();
    let mut out = String::with_capacity(capacity);
    for line in lines {
        out.push_str(&line.text);
        out.push_str(&line.eol);
    }
    out
}

/// 在文件当前行序列中定位 hunk 的旧块：上下文行＋删除行必须逐字节匹配。
///
/// 以声明起始行（含先前 hunk 的累计偏移）为中心向两侧展开，最多 [`MAX_HUNK_DRIFT`] 行。
/// 纯插入（旧块为空）由 [`apply_hunks`] 按声明位置单独处理，不走漂移查找。
fn locate(
    lines: &[SourceLine],
    hunk: &Hunk,
    center: usize,
    path: &str,
    ordinal: usize,
) -> Result<usize, WhError> {
    let block: Vec<&str> = hunk
        .lines
        .iter()
        .filter(|line| matches!(line.kind, HunkLineKind::Context | HunkLineKind::Removed))
        .map(|line| line.text.as_str())
        .collect();
    if block.is_empty() {
        // 防御分支：解析器保证空旧块只出现在 `old_len = 0`，那条路径不调用本函数。
        return Ok(center.min(lines.len()));
    }
    if block.len() > lines.len() {
        return Err(mismatch(path, hunk, ordinal));
    }
    let last_start = lines.len() - block.len();
    let center = center.min(last_start);
    for offset in 0..=MAX_HUNK_DRIFT {
        if offset == 0 {
            if block_matches(lines, &block, center) {
                return Ok(center);
            }
            continue;
        }
        if let Some(candidate) = center.checked_sub(offset)
            && block_matches(lines, &block, candidate)
        {
            return Ok(candidate);
        }
        let candidate = center.saturating_add(offset);
        if candidate <= last_start && block_matches(lines, &block, candidate) {
            return Ok(candidate);
        }
    }
    Err(mismatch(path, hunk, ordinal))
}

/// 旧块是否在 `start` 处逐字节匹配（只比较行内容，不比较行终止符）。
fn block_matches(lines: &[SourceLine], block: &[&str], start: usize) -> bool {
    let Some(window) = lines.get(start..) else {
        return false;
    };
    window.len() >= block.len()
        && window
            .iter()
            .zip(block)
            .all(|(line, want)| line.text.as_str() == *want)
}

/// 上下文不匹配的结构化错误（拒绝猜测位置）。
fn mismatch(path: &str, hunk: &Hunk, ordinal: usize) -> WhError {
    invalid(format!(
        "上下文不匹配：{path} 第 {ordinal} 个 hunk（起始行 {}）在 ±{MAX_HUNK_DRIFT} 行内\
         找不到逐字节一致的上下文块；拒绝猜测（全有或全无，本次未写任何文件）",
        hunk.old_start
    ))
}

/// 在内存中把全部 hunk 应用到行序列，返回（新增行数，删除行数）。
fn apply_hunks(
    path: &str,
    lines: &mut Vec<SourceLine>,
    hunks: &[Hunk],
) -> Result<(usize, usize), WhError> {
    let eol = dominant_eol(lines).to_string();
    let mut delta: i64 = 0;
    let mut added_total = 0usize;
    let mut removed_total = 0usize;
    for (index, hunk) in hunks.iter().enumerate() {
        let start = if hunk.old_len == 0 {
            // 纯插入：`@@ -N,0 +…` 表示插到旧文件第 N 行之后，0 基落点即 N（含累计偏移）。
            let insertion = i64::try_from(hunk.old_start)
                .unwrap_or(i64::MAX)
                .saturating_add(delta)
                .max(0);
            usize::try_from(insertion)
                .unwrap_or(usize::MAX)
                .min(lines.len())
        } else {
            let expected = i64::try_from(hunk.old_start)
                .unwrap_or(i64::MAX)
                .saturating_sub(1)
                .saturating_add(delta);
            let center = usize::try_from(expected.max(0)).unwrap_or(usize::MAX);
            locate(lines, hunk, center, path, index + 1)?
        };
        let mut source = start;
        let mut replacement: Vec<SourceLine> = Vec::with_capacity(hunk.lines.len());
        for line in &hunk.lines {
            match line.kind {
                // 上下文行沿用原行（含其行终止符），未变动的换行风格不被打乱。
                HunkLineKind::Context => {
                    replacement.push(lines[source].clone());
                    source += 1;
                }
                HunkLineKind::Removed => {
                    source += 1;
                }
                HunkLineKind::Added => replacement.push(SourceLine {
                    text: line.text.clone(),
                    eol: eol.clone(),
                }),
            }
        }
        lines.splice(start..source, replacement);
        let added = hunk
            .lines
            .iter()
            .filter(|line| line.kind == HunkLineKind::Added)
            .count();
        let removed = hunk
            .lines
            .iter()
            .filter(|line| line.kind == HunkLineKind::Removed)
            .count();
        added_total += added;
        removed_total += removed;
        delta = delta.saturating_add(
            i64::try_from(hunk.new_len)
                .unwrap_or(i64::MAX)
                .saturating_sub(i64::try_from(hunk.old_len).unwrap_or(i64::MAX)),
        );
    }
    // 原文件末行可能没有换行符（`eol` 为空）：一旦其后还有行，必须补终止符，
    // 否则拼接会把两行粘成一行。末行本身保留原样（不凭空添加尾换行）。
    if let Some((_, head)) = lines.split_last_mut() {
        for line in head {
            if line.eol.is_empty() {
                line.eol.clone_from(&eol);
            }
        }
    }
    Ok((added_total, removed_total))
}

/// 已准备好写盘的文件（全部 hunk 已在内存中应用成功）。
struct PreparedFile {
    resolved: PathBuf,
    display: String,
    content: String,
    added: usize,
    removed: usize,
}

/// 读取并绑定一个目标文件，在内存中应用其全部 hunk；不写盘。
fn prepare_file(workspace: &Path, file: &FilePatch) -> Result<PreparedFile, WhError> {
    let resolved = resolve_in_workspace(workspace, &file.path)?;
    ensure_within_workspace(workspace, &resolved)?;
    let metadata = fs::metadata(&resolved).map_err(|err| {
        invalid(format!(
            "读取 {} 元数据失败：{err}（apply_patch 只修改已存在的常规文件）",
            file.path
        ))
    })?;
    if !metadata.is_file() {
        return Err(invalid(format!(
            "{} 不是常规文件：apply_patch 只处理文本文件",
            file.path
        )));
    }
    if metadata.len() > MAX_READ_BYTES {
        return Err(invalid(format!(
            "{} 为 {} 字节，超过 {MAX_READ_BYTES} 字节读取上限：拒绝整体改写",
            file.path,
            metadata.len()
        )));
    }
    let bytes =
        fs::read(&resolved).map_err(|err| invalid(format!("读取 {} 失败：{err}", file.path)))?;
    let text = String::from_utf8(bytes).map_err(|_| {
        invalid(format!(
            "{} 不是合法 UTF-8：apply_patch 仅支持 UTF-8 文本，拒绝有损改写",
            file.path
        ))
    })?;
    let mut lines = split_lines(&text);
    let (added, removed) = apply_hunks(&file.path, &mut lines, &file.hunks)?;
    Ok(PreparedFile {
        resolved,
        display: file.path.clone(),
        content: join_lines(&lines),
        added,
        removed,
    })
}

/// 把 unified diff 应用到工作区内既有文本文件（全有或全无；REC-003 增量二）。
///
/// # 限制（必须承认）
///
/// 全有或全无覆盖**应用判定**：全部文件在内存中应用成功后依次 [`fs::write`]；若写盘
/// 中途发生 IO 失败，此前的文件已经写入（跨文件原子写不在 std 能力内，错误信息显式
/// 说明这一点，不冒充原子）。v1 不新建/删除文件、不改变文件权限、不处理二进制。
pub struct ApplyPatch;

impl Tool for ApplyPatch {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: APPLY_PATCH_TOOL,
            description: "Apply a unified diff to existing workspace text files; all-or-nothing, exact context match",
            parameters: vec![ToolParameter {
                name: "patch",
                kind: ParamType::String,
                required: true,
                description: "完整 unified diff（--- a/<path> / +++ b/<path> / @@ hunk；多文件多 hunk）",
            }],
            side_effect_scope: SideEffectScope::WorkspaceWrite,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let patch = arguments
            .get("patch")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("参数 patch 必须为字符串"))?;
        let files = parse_patch(patch)?;
        // 全有或全无：先在内存中应用全部文件，任一失败即返回，不写盘。
        let mut prepared: Vec<PreparedFile> = Vec::with_capacity(files.len());
        for file in &files {
            prepared.push(prepare_file(workspace, file)?);
        }
        for file in &prepared {
            fs::write(&file.resolved, &file.content).map_err(|err| {
                invalid(format!(
                    "写入 {} 失败：{err}（此前文件可能已写入，本次不是跨文件原子提交）",
                    file.display
                ))
            })?;
        }
        let list = prepared
            .iter()
            .map(|file| format!("{} (+{} -{})", file.display, file.added, file.removed))
            .collect::<Vec<String>>()
            .join(", ");
        Ok(bound_output(format!(
            "applied {} file(s): {list}",
            prepared.len()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use whcode_domain::ErrorCode;

    /// 唯一临时工作区（真实文件系统；路径不含 `..`，防临时目录遍历注入）。
    fn workspace(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("whcode-patch-{tag}-{}-{seq}", std::process::id()));
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = PathBuf::from(dir_checked);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).expect("建夹具目录");
        dir
    }

    fn run(dir: &Path, patch: &str) -> Result<ToolOutput, WhError> {
        ApplyPatch.execute(dir, &serde_json::json!({ "patch": patch }))
    }

    #[test]
    fn applies_single_file_single_hunk() {
        let ws = workspace("single");
        fs::write(ws.join("src/a.txt"), "alpha\nbeta\ngamma\n").expect("写夹具");
        let output = run(
            &ws,
            "--- a/src/a.txt\n+++ b/src/a.txt\n@@ -1,3 +1,3 @@\n alpha\n-beta\n+BETA\n gamma\n",
        )
        .expect("应用");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读回"),
            "alpha\nBETA\ngamma\n"
        );
        assert_eq!(output.content, "applied 1 file(s): src/a.txt (+1 -1)");
        assert!(!output.truncated);
        assert_eq!(output.value, None, "写工具沿用纯文本输出");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn applies_multiple_files_and_hunks_with_stats() {
        let ws = workspace("multi");
        fs::write(ws.join("src/a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n").expect("写 a");
        fs::write(ws.join("src/b.txt"), "x\ny\nz\n").expect("写 b");
        let output = run(
            &ws,
            concat!(
                "--- a/src/a.txt\n+++ b/src/a.txt\n",
                "@@ -1,2 +1,2 @@\n 1\n-2\n+TWO\n",
                "@@ -7,2 +7,3 @@\n 7\n 8\n+9\n",
                "--- a/src/b.txt\n+++ b/src/b.txt\n",
                "@@ -2,1 +2,1 @@\n-y\n+Y\n",
            ),
        )
        .expect("应用");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读 a"),
            "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("src/b.txt")).expect("读 b"),
            "x\nY\nz\n"
        );
        assert_eq!(
            output.content,
            "applied 2 file(s): src/a.txt (+2 -1), src/b.txt (+1 -1)"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    /// 全有或全无：第二个文件上下文不匹配时，第一个文件也不得落盘。
    #[test]
    fn context_mismatch_rejects_without_writing_any_file() {
        let ws = workspace("allornone");
        fs::write(ws.join("src/a.txt"), "keep\n").expect("写 a");
        fs::write(ws.join("src/b.txt"), "beta\n").expect("写 b");
        let err = run(
            &ws,
            concat!(
                "--- a/src/a.txt\n+++ b/src/a.txt\n",
                "@@ -1,1 +1,1 @@\n-keep\n+KEEP\n",
                "--- a/src/b.txt\n+++ b/src/b.txt\n",
                "@@ -1,1 +1,1 @@\n-missing\n+MISSING\n",
            ),
        )
        .expect_err("上下文不匹配必须整体拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("上下文不匹配"), "{err}");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读 a"),
            "keep\n",
            "失败时第一个文件不得写入"
        );
        assert_eq!(
            fs::read_to_string(ws.join("src/b.txt")).expect("读 b"),
            "beta\n"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn declared_line_counts_must_match_body() {
        let err =
            parse_patch("--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n one\n").expect_err("行数不足必须失败");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");

        let err = parse_patch("--- a/x\n+++ b/x\n@@ -1,1 +1,1 @@\n-a\n+b\n+c\n")
            .expect_err("行数超出必须失败");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
    }

    #[test]
    fn rejects_path_escape_and_absolute_paths() {
        for patch in [
            "--- a/../x\n+++ b/../x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/src/../../x\n+++ b/src/../../x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- /etc/passwd\n+++ b/x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/C:/Windows/x\n+++ b/C:/Windows/x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
        ] {
            let err = parse_patch(patch).expect_err(patch);
            assert_eq!(err.code, ErrorCode::ParseError, "{patch}：{err}");
        }
        // 工作区绑定层再拦一次（纵深防御：绝对路径与 .. 逃逸）。
        let ws = workspace("escape");
        let err = run(
            &ws,
            "--- a/../outside.txt\n+++ b/../outside.txt\n@@ -1,1 +1,1 @@\n-a\n+b\n",
        )
        .expect_err("逃逸必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn rejects_dev_null_file_headers() {
        for patch in [
            "--- /dev/null\n+++ b/x\n@@ -0,0 +1,1 @@\n+a\n",
            "--- a/x\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-a\n",
        ] {
            let err = parse_patch(patch).expect_err(patch);
            assert_eq!(err.code, ErrorCode::ParseError, "{patch}：{err}");
            assert!(err.message.contains("/dev/null"), "{err}");
        }
    }

    #[test]
    fn rejects_non_utf8_targets_and_oversized_patches() {
        let ws = workspace("reject");
        let bytes = [0xff_u8, 0xfe, 0x00, 0x41];
        fs::write(ws.join("bin.txt"), bytes).expect("写非 UTF-8");
        let err = run(
            &ws,
            "--- a/bin.txt\n+++ b/bin.txt\n@@ -1,1 +1,1 @@\n-A\n+B\n",
        )
        .expect_err("非 UTF-8 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("UTF-8"), "{err}");
        assert_eq!(
            fs::read(ws.join("bin.txt")).expect("读回"),
            bytes,
            "拒绝时不得改写字节"
        );

        let oversized = format!(
            "--- a/bin.txt\n+++ b/bin.txt\n@@ -1,1 +1,1 @@\n{}",
            " ".repeat(MAX_PATCH_BYTES)
        );
        let err = run(&ws, &oversized).expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("上限"), "{err}");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn preserves_crlf_line_endings_including_added_lines() {
        let ws = workspace("crlf");
        fs::write(ws.join("crlf.txt"), "one\r\ntwo\r\nthree\r\n").expect("写 CRLF");
        run(
            &ws,
            "--- a/crlf.txt\n+++ b/crlf.txt\n@@ -1,3 +1,4 @@\n one\n-two\n+TWO\n+extra\n three\n",
        )
        .expect("应用");
        assert_eq!(
            fs::read_to_string(ws.join("crlf.txt")).expect("读回"),
            "one\r\nTWO\r\nextra\r\nthree\r\n"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    /// 允许 hunk 前文已有改动造成行号漂移（±MAX_HUNK_DRIFT 内成功，超出即拒绝）。
    #[test]
    fn locates_hunks_with_drift_up_to_limit() {
        let ws = workspace("drift");
        fs::write(ws.join("src/a.txt"), "x\ny\nz\na\nb\nc\n").expect("写漂移夹具");
        run(
            &ws,
            "--- a/src/a.txt\n+++ b/src/a.txt\n@@ -2,1 +2,1 @@\n-b\n+B\n",
        )
        .expect("漂移 3 行内应命中");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读回"),
            "x\ny\nz\na\nB\nc\n"
        );

        let mut lines: Vec<String> = (0..MAX_HUNK_DRIFT + 20).map(|i| format!("p{i}")).collect();
        lines.push("a".to_string());
        lines.push("b".to_string());
        lines.push("c".to_string());
        let original = format!("{}\n", lines.join("\n"));
        fs::write(ws.join("src/b.txt"), &original).expect("写超限夹具");
        let err = run(
            &ws,
            "--- a/src/b.txt\n+++ b/src/b.txt\n@@ -2,1 +2,1 @@\n-b\n+B\n",
        )
        .expect_err("超出漂移半径必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("上下文不匹配"), "{err}");
        assert_eq!(
            fs::read_to_string(ws.join("src/b.txt")).expect("读回"),
            original,
            "拒绝时不得写入"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn rejects_empty_patch_and_patch_without_hunks() {
        for patch in ["", "   \n\t\n"] {
            let err = parse_patch(patch).expect_err("空 patch 必须拒绝");
            assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        }
        let err = parse_patch("--- a/x\n+++ b/x\n").expect_err("无 hunk 的文件段必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        assert!(err.message.contains("没有任何 hunk"), "{err}");
    }

    #[test]
    fn parse_patch_supports_default_lengths_and_section_headings() {
        let files = parse_patch("--- a/x.rs\n+++ b/x.rs\n@@ -2 +2 @@ fn main()\n-old\n+new\n")
            .expect("解析");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "x.rs");
        let hunk = &files[0].hunks[0];
        assert_eq!(
            (hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len),
            (2, 1, 2, 1)
        );
        assert_eq!(
            hunk.lines,
            vec![
                HunkLine {
                    kind: HunkLineKind::Removed,
                    text: "old".to_string()
                },
                HunkLine {
                    kind: HunkLineKind::Added,
                    text: "new".to_string()
                },
            ]
        );
    }

    #[test]
    fn parse_patch_accepts_and_ignores_no_newline_marker() {
        let files = parse_patch(
            "--- a/x\n+++ b/x\n@@ -1,1 +1,1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n",
        )
        .expect("标记可接受");
        assert_eq!(files[0].hunks[0].lines.len(), 2);
        assert_eq!(files[0].hunks[0].lines[1].text, "new");
    }

    /// 反斜杠分隔（Windows 手写补丁）与前缀判定同口径：统一为 `/` 后再绑定。
    #[test]
    fn parse_patch_normalizes_backslash_separators() {
        let files =
            parse_patch("--- a\\src\\x.rs\n+++ b\\src\\x.rs\n@@ -1 +1 @@\n-a\n+b\n").expect("解析");
        assert_eq!(files[0].path, "src/x.rs");
    }

    #[test]
    fn parse_patch_rejects_unknown_body_lines_and_bad_headers() {
        let err = parse_patch("--- a/x\n+++ b/x\n@@ -1,1 +1,1 @@\n-old\n?bad\n")
            .expect_err("未知行首必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        assert!(err.message.contains("无法识别"), "{err}");

        let err = parse_patch("--- a/x\n+++ b/x\n@@ -0,2 +1,2 @@\n-a\n+b\n")
            .expect_err("长度非零时起始行号 0 必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");

        let err = parse_patch("--- a/x\n+++ b/x\n@@ -1.1 +1.1 @@\n-a\n+b\n")
            .expect_err("非整数行号必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
    }

    #[test]
    fn parse_patch_rejects_path_prefix_and_pair_mismatch() {
        for patch in [
            "--- x\n+++ b/x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/x\n+++ x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/x\n+++ b/y\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/\n+++ b/\n@@ -1,1 +1,1 @@\n-a\n+b\n",
        ] {
            let err = parse_patch(patch).expect_err(patch);
            assert_eq!(err.code, ErrorCode::ParseError, "{patch}：{err}");
        }
    }

    #[test]
    fn parse_patch_rejects_duplicate_file_sections() {
        let err = parse_patch(concat!(
            "--- a/x\n+++ b/x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/x\n+++ b/x\n@@ -1,1 +1,1 @@\n-a\n+b\n",
        ))
        .expect_err("同一文件重复出现必须拒绝");
        assert_eq!(err.code, ErrorCode::ParseError, "{err}");
        assert!(err.message.contains("出现多次"), "{err}");
    }

    /// 纯插入（旧行数 0）按声明位置落点；doc 内说明的语义有测试兜底。
    #[test]
    fn applies_pure_insertion_hunk() {
        let ws = workspace("insert");
        fs::write(ws.join("src/a.txt"), "a\nb\n").expect("写夹具");
        run(
            &ws,
            "--- a/src/a.txt\n+++ b/src/a.txt\n@@ -1,0 +2,1 @@\n+x\n",
        )
        .expect("插入");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读回"),
            "a\nx\nb\n"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    /// 原文件末行无换行符：其后追加内容必须补终止符，不能把两行粘成一行。
    #[test]
    fn appends_after_last_line_without_newline() {
        let ws = workspace("nonewline");
        fs::write(ws.join("src/a.txt"), "a\nb").expect("写无尾换行夹具");
        run(
            &ws,
            "--- a/src/a.txt\n+++ b/src/a.txt\n@@ -2,1 +2,2 @@\n b\n+c\n",
        )
        .expect("追加");
        assert_eq!(
            fs::read_to_string(ws.join("src/a.txt")).expect("读回"),
            "a\nb\nc\n"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    /// 目标文件不存在：v1 不新建文件，必须显式失败且不产生新文件。
    #[test]
    fn rejects_missing_target_file() {
        let ws = workspace("missing");
        let err = run(
            &ws,
            "--- a/src/new.txt\n+++ b/src/new.txt\n@@ -0,0 +1,1 @@\n+x\n",
        )
        .expect_err("不存在必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState, "{err}");
        assert!(!ws.join("src/new.txt").exists(), "拒绝时不得创建文件");
        let _ = fs::remove_dir_all(&ws);
    }
}
