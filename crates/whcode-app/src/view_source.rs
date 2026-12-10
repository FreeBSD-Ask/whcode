//! # 前端共用的只读视图模型（T082／FR-601／FR-711）
//!
//! 会话树、任务、上下文、事件、Spec 状态、diff 预览——六个视图的**只读快照**契约。
//! 放在应用层是为了让 TUI 与原生 GUI 消费同一份数据形状：前端之间不得互相依赖
//! （ADR-003/ADR-027），而快照的生成方（装配根）已依赖本 crate。
//!
//! 纪律（§5.3）：快照由调用方在**准备阶段**生成纯数据，帧路径不反序列化 JSON；
//! 本模块只定义数据与选择逻辑，绘制与脏标记属各前端 crate。
//!
//! 视图内容（FR-601）：会话树（ID/标题/阶段/状态）、任务（状态/重试）、上下文
//! （预算/游标）、事件（最近流）、Spec 状态（门禁/产物版本）、diff 预览（变更行）。

use serde::Serialize;

use std::borrow::Cow;
use whcode_domain::{ErrorCode, WhError};
use whcode_store::ContentHit;

/// 视图总数（切换键 1—9、0 与之一一对应；T392：前像与充分性两视图；
/// T406／ADR-092：运行时视图入列）。
pub const VIEW_COUNT: usize = 11;

/// 视图标识（8 个视图，FR-601；台账视图见 FR-787）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ViewId {
    /// 会话树。
    Sessions,
    /// 任务。
    Tasks,
    /// 上下文。
    Context,
    /// 事件。
    Events,
    /// Spec 状态。
    Spec,
    /// diff 预览。
    Diff,
    /// 对话（LLM 交互；ADR-056 四端对等）。
    Chat,
    /// 台账（待办／交付物／发现／干预；只读聚合，FR-787／FR-794）。
    Ledger,
    /// 文件前像清单（T392／FR-776／ADR-068；只读）。
    Preimages,
    /// 充分性报告（T392／FR-795／ADR-085；只读）。
    Coherence,
    /// 运行时清单与状态（T406／FR-800／ADR-092；只读视图，写面经命令面板）。
    Runtime,
}

impl ViewId {
    /// 全部视图（固定顺序：切换键 `1`—`7` 依次对应）。
    pub const ALL: [ViewId; VIEW_COUNT] = [
        Self::Sessions,
        Self::Tasks,
        Self::Context,
        Self::Events,
        Self::Spec,
        Self::Diff,
        Self::Chat,
        Self::Ledger,
        Self::Preimages,
        Self::Coherence,
        Self::Runtime,
    ];

    /// 稳定标识（配置与切换）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sessions => "sessions",
            Self::Tasks => "tasks",
            Self::Context => "context",
            Self::Events => "events",
            Self::Spec => "spec",
            Self::Diff => "diff",
            Self::Chat => "chat",
            Self::Ledger => "ledger",
            Self::Preimages => "preimages",
            Self::Coherence => "coherence",
            Self::Runtime => "runtime",
        }
    }

    /// 显示标题（帧标题与切换提示；FR-601／FR-787 视图名称）。
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Sessions => "会话",
            Self::Tasks => "任务",
            Self::Context => "上下文",
            Self::Events => "事件",
            Self::Spec => "Spec 状态",
            Self::Diff => "diff 预览",
            Self::Chat => "对话",
            Self::Ledger => "台账",
            Self::Preimages => "文件前像",
            Self::Coherence => "充分性",
            Self::Runtime => "运行时",
        }
    }

    /// 文本层键（FR-615）：`title()` 是 zh-CN 的静态投影，渲染层用 I18n 取本地化标题。
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Sessions => "view.sessions",
            Self::Tasks => "view.tasks",
            Self::Context => "view.context",
            Self::Events => "view.events",
            Self::Spec => "view.spec",
            Self::Diff => "view.diff",
            Self::Chat => "view.chat",
            Self::Ledger => "view.ledger",
            Self::Preimages => "view.preimages",
            Self::Coherence => "view.coherence",
            Self::Runtime => "view.runtime",
        }
    }

    /// 序号（从 1 起；切换键与帧标题 `{n}/{VIEW_COUNT}`）。
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Sessions => 1,
            Self::Tasks => 2,
            Self::Context => 3,
            Self::Events => 4,
            Self::Spec => 5,
            Self::Diff => 6,
            Self::Chat => 7,
            Self::Ledger => 8,
            Self::Preimages => 9,
            Self::Coherence => 10,
            Self::Runtime => 11,
        }
    }

    /// 切换键映射：`'1'`—`'6'` → 对应视图；其他键返回 `None`。
    #[must_use]
    pub const fn from_key(key: char) -> Option<ViewId> {
        match key {
            '1' => Some(Self::Sessions),
            '2' => Some(Self::Tasks),
            '3' => Some(Self::Context),
            '4' => Some(Self::Events),
            '5' => Some(Self::Spec),
            '6' => Some(Self::Diff),
            '7' => Some(Self::Chat),
            '8' => Some(Self::Ledger),
            '9' => Some(Self::Preimages),
            '0' => Some(Self::Coherence),
            // 第 11 视图（T406／FR-800）：数字键已用尽，取 `-`（GUI 侧栏亦可切换）。
            '-' => Some(Self::Runtime),
            _ => None,
        }
    }
}

/// 台账视图的四节（FR-787／FR-794）：待办、交付物、发现台账、干预台账。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerSection {
    /// 会话待办（`TodoUpdated` 最近快照）。
    Todo,
    /// 交付物（`DeliverablePresented` 聚合）。
    Deliverable,
    /// 评审发现（`findings` 表，按会话过滤）。
    Finding,
    /// 学习捕获干预（`interventions` 表，按会话过滤；P2.4／ADR-084）。
    Intervention,
}

impl LedgerSection {
    /// 稳定标识（配置与序列化）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Deliverable => "deliverable",
            Self::Finding => "finding",
            Self::Intervention => "intervention",
        }
    }

    /// 文本层键（渲染层取本地化节名，`as_str` 只用于机器面）。
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Todo => "tui.ledger.todo",
            Self::Deliverable => "tui.ledger.deliverable",
            Self::Finding => "tui.ledger.finding",
            Self::Intervention => "tui.ledger.intervention",
        }
    }
}

/// 台账视图的一行：四节共用同一渲染单位（节 + 状态 + 文本）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LedgerRow {
    /// 所属节。
    pub section: LedgerSection,
    /// 节名（准备层按 [`LedgerSection::label_key`] 本地化后填入；空串时渲染层退回
    /// [`LedgerSection::as_str`] 的机器名，不冒充已翻译）。
    pub section_label: String,
    /// 状态（待办三态原文／交付物提示／发现 `open|fixing|fixed|dismissed`）。
    pub status: String,
    /// 正文（单行；准备层已折叠空白，不含控制字符）。
    pub text: String,
}

/// 前像清单条目（T392／FR-776；跳过行只带原因不带内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreimageItem {
    /// 前像 ID。
    pub id: String,
    /// 源工具执行 ID。
    pub exec_id: String,
    /// 工作区相对路径。
    pub path: String,
    /// 字节数。
    pub size_bytes: i64,
    /// 是否有内容可恢复。
    pub has_content: bool,
    /// 跳过原因（`too_large`／`not_utf8`；正常行为 `None`）。
    pub skipped_reason: Option<String>,
}

/// 会话树条目（只读快照）。
///
/// `archived`／时间戳用于 GUI 侧栏的归档分组与排序（FR-746）；TUI 不消费，
/// 属附加字段（渲染结果不变）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionRow {
    /// 会话 ID。
    pub id: String,
    /// 标题。
    pub title: String,
    /// SDD 阶段。
    pub stage: String,
    /// 会话状态。
    pub status: String,
    /// 是否已归档（分组依据）。
    pub archived: bool,
    /// 创建时间（Unix 毫秒；排序依据）。
    pub created_at_ms: i64,
    /// 最近活跃时间（Unix 毫秒；排序依据）。
    pub last_active_at_ms: i64,
    /// 是否置顶（T442／FR-813；排序时置顶优先，侧栏显示原生标记）。
    #[serde(default)]
    pub pinned: bool,
    /// 未读事件数（T442／FR-813；v20 读取游标之后的事件数）。
    #[serde(default)]
    pub unread: u64,
    /// 会话任务总数（读取层 join，不复制任务事实）。
    #[serde(default)]
    pub tasks_total: u64,
    /// 进行中任务数（`running`／`ready`／`blocked`）。
    #[serde(default)]
    pub tasks_active: u64,
}

/// 任务条目（只读快照）。
///
/// `parent_id` 用于任务面板的依赖呈现（FR-747）；其余字段与既有口径一致。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskRow {
    /// 任务 ID。
    pub id: String,
    /// 标题。
    pub title: String,
    /// 状态（稳定名）。
    pub status: String,
    /// 重试计数。
    pub retry_count: i64,
    /// 直接父任务（层级依赖；`None` 表示无父）。
    pub parent_id: Option<String>,
    /// 最近更新时间（Unix 毫秒；时间线分组用）。
    pub updated_at_ms: i64,
}

/// 检查点条目（FR-748；任务面板内嵌浏览）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckpointItem {
    /// 检查点 ID。
    pub id: String,
    /// 步骤序号。
    pub step: i64,
    /// 差分摘要（已归纳、有界）。
    pub summary: String,
}

/// 事件条目（只读快照；载荷经准备层处理，帧路径不做反序列化）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EventRow {
    /// 工作区序号。
    pub seq: i64,
    /// 事件类型（稳定名）。
    pub kind: String,
    /// 预渲染摘要（准备层生成；帧路径不解析 JSON）。
    pub summary: String,
}

/// diff 预览行（只读快照）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    /// 变更类型（`+`/`-`/` `）。
    pub marker: char,
    /// 行内容。
    pub text: String,
}

/// 列投影行（T194／ADR-041：TUI 列对齐用）。
///
/// 字段借用快照（`Cow::Borrowed`），只有选中标记与数字列产生少量派生值；行数上界由调用方
/// 的 `max` 界定（帧路径取终端行数），因此单帧分配只与终端尺寸相关，不随快照行数增长。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnRow<'a> {
    /// 单元格（顺序由视图列定义决定；会话与任务视图首格为选中标记）。
    pub cells: Vec<Cow<'a, str>>,
}

/// 选中标记（ui-design：反显或 `>` 前缀，不依赖颜色）。
const fn selection_marker(selected: bool) -> &'static str {
    if selected { "> " } else { "" }
}

/// 视图快照（单视图的只读数据；渲染层只消费，不反序列化）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewSnapshot {
    /// 当前视图。
    pub view: ViewId,
    /// 摘要行（准备层生成；非空时作为首行显示，如“会话 S-1 · 总计 12 · 完成 3”）。
    pub summary: String,
    /// 会话树（会话视图）。
    pub sessions: Vec<SessionRow>,
    /// 任务（任务视图）。
    pub tasks: Vec<TaskRow>,
    /// 事件（事件视图）。
    pub events: Vec<EventRow>,
    /// Spec 状态文本（准备层生成）。
    pub spec_status: String,
    /// 上下文摘要（预算/游标）。
    pub context_summary: String,
    /// 目标摘要（T447／FR-818）：当前 Goal 与待办计数，准备层本地化生成；
    /// 空＝无目标（正确的空，不伪造摘要）。
    pub goal_summary: String,
    /// diff 行（diff 视图）。
    pub diff: Vec<DiffLine>,
    /// 前像清单（preimages 视图，T392）。
    pub preimages: Vec<PreimageItem>,
    /// 充分性报告文本（coherence 视图，T392；准备层生成，帧路径不解析 JSON）。
    pub coherence_report: String,
    /// 会话视图的选中行（`j`/`k` 选择；`None` 表示无选中）。
    pub selected_index: Option<usize>,
    /// 台账行（台账视图；四节统一渲染单位，FR-787／FR-794）。
    pub ledger: Vec<LedgerRow>,
    /// 当前会话是否处于计划模式（ADR-102 composer 切换器；`plan::is_active` 的只读镜像）。
    /// 无会话时为 `false`——与 `plan` 模块“从未切换过视为关闭”的口径一致。
    pub plan_active: bool,
    /// 存在未结束 turn 的会话 ID 集合（FR-813 活泼性；图形前端据此原生标记运行中会话）。
    /// 空集合＝无可判定活跃会话（不伪造）。
    pub active_sessions: std::collections::BTreeSet<String>,
}

impl ViewSnapshot {
    /// 空快照（给定视图）。
    #[must_use]
    pub fn empty(view: ViewId) -> Self {
        Self {
            view,
            summary: String::new(),
            sessions: Vec::new(),
            tasks: Vec::new(),
            events: Vec::new(),
            spec_status: String::new(),
            context_summary: String::new(),
            goal_summary: String::new(),
            diff: Vec::new(),
            preimages: Vec::new(),
            coherence_report: String::new(),
            selected_index: None,
            ledger: Vec::new(),
            plan_active: false,
            active_sessions: std::collections::BTreeSet::new(),
        }
    }

    /// 渲染为文本行（完整投影；测试与准备层证据用；**不反序列化 JSON**）。
    #[must_use]
    pub fn render_lines(&self) -> Vec<String> {
        self.render_lines_limited(usize::MAX)
    }

    /// 渲染至多 `max` 行为文本行（**帧路径的投影**：帧成本由终端尺寸界定，与快照
    /// 行数无关——10k 行快照与 200 行快照的帧投影同阶。完整行数由准备层按
    /// “有界尾部”裁剪（V-101），此处只是安全上界）。**不反序列化 JSON**。
    #[must_use]
    pub fn render_lines_limited(&self, max: usize) -> Vec<String> {
        if max == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = Vec::new();
        if !self.summary.is_empty() && lines.len() < max {
            lines.push(self.summary.clone());
        }
        let remaining = max - lines.len();
        lines.extend(match self.view {
            ViewId::Sessions => self
                .sessions
                .iter()
                .enumerate()
                .take(remaining)
                .map(|(index, row)| {
                    // 选中态用 `> ` 前缀（ui-design：反显或前缀，不依赖颜色）。
                    let marker = if self.selected_index == Some(index) {
                        "> "
                    } else {
                        ""
                    };
                    format!(
                        "{marker}{} {} [{}] {}",
                        row.id, row.title, row.stage, row.status
                    )
                })
                .collect::<Vec<_>>(),
            ViewId::Tasks => self
                .tasks
                .iter()
                .enumerate()
                .take(remaining)
                .map(|(index, row)| {
                    // 任务选中态（FR-623 写操作作用于选中任务）：`> ` 前缀（不只靠颜色）。
                    let marker = if self.view == ViewId::Tasks && self.selected_index == Some(index)
                    {
                        "> "
                    } else {
                        ""
                    };
                    format!(
                        "{marker}{} {} [{}] retry={}",
                        row.id, row.title, row.status, row.retry_count
                    )
                })
                .collect(),
            ViewId::Events => self
                .events
                .iter()
                .take(remaining)
                .map(|row| format!("{} {} {}", row.seq, row.kind, row.summary))
                .collect(),
            ViewId::Spec => text_lines(&self.spec_status, remaining),
            ViewId::Context => text_lines(&self.context_summary, remaining),
            ViewId::Diff => self
                .diff
                .iter()
                .take(remaining)
                .map(|line| format!("{}{}", line.marker, line.text))
                .collect(),
            // 对话视图（ADR-056）：turn 历史即事件流（Events 视图承载），此处无独立行。
            ViewId::Chat => Vec::new(),
            // 台账视图（FR-787／FR-794）：四节统一按“节 状态 文本”一行；节名取准备层本地化结果，
            // 缺译时退回机器名（不猜测译文）。
            ViewId::Ledger => self
                .ledger
                .iter()
                .take(remaining)
                .map(|row| {
                    let label = if row.section_label.is_empty() {
                        row.section.as_str()
                    } else {
                        row.section_label.as_str()
                    };
                    format!("{label} {} {}", row.status, row.text)
                })
                .collect(),
            // 前像清单（T392／FR-776）：一行一前像，跳过行显式原因。
            ViewId::Preimages => self
                .preimages
                .iter()
                .take(remaining)
                .map(|row| {
                    let state = if let Some(reason) = &row.skipped_reason {
                        format!("跳过({reason})")
                    } else if row.has_content {
                        "可恢复".to_string()
                    } else {
                        "无内容".to_string()
                    };
                    format!("{} {} {} {}B", row.exec_id, row.path, state, row.size_bytes)
                })
                .collect(),
            // 充分性报告（T392／FR-795）：准备层生成的文本行。
            ViewId::Coherence => text_lines(&self.coherence_report, remaining),
            // 运行时视图（T406／FR-800）：清单与状态经 ViewSource::runtime_entries／
            // runtime_status_view 独立读取，不塞入六视图快照（帧路径不触库）。
            ViewId::Runtime => Vec::new(),
        });
        lines
    }

    /// 列投影至多 `max` 行（T194／ADR-041：TUI 三区布局的列对齐数据源）。
    ///
    /// 只有会话、任务、事件三视图有列定义；Spec／上下文／diff 返回空投影，由渲染层继续走
    /// [`Self::render_lines_limited`] 的文本行路径。摘要行（`summary`）不参与列投影——TUI 把
    /// 它放在状态栏，避免与主面板首行重复。快照行数不影响单帧分配：`take(max)` 在
    /// 迭代器上裁剪，投影行数恒 ≤ `max`。
    #[must_use]
    pub fn render_columns_limited(&self, max: usize) -> Vec<ColumnRow<'_>> {
        if max == 0 {
            return Vec::new();
        }
        match self.view {
            ViewId::Sessions => self
                .sessions
                .iter()
                .enumerate()
                .take(max)
                .map(|(index, row)| ColumnRow {
                    cells: vec![
                        Cow::Borrowed(selection_marker(self.selected_index == Some(index))),
                        Cow::Borrowed(row.id.as_str()),
                        Cow::Borrowed(row.title.as_str()),
                        Cow::Borrowed(row.stage.as_str()),
                        Cow::Borrowed(row.status.as_str()),
                    ],
                })
                .collect(),
            ViewId::Tasks => self
                .tasks
                .iter()
                .enumerate()
                .take(max)
                .map(|(index, row)| ColumnRow {
                    cells: vec![
                        Cow::Borrowed(selection_marker(self.selected_index == Some(index))),
                        Cow::Borrowed(row.id.as_str()),
                        Cow::Borrowed(row.title.as_str()),
                        Cow::Borrowed(row.status.as_str()),
                        Cow::Owned(row.retry_count.to_string()),
                    ],
                })
                .collect(),
            ViewId::Events => self
                .events
                .iter()
                .take(max)
                .map(|row| ColumnRow {
                    cells: vec![
                        Cow::Owned(row.seq.to_string()),
                        Cow::Borrowed(row.kind.as_str()),
                        Cow::Borrowed(row.summary.as_str()),
                    ],
                })
                .collect(),
            // 前像与充分性走 render_lines 的文本行路径（无列定义）。
            ViewId::Context
            | ViewId::Spec
            | ViewId::Diff
            | ViewId::Chat
            | ViewId::Ledger
            | ViewId::Preimages
            | ViewId::Coherence
            | ViewId::Runtime => Vec::new(),
        }
    }
}

/// 单文本视图的行投影：按换行拆分为多行（准备层生成的多行文本——如充分性报告——
/// 每行独立渲染，整段塞进一行会被列宽截断吞掉后续行）。空文本投影 0 行
/// （帧内显示“暂无数据”，不伪造空行）。`max` 只作行数上界。
fn text_lines(text: &str, max: usize) -> Vec<String> {
    if max == 0 || text.is_empty() {
        return Vec::new();
    }
    let newline = '\n';
    text.split(newline).take(max).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_views_render_from_prepared_data() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
        snapshot.sessions.push(SessionRow {
            archived: false,
            created_at_ms: 0,
            last_active_at_ms: 0,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
            id: "S-1".to_string(),
            title: "会话".to_string(),
            stage: "plan".to_string(),
            status: "active".to_string(),
        });
        let lines = snapshot.render_lines();
        assert_eq!(lines, vec!["S-1 会话 [plan] active"]);

        snapshot.view = ViewId::Diff;
        snapshot.diff.push(DiffLine {
            marker: '+',
            text: "新增行".to_string(),
        });
        assert_eq!(snapshot.render_lines(), vec!["+新增行"]);
    }

    /// 台账行：节名优先用准备层本地化结果，缺译退回机器名（FR-787）。
    #[test]
    fn ledger_rows_render_localized_label_with_machine_fallback() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Ledger);
        snapshot.ledger.push(LedgerRow {
            section: LedgerSection::Todo,
            section_label: "待办".to_string(),
            status: "pending".to_string(),
            text: "补台账测试".to_string(),
        });
        snapshot.ledger.push(LedgerRow {
            section: LedgerSection::Finding,
            section_label: String::new(),
            status: "open v1".to_string(),
            text: "FND-1 [high] 缺失败路径".to_string(),
        });
        assert_eq!(
            snapshot.render_lines(),
            vec![
                "待办 pending 补台账测试",
                "finding open v1 FND-1 [high] 缺失败路径"
            ]
        );
    }

    #[test]
    fn view_ids_are_stable() {
        for view in ViewId::ALL {
            assert!(!view.as_str().is_empty());
        }
        assert_eq!(ViewId::Sessions.as_str(), "sessions");
        assert_eq!(ViewId::Diff.as_str(), "diff");
    }

    /// 标题键（FR-615）：每个视图各有稳定键，且与 `title()` 同序。
    #[test]
    fn view_title_keys_are_stable() {
        for view in ViewId::ALL {
            assert!(view.title_key().starts_with("view."), "{view:?}");
            assert!(!view.title().is_empty());
        }
        assert_eq!(ViewId::Sessions.title_key(), "view.sessions");
        assert_eq!(ViewId::Diff.title_key(), "view.diff");
    }

    /// 切换键 `1`—`9`、`0` 与十视图一一对应（`from_key`/`index`/`ALL` 三者一致，T392）。
    #[test]
    fn switching_keys_map_to_all_ten_views() {
        let keys = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
        assert_eq!(ViewId::ALL.len(), VIEW_COUNT);
        for (offset, (view, key)) in ViewId::ALL.into_iter().zip(keys).enumerate() {
            assert_eq!(
                ViewId::from_key(key),
                Some(view),
                "键 {key} 应切换到 {view:?}"
            );
            assert_eq!(view.index(), offset + 1);
            assert!(!view.title().is_empty());
        }
        for other in ['a', ' ', '\u{4e2d}'] {
            assert_eq!(ViewId::from_key(other), None, "{other:?} 不是视图切换键");
        }
    }

    /// 摘要行 + 会话选中标记：summary 作首行；选中行以 `> ` 前缀（不依赖颜色）。
    #[test]
    fn summary_and_selection_marker_render_in_order() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
        snapshot.summary = "工作区 · 会话 2".to_string();
        for (index, title) in ["甲", "乙"].iter().enumerate() {
            snapshot.sessions.push(SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                id: format!("S-{}", index + 1),
                title: (*title).to_string(),
                stage: "plan".to_string(),
                status: "active".to_string(),
            });
        }
        snapshot.selected_index = Some(1);
        let lines = snapshot.render_lines();
        assert_eq!(lines[0], "工作区 · 会话 2", "summary 必须是首行");
        assert_eq!(lines[1], "S-1 甲 [plan] active", "未选中行不加前缀");
        assert_eq!(lines[2], "> S-2 乙 [plan] active", "选中行加 > 前缀");

        // 行数上界包含 summary；max=0 投影 0 行。
        assert_eq!(snapshot.render_lines_limited(2).len(), 2);
        assert!(snapshot.render_lines_limited(0).is_empty());

        // 摘要 + 空数据：摘要仍显示（正确的空不是“暂无数据”）。
        let mut tasks = ViewSnapshot::empty(ViewId::Tasks);
        tasks.summary = "会话 S-1 · 总计 0".to_string();
        assert_eq!(tasks.render_lines(), vec!["会话 S-1 · 总计 0"]);
    }

    /// 帧路径投影（Check 83）：`render_lines_limited` 的行数受上界约束，
    /// 且与完整投影前缀一致——帧成本由终端尺寸界定，与快照行数无关。
    #[test]
    fn limited_projection_is_bounded_and_consistent() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Events);
        for seq in 1..=100 {
            snapshot.events.push(EventRow {
                seq,
                kind: "StreamingChunk".to_string(),
                summary: format!("chunk {seq}"),
            });
        }
        let full = snapshot.render_lines();
        assert_eq!(full.len(), 100);
        for max in [0_usize, 1, 22, 24, 99, 100, 200] {
            let limited = snapshot.render_lines_limited(max);
            assert_eq!(limited.len(), full.len().min(max), "max={max}");
            assert_eq!(limited, full[..limited.len()], "前缀必须与完整投影一致");
        }

        // 空文本视图投影 0 行（帧内提示“暂无数据”，不伪造空行）。
        let spec = ViewSnapshot::empty(ViewId::Spec);
        assert!(spec.render_lines().is_empty());
        let mut context = ViewSnapshot::empty(ViewId::Context);
        context.context_summary = "预算 1/2".to_string();
        assert_eq!(
            context.render_lines_limited(10),
            vec!["预算 1/2".to_string()]
        );
        assert!(context.render_lines_limited(0).is_empty());
    }

    /// 列投影（T194）：三视图的列序、选中标记与派生列；文本行视图返回空投影。
    #[test]
    fn column_projection_covers_row_views() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
        for (index, title) in ["甲", "乙"].iter().enumerate() {
            snapshot.sessions.push(SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                id: format!("S-{}", index + 1),
                title: (*title).to_string(),
                stage: "plan".to_string(),
                status: "active".to_string(),
            });
        }
        snapshot.selected_index = Some(1);
        let rows = snapshot.render_columns_limited(10);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows.iter()
                .map(|row| row
                    .cells
                    .iter()
                    .map(|cell| cell.as_ref())
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            vec![
                vec!["", "S-1", "甲", "plan", "active"],
                vec!["> ", "S-2", "乙", "plan", "active"],
            ],
            "会话列序：标记／ID／标题／阶段／状态"
        );

        let mut tasks = ViewSnapshot::empty(ViewId::Tasks);
        tasks.tasks.push(TaskRow {
            parent_id: None,
            id: "T-1".to_string(),
            title: "构建".to_string(),
            status: "failed".to_string(),
            retry_count: 2,
            updated_at_ms: 0,
        });
        tasks.selected_index = Some(0);
        let task_rows = tasks.render_columns_limited(10);
        assert_eq!(
            task_rows[0]
                .cells
                .iter()
                .map(|cell| cell.as_ref())
                .collect::<Vec<_>>(),
            vec!["> ", "T-1", "构建", "failed", "2"],
            "重试列必须是数字文本（派生列允许 Owned）"
        );

        let mut events = ViewSnapshot::empty(ViewId::Events);
        events.events.push(EventRow {
            seq: 7,
            kind: "SessionCreated".to_string(),
            summary: "会话 S-1".to_string(),
        });
        let event_rows = events.render_columns_limited(10);
        assert_eq!(
            event_rows[0]
                .cells
                .iter()
                .map(|cell| cell.as_ref())
                .collect::<Vec<_>>(),
            vec!["7", "SessionCreated", "会话 S-1"]
        );

        // 文本行视图（Spec／上下文／diff）无列定义：空投影，渲染层回落文本行路径。
        for view in [ViewId::Spec, ViewId::Context, ViewId::Diff] {
            assert!(
                ViewSnapshot::empty(view)
                    .render_columns_limited(10)
                    .is_empty(),
                "{view:?} 不应有列投影"
            );
        }

        // max=0 投影 0 行（失败路径：上界为 0 时不得产出任何行）。
        assert!(snapshot.render_columns_limited(0).is_empty());
    }

    /// 列投影的有界性（资源中性不变量，ADR-041 决策 8）：万行快照下单帧投影行数恒 ≤ `max`。
    #[test]
    fn column_projection_bounded_by_max() {
        let mut snapshot = ViewSnapshot::empty(ViewId::Sessions);
        for index in 0..10_000 {
            snapshot.sessions.push(SessionRow {
                archived: false,
                created_at_ms: 0,
                last_active_at_ms: 0,
                pinned: false,
                unread: 0,
                tasks_total: 0,
                tasks_active: 0,
                id: format!("S-{index}"),
                title: "标题".to_string(),
                stage: "plan".to_string(),
                status: "active".to_string(),
            });
        }
        for max in [1_usize, 22, 24, 100] {
            assert_eq!(snapshot.render_columns_limited(max).len(), max, "max={max}");
        }
        // 超过快照行数时按实际行数返回（不伪造空行）。
        assert_eq!(snapshot.render_columns_limited(20_000).len(), 10_000);
    }
}

/// 视图数据源（准备层）：为给定视图准备**只读快照**。
///
/// 实现方必须立即返回纯数据：查询/整理应在调用方的准备阶段完成，不得在快照准备中
/// 执行 LLM 网络 I/O 或长时间工具调用（§5.3 渲染线程纪律）。视图切换、会话选择
/// （`j`/`k`）与显式刷新（`r`）时各准备一次；**帧路径不反序列化 JSON**（快照即纯数据）。
///
/// `session` 为当前选中的会话 ID（`None` = 尚未选择）；会话树视图忽略该参数。
pub trait ViewSource {
    /// 准备指定视图的只读快照（含会话范围）。
    fn snapshot(&self, view: ViewId, session: Option<&str>) -> ViewSnapshot;

    /// 持久化事件游标（FR-624 在线可见）：`None` 表示数据源不可用或不可查——
    /// TUI 仅在游标**推进**时置脏重绘一次；默认 `None`（空数据源与测试夹具兼容）。
    fn cursor(&self, _session: Option<&str>) -> Option<i64> {
        None
    }

    /// 对话尾部（FR-741 对话历史）：按时间正序返回至多 `max` 条 `(role, content)`。
    /// 视图数据尽力而为：数据源不可用或读取失败返回空（错误可见性由命令面承担）。
    /// 纪律：turn 运行期间**不得调用**（连接锁被后台线程持有——GUI 在提交前取
    /// 快照、完成后刷新）。默认空（空数据源与测试夹具兼容）。
    fn conversation_tail(&self, _session_id: &str, _max: usize) -> Vec<(String, String)> {
        Vec::new()
    }

    /// 第 `user_index` 条用户消息（从 0 起）的编辑计划（T464／FR-834）。
    ///
    /// 返回回退边界与草稿；不支持或读取失败返回 `None`（与 `conversation_tail` 的
    /// 尽力而为口径一致，错误可见性由命令面承担）。
    fn edit_plan(&self, _session_id: &str, _user_index: usize) -> Option<crate::edit::EditPlan> {
        None
    }

    /// 任务检查点（FR-748）：默认空——不提供该能力的视图源返回空向量。
    /// 回滚能力不在此接口：后端未实现，GUI/Web 由命令面显式降级。
    fn checkpoints(&self, _task: &str) -> Vec<CheckpointItem> {
        Vec::new()
    }

    /// 高级面板（T258／FR-749／750／751）：子代理运行、技能库、MCP 状态与审批规则。
    /// 默认空——不提供该能力的视图源（TUI／CUI 与测试夹具）零改动。
    fn panels(&self, _session: Option<&str>) -> PanelsSnapshot {
        PanelsSnapshot::default()
    }

    /// 单事件详情（T392／`events.show`）：按事件 ID 返回脱敏摘要文本。
    /// 默认显式不支持——测试夹具与空数据源返回 `not_supported`（不伪造数据）。
    ///
    /// # Errors
    ///
    /// 数据源不支持（`not_supported`）、事件不存在（`not_found`）或存储失败时返回
    /// [`WhError`]。
    fn event_detail(&self, event_id: &str) -> Result<String, WhError> {
        let _ = event_id;
        Err(WhError::new(
            ErrorCode::NotSupported,
            "该数据源不支持单事件详情（T392：装配根数据源实现）",
        ))
    }

    /// SDD 门禁读面摘要（T394）：`kind` 取 `validate`／`analyze`／`converge`，
    /// 返回人类可读摘要文本（帧路径不解析 JSON）。默认显式不支持。
    ///
    /// # Errors
    ///
    /// 数据源不支持（`not_supported`）、会话不存在或产物读取失败时返回 [`WhError`]。
    fn spec_gate_summary(&self, session: &str, kind: &str) -> Result<String, WhError> {
        let _ = (session, kind);
        Err(WhError::new(
            ErrorCode::NotSupported,
            "该数据源不支持 SDD 门禁读面（T394：装配根数据源实现）",
        ))
    }

    /// 会话内容检索（T319／FR-780）：按消息正文检索，最新命中优先。
    /// 默认显式不支持——GUI 侧栏调用时错误可见，不伪造“无命中”。
    ///
    /// # Errors
    ///
    /// 数据源不支持（`not_supported`）、检索词非法或存储失败时返回 [`WhError`]。
    fn content_search(&self, needle: &str, limit: usize) -> Result<Vec<ContentHit>, WhError> {
        let _ = (needle, limit);
        Err(WhError::new(
            ErrorCode::NotSupported,
            "该数据源不支持会话内容检索（T319：装配根数据源实现）",
        ))
    }

    /// 运行时清单（T406／FR-800／ADR-092）：返回声明清单，**不探测**（界面刷新路径
    /// 禁止启动子进程，与 doctor／TUI 摘要同口径；探测只在显式 status 命令路径）。
    /// 默认空——不提供该能力的视图源与测试夹具零改动，界面显式提示“暂无数据”。
    fn runtime_entries(&self) -> Vec<crate::runtime_mgmt::RuntimeEntry> {
        Vec::new()
    }

    /// 单个运行时状态（T406／FR-800）：`probe=false` 界面口径，不启动子进程。
    /// 默认显式不支持——不伪造启用状态。
    ///
    /// # Errors
    ///
    /// 数据源不支持（`not_supported`）、未登记运行时（`not_found`）或存储失败时返回
    /// [`WhError`]。
    fn runtime_status_view(
        &self,
        name: &str,
    ) -> Result<crate::runtime_mgmt::RuntimeStatusView, WhError> {
        let _ = name;
        Err(WhError::new(
            ErrorCode::NotSupported,
            "该数据源不支持运行时状态（T406：装配根数据源实现）",
        ))
    }

    /// 证书库状态（T407／FR-800／ADR-092 修订）：返回 `TlsStatus`，**不含私钥内容**
    /// （`ServerCertStatus` 只报 `key_present: bool`，见 `tls.rs`）。默认显式不支持——
    /// 测试夹具与空数据源不伪造证书状态。
    ///
    /// # Errors
    ///
    /// 数据源不支持（`not_supported`）或证书库读取失败时返回 [`WhError`]。
    fn tls_status(&self) -> Result<whcode_domain::TlsStatus, WhError> {
        Err(WhError::new(
            ErrorCode::NotSupported,
            "该数据源不支持证书状态（T407：装配根数据源实现）",
        ))
    }
}

/// 高级面板快照（只读纯数据；准备阶段生成，帧路径不触库）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelsSnapshot {
    /// 技能库（有界）。
    pub skills: Vec<crate::panels::SkillRow>,
    /// 技能扫描 warning。
    pub skill_warnings: Vec<String>,
    /// MCP 配置是否存在且解析成功。
    pub mcp_configured: bool,
    /// MCP 服务器行（配置 + 最近事件窗口的观测结果）。
    pub mcp: Vec<crate::panels::McpServerRow>,
    /// MCP 读取失败说明（解析失败/事件查询失败；不伪装成空）。
    pub mcp_error: Option<String>,
    /// 子代理运行（最新在前，有界）。
    pub subagents: Vec<crate::panels::SubagentRunRow>,
    /// 本地审批规则（按工具名升序）。
    pub rules: Vec<crate::approval_rules::ApprovalRuleView>,
    /// 用量锚点（FR-816 用量面板；无实测为 `None`，不伪造）。
    pub usage: Option<crate::panels::UsageAnchorView>,
    /// 其他读取失败的显式说明（不伪造空）。
    pub error: Option<String>,
}

/// 空数据源：数据源不可用时的回退实现——全部视图可切换、可绘制，界面提示“暂无数据”。
#[derive(Debug, Default, Clone, Copy)]
pub struct EmptyViewSource;

impl ViewSource for EmptyViewSource {
    fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
        ViewSnapshot::empty(view)
    }
}

impl Default for ViewSnapshot {
    /// 空快照：起始视图（Sessions）、无摘要、无行——对话视图等自持状态的视图使用。
    fn default() -> Self {
        Self {
            view: ViewId::Sessions,
            summary: String::new(),
            sessions: Vec::new(),
            tasks: Vec::new(),
            events: Vec::new(),
            spec_status: String::new(),
            context_summary: String::new(),
            goal_summary: String::new(),
            diff: Vec::new(),
            preimages: Vec::new(),
            coherence_report: String::new(),
            selected_index: None,
            ledger: Vec::new(),
            plan_active: false,
            active_sessions: std::collections::BTreeSet::new(),
        }
    }
}
