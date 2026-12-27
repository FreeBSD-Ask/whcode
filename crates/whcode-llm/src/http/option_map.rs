//! 受限 CEL 选项地图（T469／FR-839；对齐 4.2.0 上游 `packages/model-option-map`）。
//!
//! 上游把思考档位值经**受限 CEL 子集**编译为 JSON 对象补丁（如 `reasoningLevel →
//! {"enable_thinking": true}`），再按序合并进请求体。本模块逐条复刻其词法／文法／求值
//! 语义（无成员访问、无函数调用、无第三方求值器；表达式是声明式数据，不是代码执行面）。
//!
//! 安全口径：无 `unsafe`、无网络、无文件系统；表达式长度有界；字面量必须是 JSON 安全的
//! 数字／字符串／布尔／null；对象键必须字符串字面量且去重；结果必须是 JSON 对象。
//!
//! 失败语义：编译期错误（词法／文法／非对象结果）返回 [`WhError`]；求值期错误（类型不符、
//! 非 JSON 安全结果）同样返回错误——不静默降级为“无补丁”。

use serde_json::{Map, Value};
use whcode_domain::WhError;

/// 表达式源码长度上限（声明式数据；防无界膨胀）。
pub const MAX_MAP_SOURCE_CHARS: usize = 512;

/// 档位取值长度上限（与 profile 的档位取值上限同口径）。
pub const MAX_LEVEL_VALUE_CHARS: usize = 32;

/// 词法／文法／求值错误统一转译（带字符偏移，便于定位声明问题）。
fn map_error(message: impl Into<String>, offset: usize) -> WhError {
    WhError::invalid_state(format!(
        "思考档位选项地图（偏移 {offset}）：{}",
        message.into()
    ))
}

/// 已编译的档位地图（创建一次，按档位值求值）。
#[derive(Debug, Clone)]
pub struct ReasoningLevelMap {
    expr: Expr,
}

impl ReasoningLevelMap {
    /// 编译表达式源码（`reasoningLevel` 是唯一输入变量）。
    ///
    /// # Errors
    ///
    /// 超长、词法／文法错误，或顶层结果不是 JSON 对象时返回 [`WhError`]。
    pub fn compile(source: &str) -> Result<Self, WhError> {
        let source = source.trim();
        if source.is_empty() {
            return Err(map_error("表达式为空", 0));
        }
        if source.chars().count() > MAX_MAP_SOURCE_CHARS {
            return Err(map_error(
                format!("表达式超过 {MAX_MAP_SOURCE_CHARS} 字符；请简化档位映射"),
                0,
            ));
        }
        let tokens = tokenize(source)?;
        let mut parser = Parser { tokens, pos: 0 };
        let expr = parser.parse_conditional()?;
        parser.expect_eof()?;
        Ok(Self { expr })
    }

    /// 按档位取值求值补丁对象（请求体合并用）。
    ///
    /// # Errors
    ///
    /// 档位值非法，或求值结果不是 JSON 对象时返回 [`WhError`]。
    pub fn evaluate(&self, level: &str) -> Result<Map<String, Value>, WhError> {
        let value = evaluate(&self.expr, level, 0)?;
        match value {
            Value::Object(object) => Ok(object),
            other => Err(map_error(
                format!("档位地图结果必须是 JSON 对象，实际为 {}", json_kind(&other)),
                0,
            )),
        }
    }
}

/// 把地图补丁按 RFC 7396（JSON Merge Patch）合并进请求体（T469／FR-839）。
///
/// 语义与上游一致：对象逐键递归合并，`null` 删除同路径字段，数组与其他非对象值
/// 整体替换。递归是必要的——Gemini 的档位形状位于
/// `generationConfig.thinkingConfig.thinkingLevel`，顶层覆盖会把同一对象里的
/// `maxOutputTokens` 一并冲掉。
pub fn merge_into_body(body: &mut Value, patch: Map<String, Value>) {
    merge_patch(body, &Value::Object(patch));
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(patch_object) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Some(target_object) = target.as_object_mut() else {
        return;
    };
    for (key, patch_value) in patch_object {
        if patch_value.is_null() {
            target_object.remove(key);
            continue;
        }
        if patch_value.is_object() {
            let entry = target_object.entry(key.clone()).or_insert(Value::Null);
            merge_patch(entry, patch_value);
        } else {
            target_object.insert(key.clone(), patch_value.clone());
        }
    }
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "布尔",
        Value::Number(_) => "数字",
        Value::String(_) => "字符串",
        Value::Array(_) => "数组",
        Value::Object(_) => "对象",
    }
}

/// JSON 安全的数字：有限；整数部分须在 i64 安全范围内（与上游同口径）。
fn is_json_safe_number(value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    if value.fract().abs() < f64::EPSILON {
        value.abs() < 9_007_199_254_740_992.0
    } else {
        true
    }
}

// ---------------------------------------------------------------- 词法

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(f64),
    Op(&'static str),
    Punct(char),
    Eof,
}

impl Tok {
    fn display(&self) -> String {
        match self {
            Tok::Ident(value) => value.clone(),
            Tok::Str(value) => format!("\"{value}\""),
            Tok::Num(value) => value.to_string(),
            Tok::Op(value) => (*value).to_string(),
            Tok::Punct(value) => value.to_string(),
            Tok::Eof => String::new(),
        }
    }
}

const DOUBLE_OPERATORS: [&str; 4] = ["&&", "||", "==", "!="];
const SINGLE_OPERATORS: [char; 6] = ['+', '-', '*', '/', '%', '!'];
const PUNCTUATION: [char; 10] = ['{', '}', '[', ']', '(', ')', ',', ':', '?', '.'];

fn tokenize(source: &str) -> Result<Vec<Tok>, WhError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if character.is_whitespace() {
            index += 1;
            continue;
        }
        if character == '\'' || character == '"' {
            let (token, end) = read_string(&chars, index, character)?;
            tokens.push(token);
            index = end;
            continue;
        }
        if character.is_ascii_digit() {
            let (token, end) = read_number(&chars, index)?;
            tokens.push(token);
            index = end;
            continue;
        }
        if character.is_ascii_alphabetic() || character == '_' {
            let mut end = index + 1;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            tokens.push(Tok::Ident(chars[index..end].iter().collect()));
            index = end;
            continue;
        }
        if index + 1 < chars.len() {
            let pair: String = chars[index..index + 2].iter().collect();
            if DOUBLE_OPERATORS.contains(&pair.as_str()) {
                tokens.push(Tok::Op(match pair.as_str() {
                    "&&" => "&&",
                    "||" => "||",
                    "==" => "==",
                    "!=" => "!=",
                    _ => unreachable!("DOUBLE_OPERATORS 与 match 分支必须同步"),
                }));
                index += 2;
                continue;
            }
        }
        if SINGLE_OPERATORS.contains(&character) {
            let operator: &'static str = match character {
                '+' => "+",
                '-' => "-",
                '*' => "*",
                '/' => "/",
                '%' => "%",
                _ => "!",
            };
            tokens.push(Tok::Op(operator));
            index += 1;
            continue;
        }
        if PUNCTUATION.contains(&character) {
            tokens.push(Tok::Punct(character));
            index += 1;
            continue;
        }
        return Err(map_error(format!("不支持的字符 {}", character), index));
    }
    tokens.push(Tok::Eof);
    Ok(tokens)
}

fn read_string(chars: &[char], start: usize, quote: char) -> Result<(Tok, usize), WhError> {
    let mut value = String::new();
    let mut cursor = start + 1;
    while cursor < chars.len() {
        let character = chars[cursor];
        if character == quote {
            return Ok((Tok::Str(value), cursor + 1));
        }
        if character == '\n' || character == '\r' {
            return Err(map_error("字符串字面量未闭合", start));
        }
        if character != '\\' {
            value.push(character);
            cursor += 1;
            continue;
        }
        let escape_offset = cursor;
        cursor += 1;
        let Some(escaped) = chars.get(cursor).copied() else {
            return Err(map_error("字符串转义未闭合", escape_offset));
        };
        match escaped {
            '\'' => value.push('\''),
            '"' => value.push('"'),
            '\\' => value.push('\\'),
            'b' => value.push('\u{0008}'),
            'f' => value.push('\u{000C}'),
            'n' => value.push('\n'),
            'r' => value.push('\r'),
            't' => value.push('\t'),
            'u' => {
                let digits: String = chars
                    .get(cursor + 1..cursor + 5)
                    .unwrap_or(&[])
                    .iter()
                    .collect();
                let Some(code) = u32::from_str_radix(&digits, 16).ok() else {
                    return Err(map_error("非法的 Unicode 转义", escape_offset));
                };
                let Some(symbol) = char::from_u32(code) else {
                    return Err(map_error("非法的 Unicode 码位", escape_offset));
                };
                value.push(symbol);
                cursor += 4;
            }
            other => {
                return Err(map_error(
                    format!("不支持的字符串转义 \\{other}"),
                    escape_offset,
                ));
            }
        }
        cursor += 1;
    }
    Err(map_error("字符串字面量未闭合", start))
}

fn read_number(chars: &[char], start: usize) -> Result<(Tok, usize), WhError> {
    let mut end = start;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    if end < chars.len()
        && chars[end] == '.'
        && chars.get(end + 1).is_some_and(|next| next.is_ascii_digit())
    {
        end += 1;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
    }
    if end < chars.len() && (chars[end] == 'e' || chars[end] == 'E') {
        let mut cursor = end + 1;
        if cursor < chars.len() && (chars[cursor] == '+' || chars[cursor] == '-') {
            cursor += 1;
        }
        if cursor > start && chars.get(cursor).is_some_and(|next| next.is_ascii_digit()) {
            end = cursor;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
        }
    }
    let text: String = chars[start..end].iter().collect();
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok((Tok::Num(value), end)),
        _ => Err(map_error("非法的数字字面量", start)),
    }
}

// ---------------------------------------------------------------- 文法

#[derive(Debug, Clone)]
enum Expr {
    Lit(Value),
    Input,
    Array(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
}

const VARIABLE: &str = "reasoningLevel";

struct Parser {
    tokens: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.tokens
            .get(self.pos)
            .unwrap_or(self.tokens.last().expect("至少含 EOF"))
    }

    fn bump(&mut self) -> Tok {
        let token = self.peek().clone();
        if !matches!(token, Tok::Eof) {
            self.pos += 1;
        }
        token
    }

    fn parse_conditional(&mut self) -> Result<Expr, WhError> {
        let condition = self.parse_binary(0)?;
        if matches!(self.peek(), Tok::Punct('?')) {
            self.bump();
            let when_true = self.parse_conditional()?;
            self.expect(Tok::Punct(':'))?;
            let when_false = self.parse_conditional()?;
            Ok(Expr::Conditional(
                Box::new(condition),
                Box::new(when_true),
                Box::new(when_false),
            ))
        } else {
            Ok(condition)
        }
    }

    /// 优先级爬升：`|| < && < 相等 < 关系 < 加减 < 乘除取模 < 一元 < 基本`。
    fn parse_binary(&mut self, level: u8) -> Result<Expr, WhError> {
        if level == 0 {
            return self
                .parse_binary(1)
                .and_then(|left| self.binary_tail(left, level, &["||"]));
        }
        if level == 1 {
            return self
                .parse_binary(2)
                .and_then(|left| self.binary_tail(left, level, &["&&"]));
        }
        if level == 2 {
            return self
                .parse_binary(3)
                .and_then(|left| self.binary_tail(left, level, &["==", "!="]));
        }
        if level == 3 {
            return self
                .parse_binary(4)
                .and_then(|left| self.binary_tail(left, level, &["<", "<=", ">", ">="]));
        }
        if level == 4 {
            return self
                .parse_binary(5)
                .and_then(|left| self.binary_tail(left, level, &["+", "-"]));
        }
        if level == 5 {
            return self
                .parse_binary(6)
                .and_then(|left| self.binary_tail(left, level, &["*", "/", "%"]));
        }
        self.parse_unary()
    }

    fn binary_tail(
        &mut self,
        mut left: Expr,
        level: u8,
        operators: &[&str],
    ) -> Result<Expr, WhError> {
        loop {
            let operator = match self.peek() {
                Tok::Op(value) if operators.contains(value) => *value,
                _ => return Ok(left),
            };
            self.bump();
            let right = self.parse_binary(level + 1)?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
    }

    fn parse_unary(&mut self) -> Result<Expr, WhError> {
        match self.peek() {
            Tok::Op(value) if *value == "!" || *value == "-" || *value == "+" => {
                let operator = self.bump();
                let operand = self.parse_unary()?;
                let operator = match operator {
                    Tok::Op(value) => value,
                    _ => unreachable!("peek 已限定为 Op，bump 必须返回 Op"),
                };
                Ok(Expr::Unary(operator, Box::new(operand)))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, WhError> {
        match self.bump() {
            Tok::Num(value) => {
                if is_json_safe_number(value) {
                    Ok(Expr::Lit(Value::from(value)))
                } else {
                    Err(map_error("数字字面量不是 JSON 安全的", self.pos))
                }
            }
            Tok::Str(value) => Ok(Expr::Lit(Value::String(value))),
            Tok::Ident(value) => {
                if matches!(self.peek(), Tok::Punct('(')) {
                    return Err(map_error("不支持函数调用", self.pos));
                }
                if value == VARIABLE {
                    Ok(Expr::Input)
                } else if value == "true" {
                    Ok(Expr::Lit(Value::Bool(true)))
                } else if value == "false" {
                    Ok(Expr::Lit(Value::Bool(false)))
                } else if value == "null" {
                    Ok(Expr::Lit(Value::Null))
                } else {
                    Err(map_error(format!("未知标识符 {value}"), self.pos))
                }
            }
            Tok::Punct('(') => {
                let expr = self.parse_conditional()?;
                self.expect(Tok::Punct(')'))?;
                Ok(expr)
            }
            Tok::Punct('[') => self.parse_array(),
            Tok::Punct('{') => self.parse_object(),
            other => Err(map_error(
                format!("意外的记号 {}", other.display()),
                self.pos,
            )),
        }
    }

    fn parse_array(&mut self) -> Result<Expr, WhError> {
        let mut elements = Vec::new();
        if !matches!(self.peek(), Tok::Punct(']')) {
            loop {
                elements.push(self.parse_conditional()?);
                if matches!(self.peek(), Tok::Punct(',')) {
                    self.bump();
                    continue;
                }
                break;
            }
        }
        self.expect(Tok::Punct(']'))?;
        Ok(Expr::Array(elements))
    }

    fn parse_object(&mut self) -> Result<Expr, WhError> {
        let mut entries = Vec::new();
        let mut keys = Vec::new();
        if !matches!(self.peek(), Tok::Punct('}')) {
            loop {
                let key = match self.bump() {
                    Tok::Str(value) => value,
                    other => {
                        return Err(map_error(
                            format!("对象键必须是字符串字面量，实际为 {}", other.display()),
                            self.pos,
                        ));
                    }
                };
                self.expect(Tok::Punct(':'))?;
                if keys.contains(&key) {
                    return Err(map_error(format!("对象键重复 \"{key}\""), self.pos));
                }
                keys.push(key.clone());
                let value = self.parse_conditional()?;
                entries.push((key, value));
                if matches!(self.peek(), Tok::Punct(',')) {
                    self.bump();
                    continue;
                }
                break;
            }
        }
        self.expect(Tok::Punct('}'))?;
        Ok(Expr::Object(entries))
    }

    fn expect(&mut self, expected: Tok) -> Result<(), WhError> {
        let matches = match (&expected, self.peek()) {
            (Tok::Punct(a), Tok::Punct(b)) => a == b,
            (Tok::Eof, Tok::Eof) => true,
            _ => false,
        };
        if matches {
            self.bump();
            Ok(())
        } else {
            Err(map_error(
                format!("缺少记号 {}", expected.display()),
                self.pos,
            ))
        }
    }

    fn expect_eof(&self) -> Result<(), WhError> {
        match self.peek() {
            Tok::Eof => Ok(()),
            Tok::Punct('.') => Err(map_error("不支持成员访问", self.pos)),
            other => Err(map_error(
                format!("意外的记号 {}", other.display()),
                self.pos,
            )),
        }
    }
}

// ---------------------------------------------------------------- 求值

fn evaluate(expr: &Expr, level: &str, offset: usize) -> Result<Value, WhError> {
    match expr {
        Expr::Lit(value) => Ok(value.clone()),
        Expr::Input => Ok(Value::String(level.to_string())),
        Expr::Array(elements) => {
            let mut out = Vec::with_capacity(elements.len());
            for element in elements {
                out.push(evaluate(element, level, offset)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Object(entries) => {
            let mut object = Map::new();
            for (key, value) in entries {
                object.insert(key.clone(), evaluate(value, level, offset)?);
            }
            Ok(Value::Object(object))
        }
        Expr::Unary(operator, operand) => {
            let value = evaluate(operand, level, offset)?;
            match *operator {
                "!" => require_boolean(&value, offset).map(|flag| Value::Bool(!flag)),
                "+" => require_number(&value, offset).map(Value::from),
                "-" => require_number(&value, offset).map(|number| Value::from(-number)),
                _ => Err(map_error(format!("不支持的一元运算符 {operator}"), offset)),
            }
        }
        Expr::Binary(operator, left, right) => {
            let left_value = evaluate(left, level, offset)?;
            match *operator {
                "&&" => {
                    let left_flag = require_boolean(&left_value, offset)?;
                    if !left_flag {
                        return Ok(Value::Bool(false));
                    }
                    Ok(Value::Bool(require_boolean(
                        &evaluate(right, level, offset)?,
                        offset,
                    )?))
                }
                "||" => {
                    let left_flag = require_boolean(&left_value, offset)?;
                    if left_flag {
                        return Ok(Value::Bool(true));
                    }
                    Ok(Value::Bool(require_boolean(
                        &evaluate(right, level, offset)?,
                        offset,
                    )?))
                }
                _ => {
                    let right_value = evaluate(right, level, offset)?;
                    evaluate_binary(operator, left_value, right_value, offset)
                }
            }
        }
        Expr::Conditional(condition, when_true, when_false) => {
            let flag = require_boolean(&evaluate(condition, level, offset)?, offset)?;
            if flag {
                evaluate(when_true, level, offset)
            } else {
                evaluate(when_false, level, offset)
            }
        }
    }
}

fn evaluate_binary(
    operator: &str,
    left: Value,
    right: Value,
    offset: usize,
) -> Result<Value, WhError> {
    match operator {
        "==" => Ok(Value::Bool(left == right)),
        "!=" => Ok(Value::Bool(left != right)),
        "+" => match (&left, &right) {
            (Value::String(a), Value::String(b)) => Ok(Value::String(format!("{a}{b}"))),
            _ => Ok(Value::from(
                require_number(&left, offset)? + require_number(&right, offset)?,
            )),
        },
        "-" | "*" | "/" | "%" => {
            let a = require_number(&left, offset)?;
            let b = require_number(&right, offset)?;
            let result = match operator {
                "-" => a - b,
                "*" => a * b,
                "/" => a / b,
                "%" => a % b,
                _ => unreachable!("operator 已由外层 match 限定为算术运算符"),
            };
            if is_json_safe_number(result) {
                Ok(Value::from(result))
            } else {
                Err(map_error("数字结果不是 JSON 安全的", offset))
            }
        }
        "<" | "<=" | ">" | ">=" => compare(&left, &right, operator, offset).map(Value::Bool),
        other => Err(map_error(format!("不支持的运算符 {other}"), offset)),
    }
}

fn compare(left: &Value, right: &Value, operator: &str, offset: usize) -> Result<bool, WhError> {
    let ordering = match (left, right) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            _ => None,
        },
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => None,
    };
    let Some(ordering) = ordering else {
        return Err(map_error("比较运算需要同为数字或同为字符串", offset));
    };
    Ok(match operator {
        "<" => ordering.is_lt(),
        "<=" => ordering.is_le(),
        ">" => ordering.is_gt(),
        _ => ordering.is_ge(),
    })
}

fn require_boolean(value: &Value, offset: usize) -> Result<bool, WhError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        _ => Err(map_error("需要布尔操作数", offset)),
    }
}

fn require_number(value: &Value, offset: usize) -> Result<f64, WhError> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| map_error("数字不可解析", offset)),
        _ => Err(map_error("需要数字操作数", offset)),
    }
}

// ---------------------------------------------------------------- 测试

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn evaluate_source(source: &str, level: &str) -> Result<Value, WhError> {
        ReasoningLevelMap::compile(source).and_then(|map| map.evaluate(level).map(Value::Object))
    }

    #[test]
    fn qwen_shape_toggle_per_level() {
        // 上游用例：Qwen 用直接 enable_thinking 布尔开关。
        let map =
            ReasoningLevelMap::compile("{ \"enable_thinking\": reasoningLevel == \"enabled\" }")
                .expect("编译");
        assert_eq!(
            map.evaluate("enabled").unwrap().get("enable_thinking"),
            Some(&json!(true))
        );
        assert_eq!(
            map.evaluate("disabled").unwrap().get("enable_thinking"),
            Some(&json!(false))
        );
        assert!(map.evaluate("nonsense").is_ok(), "未知档位按表达式求值");
    }

    #[test]
    fn kimi_shape_thinking_type_per_level() {
        // 上游用例：Kimi 用 thinking.type 枚举。
        let map = ReasoningLevelMap::compile("{ \"thinking\": { \"type\": reasoningLevel } }")
            .expect("编译");
        assert_eq!(
            map.evaluate("enabled").unwrap().get("thinking"),
            Some(&json!({ "type": "enabled" }))
        );
    }

    #[test]
    fn conditional_and_arithmetic() {
        let value = evaluate_source(
            "{ \"budget\": reasoningLevel == \"max\" ? 8192 : (reasoningLevel == \"high\" ? 4096 : 0) }",
            "high",
        )
        .expect("求值");
        assert_eq!(value.get("budget").and_then(Value::as_f64), Some(4096.0));
        let value = evaluate_source("{ \"sum\": 2 * 3 + 1 }", "ignored").expect("求值");
        assert_eq!(value.get("sum").and_then(Value::as_f64), Some(7.0));
    }

    #[test]
    fn string_concat_and_members_access_rejected() {
        let value =
            evaluate_source("{ \"tag\": \"level-\" + reasoningLevel }", "high").expect("求值");
        assert_eq!(value.get("tag"), Some(&json!("level-high")));
        let err = ReasoningLevelMap::compile("reasoningLevel.foo").expect_err("成员访问拒绝");
        assert!(err.message.contains("成员访问"), "{err}");
        let err = ReasoningLevelMap::compile("{ \"x\": foo() }").expect_err("函数调用拒绝");
        assert!(err.message.contains("函数"), "{err}");
    }

    #[test]
    fn unknown_identifier_rejected() {
        let err = ReasoningLevelMap::compile("{ \"x\": unknownVar }").expect_err("未知标识符");
        assert!(err.message.contains("未知标识符"), "{err}");
    }

    #[test]
    fn non_object_result_rejected_at_evaluate() {
        // 顶层非对象：编译期接受，求值期断言（与上游 compile 后 assertObjectResult 同口径）。
        let map = ReasoningLevelMap::compile("reasoningLevel == \"enabled\"").expect("编译");
        let err = map.evaluate("enabled").expect_err("顶层非对象求值即拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("JSON 对象"), "{err}");
        let err = ReasoningLevelMap::compile("[1, 2]")
            .expect("数组字面量可编译")
            .evaluate("high")
            .expect_err("数组求值即拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
    }

    #[test]
    fn object_key_rules_enforced() {
        let err = ReasoningLevelMap::compile("{ 1: true }").expect_err("键必须字符串");
        assert!(err.message.contains("字符串字面量"), "{err}");
        let err = ReasoningLevelMap::compile("{ \"a\": 1, \"a\": 2 }").expect_err("键重复");
        assert!(err.message.contains("重复"), "{err}");
    }

    #[test]
    fn empty_object_is_valid_patch() {
        let map = ReasoningLevelMap::compile("{ }").expect("空对象合法");
        assert!(map.evaluate("high").unwrap().is_empty());
    }

    #[test]
    fn type_errors_are_reported_not_swallowed() {
        assert!(
            evaluate_source("{ \"x\": reasoningLevel + 1 }", "high").is_err(),
            "字符串加数字"
        );
        assert!(
            evaluate_source("{ \"x\": reasoningLevel > 1 }", "high").is_err(),
            "字符串比数字"
        );
        assert!(
            evaluate_source("{ \"x\": !reasoningLevel }", "high").is_err(),
            "非布尔取反"
        );
    }

    #[test]
    fn unterminated_string_rejected() {
        let err = ReasoningLevelMap::compile("{ \"x\": 'abc }").expect_err("未闭合字符串");
        assert!(err.message.contains("未闭合"), "{err}");
    }

    #[test]
    fn source_length_bounded() {
        let source = format!("{{ \"x\": \"{}\" }}", "a".repeat(MAX_MAP_SOURCE_CHARS));
        let err = ReasoningLevelMap::compile(&source).expect_err("超长表达式拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("超过"), "{err}");
    }

    #[test]
    fn merge_into_body_overlays_top_level_keys() {
        let mut body = json!({ "model": "qwen", "messages": [] });
        ReasoningLevelMap::compile("{ \"enable_thinking\": true }")
            .unwrap()
            .evaluate("enabled")
            .map(|patch| merge_into_body(&mut body, patch))
            .expect("合并");
        assert_eq!(body["enable_thinking"], json!(true));
        assert_eq!(body["model"], json!("qwen"));
    }

    /// T469／FR-839／RFC 7396：嵌套对象逐键合并（不丢同对象的其他字段），`null`
    /// 删除同路径字段——Gemini 的 `generationConfig` 不能因档位地图被整体替换。
    #[test]
    fn merge_into_body_uses_rfc7396_deep_merge_and_null_deletion() {
        let mut body = json!({
            "generationConfig": { "maxOutputTokens": 1024, "temperature": 0.4 },
            "unused": { "keep": true, "drop": 1 },
        });
        let patch = ReasoningLevelMap::compile(
            "{ \"generationConfig\": { \"thinkingConfig\": { \"thinkingLevel\": reasoningLevel } }, \"unused\": { \"drop\": null } }",
        )
        .unwrap()
        .evaluate("high")
        .expect("求值");
        merge_into_body(&mut body, patch);
        assert_eq!(
            body["generationConfig"]["maxOutputTokens"],
            json!(1024),
            "嵌套合并不得丢掉同对象的其他字段"
        );
        assert_eq!(body["generationConfig"]["temperature"], json!(0.4));
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            json!("high")
        );
        assert_eq!(body["unused"]["keep"], json!(true), "其他键保留");
        assert!(
            body["unused"].get("drop").is_none(),
            "RFC 7396：null 删除字段"
        );
    }
}
