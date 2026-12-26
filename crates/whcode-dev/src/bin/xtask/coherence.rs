//! `coherence` 门禁（ADR-085／T457／FR-828）：融洽性求值器，对可判定片段逐条计算 M ⊨ γ。
//!
//! 等价目标：`.github/scripts/coherence.py`。性质：静态检查，回答“程序在当前工作区
//! 快照上能否判定该条款被满足”，不回答“条款在语义上是否被正确执行”。不可判定项登记为
//! `registered`，恒返回 unknown。判定口径（任一满足即按阶段语义处理）：
//!   - `direct:<谓词>`   —— 本模块实现的结构谓词；
//!   - `delegate:rust:<子命令>` —— 脚本已迁 Rust 并删除，直接执行既有 xtask 子命令（0 满足，非 0 反例）；
//!   - `delegate:<脚本>.py` —— 迁移期兼容形态，脚本文件必须存在再映射为子命令；
//!   - `registered:`     —— 不可判定项，返回 unknown（不计反例，不算通过）。
//!
//! 阶段语义：`pre` 任一 severity=hard 反例即退出 1，元公理（COH-M1-*）失败同样退出 1；
//! `mid`/`end` 默认只记录，`--strict` 时任一反例退出 1，`--independent` 启用反向路径。
//!
//! 依赖边界：本模块只用 std（不引入 `regex`/`toml` 第三方依赖）。TOML 取公理表与符号表的
//! 实际子集（字符串、字符串数组、整型），正则取固定谓词集合——含前瞻／后顾的 3 处（`(?<!N)`
//! 幻影 FR、`(?<![A-Za-z0-9])…(?![0-9])` 符号边界、`(?!\s*\))` 前端开库）改写为显式边界扫描，
//! 与 Python `re` 在该等窄口径下逐位等价（见各谓词注释）。
//!
//! 用法：
//!   cargo run -p whcode-dev --bin whcode-xtask -- coherence --phase pre
//!   cargo run -p whcode-dev --bin whcode-xtask -- coherence --phase mid --independent
//!   cargo run -p whcode-dev --bin whcode-xtask -- coherence --phase end --strict
//!   cargo run -p whcode-dev --bin whcode-xtask -- coherence --ledger-check
//!   cargo run -p whcode-dev --bin whcode-xtask -- coherence --selftest

use std::path::{Path, PathBuf};
use std::process::Command;

use super::json;
use crate::ledger::SpecContext;

/// 与 Python 版同源的固定路径锚点（相对仓库根）。公理与符号表跨规格共用。
const AXIOMS_PATH: &str = "specs/001-whcode-harness/coherence/axioms.toml";
const SYMBOLS_PATH: &str = "specs/001-whcode-harness/coherence/symbols.toml";
const REPORT_DIR: &str = "artifacts/coherence";
const PROCESS_PATH: &str = "docs/guides/software-engineering-process.md";
const ADR_DIR: &str = "docs/adr";

const PHASES: [&str; 3] = ["pre", "mid", "end"];
const REQUIRED_FIELDS: [&str; 8] = [
    "id",
    "axiom",
    "statement",
    "source",
    "tier",
    "phase",
    "severity",
    "evaluator",
];
const VALID_TIERS: [&str; 3] = ["I", "III", "IV"];
const VALID_SEVERITY: [&str; 2] = ["hard", "soft"];
const META_PREFIX: &str = "COH-M1-";
const DELEGATE_TIMEOUT_SECONDS: u64 = 900;

const VAGUE: [&str; 3] = ["基本完成", "整体良好", "基本通过"];
const EVIDENCE_MARKERS: [&str; 11] = [
    "取证",
    "复核",
    "更正",
    "补正",
    "实测",
    "三证",
    "通过",
    "证据",
    "审查",
    "断言",
    "已取得",
];
const BEHAVIOR_TOKENS: [&str; 10] = [
    "实测",
    "p95",
    "p99",
    "RSS",
    "线程",
    "句柄",
    "CPU",
    "吞吐",
    "冒烟",
    "端到端",
];
const BUDGET_TOKENS: [&str; 11] = [
    "≤", "预算", "p95", "p99", "RSS", "线程", "句柄", "CPU", "DPI", "缩放", "吞吐",
];
const NEGATIVE_CHECK_TOKENS: [&str; 2] = ["未启用", "不启用"];
const NEGATIVE_FR_TOKENS: [&str; 9] = [
    "禁止",
    "不得",
    "无任意",
    "默认不",
    "不提供",
    "不创建",
    "不引入",
    "只有",
    "显式降级",
];

const ADR_REVIEW_MIN: u32 = 62;
const MEANS_MIN_TASK: usize = 360;

// ---------------- 基础类型 ----------------

/// 单条公理条目（对应 axioms.toml 的 `[[axiom]]`）。
#[derive(Debug, Clone)]
struct Axiom {
    id: String,
    axiom: String,
    statement: String,
    source: String,
    tier: String,
    phase: Vec<String>,
    severity: String,
    evaluator: String,
    args: Vec<String>,
}

/// 一条求值结果（对应 Python 的 `Result` 数据类，改名避免与 `std::result::Result` 冲突）。
#[derive(Debug, Clone)]
struct EvalResult {
    id: String,
    axiom: String,
    tier: String,
    severity: String,
    status: Status,
    detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Satisfied,
    Counterexample,
    Unknown,
    Skipped,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Satisfied => "satisfied",
            Status::Counterexample => "counterexample",
            Status::Unknown => "unknown",
            Status::Skipped => "skipped",
        }
    }
}

/// 最小 JSON 值构造（保持字段插入顺序，对应 Python `dict`），用于写出报告。
#[derive(Clone)]
enum J {
    Str(String),
    Num(i64),
    Bool(bool),
    Null,
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn render(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out
    }

    fn get(&self, key: &str) -> Option<&J> {
        if let J::Obj(fields) = self {
            fields
                .iter()
                .find(|(k, _)| k.as_str() == key)
                .map(|(_, v)| v)
        } else {
            None
        }
    }

    fn write(&self, out: &mut String, indent: usize) {
        match self {
            J::Str(value) => out.push_str(&format!("\"{}\"", json::escape(value))),
            J::Num(value) => out.push_str(&value.to_string()),
            J::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            J::Null => out.push_str("null"),
            J::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (index, item) in items.iter().enumerate() {
                    push_indent(out, indent + 1);
                    item.write(out, indent + 1);
                    if index + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push(']');
            }
            J::Obj(fields) => {
                if fields.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (index, (key, value)) in fields.iter().enumerate() {
                    push_indent(out, indent + 1);
                    out.push_str(&format!("\"{}\": ", json::escape(key)));
                    value.write(out, indent + 1);
                    if index + 1 < fields.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push('}');
            }
        }
    }
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

/// 一次求值的只读快照。所有解析结果缓存，保证同一快照内自洽。
struct Context<'a> {
    root: &'a Path,
    /// 当前规格目录（spec／tasks／checklist／反例台账由此拼接）。
    spec_dir: PathBuf,
    phase: String,
    cache: std::collections::HashMap<PathBuf, String>,
    counterexamples: Vec<EvalResult>,
    /// delegate 结果缓存：`(脚本, 参数元组) → (满足, detail)`。
    delegates: std::collections::HashMap<(String, Vec<String>), (bool, String)>,
}

impl<'a> Context<'a> {
    fn new(root: &'a Path, phase: &str, spec_dir: &Path) -> Self {
        Self {
            root,
            phase: phase.to_string(),
            spec_dir: spec_dir.to_path_buf(),
            cache: std::collections::HashMap::new(),
            counterexamples: Vec::new(),
            delegates: std::collections::HashMap::new(),
        }
    }

    fn text(&mut self, path: &Path) -> String {
        if let Some(value) = self.cache.get(path) {
            return value.clone();
        }
        let value = std::fs::read_to_string(path).unwrap_or_default();
        self.cache.insert(path.to_path_buf(), value.clone());
        value
    }

    fn root_text(&self, relative: &str) -> String {
        std::fs::read_to_string(self.root.join(relative)).unwrap_or_default()
    }

    fn root_path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn spec(&mut self) -> String {
        let path = self.spec_dir.join("spec.md");
        self.text(&path)
    }

    /// 当前规格 `ledger.toml` 声明的承接 FR 子集（`fr_scope`）；未声明时为 `None`，
    /// 语义是“承接来源规格的全部 FR”，与 001 行为一致。
    fn fr_scope(&mut self) -> Option<std::collections::BTreeSet<String>> {
        let rules = crate::ledger::read_rules(&self.spec_dir).ok()?;
        rules.fr_scope.map(|ids| {
            ids.into_iter()
                .collect::<std::collections::BTreeSet<String>>()
        })
    }

    /// FR 全集所在的 `spec.md`（z.A.001 复盘 CE-005）。
    ///
    /// 当前规格目录的 `ledger.toml` 声明了 `fr_source` 时，读该规格目录的 `spec.md`
    /// （004 复用 001 的 FR 编号）；否则读本规格目录，与 001 行为一致。只用于判定
    /// “FR 全集”的谓词（幻影 FR、FR 闭合、FR→ADR、implies_fr、正极性、反向计数）。
    /// 规则解析失败即回退本目录：此处是只读判定，宁可按旧口径判也不 panic。
    fn fr_spec(&mut self) -> String {
        let fr_source = match crate::ledger::read_rules(&self.spec_dir) {
            Ok(rules) => rules.fr_source,
            Err(_) => None,
        };
        match fr_source {
            Some(source) => {
                let path = self.root.join("specs").join(&source).join("spec.md");
                if path.is_file() {
                    return self.text(&path);
                }
                self.spec()
            }
            None => self.spec(),
        }
    }

    fn tasks(&mut self) -> String {
        let path = self.spec_dir.join("tasks.md");
        self.text(&path)
    }

    fn checklist(&mut self) -> String {
        let path = self.spec_dir.join("checklist.md");
        self.text(&path)
    }

    fn counterexamples_path(&self) -> PathBuf {
        self.spec_dir.join("coherence").join("counterexamples.md")
    }
}

// ---------------- 最小 TOML 解析（仅取本门禁所需子集） ----------------
//
// 支持：顶层键值、`[[table]]` 数组表、字符串（含基本转义）、字符串数组、整型。
// 足够解析 axioms.toml（`[[axiom]]`）与 symbols.toml（`[[rule]]`／`[[guard]]`）。
// 不支持内联表、多行字符串、日期——本两文件未使用，缺失即报错而非静默。

// 本解析器同时供 ui_matrix 登记表使用（ADR-131）：类型与入口对 crate 内可见。
#[derive(Debug, Clone)]
pub(crate) enum TomlValue {
    Str(String),
    /// 整型值：门禁只需确认语法合法；登记表会读取 schema_version。
    Int(i64),
    Array(Vec<TomlValue>),
}

impl TomlValue {
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            TomlValue::Str(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn as_array(&self) -> Option<&[TomlValue]> {
        match self {
            TomlValue::Array(values) => Some(values),
            _ => None,
        }
    }
}

/// 一个 `[[table]]` 块（键值映射）。
pub(crate) type Table = std::collections::BTreeMap<String, TomlValue>;

/// 解析结果：顶层标量键 + 命名数组表（`[[name]]` 顺序保留）。
pub(crate) struct TomlDoc {
    pub(crate) scalars: std::collections::BTreeMap<String, TomlValue>,
    pub(crate) tables: std::collections::BTreeMap<String, Vec<Table>>,
}

pub(crate) struct TomlParser {
    lines: Vec<String>,
    index: usize,
}

impl TomlParser {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            lines: text.lines().map(str::to_string).collect(),
            index: 0,
        }
    }

    /// 跳过空行与注释行；返回下一条内容行，None 到文件尾。
    fn next_content(&mut self) -> Option<String> {
        while self.index < self.lines.len() {
            let line = self.lines[self.index].trim();
            self.index += 1;
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            return Some(line.to_string());
        }
        None
    }

    pub(crate) fn parse(mut self) -> Result<TomlDoc, String> {
        let mut doc = TomlDoc {
            scalars: std::collections::BTreeMap::new(),
            tables: std::collections::BTreeMap::new(),
        };
        let mut current: Option<(String, Table)> = None;
        while let Some(line) = self.next_content() {
            if let Some(rest) = line.strip_prefix("[[") {
                let name = rest
                    .strip_suffix("]]")
                    .ok_or_else(|| format!("数组表头缺少 ]] 右括号：{line}"))?;
                if let Some((key, table)) = current.take() {
                    doc.tables.entry(key).or_default().push(table);
                }
                current = Some((name.trim().to_string(), Table::new()));
            } else if let Some((key, value)) = split_key_value(&line)? {
                if let Some((_, table)) = current.as_mut() {
                    table.insert(key, parse_value(value)?);
                } else {
                    doc.scalars.insert(key, parse_value(value)?);
                }
            } else {
                return Err(format!("无法解析的行：{line}"));
            }
        }
        if let Some((key, table)) = current.take() {
            doc.tables.entry(key).or_default().push(table);
        }
        Ok(doc)
    }
}

/// 切分 `key = value`；值可能是字符串、数组或整型。
fn split_key_value(line: &str) -> Result<Option<(String, &str)>, String> {
    let bytes = line.as_bytes();
    let mut in_string = false;
    let mut quote = b'"';
    for (i, &byte) in bytes.iter().enumerate() {
        if in_string {
            if byte == b'\\' {
                continue; // 转义的下一个字符在字符串内跳过
            }
            if byte == quote {
                in_string = false;
            }
        } else if byte == b'"' || byte == b'\x27' {
            in_string = true;
            quote = byte;
        } else if byte == b'=' {
            let key = line[..i].trim().trim_matches('"').to_string();
            let value = line[i + 1..].trim();
            return Ok(Some((key, value)));
        }
    }
    Ok(None)
}

fn parse_value(raw: &str) -> Result<TomlValue, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("空值".to_string());
    }
    if raw.starts_with('"') {
        return Ok(TomlValue::Str(parse_basic_string(raw)?));
    }
    if raw.starts_with('\'') {
        let inner = raw
            .strip_prefix('\'')
            .and_then(|v| v.strip_suffix('\''))
            .ok_or_else(|| "字面量字符串未闭合".to_string())?;
        return Ok(TomlValue::Str(inner.to_string()));
    }
    if raw.starts_with('[') {
        return parse_array(raw);
    }
    if let Ok(value) = raw.parse::<i64>() {
        return Ok(TomlValue::Int(value));
    }
    Err(format!("不支持的 TOML 值：{raw}"))
}

fn parse_basic_string(raw: &str) -> Result<String, String> {
    if raw.as_bytes().first() != Some(&b'"') {
        return Err("字符串不以引号开头".to_string());
    }
    let mut output = String::new();
    let mut chars = raw[1..].chars().peekable();
    let mut closed = false;
    while let Some(character) = chars.next() {
        if character == '\\' {
            let escape = chars.next().ok_or_else(|| "转义未结束".to_string())?;
            match escape {
                'n' => output.push('\n'),
                't' => output.push('\t'),
                'r' => output.push('\r'),
                '"' => output.push('"'),
                '\\' => output.push('\\'),
                'b' => output.push('\u{0008}'),
                'f' => output.push('\u{000C}'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                    let code =
                        u32::from_str_radix(&hex, 16).map_err(|_| "\\u 转义非法".to_string())?;
                    output.push(char::from_u32(code).ok_or("\\u 码点非法")?);
                }
                other => return Err(format!("未知转义 \\{other}")),
            }
        } else if character == '"' {
            closed = true;
            break;
        } else {
            output.push(character);
        }
    }
    if !closed {
        return Err("字符串未闭合".to_string());
    }
    Ok(output)
}

fn parse_array(raw: &str) -> Result<TomlValue, String> {
    let inner = raw
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| "数组未闭合".to_string())?;
    let mut values = Vec::new();
    for part in split_array_elements(inner) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        values.push(parse_value(part)?);
    }
    Ok(TomlValue::Array(values))
}

/// 切分数组元素（按顶层逗号，尊重字符串引号）。
fn split_array_elements(inner: &str) -> Vec<String> {
    let mut elements = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut quote = '"';
    for character in inner.chars() {
        if in_string {
            current.push(character);
            if character == quote {
                in_string = false;
            }
        } else if character == '"' || character == '\'' {
            in_string = true;
            quote = character;
            current.push(character);
        } else if character == ',' {
            elements.push(std::mem::take(&mut current));
        } else {
            current.push(character);
        }
    }
    if !current.trim().is_empty() {
        elements.push(current);
    }
    elements
}

// ---------------- 注册表加载 ----------------

fn load_axioms(root: &Path) -> Result<Vec<Axiom>, String> {
    let text = std::fs::read_to_string(root.join(AXIOMS_PATH))
        .map_err(|err| format!("读取 {AXIOMS_PATH} 失败：{err}"))?;
    let doc = TomlParser::new(&text).parse()?;
    let tables = doc
        .tables
        .get("axiom")
        .ok_or_else(|| "axioms.toml 无 [[axiom]] 表".to_string())?;
    let mut axioms = Vec::new();
    for table in tables {
        let get_str = |key: &str| -> String {
            table
                .get(key)
                .and_then(TomlValue::as_str)
                .unwrap_or_default()
                .to_string()
        };
        axioms.push(Axiom {
            id: get_str("id"),
            axiom: get_str("axiom"),
            statement: get_str("statement"),
            source: get_str("source"),
            tier: get_str("tier"),
            phase: string_array(table, "phase"),
            severity: get_str("severity"),
            evaluator: get_str("evaluator"),
            args: string_array(table, "args"),
        });
    }
    Ok(axioms)
}

fn string_array(table: &Table, key: &str) -> Vec<String> {
    table
        .get(key)
        .and_then(TomlValue::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// ---------------- 通用解析 ----------------

/// FR 引用计数：展开区间与 `/`、全角 `／` 并列写法（对应 `fr_hits`）。
///
/// 三种写法都要展开：`FR-725—729`、`FR-606／203`，以及二者混合的
/// `FR-725—729／743／757`。中文正文按仓库文风要求使用全角标点，只认 ASCII `/`
/// 会让全角并列的后项从未被识别（2026-12-23 实测，CE-005）。
fn fr_hits(text: &str) -> std::collections::BTreeMap<String, u32> {
    let mut hits: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for line in text.lines() {
        for (ident, count) in scan_fr_line(line) {
            *hits.entry(ident).or_insert(0) += count;
        }
    }
    hits
}

/// 逐段扫描一行里的 FR 引用，返回 `(编号, 命中次数)`。
///
/// 单趟状态机：遇到 `FR-NNN` 取主编号；其后若跟 `—/–/~/-` 连接的第二个三位数，
/// 按区间展开（跨度 ≤ 100，与既有上限一致）；再往后若跟 `／`／`/` 连接的三位数，
/// 逐个作为独立编号。区间右端之后的并列（`FR-725—729／743`）同样计入。
fn scan_fr_line(line: &str) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((index, _)) = chars.next() {
        if !line[index..].starts_with("FR-") {
            continue;
        }
        let Some(first) = digits3_at(line, index + 3) else {
            continue;
        };
        let mut cursor = index + 6;
        // 区间连接符（可带空白）。
        let mut look = cursor;
        while line[look..].starts_with(char::is_whitespace) {
            look += line[look..].chars().next().map_or(1, char::len_utf8);
        }
        let dash_len = match line[look..].chars().next() {
            Some('\u{2014}' | '\u{2013}' | '~' | '-') => {
                line[look..].chars().next().map_or(0, char::len_utf8)
            }
            _ => 0,
        };
        let mut expanded_to = None;
        if dash_len > 0 {
            let mut after = look + dash_len;
            while line[after..].starts_with(char::is_whitespace) {
                after += line[after..].chars().next().map_or(1, char::len_utf8);
            }
            let digits_at = if line[after..].starts_with("FR-") {
                after + 3
            } else {
                after
            };
            if let Some(second) = digits3_at(line, digits_at)
                && second >= first
                && second - first <= 100
            {
                for value in first..=second {
                    push_hit(&mut out, value);
                }
                expanded_to = Some(digits_at + 3);
                cursor = digits_at + 3;
            }
        }
        if expanded_to.is_none() {
            push_hit(&mut out, first);
        }
        // 并列段：`／NNN`／`/NNN` 可连续出现（含区间之后的并列）。
        let mut tail = cursor;
        loop {
            let is_ascii = line[tail..].starts_with('/');
            let is_fullwidth = line[tail..].starts_with('\u{FF0F}');
            if !(is_ascii || is_fullwidth) {
                break;
            }
            let width = if is_ascii { 1 } else { '\u{FF0F}'.len_utf8() };
            let start = tail + width;
            let Some(value) = digits3_at(line, start) else {
                break;
            };
            push_hit(&mut out, value);
            tail = start + 3;
        }
        // 跳过已消费的片段，避免把区间右端或并列编号重复识别成新的 `FR-` 起点。
        while let Some((next, _)) = chars.peek() {
            if *next <= tail {
                chars.next();
            } else {
                break;
            }
        }
    }
    out
}

fn push_hit(out: &mut Vec<(String, u32)>, value: u32) {
    out.push((format!("{value:03}"), 1));
}

fn digits3_at(line: &str, start: usize) -> Option<u32> {
    let slice = line.get(start..start + 3)?;
    if !slice.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    slice.parse().ok()
}

/// 任务块：编号、是否勾选、块正文（到下一个任务头或二级标题）。
struct TaskBlock {
    id: String,
    checked: bool,
    block: String,
}

fn task_blocks(tasks: &str) -> Vec<TaskBlock> {
    let heads: Vec<(usize, char, String)> = tasks
        .match_indices("- [")
        .filter_map(|(index, _)| {
            let rest = &tasks[index + 3..];
            let mut chars = rest.chars();
            let mark = chars.next()?;
            if mark != 'x' && mark != ' ' {
                return None;
            }
            let after = &rest[mark.len_utf8()..];
            let after = after.strip_prefix("] ")?;
            // 头形如 “T123 ...”
            let t_digits: String = after
                .chars()
                .skip(1)
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if after.starts_with('T') && t_digits.len() == 3 {
                Some((index, mark, t_digits))
            } else {
                None
            }
        })
        .collect();
    let mut blocks = Vec::new();
    for (index, (pos, mark, id)) in heads.iter().enumerate() {
        let start = *pos;
        let mut end = if index + 1 < heads.len() {
            heads[index + 1].0
        } else {
            tasks.len()
        };
        // 下一个二级标题也算块边界
        if let Some(rel) = tasks[start..end].find("\n## ") {
            end = start + rel;
        }
        blocks.push(TaskBlock {
            id: id.clone(),
            checked: *mark == 'x',
            block: tasks[start..end].to_string(),
        });
    }
    blocks
}

/// Check 块：编号、是否勾选、块正文。
struct CheckBlock {
    number: u32,
    checked: bool,
    block: String,
}

/// 解析 `- [x] Check NNN:` 头，返回编号；勾选态由调用方另行给出。
fn parse_check_head(after_mark: &str) -> Option<u32> {
    let after = after_mark.strip_prefix("] Check ")?;
    let number_str: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    let number: u32 = number_str.parse().ok()?;
    // 头后必须是冒号（对应 CHECK_HEAD 的 `Check (\d+):`）。
    after[number_str.len()..].strip_prefix(':')?;
    Some(number)
}

fn check_blocks(checklist: &str) -> Vec<CheckBlock> {
    // 先定位每个 Check 头的字节偏移与编号。
    let mut heads: Vec<(usize, bool, u32)> = Vec::new();
    let mut offset = 0usize;
    for line in checklist.lines() {
        if let Some(rest) = line.strip_prefix("- [")
            && let Some(mark) = rest.chars().next()
            && (mark == 'x' || mark == ' ')
        {
            let after = &rest[mark.len_utf8()..];
            if let Some(number) = parse_check_head(after) {
                heads.push((offset, mark == 'x', number));
            }
        }
        offset += line.len() + 1; // +1：'\n'
    }
    let mut blocks = Vec::new();
    for (index, (start, checked, number)) in heads.iter().enumerate() {
        let mut end = if index + 1 < heads.len() {
            heads[index + 1].0
        } else {
            checklist.len()
        };
        // 下一个二级标题或 `---` 分隔也算块边界
        if let Some(rel) = checklist[*start..end].find("\n## ") {
            end = (*start + rel).min(end);
        }
        if let Some(rel) = checklist[*start..end].find("\n---") {
            end = (*start + rel).min(end);
        }
        blocks.push(CheckBlock {
            number: *number,
            checked: *checked,
            block: checklist[*start..end].to_string(),
        });
    }
    blocks
}

/// 手段路径 token（行内代码中的仓库相对路径）。
fn means_tokens(block: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for raw in inline_code(block) {
        let value = raw.trim();
        if !is_means_token(value) {
            continue;
        }
        if value
            .chars()
            .any(|c| matches!(c, '*' | '{' | '}' | '<' | '>' | '\u{2026}'))
        {
            continue;
        }
        tokens.push(value.trim_end_matches('/').to_string());
    }
    tokens
}

/// 行内代码 `code`（非贪婪，对应 INLINE_CODE）。
fn inline_code(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'`'
            && let Some(close) = text[index + 1..].find('`')
        {
            out.push(text[index + 1..index + 1 + close].to_string());
            index = index + 1 + close + 1;
            continue;
        }
        index += 1;
    }
    out
}

/// 是否形如仓库相对手段路径（对应 MEANS_TOKEN）。
fn is_means_token(value: &str) -> bool {
    let prefixes = [".github/scripts/", "crates/", "docs/", "specs/", "tests/"];
    prefixes.iter().any(|prefix| value.starts_with(prefix))
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
}

/// ADR 文件映射：编号 → 路径。
fn adr_files(root: &Path) -> std::collections::BTreeMap<u32, PathBuf> {
    let mut mapping = std::collections::BTreeMap::new();
    let dir = root.join(ADR_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return mapping;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(number) = parse_adr_filename(name) {
            mapping.insert(number, path);
        }
    }
    mapping
}

/// 解析 `ADR-123-slug.md` → 123。
fn parse_adr_filename(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("ADR-")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let after = &rest[digits.len()..];
    if !after.starts_with('-') && !after.starts_with('.') {
        return None;
    }
    digits.parse::<u32>().ok()
}

// ---------------- 直接谓词：组 1（元公理表／锚点／台账／Check 卫生） ----------------

/// 公理表字段合规与 tier／evaluator 型别相容（COH-M1-01）。
fn pred_meta_axiom_table(ctx: &mut Context, axioms: &[Axiom]) -> (bool, String) {
    let _ = ctx;
    let mut failures: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for entry in axioms {
        let ident = if entry.id.is_empty() {
            "<无 id>".to_string()
        } else {
            entry.id.clone()
        };
        let missing: Vec<&str> = REQUIRED_FIELDS
            .iter()
            .filter(|name| match **name {
                "id" => entry.id.is_empty(),
                "axiom" => entry.axiom.is_empty(),
                "statement" => entry.statement.is_empty(),
                "source" => entry.source.is_empty(),
                "tier" => entry.tier.is_empty(),
                "phase" => entry.phase.is_empty(),
                "severity" => entry.severity.is_empty(),
                "evaluator" => entry.evaluator.is_empty(),
                _ => false,
            })
            .copied()
            .collect();
        if !missing.is_empty() {
            failures.push(format!("{ident} 缺字段 {}", missing.join("/")));
            continue;
        }
        if seen.contains(&ident) {
            failures.push(format!("{ident} 编号重复"));
        }
        seen.insert(ident.clone());
        if !VALID_TIERS.contains(&entry.tier.as_str()) {
            failures.push(format!("{ident} tier 非法：{}", entry.tier));
        }
        if !VALID_SEVERITY.contains(&entry.severity.as_str()) {
            failures.push(format!("{ident} severity 非法：{}", entry.severity));
        }
        let phases_valid = !entry.phase.is_empty()
            && entry
                .phase
                .iter()
                .all(|item| PHASES.contains(&item.as_str()));
        if !phases_valid {
            failures.push(format!("{ident} phase 非法：{:?}", entry.phase));
        }
        if entry.tier == "IV" && !entry.evaluator.starts_with("registered:") {
            failures.push(format!("{ident} tier IV 必须是 registered 求值"));
        }
        if entry.tier == "I" && entry.evaluator.starts_with("registered:") {
            failures.push(format!("{ident} tier I 不得只登记为 registered"));
        }
        if !entry.evaluator.starts_with("direct:")
            && !entry.evaluator.starts_with("delegate:")
            && !entry.evaluator.starts_with("registered:")
        {
            failures.push(format!("{ident} evaluator 型别未知：{}", entry.evaluator));
        }
    }
    if failures.is_empty() {
        (true, format!("{} 条条目字段合规", axioms.len()))
    } else {
        (false, failures.join("；"))
    }
}

/// 每条公理 source 锚点逐字可定位（COH-M1-02）。
fn pred_meta_anchors(ctx: &mut Context, axioms: &[Axiom]) -> (bool, String) {
    let _ = ctx;
    let mut failures: Vec<String> = Vec::new();
    for entry in axioms {
        let source = entry.source.clone();
        let ident = entry.id.clone();
        if !source.contains(" :: ") {
            failures.push(format!("{ident} source 缺锚点分隔符"));
            continue;
        }
        let (name, needle) = source.split_once(" :: ").unwrap();
        let path = ctx.root_path(name.trim());
        if !path.is_file() {
            failures.push(format!("{ident} 源文件不存在：{}", name.trim()));
            continue;
        }
        let body = ctx.text(&path);
        if !body.contains(needle.trim()) {
            failures.push(format!("{ident} 锚点未命中：{}", needle.trim()));
        }
    }
    if failures.is_empty() {
        (true, format!("{} 条锚点可定位", axioms.len()))
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 解析反例台账文本为条目列表（每条为有序字段映射）。
fn parse_ledger(text: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut entries: Vec<std::collections::BTreeMap<String, String>> = Vec::new();
    let mut current: Option<std::collections::BTreeMap<String, String>> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("- id：")
            .or_else(|| trimmed.strip_prefix("- id:"))
        {
            if let Some(map) = current.take() {
                entries.push(map);
            }
            let mut map = std::collections::BTreeMap::new();
            map.insert("id".to_string(), rest.trim().to_string());
            current = Some(map);
            continue;
        }
        let Some(map) = current.as_mut() else {
            continue;
        };
        // 字段行形如 `  <field>：<value>`（任意缩进 + 全角/半角冒号，对应 `^\s+(field)[：:]\s*`）。
        let indent_len = line.len() - line.trim_start().len();
        if indent_len == 0 {
            continue;
        }
        let body = &line[indent_len..];
        for field in ["axiom", "evidence", "owner", "exit", "status"] {
            let prefix_full = format!("{field}：");
            let prefix_half = format!("{field}:");
            if let Some(value) = body
                .strip_prefix(&prefix_full)
                .or_else(|| body.strip_prefix(&prefix_half))
            {
                map.insert(field.to_string(), value.trim().to_string());
                break;
            }
        }
    }
    if let Some(map) = current.take() {
        entries.push(map);
    }
    entries
}

/// 台账 axiom 字段允许全编号（COH-A1-05）或组号（A1）。
fn ledger_axiom_matches(entry_axiom: &str, group: &str) -> bool {
    entry_axiom == group || entry_axiom.starts_with(&format!("COH-{group}-"))
}

/// 台账每条固定六字段齐全，closed 条目须附修复证据。
fn pred_ledger_fields(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let ledger_path = ctx.counterexamples_path();
    let text = ctx.text(&ledger_path);
    let entries = parse_ledger(&text);
    let mut failures: Vec<String> = Vec::new();
    for entry in &entries {
        let id = entry.get("id").cloned().unwrap_or_default();
        let missing: Vec<&str> = ["axiom", "evidence", "owner", "exit", "status"]
            .iter()
            .filter(|name| entry.get(**name).map(|v| v.is_empty()).unwrap_or(true))
            .copied()
            .collect();
        if !missing.is_empty() {
            failures.push(format!("{id} 缺字段 {}", missing.join("/")));
            continue;
        }
        let status = entry.get("status").cloned().unwrap_or_default();
        if status.starts_with("closed") && !status.contains("修复证据") {
            failures.push(format!("{id} closed 条目缺修复证据"));
        }
    }
    if failures.is_empty() {
        (true, format!("{} 条台账条目字段合规", entries.len()))
    } else {
        (false, failures.join("；"))
    }
}

/// 当前反例所在公理均须在台账有 open 条目（COH-M1-04，最后求值）。
fn pred_ledger_coverage(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let ledger_path = ctx.counterexamples_path();
    let text = ctx.text(&ledger_path);
    let open_axioms: std::collections::BTreeSet<String> = parse_ledger(&text)
        .iter()
        .filter(|entry| {
            entry
                .get("status")
                .map(|v| v.starts_with("open"))
                .unwrap_or(false)
        })
        .filter_map(|entry| entry.get("axiom").cloned())
        .collect();
    let mut uncovered: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for item in &ctx.counterexamples {
        let covered = open_axioms
            .iter()
            .any(|entry| ledger_axiom_matches(entry, &item.axiom));
        if !covered {
            uncovered.insert(item.axiom.clone());
        }
    }
    if uncovered.is_empty() {
        (true, "当前反例均有台账条目".to_string())
    } else {
        (
            false,
            format!(
                "未登记反例所在公理：{}",
                uncovered.iter().cloned().collect::<Vec<_>>().join("、")
            ),
        )
    }
}

/// end 阶段须存在同批次 mid 报告（COH-M1-06）。
fn pred_phase_reports(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    if ctx.phase != "end" {
        return (true, "非 end 阶段不适用".to_string());
    }
    let dir = ctx.root_path(REPORT_DIR);
    let mut count = 0usize;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("run-mid-") && name.ends_with(".json") {
                count += 1;
            }
        }
    }
    if count > 0 {
        (true, format!("mid 报告 {count} 份"))
    } else {
        (false, "缺少同批次 mid 报告".to_string())
    }
}

/// 每条 Check 含来源引用（来源：／FR-／ADR-）。
fn pred_check_sources(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut failures: Vec<String> = Vec::new();
    for block in &blocks {
        let has = block.block.contains("来源：")
            || block.block.contains("FR-")
            || block.block.contains("ADR-");
        if !has {
            failures.push(format!("Check {} 无来源引用", block.number));
        }
    }
    if failures.is_empty() {
        (true, "全部 Check 含来源引用".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 已勾选 Check 均含取证／复核标记。
fn pred_check_evidence_recorded(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut failures: Vec<String> = Vec::new();
    for block in &blocks {
        if block.checked
            && !EVIDENCE_MARKERS
                .iter()
                .any(|token| block.block.contains(token))
        {
            failures.push(format!("Check {} 已勾选但无取证／复核记录", block.number));
        }
    }
    if failures.is_empty() {
        (true, "已勾选 Check 均有取证记录".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// Check 判据无不可判定表述（基本完成／整体良好／基本通过）。
fn pred_check_decidable_wording(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut failures: Vec<String> = Vec::new();
    for block in &blocks {
        for word in VAGUE {
            if block.block.contains(word) {
                failures.push(format!("Check {} 含不可判定表述“{word}”", block.number));
            }
        }
    }
    if failures.is_empty() {
        (true, "Check 判据无不可判定表述".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

// ---------------- 直接谓词：组 2（FR 闭包／认知卡／平台卫生／手段存在） ----------------

/// 行首匹配 `- **FR-NNN**`（对应 Python `re.match(r"^- \*\*(FR-\d{3})\*\*", line)`）。
fn line_is_fr_head(line: &str) -> Option<String> {
    // 对应 `^- \*\*(FR-\d{3})\*\*`：`- **` 后接 `FR-` + 3 位数字 + `**`。
    let rest = line.strip_prefix("- **")?;
    let rest = rest.strip_prefix("FR-")?;
    let bytes = rest.as_bytes();
    if bytes.len() < 5
        || !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[2].is_ascii_digit()
    {
        return None;
    }
    if rest[3..].starts_with("**") {
        Some(format!("FR-{}", &rest[..3]))
    } else {
        None
    }
}

/// 按 `- **FR-NNN**` 头切分 spec 的 FR 段落（含头行本身，直到下一个头）。
fn fr_blocks(spec: &str) -> Vec<(String, String)> {
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut current_id: Option<String> = None;
    let mut current: Vec<String> = Vec::new();
    for line in spec.lines() {
        if let Some(id) = line_is_fr_head(line) {
            if let Some(prev) = current_id.take() {
                blocks.push((prev, current.join("\n")));
            }
            current_id = Some(id);
            current = vec![line.to_string()];
        } else if current_id.is_some() {
            current.push(line.to_string());
        }
    }
    if let Some(id) = current_id.take() {
        blocks.push((id, current.join("\n")));
    }
    blocks
}

/// spec 中的 FR 编号集合（去前缀 FR-）。
fn spec_fr_ids(spec: &str) -> std::collections::BTreeSet<String> {
    spec.lines()
        .filter_map(line_is_fr_head)
        .map(|value| value.trim_start_matches("FR-").to_string())
        .collect()
}

/// FR 均有任务与 Check 引用（COH-A1-01）。
fn pred_fr_closure(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let tasks = ctx.tasks();
    let checklist = ctx.checklist();
    let mut fr_ids: std::collections::BTreeSet<String> = spec_fr_ids(&spec);
    // 承接子集（fr_scope）：004 复用 001 编号但不承接全部 FR；按子集判定闭合，
    // 否则会产生“FR-101 缺任务”这类设计性假红（2026-12-23 用户批准）。
    if let Some(scope) = ctx.fr_scope() {
        fr_ids.retain(|ident| scope.contains(ident));
        if fr_ids.is_empty() {
            return (
                false,
                "fr_scope 与来源 spec 无交集（声明与实际不符）".to_string(),
            );
        }
    }
    let task_refs = fr_hits(&tasks);
    let check_refs = fr_hits(&checklist);
    let mut failures: Vec<String> = Vec::new();
    for ident in &fr_ids {
        if !task_refs.contains_key(ident) {
            failures.push(format!("FR-{ident} 缺任务"));
        }
    }
    for ident in &fr_ids {
        if !check_refs.contains_key(ident) {
            failures.push(format!("FR-{ident} 缺 Check"));
        }
    }
    if failures.is_empty() {
        (true, format!("{} 条 FR 均有任务与 Check", fr_ids.len()))
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// FR 段落引用的 ADR 均在档（COH-A1-03）。
fn pred_fr_adr_exists(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let mapping = adr_files(ctx.root);
    let mut failures: Vec<String> = Vec::new();
    for (ident, body) in fr_blocks(&spec) {
        let mut adrs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for matched in find_all(&body, "ADR-", 3) {
            adrs.insert(matched);
        }
        for adr in adrs {
            if let Ok(number) = adr.parse::<u32>()
                && !mapping.contains_key(&number)
            {
                failures.push(format!("{ident} 引用的 ADR-{adr} 无文件"));
            }
        }
    }
    if failures.is_empty() {
        (true, "FR 引用的 ADR 均在档".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 在 `text` 中查找 `prefix`（如 `ADR-`）后恰好 `width` 位数字的所有片段（去重返回）。
fn find_all(text: &str, prefix: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let prefix_bytes = prefix.as_bytes();
    let mut index = 0;
    while index + prefix_bytes.len() + width <= bytes.len() {
        if &bytes[index..index + prefix_bytes.len()] == prefix_bytes {
            let slice = &bytes[index + prefix_bytes.len()..index + prefix_bytes.len() + width];
            if slice.iter().all(|b| b.is_ascii_digit()) {
                let digits = std::str::from_utf8(slice).unwrap_or("").to_string();
                out.push(digits);
            }
        }
        index += 1;
    }
    out
}

/// 未勾选任务均含认知卡（COH-A1-08）。
fn pred_card_present(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let tasks = ctx.tasks();
    let mut failures: Vec<String> = Vec::new();
    for block in task_blocks(&tasks) {
        if !block.checked && !block.block.contains("任务认知卡") {
            failures.push(block.id.clone());
        }
    }
    if failures.is_empty() {
        (true, "未勾选任务均有认知卡".to_string())
    } else {
        (
            false,
            format!("未勾选任务缺认知卡：{}", failures.join("、")),
        )
    }
}

/// 平台分支只在 whcode-platform（COH-IND-02）。
fn pred_platform_cfg_single(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let mut failures: Vec<String> = Vec::new();
    let crates_dir = ctx.root_path("crates");
    if let Ok(entries) = std::fs::read_dir(&crates_dir) {
        let mut crates: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("whcode-"))
            .collect();
        crates.sort();
        for crate_name in crates {
            if crate_name == "whcode-platform" {
                continue;
            }
            let src = crates_dir.join(&crate_name).join("src");
            for path in collect_rs_files(&src) {
                let text = ctx.text(&path);
                // 用 concat! 拆开字面量：运行时值不变，但本门禁源码不包含连续针脚，
                // 避免本文件被自身扫描误报（Python 版位于 .github/scripts，天然在 crates/ 外）。
                if text.contains(concat!("target", "_os"))
                    || text.contains(concat!("CARGO", "_CFG_"))
                {
                    failures.push(
                        path.strip_prefix(ctx.root)
                            .unwrap_or(&path)
                            .display()
                            .to_string(),
                    );
                }
            }
        }
    }
    if failures.is_empty() {
        (true, "平台分支只在 whcode-platform".to_string())
    } else {
        (
            false,
            format!(
                "平台分支出现在：{}",
                failures[..failures.len().min(5)].join("、")
            ),
        )
    }
}

/// 递归收集目录下所有 `*.rs` 文件（排序，稳定顺序）。
fn collect_rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            out.extend(collect_rs_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// 前端不得自行打开磁盘数据库（COH-IND-04）。`Connection::open(...)` 后非空参即反例。
fn pred_frontend_no_store(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let mut failures: Vec<String> = Vec::new();
    for name in ["whcode-tui", "whcode-cui", "whcode-web", "whcode-ssh"] {
        let src = ctx.root_path("crates").join(name).join("src");
        for path in collect_rs_files(&src) {
            let text = ctx.text(&path);
            if frontend_opens_db(&text) {
                failures.push(
                    path.strip_prefix(ctx.root)
                        .unwrap_or(&path)
                        .display()
                        .to_string(),
                );
            }
        }
    }
    if failures.is_empty() {
        (true, "前端不自行打开数据库".to_string())
    } else {
        (
            false,
            format!(
                "前端自行打开数据库：{}",
                failures[..failures.len().min(5)].join("、")
            ),
        )
    }
}

/// 对应 `Connection::open\((?!\s*\))` ：出现 `Connection::open(` 且其后到第一个 `)` 之间有非空白。
fn frontend_opens_db(text: &str) -> bool {
    let needle = "Connection::open(";
    let mut index = 0;
    let bytes = text.as_bytes();
    while let Some(rel) = text[index..].find(needle) {
        let start = index + rel + needle.len();
        let end_rel = text[start..].find(')');
        let end = match end_rel {
            Some(pos) => start + pos,
            None => bytes.len(),
        };
        let inner = &text[start..end];
        if !inner.trim().is_empty() {
            return true;
        }
        index = end.max(start);
    }
    false
}

/// 自有 crate 无 unsafe 或内存遗忘原语（COH-H-01）。
fn pred_unsafe_absent(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let mut failures: Vec<String> = Vec::new();
    let crates_dir = ctx.root_path("crates");
    if let Ok(entries) = std::fs::read_dir(&crates_dir) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("whcode-"))
                    .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let src = path.join("src");
            for file in collect_rs_files(&src) {
                let rel = file
                    .strip_prefix(ctx.root)
                    .unwrap_or(&file)
                    .display()
                    .to_string();
                let text = ctx.text(&file);
                // 针脚用 concat! 拆分，避免本文件被自身扫描误报。
                for needle in [
                    concat!("unsafe", " {"),
                    concat!("unsafe", " fn "),
                    concat!("unsafe", " impl "),
                    concat!("mem", "::forget"),
                ] {
                    if text.contains(needle) {
                        failures.push(format!("{rel} 含 {}", needle.trim()));
                    }
                }
            }
        }
    }
    if failures.is_empty() {
        (
            true,
            concat!("自有 crate 无 unsafe／", "mem", "::forget").to_string(),
        )
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// T360 起任务引用的手段路径均存在（COH-H-03）。
fn pred_means_exist(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let tasks = ctx.tasks();
    let mut failures: Vec<String> = Vec::new();
    for block in task_blocks(&tasks) {
        if let Ok(number) = block.id[1..].parse::<usize>()
            && number < MEANS_MIN_TASK
        {
            continue;
        }
        for token in means_tokens(&block.block) {
            if !ctx.root_path(&token).exists() {
                failures.push(format!("{} 引用的 {token} 不存在", block.id));
            }
        }
    }
    if failures.is_empty() {
        (true, "T360 起任务引用的手段均存在".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 63 起 ADR 均含复审触发或失效条件（ADR-063）。
fn pred_adr_review_trigger(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let mut failures: Vec<String> = Vec::new();
    let mut items: Vec<(u32, PathBuf)> = adr_files(ctx.root).into_iter().collect();
    items.sort();
    for (number, path) in items {
        if number <= ADR_REVIEW_MIN {
            continue;
        }
        let text = ctx.text(&path);
        if !text.contains("复审") && !text.contains("失效条件") {
            failures.push(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string(),
            );
        }
    }
    if failures.is_empty() {
        (true, "63 起 ADR 均含复审触发或失效条件".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

// ---------------- 直接谓词：组 3（编号／权威层级／符号表／孤立 ADR／幻影 FR／蕴含／行尾） ----------------

/// ADR 编号从 1 连续（COH-A1-04）。
fn pred_adr_numbering(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let _ = ctx;
    let mapping = adr_files(ctx.root);
    if mapping.is_empty() {
        return (false, "docs/adr 无编号 ADR".to_string());
    }
    let mut numbers: Vec<u32> = mapping.keys().copied().collect();
    numbers.sort_unstable();
    let max = *numbers.last().unwrap();
    let missing: Vec<u32> = (1..=max)
        .filter(|value| !mapping.contains_key(value))
        .collect();
    if !missing.is_empty() {
        (
            false,
            format!("ADR 编号不连续：缺 {:?}", &missing[..missing.len().min(5)]),
        )
    } else {
        (true, format!("ADR 1—{max} 编号连续"))
    }
}

/// 权威层级四处声明一致（ADR-086）。
fn pred_authority_layers(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let _ = _axioms;
    let checks: [(&str, &[&str]); 4] = [
        (
            "docs/adr/ADR-086-rule-authority-hierarchy.md",
            &["权威层级", "公理最高"],
        ),
        (
            "AGENTS.md",
            &["权威层级", "公理最高", "入口与目录", "软件工程理论"],
        ),
        ("docs/guides/axiom-system.md", &["权威层级", "公理最高"]),
        ("docs/guides/coherence-audit.md", &["权威层级", "ADR-086"]),
    ];
    let mut failures: Vec<String> = Vec::new();
    for (name, needles) in checks {
        let path = ctx.root_path(name);
        if !path.is_file() {
            failures.push(format!("缺文件：{name}"));
            continue;
        }
        let text = ctx.text(&path);
        for needle in needles {
            if !text.contains(needle) {
                failures.push(format!("{name} 缺表述：{needle}"));
            }
        }
    }
    if failures.is_empty() {
        (true, "四处权威层级声明一致".to_string())
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 符号表规则条目（对应 symbols.toml `[[rule]]`）。
#[derive(Debug, Clone)]
struct SymbolRule {
    id: String,
    namespace: String,
    canonical_source: String,
}

/// 符号表守卫条目（对应 symbols.toml `[[guard]]`）。
#[derive(Debug, Clone)]
struct SymbolGuard {
    document: String,
    forbidden: String,
    pattern: String,
    require_all: Vec<String>,
}

/// 符号表解析结果。
struct SymbolTable {
    rules: Vec<SymbolRule>,
    guards: Vec<SymbolGuard>,
}

/// 解析 symbols.toml（复用最小 TOML 解析）。
fn parse_symbols(text: &str) -> Result<SymbolTable, String> {
    let doc = TomlParser::new(text).parse()?;
    let mut rules = Vec::new();
    for table in doc.tables.get("rule").cloned().unwrap_or_default() {
        rules.push(SymbolRule {
            id: table
                .get("id")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
            namespace: table
                .get("namespace")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
            canonical_source: table
                .get("canonical_source")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
        });
    }
    let mut guards = Vec::new();
    for table in doc.tables.get("guard").cloned().unwrap_or_default() {
        guards.push(SymbolGuard {
            document: table
                .get("document")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
            forbidden: table
                .get("forbidden")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
            pattern: table
                .get("pattern")
                .and_then(TomlValue::as_str)
                .unwrap_or("")
                .to_string(),
            require_all: string_array(&table, "require_all"),
        });
    }
    Ok(SymbolTable { rules, guards })
}

/// 边界匹配：`(?<![A-Za-z0-9])ident(?![0-9])`（re.search 语义）。
fn has_boundary_ident(text: &str, ident: &str) -> bool {
    let bytes = text.as_bytes();
    let ident_bytes = ident.as_bytes();
    let mut index = 0;
    while index + ident_bytes.len() <= bytes.len() {
        if &bytes[index..index + ident_bytes.len()] == ident_bytes {
            let before_ok = index == 0 || {
                let b = bytes[index - 1];
                !(b.is_ascii_alphanumeric())
            };
            let after = index + ident_bytes.len();
            let after_ok = after >= bytes.len() || !bytes[after].is_ascii_digit();
            if before_ok && after_ok {
                return true;
            }
        }
        index += 1;
    }
    false
}

/// 守卫正则 `**R[1-8]（|` + 反引号交替式 是否命中（对应 guard.pattern 第一种）。
fn guard_pattern_r_matches(text: &str) -> bool {
    // 形如 `**R1（`（全角左括号）。
    let bytes = text.as_bytes();
    let mut index = 0;
    while index + 4 <= bytes.len() {
        if bytes[index] == b'*'
            && bytes[index + 1] == b'*'
            && bytes[index + 2] == b'R'
            && bytes[index + 3].is_ascii_digit()
            && (b'1'..=b'8').contains(&bytes[index + 3])
        {
            // 后随全角左括号（U+FF08，UTF-8 EF BC 88）。
            if text[index + 4..].starts_with('\u{FF08}') {
                return true;
            }
        }
        index += 1;
    }
    // 反引号交替：`` `(?:FR-|)R[1-8]` ``。
    if let Some(pos) = text.find('`') {
        let mut search = pos;
        while let Some(rel) = text[search..].find('`') {
            let start = search + rel + 1;
            let end = text[start..].find('`').map(|p| start + p);
            if let Some(end) = end {
                let inner = &text[start..end];
                if guard_backtick_alt_matches(inner) {
                    return true;
                }
                search = end + 1;
            } else {
                break;
            }
        }
    }
    false
}

/// 反引号内部是否匹配 `(?:FR-|)R[1-8]`（R + 一位数字，共 2 字节）。
fn guard_backtick_alt_matches(inner: &str) -> bool {
    let body = inner.strip_prefix("FR-").unwrap_or(inner);
    if body.len() != 2 {
        return false;
    }
    let bytes = body.as_bytes();
    bytes[0] == b'R' && (b'1'..=b'8').contains(&bytes[1])
}

/// 守卫正则 `(?<![A-Za-z0-9])CR[1-7](?![0-9])` 是否命中。
fn guard_pattern_cr_matches(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index + 3 <= bytes.len() {
        if bytes[index] == b'C'
            && bytes[index + 1] == b'R'
            && (b'1'..=b'7').contains(&bytes[index + 2])
        {
            let before_ok = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
            let after = index + 3;
            let after_ok = after >= bytes.len() || !bytes[after].is_ascii_digit();
            if before_ok && after_ok {
                return true;
            }
        }
        index += 1;
    }
    false
}

/// 按守卫 pattern 选择对应扫描器；未知 pattern 视为非法正则。
fn guard_pattern_hits(pattern: &str, text: &str) -> Result<bool, String> {
    // 只认 symbols.toml 实际使用的两个 pattern；用子串判别，避免受首尾反引号等细节影响。
    if pattern.contains("R[1-8]") {
        Ok(guard_pattern_r_matches(text))
    } else if pattern.contains("CR[1-7]") {
        Ok(guard_pattern_cr_matches(text))
    } else {
        Err(format!("guard 正则非法（未知 pattern）：{pattern}"))
    }
}

/// 符号命名空间 purity 检查（对应 `symbol_violations`）。
fn symbol_violations(
    symbols: &SymbolTable,
    docs: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let mut failures: Vec<String> = Vec::new();
    let rules = &symbols.rules;
    let ids: std::collections::BTreeSet<String> = rules.iter().map(|r| r.id.clone()).collect();
    if rules.is_empty() {
        return vec!["符号注册表无 rule 条目".to_string()];
    }
    for rule in rules {
        if rule.namespace != "inference" && rule.namespace != "coherence" {
            failures.push(format!("{} namespace 非法：{}", rule.id, rule.namespace));
        }
        if !rule.canonical_source.contains(" :: ") {
            failures.push(format!("{} canonical_source 缺锚点分隔符", rule.id));
            continue;
        }
        let (name, needle) = rule.canonical_source.split_once(" :: ").unwrap();
        let name = name.trim();
        match docs.get(name) {
            None => failures.push(format!("{} 规范源文档未载入：{name}", rule.id)),
            Some(text) => {
                if !text.contains(needle.trim()) {
                    failures.push(format!("{} 规范锚点未命中：{}", rule.id, needle.trim()));
                }
            }
        }
    }
    for guard in &symbols.guards {
        let document = guard.document.clone();
        let Some(text) = docs.get(&document) else {
            failures.push(format!("guard 文档未载入：{document}"));
            continue;
        };
        let hits = match guard_pattern_hits(&guard.pattern, text) {
            Ok(value) => value,
            Err(exc) => {
                failures.push(exc);
                false
            }
        };
        if hits {
            failures.push(format!(
                "{document} 含越界命名空间编号（{}）：{}",
                guard.forbidden,
                // 命中的具体编号此处不展开（与 Python 仅判非空一致）。
                "存在"
            ));
        }
        for required in &guard.require_all {
            let ident = required.clone();
            if !ids.contains(&ident) {
                failures.push(format!("{document} require_all 引用未注册符号：{ident}"));
            } else if !has_boundary_ident(text, &ident) {
                failures.push(format!("{document} 缺规范编号：{ident}"));
            }
        }
    }
    failures
}

/// R/CR 编号在各自书写域内唯一、锚点可定位（ADR-101，COH-M1-07）。
fn pred_symbol_unambiguous(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let text = ctx.text(&ctx.root_path(SYMBOLS_PATH));
    let symbols = match parse_symbols(&text) {
        Ok(value) => value,
        Err(exc) => return (false, format!("symbols.toml 解析失败：{exc}")),
    };
    if symbols.rules.is_empty() && symbols.guards.is_empty() {
        return (false, "symbols.toml 缺失或为空".to_string());
    }
    let mut seen_paths: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for rule in &symbols.rules {
        if rule.canonical_source.contains(" :: ") {
            seen_paths.insert(
                rule.canonical_source
                    .split_once(" :: ")
                    .unwrap()
                    .0
                    .trim()
                    .to_string(),
            );
        }
    }
    for guard in &symbols.guards {
        seen_paths.insert(guard.document.clone());
    }
    let mut docs: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for name in seen_paths {
        let path = ctx.root_path(&name);
        docs.insert(
            name.clone(),
            if path.is_file() {
                ctx.text(&path)
            } else {
                String::new()
            },
        );
    }
    let failures = symbol_violations(&symbols, &docs);
    if failures.is_empty() {
        (
            true,
            format!("{} 个符号锚点与命名空间边界一致", symbols.rules.len()),
        )
    } else {
        (false, failures[..failures.len().min(5)].join("；"))
    }
}

/// 运行 git 命令（在 root 下），返回 stdout 文本；失败返回 Err。
fn git_output(ctx: &Context, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(ctx.root);
    for arg in args {
        command.arg(arg);
    }
    let output = command
        .output()
        .map_err(|err| format!("git 启动失败：{err}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} 失败：{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// 孤立 ADR 编号（在三份主账本＋constitution＋决策矩阵＋其他 ADR 正文零引用）。
fn orphan_adr_ids(
    adr_numbers: &std::collections::BTreeMap<u32, PathBuf>,
    ledger_text: &str,
) -> Vec<u32> {
    let mut out: Vec<u32> = adr_numbers
        .keys()
        .copied()
        .filter(|number| {
            let needle = format!("ADR-{number:03}");
            !ledger_text.contains(&needle)
                && !adr_numbers[number]
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| ledger_text.contains(s))
                    .unwrap_or(false)
        })
        .collect();
    out.sort_unstable();
    out
}

/// 已入库 ADR 必须被账本引用（ADR-101 支柱三）。
fn pred_orphan_adr(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let stdout = match git_output(ctx, &["ls-files", "docs/adr/ADR-*.md"]) {
        Ok(value) => value,
        Err(exc) => return (false, exc),
    };
    let tracked: std::collections::BTreeSet<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            Path::new(line.trim())
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string()
        })
        .collect();
    let all = adr_files(ctx.root);
    let mapping: std::collections::BTreeMap<u32, PathBuf> = all
        .into_iter()
        .filter(|(_number, path)| {
            tracked.contains(path.file_name().and_then(|n| n.to_str()).unwrap_or(""))
        })
        .collect();

    let mut ledger_parts: Vec<String> = Vec::new();
    ledger_parts.push(ctx.spec());
    ledger_parts.push(ctx.tasks());
    ledger_parts.push(ctx.checklist());
    let constitution = ".specify/memory/constitution.md";
    let constitution_path = ctx.root_path(constitution);
    if constitution_path.is_file() {
        ledger_parts.push(ctx.text(&constitution_path));
    }
    if let Ok(entries) = std::fs::read_dir(ctx.root_path("docs/matrices")) {
        let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            ledger_parts.push(ctx.text(&path));
        }
    }
    for path in mapping.values() {
        ledger_parts.push(ctx.text(path));
    }
    let ledger_text = ledger_parts.join("\n");
    let orphans = orphan_adr_ids(&mapping, &ledger_text);
    if orphans.is_empty() {
        (true, format!("{} 份已跟踪 ADR 均被账本引用", mapping.len()))
    } else {
        let labels: Vec<String> = orphans
            .iter()
            .take(10)
            .map(|n| format!("ADR-{n:03}"))
            .collect();
        (false, format!("孤立 ADR：{}", labels.join("、")))
    }
}

/// 幻影 FR：源码注释引用的 FR 不在 spec 即为幻影（负向后顾排除 NFR-xxx）。
fn phantom_fr_in_source(
    source_text: &std::collections::BTreeMap<String, String>,
    spec_fr: &std::collections::BTreeSet<String>,
) -> Vec<String> {
    let mut found: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (name, text) in source_text {
        for matched in find_fr_not_prefixed(text) {
            if !spec_fr.contains(&matched) {
                found.insert(format!("{name}:FR-{matched}"));
            }
        }
    }
    found.into_iter().collect()
}

/// 查找 `(?<!N)FR-(\d{3})`：FR- 前不是 `N`，后随三位数字。
fn find_fr_not_prefixed(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let prefix = b"FR-";
    let mut out = Vec::new();
    let mut index = 0;
    while index + 5 <= bytes.len() {
        if &bytes[index..index + 3] == prefix
            && bytes[index + 3].is_ascii_digit()
            && bytes[index + 4].is_ascii_digit()
            && bytes[index + 5].is_ascii_digit()
        {
            let prev_ok = index == 0 || bytes[index - 1] != b'N';
            if prev_ok {
                out.push(format!(
                    "{}{}{}",
                    bytes[index + 3] as char,
                    bytes[index + 4] as char,
                    bytes[index + 5] as char
                ));
            }
        }
        index += 1;
    }
    out
}

/// 源码 FR 引用须在 spec 在档（ADR-101 支柱三）。
fn pred_phantom_fr(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let stdout = match git_output(ctx, &["ls-files", "crates/**/*.rs"]) {
        Ok(value) => value,
        Err(exc) => return (false, exc),
    };
    let tracked: Vec<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    let mut source_text: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for name in &tracked {
        let path = ctx.root_path(name);
        if path.is_file() {
            source_text.insert(name.clone(), ctx.text(&path));
        }
    }
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let spec_fr = spec_fr_ids(&spec);
    let phantoms = phantom_fr_in_source(&source_text, &spec_fr);
    if phantoms.is_empty() {
        (
            true,
            format!("已跟踪源码引用的 FR 均在 spec 在档（{} 条）", spec_fr.len()),
        )
    } else {
        (
            false,
            format!(
                "幻影 FR 引用：{}",
                phantoms[..phantoms.len().min(10)].join("、")
            ),
        )
    }
}

/// implies_fr 违规：声明指向在档 FR 且本 Check 正文自洽（ADR-101 支柱五）。
fn implies_fr_violations(
    checks: &[CheckBlock],
    spec_fr: &std::collections::BTreeSet<String>,
) -> Vec<String> {
    let mut failures: Vec<String> = Vec::new();
    for block in checks {
        let prose = remove_implies_fr_decls(&block.block);
        for declared in find_implies_fr_decls(&block.block) {
            let ident = declared.trim_start_matches("FR-").to_string();
            if !spec_fr.contains(&ident) {
                failures.push(format!(
                    "Check {} 的 {declared} 在 spec 不存在",
                    block.number
                ));
            } else if !prose.contains(&declared) {
                failures.push(format!(
                    "Check {} 声明 {declared} 但判据正文未另有引用",
                    block.number
                ));
            }
        }
    }
    failures
}

/// 剔除 `implies_fr=FR-NNN` 声明本身。
fn remove_implies_fr_decls(text: &str) -> String {
    let needle = "implies_fr=FR-";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(rel) = rest.find(needle) {
        out.push_str(&rest[..rel]);
        let after = &rest[rel + needle.len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        rest = &after[digits.len()..];
    }
    out.push_str(rest);
    out
}

/// 查找 `implies_fr=(FR-\d{3})` 声明。
fn find_implies_fr_decls(text: &str) -> Vec<String> {
    let needle = "implies_fr=FR-";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(rel) = rest.find(needle) {
        let after = &rest[rel + needle.len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() == 3 {
            out.push(format!("FR-{digits}"));
        }
        rest = &after[digits.len()..];
    }
    out
}

/// 判据蕴含字段一致性（ADR-101 支柱五）。
fn pred_implies_fr(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let spec_fr = spec_fr_ids(&spec);
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let failures = implies_fr_violations(&blocks, &spec_fr);
    if !failures.is_empty() {
        return (false, failures[..failures.len().min(5)].join("；"));
    }
    let declared: usize = blocks
        .iter()
        .map(|block| count_implies_fr_decls(&block.block))
        .sum();
    (
        true,
        format!("{declared} 条 implies_fr 声明均指向在档 FR 且正文自洽"),
    )
}

/// 统计 `implies_fr=FR-\d{3}` 出现次数。
fn count_implies_fr_decls(text: &str) -> usize {
    find_implies_fr_decls(text).len()
}

/// 解析 `git ls-files --eol -z` 记录 →（index 行尾，worktree 行尾，路径）。
fn parse_eol_entry(record: &str) -> (String, String, String) {
    let (meta, name) = match record.find('\t') {
        Some(pos) => (&record[..pos], &record[pos + 1..]),
        None => (record, ""),
    };
    let mut index_eol = "unknown".to_string();
    let mut worktree_eol = "unknown".to_string();
    for field in meta.split_whitespace() {
        if let Some(value) = field.strip_prefix("i/") {
            index_eol = value.to_string();
        } else if let Some(value) = field.strip_prefix("w/") {
            worktree_eol = value.to_string();
        }
    }
    (index_eol, worktree_eol, name.to_string())
}

/// 只查 git 跟踪文件提交内容的行尾与 BOM（2026-11-17 两轮实测口径）。
fn pred_eol_tracked(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let stdout = match git_output(ctx, &["ls-files", "--eol", "-z"]) {
        Ok(value) => value,
        Err(exc) => return (false, exc),
    };
    let records: Vec<&str> = stdout
        .split('\0')
        .filter(|record| !record.is_empty())
        .collect();
    let mut crlf: Vec<String> = Vec::new();
    let mut bom: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for record in records {
        let (index_eol, _worktree_eol, name) = parse_eol_entry(record);
        if index_eol == "binary" || index_eol == "unknown" {
            continue;
        }
        checked += 1;
        if index_eol == "crlf" || index_eol == "mixed" {
            crlf.push(name.clone());
            continue;
        }
        let path = ctx.root_path(&name);
        let data = if path.is_file() {
            std::fs::read(&path).unwrap_or_default()
        } else {
            match git_output(ctx, &["show", &format!(":{name}")]) {
                Ok(content) => content.into_bytes(),
                Err(_) => continue,
            }
        };
        if data.contains(&0) {
            continue;
        }
        if data.starts_with(b"\xef\xbb\xbf") {
            bom.push(name);
        }
    }
    if !crlf.is_empty() || !bom.is_empty() {
        let mut detail = format!("跟踪文件 CRLF {}、BOM {}", crlf.len(), bom.len());
        if !crlf.is_empty() {
            detail += &format!("；CRLF 前 3：{}", crlf[..crlf.len().min(3)].join("、"));
        }
        if !bom.is_empty() {
            detail += &format!("；BOM 前 3：{}", bom[..bom.len().min(3)].join("、"));
        }
        return (false, detail);
    }
    (
        true,
        format!("{checked} 个跟踪文本文件的提交内容无 CRLF 与 BOM"),
    )
}

// ---------------- 直接谓词：组 4（证据索引／范围／正极性覆盖／极性声明） ----------------

/// 行为／性能类已勾 Check 均含 index 或 run 引用（COH-A1-06 邻近）。
fn pred_evidence_indexed(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut missing: Vec<String> = Vec::new();
    for block in &blocks {
        if !block.checked
            || !BEHAVIOR_TOKENS
                .iter()
                .any(|token| block.block.contains(token))
        {
            continue;
        }
        if block.block.contains("index=")
            || block.block.contains("run `")
            || RUN_INDEX_RE.is_match(&block.block)
        {
            continue;
        }
        missing.push(block.number.to_string());
    }
    if missing.is_empty() {
        (
            true,
            "行为／性能类已勾 Check 均有 index 或 run 引用".to_string(),
        )
    } else {
        (
            false,
            format!(
                "{} 条行为／性能类 Check 缺 index（前 30）：{}",
                missing.len(),
                missing[..missing.len().min(30)].join("、")
            ),
        )
    }
}

/// `run\s+`后随6+位数字的引用（对应 `RUN_INDEX = re.compile(r"run\s+`?\d{6,}")`）。
struct RunIndexRe;

impl RunIndexRe {
    fn is_match(&self, text: &str) -> bool {
        let bytes = text.as_bytes();
        let mut index = 0;
        while index + 3 <= bytes.len() {
            if &bytes[index..index + 3] == b"run" {
                let mut cursor = index + 3;
                while cursor < bytes.len() && (bytes[cursor] as char).is_whitespace() {
                    cursor += 1;
                }
                if cursor < bytes.len() && bytes[cursor] == b'`' {
                    cursor += 1;
                }
                let digit_start = cursor;
                while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
                    cursor += 1;
                }
                if cursor - digit_start >= 6 {
                    return true;
                }
            }
            index += 1;
        }
        false
    }
}

/// 预算／平台类已勾 Check 均含 scope（COH-A1-07 邻近）。
const RUN_INDEX_RE: RunIndexRe = RunIndexRe;

fn pred_evidence_scoped(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut missing: Vec<String> = Vec::new();
    for block in &blocks {
        if !block.checked
            || !BUDGET_TOKENS
                .iter()
                .any(|token| block.block.contains(token))
        {
            continue;
        }
        if block.block.contains("scope=") {
            continue;
        }
        missing.push(block.number.to_string());
    }
    if missing.is_empty() {
        (true, "预算／平台类已勾 Check 均有 scope".to_string())
    } else {
        (
            false,
            format!(
                "{} 条预算／平台类 Check 缺 scope（前 30）：{}",
                missing.len(),
                missing[..missing.len().min(30)].join("、")
            ),
        )
    }
}

/// 正面 FR 若只由负极性 Check 覆盖，返回（FR 编号, Check 编号列表）。
fn positive_fr_negative_checks(ctx: &mut Context) -> Vec<(String, Vec<u32>)> {
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let checklist = ctx.checklist();
    let blocks = check_blocks(&checklist);
    let mut results: Vec<(String, Vec<u32>)> = Vec::new();
    for (fr_id, fr_text) in fr_blocks(&spec) {
        if fr_text.contains("polarity=conditional") || fr_text.contains("polarity=negative") {
            continue;
        }
        if NEGATIVE_FR_TOKENS
            .iter()
            .any(|token| fr_text.contains(token))
        {
            continue;
        }
        let covers: Vec<(u32, String)> = blocks
            .iter()
            .filter(|block| block.block.contains(&fr_id))
            .map(|block| (block.number, block.block.clone()))
            .collect();
        if covers.is_empty() {
            continue;
        }
        let negative: Vec<u32> = covers
            .iter()
            .filter(|(_number, body)| {
                NEGATIVE_CHECK_TOKENS
                    .iter()
                    .any(|token| body.contains(token))
            })
            .map(|(number, _body)| *number)
            .collect();
        if negative.len() == covers.len() {
            results.push((fr_id, negative));
        }
    }
    results
}

/// 正面 FR 均有非负极性验收覆盖。
fn pred_positive_coverage(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let bad = positive_fr_negative_checks(ctx);
    if bad.is_empty() {
        return (true, "正面 FR 均有非负极性验收覆盖".to_string());
    }
    let details: Vec<String> = bad
        .iter()
        .take(10)
        .map(|(fr, checks)| {
            let list = checks
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",");
            format!("{fr} 仅由 Check {list}（负极性）覆盖")
        })
        .collect();
    (false, details.join("；"))
}

/// 负极性覆盖均已声明。
fn pred_polarity_declared(ctx: &mut Context, _axioms: &[Axiom]) -> (bool, String) {
    let bad = positive_fr_negative_checks(ctx);
    let blocks: std::collections::BTreeMap<u32, String> = check_blocks(&ctx.checklist())
        .into_iter()
        .map(|block| (block.number, block.block))
        .collect();
    let mut missing: Vec<String> = Vec::new();
    for (fr_id, checks) in &bad {
        for number in checks {
            let body = blocks.get(number).cloned().unwrap_or_default();
            if !body.contains("polarity=negative") && !body.contains("负极性") {
                missing.push(format!("{fr_id}/Check {number}"));
            }
        }
    }
    if missing.is_empty() {
        (true, "负极性覆盖均已声明".to_string())
    } else {
        (
            false,
            format!(
                "{} 条负极性覆盖未声明：{}",
                missing.len(),
                missing[..missing.len().min(10)].join("、")
            ),
        )
    }
}

/// 门禁入口（等价 Python `main`）。
///
/// 参数：
///   --phase pre|mid|end   阶段求值；
///   --independent         启用反向路径并对账；
///   --strict              mid/end 任一反例即退出 1；
///   --ledger-check        只校验反例台账字段；
///   --selftest            运行解析器自检。
pub fn gate_coherence(spec: &SpecContext, args: &[String]) -> Result<i32, String> {
    let mut phase: Option<String> = None;
    let mut independent = false;
    let mut strict = false;
    let mut ledger_check = false;
    let mut selftest = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--phase" => {
                index += 1;
                phase = args.get(index).cloned();
            }
            "--independent" => independent = true,
            "--strict" => strict = true,
            "--ledger-check" => ledger_check = true,
            "--selftest" => selftest = true,
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    if selftest {
        return run_selftest();
    }
    if ledger_check {
        return run_ledger_check(spec);
    }
    let phase = phase
        .ok_or_else(|| "需要 --phase pre|mid|end，或 --ledger-check／--selftest".to_string())?;
    if !PHASES.contains(&phase.as_str()) {
        return Err(format!("非法阶段：{phase}（应为 pre／mid／end）"));
    }
    run(spec, &phase, independent, strict)
}

/// direct 谓词按名分派（对应 Python `DIRECT_PREDICATES`）。
fn direct_predicate(name: &str, ctx: &mut Context, axioms: &[Axiom]) -> (bool, String) {
    match name {
        "meta_axiom_table" => pred_meta_axiom_table(ctx, axioms),
        "meta_anchors" => pred_meta_anchors(ctx, axioms),
        "ledger_fields" => pred_ledger_fields(ctx, axioms),
        "ledger_coverage" => pred_ledger_coverage(ctx, axioms),
        "phase_reports" => pred_phase_reports(ctx, axioms),
        "check_sources" => pred_check_sources(ctx, axioms),
        "check_evidence_recorded" => pred_check_evidence_recorded(ctx, axioms),
        "check_decidable_wording" => pred_check_decidable_wording(ctx, axioms),
        "fr_closure" => pred_fr_closure(ctx, axioms),
        "fr_adr_exists" => pred_fr_adr_exists(ctx, axioms),
        "card_present" => pred_card_present(ctx, axioms),
        "platform_cfg_single" => pred_platform_cfg_single(ctx, axioms),
        "frontend_no_store" => pred_frontend_no_store(ctx, axioms),
        "unsafe_absent" => pred_unsafe_absent(ctx, axioms),
        "means_exist" => pred_means_exist(ctx, axioms),
        "adr_review_trigger" => pred_adr_review_trigger(ctx, axioms),
        "adr_numbering" => pred_adr_numbering(ctx, axioms),
        "authority_layers" => pred_authority_layers(ctx, axioms),
        "symbol_unambiguous" => pred_symbol_unambiguous(ctx, axioms),
        "orphan_adr" => pred_orphan_adr(ctx, axioms),
        "phantom_fr" => pred_phantom_fr(ctx, axioms),
        "implies_fr" => pred_implies_fr(ctx, axioms),
        "eol_tracked" => pred_eol_tracked(ctx, axioms),
        "evidence_indexed" => pred_evidence_indexed(ctx, axioms),
        "evidence_scoped" => pred_evidence_scoped(ctx, axioms),
        "positive_coverage" => pred_positive_coverage(ctx, axioms),
        "polarity_declared" => pred_polarity_declared(ctx, axioms),
        other => (false, format!("未知谓词：{other}")),
    }
}

/// delegate 脚本名 → xtask 子命令映射（对应 Python 复用既有门禁退出码）。
/// 未映射的脚本返回 None，由调用方判为失败（不伪造通过）。
fn delegate_subcommand(script: &str) -> Option<&'static str> {
    match script {
        "check-actions.py" => Some("check-actions"),
        "check-adr-limits.py" => Some("adr-limits"),
        "check-docs-style.py" => Some("docs-style"),
        "check-knowing-first.py" => Some("knowing-first"),
        "check-standards-baseline.py" => Some("standards-baseline"),
        "check-workflows.py" => Some("workflows"),
        "check_counts.py" => Some("counts"),
        "i18n-po.py" => Some("i18n-po"),
        "traceability.py" => Some("traceability"),
        _ => None,
    }
}

/// `delegate:rust:` 形态的 xtask 子命令白名单（脚本已迁 Rust 并删除后使用；
/// 对应 `delegate_subcommand` 的值集合，未登记的子命令判失败，不伪造通过）。
fn is_known_delegate_subcommand(subcmd: &str) -> bool {
    matches!(
        subcmd,
        "check-actions"
            | "adr-limits"
            | "docs-style"
            | "knowing-first"
            | "standards-baseline"
            | "workflows"
            | "counts"
            | "i18n-po"
            | "traceability"
            | "toolchain-llvm-only"
    )
}

/// delegate 执行：映射为 xtask 子命令，取退出码与输出末 3 行（对应 Python `Context.delegate`）。
///
/// 支持两种形态：
/// - `delegate:rust:<子命令>`：脚本已迁 Rust 并删除，直接执行 xtask 子命令；
/// - `delegate:<脚本>.py`：迁移期兼容形态，脚本文件必须存在，再映射为子命令。
fn delegate(ctx: &mut Context, script: &str, args: &[String]) -> (bool, String) {
    let label;
    let subcmd;
    if let Some(value) = script.strip_prefix("rust:") {
        if !is_known_delegate_subcommand(value) {
            return (false, format!("Rust 门禁子命令未登记：{script}"));
        }
        label = format!("rust:{value}");
        subcmd = value;
    } else {
        if !is_valid_script_name(script) {
            return (false, format!("门禁脚本名非法：{script}"));
        }
        let path = ctx.root.join(".github/scripts").join(script);
        if !path.is_file() {
            return (false, format!("门禁脚本不存在：.github/scripts/{script}"));
        }
        let value = match delegate_subcommand(script) {
            Some(value) => value,
            None => return (false, format!("门禁脚本未映射：{script}")),
        };
        label = script.to_string();
        subcmd = value;
    }
    let key = (label.clone(), args.to_vec());
    if let Some(cached) = ctx.delegates.get(&key) {
        return cached.clone();
    }
    let result = run_delegate_subcommand(ctx, subcmd, args);
    ctx.delegates.insert(key, result.clone());
    result
}

/// 执行 xtask 子命令，取退出码与输出末 3 行作为判定细节。
fn run_delegate_subcommand(ctx: &Context, subcmd: &str, args: &[String]) -> (bool, String) {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("whcode-xtask"));
    let mut command = Command::new(&exe);
    command.arg(subcmd);
    for arg in args {
        command.arg(arg);
    }
    command.current_dir(ctx.root);
    let output = match command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return (false, format!("{subcmd} 启动失败：{err}")),
    };
    // 900s 超时用 try_wait 轮询。
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(DELEGATE_TIMEOUT_SECONDS);
    let mut child = output;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (
                        false,
                        format!("{subcmd} 超时（>{DELEGATE_TIMEOUT_SECONDS}s）"),
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(err) => return (false, format!("{subcmd} 等待失败：{err}")),
        }
    };
    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut out) = child.stdout.take() {
        use std::io::Read;
        let _ = out.read_to_string(&mut stdout);
    }
    if let Some(mut err) = child.stderr.take() {
        use std::io::Read;
        let _ = err.read_to_string(&mut stderr);
    }
    let code = status.code().unwrap_or(-1);
    let combined = format!("{stdout}{stderr}");
    let stripped = combined.trim();
    let lines: Vec<&str> = stripped.lines().rev().take(3).collect();
    let tail: Vec<&str> = lines
        .into_iter()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let mut detail = format!("{subcmd} 退出码 {code}");
    if !tail.is_empty() {
        let joined = tail
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" / ");
        detail += &format!("；{joined}");
    }
    (code == 0, detail)
}

/// 校验脚本名形如 `[A-Za-z0-9_-]+\.py`（对应 Python `re.fullmatch`）。
fn is_valid_script_name(script: &str) -> bool {
    let stem = match script.strip_suffix(".py") {
        Some(value) => value,
        None => return false,
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// 单条公理求值（对应 Python `evaluate_entry`）。
fn evaluate_entry(ctx: &mut Context, entry: &Axiom, axioms: &[Axiom]) -> EvalResult {
    let ident = entry.id.clone();
    let axiom = entry.axiom.clone();
    let tier = entry.tier.clone();
    let severity = entry.severity.clone();
    if !entry.phase.iter().any(|item| item == &ctx.phase) {
        return EvalResult {
            id: ident,
            axiom,
            tier,
            severity,
            status: Status::Skipped,
            detail: format!("不参与 {} 阶段", ctx.phase),
        };
    }
    let evaluator = entry.evaluator.clone();
    if let Some(name) = evaluator.strip_prefix("direct:") {
        let (ok, detail) = direct_predicate(name, ctx, axioms);
        EvalResult {
            id: ident,
            axiom,
            tier,
            severity,
            status: if ok {
                Status::Satisfied
            } else {
                Status::Counterexample
            },
            detail,
        }
    } else if let Some(script) = evaluator.strip_prefix("delegate:") {
        let delegate_args = entry.args.clone();
        let (ok, detail) = delegate(ctx, script, &delegate_args);
        EvalResult {
            id: ident,
            axiom,
            tier,
            severity,
            status: if ok {
                Status::Satisfied
            } else {
                Status::Counterexample
            },
            detail,
        }
    } else if let Some(reason) = evaluator.strip_prefix("registered:") {
        EvalResult {
            id: ident,
            axiom,
            tier,
            severity,
            status: Status::Unknown,
            detail: reason.to_string(),
        }
    } else {
        EvalResult {
            id: ident,
            axiom,
            tier,
            severity,
            status: Status::Counterexample,
            detail: format!("evaluator 型别未知：{evaluator}"),
        }
    }
}

/// 取过程文档声明计数（对应 `declared_task_check_counts`）。
fn declared_task_check_counts(text: &str) -> (Vec<i64>, Vec<i64>) {
    let mut tasks: Vec<i64> = Vec::new();
    let mut checks: Vec<i64> = Vec::new();
    for line in text.lines() {
        if line.contains("条任务") {
            let prefix = line.split("条任务").next().unwrap_or("");
            if let Some(value) = trailing_int(prefix) {
                tasks.push(value);
            }
        }
        if line.contains("项 Check") {
            let prefix = line.split("项 Check").next().unwrap_or("");
            if let Some(value) = trailing_int(prefix) {
                checks.push(value);
            }
        }
    }
    (tasks, checks)
}

/// 取前缀末尾连续数字（对应 `_trailing_int`）。
fn trailing_int(prefix: &str) -> Option<i64> {
    let token = prefix
        .trim()
        .trim_end_matches(['、', ',', '，', ';', '；', ':', '：', ' ']);
    let bytes = token.as_bytes();
    let mut start = bytes.len();
    while start > 0 && bytes[start - 1].is_ascii_digit() {
        start -= 1;
    }
    if start == bytes.len() {
        return None;
    }
    token[start..].parse::<i64>().ok()
}

/// 统计 `^- \[([ x])\] Check (\d+):` 头数（对应 `len(CHECK_HEAD.findall(...))`）。
fn count_check_heads(checklist: &str) -> usize {
    checklist
        .lines()
        .filter(|line| {
            let rest = match line.strip_prefix("- [") {
                Some(value) => value,
                None => return false,
            };
            let mut chars = rest.chars();
            match (chars.next(), chars.next()) {
                (Some('x' | ' '), Some(']')) => {}
                _ => return false,
            }
            let after = &rest[3..];
            after.starts_with("Check ")
        })
        .count()
}

/// 反向路径一：从清单头与过程表声明反推数量（对应 `reverse_counts`）。
fn reverse_counts(ctx: &mut Context) -> J {
    // FR 全集：按 ledger.toml 的 fr_source 解析（004 复用 001 的 FR 编号）。
    let spec = ctx.fr_spec();
    let checklist = ctx.checklist();
    let tasks = ctx.tasks();
    let fr_actual = spec_fr_ids(&spec).len() as i64;
    let checks_actual = count_check_heads(&checklist) as i64;
    let tasks_actual = {
        let mut set = std::collections::BTreeSet::new();
        for block in task_blocks(&tasks) {
            set.insert(block.id);
        }
        set.len() as i64
    };
    let mut declarations_fr: Vec<i64> = Vec::new();
    let mut declarations_tasks: Vec<i64> = Vec::new();
    let mut declarations_checks: Vec<i64> = Vec::new();
    for value in find_all_int_after(&checklist, "spec 全部 ", " 条 FR") {
        declarations_fr.push(value);
    }
    for value in find_all_int_after(&checklist, "全部 ", " 条任务") {
        declarations_tasks.push(value);
    }
    for value in find_all_int_after(&checklist, "本清单 Check 1—", "") {
        declarations_checks.push(value);
    }
    let process = ctx.root_text(PROCESS_PATH);
    let (task_claims, check_claims) = declared_task_check_counts(&process);
    declarations_tasks.extend(task_claims);
    declarations_checks.extend(check_claims);

    let actual = J::Obj(vec![
        ("fr".to_string(), J::Num(fr_actual)),
        ("tasks".to_string(), J::Num(tasks_actual)),
        ("checks".to_string(), J::Num(checks_actual)),
    ]);
    let declared = J::Obj(vec![
        ("fr".to_string(), ints_or_null(&declarations_fr)),
        ("tasks".to_string(), ints_or_null(&declarations_tasks)),
        ("checks".to_string(), ints_or_null(&declarations_checks)),
    ]);

    let mut disagreements: Vec<String> = Vec::new();
    let actual_pairs = [
        ("fr", fr_actual),
        ("tasks", tasks_actual),
        ("checks", checks_actual),
    ];
    let decl_pairs = [
        ("fr", &declarations_fr),
        ("tasks", &declarations_tasks),
        ("checks", &declarations_checks),
    ];
    for (key, actual_val) in actual_pairs {
        let values = decl_pairs.iter().find(|(k, _)| *k == key).unwrap().1;
        if let Some(last) = values.last()
            && *last != actual_val
        {
            disagreements.push(format!("{key} 声明 {last}，实际 {actual_val}"));
        }
    }
    J::Obj(vec![
        ("kind".to_string(), J::Str("counts".to_string())),
        ("actual".to_string(), actual),
        ("declared".to_string(), declared),
        ("disagreements".to_string(), strs(&disagreements)),
    ])
}

/// 整数列表；空则 null（对应 Python `values[-1] if values else None` 的声明映射）。
fn ints_or_null(values: &[i64]) -> J {
    if values.is_empty() {
        J::Num(0)
    } else {
        J::Arr(values.iter().map(|v| J::Num(*v)).collect())
    }
}

/// 字符串数组。
fn strs(values: &[String]) -> J {
    J::Arr(values.iter().map(|v| J::Str(v.clone())).collect())
}

/// EvalResult 列表 JSON。
fn results_json(items: &[EvalResult]) -> J {
    let mut sorted: Vec<&EvalResult> = items.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    J::Arr(
        sorted
            .iter()
            .map(|item| {
                J::Obj(vec![
                    ("id".to_string(), J::Str(item.id.clone())),
                    ("axiom".to_string(), J::Str(item.axiom.clone())),
                    ("tier".to_string(), J::Str(item.tier.clone())),
                    ("severity".to_string(), J::Str(item.severity.clone())),
                    (
                        "status".to_string(),
                        J::Str(item.status.as_str().to_string()),
                    ),
                    ("detail".to_string(), J::Str(item.detail.clone())),
                ])
            })
            .collect(),
    )
}

/// 反例列表 JSON（id/axiom/message）。
fn counterexamples_json(items: &[EvalResult]) -> J {
    let mut sorted: Vec<&EvalResult> = items.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    J::Arr(
        sorted
            .iter()
            .map(|item| {
                J::Obj(vec![
                    ("id".to_string(), J::Str(item.id.clone())),
                    ("axiom".to_string(), J::Str(item.axiom.clone())),
                    ("message".to_string(), J::Str(item.detail.clone())),
                ])
            })
            .collect(),
    )
}

/// 反例 disagreements 字符串数组（从 independent 数据中提取）。
fn independent_disagreements(data: &J) -> Vec<String> {
    let paths = match data.get("paths") {
        Some(J::Arr(items)) => items,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for path in paths {
        if let Some(J::Arr(items)) = path.get("disagreements") {
            for item in items {
                if let J::Str(value) = item {
                    out.push(value.clone());
                }
            }
        }
    }
    out
}

/// independent 路径数。
fn independent_paths_count(data: &J) -> usize {
    match data.get("paths") {
        Some(J::Arr(items)) => items.len(),
        _ => 0,
    }
}

/// 在 `text` 中查找 `prefix...digits...suffix` 形态的整数（对应 Python 逐段 findall + int）。
fn find_all_int_after(text: &str, prefix: &str, suffix: &str) -> Vec<i64> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(rel) = rest.find(prefix) {
        let after = &rest[rel + prefix.len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty()
            && (suffix.is_empty() || after[digits.len()..].starts_with(suffix))
            && let Ok(value) = digits.parse::<i64>()
        {
            out.push(value);
        }
        rest = &rest[rel + prefix.len()..];
    }
    out
}

/// 已跟踪文件及其父目录（对应 `tracked_paths`）。
fn tracked_paths(
    tracked: &std::collections::BTreeSet<String>,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
) {
    let mut directories: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for path in tracked {
        let parts: Vec<&str> = path.split('/').collect();
        for index in 1..parts.len() {
            directories.insert(parts[..index].join("/"));
        }
    }
    (tracked.clone(), directories)
}

/// 反向路径二：手段路径以 git ls-files 为存在性来源（对应 `reverse_tracked_means`）。
fn reverse_tracked_means(ctx: &mut Context) -> J {
    let stdout = match git_output(ctx, &["ls-files"]) {
        Ok(value) => value,
        Err(exc) => {
            return J::Obj(vec![
                ("kind".to_string(), J::Str("tracked_means".to_string())),
                ("tracked".to_string(), J::Num(0)),
                ("disagreements".to_string(), J::Arr(vec![J::Str(exc)])),
            ]);
        }
    };
    let tracked: std::collections::BTreeSet<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    let (files, directories) = tracked_paths(&tracked);
    let tasks = ctx.tasks();
    let mut disagreements: Vec<String> = Vec::new();
    for block in task_blocks(&tasks) {
        if let Ok(number) = block.id[1..].parse::<usize>()
            && number < MEANS_MIN_TASK
        {
            continue;
        }
        for token in means_tokens(&block.block) {
            if !ctx.root_path(&token).exists() {
                continue;
            }
            let normalized = token.trim_end_matches('/');
            if !files.contains(normalized) && !directories.contains(normalized) {
                disagreements.push(format!("{} 引用的 {token} 未被版本控制", block.id));
            }
        }
    }
    J::Obj(vec![
        ("kind".to_string(), J::Str("tracked_means".to_string())),
        ("tracked".to_string(), J::Num(tracked.len() as i64)),
        ("disagreements".to_string(), strs(&disagreements)),
    ])
}

/// 反向路径汇总（对应 `independent_report`）。
fn independent_report(ctx: &mut Context) -> J {
    let counts = reverse_counts(ctx);
    let tracked = reverse_tracked_means(ctx);
    let mut disagreements: Vec<String> = Vec::new();
    disagreements.extend(independent_disagreements(&counts));
    disagreements.extend(independent_disagreements(&tracked));
    J::Obj(vec![
        ("paths".to_string(), J::Arr(vec![counts, tracked])),
        ("disagreements".to_string(), strs(&disagreements)),
    ])
}

/// git 状态（对应 `git_state`）。
fn git_state(ctx: &Context) -> (String, bool) {
    let head = git_output(ctx, &["rev-parse", "--short", "HEAD"])
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let dirty = git_output(ctx, &["status", "--porcelain"])
        .map(|text| !text.trim().is_empty())
        .unwrap_or(false);
    (head, dirty)
}

/// 只校验反例台账字段（对应 `ledger_check`）。
fn run_ledger_check(spec: &SpecContext) -> Result<i32, String> {
    let root = &spec.root;
    let mut ctx = Context::new(root, "pre", &spec.dir);
    let axioms = load_axioms(root)?;
    let (ok, detail) = pred_ledger_fields(&mut ctx, &axioms);
    println!("{} {detail}", if ok { "OK" } else { "FAIL" });
    Ok(if ok { 0 } else { 1 })
}

/// 主流程（对应 Python `run`）。
fn run(spec: &SpecContext, phase: &str, independent: bool, strict: bool) -> Result<i32, String> {
    let root = &spec.root;
    let axioms = load_axioms(root)?;
    let mut ctx = Context::new(root, phase, &spec.dir);

    let mut results: Vec<EvalResult> = Vec::new();
    for entry in &axioms {
        if entry.id == "COH-M1-04" {
            continue;
        }
        results.push(evaluate_entry(&mut ctx, entry, &axioms));
    }
    ctx.counterexamples = results
        .iter()
        .filter(|item| item.status == Status::Counterexample)
        .cloned()
        .collect();

    let coverage_entry = axioms.iter().find(|entry| entry.id == "COH-M1-04").cloned();
    if let Some(entry) = coverage_entry {
        let coverage_result = evaluate_entry(&mut ctx, &entry, &axioms);
        results.push(coverage_result.clone());
        if coverage_result.status == Status::Counterexample {
            ctx.counterexamples.push(coverage_result);
        }
    }

    let independent_data = if independent {
        Some(independent_report(&mut ctx))
    } else {
        None
    };
    if let Some(data) = &independent_data {
        for item in independent_disagreements(data) {
            let result = EvalResult {
                id: "COH-IND-01".to_string(),
                axiom: "M".to_string(),
                tier: "I".to_string(),
                severity: "soft".to_string(),
                status: Status::Counterexample,
                detail: item.clone(),
            };
            ctx.counterexamples.push(result.clone());
            results.push(result);
        }
    }

    let ledger_path = ctx.counterexamples_path();
    let ledger_text = ctx.text(&ledger_path);
    let ledger_entries = parse_ledger(&ledger_text);
    let mut ledger_open: Vec<String> = Vec::new();
    let mut ledger_closed: Vec<String> = Vec::new();
    for entry in &ledger_entries {
        let status = entry.get("status").cloned().unwrap_or_default();
        let id = entry.get("id").cloned().unwrap_or_default();
        if status.starts_with("open") {
            ledger_open.push(id);
        } else if status.starts_with("closed") {
            ledger_closed.push(id);
        }
    }
    let open_axioms: std::collections::BTreeSet<String> = ledger_entries
        .iter()
        .filter(|entry| {
            entry
                .get("status")
                .map(|v| v.starts_with("open"))
                .unwrap_or(false)
        })
        .filter_map(|entry| entry.get("axiom").cloned())
        .collect();
    let uncovered: Vec<EvalResult> = ctx
        .counterexamples
        .iter()
        .filter(|item| {
            !open_axioms
                .iter()
                .any(|entry| ledger_axiom_matches(entry, &item.axiom))
        })
        .cloned()
        .collect();

    let summary = J::Obj(vec![
        ("total".to_string(), J::Num(results.len() as i64)),
        (
            "satisfied".to_string(),
            J::Num(
                results
                    .iter()
                    .filter(|i| i.status == Status::Satisfied)
                    .count() as i64,
            ),
        ),
        (
            "counterexample".to_string(),
            J::Num(ctx.counterexamples.len() as i64),
        ),
        (
            "registered".to_string(),
            J::Num((ctx.counterexamples.len() - uncovered.len()) as i64),
        ),
        ("unregistered".to_string(), J::Num(uncovered.len() as i64)),
        (
            "unknown".to_string(),
            J::Num(
                results
                    .iter()
                    .filter(|i| i.status == Status::Unknown)
                    .count() as i64,
            ),
        ),
        (
            "skipped".to_string(),
            J::Num(
                results
                    .iter()
                    .filter(|i| i.status == Status::Skipped)
                    .count() as i64,
            ),
        ),
    ]);
    let summary_num = |key: &str| -> i64 {
        match summary.get(key) {
            Some(J::Num(value)) => *value,
            _ => 0,
        }
    };

    let (head, dirty) = git_state(&ctx);
    let stamp = utc_timestamp();
    let file_stamp = utc_file_stamp();
    let report_path = ctx
        .root_path(REPORT_DIR)
        .join(format!("run-{phase}-{file_stamp}.json"));
    let report_json = J::Obj(vec![
        ("schema".to_string(), J::Str("coherence-run/v1".to_string())),
        ("phase".to_string(), J::Str(phase.to_string())),
        ("generated_at".to_string(), J::Str(stamp.clone())),
        ("head".to_string(), J::Str(head.clone())),
        ("worktree_dirty".to_string(), J::Bool(dirty)),
        ("summary".to_string(), summary.clone()),
        ("results".to_string(), results_json(&results)),
        (
            "counterexamples".to_string(),
            counterexamples_json(&ctx.counterexamples),
        ),
        (
            "ledger".to_string(),
            J::Obj(vec![
                ("open".to_string(), strs(&ledger_open)),
                ("closed".to_string(), strs(&ledger_closed)),
            ]),
        ),
        (
            "independent".to_string(),
            independent_data.clone().unwrap_or(J::Null),
        ),
    ]);
    if let Some(parent) = report_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&report_path, format!("{}\n", report_json.render()));

    let dirty_label = if dirty { "True" } else { "False" };
    println!(
        "coherence {phase}: total={} satisfied={} counterexample={} registered={} unregistered={} unknown={} skipped={} worktree_dirty={dirty_label} head={head}",
        summary_num("total"),
        summary_num("satisfied"),
        summary_num("counterexample"),
        summary_num("registered"),
        summary_num("unregistered"),
        summary_num("unknown"),
        summary_num("skipped"),
    );
    let mut sorted_ce = ctx.counterexamples.clone();
    sorted_ce.sort_by(|a, b| a.id.cmp(&b.id));
    for item in &sorted_ce {
        println!(
            "CE {} [{}/{}/{}] {}",
            item.id, item.axiom, item.tier, item.severity, item.detail
        );
    }
    if let Some(data) = &independent_data {
        let paths = independent_paths_count(data);
        let disagreements = independent_disagreements(data);
        println!(
            "independent: paths={paths} disagreements={}",
            disagreements.len()
        );
        for item in disagreements {
            println!("IND {item}");
        }
    }
    let rel = report_path
        .strip_prefix(root)
        .unwrap_or(&report_path)
        .display()
        .to_string();
    // 与 Python `Path.relative_to` 同形：把两种分隔符统一为平台原生分隔符。
    let native = rel.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
    println!("report: {native}");

    let meta_failures = ctx
        .counterexamples
        .iter()
        .filter(|item| item.id.starts_with(META_PREFIX) && item.id != "COH-M1-05")
        .count();
    let uncovered_hard = uncovered
        .iter()
        .filter(|item| item.severity == "hard")
        .count();
    if meta_failures > 0 {
        return Ok(1);
    }
    if phase == "pre" && uncovered_hard > 0 {
        return Ok(1);
    }
    if strict && !uncovered.is_empty() {
        return Ok(1);
    }
    Ok(0)
}

/// UTC ISO8601 秒级时间戳（对应 `datetime.now(timezone.utc).isoformat(timespec="seconds")`）。
fn utc_timestamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// 报告文件名戳：对应 Python `strftime("%Y%m%dT%H%M%SZ")`。
fn utc_file_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// 由 days-since-epoch 反推 (年,月,日)（Howard Hinnant 算法）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ---------------- 自检（不读写工作区产物） ----------------

/// EOL/BOM 违规检测（对应 `eol_violations`）：返回（CRLF 文件，BOM 文件），含 NUL 跳过。
fn eol_violations(items: &[(&str, &[u8])]) -> (Vec<String>, Vec<String>) {
    let mut crlf: Vec<String> = Vec::new();
    let mut bom: Vec<String> = Vec::new();
    for (name, data) in items {
        if data.contains(&0) {
            continue;
        }
        if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
            bom.push(name.to_string());
        }
        if data.windows(2).any(|pair| pair == b"\r\n") {
            crlf.push(name.to_string());
        }
    }
    (crlf, bom)
}

/// 解析器自检（对应 `selftest`），覆盖 Python 同名用例。
fn run_selftest() -> Result<i32, String> {
    let mut failures: Vec<String> = Vec::new();
    let expect = |condition: bool, label: &str, failures: &mut Vec<String>| {
        if !condition {
            failures.push(label.to_string());
        }
    };

    // FR 区间与并列展开。
    let hits = fr_hits("覆盖 FR-101—103 与 FR-204/205");
    let hit_set: std::collections::BTreeSet<String> = hits.keys().cloned().collect();
    expect(
        hit_set
            == ["101", "102", "103", "204", "205"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        "FR 区间与并列展开",
        &mut failures,
    );

    // 台账解析。
    let ledger = parse_ledger(
        "- id：X-1\n  axiom：A1\n  evidence：e\n  owner：o\n  exit：x\n  status：open\n",
    );
    let ledger_ok = ledger.len() == 1
        && ledger[0].get("id").map(|s| s.as_str()) == Some("X-1")
        && ledger[0].get("axiom").map(|s| s.as_str()) == Some("A1")
        && ledger[0].get("evidence").map(|s| s.as_str()) == Some("e")
        && ledger[0].get("owner").map(|s| s.as_str()) == Some("o")
        && ledger[0].get("exit").map(|s| s.as_str()) == Some("x")
        && ledger[0].get("status").map(|s| s.as_str()) == Some("open");
    expect(ledger_ok, "台账解析", &mut failures);

    // 手段路径过滤。
    expect(
        means_tokens("见 `crates/whcode-app/src/lib.rs` 与 `local/x.py`")
            == vec!["crates/whcode-app/src/lib.rs".to_string()],
        "手段路径过滤",
        &mut failures,
    );
    // 通配与占位过滤。
    expect(
        means_tokens("`docs/adr/ADR-*.md` `crates/<crate>/src`").is_empty(),
        "通配与占位过滤",
        &mut failures,
    );

    // CRLF 负向探针。
    expect(
        eol_violations(&[("ok.md", b"a\n"), ("bad.md", b"a\r\n")])
            == (vec!["bad.md".to_string()], vec![]),
        "CRLF 负向探针",
        &mut failures,
    );
    // BOM 负向探针。
    expect(
        eol_violations(&[("bom.md", b"\xef\xbb\xbfa\n")]) == (vec![], vec!["bom.md".to_string()]),
        "BOM 负向探针",
        &mut failures,
    );
    // 二进制跳过。
    expect(
        eol_violations(&[("bin.dat", b"a\x00\r\n")]) == (vec![], vec![]),
        "二进制跳过",
        &mut failures,
    );
    // 行尾记录解析（CRLF）。
    expect(
        parse_eol_entry("i/crlf    w/crlf    attr/text=auto eol=lf\tx.md")
            == ("crlf".to_string(), "crlf".to_string(), "x.md".to_string()),
        "行尾记录解析（CRLF）",
        &mut failures,
    );
    // 行尾记录解析（工作树缺失）。
    expect(
        parse_eol_entry("i/lf    w/missing   -text\tdata.bin")
            == (
                "lf".to_string(),
                "missing".to_string(),
                "data.bin".to_string(),
            ),
        "行尾记录解析（工作树缺失）",
        &mut failures,
    );

    // 符号命名空间负向自检（ADR-101）。
    let probe = SymbolTable {
        rules: vec![
            SymbolRule {
                id: "R4".to_string(),
                namespace: "inference".to_string(),
                canonical_source: "a.md :: | R4 | 禁跳与例外".to_string(),
            },
            SymbolRule {
                id: "CR4".to_string(),
                namespace: "coherence".to_string(),
                canonical_source: "b.md :: **CR4（降级）**".to_string(),
            },
        ],
        guards: vec![SymbolGuard {
            document: "b.md".to_string(),
            forbidden: "inference".to_string(),
            pattern: r"\*\*R[1-8]（|`(?:FR-|)R[1-8]".to_string(),
            require_all: vec!["CR4".to_string()],
        }],
    };
    let mut docs = std::collections::BTreeMap::new();
    docs.insert("a.md".to_string(), "| R4 | 禁跳与例外".to_string());
    docs.insert("b.md".to_string(), "**CR4（降级）**".to_string());
    expect(
        symbol_violations(&probe, &docs).is_empty(),
        "符号命名空间正向探针",
        &mut failures,
    );
    let mut dirty_docs = docs.clone();
    dirty_docs.insert(
        "b.md".to_string(),
        "**CR4（降级）** 与 **R4（禁跳）** 不同".to_string(),
    );
    expect(
        symbol_violations(&probe, &dirty_docs)
            .iter()
            .any(|item| item.contains("越界命名空间")),
        "裸 R4 越界负向探针",
        &mut failures,
    );
    let broken = SymbolTable {
        rules: vec![
            SymbolRule {
                id: "R4".to_string(),
                namespace: "inference".to_string(),
                canonical_source: "a.md :: 不存在的锚点".to_string(),
            },
            probe.rules[1].clone(),
        ],
        guards: probe.guards.clone(),
    };
    expect(
        symbol_violations(&broken, &docs)
            .iter()
            .any(|item| item.contains("规范锚点未命中")),
        "符号锚点缺失负向探针",
        &mut failures,
    );

    // 判据蕴含字段负向自检（ADR-101 支柱五）。
    let checks = vec![CheckBlock {
        number: 1,
        checked: true,
        block: "覆盖 FR-101（implies_fr=FR-101）".to_string(),
    }];
    expect(
        implies_fr_violations(&checks, &["101".to_string()].iter().cloned().collect()).is_empty(),
        "implies_fr 正向探针",
        &mut failures,
    );
    expect(
        implies_fr_violations(&checks, &std::collections::BTreeSet::new()).len() == 1,
        "implies_fr 幻影 FR 负向探针",
        &mut failures,
    );
    expect(
        implies_fr_violations(
            &[CheckBlock {
                number: 2,
                checked: true,
                block: concat!("implies_fr=FR-", "999（无正文引用）").to_string(),
            }],
            &["999".to_string()].iter().cloned().collect(),
        )
        .len()
            == 1,
        "implies_fr 正文不自洽负向探针",
        &mut failures,
    );

    // 原子提交门禁负向自检（ADR-101 支柱三）。
    let mut adr_map = std::collections::BTreeMap::new();
    adr_map.insert(1u32, PathBuf::from("docs/adr/ADR-001-x.md"));
    adr_map.insert(2u32, PathBuf::from("docs/adr/ADR-002-y.md"));
    expect(
        orphan_adr_ids(&adr_map, "见 ADR-001") == vec![2],
        "孤立 ADR 负向探针",
        &mut failures,
    );
    expect(
        orphan_adr_ids(&adr_map, "ADR-001 与 ADR-002").is_empty(),
        "孤立 ADR 正向探针",
        &mut failures,
    );
    let mut src = std::collections::BTreeMap::new();
    src.insert("a.rs".to_string(), concat!("// FR-", "999").to_string());
    expect(
        phantom_fr_in_source(&src, &["101".to_string()].iter().cloned().collect())
            == vec![concat!("a.rs:FR-", "999").to_string()],
        "幻影 FR 负向探针",
        &mut failures,
    );
    src.insert("a.rs".to_string(), "// FR-101".to_string());
    expect(
        phantom_fr_in_source(&src, &["101".to_string()].iter().cloned().collect()).is_empty(),
        "幻影 FR 正向探针",
        &mut failures,
    );
    src.insert("a.rs".to_string(), "// NFR-215".to_string());
    expect(
        phantom_fr_in_source(&src, &["101".to_string()].iter().cloned().collect()).is_empty(),
        "NFR 前缀不误报探针",
        &mut failures,
    );

    if !failures.is_empty() {
        for item in &failures {
            println!("FAIL {item}");
        }
        return Ok(1);
    }
    println!("selftest: OK");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::{
        Context, delegate, delegate_subcommand, fr_hits, is_known_delegate_subcommand, spec_fr_ids,
    };

    /// FR 命中：并列（`FR-606／203／729`）与区间（`FR-725—729`）都要展开。
    ///
    /// 004 账本的 `fr_scope` 与闭合判定都依赖这套展开口径；口径漂移会让“承接了某个
    /// FR 却没被识别”表现为假红（CE-005 复盘）。
    #[test]
    fn fr_hits_expands_composites_and_ranges() {
        let hits = fr_hits("- [ ] ZA-024（FR-606／203／729／845）N 域安全：\n");
        for ident in ["606", "203", "729", "845"] {
            assert!(hits.contains_key(ident), "并列应展开 {ident}：{hits:?}");
        }
        assert!(!hits.contains_key("607"), "相邻编号不得被臆造：{hits:?}");

        let hits = fr_hits("- ZA-012（FR-725—729／743）B 域工具系统\n");
        for ident in ["725", "726", "727", "728", "729", "743"] {
            assert!(hits.contains_key(ident), "区间应展开 {ident}：{hits:?}");
        }
        assert!(!hits.contains_key("730"), "区间右端之外不得展开：{hits:?}");
    }

    /// FR 全集解析只认行首 `FR-NNN` 定义，不把正文引用当定义。
    #[test]
    fn spec_fr_ids_reads_definitions_only() {
        let spec = "- **FR-101** 会话创建 …\n- 见 FR-102 的说明（正文引用，不是定义）\n- **FR-103** 任务列表\n";
        let ids = spec_fr_ids(spec);
        assert!(ids.contains("101") && ids.contains("103"), "{ids:?}");
        assert!(!ids.contains("102"), "正文引用不得算定义：{ids:?}");
    }

    #[test]
    fn rust_delegate_form_accepts_registered_subcommands() {
        for subcmd in [
            "traceability",
            "counts",
            "knowing-first",
            "adr-limits",
            "docs-style",
            "i18n-po",
            "check-actions",
            "workflows",
            "standards-baseline",
        ] {
            assert!(
                is_known_delegate_subcommand(subcmd),
                "delegate:rust:{subcmd} 应被登记"
            );
        }
    }

    #[test]
    fn rust_delegate_form_rejects_unregistered_subcommand() {
        assert!(!is_known_delegate_subcommand("deploy"));
        assert!(!is_known_delegate_subcommand("check-eol"));
    }

    #[test]
    fn legacy_delegate_mapping_is_preserved_for_script_names() {
        assert_eq!(delegate_subcommand("check_counts.py"), Some("counts"));
        assert_eq!(delegate_subcommand("traceability.py"), Some("traceability"));
        assert_eq!(delegate_subcommand("check-eol.py"), None);
    }

    #[test]
    fn rust_delegate_with_unregistered_subcommand_fails_without_spawning() {
        let root = std::path::Path::new(".");
        let mut ctx = Context::new(
            root,
            "pre",
            std::path::Path::new("specs/001-whcode-harness"),
        );
        let (ok, detail) = delegate(&mut ctx, "rust:deploy", &[]);
        assert!(!ok);
        assert!(detail.contains("未登记"), "detail={detail}");
    }

    #[test]
    fn legacy_delegate_with_missing_script_fails_instead_of_passing() {
        let root = std::path::Path::new(".");
        let mut ctx = Context::new(
            root,
            "pre",
            std::path::Path::new("specs/001-whcode-harness"),
        );
        let (ok, detail) = delegate(&mut ctx, "check_counts.py", &[]);
        assert!(!ok);
        assert!(detail.contains("不存在"), "detail={detail}");
    }

    #[test]
    fn legacy_delegate_rejects_illegal_script_names() {
        let root = std::path::Path::new(".");
        let mut ctx = Context::new(
            root,
            "pre",
            std::path::Path::new("specs/001-whcode-harness"),
        );
        let (ok, detail) = delegate(&mut ctx, "../evil.py", &[]);
        assert!(!ok);
        assert!(detail.contains("非法"), "detail={detail}");
    }
}
