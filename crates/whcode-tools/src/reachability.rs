//! # 延迟工具 schema 与工具可达性（z.B.012／FR-810）
//!
//! 对齐面：4.2.0 基线的 ToolSearch／DeferredToolCall 请求投影。净室复刻：只读行为规格与
//! 结构证据，不复制上游代码、品牌资产与文案。已核验的上游证据（commit
//! `82a618d43999f50b22115cfba5d602ec2c6b9e8b`，2026-12-22 实读；路径与结论见 004
//! 账本的 `inventory/` 盘点卡 z.B.012）：
//!
//! - 上游 CLI 包的设计规格 `docs/design/v2/tool/19-tool-search.md`：矩阵 z.B.012 登记的上游
//!   路径在该 commit 中不存在，实际规格在单数 `tool/` 目录；
//! - 契约 `packages/contracts/src/tools/deferred-tool-call.ts`；
//! - 核心 `packages/core/src/tool/deferred-call.ts`。
//!
//! 不写上游源码克隆的本地路径：那是本机研究证据，不入库（G5-06 品牌禁令；克隆路径以
//! `local/` 与 commit 指向，见 `inventory` 卡片）。
//!
//! 本模块只做纯决策，不发送请求、不写历史、不持有全局状态：
//!
//! - [`ReachabilitySnapshot`]：一次请求里哪些工具带完整 schema、哪些只公告名称；
//! - [`parse_search_query`]／[`search_tools`]：搜索 query 的解析与有界匹配；
//! - [`resolve_deferred_call`]：包装入参的严格解析与目标裁决。
//!
//! 执行副作用（权限、Hook、超时、结果登记）仍归 `whcode-app`；本模块不递归执行目标工具，
//! 也不替代普通执行的参数校验。
//!
//! 有界性（NFR-215）：工具数、名称长度、query 长度与词项数、结果数、包装入参字节数均有
//! 上限；超限一律显式错误或截断标记，不无界累积。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use whcode_domain::WhError;

use crate::registry::{
    ParamType, SideEffectScope, Tool, ToolDescriptor, ToolOutput, ToolParameter, ToolRegistry,
};

/// 搜索控制入口的规范名（常驻，不可被包装转发）。
pub const TOOL_SEARCH_NAME: &str = "ToolSearch";
/// 延迟调用包装入口的规范名（常驻，不可被包装转发）。
pub const DEFERRED_TOOL_CALL_NAME: &str = "DeferredToolCall";

/// 单次请求工具目录的条目上限（含常驻、延迟与控制入口）。
pub const MAX_REACHABILITY_TOOLS: usize = 256;
/// 工具名长度上限（字符）。
pub const MAX_TOOL_NAME_CHARS: usize = 128;
/// 搜索 query 长度上限（字符）。
pub const MAX_SEARCH_QUERY_CHARS: usize = 512;
/// 搜索词项上限（可选词与必选词合计）。
pub const MAX_SEARCH_TERMS: usize = 16;
/// 搜索 hint 参与匹配的字符上限（超出部分不参与打分）。
pub const MAX_SEARCH_HINT_CHARS: usize = 200;
/// 关键词搜索的默认结果数。
pub const DEFAULT_SEARCH_RESULTS: usize = 5;
/// 关键词搜索的结果数硬上限。
pub const MAX_SEARCH_RESULTS: usize = 50;
/// `DeferredToolCall` 内层 `input` 的序列化字节上限。
pub const MAX_DEFERRED_INPUT_BYTES: usize = 64 * 1024;

fn invalid(message: impl Into<String>) -> WhError {
    WhError::invalid_state(message.into())
}

fn validate_tool_name(name: &str, field: &str) -> Result<(), WhError> {
    if name.is_empty() {
        return Err(invalid(format!("{field}不能为空")));
    }
    if name.chars().count() > MAX_TOOL_NAME_CHARS {
        return Err(invalid(format!(
            "{field}超过 {MAX_TOOL_NAME_CHARS} 字符上限"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(invalid(format!("{field}不得包含控制字符")));
    }
    Ok(())
}

/// 工具在本请求中的可达性分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachabilityKind {
    /// 常驻：完整 schema 随请求发送，可直接调用。
    Resident,
    /// 延迟：未发现时只公告名称，发现后发送 schema，经 `DeferredToolCall` 调用。
    Deferred,
    /// 搜索控制入口（ToolSearch／DeferredToolCall 等）：常驻且不可被包装转发。
    Control,
}

impl ReachabilityKind {
    /// 稳定字符串形式（事件与展示用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resident => "resident",
            Self::Deferred => "deferred",
            Self::Control => "control",
        }
    }
}

/// 单个工具的可达性条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachabilityEntry {
    /// 稳定工具名。
    pub name: String,
    /// 分类。
    pub kind: ReachabilityKind,
    /// 本请求是否携带完整 schema（常驻与控制入口恒真；延迟工具取决于是否已发现）。
    pub schema_included: bool,
}

/// 常驻名单与控制入口名单（同一工具不得同时登记）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReachabilityPolicy {
    resident: BTreeSet<String>,
    control: BTreeSet<String>,
}

impl ReachabilityPolicy {
    /// 空策略：注册表中全部工具按延迟处理。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记常驻工具名。
    ///
    /// # Errors
    ///
    /// 名称为空、超长、含控制字符，与既有名单重复，或名单超过
    /// [`MAX_REACHABILITY_TOOLS`] 时返回 `invalid_state`。
    pub fn add_resident(&mut self, names: &[&str]) -> Result<(), WhError> {
        self.add_names(names, false)
    }

    /// 登记搜索控制入口名。
    ///
    /// # Errors
    ///
    /// 同 [`ReachabilityPolicy::add_resident`]。
    pub fn add_control(&mut self, names: &[&str]) -> Result<(), WhError> {
        self.add_names(names, true)
    }

    fn add_names(&mut self, names: &[&str], control: bool) -> Result<(), WhError> {
        let field = if control {
            "控制入口名"
        } else {
            "常驻工具名"
        };
        let mut pending = BTreeSet::new();
        for name in names {
            validate_tool_name(name, field)?;
            pending.insert((*name).to_string());
        }
        let (same, other) = if control {
            (&self.control, &self.resident)
        } else {
            (&self.resident, &self.control)
        };
        if let Some(duplicate) = pending
            .iter()
            .find(|name| same.contains(*name) || other.contains(*name))
        {
            return Err(invalid(format!("工具名重复登记：{duplicate}")));
        }
        if same.len() + pending.len() > MAX_REACHABILITY_TOOLS {
            return Err(invalid(format!(
                "可达性名单超过 {MAX_REACHABILITY_TOOLS} 项上限"
            )));
        }
        if control {
            self.control.extend(pending);
        } else {
            self.resident.extend(pending);
        }
        Ok(())
    }

    /// 常驻名单（只读）。
    #[must_use]
    pub fn resident_names(&self) -> &BTreeSet<String> {
        &self.resident
    }

    /// 控制入口名单（只读）。
    #[must_use]
    pub fn control_names(&self) -> &BTreeSet<String> {
        &self.control
    }
}

/// 一次请求的工具可达性快照（有界、确定性、按名称升序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachabilitySnapshot {
    entries: Vec<ReachabilityEntry>,
    announced: Vec<String>,
    deferred_total: usize,
    /// 目录外工具（MCP 等）的名称与描述：只参与分类与搜索，不参与 provider 投影
    /// （它们的 schema 由各自的清单来源提供）。
    external_descriptions: BTreeMap<String, String>,
}

/// 注册表之外的工具条目（MCP 工具等）：名字与检索用描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalTool {
    /// 工具名（已按 MCP 命名规则规范化）。
    pub name: String,
    /// 面向模型的描述（检索语料；长度有界由调用方负责）。
    pub description: String,
}

impl ReachabilitySnapshot {
    /// 由注册表、策略与已发现集合计算快照。
    ///
    /// 已发现集合按“与当前延迟工具目录求交集”处理：未注册或非常驻名被忽略；
    /// 常驻与控制入口不受发现集合影响。
    ///
    /// # Errors
    ///
    /// 注册表条目或发现集合超过 [`MAX_REACHABILITY_TOOLS`] 时返回 `invalid_state`。
    pub fn build(
        registry: &ToolRegistry,
        policy: &ReachabilityPolicy,
        discovered: &BTreeSet<String>,
    ) -> Result<Self, WhError> {
        Self::build_with_external(registry, policy, discovered, &[])
    }

    /// 同 [`ReachabilitySnapshot::build`]，但把注册表之外的工具（MCP 工具）并入目录。
    ///
    /// 外部条目默认按延迟处理（上游“MCP 默认延迟”），除非策略显式把它们登记为常驻
    /// 或控制入口；它们与注册表名重名、彼此重名或使总条目越界都会被拒绝。
    ///
    /// # Errors
    ///
    /// 条目总数超过 [`MAX_REACHABILITY_TOOLS`]、外部条目重名或与注册表重名时返回
    /// `invalid_state`。
    pub fn build_with_external(
        registry: &ToolRegistry,
        policy: &ReachabilityPolicy,
        discovered: &BTreeSet<String>,
        external: &[ExternalTool],
    ) -> Result<Self, WhError> {
        if registry.len() + external.len() > MAX_REACHABILITY_TOOLS {
            return Err(invalid(format!(
                "工具目录超过 {MAX_REACHABILITY_TOOLS} 项上限（{} + {}）",
                registry.len(),
                external.len()
            )));
        }
        if discovered.len() > MAX_REACHABILITY_TOOLS {
            return Err(invalid(format!(
                "已发现集合超过 {MAX_REACHABILITY_TOOLS} 项上限"
            )));
        }
        let mut entries = Vec::with_capacity(registry.len() + external.len());
        let mut announced = Vec::new();
        let mut deferred_total = 0usize;
        let mut external_descriptions: BTreeMap<String, String> = BTreeMap::new();
        let mut push_entry = |name: &str, hint: Option<&str>| -> Result<(), WhError> {
            let kind = if policy.control.contains(name) {
                ReachabilityKind::Control
            } else if policy.resident.contains(name) {
                ReachabilityKind::Resident
            } else {
                ReachabilityKind::Deferred
            };
            let mut schema_included = true;
            if kind == ReachabilityKind::Deferred {
                deferred_total += 1;
                schema_included = discovered.contains(name);
                if !schema_included {
                    announced.push(name.to_string());
                }
            }
            entries.push(ReachabilityEntry {
                name: name.to_string(),
                kind,
                schema_included,
            });
            if let Some(hint) = hint {
                external_descriptions.insert(name.to_string(), hint.to_string());
            }
            Ok(())
        };
        // 重名检查先于闭包创建：闭包捕获 `external_descriptions` 的可变借用，
        // 之后再读它会冲突。
        let mut seen: BTreeSet<&str> = registry
            .descriptors()
            .iter()
            .map(|descriptor| descriptor.name)
            .collect();
        for tool in external {
            if !seen.insert(tool.name.as_str()) {
                return Err(invalid(format!(
                    "外部工具重名或与注册表工具重名：{}",
                    tool.name
                )));
            }
        }
        for descriptor in registry.descriptors() {
            push_entry(descriptor.name, None)?;
        }
        for tool in external {
            push_entry(&tool.name, Some(&tool.description))?;
        }
        // 合并后统一按名称升序（两条来源各自有序，合并后仍需全序供二分查找）。
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Self {
            entries,
            announced,
            deferred_total,
            external_descriptions,
        })
    }

    /// 全部条目（按名称升序）。
    #[must_use]
    pub fn entries(&self) -> &[ReachabilityEntry] {
        &self.entries
    }

    /// 按名称取条目（二分查找；条目数有界）。
    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&ReachabilityEntry> {
        self.entries
            .binary_search_by(|entry| entry.name.as_str().cmp(name))
            .ok()
            .map(|index| &self.entries[index])
    }

    /// 延迟工具总数（含已发现）。
    #[must_use]
    pub fn deferred_total(&self) -> usize {
        self.deferred_total
    }

    /// 只公告名称、尚未发现的延迟工具（按名称升序）。
    #[must_use]
    pub fn announced_names(&self) -> &[String] {
        &self.announced
    }

    /// 本请求携带完整 schema 的工具名（按名称升序）。
    #[must_use]
    pub fn schema_included_names(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|entry| entry.schema_included)
            .map(|entry| entry.name.as_str())
            .collect()
    }

    /// 该工具是否属于延迟分类（含已发现）。
    #[must_use]
    pub fn is_deferred(&self, name: &str) -> bool {
        self.entry(name)
            .is_some_and(|entry| entry.kind == ReachabilityKind::Deferred)
    }

    /// 该控制入口是否已在目录中且可用。
    #[must_use]
    pub fn has_control(&self, name: &str) -> bool {
        self.entry(name)
            .is_some_and(|entry| entry.kind == ReachabilityKind::Control && entry.schema_included)
    }

    /// 本请求的 provider 工具清单：只含携带 schema 的工具，顺序与注册表清单一致。
    #[must_use]
    pub fn provider_tools(&self, registry: &ToolRegistry) -> Vec<Value> {
        let manifest = registry.provider_manifest();
        let by_name: BTreeMap<&str, &Value> = manifest
            .iter()
            .filter_map(|tool| {
                let function = tool.get("function")?;
                let name = function.get("name")?.as_str()?;
                Some((name, tool))
            })
            .collect();
        self.entries
            .iter()
            .filter(|entry| entry.schema_included)
            .filter_map(|entry| by_name.get(entry.name.as_str()).map(|tool| (*tool).clone()))
            .collect()
    }
}

/// 解析后的搜索 query。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolSearchQuery {
    /// `select:A,B`：按名称精确选择，保持给序并去重。
    Select(Vec<String>),
    /// 关键词搜索：`terms` 参与排序，`required`（`+term`）必须命中。
    Keywords {
        /// 可选词（小写）。
        terms: Vec<String>,
        /// 必选词（小写）。
        required: Vec<String>,
    },
}

/// 解析搜索 query（正则表达式不支持，特殊字符按字面处理）。
///
/// # Errors
///
/// query 为空、超过 [`MAX_SEARCH_QUERY_CHARS`]、`select:` 后无名称、名称非法，
/// 或词项超过 [`MAX_SEARCH_TERMS`] 时返回 `invalid_state`。
pub fn parse_search_query(input: &str) -> Result<ToolSearchQuery, WhError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(invalid("搜索 query 不能为空"));
    }
    if trimmed.chars().count() > MAX_SEARCH_QUERY_CHARS {
        return Err(invalid(format!(
            "搜索 query 超过 {MAX_SEARCH_QUERY_CHARS} 字符上限"
        )));
    }
    if let Some(rest) = trimmed.strip_prefix("select:") {
        let mut names: Vec<String> = Vec::new();
        for part in rest.split(',') {
            let name = part.trim();
            if name.is_empty() {
                continue;
            }
            validate_tool_name(name, "select 工具名")?;
            if !names.iter().any(|existing| existing == name) {
                if names.len() == MAX_REACHABILITY_TOOLS {
                    return Err(invalid(format!(
                        "select 名称超过 {MAX_REACHABILITY_TOOLS} 项上限"
                    )));
                }
                names.push(name.to_string());
            }
        }
        if names.is_empty() {
            return Err(invalid("select: 后必须至少一个工具名"));
        }
        return Ok(ToolSearchQuery::Select(names));
    }
    let mut terms: Vec<String> = Vec::new();
    let mut required: Vec<String> = Vec::new();
    for raw in trimmed.split_whitespace() {
        let (term, is_required) = match raw.strip_prefix('+') {
            Some(rest) => (rest, true),
            None => (raw, false),
        };
        if term.is_empty() {
            continue;
        }
        let lower = term.to_lowercase();
        if terms.contains(&lower) || required.contains(&lower) {
            continue;
        }
        if terms.len() + required.len() >= MAX_SEARCH_TERMS {
            return Err(invalid(format!("搜索词项超过 {MAX_SEARCH_TERMS} 项上限")));
        }
        if is_required {
            required.push(lower);
        } else {
            terms.push(lower);
        }
    }
    if terms.is_empty() && required.is_empty() {
        return Err(invalid("搜索 query 不含有效词项"));
    }
    Ok(ToolSearchQuery::Keywords { terms, required })
}

/// 搜索命中（`score` 越大越靠前；名称精确选择固定为 `u32::MAX`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSearchHit {
    /// 工具名。
    pub name: String,
    /// 匹配得分。
    pub score: u32,
}

/// 搜索结果（有界）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSearchOutcome {
    /// 命中列表（稳定排序）。
    pub matches: Vec<ToolSearchHit>,
    /// 当前目录中的延迟工具总数（含已发现）。
    pub total_deferred_tools: usize,
    /// 关键词搜索是否因结果上限而被截断（`select:` 不截断，恒为 `false`）。
    pub truncated: bool,
}

fn match_score(term: &str, name: &str, hint: &str, description: &str) -> u32 {
    if name == term {
        100
    } else if name.contains(term) {
        40
    } else if hint.contains(term) {
        20
    } else if description.contains(term) {
        10
    } else {
        0
    }
}

/// 执行搜索：`select:` 在完整目录（含常驻）内精确选择；关键词只搜**尚未发现**的延迟工具。
///
/// 关键词结果的 `max_results` 先取默认值 [`DEFAULT_SEARCH_RESULTS`]，再按
/// [`MAX_SEARCH_RESULTS`] 收口；`select:` 的结果上限由目录上限
/// [`MAX_REACHABILITY_TOOLS`] 保证，不受 `max_results` 影响。
#[must_use]
pub fn search_tools(
    registry: &ToolRegistry,
    snapshot: &ReachabilitySnapshot,
    hints: &BTreeMap<String, String>,
    query: &ToolSearchQuery,
    max_results: Option<usize>,
) -> ToolSearchOutcome {
    match query {
        ToolSearchQuery::Select(names) => {
            let mut matches = Vec::new();
            for name in names {
                if snapshot.entry(name).is_some()
                    && !matches.iter().any(|hit: &ToolSearchHit| hit.name == *name)
                {
                    matches.push(ToolSearchHit {
                        name: name.clone(),
                        score: u32::MAX,
                    });
                }
            }
            ToolSearchOutcome {
                matches,
                total_deferred_tools: snapshot.deferred_total,
                truncated: false,
            }
        }
        ToolSearchQuery::Keywords { terms, required } => {
            let limit = max_results
                .unwrap_or(DEFAULT_SEARCH_RESULTS)
                .min(MAX_SEARCH_RESULTS);
            let mut hits = Vec::new();
            for entry in snapshot
                .entries
                .iter()
                .filter(|entry| entry.kind == ReachabilityKind::Deferred && !entry.schema_included)
            {
                // 注册表工具取自身描述；外部（MCP）工具用清单登记的描述。
                // 两者都拿不到即无法检索，跳过而不是凭空命中。
                let description = match registry.get(&entry.name) {
                    Some(tool) => tool.descriptor().description,
                    None => match snapshot.external_descriptions.get(&entry.name) {
                        Some(description) => description.as_str(),
                        None => continue,
                    },
                };
                let name = entry.name.to_lowercase();
                let hint = hints.get(&entry.name).map_or_else(String::new, |hint| {
                    hint.chars()
                        .take(MAX_SEARCH_HINT_CHARS)
                        .collect::<String>()
                        .to_lowercase()
                });
                let description = description.to_lowercase();
                let mut score = 0u32;
                let mut required_ok = true;
                for term in required {
                    let term_score = match_score(term, &name, &hint, &description);
                    if term_score == 0 {
                        required_ok = false;
                        break;
                    }
                    score = score.saturating_add(term_score);
                }
                if !required_ok {
                    continue;
                }
                for term in terms {
                    score = score.saturating_add(match_score(term, &name, &hint, &description));
                }
                if score == 0 {
                    continue;
                }
                hits.push(ToolSearchHit {
                    name: entry.name.clone(),
                    score,
                });
            }
            hits.sort_by(|left, right| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.name.cmp(&right.name))
            });
            let truncated = hits.len() > limit;
            hits.truncate(limit);
            ToolSearchOutcome {
                matches: hits,
                total_deferred_tools: snapshot.deferred_total,
                truncated,
            }
        }
    }
}

/// 已裁决的延迟调用：外层身份仍是 `DeferredToolCall`，内层是真实目标名称与参数。
#[derive(Debug, Clone, PartialEq)]
pub struct DeferredToolCall {
    name: String,
    input: Value,
}

impl DeferredToolCall {
    /// 目标工具名。
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 目标工具参数（已确认是 JSON 对象）。
    #[must_use]
    pub fn input(&self) -> &Value {
        &self.input
    }

    /// 模型调用包装标记（历史与投影据此还原外层身份）。
    #[must_use]
    pub const fn wrapper_name(&self) -> &'static str {
        DEFERRED_TOOL_CALL_NAME
    }
}

/// 延迟调用被拒绝的稳定类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferredCallRejection {
    /// 本请求未提供可用的 `DeferredToolCall` 控制入口。
    Unavailable,
    /// 包装入参不是严格的 `{name: string, input: object}`。
    InvalidInput,
    /// 目标名称不在本请求工具目录中。
    UnknownTool,
    /// 目标是常驻或控制入口：应直接调用，不能经包装转发。
    NotDeferred,
}

impl DeferredCallRejection {
    /// 稳定错误码（事件与测试用）。
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "deferred_unavailable",
            Self::InvalidInput => "deferred_invalid_input",
            Self::UnknownTool => "deferred_unknown_tool",
            Self::NotDeferred => "deferred_not_deferred",
        }
    }

    /// 面向模型的说明（固定文案，不插值模型输入）。
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "本请求未提供 DeferredToolCall：请按普通工具调用执行。",
            Self::InvalidInput => {
                "DeferredToolCall 入参非法：必须是 {name: string, input: object}，且只允许这两个字段。"
            }
            Self::UnknownTool => "目标工具不在本请求的工具目录中：请先确认工具名或改用普通调用。",
            Self::NotDeferred => {
                "目标工具不是延迟工具：请直接调用；DeferredToolCall 只接受延迟加载的工具。"
            }
        }
    }
}

impl std::fmt::Display for DeferredCallRejection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

/// 严格解析并裁决一次延迟调用。
///
/// 判定顺序：控制入口可用 → 入参形状 → 目标存在 → 目标是延迟工具。
/// 通过后返回的目标调用复用普通执行的调度、校验、权限与结果登记；本函数不执行目标。
///
/// # Errors
///
/// 按 [`DeferredCallRejection`] 的四个类别拒绝；入参 `input` 的序列化字节数超过
/// [`MAX_DEFERRED_INPUT_BYTES`] 归 `InvalidInput`。
pub fn resolve_deferred_call(
    snapshot: &ReachabilitySnapshot,
    arguments: &Value,
) -> Result<DeferredToolCall, DeferredCallRejection> {
    if !snapshot.has_control(DEFERRED_TOOL_CALL_NAME) {
        return Err(DeferredCallRejection::Unavailable);
    }
    let Some(object) = arguments.as_object() else {
        return Err(DeferredCallRejection::InvalidInput);
    };
    if object.len() != 2 || !object.contains_key("name") || !object.contains_key("input") {
        return Err(DeferredCallRejection::InvalidInput);
    }
    let Some(name) = object.get("name").and_then(Value::as_str) else {
        return Err(DeferredCallRejection::InvalidInput);
    };
    if name.is_empty()
        || name.chars().count() > MAX_TOOL_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(DeferredCallRejection::InvalidInput);
    }
    let Some(input) = object.get("input") else {
        return Err(DeferredCallRejection::InvalidInput);
    };
    if !input.is_object() {
        return Err(DeferredCallRejection::InvalidInput);
    }
    let Ok(serialized) = serde_json::to_string(input) else {
        return Err(DeferredCallRejection::InvalidInput);
    };
    if serialized.len() > MAX_DEFERRED_INPUT_BYTES {
        return Err(DeferredCallRejection::InvalidInput);
    }
    let Some(entry) = snapshot.entry(name) else {
        return Err(DeferredCallRejection::UnknownTool);
    };
    if entry.kind != ReachabilityKind::Deferred {
        return Err(DeferredCallRejection::NotDeferred);
    }
    Ok(DeferredToolCall {
        name: name.to_string(),
        input: input.clone(),
    })
}

/// 搜索控制入口的模型可见参数（`query` 必填、`max_results` 可选）。
///
/// 与上游同口径：`query` 为关键词、`+required` 或 `select:A,B`；`max_results` 缺省
/// [`DEFAULT_SEARCH_RESULTS`]，上限 [`MAX_SEARCH_RESULTS`]，参数由执行层再校验。
#[must_use]
pub fn search_parameters() -> Vec<ToolParameter> {
    vec![
        ToolParameter {
            name: "query",
            kind: ParamType::String,
            required: true,
            description: "搜索词：空格分隔关键词、+前缀表示必含、select:名称[,名称…] 精确选择。不支持正则。",
        },
        ToolParameter {
            name: "max_results",
            kind: ParamType::Integer,
            required: false,
            description: "关键词搜索的结果数（默认 5，上限 50）；select 精确选择不受此限。",
        },
    ]
}

/// 包装调用的模型可见参数（严格 `{name, input}`）。
#[must_use]
pub fn deferred_call_parameters() -> Vec<ToolParameter> {
    vec![
        ToolParameter {
            name: "name",
            kind: ParamType::String,
            required: true,
            description: "目标工具名（必须是本请求的延迟工具；常驻工具请直接调用）。",
        },
        ToolParameter {
            name: "input",
            kind: ParamType::Object,
            required: true,
            description: "目标工具的入参对象，按其已在上下文中展开的 schema 填写。",
        },
    ]
}

/// `ToolSearch` 控制入口（模型可见的搜索工具）。
///
/// 真正的搜索需要工具目录与发现状态，只能由 turn 循环分派；本实现是注册表占位，
/// 直达工具层时显式失败（与 `verify_goal` 同一约定，不伪造结果）。
#[derive(Debug)]
pub struct ToolSearchControl;

impl Tool for ToolSearchControl {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: TOOL_SEARCH_NAME,
            description: "在这个请求里查找暂未加载的延迟工具：按关键词或 select:名称 精确选择。\
                 返回命中的工具定义后即可用 DeferredToolCall 调用；已加载与常驻工具无需搜索。\
                 不支持正则。",
            parameters: search_parameters(),
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(
        &self,
        _workspace: &std::path::Path,
        _arguments: &Value,
    ) -> Result<ToolOutput, WhError> {
        Err(WhError::invalid_state(
            "ToolSearch 需在 turn 循环内执行（搜索工具目录并更新发现集合）；直达工具层不可用",
        ))
    }
}

/// `DeferredToolCall` 控制入口（包装执行延迟工具）。
///
/// 目标执行必须复用普通调度的权限、审批、Hook 与结果登记，因此由 turn 循环解包分派；
/// 本实现是注册表占位，直达工具层时显式失败（不执行目标、不伪造成功）。
#[derive(Debug)]
pub struct DeferredToolCallControl;

impl Tool for DeferredToolCallControl {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: DEFERRED_TOOL_CALL_NAME,
            description: "执行一个已加载的延迟工具：name 为目标工具名，input 为其入参。\
                 只接受延迟工具；常驻与控制入口工具请直接调用。包装不改变目标工具的参数校验、\
                 权限、审批与结果格式。",
            parameters: deferred_call_parameters(),
            side_effect_scope: SideEffectScope::SessionState,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(
        &self,
        _workspace: &std::path::Path,
        _arguments: &Value,
    ) -> Result<ToolOutput, WhError> {
        Err(WhError::invalid_state(
            "DeferredToolCall 需在 turn 循环内执行（解包后复用普通工具调度）；直达工具层不可用",
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::registry::{SideEffectScope, Tool, ToolDescriptor, ToolOutput, ToolParameter};

    struct StubTool {
        descriptor: ToolDescriptor,
    }

    impl Tool for StubTool {
        fn descriptor(&self) -> ToolDescriptor {
            self.descriptor.clone()
        }

        fn execute(&self, _workspace: &Path, _arguments: &Value) -> Result<ToolOutput, WhError> {
            Ok(ToolOutput::text("ok".to_string(), false))
        }
    }

    fn stub(name: &'static str, description: &'static str) -> Arc<dyn Tool> {
        Arc::new(StubTool {
            descriptor: ToolDescriptor {
                name,
                description,
                parameters: Vec::<ToolParameter>::new(),
                side_effect_scope: SideEffectScope::ReadOnly,
                timeout_ms: None,
                output_schema: None,
            },
        })
    }

    fn registry(tools: &[(&'static str, &'static str)]) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        for (name, description) in tools {
            registry
                .register(stub(name, description))
                .expect("注册桩工具");
        }
        registry
    }

    fn policy(resident: &[&str], control: &[&str]) -> ReachabilityPolicy {
        let mut policy = ReachabilityPolicy::new();
        policy.add_resident(resident).expect("常驻名单");
        policy.add_control(control).expect("控制入口名单");
        policy
    }

    fn names(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn hints(values: &[(&str, &str)]) -> BTreeMap<String, String> {
        values
            .iter()
            .map(|(name, hint)| ((*name).to_string(), (*hint).to_string()))
            .collect()
    }

    fn standard_registry() -> ToolRegistry {
        registry(&[
            ("ToolSearch", "搜索延迟工具定义"),
            ("DeferredToolCall", "经包装调用一个延迟工具"),
            ("mcp__demo__lookup", "look up demo records"),
            ("read_file", "读取工作区文件"),
        ])
    }

    fn standard_snapshot(discovered: &BTreeSet<String>) -> ReachabilitySnapshot {
        ReachabilitySnapshot::build(
            &standard_registry(),
            &policy(&["read_file"], &[TOOL_SEARCH_NAME, DEFERRED_TOOL_CALL_NAME]),
            discovered,
        )
        .expect("快照")
    }

    #[test]
    fn snapshot_classifies_and_projects_schemas() {
        let snapshot = standard_snapshot(&names(&[]));
        let kinds: Vec<(&str, ReachabilityKind, bool)> = snapshot
            .entries()
            .iter()
            .map(|entry| (entry.name.as_str(), entry.kind, entry.schema_included))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("DeferredToolCall", ReachabilityKind::Control, true),
                ("ToolSearch", ReachabilityKind::Control, true),
                ("mcp__demo__lookup", ReachabilityKind::Deferred, false),
                ("read_file", ReachabilityKind::Resident, true),
            ]
        );
        assert_eq!(snapshot.deferred_total(), 1);
        assert_eq!(snapshot.announced_names(), ["mcp__demo__lookup"]);
        assert_eq!(
            snapshot.schema_included_names(),
            vec!["DeferredToolCall", "ToolSearch", "read_file"]
        );
        assert!(snapshot.is_deferred("mcp__demo__lookup"));
        assert!(!snapshot.is_deferred("read_file"));
        assert!(snapshot.has_control(TOOL_SEARCH_NAME));
        assert!(!snapshot.has_control("read_file"));
        assert_eq!(
            snapshot.provider_tools(&standard_registry()).len(),
            3,
            "只投影携带 schema 的工具"
        );
    }

    #[test]
    fn discovery_intersects_current_deferred_only() {
        let snapshot = standard_snapshot(&names(&["mcp__demo__lookup", "unknown", "read_file"]));
        let entry = snapshot.entry("mcp__demo__lookup").expect("条目");
        assert!(entry.schema_included, "已发现的延迟工具带 schema");
        assert!(snapshot.announced_names().is_empty());
        assert!(
            snapshot.entry("read_file").expect("条目").schema_included,
            "常驻工具不受发现集合影响"
        );
        assert!(snapshot.entry("unknown").is_none(), "未注册名被忽略");
    }

    #[test]
    fn snapshot_rejects_oversized_discovery_set() {
        let oversized: BTreeSet<String> = (0..=MAX_REACHABILITY_TOOLS)
            .map(|index| format!("tool-{index}"))
            .collect();
        let err = ReachabilitySnapshot::build(&standard_registry(), &policy(&[], &[]), &oversized)
            .expect_err("发现集合超限必须拒绝");
        assert!(err.message.contains("已发现集合"), "{}", err.message);
    }

    #[test]
    fn policy_rejects_invalid_duplicate_and_oversized_names() {
        let mut policy = ReachabilityPolicy::new();
        assert!(policy.add_resident(&[""]).is_err(), "空名拒绝");
        let long = "x".repeat(MAX_TOOL_NAME_CHARS + 1);
        assert!(policy.add_resident(&[long.as_str()]).is_err(), "超长拒绝");
        assert!(policy.add_resident(&["bad\nname"]).is_err(), "控制字符拒绝");
        policy.add_resident(&["read_file"]).expect("首次登记");
        assert!(
            policy.add_control(&["read_file"]).is_err(),
            "同一工具不得同时登记为常驻与控制入口"
        );
        let many: Vec<String> = (0..=MAX_REACHABILITY_TOOLS)
            .map(|index| format!("tool-{index}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(policy.add_control(&refs).is_err(), "名单超限拒绝");
        assert_eq!(policy.resident_names().len(), 1, "失败不留下部分写入");
    }

    #[test]
    fn parse_select_dedupes_and_preserves_order() {
        assert_eq!(
            parse_search_query("select:B, A, B").expect("解析"),
            ToolSearchQuery::Select(vec!["B".to_string(), "A".to_string()])
        );
        assert_eq!(
            parse_search_query("  select:mcp__demo__lookup  ").expect("解析"),
            ToolSearchQuery::Select(vec!["mcp__demo__lookup".to_string()])
        );
    }

    #[test]
    fn parse_keywords_separates_required_and_folds_case() {
        assert_eq!(
            parse_search_query("Shell +Terminal execute shell").expect("解析"),
            ToolSearchQuery::Keywords {
                terms: vec!["shell".to_string(), "execute".to_string()],
                required: vec!["terminal".to_string()],
            }
        );
        assert_eq!(
            parse_search_query("+a +b").expect("解析"),
            ToolSearchQuery::Keywords {
                terms: Vec::new(),
                required: vec!["a".to_string(), "b".to_string()],
            }
        );
    }

    #[test]
    fn parse_rejects_empty_oversized_and_malformed_queries() {
        for query in ["", "   ", "select:", "select: , ", "+", "  +  "] {
            assert!(parse_search_query(query).is_err(), "应拒绝：{query:?}");
        }
        let oversized = "x".repeat(MAX_SEARCH_QUERY_CHARS + 1);
        assert!(parse_search_query(&oversized).is_err(), "超长拒绝");
        let too_many_terms = (0..=MAX_SEARCH_TERMS)
            .map(|index| format!("t{index}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(parse_search_query(&too_many_terms).is_err(), "词项超限拒绝");
        let long_select = format!("select:{}", "x".repeat(MAX_TOOL_NAME_CHARS + 1));
        assert!(
            parse_search_query(&long_select).is_err(),
            "select 名超长拒绝"
        );
    }

    #[test]
    fn select_query_resolves_any_catalog_entry_without_result_cap() {
        let snapshot = standard_snapshot(&names(&[]));
        let query = parse_search_query("select:read_file,mcp__demo__lookup,missing").expect("解析");
        let outcome = search_tools(
            &standard_registry(),
            &snapshot,
            &BTreeMap::new(),
            &query,
            Some(1),
        );
        let matched: Vec<&str> = outcome
            .matches
            .iter()
            .map(|hit| hit.name.as_str())
            .collect();
        assert_eq!(
            matched,
            vec!["read_file", "mcp__demo__lookup"],
            "精确选择包含常驻工具、忽略未知名、不受 max_results 截断"
        );
        assert!(!outcome.truncated);
        assert_eq!(outcome.total_deferred_tools, 1);
    }

    #[test]
    fn keyword_search_only_searches_unloaded_deferred() {
        let registry = registry(&[
            ("shell", "run commands"),
            ("mcp__demo__loaded", "shell helper"),
            ("mcp__demo__shell_tool", "unrelated description"),
        ]);
        let snapshot = ReachabilitySnapshot::build(
            &registry,
            &policy(&["shell"], &[]),
            &names(&["mcp__demo__loaded"]),
        )
        .expect("快照");
        let query = parse_search_query("shell").expect("解析");
        let outcome = search_tools(
            &registry,
            &snapshot,
            &hints(&[("mcp__demo__shell_tool", "run shell commands")]),
            &query,
            None,
        );
        let matched: Vec<&str> = outcome
            .matches
            .iter()
            .map(|hit| hit.name.as_str())
            .collect();
        assert_eq!(
            matched,
            vec!["mcp__demo__shell_tool"],
            "常驻与已加载工具不参与关键词搜索"
        );
        assert_eq!(outcome.total_deferred_tools, 2, "总数含已发现");
    }

    #[test]
    fn keyword_search_required_terms_intersect_and_order_is_stable() {
        let registry = registry(&[
            ("alpha_tool", "beta feature"),
            ("beta_tool", "alpha feature"),
            ("gamma_tool", "alpha beta"),
        ]);
        let snapshot =
            ReachabilitySnapshot::build(&registry, &policy(&[], &[]), &names(&[])).expect("快照");
        let query = parse_search_query("+beta").expect("解析");
        let outcome = search_tools(&registry, &snapshot, &BTreeMap::new(), &query, None);
        let matched: Vec<(&str, u32)> = outcome
            .matches
            .iter()
            .map(|hit| (hit.name.as_str(), hit.score))
            .collect();
        assert_eq!(
            matched,
            vec![("beta_tool", 40), ("alpha_tool", 10), ("gamma_tool", 10)],
            "必选词交集 + 按得分降序、同分按名称升序"
        );

        let query = parse_search_query("+alpha +missing").expect("解析");
        let outcome = search_tools(&registry, &snapshot, &BTreeMap::new(), &query, None);
        assert!(outcome.matches.is_empty(), "必选词缺失即排除");
    }

    #[test]
    fn keyword_search_results_are_capped_and_marked() {
        let registry = registry(&[
            ("common_a", "common"),
            ("common_b", "common"),
            ("common_c", "common"),
            ("common_d", "common"),
            ("common_e", "common"),
        ]);
        let snapshot =
            ReachabilitySnapshot::build(&registry, &policy(&[], &[]), &names(&[])).expect("快照");
        let query = parse_search_query("common").expect("解析");
        let capped = search_tools(&registry, &snapshot, &BTreeMap::new(), &query, Some(2));
        assert_eq!(capped.matches.len(), 2);
        assert!(capped.truncated, "有剩余结果必须标记截断");
        let full = search_tools(&registry, &snapshot, &BTreeMap::new(), &query, None);
        assert_eq!(full.matches.len(), DEFAULT_SEARCH_RESULTS.min(5));
        assert!(!full.truncated);
        let hard_capped = search_tools(
            &registry,
            &snapshot,
            &BTreeMap::new(),
            &query,
            Some(usize::MAX),
        );
        assert!(hard_capped.matches.len() <= MAX_SEARCH_RESULTS, "硬上限");
    }

    #[test]
    fn resolve_accepts_deferred_target() {
        let snapshot = standard_snapshot(&names(&[]));
        let call = resolve_deferred_call(
            &snapshot,
            &json!({ "name": "mcp__demo__lookup", "input": { "q": "x" } }),
        )
        .expect("合法包装");
        assert_eq!(call.name(), "mcp__demo__lookup");
        assert_eq!(call.input(), &json!({ "q": "x" }));
        assert_eq!(call.wrapper_name(), DEFERRED_TOOL_CALL_NAME);
    }

    #[test]
    fn resolve_accepts_already_discovered_deferred_target() {
        let snapshot = standard_snapshot(&names(&["mcp__demo__lookup"]));
        resolve_deferred_call(
            &snapshot,
            &json!({ "name": "mcp__demo__lookup", "input": {} }),
        )
        .expect("已发现的延迟工具仍可经包装调用");
    }

    #[test]
    fn resolve_rejects_when_wrapper_not_available() {
        let snapshot = ReachabilitySnapshot::build(
            &standard_registry(),
            &policy(&["read_file"], &[TOOL_SEARCH_NAME]),
            &names(&[]),
        )
        .expect("快照");
        assert_eq!(
            resolve_deferred_call(&snapshot, &json!(null)),
            Err(DeferredCallRejection::Unavailable),
            "控制入口缺失先于入参校验"
        );
    }

    #[test]
    fn resolve_rejects_malformed_input() {
        let snapshot = standard_snapshot(&names(&[]));
        let oversized = json!({ "blob": "x".repeat(MAX_DEFERRED_INPUT_BYTES) });
        let long_name = "x".repeat(MAX_TOOL_NAME_CHARS + 1);
        let cases = [
            json!(null),
            json!([]),
            json!({}),
            json!({ "name": "mcp__demo__lookup" }),
            json!({ "input": {} }),
            json!({ "name": "mcp__demo__lookup", "input": {}, "extra": 1 }),
            json!({ "name": "", "input": {} }),
            json!({ "name": 1, "input": {} }),
            json!({ "name": long_name, "input": {} }),
            json!({ "name": "mcp__demo__lookup", "input": "text" }),
            json!({ "name": "mcp__demo__lookup", "input": oversized }),
        ];
        for case in cases {
            assert_eq!(
                resolve_deferred_call(&snapshot, &case),
                Err(DeferredCallRejection::InvalidInput),
                "应拒绝：{case}"
            );
        }
    }

    #[test]
    fn resolve_rejects_unknown_and_non_deferred_targets() {
        let snapshot = standard_snapshot(&names(&[]));
        assert_eq!(
            resolve_deferred_call(&snapshot, &json!({ "name": "missing", "input": {} })),
            Err(DeferredCallRejection::UnknownTool)
        );
        for name in ["read_file", TOOL_SEARCH_NAME, DEFERRED_TOOL_CALL_NAME] {
            assert_eq!(
                resolve_deferred_call(&snapshot, &json!({ "name": name, "input": {} })),
                Err(DeferredCallRejection::NotDeferred),
                "常驻与控制入口不得被包装转发：{name}"
            );
        }
    }

    #[test]
    fn rejection_codes_and_messages_are_stable_and_distinct() {
        let all = [
            DeferredCallRejection::Unavailable,
            DeferredCallRejection::InvalidInput,
            DeferredCallRejection::UnknownTool,
            DeferredCallRejection::NotDeferred,
        ];
        let mut codes = BTreeSet::new();
        for rejection in all {
            assert!(codes.insert(rejection.code()), "错误码必须唯一");
            assert!(!rejection.message().is_empty());
            assert_eq!(rejection.to_string(), rejection.message());
        }
    }

    #[test]
    fn snapshot_is_deterministic() {
        let first = standard_snapshot(&names(&["mcp__demo__lookup"]));
        let second = standard_snapshot(&names(&["mcp__demo__lookup"]));
        assert_eq!(first, second, "同一输入必须得到同一快照");
        assert_eq!(
            first.provider_tools(&standard_registry()),
            second.provider_tools(&standard_registry())
        );
    }

    /// 外部（MCP）工具并入目录：默认延迟、可搜索、发现后带 schema，重名拒绝。
    #[test]
    fn external_tools_join_catalog_and_are_searchable() {
        let registry = registry(&[("read_file", "read a file"), ("todo_write", "todos")]);
        let mut policy = ReachabilityPolicy::new();
        policy.add_control(&[TOOL_SEARCH_NAME]).expect("控制入口");
        policy.add_resident(&["read_file"]).expect("常驻");
        let external = vec![ExternalTool {
            name: "mcp__demo__lookup".to_string(),
            description: "lookup a record by key".to_string(),
        }];
        let empty = BTreeSet::new();
        let snapshot =
            ReachabilitySnapshot::build_with_external(&registry, &policy, &empty, &external)
                .expect("快照");
        assert!(
            snapshot
                .announced_names()
                .contains(&"mcp__demo__lookup".to_string()),
            "外部工具默认延迟并公告名称"
        );
        assert_eq!(
            snapshot.entry("mcp__demo__lookup").map(|entry| entry.kind),
            Some(ReachabilityKind::Deferred)
        );

        // 关键词搜索覆盖外部工具（描述来自清单，不依赖注册表）。
        let query = parse_search_query("lookup").expect("query");
        let outcome = search_tools(&registry, &snapshot, &BTreeMap::new(), &query, None);
        assert_eq!(
            outcome.matches.first().map(|hit| hit.name.as_str()),
            Some("mcp__demo__lookup")
        );

        // 发现后进入 schema 集合；外部工具不出现在 provider_tools（其清单另有来源）。
        let discovered: BTreeSet<String> = ["mcp__demo__lookup".to_string()].into();
        let revealed =
            ReachabilitySnapshot::build_with_external(&registry, &policy, &discovered, &external)
                .expect("快照");
        assert!(
            revealed
                .schema_included_names()
                .contains(&"mcp__demo__lookup")
        );
        assert!(
            !revealed
                .provider_tools(&registry)
                .iter()
                .any(|tool| tool["function"]["name"] == "mcp__demo__lookup"),
            "provider 投影只含注册表工具"
        );

        // 重名（与注册表）一律拒绝。
        let duplicated = vec![ExternalTool {
            name: "read_file".to_string(),
            description: String::new(),
        }];
        assert!(
            ReachabilitySnapshot::build_with_external(&registry, &policy, &empty, &duplicated)
                .is_err(),
            "与注册表重名必须拒绝"
        );
        // 外部条目自身重名也一律拒绝。
        let self_duplicate = vec![
            ExternalTool {
                name: "mcp__demo__lookup".to_string(),
                description: String::new(),
            },
            ExternalTool {
                name: "mcp__demo__lookup".to_string(),
                description: String::new(),
            },
        ];
        assert!(
            ReachabilitySnapshot::build_with_external(&registry, &policy, &empty, &self_duplicate)
                .is_err(),
            "外部条目自身重名必须拒绝"
        );
    }
}
