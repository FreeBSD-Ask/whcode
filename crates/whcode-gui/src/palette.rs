//! 命令面板与快捷键注册表（T444／FR-815／ADR-105）。
//!
//! 本模块只做纯逻辑：命令清单、快捷键解析与显示、过滤、选中移动、冲突检测。
//! 渲染与执行在 `lib.rs`——面板执行与菜单路径走同一组 `Message`／`FrontendCommand`，
//! 因此权限检查与审计不因入口不同而分叉（FR-815 判据）。
//!
//! 设计口径：
//! - **来源分组**对齐 4.2.0 矩阵 z.M.073（`docs/ui/command-center-cmd-k.md`）的分组模型
//!   （`Suggested`／`Chat`／`Navigation`／`Panels`／`Configure`／`App`），空组不展示；
//! - **面板快捷键**默认平台主修饰键 + `K`（macOS 为 Command，其余为 Ctrl）；
//! - **可配置**由装配根传入覆盖（`ui.shortcuts`，动作 id → 绑定串），本模块负责
//!   解析与冲突检测；非法覆盖在装配期显式报错，不静默回落；
//! - **冲突**同一快捷键绑定到多个动作时禁止执行（`action_for` 返回 `None`），
//!   由面板页脚显式提示——猜一个执行比不执行更危险。

use std::collections::HashMap;

use whcode_domain::i18n::I18n;

/// 快捷键的键位部分（字符键或具名键）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// 字符键（已归一化为小写；`K` 与 `k` 等价）。
    Char(char),
    /// 回车。
    Enter,
    /// Esc。
    Escape,
    /// 上方向键。
    Up,
    /// 下方向键。
    Down,
    /// Tab。
    Tab,
}

impl Key {
    /// 从字符键构造（归一化小写；非 ASCII 字符不参与快捷键）。
    #[must_use]
    pub fn from_char(character: char) -> Option<Self> {
        let lower = character.to_ascii_lowercase();
        lower.is_ascii().then_some(Self::Char(lower))
    }

    /// 显示名（`Enter`／`Esc` 等具名键，字符键为大写字母）。
    #[must_use]
    pub fn display(self) -> String {
        match self {
            Self::Char(character) => character.to_ascii_uppercase().to_string(),
            Self::Enter => "Enter".to_string(),
            Self::Escape => "Esc".to_string(),
            Self::Up => "Up".to_string(),
            Self::Down => "Down".to_string(),
            Self::Tab => "Tab".to_string(),
        }
    }
}

/// 一个快捷键：平台主修饰键（Command／Ctrl）＋可选 Alt／Shift ＋键位。
///
/// `ctrl` 与 `cmd` 在配置里是**同一个**修饰键：平台主键口径（macOS 为 Command，
/// 其余为 Ctrl）。这样配置不会在跨平台上出现“同一行文字、不同物理键”的漂移。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// 平台主修饰键（macOS Command，其余 Ctrl）。
    pub primary: bool,
    /// Alt／Option。
    pub alt: bool,
    /// Shift。
    pub shift: bool,
    /// 键位。
    pub key: Key,
}

impl Shortcut {
    /// 解析绑定串：`primary+k`、`ctrl+shift+p`、`alt+enter` 等。
    ///
    /// # Errors
    ///
    /// 空串、未知修饰键、重复修饰键、缺失键位或多字符键位时返回可操作错误文本。
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("快捷键为空".to_string());
        }
        let mut primary = false;
        let mut alt = false;
        let mut shift = false;
        let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
        let (key_part, modifier_parts) = parts
            .split_last()
            .ok_or_else(|| "快捷键格式非法".to_string())?;
        for modifier in modifier_parts {
            match modifier.to_ascii_lowercase().as_str() {
                "primary" | "cmd" | "command" | "ctrl" | "control" | "meta" => {
                    if primary {
                        return Err(format!("快捷键修饰键重复：{modifier}"));
                    }
                    primary = true;
                }
                "alt" | "option" | "opt" => {
                    if alt {
                        return Err(format!("快捷键修饰键重复：{modifier}"));
                    }
                    alt = true;
                }
                "shift" => {
                    if shift {
                        return Err(format!("快捷键修饰键重复：{modifier}"));
                    }
                    shift = true;
                }
                other => return Err(format!("未知修饰键：{other}")),
            }
        }
        let key = match key_part.to_ascii_lowercase().as_str() {
            "enter" | "return" => Key::Enter,
            "escape" | "esc" => Key::Escape,
            "up" => Key::Up,
            "down" => Key::Down,
            "tab" => Key::Tab,
            _ => {
                let mut chars = key_part.chars();
                let character = chars.next().ok_or_else(|| "快捷键缺少键位".to_string())?;
                if chars.next().is_some() {
                    return Err(format!("快捷键键位必须为单个字符：{key_part}"));
                }
                Key::from_char(character).ok_or_else(|| format!("不支持的键位：{key_part}"))?
            }
        };
        Ok(Self {
            primary,
            alt,
            shift,
            key,
        })
    }

    /// 显示串（平台主修饰键显示为 `Ctrl/Cmd`）。
    ///
    /// 不在本 crate 判定操作系统（分层纪律：平台条件编译只允许出现在
    /// `whcode-platform`）；界面文案用中性写法，实际匹配由 iced 的
    /// `Modifiers::command()` 按平台给出。
    #[must_use]
    pub fn display(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.primary {
            parts.push("Ctrl/Cmd".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(self.key.display());
        parts.join("+")
    }

    /// 是否与一次按键事件匹配（修饰键全等；Shift 产生的字符已由调用方归一化）。
    #[must_use]
    pub fn matches(self, key: Key, primary: bool, alt: bool, shift: bool) -> bool {
        self.key == key && self.primary == primary && self.alt == alt && self.shift == shift
    }

    /// 覆盖项必须含主修饰键或 Alt：裸字符键与既有全局键位（视图切换等）会冲突，
    /// 且无法在文本输入态区分，故装配期显式拒绝。
    #[must_use]
    pub fn is_configurable_binding(self) -> bool {
        self.primary || self.alt
    }

    /// 是否为命令面板兼容入口：primary + P／G（含 primary + Shift + P）。
    ///
    /// 上游 `docs/ui/quickpick-command-palette.md`：Cmd/Ctrl+K 与
    /// Cmd/Ctrl+Shift+P 打开命令中心；Cmd/Ctrl+P 与 Cmd/Ctrl+G 也路由到命令中心。
    #[must_use]
    pub(crate) fn is_compat_palette_open(self) -> bool {
        self.primary
            && !self.alt
            && matches!(self.key, Key::Char('p') | Key::Char('g'))
    }
}

/// 命令来源分组（whcode Command Center 的分组模型）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 建议：新建、设置。
    Suggested,
    /// 对话。
    Chat,
    /// 导航（视图切换）。
    Navigation,
    /// 面板（刷新、主题）。
    Panels,
    /// 配置（计划模式、模型、文件、导出）。
    Configure,
    /// 应用（命令面板自身、退出）。
    App,
}

impl Source {
    /// 全部来源（分组序固定；空组不展示）。
    pub const ALL: [Source; 6] = [
        Self::Suggested,
        Self::Chat,
        Self::Navigation,
        Self::Panels,
        Self::Configure,
        Self::App,
    ];

    /// 来源标签词条键。
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Suggested => "gui.palette.source.suggested",
            Self::Chat => "gui.palette.source.chat",
            Self::Navigation => "gui.palette.source.navigation",
            Self::Panels => "gui.palette.source.panels",
            Self::Configure => "gui.palette.source.configure",
            Self::App => "gui.palette.source.app",
        }
    }
}

/// 范围筛选（`All` ＋ 六个来源；`All` 不写进 `Source`，避免把一个筛选态混入分类）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// 全部来源。
    All,
    /// 单个来源。
    Source(Source),
}

impl Scope {
    /// 范围标签词条键。
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "gui.palette.scope.all",
            Self::Source(source) => source.label_key(),
        }
    }

    /// 是否接受该来源的命令。
    #[must_use]
    pub const fn accepts(self, source: Source) -> bool {
        match self {
            Self::All => true,
            Self::Source(expected) => {
                matches!(
                    (expected, source),
                    (Source::Suggested, Source::Suggested)
                        | (Source::Chat, Source::Chat)
                        | (Source::Navigation, Source::Navigation)
                        | (Source::Panels, Source::Panels)
                        | (Source::Configure, Source::Configure)
                        | (Source::App, Source::App)
                )
            }
        }
    }
}

/// 命令名来源：固定词条键，或视图名（`{view}` 占位）。
#[derive(Debug, Clone, Copy)]
pub enum Name {
    /// 直接词条键。
    Key(&'static str),
    /// 视图标题词条键（`view.<id>`），经 `gui.palette.action.view` 包装。
    View(&'static str),
}

/// 命令效果（与界面消息一一映射；执行由 `lib.rs` 落到既有消息／`FrontendCommand`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// 打开／关闭命令面板。
    OpenPalette,
    /// 新建会话（既有操作面板两步式）。
    NewSession,
    /// 打开设置面板（高级面板）。
    Settings,
    /// 切换视图（参数为 `ViewId::as_str`）。
    View(&'static str),
    /// 刷新快照。
    Refresh,
    /// 切换主题。
    CycleTheme,
    /// 切换计划模式（写面经 `FrontendCommand`）。
    TogglePlan,
    /// 打开添加模型表单。
    AddModel,
    /// 打开工作区文件候选面板（插入提示词）。
    FilePicker,
    /// 打开工作区文件只读预览（T446）。
    PreviewPicker,
    /// 导出事件（写面两步式，经 `FrontendCommand`）。
    EventsExport,
    /// 退出应用。
    Quit,
}

/// 一条命令。
#[derive(Debug, Clone, Copy)]
pub struct Action {
    /// 稳定动作 id（配置覆盖的键；不随文案变化）。
    pub id: &'static str,
    /// 名称来源。
    pub name: Name,
    /// 别名（大小写不敏感子串；覆盖中英常用说法）。
    pub aliases: &'static [&'static str],
    /// 来源分组。
    pub source: Source,
    /// 默认快捷键（`None` = 仅面板可执行）。
    pub default_binding: Option<&'static str>,
    /// 执行效果。
    pub effect: Effect,
}

impl Action {
    /// 名称（按文本层解析）。
    #[must_use]
    pub fn display_name(&self, texts: &I18n) -> String {
        match self.name {
            Name::Key(key) => texts.resolve(key).to_string(),
            Name::View(id) => texts.resolve_fmt(
                "gui.palette.action.view",
                &[("view", texts.resolve(&format!("view.{id}")))],
            ),
        }
    }

    /// 来源标签（按文本层解析）。
    #[must_use]
    pub fn source_label(&self, texts: &I18n) -> String {
        texts.resolve(self.source.label_key()).to_string()
    }

    /// 默认快捷键（解析失败视为无——默认值由本模块单元测试锁定）。
    #[must_use]
    pub fn shortcut(&self) -> Option<Shortcut> {
        self.default_binding
            .and_then(|raw| Shortcut::parse(raw).ok())
    }
}

/// 命令注册表（固定顺序；分组内按声明序展示）。
static REGISTRY: [Action; 17] = [
    // —— Suggested ——
    Action {
        id: "session.new",
        name: Name::Key("gui.sidebar.new_session"),
        aliases: &["new", "new session", "新建", "新会话"],
        source: Source::Suggested,
        default_binding: None,
        effect: Effect::NewSession,
    },
    Action {
        id: "settings.open",
        name: Name::Key("gui.palette.action.settings"),
        aliases: &["settings", "preferences", "设置", "偏好"],
        source: Source::Suggested,
        default_binding: Some("s"),
        effect: Effect::Settings,
    },
    // —— Chat ——
    Action {
        id: "view.chat",
        name: Name::View("chat"),
        aliases: &["chat", "conversation", "对话", "聊天"],
        source: Source::Chat,
        default_binding: Some("7"),
        effect: Effect::View("chat"),
    },
    // —— Navigation ——
    Action {
        id: "view.sessions",
        name: Name::View("sessions"),
        aliases: &["sessions", "会话", "任务列表"],
        source: Source::Navigation,
        default_binding: Some("1"),
        effect: Effect::View("sessions"),
    },
    Action {
        id: "view.tasks",
        name: Name::View("tasks"),
        aliases: &["tasks", "任务", "todo"],
        source: Source::Navigation,
        default_binding: Some("2"),
        effect: Effect::View("tasks"),
    },
    Action {
        id: "view.context",
        name: Name::View("context"),
        aliases: &["context", "上下文"],
        source: Source::Navigation,
        default_binding: Some("3"),
        effect: Effect::View("context"),
    },
    Action {
        id: "view.events",
        name: Name::View("events"),
        aliases: &["events", "事件", "trace"],
        source: Source::Navigation,
        default_binding: Some("4"),
        effect: Effect::View("events"),
    },
    Action {
        id: "view.diff",
        name: Name::View("diff"),
        aliases: &["diff", "差异", "变更"],
        source: Source::Navigation,
        default_binding: Some("6"),
        effect: Effect::View("diff"),
    },
    // —— Panels ——
    Action {
        id: "panel.refresh",
        name: Name::Key("gui.palette.action.refresh"),
        aliases: &["refresh", "reload", "刷新", "重载"],
        source: Source::Panels,
        default_binding: Some("r"),
        effect: Effect::Refresh,
    },
    Action {
        id: "theme.cycle",
        name: Name::Key("gui.palette.action.theme"),
        aliases: &["theme", "appearance", "dark", "light", "主题", "外观"],
        source: Source::Panels,
        default_binding: Some("t"),
        effect: Effect::CycleTheme,
    },
    // —— Configure ——
    Action {
        id: "chat.plan",
        name: Name::Key("gui.palette.action.plan"),
        aliases: &["plan", "计划", "plan mode"],
        source: Source::Configure,
        default_binding: None,
        effect: Effect::TogglePlan,
    },
    Action {
        id: "model.add",
        name: Name::Key("gui.palette.action.add_model"),
        aliases: &["model", "provider", "模型", "供应商"],
        source: Source::Configure,
        default_binding: None,
        effect: Effect::AddModel,
    },
    Action {
        id: "file.preview",
        name: Name::Key("gui.palette.action.file_preview"),
        aliases: &["preview", "view file", "预览", "查看文件"],
        source: Source::Configure,
        default_binding: None,
        effect: Effect::PreviewPicker,
    },
    Action {
        id: "file.picker",
        name: Name::Key("gui.palette.action.file_picker"),
        aliases: &["file", "@", "文件", "附件"],
        source: Source::Configure,
        default_binding: None,
        effect: Effect::FilePicker,
    },
    Action {
        id: "events.export",
        name: Name::Key("gui.palette.action.events_export"),
        aliases: &["export", "导出", "events"],
        source: Source::Configure,
        default_binding: None,
        effect: Effect::EventsExport,
    },
    // —— App ——
    Action {
        id: "palette.open",
        name: Name::Key("gui.palette.action.palette"),
        aliases: &["command palette", "命令面板", "cmd k", "ctrl k"],
        source: Source::App,
        default_binding: Some("primary+k"),
        effect: Effect::OpenPalette,
    },
    Action {
        id: "app.quit",
        name: Name::Key("gui.palette.action.quit"),
        aliases: &["quit", "exit", "退出"],
        source: Source::App,
        default_binding: Some("q"),
        effect: Effect::Quit,
    },
];

/// 命令注册表（只读）。
#[must_use]
pub fn registry() -> &'static [Action] {
    &REGISTRY
}

/// 按 id 查找动作。
#[must_use]
pub fn action(id: &str) -> Option<&'static Action> {
    REGISTRY.iter().find(|action| action.id == id)
}

/// 冲突：同一快捷键绑定了多个动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// 冲突的快捷键。
    pub shortcut: Shortcut,
    /// 涉及的动作 id（≥2，按注册表序）。
    pub actions: Vec<&'static str>,
}

/// 生效绑定与冲突清单。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bindings {
    /// 动作 id → 生效快捷键。
    pub entries: Vec<(&'static str, Shortcut)>,
    /// 冲突清单（同一快捷键多动作；执行被禁止）。
    pub conflicts: Vec<Conflict>,
}

impl Bindings {
    /// 由默认绑定叠加覆盖项构造；覆盖项非法即报错（装配期显式失败）。
    ///
    /// # Errors
    ///
    /// 未知动作 id、绑定串解析失败、或覆盖项不含主修饰键／Alt 时返回可操作错误。
    pub fn resolve(overrides: &[(String, String)]) -> Result<Self, String> {
        if overrides.len() > MAX_SHORTCUT_OVERRIDES {
            return Err(format!(
                "快捷键覆盖条数 {} 超过上限 {MAX_SHORTCUT_OVERRIDES}",
                overrides.len()
            ));
        }
        let mut resolved: Vec<(&'static str, Shortcut)> = REGISTRY
            .iter()
            .filter_map(|action| action.shortcut().map(|shortcut| (action.id, shortcut)))
            .collect();
        for (id, raw) in overrides {
            let Some(action) = action(id) else {
                return Err(format!("未知命令 id：{id}"));
            };
            let shortcut =
                Shortcut::parse(raw).map_err(|err| format!("{id} 的快捷键 {raw:?} 非法：{err}"))?;
            if !shortcut.is_configurable_binding() {
                return Err(format!(
                    "{id} 的快捷键 {raw:?} 缺少 Ctrl／Cmd 或 Alt 修饰键（裸字符键会与文本输入冲突）"
                ));
            }
            if let Some(entry) = resolved
                .iter_mut()
                .find(|(existing, _)| *existing == action.id)
            {
                entry.1 = shortcut;
            } else {
                resolved.push((action.id, shortcut));
            }
        }
        let conflicts = detect_conflicts(&resolved);
        Ok(Self {
            entries: resolved,
            conflicts,
        })
    }

    /// 动作的生效快捷键。
    #[must_use]
    pub fn shortcut_for(&self, id: &str) -> Option<Shortcut> {
        self.entries
            .iter()
            .find(|(existing, _)| *existing == id)
            .map(|(_, shortcut)| *shortcut)
    }

    /// 按快捷键找动作；冲突时返回 `None`（不猜一个执行）。
    #[must_use]
    pub fn action_for(&self, shortcut: Shortcut) -> Option<&'static Action> {
        let mut hits = self
            .entries
            .iter()
            .filter(|(_, bound)| *bound == shortcut)
            .map(|(id, _)| *id);
        let first = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        action(first)
    }
}

/// 快捷键覆盖条数上限（配置有界；动作总数远小于该值，超限即异常输入）。
pub const MAX_SHORTCUT_OVERRIDES: usize = 64;

/// 冲突检测（纯函数；同一快捷键出现 ≥2 次即冲突）。
#[must_use]
pub fn detect_conflicts(entries: &[(&'static str, Shortcut)]) -> Vec<Conflict> {
    let mut groups: HashMap<Shortcut, Vec<(&'static str, usize)>> = HashMap::new();
    for (index, (id, shortcut)) in entries.iter().enumerate() {
        groups.entry(*shortcut).or_default().push((id, index));
    }
    let mut conflicts: Vec<(usize, Conflict)> = groups
        .into_iter()
        .filter(|(_, members)| members.len() > 1)
        .map(|(shortcut, members)| {
            let first = members.iter().map(|(_, index)| *index).min().unwrap_or(0);
            let actions = members.into_iter().map(|(id, _)| id).collect();
            (first, Conflict { shortcut, actions })
        })
        .collect();
    conflicts.sort_by_key(|(index, _)| *index);
    conflicts
        .into_iter()
        .map(|(_, conflict)| conflict)
        .collect()
}

/// 搜索历史上限（上游 Quickpick：按 workspace 隔离、去重、最多 20 条）。
pub const MAX_PALETTE_HISTORY: usize = 20;

/// 面板状态：查询词、范围、选中位置与搜索历史。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteState {
    /// 是否打开。
    pub open: bool,
    /// 查询词。
    pub query: String,
    /// 范围筛选。
    pub scope: Scope,
    /// 选中位置（对当前过滤结果的下标）。
    pub selected: usize,
    /// 当前工作区搜索历史（有界 20；按范围＋查询去重，最近优先）。
    pub history: Vec<String>,
    /// 是否已展开分组“显示更多”（查询变更时复位）。
    pub expanded: bool,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            scope: Scope::All,
            selected: 0,
            history: Vec::new(),
            expanded: false,
        }
    }
}

impl PaletteState {
    /// 打开并重置查询与选中（范围保留上次选择——whcode 的范围 tab 记忆）。
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.expanded = false;
    }

    /// 关闭并清空查询。
    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
        self.expanded = false;
    }

    /// 记录一次非空查询（去重后最近优先，最多 [`MAX_PALETTE_HISTORY`] 条）。
    pub(crate) fn record_history(&mut self) {
        let query = self.query.trim();
        if query.is_empty() {
            return;
        }
        self.history.retain(|item| item != query);
        self.history.insert(0, query.to_string());
        self.history.truncate(MAX_PALETTE_HISTORY);
    }

    /// 切换开关。
    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    /// 查询词变更（选中回到首项，折叠分组“显示更多”）。
    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.selected = 0;
        self.expanded = false;
    }

    /// 范围变更（选中回到首项）。
    pub fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.selected = 0;
    }
}

/// 查询归一化：去首尾空白、小写；`>` 前缀按 whcode 语义限定命令（本面板全是命令，
/// 故仅剥掉前缀；`#`／`@` 的任务／文件范围未实现，按字面匹配——不伪装支持）。
#[must_use]
pub fn normalize_query(query: &str) -> String {
    let trimmed = query.trim();
    let trimmed = trimmed.strip_prefix('>').unwrap_or(trimmed);
    trimmed.trim().to_lowercase()
}

/// 过滤（名称、别名、来源标签；空查询返回范围内全部命令）。
#[must_use]
pub fn filter<'a>(texts: &I18n, state: &PaletteState, registry: &'a [Action]) -> Vec<&'a Action> {
    let needle = normalize_query(&state.query);
    registry
        .iter()
        .filter(|action| state.scope.accepts(action.source))
        .filter(|action| {
            if needle.is_empty() {
                return true;
            }
            action.display_name(texts).to_lowercase().contains(&needle)
                || action
                    .aliases
                    .iter()
                    .any(|alias| alias.to_lowercase().contains(&needle))
                || action.source_label(texts).to_lowercase().contains(&needle)
        })
        .collect()
}

/// 移动选中（循环；空列表保持 0）。
#[must_use]
pub fn moved_selection(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let current_i = i64::try_from(current.min(len.saturating_sub(1))).unwrap_or(0);
    let next = (current_i + i64::from(delta)).rem_euclid(len_i);
    usize::try_from(next).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> I18n {
        I18n::default()
    }

    /// 注册表 id 唯一、默认快捷键可解析（含平台主键）。
    #[test]
    fn registry_ids_unique_and_defaults_parse() {
        let mut ids: Vec<&str> = registry().iter().map(|action| action.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), registry().len(), "动作 id 必须唯一");
        for action in registry() {
            if let Some(raw) = action.default_binding {
                assert!(
                    Shortcut::parse(raw).is_ok(),
                    "{} 的默认快捷键 {raw:?} 不可解析",
                    action.id
                );
            }
        }
        assert_eq!(
            action("palette.open").and_then(Action::shortcut),
            Some(Shortcut {
                primary: true,
                alt: false,
                shift: false,
                key: Key::Char('k'),
            })
        );
    }

    /// 默认绑定无冲突；面板快捷键落在 `primary+k`。
    #[test]
    fn default_bindings_have_no_conflicts() {
        let bindings = Bindings::resolve(&[]).expect("默认绑定");
        assert!(
            bindings.conflicts.is_empty(),
            "默认绑定不得冲突：{:?}",
            bindings.conflicts
        );
    }

    /// 解析：大小写、`ctrl`／`cmd` 同一主修饰键、具名键；非法输入显式报错。
    #[test]
    fn shortcut_parse_and_display() {
        assert_eq!(
            Shortcut::parse("CTRL+Shift+P").expect("解析"),
            Shortcut {
                primary: true,
                alt: false,
                shift: true,
                key: Key::Char('p'),
            }
        );
        assert_eq!(
            Shortcut::parse("cmd+k").expect("解析"),
            Shortcut::parse("control+k").expect("解析")
        );
        assert_eq!(Shortcut::parse("alt+enter").expect("解析").key, Key::Enter);
        assert!(Shortcut::parse("").is_err());
        assert!(Shortcut::parse("ctrl+ctrl+k").is_err());
        assert!(Shortcut::parse("ctrl+k+l").is_err());
        assert!(Shortcut::parse("hyper+k").is_err());
        let shown = Shortcut::parse("primary+k").expect("解析").display();
        assert!(shown.ends_with("+K"), "显示串必须含键位：{shown}");
    }

    /// 覆盖：合法覆盖替换默认；裸字符、未知 id、非法串显式拒绝。
    #[test]
    fn overrides_validated_explicitly() {
        let bindings =
            Bindings::resolve(&[("palette.open".to_string(), "primary+shift+p".to_string())])
                .expect("合法覆盖");
        assert_eq!(
            bindings.shortcut_for("palette.open"),
            Some(Shortcut {
                primary: true,
                alt: false,
                shift: true,
                key: Key::Char('p'),
            })
        );
        assert!(Bindings::resolve(&[("nope".to_string(), "primary+k".to_string())]).is_err());
        assert!(Bindings::resolve(&[("palette.open".to_string(), "k".to_string())]).is_err());
        assert!(Bindings::resolve(&[("palette.open".to_string(), "hyper+k".to_string())]).is_err());
    }

    /// 冲突检测：两个动作绑同一键 → 冲突；按冲突键执行返回 `None`（不猜）。
    #[test]
    fn conflicts_are_detected_and_never_execute() {
        let bindings = Bindings::resolve(&[
            ("theme.cycle".to_string(), "primary+k".to_string()),
            ("palette.open".to_string(), "primary+k".to_string()),
        ])
        .expect("覆盖合法");
        assert_eq!(bindings.conflicts.len(), 1);
        assert_eq!(
            bindings.conflicts[0].actions,
            vec!["theme.cycle", "palette.open"]
        );
        let shortcut = Shortcut::parse("primary+k").expect("解析");
        assert!(
            bindings.action_for(shortcut).is_none(),
            "冲突快捷键不得执行任一动作"
        );
        // 非冲突键照常解析。
        let refresh = Shortcut::parse("r").expect("解析");
        assert_eq!(
            bindings.action_for(refresh).map(|action| action.id),
            Some("panel.refresh")
        );
    }

    /// 过滤：名称、别名、来源标签；范围 tab 只留对应来源；空查询保留全部。
    #[test]
    fn filter_matches_name_alias_and_source() {
        let texts = texts();
        let registry = registry();
        let state = PaletteState::default();
        assert_eq!(filter(&texts, &state, registry).len(), registry.len());

        let mut state = PaletteState::default();
        state.set_query("刷新".to_string());
        let hits = filter(&texts, &state, registry);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "panel.refresh");

        // 英文别名在中文语言下同样可匹配。
        let mut state = PaletteState::default();
        state.set_query("quit".to_string());
        assert_eq!(
            filter(&texts, &state, registry)
                .iter()
                .map(|action| action.id)
                .collect::<Vec<_>>(),
            vec!["app.quit"]
        );

        // 来源标签作为过滤词（中文标题来自文本层）。
        let mut state = PaletteState::default();
        state.set_query(texts.resolve("gui.palette.source.navigation").to_string());
        let hits = filter(&texts, &state, registry);
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|action| action.source == Source::Navigation)
        );

        // `>` 前缀剥掉后按命令匹配。
        let mut state = PaletteState::default();
        state.set_query("> theme".to_string());
        assert_eq!(
            filter(&texts, &state, registry)
                .iter()
                .map(|action| action.id)
                .collect::<Vec<_>>(),
            vec!["theme.cycle"]
        );

        // 范围 tab：Navigation 下不含退出命令。
        let mut state = PaletteState::default();
        state.set_scope(Scope::Source(Source::Navigation));
        let hits = filter(&texts, &state, registry);
        assert!(
            hits.iter()
                .all(|action| action.source == Source::Navigation)
        );
        assert!(hits.iter().all(|action| action.id != "app.quit"));

        // 无命中时是空列表（正确的空，不是错误）。
        let mut state = PaletteState::default();
        state.set_query("不存在的命令词".to_string());
        assert!(filter(&texts, &state, registry).is_empty());
    }

    /// 选中移动：循环、空列表、越界下标都收敛。
    #[test]
    fn selection_moves_and_wraps() {
        assert_eq!(moved_selection(0, 1, 3), 1);
        assert_eq!(moved_selection(2, 1, 3), 0);
        assert_eq!(moved_selection(0, -1, 3), 2);
        assert_eq!(moved_selection(99, 0, 3), 2);
        assert_eq!(moved_selection(0, 1, 0), 0);
    }

    /// z.M.127：搜索历史去重、最近优先、上限 20；查询变更折叠“显示更多”。
    #[test]
    fn history_is_bounded_deduped_and_expanded_resets() {
        let mut state = PaletteState::default();
        for index in 0..(MAX_PALETTE_HISTORY + 5) {
            state.set_query(format!("q{index}"));
            state.record_history();
        }
        assert_eq!(state.history.len(), MAX_PALETTE_HISTORY);
        assert_eq!(state.history[0], format!("q{}", MAX_PALETTE_HISTORY + 4));
        state.set_query("q1".to_string());
        state.record_history();
        assert_eq!(state.history[0], "q1");
        assert_eq!(state.history.len(), MAX_PALETTE_HISTORY);
        state.expanded = true;
        state.set_query("next".to_string());
        assert!(!state.expanded, "查询变更必须折叠分组");
        state.expanded = true;
        state.close();
        assert!(!state.expanded, "关闭必须折叠分组");
    }

    /// z.M.127：兼容快捷键 primary+P／G 与 primary+Shift+P 打开命令中心。
    #[test]
    fn compat_shortcuts_route_to_palette() {
        for raw in ["primary+p", "primary+g", "primary+shift+p"] {
            let shortcut = Shortcut::parse(raw).expect("解析");
            assert!(shortcut.is_compat_palette_open(), "{raw}");
        }
        for raw in ["primary+k", "alt+p", "p"] {
            let shortcut = Shortcut::parse(raw).expect("解析");
            assert!(!shortcut.is_compat_palette_open(), "{raw}");
        }
    }

    /// 面板文本键在十三套目录中都有译文（回退键名即失败）。
    #[test]
    fn palette_texts_resolve_in_every_catalog() {
        let mut keys: Vec<&str> = vec![
            "gui.palette.title",
            "gui.palette.search",
            "gui.palette.empty",
            "gui.palette.hint",
            "gui.palette.conflict",
            "gui.palette.scope.all",
            "gui.palette.action.view",
            "gui.palette.action.settings",
            "gui.palette.action.refresh",
            "gui.palette.action.theme",
            "gui.palette.action.plan",
            "gui.palette.action.add_model",
            "gui.palette.action.file_picker",
            "gui.palette.action.file_preview",
            "gui.palette.action.events_export",
            "gui.palette.action.palette",
            "gui.palette.action.quit",
            "view.sessions",
            "view.tasks",
            "view.context",
            "view.events",
            "view.diff",
            "view.chat",
        ];
        keys.extend(Source::ALL.iter().map(|source| source.label_key()));
        for (locale, _) in whcode_domain::i18n::BUILTIN_LOCALES {
            let texts = I18n::load(locale, whcode_domain::i18n::LocaleSource::Explicit);
            for key in &keys {
                assert_ne!(texts.resolve(key), *key, "{locale} 缺 {key}");
            }
        }
    }
}
