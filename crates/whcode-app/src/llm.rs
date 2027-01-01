//! # LLM 调用编排（`llm run`／`llm cancel`；T167、FR-201—208、ADR-031／ADR-032）
//!
//! 本模块是四端共用的**唯一**调用入口：权限判定（既有 [`Capability::SessionCreate`]，
//! 不新造旁路）、会话存在性、剖面解析、凭据求值、流式 chunk 收集、有界事件与取消标记
//! 都在这里完成；前端只负责把参数传进来、把结果渲染出去。
//!
//! 边界与取舍：
//!
//! - **网络依赖不进 app**：真实传输由装配根实现 [`ProviderFactory`]（`whcode-bin` 按
//!   `http` feature 装配 `whcode-llm` 的真实 Provider）；本模块只见 [`Provider`] trait，
//!   零网络依赖（`test_layering` 可复核）。
//! - **同步、无线程**：一次调用占用调用方线程（CUI 单次请求、Web 单线程服务循环），
//!   不新增线程、锁或异步运行时（ADR-031 决策 3、NFR-216）。
//! - **有界**：剖面文件 ≤ 64 KiB、剖面 ≤ 32 个、单次调用 chunk ≤ 1024、
//!   正文累计 ≤ 1 MiB、事件 ≤ chunk 数 + 2；超限显式标记 `truncated`，不静默截断
//!   （FR-206／FR-208、NFR-215）。
//! - **凭据不落输出面**：凭据只经 `CredentialRef::resolve` 求值，`Secret` 的
//!   `Debug`／`Serialize` 恒为 `[REDACTED]`；事件只带计数与标识，不带提示词、
//!   正文片段与密钥（FR-203、NFR-213）。
//! - **取消跨进程**：`llm run` 在标记目录写 `<request_id>.live`，每个 chunk 前检查
//!   `<request_id>.cancel`；`llm cancel` 只在 `.live` 存在时写取消标记（未知请求返回
//!   `not_found`，不制造无主标记文件）。标记目录默认系统临时目录下
//!   `whcode-llm-cancel`，可由 `WHCODE_LLM_CANCEL_DIR` 显式覆盖（不在仓库内）。
//!   取消在**下一个 chunk 之前**生效（T166 尚未交付真实 HTTP 读循环取消语义）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;
use serde_json::{Value, json};
use whcode_domain::{ErrorCode, EventKind, WhError};
use whcode_llm::http::profile::ProviderProfile;
use whcode_llm::{CancelToken, LlmRequest, Provider, TransportSnapshot, Usage};

/// 思考档位类型再导出（T469／FR-839）：前端经 `whcode-app` 取得声明档位，
/// 不直接依赖 `whcode-llm`（保持前端只依赖 app／domain 的分层，ADR-018 同类）。
pub use whcode_llm::http::profile::ThoughtLevel;

use crate::authz::{Actor, Capability, Policy, require};
use crate::session::show_session;

/// 剖面文件路径的环境变量名（仓库外显式 JSON 文件；凭据本身另由剖面 `auth` 声明）。
pub const PROFILES_ENV: &str = "WHCODE_LLM_PROFILES";
/// 取消标记目录的环境变量名（缺省为系统临时目录下的 `whcode-llm-cancel`）。
pub const CANCEL_DIR_ENV: &str = "WHCODE_LLM_CANCEL_DIR";
/// 剖面文件大小上限（字节）：解析前先看元数据，超限直接拒绝。
pub const MAX_PROFILE_FILE_BYTES: u64 = 64 << 10;
/// 剖面数量上限（有界累积，NFR-215）。
pub const MAX_PROFILES: usize = 32;
/// 单次调用收集的 chunk 上限。
pub const MAX_STREAM_CHUNKS: usize = 1024;
/// 单次调用正文累计上限（字节）。
pub const MAX_OUTPUT_BYTES: usize = 1 << 20;
/// 请求 ID 最大长度（同时用于标记文件名，防止路径膨胀）。
pub const MAX_REQUEST_ID_LEN: usize = 64;

/// 活跃标记后缀（`llm run` 持有；RAII 清理）。
const LIVE_SUFFIX: &str = ".live";
/// 取消标记后缀（`llm cancel` 写入；`llm run` 的下一次 chunk 前读取）。
const CANCEL_SUFFIX: &str = ".cancel";

/// 一个真实供应商接入点集合（剖面注册表）。
///
/// 注册表只持有剖面声明，不含密钥值；凭据在 [`run`] 求值时才读取环境变量或文件。
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRegistry {
    profiles: Vec<ProviderProfile>,
}

impl ProviderRegistry {
    /// 剖面名清单（注册表顺序；GUI 对话视图的剖面选择用，ADR-056）。
    #[must_use]
    pub fn profile_names(&self) -> Vec<String> {
        self.profiles
            .iter()
            .map(|profile| profile.name.clone())
            .collect()
    }

    /// 剖面只读清单（模型目录视图用，T286／FR-773；剖面不含密钥值）。
    #[must_use]
    pub fn profiles(&self) -> &[ProviderProfile] {
        &self.profiles
    }
}

impl ProviderRegistry {
    /// 从 JSON 文本构造：接受 `{"profiles": [...]}` 或裸数组 `[...]`。
    ///
    /// # Errors
    ///
    /// 非 JSON、空表、条目超过 [`MAX_PROFILES`]、名称为空／重复、端点非法时返回
    /// [`ErrorCode::InvalidState`]（消息可操作，不含任何密钥值）。
    pub fn from_json(raw: &str) -> Result<Self, WhError> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum ProfileFile {
            Wrapped { profiles: Vec<ProviderProfile> },
            Bare(Vec<ProviderProfile>),
        }
        let parsed: ProfileFile = serde_json::from_str(raw)
            .map_err(|err| WhError::invalid_state(format!("剖面文件不是合法 JSON：{err}")))?;
        let profiles = match parsed {
            ProfileFile::Wrapped { profiles } | ProfileFile::Bare(profiles) => profiles,
        };
        Self::from_profiles(profiles)
    }

    /// 从剖面列表构造并校验（名称唯一、端点合法、数量有界）。
    ///
    /// # Errors
    ///
    /// 与 [`ProviderRegistry::from_json`] 相同的校验失败语义。
    pub fn from_profiles(profiles: Vec<ProviderProfile>) -> Result<Self, WhError> {
        if profiles.is_empty() {
            return Err(WhError::invalid_state(
                "剖面文件为空：至少声明一个剖面（ADR-031：无剖面即无请求）",
            ));
        }
        if profiles.len() > MAX_PROFILES {
            return Err(WhError::invalid_state(format!(
                "剖面数量 {} 超过上限 {MAX_PROFILES}（NFR-215：有界累积）",
                profiles.len()
            )));
        }
        let mut seen = BTreeSet::new();
        for profile in &profiles {
            let name = profile.name.trim();
            if name.is_empty() {
                return Err(WhError::invalid_state("剖面缺少 name（不可为空）"));
            }
            if !seen.insert(name.to_string()) {
                return Err(WhError::invalid_state(format!(
                    "剖面名重复：{name}（每个剖面必须唯一）"
                )));
            }
            profile.validate_endpoint()?;
            // T286／FR-773：目录结构与“默认模型必须是目录成员”随剖面加载一并校验，
            // 装配期失败好过运行期被供应商 400 发现。
            profile.validate_models()?;
        }
        Ok(Self { profiles })
    }

    /// 校验每条剖面的凭据文件路径（ADR-031 决策 6“仓库外显式文件”、ADR-125）。
    ///
    /// `CredentialRef::File` 必须是绝对路径、不得含 `..`，且解析后不得落在工作区内——
    /// 否则仓库自带的 `profiles.json` 可以把 `~/.ssh/id_rsa` 之类文件声明成
    /// “API Key”，再发往任意端点（F-01 的利用链）。本函数**不求值凭据**，只检查路径。
    ///
    /// # Errors
    ///
    /// 任一路径为相对、含 `..`、位于工作区内或无法解析时返回 [`ErrorCode::InvalidState`]，
    /// 消息含剖面名与路径（路径不是秘密），不含密钥值。
    pub fn validate_credential_paths(&self, workspace: &Path) -> Result<(), WhError> {
        let workspace_abs =
            std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf());
        let workspace_canonical = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace_abs.clone());
        for profile in &self.profiles {
            let Some(whcode_llm::http::profile::CredentialRef::File(path)) =
                profile.auth.credential()
            else {
                continue;
            };
            if path.is_relative() {
                return Err(WhError::invalid_state(format!(
                    "剖面 {} 的凭据文件必须是仓库外绝对路径（ADR-031 决策 6），实际为相对路径：{}",
                    profile.name,
                    path.display()
                )));
            }
            if path
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
            {
                return Err(WhError::invalid_state(format!(
                    "剖面 {} 的凭据文件路径不得包含 ..：{}",
                    profile.name,
                    path.display()
                )));
            }
            let file_abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            let file_canonical = path.canonicalize().unwrap_or_else(|_| file_abs.clone());
            if file_abs.starts_with(&workspace_abs)
                || file_canonical.starts_with(&workspace_canonical)
            {
                return Err(WhError::invalid_state(format!(
                    "剖面 {} 的凭据文件不得位于工作区内（仓库作者控制的配置不能指定本地文件为密钥）：{}",
                    profile.name,
                    path.display()
                )));
            }
        }
        Ok(())
    }

    /// 读取剖面文件（仓库外显式路径；先查元数据大小再读，超限不解析）。
    ///
    /// # Errors
    ///
    /// 文件不可读、超过 [`MAX_PROFILE_FILE_BYTES`] 或内容非法时返回 [`ErrorCode::InvalidState`]。
    pub fn load(path: &Path) -> Result<Self, WhError> {
        let meta = std::fs::metadata(path).map_err(|err| {
            WhError::invalid_state(format!("剖面文件不可读（{}）：{err}", path.display()))
        })?;
        if meta.len() > MAX_PROFILE_FILE_BYTES {
            return Err(WhError::invalid_state(format!(
                "剖面文件 {} 为 {} 字节，超过上限 {MAX_PROFILE_FILE_BYTES} 字节",
                path.display(),
                meta.len()
            )));
        }
        let raw = std::fs::read_to_string(path).map_err(|err| {
            WhError::invalid_state(format!("剖面文件不可读（{}）：{err}", path.display()))
        })?;
        Self::from_json(&raw)
    }

    /// 按环境变量 [`PROFILES_ENV`] 读取剖面文件。
    ///
    /// # Errors
    ///
    /// 环境变量未设置／为空、或文件非法时返回 [`ErrorCode::InvalidState`]（消息可操作）。
    pub fn from_env() -> Result<Self, WhError> {
        let path = profiles_path_from_env()?;
        Self::load(&path)
    }

    /// 已注册剖面名（错误提示用；不含任何秘密）。
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.profiles
            .iter()
            .map(|profile| profile.name.clone())
            .collect()
    }

    /// 按名查找剖面（未注册返回 `None`，由调用方转为结构化错误，不静默回落）。
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&ProviderProfile> {
        self.profiles.iter().find(|profile| profile.name == name)
    }

    /// 剖面数量。
    #[must_use]
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// 是否为空（构造时已拒绝空表，保留给调用方的防御性判断）。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

/// `llm run` 的请求（呈现无关；前端负责参数解析与文案）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmRunRequest {
    /// 会话 ID（必须先存在；缺会话不伪装成空成功）。
    pub session_id: String,
    /// 剖面名（用户显式选择；ADR-031 决策 4）。
    pub provider: String,
    /// 提示词正文（不进入事件与错误正文）。
    pub prompt: String,
    /// 模型覆盖（`None` 用剖面 `model`）。
    pub model: Option<String>,
    /// `max_tokens` 覆盖（`None` 用剖面值）。
    pub max_tokens: Option<u64>,
    /// 思考档位（T469／FR-839；`None` = 由协议层取模型默认档位）。
    pub thinking_level: Option<String>,
    /// 预置请求 ID（供 `llm cancel` 在同机另一进程使用；`None` 自动生成）。
    pub request_id: Option<String>,
}

/// 单个 chunk 的呈现视图（**只带计数**，不带正文——事件与日志不复制模型输出）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LlmChunkView {
    /// chunk 序号（从 0 起）。
    pub index: u64,
    /// 该 chunk 的字符数。
    pub chars: usize,
    /// 是否终结 chunk。
    pub final_chunk: bool,
}

/// `llm run` 的结果（JSON 形状由前端信封包裹）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LlmRunOutcome {
    /// 信封 schema 版本（各端统一）。
    pub schema_version: u32,
    /// 请求 ID（`llm cancel` 的键）。
    pub request_id: String,
    /// 剖面名。
    pub provider: String,
    /// 线协议稳定标识。
    pub protocol: String,
    /// 实际使用的模型。
    pub model: String,
    /// chunk 视图（有界；`truncated = true` 时被截断）。
    pub chunks: Vec<LlmChunkView>,
    /// 拼接后的正文（有界）。
    pub text: String,
    /// 归一化终止原因（供应商未给出时为 `None`）。
    pub finish_reason: Option<String>,
    /// 是否读到终结 chunk（缺失即完整性缺口，FR-208）。
    pub completed: bool,
    /// 是否因上限截断（chunk 数或正文累计）。
    pub truncated: bool,
    /// chunk 序号不连续的次数（完整性标记，FR-208）。
    pub integrity_gaps: u64,
    /// 计量（供应商返回值或本地估算，估算带 `cost_is_estimate = true`）。
    pub usage: Option<Usage>,
    /// 有界事件序列（只含标识与计数）。
    pub events: Vec<Value>,
    /// 传输只读快照（真实 Provider 提供；桩 / 待接线为 `None`）。
    pub transport: Option<TransportSnapshot>,
}

/// `llm cancel` 的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LlmCancelOutcome {
    /// 信封 schema 版本。
    pub schema_version: u32,
    /// 请求 ID。
    pub request_id: String,
    /// 稳定状态名。
    pub state: String,
    /// 取消生效时机（`before_next_chunk`）。
    pub effective: String,
}

/// 真实 Provider 的装配接口（由装配根实现；app 只见 trait，零网络依赖）。
pub trait ProviderFactory {
    /// 由剖面构造 Provider。
    ///
    /// 凭据不作为实参传入：剖面的 `auth` 声明凭据来源，由传输层自行求值并校验；
    /// 已求值的密钥值不得流经工厂边界（它不属于装配协议，且会扩大密钥的传播面）。
    ///
    /// # Errors
    ///
    /// 传输层未就绪、凭据不可用或构造失败时返回结构化错误（不得伪造成功）。
    fn create(&self, profile: &ProviderProfile) -> Result<Box<dyn Provider>, WhError>;
}

/// 四端共用的 LLM 调用上下文（由装配根构造并注入）。
pub struct LlmContext<'a> {
    /// 剖面注册表；`None` 时用 `registry_error` 说明原因（装配根未接线／环境未配置）。
    pub registry: Option<&'a ProviderRegistry>,
    /// 注册表不可用的可操作原因（不含秘密）。
    pub registry_error: Option<&'a str>,
    /// 真实 Provider 工厂。
    pub factory: &'a dyn ProviderFactory,
    /// 取消标记目录（仓库外；见模块文档）。
    pub cancel_dir: &'a Path,
    /// shell 工具治理束（T290／FR-777／ADR-070）：`None`＝本装配不启用 shell 工具
    /// （默认构建恒为 `None`，FR-704）。注册还需审批闸门在场（turn 装配三条件之一）；
    /// 白名单（免审批通道约束）随治理束注入。
    pub shell: Option<std::sync::Arc<whcode_tools::ShellGovernance>>,
    /// LSP 查询执行器（P5.3b／FR-783／ADR-078）：`None`＝本装配不注册 `lsp_*` 四工具
    /// （默认构建恒为 `None`）。四个工具只读；服务器命令与参数来自用户配置文件
    /// （`.whcode/lsp.json`），模型不能指定——这是与 shell 的审批口径差异所在。
    pub lsp: Option<std::sync::Arc<dyn whcode_tools::LspQueryExecutor>>,
    /// 子代理派发能力（T448／FR-819／ADR-111 §2.3）：`true` 仅当调用方（serve 循环）会在
    /// turn 边界消费 `TurnOutcome::subagent_spawns` 并派发后端子 turn。为 `false` 时
    /// `spawn_subagent` 不进入工具清单（否则模型可见但无人消费，卡片永远“运行中”）。
    pub subagents: bool,
    /// 跨 turn 的 MCP 工具目录缓存（ADR-145）：装配根持有同一实例，`None`＝不跨轮缓存。
    pub mcp_cache: Option<std::sync::Arc<whcode_mcp::ToolCatalogCache>>,
}

impl std::fmt::Debug for LlmContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmContext")
            .field("has_registry", &self.registry.is_some())
            .field("registry_error", &self.registry_error)
            .field("factory", &"<dyn ProviderFactory>")
            .field("cancel_dir", &self.cancel_dir)
            .field("has_shell", &self.shell.is_some())
            .field("has_lsp", &self.lsp.is_some())
            .field("subagents", &self.subagents)
            .field("has_mcp_cache", &self.mcp_cache.is_some())
            .finish()
    }
}

/// 环境变量 [`PROFILES_ENV`] 指向的剖面路径。
///
/// # Errors
///
/// 环境变量未设置或为空时返回 [`ErrorCode::InvalidState`]（默认离线：无剖面即无请求）。
pub fn profiles_path_from_env() -> Result<PathBuf, WhError> {
    let path = std::env::var_os(PROFILES_ENV)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| {
            WhError::invalid_state(format!(
                "未配置 LLM 剖面：请设置环境变量 {PROFILES_ENV} 指向仓库外的剖面 JSON\
                 （ADR-031：无剖面即无请求；默认离线）"
            ))
        })?;
    // Code Scanning 收口：环境变量给出的路径字符串含 ".." 时拒绝（不跟随遍历序列）。
    let path_str = path.display().to_string();
    if path_str.contains("..") {
        return Err(WhError::invalid_state(format!(
            "LLM 剖面路径不得包含 ..（环境变量 {PROFILES_ENV}）"
        )));
    }
    Ok(PathBuf::from(path_str))
}

/// 取消标记目录：`WHCODE_LLM_CANCEL_DIR`，缺省系统临时目录下 `whcode-llm-cancel`。
///
/// Code Scanning 收口：解析结果（环境变量或临时目录）的路径字符串含 ".." 时
/// 视为环境损坏，退回进程内固定相对名——宁可不共享取消信号，也不跟随遍历路径。
#[must_use]
pub fn cancel_dir_from_env() -> PathBuf {
    let dir = std::env::var_os(CANCEL_DIR_ENV)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::env::temp_dir().join("whcode-llm-cancel"));
    let dir_str = dir.display().to_string();
    if dir_str.contains("..") {
        return PathBuf::from(".whcode-llm-cancel");
    }
    PathBuf::from(dir_str)
}

/// 一个剖面目录里的模型选项（T286／FR-773／ADR-031 修订）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    /// 模型标识（`llm run --model` 与 Web 选择器的取值）。
    pub id: String,
    /// 展示文案（badge；`label` 为空时等于 `id`）。
    pub label: String,
    /// 能力徽标（T452／FR-823；闭集声明，空 = 未声明，不是伪造为“无能力”）。
    pub capabilities: Vec<String>,
    /// 思考档位（T469／FR-839；顺序即选择顺序，空 = 未声明）。
    pub thought_levels: Vec<ThoughtLevel>,
    /// 默认思考档位（已裁剪；未声明或非成员为 `None`）。
    pub thought_level_default: Option<String>,
}

/// 思考档位裁决（T469／FR-839）：请求值在声明内才生效；失效值**留空不补**，
/// 不回退到默认档位，也不凭空造档位。未请求时取已校验的默认档位（没有则为 `None`）。
#[must_use]
pub fn resolve_thought_level(
    levels: &[ThoughtLevel],
    default: Option<&str>,
    requested: Option<&str>,
) -> Option<String> {
    let member = |value: &str| {
        let value = value.trim();
        levels
            .iter()
            .find(|level| level.value == value)
            .map(|level| level.value.clone())
    };
    match requested {
        Some(value) => member(value),
        None => default.and_then(member),
    }
}

/// 思考档位展示投影（z.K.123／FR-839）：关闭类判定、词条键、阶梯进度与循环切换。
pub use crate::thought_level::{
    thought_level_is_off, thought_level_label_key, thought_level_ladder, thought_level_next,
};

/// 模型解析（T452／FR-823／FR-773）：显式覆盖 → 剖面默认；目录非空时必须为目录成员。
///
/// 解析顺序固定且显式：请求里的非空模型优先，否则剖面 `model`。目录为空表示未声明
/// 目录，保留既有自由覆盖；目录非空时目录外取值显式失败（错误列出可选模型），
/// 不静默回退默认模型——回退会让用户以为换了模型而线上仍发默认值。
///
/// # Errors
///
/// 模型为空／含空白或控制字符／不在非空目录内时返回 [`ErrorCode::InvalidState`]。
pub fn resolve_model(
    profile: &ProviderProfile,
    requested: Option<&str>,
) -> Result<String, WhError> {
    let requested = requested.map(str::trim).filter(|value| !value.is_empty());
    let model = requested.unwrap_or_else(|| profile.model.trim());
    if model.is_empty() {
        return Err(WhError::invalid_state(
            "模型解析失败：剖面 model 与请求 model 均为空；请在剖面声明 model 或用 --model 指定",
        ));
    }
    if model
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(WhError::invalid_state(format!(
            "模型解析失败：模型标识 {model} 含空白或控制字符；模型标识不得跨行或带空格"
        )));
    }
    if !profile.models.is_empty() && !profile.models.iter().any(|entry| entry.id == model) {
        let available: Vec<&str> = profile
            .models
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        return Err(WhError::invalid_state(format!(
            "模型解析失败：模型 {model} 不在剖面 {} 的目录内；可选：{}（目录外取值不静默回退默认模型）",
            profile.name,
            available.join("／")
        )));
    }
    Ok(model.to_string())
}

/// 显式思考档位校验（T469／FR-839）：用户显式给定档位时，模型必须声明该档位；
/// 未声明档位、模型不在目录或取值不在声明内都**显式报错**（显式输入不得静默丢弃，
/// 与 UI 的“失效值留空不补”区分——后者是选择器状态，前者是用户明确意图）。
///
/// # Errors
///
/// 模型未在剖面目录声明、模型未声明档位、取值不在声明内时返回 [`WhError`]。
pub fn validate_thinking_level(
    profile: &ProviderProfile,
    model: &str,
    requested: Option<&str>,
) -> Result<Option<String>, WhError> {
    let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let entry = profile
        .models
        .iter()
        .find(|entry| entry.id == model)
        .or_else(|| {
            profile
                .models
                .iter()
                .find(|entry| entry.id == profile.model)
        })
        .ok_or_else(|| {
            WhError::invalid_state(format!(
                "模型 {model} 未在剖面 {} 的目录声明，不能选择思考档位",
                profile.name
            ))
        })?;
    if entry.thought_levels.is_empty() {
        return Err(WhError::invalid_state(format!(
            "模型 {model} 未声明思考档位；请更新剖面目录或省略档位选择"
        )));
    }
    if !entry
        .thought_levels
        .iter()
        .any(|level| level.value == requested)
    {
        let available: Vec<&str> = entry
            .thought_levels
            .iter()
            .map(|level| level.value.as_str())
            .collect();
        return Err(WhError::invalid_state(format!(
            "思考档位 {requested} 不在模型 {model} 的声明内；可用：{}",
            available.join("／")
        )));
    }
    Ok(Some(requested.to_string()))
}

/// 一个剖面的模型目录视图（无密钥、无端点凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileCatalogue {
    /// 剖面名。
    pub name: String,
    /// 线协议稳定名。
    pub protocol: String,
    /// 默认模型（剖面 `model`）。
    pub default_model: String,
    /// 目录选项（空 = 未声明目录，选择器回退自由输入）。
    pub models: Vec<ModelOption>,
}

/// 读取剖面模型目录（T286／FR-773；只读、无网络、不含任何密钥或端点）。
///
/// 选择器与 badge 以本视图为准；目录未声明时 `models` 为空，前端回退自由输入，
/// 不拒绝既有用法（默认值可见、可改、可撤销）。
///
/// # Errors
///
/// 权限不足（`permission_denied`）或装配根未接线剖面（`invalid_state`，带可操作原因）。
pub fn model_catalogue(
    policy: &dyn Policy,
    actor: &Actor,
    context: &LlmContext<'_>,
) -> Result<Vec<ProfileCatalogue>, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let registry = context
        .registry
        .ok_or_else(|| match context.registry_error {
            Some(message) => WhError::invalid_state(format!("LLM 剖面不可用：{message}")),
            None => WhError::invalid_state(
                "LLM 剖面不可用：装配根未注入剖面（ADR-031：无剖面即无请求，默认离线）",
            ),
        })?;
    Ok(registry
        .profiles()
        .iter()
        .map(|profile| ProfileCatalogue {
            name: profile.name.clone(),
            protocol: profile.protocol.as_str().to_string(),
            default_model: profile.model.clone(),
            models: profile
                .models
                .iter()
                .map(|entry| ModelOption {
                    id: entry.id.clone(),
                    label: profile.model_label(&entry.id).to_string(),
                    capabilities: entry.capabilities.clone(),
                    thought_levels: entry.thought_levels.clone(),
                    thought_level_default: entry.thought_level_default.clone(),
                })
                .collect(),
        })
        .collect())
}

/// 供应商配额可用性（K 域 Coding Plan 与配额面，FR-823／T452）。
///
/// 配额数值位于供应商云端账号接口，需要账号／OAuth 能力批准；本地没有数据源。
/// 本结构把“没有”写成显式状态，供前端展示“无数据源”，不得伪造数值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderQuotaAvailability {
    /// 是否存在本地数据源（当前恒为 `false`）。
    pub available: bool,
    /// 稳定状态名（当前恒为 `no_local_source`）。
    pub state: &'static str,
    /// 可操作说明（不含凭据）。
    pub reason: &'static str,
}

/// 跨会话累计用量的可用性。
///
/// 本地 `usage_anchor` 只保留最近一次成功请求（单行覆盖）；全量累计需要 store 侧
/// 聚合 API（`events` 事实视图）。本轮不改 store，故显式登记为不可用，不把单次样本
/// 冒充累计值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CrossSessionUsageAvailability {
    /// 是否可用（当前恒为 `false`）。
    pub available: bool,
    /// 稳定状态名（当前恒为 `requires_store_aggregate`）。
    pub state: &'static str,
    /// 可操作说明。
    pub reason: &'static str,
}

/// 本地用量样本（`usage_anchor` 单行：最近一次成功请求的供应商实测）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalUsageSample {
    /// 供应商名（剖面 `name`）。
    pub provider: String,
    /// 模型 ID。
    pub model: String,
    /// 供应商返回的提示 token 数。
    pub prompt_tokens: u64,
    /// 供应商返回的生成 token 数。
    pub completion_tokens: u64,
    /// 该次请求发送的字符数（比例分母）。
    pub prompt_chars: u64,
    /// 实测字符/token 比；分母为 0 时为 `None`（不伪造）。
    pub chars_per_token: Option<f64>,
    /// 供应商报告的缓存命中 prompt token；未报告为 `None`（不补 0）。
    pub cached_prompt_tokens: Option<u64>,
    /// 缓存命中率；无缓存字段或分母为 0 为 `None`。
    pub cache_hit_rate: Option<f64>,
    /// 观测时刻（Unix 毫秒）。
    pub observed_at_ms: i64,
}

/// 本地用量合计（锚点口径：最近一次成功请求；不是跨会话累计）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LocalUsageTotals {
    /// 提示 token 合计。
    pub prompt_tokens: u64,
    /// 生成 token 合计。
    pub completion_tokens: u64,
    /// 提示 + 生成（缓存命中是提示的子集，不重复计入）。
    pub total_tokens: u64,
    /// 缓存命中 token；未报告为 `None`（不补 0）。
    pub cached_prompt_tokens: Option<u64>,
}

/// 本地用量快照（K 域 Coding Plan 与配额面的**本地**部分；不含供应商配额）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalUsageSnapshot {
    /// 信封 schema 版本。
    pub schema_version: u32,
    /// 数据源稳定名（`usage_anchor.last_successful_request`）。
    pub source: &'static str,
    /// 最近一次成功请求的实测；从未有成功请求或供应商未返回 usage 时为 `None`。
    pub last_request: Option<LocalUsageSample>,
    /// 锚点口径的合计；无锚点时为全零且 `cached_prompt_tokens = None`。
    pub totals: LocalUsageTotals,
    /// 供应商配额：无本地数据源（不伪造）。
    pub provider_quota: ProviderQuotaAvailability,
    /// 跨会话累计：需 store 聚合 API（当前不可用，显式登记）。
    pub cross_session: CrossSessionUsageAvailability,
}

/// 读取本地用量快照（K 域 Coding Plan 与配额面；只读、无网络、不含凭据）。
///
/// 数据源是 `usage_anchor` 单行（最近一次成功请求的供应商实测）。读取失败显式返回
/// 错误，不把“读失败”当成“无用量”；无锚点返回 `None` 与全零合计，不伪造样本。
///
/// # Errors
///
/// 权限不足 → `permission_denied`；读库失败 → `io_error`。
pub fn local_usage_snapshot(
    policy: &dyn Policy,
    actor: &Actor,
    conn: &duckdb::Connection,
) -> Result<LocalUsageSnapshot, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let anchor = whcode_store::load_anchor(conn)?;
    let (last_request, totals) = match &anchor {
        Some(anchor) => (
            Some(LocalUsageSample {
                provider: anchor.provider.clone(),
                model: anchor.model.clone(),
                prompt_tokens: anchor.prompt_tokens,
                completion_tokens: anchor.completion_tokens,
                prompt_chars: anchor.prompt_chars,
                chars_per_token: anchor.chars_per_token(),
                cached_prompt_tokens: anchor.cached_prompt_tokens,
                cache_hit_rate: anchor.cache_hit_rate(),
                observed_at_ms: anchor.ts_ms,
            }),
            LocalUsageTotals {
                prompt_tokens: anchor.prompt_tokens,
                completion_tokens: anchor.completion_tokens,
                total_tokens: anchor
                    .prompt_tokens
                    .saturating_add(anchor.completion_tokens),
                cached_prompt_tokens: anchor.cached_prompt_tokens,
            },
        ),
        None => (None, LocalUsageTotals::default()),
    };
    Ok(LocalUsageSnapshot {
        schema_version: whcode_domain::SCHEMA_VERSION,
        source: "usage_anchor.last_successful_request",
        last_request,
        totals,
        provider_quota: ProviderQuotaAvailability {
            available: false,
            state: "no_local_source",
            reason: "供应商配额位于供应商云端账号接口（Coding Plan／配额），需账号与云能力批准；\
                     本地没有数据源，不伪造数值",
        },
        cross_session: CrossSessionUsageAvailability {
            available: false,
            state: "requires_store_aggregate",
            reason: "usage_anchor 只保留最近一次成功请求（单行覆盖）；跨会话累计需要 store 侧 \
                     按 events 事实视图聚合的 API，本轮未取得",
        },
    })
}

/// 执行一次 `llm run`（同步；权限、会话、剖面、凭据、流式收集与取消全在本函数内）。
///
/// # Errors
///
/// - 权限不足 → `permission_denied`；
/// - 会话不存在 → `not_found`；
/// - 未配置剖面／未知剖面／空提示词／凭据缺失／端点非法 → `invalid_state`；
/// - 传输层未就绪由 [`ProviderFactory`] 返回结构化错误（不伪造成功）；
/// - Provider 执行错误原样返回（超时、IO、状态码映射见 `whcode-llm::http::errors`）；
/// - 用户取消 → `invalid_state`，`details.effective = before_next_chunk`。
pub fn run(
    conn: &duckdb::Connection,
    policy: &dyn Policy,
    actor: &Actor,
    context: &LlmContext<'_>,
    request: &LlmRunRequest,
    now_ms: u64,
) -> Result<LlmRunOutcome, WhError> {
    require(policy, actor, Capability::SessionCreate)?;
    let session = request.session_id.trim();
    if session.is_empty() {
        return Err(WhError::invalid_state("llm run 需要非空 session ID"));
    }
    // 会话存在性：缺会话不伪装成空成功（FR-622 的“正确的空”口径）。
    show_session(conn, policy, actor, session)?;

    let prompt = request.prompt.trim();
    if prompt.is_empty() {
        return Err(WhError::invalid_state(
            "llm run 需要非空提示词：请用 --prompt 显式提供（不隐式读取已存内容）",
        ));
    }
    let registry = context
        .registry
        .ok_or_else(|| match context.registry_error {
            Some(message) => WhError::invalid_state(format!("LLM 剖面不可用：{message}")),
            None => registry_unavailable(),
        })?;
    let provider_name = request.provider.trim();
    let profile = registry.find(provider_name).ok_or_else(|| {
        WhError::invalid_state(format!(
            "未注册剖面 {provider_name}；已注册：{}（ADR-031：未注册名不静默回落）",
            registry.names().join(", ")
        ))
    })?;
    profile.validate_endpoint()?;

    let model = resolve_model(profile, request.model.as_deref())?;
    let max_tokens = request.max_tokens.unwrap_or(profile.max_tokens);
    let thinking_level =
        validate_thinking_level(profile, &model, request.thinking_level.as_deref())?;
    let request_id = request
        .request_id
        .as_deref()
        .map(validate_request_id)
        .transpose()?
        .map(str::to_string)
        .unwrap_or_else(|| generate_request_id(session, provider_name, prompt, now_ms));

    let (_, _, total) = profile.timeouts();
    let marker = CancelMarker::begin(context.cancel_dir, &request_id)?;
    let cancel = CancelToken::default();
    let provider = context.factory.create(profile)?;
    if !provider.is_available() {
        return Err(WhError::invalid_state(format!(
            "Provider {} 不可用：检查剖面与凭据来源后重试",
            provider.name()
        )));
    }

    let llm_request = LlmRequest {
        request_id: request_id.clone(),
        session_id: session.to_string(),
        task_id: None,
        model: model.clone(),
        messages: vec![whcode_llm::provider::LlmMessage::user(prompt.to_string())],
        max_tokens,
        timeout: Some(total),
        tools: None,
        thinking_level,
    };
    let started = Instant::now();
    let stream = provider.execute(&llm_request, &cancel)?;

    let mut events = Vec::with_capacity(MAX_STREAM_CHUNKS + 2);
    events.push(json!({
        "kind": EventKind::RequestStarted.as_str(),
        "request_id": request_id,
        "provider": profile.name,
        "protocol": profile.protocol.as_str(),
        "model": model,
        "max_tokens": max_tokens,
    }));
    let mut chunks: Vec<LlmChunkView> = Vec::new();
    let mut text = String::new();
    let mut text_bytes = 0usize;
    let mut expected_index = 0u64;
    let mut integrity_gaps = 0u64;
    let mut finish_reason = None;
    let mut provider_usage = None;
    let mut truncated = false;

    for item in stream {
        if marker.is_cancelled() {
            cancel.cancel();
        }
        if cancel.is_cancelled() {
            return Err(cancelled_error(&request_id));
        }
        let chunk = match item {
            Ok(chunk) => chunk,
            Err(err) => {
                if cancel.is_cancelled() {
                    return Err(cancelled_error(&request_id));
                }
                return Err(err);
            }
        };
        if chunk.index != expected_index {
            integrity_gaps = integrity_gaps.saturating_add(1);
        }
        expected_index = chunk.index.saturating_add(1);
        let chars = chunk.text.chars().count();
        if chunks.len() >= MAX_STREAM_CHUNKS
            || text_bytes.saturating_add(chunk.text.len()) > MAX_OUTPUT_BYTES
        {
            truncated = true;
            cancel.cancel();
            break;
        }
        text_bytes = text_bytes.saturating_add(chunk.text.len());
        text.push_str(&chunk.text);
        if chunk.final_chunk {
            finish_reason.clone_from(&chunk.finish_reason);
            provider_usage = chunk.usage;
        }
        events.push(json!({
            "kind": EventKind::StreamingChunk.as_str(),
            "index": chunk.index,
            "chars": chars,
        }));
        let final_chunk = chunk.final_chunk;
        chunks.push(LlmChunkView {
            index: chunk.index,
            chars,
            final_chunk,
        });
        if final_chunk {
            break;
        }
    }

    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let usage = match provider_usage {
        Some(usage) if usage.latency_ms > 0 => usage,
        Some(usage) => usage.with_latency(latency_ms),
        None => Usage::estimate(prompt, &text).with_latency(latency_ms),
    };
    let completed = finish_reason.is_some();
    events.push(json!({
        "kind": EventKind::RequestCompleted.as_str(),
        "request_id": request_id,
        "chunks": chunks.len(),
        "completed": completed,
        "truncated": truncated,
        "integrity_gaps": integrity_gaps,
        "finish_reason": finish_reason,
        "usage": usage.completion_payload(),
    }));
    let transport = provider.transport_snapshot();
    drop(marker);

    Ok(LlmRunOutcome {
        schema_version: whcode_domain::SCHEMA_VERSION,
        request_id,
        provider: profile.name.clone(),
        protocol: profile.protocol.as_str().to_string(),
        model,
        chunks,
        text,
        finish_reason,
        completed,
        truncated,
        integrity_gaps,
        usage: Some(usage),
        events,
        transport,
    })
}

/// 取消一次同机正在运行的调用（`llm cancel`）。
///
/// 只有 `.live` 标记存在时才写取消标记：未知请求返回 `not_found`，不制造无主文件。
///
/// # Errors
///
/// 权限不足 → `permission_denied`；请求 ID 非法 → `invalid_state`；
/// 无活跃调用 → `not_found`；标记写入失败 → `io_error`。
pub fn cancel(
    policy: &dyn Policy,
    actor: &Actor,
    context: &LlmContext<'_>,
    request_id: &str,
) -> Result<LlmCancelOutcome, WhError> {
    require(policy, actor, Capability::SessionCreate)?;
    let request_id = validate_request_id(request_id)?;
    let live = marker_path(context.cancel_dir, request_id, LIVE_SUFFIX);
    if !live.exists() {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!(
                "没有活跃调用 {request_id}：取消只对同机正在运行的 llm run 生效\
                 （标记目录由 {CANCEL_DIR_ENV} 指定）"
            ),
        )
        .with_details(json!({
            "request_id": request_id,
            "cancel_dir": context.cancel_dir.display().to_string(),
        })));
    }
    let target = marker_path(context.cancel_dir, request_id, CANCEL_SUFFIX);
    std::fs::write(&target, b"cancel").map_err(|err| {
        WhError::new(
            ErrorCode::IoError,
            format!(
                "写入取消标记失败（{}）：{err}；请求 {request_id} 未被取消",
                target.display()
            ),
        )
    })?;
    Ok(LlmCancelOutcome {
        schema_version: whcode_domain::SCHEMA_VERSION,
        request_id: request_id.to_string(),
        state: "cancel_requested".to_string(),
        effective: "before_next_chunk".to_string(),
    })
}

/// 注册表不可用时的结构化错误（区分“未配置”与“配置损坏”）。
fn registry_unavailable() -> WhError {
    WhError::invalid_state(
        "LLM 剖面不可用：装配根未注入剖面（或环境变量 WHCODE_LLM_PROFILES 指向的仓库外文件\
         未通过校验）；ADR-031：无剖面即无请求，默认离线",
    )
}

/// 请求 ID 校验：只允许 `[A-Za-z0-9_-]`，长度 1..=[`MAX_REQUEST_ID_LEN`]（作为文件名安全）。
pub(crate) fn validate_request_id(request_id: &str) -> Result<&str, WhError> {
    let trimmed = request_id.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_REQUEST_ID_LEN {
        return Err(WhError::invalid_state(format!(
            "请求 ID 长度必须在 1..={MAX_REQUEST_ID_LEN} 之间（当前 {}）",
            trimmed.len()
        )));
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(WhError::invalid_state(
            "请求 ID 只允许 ASCII 字母、数字、`-` 与 `_`（作为取消标记文件名）",
        ));
    }
    Ok(trimmed)
}

/// 自动请求 ID：`llm-<now>-<hash>`（不含提示词正文，桶号稳定可复用）。
/// 生成请求 ID（ADR-087 升为 `pub`）：前端可在提交前预生成（确定性取消，如 TUI 对话流），
/// 与 CUI 显式 `--request-id` 同语义；格式与长度校验仍由 turn 入口执行。
#[must_use]
pub fn generate_request_id(session: &str, provider: &str, prompt: &str, now_ms: u64) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    session.hash(&mut hasher);
    provider.hash(&mut hasher);
    prompt.hash(&mut hasher);
    now_ms.hash(&mut hasher);
    format!("llm-{now_ms}-{:016x}", hasher.finish())
}

/// 取消标记路径。
pub(crate) fn marker_path(dir: &Path, request_id: &str, suffix: &str) -> PathBuf {
    dir.join(format!("{request_id}{suffix}"))
}

/// 用户取消的结构化错误（生效时机显式写入，不谎称立即中止）。
fn cancelled_error(request_id: &str) -> WhError {
    WhError::invalid_state(format!(
        "调用已被取消（请求 {request_id}）：取消在下一个 chunk 之前生效；\
         真实 HTTP 读循环中的取消语义见 T166"
    ))
    .with_details(json!({
        "request_id": request_id,
        "effective": "before_next_chunk",
    }))
}

/// 活跃标记（RAII）：创建 `<request_id>.live`，析构时清理 `.live` 与 `.cancel`。
///
/// 不新增线程与锁；每个进程至多一个活跃标记（单次调用占用调用线程）。
pub(crate) struct CancelMarker {
    dir: PathBuf,
    request_id: String,
}

impl CancelMarker {
    pub(crate) fn begin(dir: &Path, request_id: &str) -> Result<Self, WhError> {
        std::fs::create_dir_all(dir).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("取消标记目录不可用（{}）：{err}", dir.display()),
            )
        })?;
        let live = marker_path(dir, request_id, LIVE_SUFFIX);
        std::fs::write(&live, b"live").map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("写入活跃标记失败（{}）：{err}", live.display()),
            )
        })?;
        Ok(Self {
            dir: dir.to_path_buf(),
            request_id: request_id.to_string(),
        })
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        marker_path(&self.dir, &self.request_id, CANCEL_SUFFIX).exists()
    }
}

impl Drop for CancelMarker {
    fn drop(&mut self) {
        // 尽力清理：失败不改变调用结果（残留标记只影响同名请求的下一次取消判定）。
        let _live_removed =
            std::fs::remove_file(marker_path(&self.dir, &self.request_id, LIVE_SUFFIX));
        let _cancel_removed =
            std::fs::remove_file(marker_path(&self.dir, &self.request_id, CANCEL_SUFFIX));
    }
}

/// 对话尾部条数上限（历史查询必须有界；渲染侧另有行数封顶）。
pub const MAX_CONVERSATION_TAIL: usize = 100;

/// 对话尾回扫的消息条数上限（ADR-068：剪枝后按页补齐，但扫描量有界）。
pub const MAX_TAIL_SCAN: usize = 4 * MAX_CONVERSATION_TAIL;

/// 对话尾部条目（FR-741／742：`view.chat` 历史视图数据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationEntry {
    /// 消息 ID（`MSG-{seq}`）。
    pub id: String,
    /// 角色（`user`／`assistant`／`tool`，FR-722 口径）。
    pub role: String,
    /// 正文（messages 表 `content_ref` 列承载的文本）。
    pub content: String,
    /// Unix 微秒时间戳。
    pub ts_us: i64,
}

/// 会话对话尾部（时间正序；GUI 对话历史与 Web 对话页共用，FR-741／FR-742）。
/// 权限＝`SessionRead`（对话正文属会话读面，与 `show_session` 同档）。
///
/// 会话不存在 → `not_found`（不把不存在的会话伪装成“正确的空”，FR-622 口径）；
/// 存在但尚无消息 → 空列表（正确的空）。SQL 只在 store（ADR-018）。
///
/// # Errors
///
/// 权限不足、会话不存在、`max` 为 0 或超过 [`MAX_CONVERSATION_TAIL`]、数据库
/// 查询失败时返回 [`WhError`]。
pub fn conversation_tail(
    conn: &duckdb::Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    max: usize,
) -> Result<Vec<ConversationEntry>, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let session = session_id.trim();
    if session.is_empty() {
        return Err(WhError::invalid_state("对话尾部需要非空 session ID"));
    }
    if max == 0 || max > MAX_CONVERSATION_TAIL {
        return Err(WhError::invalid_state(format!(
            "对话尾部 max 必须在 1..={MAX_CONVERSATION_TAIL}"
        )));
    }
    if !whcode_store::overview::session_exists(conn, session)? {
        return Err(WhError::new(
            ErrorCode::NotFound,
            format!("会话 {session} 不存在"),
        ));
    }
    // ADR-068 决策 2：剪枝后有效区可能稀疏，因此按页回扫直到凑够 max 条有效消息；
    // 扫描总量以 MAX_TAIL_SCAN 为界（不因剪枝把一次读变成全表扫）。
    let boundary = crate::rewind::active_boundary(conn, session)?;
    let mut cursor = None;
    let mut collected: Vec<ConversationEntry> = Vec::with_capacity(max);
    let mut scanned = 0usize;
    while collected.len() < max && scanned < MAX_TAIL_SCAN {
        let want = (max - collected.len()).min(MAX_TAIL_SCAN - scanned).max(1);
        let page = whcode_store::query::messages_page(
            conn,
            session,
            whcode_store::query::Direction::Backward,
            cursor,
            want,
        )?;
        if page.items.is_empty() {
            break;
        }
        for row in page.items {
            scanned += 1;
            if let Some(seq) = crate::rewind::message_seq(&row.id)
                && !crate::rewind::seq_is_active(seq, boundary)
            {
                continue;
            }
            collected.push(ConversationEntry {
                id: row.id,
                role: row.role,
                content: row.content_ref,
                ts_us: row.ts_us,
            });
            if collected.len() == max {
                break;
            }
        }
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    collected.reverse();
    Ok(collected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::ErrorCode;
    use whcode_llm::StubProvider;
    use whcode_llm::http::profile::{AuthScheme, CredentialRef};
    use whcode_store::apply_migrations;

    use crate::{DefaultPolicy, NewSession, actor_with_all_capabilities, new_session};

    /// 桩工厂：返回 `StubProvider`（不联网）。
    struct StubFactory;

    impl ProviderFactory for StubFactory {
        fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn Provider>, WhError> {
            Ok(Box::new(StubProvider::new()))
        }
    }

    /// 待接线工厂：模拟 `whcode-llm` HTTP 客户端尚未交付的装配路径。
    struct PendingFactory;

    impl ProviderFactory for PendingFactory {
        fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn Provider>, WhError> {
            Err(WhError::invalid_state(
                "待接线：whcode-llm 的 HTTP 客户端未就绪（结构化失败，不伪造调用成功）",
            ))
        }
    }

    fn migrated() -> duckdb::Connection {
        let conn = duckdb::Connection::open_in_memory().expect("内存库");
        apply_migrations(&conn).expect("迁移");
        conn
    }

    fn profile(name: &str) -> ProviderProfile {
        ProviderProfile {
            name: name.to_string(),
            protocol: whcode_llm::http::profile::Protocol::OpenAi,
            base_url: "https://api.example.com".to_string(),
            path: "/v1/chat/completions".to_string(),
            query: Vec::new(),
            model: "test-model".to_string(),
            models: Vec::new(),
            auth: AuthScheme::None,
            extra_headers: Vec::new(),
            extra_body: serde_json::Value::Null,
            connect_timeout_ms: 1_000,
            read_timeout_ms: 2_000,
            total_timeout_ms: 3_000,
            max_tokens: 64,
        }
    }

    fn registry(name: &str) -> ProviderRegistry {
        ProviderRegistry::from_profiles(vec![profile(name)]).expect("注册表")
    }

    fn temp_dir(_tag: &str) -> PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-llm-app-test").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("临时目录");
        dir
    }

    /// 建一个会话并返回其 ID（`llm run` 的前置）。
    fn session(conn: &mut duckdb::Connection, now_ms: u64) -> String {
        let row = new_session(
            conn,
            &DefaultPolicy,
            &actor_with_all_capabilities("llm-test"),
            NewSession {
                title: "LLM 测试会话".to_string(),
                model: None,
                cwd: None,
            },
            now_ms,
        )
        .expect("新建会话");
        row.id
    }

    fn request(session_id: &str, prompt: &str) -> LlmRunRequest {
        LlmRunRequest {
            session_id: session_id.to_string(),
            provider: "p".to_string(),
            prompt: prompt.to_string(),
            model: None,
            max_tokens: None,
            thinking_level: None,
            request_id: None,
        }
    }

    #[test]
    fn registry_parses_bare_array_and_wrapper() {
        let bare = r#"[{"name":"p","protocol":"openai",
            "base_url":"https://api.example.com","model":"test-model",
            "auth":{"type":"none"}}]"#;
        assert_eq!(
            ProviderRegistry::from_json(bare).expect("裸数组").names(),
            vec!["p".to_string()]
        );
        let wrapped = format!("{{\"profiles\":{bare}}}");
        assert_eq!(
            ProviderRegistry::from_json(&wrapped)
                .expect("包装对象")
                .names(),
            vec!["p".to_string()]
        );
        let empty = ProviderRegistry::from_json("[]").expect_err("空表必须拒绝");
        assert_eq!(empty.code, ErrorCode::InvalidState);
    }

    #[test]
    fn registry_rejects_duplicate_names_and_oversized_files() {
        let duplicate = ProviderRegistry::from_profiles(vec![profile("p"), profile("p")])
            .expect_err("重名必须拒绝");
        assert_eq!(duplicate.code, ErrorCode::InvalidState);
        assert!(duplicate.message.contains("重复"), "{duplicate}");

        let dir = temp_dir("oversized");
        let path = dir.join("profiles.json");
        // 超过 64 KiB 的内容：解析前先按元数据拒绝（不把大文件读进内存）。
        let padding = " ".repeat(usize::try_from(MAX_PROFILE_FILE_BYTES).expect("上限") + 1);
        std::fs::write(&path, format!("[{padding}]")).expect("写入");
        let err = ProviderRegistry::load(&path).expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("上限"), "{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_rejects_unknown_session_provider_and_empty_prompt() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("reject");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);

        let unknown_session = run(
            &conn,
            &policy,
            &actor,
            &context,
            &request("S-不存在", "hello"),
            1,
        )
        .expect_err("未知会话必须拒绝");
        assert_eq!(unknown_session.code, ErrorCode::NotFound);

        let empty_prompt = run(&conn, &policy, &actor, &context, &request(&id, "  "), 1)
            .expect_err("空提示词必须拒绝");
        assert_eq!(empty_prompt.code, ErrorCode::InvalidState);

        let mut unknown_provider = request(&id, "hello");
        unknown_provider.provider = "not-registered".to_string();
        let err = run(&conn, &policy, &actor, &context, &unknown_provider, 1)
            .expect_err("未知剖面必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("p"), "错误必须列出已注册剖面：{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T452／FR-823：模型解析链显式——覆盖优先、目录非空时必须为成员、空目录保留自由
    /// 覆盖；目录外取值给出可选清单，不静默回退默认模型。
    #[test]
    fn model_resolution_requires_catalogue_membership_when_declared() {
        let entry = |id: &str| whcode_llm::http::profile::ProfileModel {
            id: id.to_string(),
            label: String::new(),
            capabilities: Vec::new(),
            thought_levels: Vec::new(),
            thought_level_default: None,
            thinking_level_map: None,
        };
        let mut catalogue = profile("p");
        catalogue.model = "m-large".to_string();
        catalogue.models = vec![entry("m-large"), entry("m-fast")];
        assert_eq!(
            resolve_model(&catalogue, None).expect("默认模型"),
            "m-large"
        );
        assert_eq!(
            resolve_model(&catalogue, Some(" m-fast ")).expect("显式覆盖（去首尾空白）"),
            "m-fast"
        );
        let err = resolve_model(&catalogue, Some("gpt-x")).expect_err("目录外必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("m-fast"), "错误须列出可选模型：{err}");

        let free = profile("p");
        assert_eq!(
            resolve_model(&free, Some("anything")).expect("空目录自由覆盖"),
            "anything"
        );
        assert_eq!(
            resolve_model(&free, Some("   ")).expect("空白覆盖回退默认"),
            "test-model"
        );
        let mut empty = profile("p");
        empty.model = String::new();
        let err = resolve_model(&empty, None).expect_err("双空必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    #[test]
    fn run_streams_through_factory_with_bounded_events() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("stream");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        let prompt = "a".repeat(100);
        let outcome =
            run(&conn, &policy, &actor, &context, &request(&id, &prompt), 42).expect("桩调用成功");

        assert_eq!(outcome.text, prompt, "正文必须完整拼接");
        assert_eq!(outcome.chunks.len(), 4, "100 字符按 32 切块");
        assert!(outcome.completed);
        assert!(!outcome.truncated);
        assert_eq!(outcome.integrity_gaps, 0);
        assert_eq!(outcome.usage.expect("计量").prompt_tokens, 25);
        assert_eq!(outcome.events.len(), 4 + 2, "开始 + 每 chunk + 完成");
        let serialized_events = serde_json::to_string(&outcome.events).expect("序列化");
        assert!(
            !serialized_events.contains(&prompt),
            "事件不得复制提示词正文（FR-203）"
        );
        assert!(
            !marker_path(&dir, &outcome.request_id, LIVE_SUFFIX).exists(),
            "活跃标记必须在调用结束后清理"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_caps_chunks_and_marks_truncation() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("cap");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        // 40 000 字符 → 1250 chunk，超过 1024 上限。
        let outcome = run(
            &conn,
            &policy,
            &actor,
            &context,
            &request(&id, &"b".repeat(40_000)),
            7,
        )
        .expect("桩调用成功");
        assert!(outcome.truncated, "超限必须显式标记，不得静默截断");
        assert_eq!(outcome.chunks.len(), MAX_STREAM_CHUNKS);
        assert!(outcome.text.len() <= MAX_OUTPUT_BYTES);
        assert!(!outcome.completed, "截断时不应伪造终结 chunk");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_surfaces_pending_factory_error_without_faking_success() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = PendingFactory;
        let dir = temp_dir("pending");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        let err = run(&conn, &policy, &actor, &context, &request(&id, "hello"), 1)
            .expect_err("待接线必须结构化失败");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("待接线"), "{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_requires_live_marker_and_takes_effect_before_next_chunk() {
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("cancel");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };

        let missing =
            cancel(&policy, &actor, &context, "no-such-request").expect_err("未知请求必须拒绝");
        assert_eq!(missing.code, ErrorCode::NotFound);

        let marker = CancelMarker::begin(&dir, "req-1").expect("活跃标记");
        let outcome = cancel(&policy, &actor, &context, "req-1").expect("取消请求");
        assert_eq!(outcome.state, "cancel_requested");
        assert_eq!(outcome.effective, "before_next_chunk");
        assert!(marker.is_cancelled(), "取消标记必须被 run 侧读取");
        drop(marker);
        assert!(
            !marker_path(&dir, "req-1", LIVE_SUFFIX).exists()
                && !marker_path(&dir, "req-1", CANCEL_SUFFIX).exists(),
            "活跃与取消标记都必须随调用结束清理"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelled_run_reports_effective_point() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("cancelled-run");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        // 预先放置取消标记：调用在第一个 chunk 之前停止。
        std::fs::write(marker_path(&dir, "req-pre", CANCEL_SUFFIX), b"cancel").expect("取消标记");
        let mut req = request(&id, &"c".repeat(200));
        req.request_id = Some("req-pre".to_string());
        let err = run(&conn, &policy, &actor, &context, &req, 1).expect_err("取消必须生效");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let details = err.details.expect("details");
        assert_eq!(details["effective"], "before_next_chunk");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn credential_value_never_appears_in_results_or_debug() {
        let mut conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let policy = DefaultPolicy;
        let dir = temp_dir("secret");
        let secret_path = dir.join("api-key.txt");
        std::fs::write(&secret_path, "sk-test-secret\n").expect("凭据文件");
        let mut with_auth = profile("p");
        with_auth.auth = AuthScheme::Header {
            name: "x-api-key".to_string(),
            prefix: String::new(),
            credential: CredentialRef::File(secret_path),
        };
        let registry = ProviderRegistry::from_profiles(vec![with_auth]).expect("注册表");
        let factory = StubFactory;
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        let outcome =
            run(&conn, &policy, &actor, &context, &request(&id, "hello"), 1).expect("桩调用成功");
        let serialized = serde_json::to_string(&outcome).expect("序列化");
        assert!(!serialized.contains("sk-test-secret"), "结果不得含密钥");
        assert!(
            !format!("{registry:?}").contains("sk-test-secret"),
            "Debug 不得含密钥"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// K 域 API Key 遮蔽（ZC-021）：模型目录只给声明选项，凭据值与端点不进目录输出。
    #[test]
    fn model_catalogue_never_exposes_credentials_or_endpoints() {
        let actor = actor_with_all_capabilities("llm-test");
        let dir = temp_dir("catalogue-secret");
        let secret_path = dir.join("api-key.txt");
        std::fs::write(&secret_path, "sk-test-secret\n").expect("凭据文件");
        let mut with_auth = profile("p");
        with_auth.auth = AuthScheme::Header {
            name: "x-api-key".to_string(),
            prefix: String::new(),
            credential: CredentialRef::File(secret_path),
        };
        let registry = ProviderRegistry::from_profiles(vec![with_auth]).expect("注册表");
        let factory = StubFactory;
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let catalogue = model_catalogue(&DefaultPolicy, &actor, &context).expect("目录可读");
        let rendered = format!("{catalogue:?}");
        assert!(!rendered.contains("sk-test-secret"), "目录不得含密钥");
        assert!(!rendered.contains("api.example.com"), "目录不得含端点");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_capability_is_permission_denied() {
        let mut conn = migrated();
        let registry = registry("p");
        let factory = StubFactory;
        let dir = temp_dir("denied");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let id = session(&mut conn, 1_700_000_000_000);
        let weak = Actor::new("weak", []);
        let err = run(
            &conn,
            &DefaultPolicy,
            &weak,
            &context,
            &request(&id, "hi"),
            1,
        )
        .expect_err("无能力必须拒绝");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        assert!(!err.retryable);
        let cancel_err =
            cancel(&DefaultPolicy, &weak, &context, "req").expect_err("取消同样受权限约束");
        assert_eq!(cancel_err.code, ErrorCode::PermissionDenied);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T288／FR-775／ADR-068：对话尾按剪枝边界过滤，且回扫量有界。
    #[test]
    fn conversation_tail_respects_rewind_boundary() {
        let conn = migrated();
        whcode_store::create_session_with_id(&conn, "S-R", "剪枝", "active", 1_000).expect("创建");
        for seq in 1..=4i64 {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
                 VALUES (?, 'S-R', 'user', ?, 10, current_timestamp, NULL)",
                duckdb::params![format!("MSG-{seq}"), format!("ref-{seq}")],
            )
            .expect("消息");
        }
        for (seq, kind) in [
            (1, "TurnStarted"),
            (2, "TurnFinished"),
            (3, "TurnStarted"),
            (4, "TurnFinished"),
        ] {
            conn.execute(
                "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                     kind, payload_json, ts, persistence_level)
                 VALUES (?, ?, 'S-R', NULL, NULL, NULL, ?, CAST('{}' AS JSON)::VARIANT,
                         current_timestamp, 'redacted')",
                duckdb::params![seq, format!("EV-{seq}"), kind],
            )
            .expect("事件");
        }
        whcode_store::rewind::record_rewind(&conn, "S-R", 2, "user").expect("回退");

        let actor = actor_with_all_capabilities("tester");
        let tail = conversation_tail(&conn, &DefaultPolicy, &actor, "S-R", 10).expect("尾部");
        let ids: Vec<&str> = tail.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, vec!["MSG-1", "MSG-2"], "被剪消息不进入对话尾");

        conn.execute(
            "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('MSG-6', 'S-R', 'user', 'ref-6', 10, current_timestamp, NULL)",
            [],
        )
        .expect("新消息");
        let tail = conversation_tail(&conn, &DefaultPolicy, &actor, "S-R", 10).expect("尾部");
        let ids: Vec<&str> = tail.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, vec!["MSG-1", "MSG-2", "MSG-6"]);
    }

    /// T286／FR-773：目录视图按注册表顺序给出选项与 badge（标签空回退 id）。
    #[test]
    fn model_catalogue_lists_declared_options_with_badges() {
        let actor = actor_with_all_capabilities("llm-test");
        let mut with_catalogue = profile("with-catalogue");
        with_catalogue.model = "m-large".to_string();
        with_catalogue.models = vec![
            whcode_llm::http::profile::ProfileModel {
                id: "m-large".to_string(),
                label: "大模型".to_string(),
                capabilities: vec!["tools".to_string(), "vision".to_string()],
                thought_levels: vec![
                    whcode_llm::http::profile::ThoughtLevel {
                        value: "low".to_string(),
                        label: "快速".to_string(),
                    },
                    whcode_llm::http::profile::ThoughtLevel {
                        value: "high".to_string(),
                        label: String::new(),
                    },
                ],
                thought_level_default: Some("high".to_string()),
                thinking_level_map: None,
            },
            whcode_llm::http::profile::ProfileModel {
                id: "m-fast".to_string(),
                label: String::new(),
                capabilities: Vec::new(),
                thought_levels: Vec::new(),
                thought_level_default: None,
                thinking_level_map: None,
            },
        ];
        let mut plain = profile("plain");
        plain.model = String::new();
        let registry =
            ProviderRegistry::from_profiles(vec![with_catalogue, plain]).expect("注册表");
        let factory = StubFactory;
        let dir = temp_dir("catalogue");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let catalogue = model_catalogue(&DefaultPolicy, &actor, &context).expect("目录可读");
        assert_eq!(catalogue.len(), 2, "按注册表顺序");
        assert_eq!(catalogue[0].name, "with-catalogue");
        assert_eq!(catalogue[0].default_model, "m-large");
        assert_eq!(
            catalogue[0]
                .models
                .iter()
                .map(|option| (option.id.as_str(), option.label.as_str()))
                .collect::<Vec<_>>(),
            vec![("m-large", "大模型"), ("m-fast", "m-fast")],
            "badge：显式文案优先，空标签回退 id"
        );
        assert!(
            catalogue[1].models.is_empty(),
            "未声明目录＝空列表（前端回退自由输入）"
        );
        // T452／FR-823：能力徽标随目录透传；未声明保持空。
        assert_eq!(
            catalogue[0].models[0].capabilities,
            vec!["tools".to_string(), "vision".to_string()]
        );
        assert!(
            catalogue[0].models[1].capabilities.is_empty(),
            "未声明徽标保持空"
        );
        // T469／FR-839：思考档位随目录透传，顺序保留；未声明为空且无默认。
        assert_eq!(
            catalogue[0].models[0]
                .thought_levels
                .iter()
                .map(|level| level.value.as_str())
                .collect::<Vec<_>>(),
            vec!["low", "high"]
        );
        assert_eq!(
            catalogue[0].models[0].thought_level_default.as_deref(),
            Some("high")
        );
        assert!(
            catalogue[0].models[1].thought_levels.is_empty()
                && catalogue[0].models[1].thought_level_default.is_none(),
            "未声明档位不伪造默认"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T469／FR-839：失效档位留空不补（不回退默认、不造值）；未请求时取已校验默认。
    #[test]
    fn resolve_thought_level_leaves_invalid_selection_empty() {
        let levels = vec![
            ThoughtLevel {
                value: "low".to_string(),
                label: String::new(),
            },
            ThoughtLevel {
                value: "high".to_string(),
                label: String::new(),
            },
        ];
        assert_eq!(
            resolve_thought_level(&levels, Some("high"), Some("low")).as_deref(),
            Some("low"),
            "声明内取值生效"
        );
        assert_eq!(
            resolve_thought_level(&levels, Some("high"), Some("ultra")),
            None,
            "失效档位留空不补，不回退默认"
        );
        assert_eq!(
            resolve_thought_level(&levels, Some("high"), None).as_deref(),
            Some("high"),
            "未请求时取默认档位"
        );
        assert_eq!(
            resolve_thought_level(&levels, None, None),
            None,
            "无默认且未请求＝留空"
        );
        assert_eq!(
            resolve_thought_level(&[], Some("high"), Some("high")),
            None,
            "未声明档位时任何取值都不生效"
        );
    }

    /// z.K.123／FR-839：档位展示词条键对齐上游 `thoughtLevelLabels` 词表——
    /// 关闭类与开启类别名归一、去首尾空白且不区分大小写；未知值返回 `None`，
    /// 由调用方回退到剖面提供的档位名（不按名称猜强度）。
    #[test]
    fn thought_level_label_key_maps_upstream_aliases() {
        for value in [
            "off", "disabled", "false", "no", "none", "nothink", "no-think", "no_think", " OFF ",
        ] {
            assert_eq!(
                thought_level_label_key(value),
                Some("gui.chat.thinking.level.off"),
                "{value}"
            );
        }
        for value in ["on", "enable", "enabled", "true", " True "] {
            assert_eq!(
                thought_level_label_key(value),
                Some("gui.chat.thinking.level.on"),
                "{value}"
            );
        }
        for (value, key) in [
            ("minimal", "gui.chat.thinking.level.minimal"),
            ("low", "gui.chat.thinking.level.low"),
            ("medium", "gui.chat.thinking.level.medium"),
            ("high", "gui.chat.thinking.level.high"),
            ("xhigh", "gui.chat.thinking.level.xhigh"),
            ("extra-high", "gui.chat.thinking.level.xhigh"),
            ("extra_high", "gui.chat.thinking.level.xhigh"),
            ("max", "gui.chat.thinking.level.max"),
            ("ultra", "gui.chat.thinking.level.ultra"),
        ] {
            assert_eq!(thought_level_label_key(value), Some(key), "{value}");
        }
        for value in [
            "light",
            "shallow",
            "balanced",
            "default",
            "normal",
            "standard",
            "deep",
            "maximum",
            "very-high",
            "very_high",
            "custom",
            "",
        ] {
            assert_eq!(thought_level_label_key(value), None, "{value} 走剖面名回退");
        }
    }

    /// z.K.123：阶梯进度按非关闭序列计数——关闭项不占位；自动／失效／关闭类为零；
    /// 单档有效选择为满进度。
    #[test]
    fn thought_level_ladder_counts_non_off_positions() {
        let level = |value: &str| ThoughtLevel {
            value: value.to_string(),
            label: String::new(),
        };
        let levels = vec![level("off"), level("low"), level("high"), level("max")];
        assert_eq!(thought_level_ladder(None, &levels), (0, 3));
        assert_eq!(thought_level_ladder(Some("off"), &levels), (0, 3));
        assert_eq!(thought_level_ladder(Some("low"), &levels), (1, 3));
        assert_eq!(thought_level_ladder(Some("HIGH"), &levels), (2, 3));
        assert_eq!(thought_level_ladder(Some("max"), &levels), (3, 3));
        assert_eq!(thought_level_ladder(Some("stale"), &levels), (0, 3));
        let single = vec![level("high")];
        assert_eq!(thought_level_ladder(Some("high"), &single), (1, 1));
        let only_off = vec![level("off")];
        assert_eq!(thought_level_ladder(Some("off"), &only_off), (0, 0));
    }

    /// z.K.123：`Ctrl+T` 循环按声明顺序推进并回绕；自动／失效从首个档位开始；单档只读。
    #[test]
    fn thought_level_next_wraps_in_declared_order() {
        let level = |value: &str| ThoughtLevel {
            value: value.to_string(),
            label: String::new(),
        };
        let levels = vec![level("low"), level("medium"), level("high")];
        assert_eq!(thought_level_next(None, &levels).as_deref(), Some("low"));
        assert_eq!(
            thought_level_next(Some("stale"), &levels).as_deref(),
            Some("low")
        );
        assert_eq!(
            thought_level_next(Some("low"), &levels).as_deref(),
            Some("medium")
        );
        assert_eq!(
            thought_level_next(Some("medium"), &levels).as_deref(),
            Some("high")
        );
        assert_eq!(
            thought_level_next(Some("high"), &levels).as_deref(),
            Some("low")
        );
        assert_eq!(
            thought_level_next(Some(" HIGH "), &levels).as_deref(),
            Some("low")
        );
        let single = vec![level("high")];
        assert_eq!(
            thought_level_next(Some("high"), &single).as_deref(),
            Some("high")
        );
        assert_eq!(thought_level_next(None, &[]), None);
    }

    /// T469／FR-839：显式档位选择必须可解释——未声明、取值越界与缺目录都显式报错；
    /// 未给定档位保持 `None`（协议层随后取已校验默认）。
    #[test]
    fn explicit_thinking_level_is_validated_against_declaration() {
        let mut profile = profile("provider");
        profile.model = "m".to_string();
        let mut entry = whcode_llm::http::profile::ProfileModel {
            id: "m".to_string(),
            label: String::new(),
            capabilities: Vec::new(),
            thought_levels: Vec::new(),
            thought_level_default: None,
            thinking_level_map: None,
        };
        profile.models = vec![entry.clone()];
        assert_eq!(
            validate_thinking_level(&profile, "m", None).expect("未给定"),
            None
        );
        let err = validate_thinking_level(&profile, "m", Some("high")).expect_err("未声明档位");
        assert!(err.message.contains("未声明思考档位"), "{err}");

        entry.thought_levels = vec![
            whcode_llm::http::profile::ThoughtLevel {
                value: "low".to_string(),
                label: String::new(),
            },
            whcode_llm::http::profile::ThoughtLevel {
                value: "high".to_string(),
                label: String::new(),
            },
        ];
        profile.models = vec![entry];
        assert_eq!(
            validate_thinking_level(&profile, "m", Some("high")).expect("声明内"),
            Some("high".to_string())
        );
        let err = validate_thinking_level(&profile, "m", Some("ultra")).expect_err("越界");
        assert!(err.message.contains("可用：low／high"), "{err}");

        profile.models.clear();
        let err = validate_thinking_level(&profile, "m", Some("high")).expect_err("缺目录");
        assert!(err.message.contains("未在剖面"), "{err}");
    }

    /// T286／FR-773：装配根未接线与权限不足都必须显式失败，不返回空清单冒充可用。
    #[test]
    fn model_catalogue_reports_missing_assembly_and_permission() {
        let actor = actor_with_all_capabilities("llm-test");
        let factory = StubFactory;
        let dir = temp_dir("catalogue-absent");
        let unconfigured = LlmContext {
            subagents: false,
            registry: None,
            registry_error: Some("未设置 WHCODE_LLM_PROFILES"),
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let err =
            model_catalogue(&DefaultPolicy, &actor, &unconfigured).expect_err("未接线必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("WHCODE_LLM_PROFILES"), "{err}");

        let registry = registry("p");
        let context = LlmContext {
            subagents: false,
            registry: Some(&registry),
            registry_error: None,
            factory: &factory,
            cancel_dir: &dir,
            shell: None,
            lsp: None,
            mcp_cache: None,
        };
        let weak = Actor::new("weak", []);
        let err = model_catalogue(&DefaultPolicy, &weak, &context).expect_err("读目录需读能力");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// K 域 Coding Plan 与配额（本地部分）：无锚点显空、不伪造用量与配额数值。
    #[test]
    fn local_usage_snapshot_without_anchor_is_empty_and_quota_is_explicitly_absent() {
        let conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let snapshot = local_usage_snapshot(&DefaultPolicy, &actor, &conn).expect("读取");
        assert_eq!(snapshot.source, "usage_anchor.last_successful_request");
        assert!(snapshot.last_request.is_none(), "无锚点不得造样本");
        assert_eq!(snapshot.totals, LocalUsageTotals::default());
        assert!(!snapshot.provider_quota.available, "供应商配额无本地数据源");
        assert_eq!(snapshot.provider_quota.state, "no_local_source");
        assert!(!snapshot.cross_session.available);
        assert_eq!(snapshot.cross_session.state, "requires_store_aggregate");
    }

    /// 有锚点：样本与合计同源；缓存字段未报告时保持 `None`（不补 0、不保留旧值）。
    #[test]
    fn local_usage_snapshot_reads_anchor_and_never_fills_missing_cache() {
        let conn = migrated();
        let actor = actor_with_all_capabilities("llm-test");
        let anchor = |cached: Option<u64>| whcode_store::UsageAnchor {
            provider: "sensenova".to_string(),
            model: "6.8-flash-lite".to_string(),
            prompt_tokens: 200,
            completion_tokens: 7,
            prompt_chars: 800,
            cached_prompt_tokens: cached,
            ts_ms: 1_700_000_000_000,
        };
        whcode_store::save_anchor(&conn, &anchor(Some(150))).expect("写锚点");
        let snapshot = local_usage_snapshot(&DefaultPolicy, &actor, &conn).expect("读取");
        let sample = snapshot.last_request.expect("有锚点");
        assert_eq!((sample.prompt_tokens, sample.completion_tokens), (200, 7));
        assert_eq!(sample.chars_per_token, Some(4.0));
        assert_eq!(sample.cache_hit_rate, Some(0.75));
        assert_eq!(sample.observed_at_ms, 1_700_000_000_000);
        assert_eq!(snapshot.totals.total_tokens, 207);
        assert_eq!(snapshot.totals.cached_prompt_tokens, Some(150));

        whcode_store::save_anchor(&conn, &anchor(None)).expect("覆盖锚点");
        let snapshot = local_usage_snapshot(&DefaultPolicy, &actor, &conn).expect("读取");
        let sample = snapshot.last_request.expect("有锚点");
        assert_eq!(sample.cached_prompt_tokens, None, "未报告不得补 0");
        assert_eq!(sample.cache_hit_rate, None);
        assert_eq!(snapshot.totals.cached_prompt_tokens, None);
    }

    #[test]
    fn local_usage_snapshot_requires_read_capability() {
        let conn = migrated();
        let weak = Actor::new("weak", []);
        let err = local_usage_snapshot(&DefaultPolicy, &weak, &conn).expect_err("需读能力");
        assert_eq!(err.code, ErrorCode::PermissionDenied);
    }

    #[test]
    fn registry_accessors_expose_declared_profiles() {
        let registry = registry("p");
        assert_eq!(registry.profile_names(), vec!["p".to_string()]);
        assert_eq!(registry.profiles().len(), 1);
        assert_eq!(registry.profiles()[0].name, "p");
    }

    #[test]
    fn registry_rejects_invalid_json_oversized_count_and_empty_name() {
        let invalid = ProviderRegistry::from_json("{not-json").expect_err("非法 JSON");
        assert_eq!(invalid.code, ErrorCode::InvalidState);
        assert!(invalid.message.contains("JSON"), "{invalid}");

        let too_many: Vec<ProviderProfile> = (0..=MAX_PROFILES)
            .map(|index| profile(&format!("p{index}")))
            .collect();
        let err = ProviderRegistry::from_profiles(too_many).expect_err("超过上限");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("上限"), "{err}");

        let empty_name = ProviderRegistry::from_profiles(vec![profile("  ")]).expect_err("空名");
        assert_eq!(empty_name.code, ErrorCode::InvalidState);
        assert!(empty_name.message.contains("name"), "{empty_name}");
    }

    #[test]
    fn load_missing_profile_file_is_actionable() {
        let dir = temp_dir("missing");
        let path = dir.join("does-not-exist.json");
        let err = ProviderRegistry::load(&path).expect_err("缺失文件必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("不可读"), "{err}");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn credential_paths_must_be_absolute_outside_workspace_without_parent_dir() {
        let workspace = temp_dir("cred-workspace");
        let outside = temp_dir("cred-outside");
        let with_file = |path: &Path| {
            let mut entry = profile("p");
            entry.auth = AuthScheme::Bearer {
                credential: whcode_llm::http::profile::CredentialRef::File(path.to_path_buf()),
            };
            entry
        };
        let build =
            |path: &Path| ProviderRegistry::from_profiles(vec![with_file(path)]).expect("注册表");

        let relative = build(Path::new("secret.key"));
        let err = relative
            .validate_credential_paths(&workspace)
            .expect_err("相对路径必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("绝对路径"), "{err}");

        let parent = workspace.join("..").join("secret.key");
        let err = build(&parent)
            .validate_credential_paths(&workspace)
            .expect_err("含 .. 必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains(".."), "{err}");

        let inside = workspace.join("secret.key");
        let err = build(&inside)
            .validate_credential_paths(&workspace)
            .expect_err("工作区内路径必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("工作区内"), "{err}");

        let valid = outside.join("secret.key");
        build(&valid)
            .validate_credential_paths(&workspace)
            .expect("仓库外绝对路径应通过");

        let _cleanup = std::fs::remove_dir_all(&workspace);
        let _cleanup = std::fs::remove_dir_all(&outside);
    }
}
