//! # 流帧解码（FR-206／FR-208、NFR-215）：SSE／NDJSON／JSON 数组流的有界解码
//!
//! 三种线格式统一产出 [`Frame`]，供协议层映射为 chunk 语义。所有解码器**有界**：
//! 单行/单帧超过 [`MAX_FRAME_BYTES`]、累计超过 [`MAX_RESPONSE_BYTES`] 即返回
//! `parse_error`——不静默截断、不无界累积（NFR-215）。

use std::io::{BufRead, Read};

use whcode_domain::WhError;

use crate::http::profile::FrameFormat;

/// 单帧上限（字节；一行 SSE data、一条 NDJSON 或一个数组元素）。
pub const MAX_FRAME_BYTES: usize = 1 << 20; // 1 MiB

/// 单次响应累计上限（字节；含全部帧）。
pub const MAX_RESPONSE_BYTES: usize = 64 << 20; // 64 MiB

/// 解码后的一帧：事件名（SSE 可带）与 JSON 数据。
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// SSE 事件名（`event:` 行；NDJSON/JSON 数组流为 `None`）。
    pub event_name: Option<String>,
    /// 帧数据（SSE 的多行 `data:` 以 `\n` 拼接；NDJSON/数组流为原始 JSON 文本）。
    pub data: String,
}

impl Frame {
    /// 把 data 解析为 JSON；畸形 JSON 返回 `parse_error`（FR-206／FR-208：异常流不静默）。
    ///
    /// # Errors
    ///
    /// JSON 解析失败时返回 [`whcode_domain::ErrorCode::ParseError`]。
    pub fn json(&self) -> Result<serde_json::Value, WhError> {
        serde_json::from_str(&self.data).map_err(|err| {
            WhError::parse_error(format!(
                "流帧 JSON 解析失败（前 120 字节：{:.120}）：{err}",
                self.data
            ))
        })
    }
}

/// 有界累计器（总字节上限，跨帧共享）。
#[derive(Debug, Default)]
pub struct Budget {
    consumed: usize,
}

impl Budget {
    /// 记录一段字节；超限返回 `parse_error`（FR-206／FR-208：不得截断后报告成功）。
    ///
    /// # Errors
    ///
    /// 累计超过 [`MAX_RESPONSE_BYTES`] 时返回 [`whcode_domain::ErrorCode::ParseError`]。
    pub fn charge(&mut self, bytes: usize) -> Result<(), WhError> {
        self.consumed = self.consumed.saturating_add(bytes);
        if self.consumed > MAX_RESPONSE_BYTES {
            return Err(WhError::parse_error(format!(
                "响应累计超过上限 {MAX_RESPONSE_BYTES} 字节：已截断处理，不报告成功"
            )));
        }
        Ok(())
    }

    /// 已消费字节数（诊断）。
    #[must_use]
    pub const fn consumed(&self) -> usize {
        self.consumed
    }
}

/// 从有界 reader 逐帧解码（按 [`FrameFormat`]；返回 `None` 表示流结束）。
///
/// 阻塞式逐行读取（与 [`crate::provider::Provider`] 的同步迭代器契约一致）；
/// 取消由调用方在帧间检查（下一个读取边界语义，FR-201／FR-616）。
///
/// # Errors
///
/// 行超限、累计超限或 JSON 解析失败时返回 [`whcode_domain::ErrorCode::ParseError`]；IO 错误
/// 原样传播（由错误归一化层映射）。
pub fn next_frame(
    reader: &mut dyn BufRead,
    format: FrameFormat,
    budget: &mut Budget,
) -> Result<Option<Frame>, WhError> {
    match format {
        FrameFormat::Sse => next_sse_frame(reader, budget),
        FrameFormat::Ndjson => next_ndjson_frame(reader, budget),
        FrameFormat::JsonArray => next_json_array_frame(reader, budget),
    }
}

fn bounded_line(reader: &mut dyn BufRead, budget: &mut Budget) -> Result<Option<String>, WhError> {
    let mut line = String::new();
    // 先限长再读：`read_line` 在遇到换行前会无限增长，服务端持续推流且不换行
    // 即可无界分配（2026-12-20 安全审计）。多读 1 字节用于区分“恰好到限”与“超限”。
    let mut limited = reader.take((MAX_FRAME_BYTES + 1) as u64);
    let read = limited.read_line(&mut line).map_err(|err| {
        WhError::new(
            whcode_domain::ErrorCode::IoError,
            format!("流读取失败：{err}"),
        )
    })?;
    if read == 0 {
        return Ok(None);
    }
    if line.len() > MAX_FRAME_BYTES {
        return Err(WhError::parse_error(format!(
            "单行超过上限 {MAX_FRAME_BYTES} 字节：不静默截断"
        )));
    }
    budget.charge(line.len())?;
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(Some(line))
}

/// SSE：`event:`/`data:` 字段 + 空行分帧；`data: [DONE]` 也是一帧（协议层处理）。
fn next_sse_frame(reader: &mut dyn BufRead, budget: &mut Budget) -> Result<Option<Frame>, WhError> {
    let mut event_name: Option<String> = None;
    let mut data: Vec<String> = Vec::new();
    loop {
        let Some(line) = bounded_line(reader, budget)? else {
            if event_name.is_none() && data.is_empty() {
                return Ok(None);
            }
            break;
        };
        if line.is_empty() {
            if event_name.is_some() || !data.is_empty() {
                break;
            }
            continue;
        }
        if let Some(name) = line.strip_prefix("event:") {
            event_name = Some(name.trim_start().to_string());
        } else if let Some(payload) = line.strip_prefix("data:") {
            data.push(payload.trim_prefix(' ').to_string());
        }
        // 注释行（`:...`）与其他字段（`id:`/`retry:`）按 SSE 规范忽略。
    }
    Ok(Some(Frame {
        event_name,
        data: data.join("\n"),
    }))
}

/// NDJSON：每个非空行一个 JSON 值。
fn next_ndjson_frame(
    reader: &mut dyn BufRead,
    budget: &mut Budget,
) -> Result<Option<Frame>, WhError> {
    loop {
        let Some(line) = bounded_line(reader, budget)? else {
            return Ok(None);
        };
        if line.trim().is_empty() {
            continue;
        }
        return Ok(Some(Frame {
            event_name: None,
            data: line,
        }));
    }
}

/// JSON 数组流：顶层 `[` 后逐元素解码（括号深度 + 字符串状态机）。
fn next_json_array_frame(
    reader: &mut dyn BufRead,
    budget: &mut Budget,
) -> Result<Option<Frame>, WhError> {
    // 状态机：跳过空白/逗号 → 元素（深度计数）→ 顶层 `]` 结束。
    // 按**字节**累积：JSON 结构字符都是 ASCII，多字节 UTF-8 内容原样保留，
    // 最后一次性解码（此前逐字节 `as char` 会把非 ASCII 内容二次编码成错误字符）。
    let mut element: Vec<u8> = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    loop {
        let mut byte_buf = [0u8; 1];
        let read = reader.read(&mut byte_buf).map_err(|err| {
            WhError::new(
                whcode_domain::ErrorCode::IoError,
                format!("流读取失败：{err}"),
            )
        })?;
        if read == 0 {
            if element.is_empty() {
                return Ok(None);
            }
            return Err(WhError::parse_error("JSON 数组流在元素中途结束"));
        }
        let byte = byte_buf[0];
        budget.charge(1)?;
        if element.is_empty() && depth == 0 {
            match byte {
                b' ' | b'\n' | b'\r' | b'\t' | b',' => continue,
                b']' => return Ok(None),
                b'[' => continue,
                _ => {}
            }
        }
        element.push(byte);
        // 上限对所有分支生效（含字符串内部），不因分支 `continue` 绕过。
        if element.len() > MAX_FRAME_BYTES {
            return Err(WhError::parse_error(format!(
                "单个数组元素超过上限 {MAX_FRAME_BYTES} 字节：不静默截断"
            )));
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
                if depth == 0 {
                    // 顶层字符串标量元素（不用于 LLM 流，但状态机保持正确）。
                    return finish_json_element(element);
                }
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 && byte == b'}' {
                    return finish_json_element(element);
                }
            }
            _ => {}
        }
    }
}

/// 元素字节 → 帧：必须是合法 UTF-8（否则显式解析错误，不静默替换）。
fn finish_json_element(element: Vec<u8>) -> Result<Option<Frame>, WhError> {
    let data = String::from_utf8(element)
        .map_err(|_| WhError::parse_error("JSON 数组流元素不是合法 UTF-8：拒绝解码"))?;
    Ok(Some(Frame {
        event_name: None,
        data,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn frames(format: FrameFormat, input: &str) -> Vec<Frame> {
        let mut reader = BufReader::new(input.as_bytes());
        let mut budget = Budget::default();
        let mut out = Vec::new();
        while let Some(frame) = next_frame(&mut reader, format, &mut budget).expect("解码") {
            out.push(frame);
        }
        out
    }

    #[test]
    fn sse_decodes_event_names_multiline_data_and_done() {
        let input = "event: content_block_delta\ndata: {\"a\":1}\n\ndata: {\"b\":2}\ndata: {\"c\":3}\n\ndata: [DONE]\n\n: keep-alive\n\n";
        let fs = frames(FrameFormat::Sse, input);
        assert_eq!(fs.len(), 3);
        assert_eq!(fs[0].event_name.as_deref(), Some("content_block_delta"));
        assert_eq!(fs[0].data, "{\"a\":1}");
        assert_eq!(fs[1].data, "{\"b\":2}\n{\"c\":3}", "多行 data 以 \\n 拼接");
        assert_eq!(fs[2].data, "[DONE]");
        assert_eq!(
            fs[0].json().expect("SSE data 必须是合法 JSON"),
            serde_json::json!({ "a": 1 }),
            "帧 JSON 必须与原始 data 等值"
        );
    }

    #[test]
    fn ndjson_skips_blank_lines() {
        let input = "{\"a\":1}\n\n{\"b\":2}\n";
        let fs = frames(FrameFormat::Ndjson, input);
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[1].data, "{\"b\":2}");
    }

    #[test]
    fn json_array_stream_decodes_elements_incrementally() {
        let input = "[ {\"a\":1}, {\"b\":{\"c\":[2,3]}}, \"str\" ]";
        let fs = frames(FrameFormat::JsonArray, input);
        assert_eq!(fs.len(), 3);
        assert_eq!(fs[0].data, "{\"a\":1}");
        assert_eq!(
            fs[1].data, "{\"b\":{\"c\":[2,3]}}",
            "嵌套括号与字符串中的括号不混淆"
        );
        assert_eq!(fs[2].data, "\"str\"");
    }

    /// 多字节 UTF-8 内容按字节累积、整体解码：不得被逐字节 `as char` 破坏。
    #[test]
    fn json_array_stream_preserves_multibyte_utf8() {
        let input = "[\"防火墙 🔥\", {\"标题\":\"中文\"}]";
        let fs = frames(FrameFormat::JsonArray, input);
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[0].data, "\"防火墙 🔥\"");
        assert_eq!(fs[1].data, "{\"标题\":\"中文\"}");
    }

    /// 字符串元素同样受单元素上限约束（此前字符串分支可绕过）。
    #[test]
    fn json_array_string_element_is_bounded() {
        let long = format!("[\"{}\"]", "x".repeat(MAX_FRAME_BYTES + 1));
        let mut reader = BufReader::new(long.as_bytes());
        let mut budget = Budget::default();
        let err = next_json_array_frame(&mut reader, &mut budget).expect_err("超长必须失败");
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
    }

    /// 无换行的有限长流：`read_line` 若无上限会一直读；这里证明读取在到达上限
    /// 附近即停止（2026-12-20 安全审计）。
    struct NoNewline {
        remaining: usize,
        produced: usize,
    }

    impl Read for NoNewline {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(self.remaining);
            buf[..n].fill(b'x');
            self.remaining -= n;
            self.produced += n;
            Ok(n)
        }
    }

    #[test]
    fn bounded_line_stops_reading_at_limit() {
        let mut source = NoNewline {
            remaining: MAX_FRAME_BYTES * 4,
            produced: 0,
        };
        let err = {
            let mut reader = BufReader::new(&mut source);
            let mut budget = Budget::default();
            bounded_line(&mut reader, &mut budget).expect_err("无换行超长行必须失败")
        };
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);
        // 上限＋一次底层缓冲的预读（BufReader 默认 8 KiB）：仍然有界，不随流长度增长。
        assert!(
            source.produced <= MAX_FRAME_BYTES + 8192,
            "读取必须在帧上限附近停止：已读 {} 字节",
            source.produced
        );
    }

    #[test]
    fn oversized_line_and_budget_are_parse_errors() {
        let long = "x".repeat(MAX_FRAME_BYTES + 1);
        let mut reader = BufReader::new(long.as_bytes());
        let mut budget = Budget::default();
        let err = next_ndjson_frame(&mut reader, &mut budget).expect_err("超长行必须失败");
        assert_eq!(err.code, whcode_domain::ErrorCode::ParseError);

        let mut budget = Budget::default();
        let err = budget
            .charge(MAX_RESPONSE_BYTES + 1)
            .expect_err("累计超限必须失败");
        assert!(err.message.contains("不报告成功"));
    }
}
