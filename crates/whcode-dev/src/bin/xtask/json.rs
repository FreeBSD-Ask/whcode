//! 最小 JSON 解析器（xtask 专用，无第三方依赖）。
//!
//! 只覆盖仓库内清单文件实际使用的 JSON 子集：对象、数组、字符串、数字、布尔与 null。
//! 不追求 RFC 8259 全兼容（例如数字保留原文、不处理代理对），解析失败必须显式报错。

use std::collections::BTreeMap;

/// JSON 字符串转义（不含外层引号）：门禁写出的清单／报告与 Python
/// `json.dumps(ensure_ascii=False)` 同形——ASCII 之外的字符原样保留，仅转义必需字符。
#[must_use]
pub(crate) fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            control if control.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => escaped.push(other),
        }
    }
    escaped
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    #[must_use]
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(map) => map.get(key),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn as_object(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(value) => value.parse().ok(),
            _ => None,
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    index: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            index: 0,
        }
    }

    fn error(&self, message: &str) -> String {
        format!("{message}（偏移 {}）", self.index)
    }

    fn skip_whitespace(&mut self) {
        while self.index < self.bytes.len()
            && matches!(self.bytes[self.index], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.index += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.index).copied()
    }

    fn consume(&mut self, expected: u8) -> Result<(), String> {
        if self.peek() == Some(expected) {
            self.index += 1;
            Ok(())
        } else {
            Err(self.error(&format!("期望字节 {}", expected as char)))
        }
    }

    fn parse_value(&mut self) -> Result<Json, String> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Json::String),
            Some(b't') => {
                self.expect_literal("true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.expect_literal("false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.expect_literal("null")?;
                Ok(Json::Null)
            }
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.parse_number(),
            Some(_) => Err(self.error("非法 JSON 值")),
            None => Err(self.error("JSON 意外结束")),
        }
    }

    fn expect_literal(&mut self, literal: &str) -> Result<(), String> {
        if self.text[self.index..].starts_with(literal) {
            self.index += literal.len();
            Ok(())
        } else {
            Err(self.error(&format!("期望 {literal}")))
        }
    }

    fn parse_object(&mut self) -> Result<Json, String> {
        self.consume(b'{')?;
        let mut map = BTreeMap::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.index += 1;
            return Ok(Json::Object(map));
        }
        loop {
            self.skip_whitespace();
            let key = self.parse_string()?;
            self.skip_whitespace();
            self.consume(b':')?;
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.index += 1;
                }
                Some(b'}') => {
                    self.index += 1;
                    return Ok(Json::Object(map));
                }
                _ => return Err(self.error("对象缺少 , 或 }")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<Json, String> {
        self.consume(b'[')?;
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.index += 1;
            return Ok(Json::Array(values));
        }
        loop {
            values.push(self.parse_value()?);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.index += 1;
                }
                Some(b']') => {
                    self.index += 1;
                    return Ok(Json::Array(values));
                }
                _ => return Err(self.error("数组缺少 , 或 ]")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.consume(b'"')?;
        let mut output = String::new();
        while self.index < self.bytes.len() {
            let character = self.text[self.index..]
                .chars()
                .next()
                .ok_or_else(|| self.error("字符串意外结束"))?;
            self.index += character.len_utf8();
            match character {
                '"' => return Ok(output),
                '\\' => {
                    let escape = self
                        .text
                        .get(self.index..)
                        .and_then(|rest| rest.chars().next())
                        .ok_or_else(|| self.error("转义意外结束"))?;
                    self.index += escape.len_utf8();
                    match escape {
                        '"' => output.push('"'),
                        '\\' => output.push('\\'),
                        '/' => output.push('/'),
                        'b' => output.push('\u{0008}'),
                        'f' => output.push('\u{000c}'),
                        'n' => output.push('\n'),
                        'r' => output.push('\r'),
                        't' => output.push('\t'),
                        'u' => {
                            let hex = self
                                .text
                                .get(self.index..self.index + 4)
                                .ok_or_else(|| self.error("\\u 缺 4 位十六进制"))?;
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| self.error("\\u 十六进制非法"))?;
                            let decoded =
                                char::from_u32(code).ok_or_else(|| self.error("\\u 码点非法"))?;
                            output.push(decoded);
                            self.index += 4;
                        }
                        other => return Err(self.error(&format!("未知转义 {other}"))),
                    }
                }
                other => output.push(other),
            }
        }
        Err(self.error("字符串未闭合"))
    }

    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.index;
        if self.peek() == Some(b'-') {
            self.index += 1;
        }
        while let Some(byte) = self.peek() {
            if byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-') {
                self.index += 1;
            } else {
                break;
            }
        }
        if start == self.index {
            return Err(self.error("数字为空"));
        }
        Ok(Json::Number(self.text[start..self.index].to_string()))
    }
}

pub(crate) fn parse(text: &str) -> Result<Json, String> {
    let mut parser = Parser::new(text);
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.index != parser.bytes.len() {
        return Err(parser.error("JSON 尾部有多余内容"));
    }
    Ok(value)
}

/// 序列化为两空格缩进、非 ASCII 原样保留的 JSON（与 Python
/// `json.dumps(indent=2, ensure_ascii=False)` 同形；对象键按字典序输出——
/// 本解析器的 `Object` 是 `BTreeMap`，键序在往返后会归一为字典序，值不变）。
#[must_use]
pub(crate) fn to_pretty(value: &Json) -> String {
    let mut out = String::new();
    write_value(value, 0, &mut out);
    out
}

fn write_value(value: &Json, depth: usize, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(text) => out.push_str(text),
        Json::String(text) => {
            out.push('"');
            out.push_str(&escape(text));
            out.push('"');
        }
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                push_indent(out, depth + 1);
                write_value(item, depth + 1, out);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, depth);
            out.push(']');
        }
        Json::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (index, (key, item)) in map.iter().enumerate() {
                push_indent(out, depth + 1);
                out.push('"');
                out.push_str(&escape(key));
                out.push('"');
                out.push_str(": ");
                write_value(item, depth + 1, out);
                if index + 1 < map.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, depth);
            out.push('}');
        }
    }
}

fn push_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_object_and_array() {
        let value = parse(r#"{"a": {"b": [1, true, null]}, "c": "x\"y"}"#).expect("解析");
        assert_eq!(value.get("c").and_then(Json::as_str), Some("x\"y"));
        let a = value.get("a").expect("a");
        assert!(a.get("b").is_some());
    }

    #[test]
    fn rejects_trailing_garbage() {
        assert!(parse("{} x").is_err());
    }

    #[test]
    fn parses_unicode_escape() {
        let value = parse(r#""\u4e2d""#).expect("解析");
        assert_eq!(value.as_str(), Some("中"));
    }

    #[test]
    fn pretty_serializer_matches_python_indent_shape() {
        let value = parse(r#"{"b": [1, {"x": "中"}], "a": null, "c": true}"#).expect("解析");
        let text = to_pretty(&value);
        let expected = "{\n  \"a\": null,\n  \"b\": [\n    1,\n    {\n      \"x\": \"中\"\n    }\n  ],\n  \"c\": true\n}";
        assert_eq!(text, expected);
        // 空容器与非法往返不产生的键序：保证可再次解析且值不变。
        let round = parse(&text).expect("回读");
        assert_eq!(round, value);
        assert_eq!(to_pretty(&Json::Array(Vec::new())), "[]");
        assert_eq!(to_pretty(&Json::Object(BTreeMap::new())), "{}");
    }
}
