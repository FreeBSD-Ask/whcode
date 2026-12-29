//! 对外接口类型与领域辅助类型（trait、数据结构与有界常量）。

use crate::*;

use std::rc::Rc;

use iced::futures::channel::mpsc;
use whcode_app::commands::CommandExecutor;
use whcode_domain::WhError;
use whcode_domain::i18n::I18n;

/// GUI 侧 LLM 执行器（ADR-056；语义与 `whcode_tui::LlmExecutor` 一致）。
///
/// 由装配根实现（包装 `TuiLlmExecutor`）：GUI 不直接依赖 `whcode-bin`，经此 trait 反转。
/// `Send + Sync` 是 Phase 2（后台执行）的硬要求：`run_with_progress` 在独立线程运行
/// （独立线程 + `Task::stream` 有损进度通道），界面线程仅经 `cancel` 取消。
pub trait GuiLlmExecutor: Send + Sync {
    /// 发起一次真实调用（**阻塞至 turn 完成**；在调用方的后台线程上执行，不冻结界面）。
    /// 会话取 GUI 当前选中会话；`request_id` 由调用方预生成并传入（确定性取消，
    /// ADR-087 修订：与 TUI/CUI 显式 `--request-id` 同口径，取消不再从摘要反解析）；
    /// `model` 与 `thinking_level` 为会话级选择（T469／FR-839；`None` = 剖面默认／自动档位），
    /// `progress` 逐块回调累计块数（回调必须非阻塞、有损可接受）。
    /// `attachments` 为 Composer 附件（T463／ADR-128）：GUI 只传工作区相对路径，字节读取、
    /// 上限与类型裁决都在应用层（`whcode_app::attachments`）。
    ///
    /// # Errors
    ///
    /// 剖面未注册、凭据缺失、附件越界或调用失败时返回 [`WhError`]。
    #[allow(
        clippy::too_many_arguments,
        reason = "trait 方法签名由 GuiLlmExecutor 契约固定，参数是同一 turn 的正交上下文（会话、剖面、模型、提示、请求 ID、附件、进度、观察者、审批）；可选开关已收敛为 TurnControls"
    )]
    fn run_with_progress(
        &self,
        session_id: &str,
        provider: &str,
        model: Option<&str>,
        thinking_level: Option<&str>,
        prompt: &str,
        request_id: &str,
        attachments: &[whcode_app::attachments::AttachmentSpec],
        controls: &whcode_app::turn::TurnControls,
        progress: whcode_app::turn::TurnProgress<'_>,
        observer: Option<whcode_app::turn::TurnObserver<'_>>,
        approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
    ) -> Result<String, WhError>;

    /// 取消同机正在运行的调用（取消标记目录跨线程生效；不触库、不需要连接锁）。
    ///
    /// # Errors
    ///
    /// 请求 ID 非法或无活跃调用时返回 [`WhError`]。
    fn cancel(&self, request_id: &str) -> Result<String, WhError>;

    /// 手动压缩上下文（z.A.001／FR-810）：返回一行结果摘要。
    ///
    /// # Errors
    ///
    /// 剖面不可用、会话不存在或压缩失败时返回 [`WhError`]。
    fn compact(&self, session_id: &str, provider: &str) -> Result<String, WhError>;

    /// 创建选区副会话（z.A.001／FR-810）：返回新会话 ID。
    ///
    /// # Errors
    ///
    /// 父会话不存在、选区为空或存储失败时返回 [`WhError`]。
    fn side_session(&self, parent_session_id: &str, objective: &str) -> Result<String, WhError>;

    /// 子代理完成通知（z.F.025／FR-819）：界面空闲时取走，自动继续一轮
    /// （上游 `<task-notification>` 唤醒语义）；默认空＝该执行器不派发子代理。
    fn subagent_notifications(&self) -> Vec<String> {
        Vec::new()
    }

    /// 可选剖面名清单（注册表顺序；对话视图显示与默认选择用）。
    fn profiles(&self) -> Vec<String>;

    /// 剖面模型目录（T469／FR-839）：按剖面给出模型与声明档位，前端据此渲染
    /// 模型选择与思考档位控件。默认显式不支持——未接线时错误可见（FR-620），
    /// 不伪造目录。
    ///
    /// # Errors
    ///
    /// 剖面未注册或装配未接线时返回 [`WhError`]。
    fn model_catalogue(&self) -> Result<Vec<whcode_app::llm::ProfileCatalogue>, WhError> {
        Err(WhError::new(
            whcode_domain::ErrorCode::NotSupported,
            "未注入 LLM 执行器：模型目录不可用（装配根未接线）",
        ))
    }

    /// 模型目录摘要（T393／llm.models）：剖面 × 默认模型 × 可选模型清单。
    /// 默认显式不支持——未接线时错误可见（FR-620），不伪造目录。
    ///
    /// # Errors
    ///
    /// 剖面未注册或装配未接线时返回 [`WhError`]。
    fn model_summary(&self) -> Result<String, WhError> {
        Err(WhError::new(
            whcode_domain::ErrorCode::NotSupported,
            "未注入 LLM 执行器：模型目录不可用（装配根未接线）",
        ))
    }
}

/// GUI 侧审批应答面（T256／FR-745）：把待审批请求推给界面，再同步等待界面决定。
///
/// 无轮询、无定时器：请求经与工具信号同一条有界通道送到界面（`try_send`）。通道拥塞
/// 时**不等待**，按“无可用应答者”返回（闸门判 `unavailable`，fail-closed）——界面收不
/// 到的问题不得被当成默认允许。
pub struct GuiApprovals {
    pub(crate) inner: whcode_app::approval::InteractiveApprovals,
    pub(crate) tx: mpsc::Sender<Message>,
}

impl GuiApprovals {
    /// 待审批请求（界面渲染用；有界，最多 `MAX_PENDING_APPROVALS`）。
    #[must_use]
    pub fn pending(&self) -> Vec<whcode_domain::approval::ApprovalRequest> {
        self.inner.pending()
    }

    /// 界面决定：把答案交给等待中的 turn 线程。
    ///
    /// # Errors
    ///
    /// 请求已结算或不存在时返回 `not_found`（界面不得把失败当成功）。
    pub fn decide(
        &self,
        request_id: &str,
        answer: whcode_domain::approval::ApprovalAnswer,
    ) -> Result<(), WhError> {
        self.inner.decide(request_id, answer)
    }
}

impl whcode_app::approval::ApprovalAnswerer for GuiApprovals {
    fn answer(
        &self,
        request: &whcode_domain::approval::ApprovalRequest,
        budget_ms: u64,
    ) -> Result<Option<whcode_domain::approval::ApprovalAnswer>, WhError> {
        let mut sender = self.tx.clone();
        if sender
            .try_send(Message::ApprovalPending(request.clone()))
            .is_err()
        {
            // 界面通道拥塞：立即判不可用，不占用等待预算。
            return Ok(None);
        }
        self.inner.answer(request, budget_ms)
    }
}

/// 工具卡（T256／FR-743）：一次工具调用的可视状态；卡片数有界（`MAX_TOOL_CARDS`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolCard {
    pub(crate) tool_call_id: String,
    pub(crate) tool_name: String,
    pub(crate) exec_id: String,
    /// 终态稳定名；`None` = 运行中（渲染时取 `gui.tool.running`）。
    pub(crate) state: Option<String>,
    pub(crate) output: Option<String>,
    /// 文本工具的可展示正文（有界＋脱敏；结构化工具为 `None`，由 `output` 承载）。
    pub(crate) output_text: Option<String>,
    pub(crate) error_code: Option<String>,
    pub(crate) duration_ms: Option<u64>,
    /// 工具输出被识别为 diff 时是否展开全文（默认折叠长上下文，与 side pane 同口径）。
    pub(crate) diff_expanded: bool,
}

/// 工具卡内联 diff 行数上限（T446；与 side pane 的 100 行同量级）。
pub(crate) const TOOL_DIFF_ROWS: usize = 120;

/// Activity 胶囊的详情行上限（展示有界；总数另注）。
pub(crate) const ACTIVITY_PANEL_ROWS: usize = 8;

/// Todo 胶囊的详情行上限（展示有界；总数另注）。
pub(crate) const TODO_PANEL_ROWS: usize = 8;

/// 当前批次的活动摘要（T462／FR-832）。
///
/// 口径：运行中＝无终态；失败＝终态带错误码或 `failed`／`timed_out`；停止＝`cancelled`
/// （只在详情展示，不进入胶囊数字）；其余终态计成功。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ActivitySummary {
    pub(crate) running: usize,
    pub(crate) succeeded: usize,
    pub(crate) failed: usize,
    pub(crate) stopped: usize,
}

impl ActivitySummary {
    /// 胶囊主数字：有运行项显示运行数，否则显示本批已结束数（成功＋失败）。
    pub(crate) fn primary(&self) -> Option<usize> {
        if self.running > 0 {
            Some(self.running)
        } else if self.succeeded + self.failed > 0 {
            Some(self.succeeded + self.failed)
        } else {
            None
        }
    }

    /// 是否有任何可展示状态（停止项单独存在时不算，胶囊隐藏）。
    pub(crate) fn is_visible(&self) -> bool {
        self.primary().is_some()
    }
}

pub(crate) fn activity_summary(cards: &[ToolCard]) -> ActivitySummary {
    let mut summary = ActivitySummary::default();
    for card in cards {
        match (card.state.as_deref(), card.error_code.as_deref()) {
            (None, _) => summary.running += 1,
            (Some("cancelled"), _) => summary.stopped += 1,
            (Some("failed" | "timed_out"), _) | (Some(_), Some(_)) => summary.failed += 1,
            (Some(_), None) => summary.succeeded += 1,
        }
    }
    summary
}

/// 历史条目渲染形态（T464／FR-834）：用户消息纯文本，其余走 markdown。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryKind {
    Plain,
    Markdown,
}

pub(crate) fn history_role_kind(role: &str) -> HistoryKind {
    if role == "user" {
        HistoryKind::Plain
    } else {
        HistoryKind::Markdown
    }
}

/// 轮次导航 rail 是否显示（T464／FR-834）：至少两个可导航 query 且宽度达
/// [`RAIL_MIN_WIDTH`]；低于阈值隐藏且不预留占位。
pub(crate) fn rail_visible(width: f32, queries: usize) -> bool {
    queries >= 2 && width >= RAIL_MIN_WIDTH
}

/// 可导航 query 在历史中的下标（user 消息即一轮的起点）。
pub(crate) fn query_indexes(history: &[(String, String)]) -> Vec<usize> {
    history
        .iter()
        .enumerate()
        .filter(|(_, (role, _))| role == "user")
        .map(|(index, _)| index)
        .collect()
}

/// 第 `ordinal` 条用户消息正文（从 0 起；与 `edit_plan` 的用户消息序号同一口径）。
pub(crate) fn user_message(history: &[(String, String)], ordinal: usize) -> Option<&str> {
    history
        .iter()
        .filter(|(role, _)| role == "user")
        .nth(ordinal)
        .map(|(_, content)| content.as_str())
}

/// 单个导航条宽度：基准 8px；hover 峰值 24px，相邻两级 20.4px 与 15px。
pub(crate) fn rail_bar_width(index: usize, hovered: Option<usize>) -> f32 {
    let base = 8.0;
    let Some(hovered) = hovered else {
        return base;
    };
    match index.abs_diff(hovered) {
        0 => RAIL_HOT_ZONE,
        1 => 20.4,
        2 => 15.0,
        _ => base,
    }
}

/// 跳转到第 `position` 个 query 的相对偏移（0 顶、1 底；无 query 时为 0）。
pub(crate) fn rail_offset(position: usize, queries: usize) -> f32 {
    if queries == 0 {
        return 0.0;
    }
    (position as f32 / queries as f32).clamp(0.0, 1.0)
}

/// 从工具输出识别 unified diff 并投影为有界行列表（T446）。
///
/// 判据要求**同时**出现文件头（`+++ `）与块头（`@@`），避免把普通输出误判为
/// diff；非 diff 输出返回 `None`，调用方保持既有纯文本渲染。最多
/// [`TOOL_DIFF_ROWS`] 行，超出截断（有界，不随工具输出增长）。脱敏由渲染侧
/// `redact_diff_text` 负责，此函数不改内容。
pub(crate) fn tool_diff_lines(output: &str) -> Option<Vec<whcode_app::view_source::DiffLine>> {
    let mut saw_header = false;
    let mut saw_hunk = false;
    let mut lines: Vec<whcode_app::view_source::DiffLine> = Vec::new();
    for raw in output.lines() {
        if raw.starts_with("+++ ") {
            saw_header = true;
        }
        if raw.starts_with("@@") {
            saw_hunk = true;
        }
        let (marker, text) = if raw.starts_with("--- ")
            || raw.starts_with("+++ ")
            || raw.starts_with("diff --git ")
            || raw.starts_with("index ")
        {
            (' ', raw.to_string())
        } else if let Some(rest) = raw.strip_prefix('+') {
            ('+', rest.to_string())
        } else if let Some(rest) = raw.strip_prefix('-') {
            ('-', rest.to_string())
        } else if let Some(rest) = raw.strip_prefix(' ') {
            (' ', rest.to_string())
        } else {
            (' ', raw.to_string())
        };
        lines.push(whcode_app::view_source::DiffLine { marker, text });
        if lines.len() >= TOOL_DIFF_ROWS {
            break;
        }
    }
    (saw_header && saw_hunk).then_some(lines)
}

/// 工具卡上限（视图有界；超出移除最早的一张）。
pub(crate) const MAX_TOOL_CARDS: usize = 20;

/// 侧栏会话列表上限（ADR-102 功能对齐）：侧栏只承载最近的一页，超出显示剩余计数，
/// 完整目录仍在“会话”视图——帧路径有界，不因会话数增长拖慢重绘。
pub(crate) const SIDEBAR_SESSION_ROWS: usize = 14;
/// 分屏窗格数上限（T443／FR-814）。
pub(crate) const MAX_PANES: u8 = 4;
/// 非焦点窗格预览条数上限（有界渲染；完整历史只在焦点窗格读取）。
pub(crate) const PANE_PREVIEW_ENTRIES: usize = 8;
/// 文件变更摘要条数上限（G2-03；有界）。
pub(crate) const FILE_CHANGES_LIMIT: usize = 8;
/// 通知队列容量（G2-03；有界，超出丢最旧）。
pub(crate) const NOTICE_QUEUE_CAP: usize = 8;
/// side pane 默认展开比例（z.M.072；上游 `SIDE_PANE_DEFAULT_EXPANDED_RATIO = 0.45`：相对
/// 对话列＋side pane 面板组宽度；未持久化过宽度时按此计算默认展开值）。
pub(crate) const SIDE_PANE_DEFAULT_RATIO: f32 = 0.45;
/// 分隔条键盘步进（z.M.072；上游 `WORKSPACE_SIDEBAR_RESIZE_KEYBOARD_STEP_PX = 16`）。
pub(crate) const RESIZE_KEYBOARD_STEP: f32 = 16.0;
/// 侧栏最小宽度（z.M.072；上游 `WORKSPACE_SIDEBAR_MIN_WIDTH_PX = 264`，与默认同值）。
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = whcode_domain::theme_tokens::spec::SIDEBAR_MIN as f32;
/// 侧栏宽度上限比例（z.M.072；上游 `WORKSPACE_SIDEBAR_MAX_WIDTH_RATIO = 0.5`：容器宽度一半）。
pub(crate) const SIDEBAR_MAX_RATIO: f32 = 0.5;
/// side pane 最小宽度（z.M.072；上游 side pane 面板 `minSize` 240px）。
pub(crate) const SIDE_PANE_MIN_WIDTH: f32 = 240.0;
/// 对话列最小宽度（z.M.072；上游 conversation 面板 `minSize` 360px）。
pub(crate) const CONVERSATION_MIN_WIDTH: f32 = 360.0;
/// 窗口变窄自动收起 side pane 的对话列阈值（z.M.072；上游 480px）。
pub(crate) const AUTO_COLLAPSE_SIDE_PANE_WIDTH: f32 = 480.0;
/// 窗口变窄自动收起侧栏的对话列阈值（z.M.072；上游 360px）。
pub(crate) const AUTO_COLLAPSE_SIDEBAR_WIDTH: f32 = 360.0;
/// 分隔条宽度（z.M.072；上游 `w-1` = 4px）。
pub(crate) const RESIZE_HANDLE_WIDTH: f32 = 4.0;
/// 外壳列间距：列与分隔条之间的间距（两侧各 4px）＋分隔条本身（4px）＝ 12px。
pub(crate) const SHELL_GAP: f32 = RESIZE_HANDLE_WIDTH + 2.0 * crate::theme::SPF_1;
/// 面板宽度持久化合理上限（px；损坏偏好超过即显式拒绝）。
pub(crate) const PANEL_WIDTH_MAX: u16 = 4096;
/// side pane 文件预览行数上限。
pub(crate) const SIDE_PREVIEW_LINES: usize = 200;
/// 文件树递归深度上限（懒加载，仅已展开路径）。
pub(crate) const SIDE_TREE_DEPTH: usize = 6;
/// 文件树一次渲染总行数上限。
pub(crate) const SIDE_TREE_ROWS: usize = 400;
/// 任务标签行数上限。
pub(crate) const SIDE_TASK_ROWS: usize = 100;
/// side pane 后台任务最多展示条数（有界）。
pub(crate) const SIDE_BACKGROUND_ROWS: usize = 8;
/// 每个后台任务收起时最多展示的输出尾部行数（有界）。
pub(crate) const SIDE_BACKGROUND_LINES: usize = 3;
/// 展开详情时最多展示的输出尾部行数（有界；来源尾部本身 ≤8 KiB）。
pub(crate) const SIDE_BACKGROUND_DETAIL_LINES: usize = 64;
/// side pane diff 标签渲染行数上限（有界）。
pub(crate) const SIDE_DIFF_ROWS: usize = 100;
/// 终端输出通道容量（ADR-114；读线程与 GUI 之间的有界背压）。
pub(crate) const TERMINAL_CHANNEL_CAP: usize = 16;
/// 终端输出缓冲行数上限（超出丢最旧并标记截断）。
pub(crate) const TERMINAL_BUFFER_LINES: usize = 500;
/// 终端输出缓冲字节上限（ADR-115 不变量：与行数同为上限，超出丢最旧并标记截断）。
pub(crate) const TERMINAL_BUFFER_BYTES: usize = 64 * 1024;
/// 终端标签单次渲染行数上限。
pub(crate) const TERMINAL_RENDER_LINES: usize = 200;
/// 终端输入行长度上限（字节；ADR-115：4 KiB，按字符边界截断）。
pub(crate) const TERMINAL_MAX_INPUT: usize = 4096;
/// 非焦点窗格单条消息渲染字符上限（防超长消息撑爆布局）。
pub(crate) const PANE_PREVIEW_CHARS: usize = 240;

/// 命令面板搜索框控件 id（T444／FR-815）：打开面板时把焦点交给它
/// （Check 516 判据之一：打开即焦点在搜索框）。
pub(crate) const PALETTE_INPUT_ID: &str = "whcode-palette-input";

/// 动态范围项（`#` 任务／`@` 文件）单次返回上限（有界；渲染另有 PALETTE_MAX_ROWS）。
pub(crate) const PALETTE_DYNAMIC_LIMIT: usize = 200;

/// 面板条目：静态命令，或 `#` 任务／`@` 文件动态范围项（T444 续／FR-815）。
#[derive(Debug, Clone)]
pub(crate) enum PaletteEntry {
    /// 注册表命令。
    Action(&'static palette::Action),
    /// 当前会话任务（展示行；确认后跳到任务视图）。
    Task { label: String },
    /// 工作区文件（相对路径）。
    File { path: String },
    /// 分组“显示更多”（展开该来源的其余匹配；不执行命令）。
    More { source: palette::Source },
}
/// 命令面板可见行数上限（视图有界；超出经滚动条查看，不拉长主区）。
pub(crate) const PALETTE_MAX_ROWS: usize = 8;
/// 命令面板宽度（逻辑像素；whcode Command Center 为居中窄面板）。
pub(crate) const PALETTE_WIDTH: f32 = 560.0;

/// 读面详情／门禁摘要文本上限（ADR-091／FR-799）：事件详情与 Spec 门禁摘要各
/// 200 字符（与 TUI 事件详情的 `chars().take(200)` 同口径）；超出在字符边界截断
/// 并注明，不伪造完整内容。字段有界且无定时器（FR-714）。
pub(crate) const READ_DETAIL_TEXT_MAX: usize = 200;

/// 把详情／摘要文本裁到 `READ_DETAIL_TEXT_MAX` 字符（按字符边界，避免切断 UTF-8）；
/// 超出时附加截断注明，不伪造完整内容（ADR-091／FR-799）。
pub(crate) fn truncate_detail(text: &str) -> String {
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(READ_DETAIL_TEXT_MAX).collect();
    if chars.next().is_some() {
        format!("{kept}…（已截断）")
    } else {
        kept
    }
}

/// 会话操作面板的当前状态（ADR-056；破坏性命令两段式）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpMode {
    /// 新建会话：输入即标题。
    SessionNew,
    /// 重命名会话：输入即新标题。
    SessionRename,
    /// 归档/恢复预览已出，待确认（`archived` 为目标状态）。
    SessionArchive { archived: bool },
    /// 删除预览已出，待确认。
    SessionDelete,
    /// 清理预览已出，待确认（`before_ms` 冻结于预览时点）。
    Purge { before_ms: i64 },
    /// 会话分叉（T393／FR-769）：输入即分叉序号（0＝空分叉）。
    SessionFork,
    /// 对话回退（T393／FR-775）：输入即目标序号（0＝会话起点）。
    SessionRewind,
    /// 前像恢复（T393／FR-776）：预览→确认两段式，`exec_id` 由预览阶段冻结。
    SessionRestore { exec_id: String },
    /// 计划模式（T393／FR-774）：输入即 on／off。
    SessionPlanSet,
    /// 权限模式（T442／FR-813）：输入即 ask／yolo；切到 yolo 先进入风险确认。
    SessionPermissionModeSet,
    /// 写入审批规则（ADR-092／FR-800 批 3）：输入 `工具名|allow|deny`。
    ApprovalRuleWrite,
    /// 导出事件（ADR-092／FR-800 批 3）：输入 `after_seq|limit`，有界文本呈现。
    EventsExport,
    /// 证书写操作（ADR-092／FR-800 批 3，ADR-040 决策 4 修订）：以输入框指定动作。
    /// 私钥上传（WriteServer）不在 GUI 提供——避免凭据进入输入控件（0 信任／安全底线）。
    CertWrite(CertWriteUiAction),
}

/// GUI 证书写动作（ADR-092 批 3）：只列不将私钥内容带入 GUI 状态的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CertWriteUiAction {
    /// 设置档位：输入 `builtin|builtin|false`（出站|入站|确认降档）。
    SetModes,
    /// 写入追加 CA（仅公钥 PEM 文本，不含私钥）。
    WriteExtraCa,
    /// 重置内置 CA。
    ResetBuiltinCa,
    /// 重新生成自签服务端证书。
    RegenerateServer,
}

/// 添加模型表单的草稿（字段与 `profiles.json` 的必填项一致）。
#[derive(Debug, Clone, Default)]
pub struct ModelDraft {
    /// 模型名（唯一，`profiles[].name`）。
    pub name: String,
    /// 协议族：`openai`／`anthropic`／`gemini`／`ollama`／`cohere`。
    pub protocol: String,
    /// 端点源（`https://host[:port]`）。
    pub base_url: String,
    /// 模型标识（`profiles[].model`）。
    pub model: String,
    /// 密钥环境变量名（Ollama 等无鉴权协议可留空）。
    pub credential_env: String,
}

/// 已注册协议（与 `whcode_llm::http::profile::Protocol` 同名小写形式）。
pub const MODEL_PROTOCOLS: [&str; 5] = ["openai", "anthropic", "gemini", "ollama", "cohere"];

/// 模型配置写面（由装配根注入）。
///
/// GUI 自身不碰文件系统（ADR-003／§5.3）：增删模型经本 trait 落到装配根的配置文件。
/// 工作区文件索引（由装配根注入）。
///
/// composer 的“@ 文件”用它列出候选路径并插入提示词；GUI 自身不遍历文件系统。
pub trait FileIndex {
    /// 按相对路径子串匹配（大小写不敏感），有界返回。
    fn files(&self, needle: &str, limit: usize) -> Vec<String>;
}

/// 文件树单条目（相对路径；目录可继续展开）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeEntry {
    /// 显示名。
    pub name: String,
    /// 工作区相对路径。
    pub path: String,
    /// 是否目录。
    pub is_dir: bool,
}

/// 一次目录读取结果（有界；超出条目上限时 `truncated = true`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeListing {
    /// 排序后的条目（目录优先）。
    pub entries: Vec<FileTreeEntry>,
    /// 是否因条目上限截断。
    pub truncated: bool,
}

/// 工作区文件树数据源（T443 side pane）：按需读取单个目录，不递归扫描。
pub trait WorkspaceTree {
    /// # Errors
    ///
    /// 目录越界、不是目录或读取失败时返回错误（显式失败，不伪造空树）。
    fn entries(&self, relative_dir: &str) -> Result<FileTreeListing, WhError>;
}

/// 终端输出事件（ADR-114）：一次读取的行、截断标记与进程是否已退出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalEvent {
    /// 本次新增的行（已按 UTF-8 有损解码）。
    pub lines: Vec<String>,
    /// 该会话是否已发生截断（环形缓冲丢过最旧行）。
    pub truncated: bool,
    /// 子进程是否已退出（EOF）。
    pub exited: bool,
}

pub(crate) struct TerminalWake {
    state: std::sync::Arc<std::sync::Mutex<TerminalChannelState>>,
}

impl TerminalWake {
    fn wake(&self) {
        let waker = match self.state.lock() {
            Ok(mut guard) => guard.waker.take(),
            Err(poisoned) => poisoned.into_inner().waker.take(),
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// 终端输出发送端（装配根读线程持有；ADR-114）：有界同步通道，慢消费者形成背压。
#[derive(Clone)]
pub struct TerminalSender {
    tx: std::sync::mpsc::SyncSender<TerminalEvent>,
    wake: std::sync::Arc<TerminalWake>,
}

impl TerminalSender {
    /// 发送一批输出并唤醒订阅流；接收端关闭时返回 `false`（读线程据此退出）。
    #[must_use]
    pub fn send(&self, event: TerminalEvent) -> bool {
        if self.tx.send(event).is_err() {
            return false;
        }
        self.wake.wake();
        true
    }

    /// 标记会话结束并唤醒订阅流（读线程退出前调用）。
    pub fn close(&self) {
        match self.wake.state.lock() {
            Ok(mut guard) => guard.closed = true,
            Err(poisoned) => poisoned.into_inner().closed = true,
        }
        self.wake.wake();
    }
}

pub(crate) struct TerminalChannelState {
    rx: std::sync::mpsc::Receiver<TerminalEvent>,
    waker: Option<std::task::Waker>,
    closed: bool,
}

/// 终端输出通道（ADR-114）：GUI 侧订阅流读取，读线程经 [`TerminalSender`] 写入。
#[derive(Clone)]
pub struct TerminalChannel {
    id: u64,
    state: std::sync::Arc<std::sync::Mutex<TerminalChannelState>>,
}

impl TerminalChannel {
    /// 创建一对通道；`id` 只用于订阅身份，单调递增。
    #[must_use]
    pub fn pair() -> (Self, TerminalSender) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::sync_channel(TERMINAL_CHANNEL_CAP);
        let state = std::sync::Arc::new(std::sync::Mutex::new(TerminalChannelState {
            rx,
            waker: None,
            closed: false,
        }));
        let wake = std::sync::Arc::new(TerminalWake {
            state: state.clone(),
        });
        (Self { id, state }, TerminalSender { tx, wake })
    }

    /// 非阻塞取一条事件（宿主自检与测试用；GUI 走订阅流）。
    #[must_use]
    pub fn try_next(&self) -> Option<TerminalEvent> {
        match self.state.lock() {
            Ok(guard) => guard.rx.try_recv().ok(),
            Err(poisoned) => poisoned.into_inner().rx.try_recv().ok(),
        }
    }
}

impl std::hash::Hash for TerminalChannel {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// 终端输出订阅流（ADR-114）：读线程唤醒后交付；关闭且排空后结束。
pub struct TerminalStream {
    pub(crate) channel: TerminalChannel,
}

impl iced::futures::Stream for TerminalStream {
    type Item = TerminalEvent;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        use std::sync::mpsc::TryRecvError;
        use std::task::Poll;
        let this = self.get_mut();
        let mut state = match this.channel.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        match state.rx.try_recv() {
            Ok(event) => Poll::Ready(Some(event)),
            Err(TryRecvError::Empty) => {
                if state.closed {
                    return Poll::Ready(None);
                }
                state.waker = Some(cx.waker().clone());
                // 设置 waker 前可能刚写入：再试一次，避免丢失唤醒。
                match state.rx.try_recv() {
                    Ok(event) => {
                        state.waker = None;
                        Poll::Ready(Some(event))
                    }
                    Err(TryRecvError::Empty) => Poll::Pending,
                    Err(TryRecvError::Disconnected) => Poll::Ready(None),
                }
            }
            Err(TryRecvError::Disconnected) => Poll::Ready(None),
        }
    }
}

/// 终端会话（ADR-114）：行输入、存活探测与关闭；实现由装配根注入。
pub trait TerminalSession {
    /// 写入一行（实现方追加平台行结束符）。
    ///
    /// # Errors
    ///
    /// 子进程已退出或写入失败时返回错误（显式失败，不静默丢弃输入）。
    fn write_line(&mut self, line: &str) -> Result<(), WhError>;
    /// 子进程是否仍在运行（只读探测）。
    fn is_running(&mut self) -> bool;
    /// 关闭会话并回收子进程（幂等）。
    fn close(&mut self);
}

/// 终端宿主（ADR-114）：由装配根实现进程与读线程；GUI 不触进程。
pub trait TerminalHost {
    /// 启动一个 shell 会话；输出经 `output` 交付。
    ///
    /// # Errors
    ///
    /// shell 不可用或管道创建失败时返回可操作错误。
    fn open(&self, output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError>;
}

/// 后台 shell 任务只读来源（FR-814／T443）：装配根注入，GUI 不触进程与任务表。
pub trait BackgroundTaskSource {
    /// 列出任务（运行中在前；每项尾部有界）。
    ///
    /// # Errors
    ///
    /// 任务表不可读时返回错误（不伪造空列表）。
    fn tasks(&self) -> Result<Vec<BackgroundTaskRow>, WhError>;
}

/// 后台任务只读行（界面快照；不含命令行全文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTaskRow {
    /// 任务 id。
    pub task_id: String,
    /// 状态稳定名（running／exited／stopped／failed）。
    pub status: String,
    /// 退出码（终态可能有）。
    pub exit_code: Option<i32>,
    /// 有界输出尾部。
    pub output_tail: String,
    /// 尾部是否截断。
    pub truncated: bool,
}

/// 模型配置写面（GUI 设置页保存模型；由装配根注入实现）。
pub trait ModelEditor {
    /// 追加一个模型并落盘；返回写入的配置文件路径。
    ///
    /// # Errors
    ///
    /// 名称重复、端点非法、凭据变量名为空（有鉴权协议）、文件不可写时返回可操作错误。
    fn add(&self, draft: &ModelDraft) -> Result<String, WhError>;
}

/// GUI 运行选项（主题、工作区、文本层与各端执行器注入）。
#[derive(Default)]
pub struct RunOptions {
    /// 主题（FR-612）。
    pub theme: GuiTheme,
    /// 工作区目录名（侧栏“项目”分区显示；whcode 侧栏同样按项目组织任务）。
    pub workspace: String,
    /// 工作区根目录（T463 拖拽附件按根归一为相对路径；`None` = 未注入，拖拽显式拒绝）。
    pub workspace_root: Option<std::path::PathBuf>,
    /// 界面文本层（FR-615）：默认 zh-CN + en 回退。
    pub texts: I18n,
    /// 写命令执行器（FR-623/ADR-056）：`Some` 时会话/任务/清理写操作可用；`None` 时
    /// 显式提示 `not_supported`（不静默无响应，与 TUI 同口径）。
    pub command_executor: Option<Box<dyn CommandExecutor>>,
    /// LLM 执行器（ADR-056 Phase 2）：`Some` 时对话视图可用（后台线程执行）；`None`
    /// 时显式提示 `not_supported`。`Arc` 以便克隆进阻塞线程。
    pub llm_executor: Option<std::sync::Arc<dyn GuiLlmExecutor>>,
    /// 模型配置写面（`None` = 装配未接入：表单可填但保存显式提示不可用）。
    pub model_editor: Option<Rc<dyn ModelEditor>>,
    /// 工作区文件索引（“@ 文件”候选；`None` = 未接入，按钮显式禁用）。
    pub file_index: Option<Rc<dyn FileIndex>>,
    /// 工作区文件只读预览（T446；`None` = 未接入，预览入口显式提示）。
    pub file_previewer: Option<Rc<dyn FilePreviewer>>,
    /// 工作区文件树（T443 side pane；`None` = 未接入，文件标签显式提示）。
    pub workspace_tree: Option<Rc<dyn WorkspaceTree>>,
    /// 终端宿主（ADR-114；`None` = 未接入，终端标签显式提示）。
    pub terminal_host: Option<Rc<dyn TerminalHost>>,
    /// 后台 shell 任务只读来源（FR-814／T443）；`None`＝标签显示未接入。
    pub background_tasks: Option<Rc<dyn BackgroundTaskSource>>,
    /// 界面偏好读写（T445；`None` = 未接入，改动只在本次会话生效并显式提示）。
    pub settings: Option<Rc<dyn SettingsStore>>,
    /// 字体状态来源（T445；`None` = 未接入，字体区显式提示）。
    pub fonts: Option<Rc<dyn FontsSource>>,
    /// 子代理模型覆盖来源（T470／FR-840；`None` = 未接入，设置区显式提示）。
    pub subagent_models: Option<Rc<dyn SubagentModelSource>>,
    /// 快捷键覆盖（T444／FR-815）：动作 id → 绑定串（来自 `ui.shortcuts`）。
    /// 空 = 全用注册表默认值；非法项在装配期已由配置校验拒绝。
    pub shortcuts: Vec<(String, String)>,
    /// 会话分享预检与确认导出（T474／FR-844；`None` = 未接入，入口显式提示）。
    pub share_source: Option<Rc<dyn ShareSource>>,
    /// 工作区 MCP 服务器信任来源（z.C.017／CWE-829；`None` = 未接入，设置区显式提示）。
    pub mcp_trust: Option<Rc<dyn McpTrustSource>>,
}

/// 会话分享预检与确认导出（T474／FR-844）：装配根实现，GUI 只展示与确认。
///
/// 预检不写盘；导出必须携带预检返回的确认令牌，材料变化即拒绝。
pub trait ShareSource {
    /// 预检：材料计数、降级摘要与确认令牌。
    ///
    /// # Errors
    ///
    /// 会话不存在、权限拒绝或读取失败时返回 [`WhError`]。
    fn plan(&self, session_id: &str) -> Result<whcode_app::share::SharePlan, WhError>;

    /// 带令牌导出到工作区内相对路径；目标已存在或令牌不符即拒绝。
    ///
    /// # Errors
    ///
    /// 路径越界或已存在、令牌不符、写入失败时返回 [`WhError`]。
    fn export(
        &self,
        session_id: &str,
        out: &str,
        confirmation: &str,
    ) -> Result<whcode_app::share::ShareExport, WhError>;

    /// 撤销预检：校验目标确为分享包并返回确认令牌；不删除文件。
    ///
    /// # Errors
    ///
    /// 路径越界、文件不存在或不是本仓库分享包时返回 [`WhError`]。
    fn plan_revoke(&self, out: &str) -> Result<whcode_app::share::ShareRevokePlan, WhError>;

    /// 带令牌撤销（删除）分享包；令牌不符即拒绝且不删除。
    ///
    /// # Errors
    ///
    /// 路径越界、令牌不符、文件被改动或删除失败时返回 [`WhError`]。
    fn revoke(
        &self,
        out: &str,
        confirmation: &str,
    ) -> Result<whcode_app::share::ShareRevoke, WhError>;
}

/// 添加模型表单的文本字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelField {
    Name,
    BaseUrl,
    Model,
    Credential,
}

/// 工作区文件只读预览（T446／FR-817）：路径规范化、越界拒绝、大小上限与非文本判定
/// 都在装配根实现；GUI 只请求与展示，不自行遍历或读取文件系统（分层门禁）。
pub trait FilePreviewer {
    /// 读取工作区**相对路径**的文本预览；返回内容、截断标记与规范化后的路径。
    ///
    /// # Errors
    ///
    /// 绝对路径、`..` 越界、文件不存在／非普通文件、超过 `max_bytes`、非 UTF-8 文本时
    /// 返回可操作错误（不伪造空内容）。
    fn preview(&self, relative_path: &str, max_bytes: usize) -> Result<FilePreview, WhError>;

    /// 以系统默认应用打开文件（T446 G3-03；仅白名单类型；桌面不内嵌 WebView）。
    ///
    /// 默认未接入时显式拒绝（装配根提供实现）。
    ///
    /// # Errors
    ///
    /// 未接入、路径越界、非白名单类型或系统打开失败时返回 [`WhError`]。
    fn open(&self, _relative_path: &str) -> Result<(), WhError> {
        Err(WhError::invalid_state("未接入系统打开（装配根未提供）"))
    }
}

/// 一次文件预览的结果（有界文本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePreview {
    /// 规范化后的工作区相对路径（展示用）。
    pub path: String,
    /// 预览类型（T446 G3-03；非文本类型 `content` 为空，走系统打开）。
    pub kind: PreviewKind,
    /// 文本内容（≤ 请求上限；非 UTF-8 已在装配根拒绝；二进制类型为空）。
    pub content: String,
    /// 是否因大小上限截断。
    pub truncated: bool,
}

/// 文件候选面板的用途（同一候选源、两种落点）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilePickerMode {
    /// 插入提示词（`@ 文件`）。
    Insert,
    /// 只读预览（T446）。
    Preview,
}

/// Composer 附件条目（T463／FR-833）。
///
/// GUI 不读文件系统：类别由 `whcode_app::media::classify_attachment` 按文件名／MIME
/// 判定（此处只传文件名与空字节）；数量上限沿用 `whcode_app::media::MAX_ATTACHMENTS`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ComposerAttachment {
    /// 工作区相对路径（显示为文件名＋类别）。
    pub(crate) name: String,
    /// 分类（沿用 `whcode_app::media::AttachmentKind`，决定预览落点）。
    pub(crate) kind: whcode_app::media::AttachmentKind,
}

/// 附件候选面板单次命中上限（与 `@ 文件` 同源的有界 `FileIndex` 查询）。
pub(crate) const ATTACHMENT_PICKER_LIMIT: usize = 20;

/// 目标命令排队项（T447：运行时入队保序；回合结束后按 FIFO 执行）。
#[derive(Debug, Clone)]
pub(crate) enum PendingGoalCommand {
    /// 设置或替换目标（可随目标一并设验证命令）。
    Set {
        text: String,
        verify: Option<String>,
    },
    /// 单独设／改验证命令。
    SetVerify(String),
    /// 立即跑一次验证（用户驱动触发）。
    Verify,
    /// 恢复既有目标。
    Resume,
}

/// 目标命令队列容量（T447：有界；满则显式背压提示，不丢弃）。
pub(crate) const GOAL_QUEUE_CAPACITY: usize = 8;

/// 预览类型（T446 G3-03）：与展示方式对应；非文本类型委托系统打开（不内嵌 WebView）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    /// 文本：直接展示有界内容。
    Text,
    /// 图片：系统打开。
    Image,
    /// Office/PDF 等文档：系统打开。
    Document,
}

/// 预览文本读取上限（字节；装配根硬上限同值，超出截断并标记）。
pub(crate) const PREVIEW_MAX_BYTES: usize = 256 * 1024;
/// 预览渲染行数上限（视图有界；超出以省略行标注）。
pub(crate) const PREVIEW_RENDER_LINES: usize = 400;

/// 界面偏好（T445／FR-816）：只放非敏感、可逆的展示选项；不存凭据与路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiPreferences {
    /// 主题；`None` = 沿用配置默认（不写用户偏好）。
    pub theme: Option<GuiTheme>,
    /// 字号缩放百分比（T445）；缺省字段按 [`FONT_SCALE_DEFAULT`] 处理。
    pub font_scale: u8,
    /// 侧栏宽度（px，z.M.072）；`None` = 未调整，按默认 264。
    pub sidebar_width: Option<u16>,
    /// side pane 宽度（px，z.M.072）；`None` = 未调整，按默认 340。
    pub side_pane_width: Option<u16>,
}

impl UiPreferences {
    /// 字号是否落在合法区间 [`FONT_SCALE_MIN`]..=[`FONT_SCALE_MAX`]。
    #[must_use]
    pub const fn font_scale_in_range(scale: u8) -> bool {
        scale >= FONT_SCALE_MIN && scale <= FONT_SCALE_MAX
    }

    /// 把字号夹紧到合法区间（按钮步进用；加载路径不夹紧，越界必须显式报错）。
    #[must_use]
    pub const fn clamp_font_scale(scale: u8) -> u8 {
        if scale < FONT_SCALE_MIN {
            FONT_SCALE_MIN
        } else if scale > FONT_SCALE_MAX {
            FONT_SCALE_MAX
        } else {
            scale
        }
    }

    /// 侧栏持久化宽度是否在可接受区间（z.M.072）：不小于 264、不超过 4096。
    #[must_use]
    pub const fn sidebar_width_in_range(width: u16) -> bool {
        width >= whcode_domain::theme_tokens::spec::SIDEBAR_MIN && width <= PANEL_WIDTH_MAX
    }

    /// side pane 持久化宽度是否在可接受区间（z.M.072）：不小于 240、不超过 4096。
    #[must_use]
    pub const fn side_pane_width_in_range(width: u16) -> bool {
        width >= SIDE_PANE_MIN_WIDTH as u16 && width <= PANEL_WIDTH_MAX
    }

    /// 校验偏好（T445／z.M.072）：字号越界或面板宽度越界显式报错，不静默夹紧。
    ///
    /// # Errors
    ///
    /// `font_scale` 不在 [`FONT_SCALE_MIN`]..=[`FONT_SCALE_MAX`] 内，或
    /// `sidebar_width`／`side_pane_width` 超出可接受区间时返回 [`WhError`]。
    pub fn validate(&self) -> Result<(), WhError> {
        if !Self::font_scale_in_range(self.font_scale) {
            return Err(WhError::invalid_state(format!(
                "界面偏好字号越界：{}（允许 {FONT_SCALE_MIN}..={FONT_SCALE_MAX}）",
                self.font_scale
            )));
        }
        if let Some(width) = self.sidebar_width
            && !Self::sidebar_width_in_range(width)
        {
            return Err(WhError::invalid_state(format!(
                "界面偏好侧栏宽度越界：{width}（允许 {}..={PANEL_WIDTH_MAX}）",
                whcode_domain::theme_tokens::spec::SIDEBAR_MIN
            )));
        }
        if let Some(width) = self.side_pane_width
            && !Self::side_pane_width_in_range(width)
        {
            return Err(WhError::invalid_state(format!(
                "界面偏好 side pane 宽度越界：{width}（允许 {}..={PANEL_WIDTH_MAX}）",
                SIDE_PANE_MIN_WIDTH as u16
            )));
        }
        Ok(())
    }
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: None,
            font_scale: FONT_SCALE_DEFAULT,
            sidebar_width: None,
            side_pane_width: None,
        }
    }
}

/// 偏好读写（装配根实现；GUI 不触文件系统）。
pub trait SettingsStore {
    /// 读取偏好；文件缺失返回默认值（正确的空），损坏返回可操作错误。
    ///
    /// # Errors
    ///
    /// 文件不可读、超过上限或解析失败时返回 [`WhError`]。
    fn load(&self) -> Result<UiPreferences, WhError>;
    /// 保存偏好（原子替换；失败必须可见）。
    ///
    /// # Errors
    ///
    /// 目录不可写或写入失败时返回 [`WhError`]。
    fn save(&self, preferences: &UiPreferences) -> Result<(), WhError>;
    /// 读取 composer prompt 历史（z.M.084／FR-811）：文件缺失返回空（正确的空），
    /// 损坏、超限或版本不支持返回可操作错误；读路径不去重，条数上限由调用方裁决。
    /// 默认实现按未接入处理（返回空）。
    ///
    /// # Errors
    ///
    /// 文件不可读、超过上限、版本不支持或解析失败时返回 [`WhError`]。
    fn load_prompt_history(&self) -> Result<Vec<String>, WhError> {
        Ok(Vec::new())
    }
    /// 保存 composer prompt 历史（原子替换；失败必须可见）。默认实现按未接入处理。
    ///
    /// # Errors
    ///
    /// 目录不可写、超过上限或写入失败时返回 [`WhError`]。
    fn save_prompt_history(&self, entries: &[String]) -> Result<(), WhError> {
        let _ = entries;
        Ok(())
    }
}

/// 字体安装状态摘要（T445：只读、可发现；不触发安装副作用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontRow {
    /// 字体族名。
    pub family: String,
    /// 文件与注册齐备（可被终端选用）。
    pub complete: bool,
}

/// 字体状态来源（装配根实现，查询只读）。
pub trait FontsSource {
    /// 当前内置字体安装状态（顺序稳定）。
    ///
    /// # Errors
    ///
    /// 查询注册表或目录失败时返回 [`WhError`]（不伪造全缺省）。
    fn fonts(&self) -> Result<Vec<FontRow>, WhError>;
}

/// 设置面板 Hook 行的展示上限（T445／FR-816；与 `hooks::MAX_HOOKS` 同一口径）。
pub const MAX_HOOK_ROWS: usize = 16;

/// 一条 Hook 的只读展示行（T445／FR-816／T449 关联面）。
///
/// 只放 `id`、触发事件与信任态——**不含命令正文**（命令可能携带敏感参数，展示面不复制）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookStatusRow {
    /// Hook ID（唯一、非空）。
    pub id: String,
    /// 契约事件名（`session_start`／`pre_tool`／`post_tool`／`session_end`）。
    pub event: String,
    /// 是否已信任（`true` = 已信任；`false` = 待审批）。
    pub trusted: bool,
    /// 入口脚本是否未绑定（FR-842）：命令首词不是可识别的相对脚本路径时为 `true`，
    /// 展示面据此提示“只信任命令本身”。
    pub script_unbound: bool,
}

/// 由既有 [`whcode_app::hooks::HookRegistry`] 汇总只读展示行（注册序）。
///
/// 信任态取自 [`whcode_app::hooks::HookRegistry::ready`] 的判定结果（已信任才进入
/// `ready`），不另立一套信任逻辑，也**不调用执行路径**。matcher 缺省时按会话级
/// 事件查询；带 matcher 时取首个模式作为探针工具名（`*` 匹配任意工具名）。
#[must_use]
pub fn hook_status_rows(registry: &whcode_app::hooks::HookRegistry) -> Vec<HookStatusRow> {
    registry
        .hooks()
        .iter()
        .map(|hook| {
            let probe = hook
                .matcher
                .as_deref()
                .and_then(|matcher| matcher.split('|').map(str::trim).next());
            let trusted = registry
                .ready(hook.event, probe)
                .ready
                .iter()
                .any(|ready| ready.id == hook.id);
            HookStatusRow {
                id: hook.id.clone(),
                event: hook.event.as_str().to_string(),
                trusted,
                script_unbound: hook.script_unbound(),
            }
        })
        .collect()
}

/// 工作区 Hook 状态来源（装配根实现，只读；不执行、不触库）。
///
/// 装配根用 [`whcode_app::hooks::load_workspace_hooks`] 读出配置，再以
/// [`hook_status_rows`]（内部经 `ready`）生成快照；GUI 只消费行数据。
pub trait HooksSource {
    /// 当前工作区 Hook 的只读状态（注册序；不含命令正文）。
    ///
    /// # Errors
    ///
    /// 配置读取或解析失败时返回 [`WhError`]（不伪造空列表）。
    fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError>;

    /// 显式信任指定 Hook 并持久化（T449／FR-820；写操作，能力 `hook.trust.write`）。
    ///
    /// 默认实现返回“只读来源不支持”——只读桩无需实现本方法；装配根覆盖为真实写。
    ///
    /// # Errors
    ///
    /// 来源不支持写、能力不足或持久化失败时返回 [`WhError`]。
    fn trust_hook(&self, _id: &str) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该 Hook 来源不支持信任变更（只读来源）",
        ))
    }

    /// 撤销指定 Hook 的持久信任（T449／FR-820；写操作，能力 `hook.trust.write`）。
    ///
    /// 默认实现返回“只读来源不支持”，同 [`HooksSource::trust_hook`]。
    ///
    /// # Errors
    ///
    /// 来源不支持写或持久化失败时返回 [`WhError`]。
    fn revoke_hook(&self, _id: &str) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该 Hook 来源不支持信任变更（只读来源）",
        ))
    }
}

/// 工作区 MCP 服务器信任状态（z.C.017／CWE-829）：设置面板展示的只读快照。
///
/// 口径与 `whcode_mcp::trust::is_trusted` 一致：未登记、清单损坏、路径无法规范化或
/// `.whcode/mcp.json` 内容变化（SHA-256 不匹配）一律为未信任（fail closed）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpTrustState {
    /// 当前工作区是否已登记信任且配置内容哈希一致。
    pub trusted: bool,
}

/// 工作区 MCP 服务器信任来源（z.C.017／CWE-829；装配根实现）。
///
/// 读写用户级信任清单（`trusted-workspaces.json`，位于工作区之外）；GUI 不加载
/// `.whcode/mcp.json`、不启动服务器、不触库。读面只读清单与配置哈希；写面显式登记
/// 或撤销信任。默认实现“只读来源不支持写”，只读桩无需覆盖。
pub trait McpTrustSource {
    /// 当前工作区 MCP 信任状态（只读；不启动服务器、不弹审批）。
    ///
    /// # Errors
    ///
    /// 状态读取失败时返回 [`WhError`]（不伪造已信任）。
    fn mcp_trust_state(&self) -> Result<McpTrustState, WhError>;

    /// 显式登记当前工作区 MCP 信任并持久化（写操作，CWE-829）。
    ///
    /// 默认实现返回“只读来源不支持”，装配根覆盖为真实写。
    ///
    /// # Errors
    ///
    /// 来源不支持写、缺 `.whcode/mcp.json`、清单损坏或持久化失败时返回 [`WhError`]。
    fn trust_workspace_mcp(&self) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该 MCP 信任来源不支持登记（只读来源）",
        ))
    }

    /// 撤销当前工作区 MCP 信任并持久化；返回是否真的移除了一条记录。
    ///
    /// 默认实现返回“只读来源不支持”，同 [`McpTrustSource::trust_workspace_mcp`]。
    ///
    /// # Errors
    ///
    /// 来源不支持写或持久化失败时返回 [`WhError`]。
    fn untrust_workspace_mcp(&self) -> Result<bool, WhError> {
        Err(WhError::invalid_state(
            "该 MCP 信任来源不支持撤销（只读来源）",
        ))
    }
}

/// 设置面板自动化任务行的展示上限（T450／FR-821；与 `automation::MAX_TASKS` 同值）。
pub const MAX_AUTOMATION_ROWS: usize = 16;

/// 一条定时任务的只读展示行（T450／FR-821）。
///
/// 只放 `id`、启用位、间隔、空闲门控、重试上限与“是否带提示”——**不含提示正文**
/// （提示可能携带敏感内容，展示面不复制）。与 Web `GET /api/automation` 同口径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationTaskRow {
    /// 任务 ID（唯一、非空）。
    pub id: String,
    /// 是否启用。
    pub enabled: bool,
    /// 间隔（毫秒，> 0）。
    pub interval_ms: u64,
    /// 是否仅在空闲时段运行。
    pub idle_only: bool,
    /// 连续失败上限。
    pub max_retries: u32,
    /// 是否已配置提示（`true` = 到期后有动作；`false` = 尚无动作）。
    pub has_prompt: bool,
}

/// 工作区自动化任务状态来源（装配根实现，只读；不调度、不 tick、不写库）。
///
/// 装配根经 `whcode_app::automation::load` 读出持久化任务，再映射为展示行；
/// GUI 只消费行数据，不接触调度器或提示正文。
pub trait AutomationSource {
    /// 当前工作区定时任务的只读状态（按 ID 排序；不含提示正文）。
    ///
    /// # Errors
    ///
    /// 数据库读取失败或持久化值损坏时返回 [`WhError`]（不伪造空列表）。
    fn tasks(&self) -> Result<Vec<AutomationTaskRow>, WhError>;
}

/// 一条内置子代理的模型覆盖状态行（T470／FR-840；只读，不含凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentModelRow {
    /// 内置代理名（`general-purpose`／`Explore`）。
    pub agent: String,
    /// 三态之一。
    pub state: SubagentModelState,
}

/// 指定模型表单的字段（T470；三态编辑的“指定模型”臂）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentFormField {
    /// 供应商标识。
    Provider,
    /// 模型标识。
    Model,
    /// 思考档位（可空）。
    Thought,
}

/// 指定模型表单（T470；保存时经来源写入用户级设置）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentForm {
    /// 目标代理。
    pub agent: String,
    /// 供应商标识。
    pub provider: String,
    /// 模型标识。
    pub model: String,
    /// 思考档位（可空）。
    pub thought: String,
}

/// 两态即时编辑动作（T470；指定模型走表单）。
#[derive(Debug, Clone, Copy)]
pub(crate) enum SubagentEdit {
    /// 恢复默认态。
    Default,
    /// 跟随主模型。
    InheritParent,
}

/// 内置子代理模型覆盖的三态（GUI 视图，无生命周期参数）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentModelState {
    /// 未设置，走默认规则。
    Default,
    /// 跟随主模型。
    InheritParent,
    /// 指定模型。
    Explicit {
        /// 供应商。
        provider: String,
        /// 模型。
        model: String,
        /// 思考档位（可空）。
        thought: Option<String>,
    },
}

/// 子代理模型覆盖来源（装配根实现；用户级配置目录，工作区之外）。
///
/// GUI 只消费三态行与执行重置，不自行读写文件系统（分层门禁）。
pub trait SubagentModelSource {
    /// 两个内置代理的三态（顺序固定为注册表顺序）。
    ///
    /// # Errors
    ///
    /// 配置读取或校验失败时返回 [`WhError`]（不伪造全默认）。
    fn rows(&self) -> Result<Vec<SubagentModelRow>, WhError>;

    /// 恢复全部默认（删除用户级设置文件）。
    ///
    /// # Errors
    ///
    /// 写入失败时返回 [`WhError`]。
    fn reset(&self) -> Result<(), WhError>;

    /// 把某内置代理设为默认态（T470；写回用户级设置文件）。
    ///
    /// # Errors
    ///
    /// 代理不在闭集或写入失败时返回 [`WhError`]。
    fn set_default(&self, _agent: &str) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该子代理模型来源不支持编辑（只读来源）",
        ))
    }

    /// 把某内置代理设为跟随主模型（与指定模型互斥）。
    ///
    /// # Errors
    ///
    /// 代理不在闭集或写入失败时返回 [`WhError`]。
    fn set_inherit_parent(&self, _agent: &str) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该子代理模型来源不支持编辑（只读来源）",
        ))
    }

    /// 把某内置代理设为指定模型（与跟随主模型互斥）。
    ///
    /// # Errors
    ///
    /// 代理不在闭集、标识为空或写入失败时返回 [`WhError`]。
    fn set_explicit(
        &self,
        _agent: &str,
        _provider: &str,
        _model: &str,
        _thought: Option<&str>,
    ) -> Result<(), WhError> {
        Err(WhError::invalid_state(
            "该子代理模型来源不支持编辑（只读来源）",
        ))
    }
}
