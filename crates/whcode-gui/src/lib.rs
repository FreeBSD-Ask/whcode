//! # whcode-gui
//!
//! 原生桌面 GUI（FR-711—FR-715、ADR-027；交互对等见 ADR-056）。
//!
//! 边界：
//! - 取数只经 [`whcode_app::view_source`] 的只读快照，**不触库**、不绕过应用服务（ADR-003）；
//! - 不内嵌任何浏览器引擎（ADR-026）；渲染由 `iced` 自绘，使用 **tiny-skia 软件光栅**，
//!   默认不创建 GPU 上下文（NFR-212、ADR-027）；
//! - 空闲不重绘：没有定时器与动画，重绘只由输入或窗口事件触发（FR-714）；
//! - 写命令与 LLM 对话（ADR-056）：经装配根注入的 [`CommandExecutor`] 与
//!   [`GuiLlmExecutor`]，语义与 TUI 三端一致——`run_turn` 同步等待完成（执行期间界面
//!   阻塞，与 TUI 同）；破坏性命令预览→确认两段式；执行器未接入时显式提示
//!   `not_supported`（不静默无响应）。
//!
//! 渲染纪律（§5.3）：帧路径只消费准备阶段生成的纯数据快照，不反序列化 JSON、不查询数据库。

pub mod main_window;
pub mod palette;
pub mod surface_map;

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use iced::futures::StreamExt;
use iced::futures::channel::mpsc;
use iced::futures::channel::oneshot;
use iced::keyboard::{Key, key};
use iced::widget::{
    button, column, container, mouse_area, pick_list, rich_text, row, scrollable, span, stack,
    text, text_input,
};
use iced::{
    Background, Border, Color, Element, Font, Length, Padding, Shadow, Size, Subscription, Task,
    Theme, window,
};
use whcode_app::SessionSort;
use whcode_app::commands::{CommandExecutor, FrontendCommand};
use whcode_app::diff_fold::{DiffRenderRow, fold_diff_lines};
use whcode_app::panels::{McpStatus, SubagentState};
use whcode_app::view_source::{
    CheckpointItem, PanelsSnapshot, SessionRow as ViewSessionRow, TaskRow as ViewTaskRow,
    VIEW_COUNT, ViewId, ViewSnapshot, ViewSource,
};
use whcode_domain::WhError;
use whcode_domain::i18n::{I18n, is_rtl_locale};

/// 窗口初始逻辑尺寸（与 FR-712 的预算口径一致）。
const WINDOW_SIZE: Size = Size::new(1200.0, 800.0);

/// 窗口图标（FR-765、ADR-061）：`assets/brand/logo.svg` 经
/// `.github/scripts/make-brand-assets.py` 派生的 64×64 原始 RGBA。
///
/// 用原始 RGBA 而不是 PNG：GUI 不为一张图标引入图像解码依赖（依赖最小化，NFR-215）。
const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../assets/brand/icon-64.rgba");
/// 图标边长（像素），与生成脚本的 `GUI_ICON_SIZE` 必须一致。
const WINDOW_ICON_SIZE: u32 = 64;

/// 内置字体子集（FR-716／ADR-028）：完整字体在 `assets/fonts/source`，
/// 这里只嵌入 `.github/scripts/subset-fonts.py` 生成的子集，避免整份 CJK 字体常驻。
const FONT_INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.subset.ttf");
const FONT_NOTO: &[u8] = include_bytes!("../assets/fonts/NotoSansCJKsc-Regular.subset.otf");
const FONT_JETBRAINS: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.subset.ttf");
const FONT_SARASA: &[u8] = include_bytes!("../assets/fonts/SarasaMonoSC-Regular.subset.ttf");

/// GUI 主题（六套：既有四套铁律精确色值 FR-612／FR-713；whcode 系 FR-739 为
/// GUI 间距（u16 形态，取自 `theme_tokens::spec`；1／3／5／7 为亚网格微调，允许字面量）。
const SP_0_5: u16 = whcode_domain::theme_tokens::spec::SPACE_0_5;
const SP_1: u16 = whcode_domain::theme_tokens::spec::SPACE_1;
const SP_1_5: u16 = whcode_domain::theme_tokens::spec::SPACE_1_5;
const SP_2: u16 = whcode_domain::theme_tokens::spec::SPACE_2;
const SP_2_5: u16 = whcode_domain::theme_tokens::spec::SPACE_2_5;
const SP_3: u16 = whcode_domain::theme_tokens::spec::SPACE_3;
const SP_4: u16 = whcode_domain::theme_tokens::spec::SPACE_4;

/// GUI 间距的 f32 形态（`spacing` 接受 `Into<Pixels>`，`Pixels: From<f32>`）。
const SPF_0_5: f32 = SP_0_5 as f32;
const SPF_1: f32 = SP_1 as f32;
const SPF_1_5: f32 = SP_1_5 as f32;
const SPF_2: f32 = SP_2 as f32;
const SPF_2_5: f32 = SP_2_5 as f32;
const SPF_3: f32 = SP_3 as f32;

/// GUI 字号（f32 形态，唯一取自 `theme_tokens::spec` 的七级体系）。
///
/// ADR-102 校准：此前散落 11／15／20 三个**不在七级内**的字面量，且改动 spec 常量
/// 不会生效。现统一为别名常量——改 spec 即全局生效，代码里不再出现字号字面量。
const FONT_XS: f32 = whcode_domain::theme_tokens::spec::UI_FONT_XS as f32;
const FONT_SM: f32 = whcode_domain::theme_tokens::spec::UI_FONT_SM as f32;
const FONT_CAPTION: f32 = whcode_domain::theme_tokens::spec::UI_FONT_CAPTION as f32;
const FONT_BASE: f32 = whcode_domain::theme_tokens::spec::UI_FONT_BASE as f32;
const FONT_LG: f32 = whcode_domain::theme_tokens::spec::UI_FONT_LG as f32;
const FONT_XL: f32 = whcode_domain::theme_tokens::spec::UI_FONT_XL as f32;

/// 字号缩放默认值（百分比；T445／FR-816）。
pub const FONT_SCALE_DEFAULT: u8 = 100;
/// 字号缩放下限（百分比）。
pub const FONT_SCALE_MIN: u8 = 80;
/// 字号缩放上限（百分比）。
pub const FONT_SCALE_MAX: u8 = 160;
/// 字号缩放步长（减／增按钮每次的跨度，结果夹紧在 [`FONT_SCALE_MIN`]..=[`FONT_SCALE_MAX`]）。
pub const FONT_SCALE_STEP: u8 = 10;

/// 2026-11-06 用户新增并批准冻结，色值源 `whcode_domain::theme_tokens`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuiTheme {
    /// 墨水屏日间：纯白底、纯黑字（残影最小）。
    EinkDay,
    /// 墨水屏夜间：纯黑底、纯白字。
    EinkNight,
    /// AMOLED 夜间：纯黑底、浅灰字（仅纯黑可关断 OLED 像素）。
    AmoledNight,
    /// 终端绿夜间：纯黑底（OLED 兼容纯黑）、荧光绿字（CRT P1 风格，#00FF00）。
    TerminalGreen,
    /// whcode 日间（FR-739，色值单一事实源 `theme_tokens`）。
    WhcodeDay,
    /// whcode 夜间（**默认**，2026-11-06 用户批准切换；ADR-057/FR-739）。
    #[default]
    WhcodeNight,
}

impl GuiTheme {
    /// 配置名（与 `ui.theme` 取值一致）。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::EinkDay => "eink-day",
            Self::EinkNight => "eink-night",
            Self::AmoledNight => "amoled-night",
            Self::TerminalGreen => "terminal-green",
            Self::WhcodeDay => "whcode-day",
            Self::WhcodeNight => "whcode-night",
        }
    }

    /// 按配置名解析；未知取值返回 `None`（调用方决定回退或报错）。
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "eink-day" => Some(Self::EinkDay),
            "eink-night" => Some(Self::EinkNight),
            "amoled-night" => Some(Self::AmoledNight),
            "terminal-green" => Some(Self::TerminalGreen),
            "whcode-day" => Some(Self::WhcodeDay),
            "whcode-night" => Some(Self::WhcodeNight),
            _ => None,
        }
    }

    /// 下一套主题（`t` 键循环；FR-713：切换不得要求重启；FR-739 后为六套）。
    #[must_use]
    const fn next(self) -> Self {
        match self {
            Self::EinkDay => Self::EinkNight,
            Self::EinkNight => Self::AmoledNight,
            Self::AmoledNight => Self::TerminalGreen,
            Self::TerminalGreen => Self::WhcodeDay,
            Self::WhcodeDay => Self::WhcodeNight,
            Self::WhcodeNight => Self::EinkDay,
        }
    }

    /// 背景色与前景色（精确 RGB）。既有四套保持铁律字面值；whcode 系从
    /// `whcode_domain::theme_tokens` 冻结值解析（FR-740 单一事实源）。
    #[must_use]
    pub fn colors(self) -> (Color, Color) {
        match self {
            Self::EinkDay => (Color::WHITE, Color::BLACK),
            Self::EinkNight => (Color::BLACK, Color::WHITE),
            Self::AmoledNight => (Color::BLACK, Color::from_rgb(0.902, 0.902, 0.902)),
            Self::TerminalGreen => (Color::BLACK, Color::from_rgb(0.0, 1.0, 0.0)),
            Self::WhcodeDay => whcode_colors(whcode_domain::theme_tokens::WHCODE_DAY),
            Self::WhcodeNight => whcode_colors(whcode_domain::theme_tokens::WHCODE_NIGHT),
        }
    }

    /// diff 增／删行色（T260／FR-622）：whcode 系取冻结终端调色板（与 whcode 同源
    /// `#1e8a3e`／`#e03131`、`#46bf72`／`#ff5c5c`）；既有四套没有冻结终端调色板，
    /// 两态回落前景色——不引入主题外颜色，状态仍由 `+`／`-` 前缀判定（ui-design §3）。
    #[must_use]
    pub fn diff_colors(self) -> (Color, Color) {
        match self {
            Self::WhcodeDay => {
                let palette = whcode_domain::theme_tokens::TERMINAL_DAY;
                (token_color(palette.green), token_color(palette.red))
            }
            Self::WhcodeNight => {
                let palette = whcode_domain::theme_tokens::TERMINAL_NIGHT;
                (token_color(palette.green), token_color(palette.red))
            }
            _ => {
                let (_, foreground) = self.colors();
                (foreground, foreground)
            }
        }
    }

    /// iced 主题：调色板全部映射到主题色，避免出现框架默认蓝。
    fn iced(self) -> Theme {
        let (background, foreground) = self.colors();
        Theme::custom(
            self.name(),
            iced::theme::Palette {
                background,
                text: foreground,
                primary: foreground,
                success: foreground,
                warning: foreground,
                danger: foreground,
            },
        )
    }

    /// 滚动条样式：轨道取背景色、滑块取前景色（FR-713：不引入主题外的灰色）。
    fn scrollbar(self) -> scrollable::Style {
        let (background, foreground) = self.colors();
        let rail = scrollable::Rail {
            background: Some(Background::Color(background)),
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(foreground),
                border: Border::default(),
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(background),
                border: Border::default(),
                shadow: Shadow::default(),
                icon: foreground,
            },
        }
    }
}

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
    #[allow(clippy::too_many_arguments)]
    fn run_with_progress(
        &self,
        session_id: &str,
        provider: &str,
        model: Option<&str>,
        thinking_level: Option<&str>,
        prompt: &str,
        request_id: &str,
        attachments: &[whcode_app::attachments::AttachmentSpec],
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
    inner: whcode_app::approval::InteractiveApprovals,
    tx: mpsc::Sender<Message>,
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
struct ToolCard {
    tool_call_id: String,
    tool_name: String,
    exec_id: String,
    /// 终态稳定名；`None` = 运行中（渲染时取 `gui.tool.running`）。
    state: Option<String>,
    output: Option<String>,
    error_code: Option<String>,
    duration_ms: Option<u64>,
    /// 工具输出被识别为 diff 时是否展开全文（默认折叠长上下文，与 side pane 同口径）。
    diff_expanded: bool,
}

/// 工具卡内联 diff 行数上限（T446；与 side pane 的 100 行同量级）。
const TOOL_DIFF_ROWS: usize = 120;

/// Activity 胶囊的详情行上限（展示有界；总数另注）。
const ACTIVITY_PANEL_ROWS: usize = 8;

/// Todo 胶囊的详情行上限（展示有界；总数另注）。
const TODO_PANEL_ROWS: usize = 8;

/// 当前批次的活动摘要（T462／FR-832）。
///
/// 口径：运行中＝无终态；失败＝终态带错误码或 `failed`／`timed_out`；停止＝`cancelled`
/// （只在详情展示，不进入胶囊数字）；其余终态计成功。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ActivitySummary {
    running: usize,
    succeeded: usize,
    failed: usize,
    stopped: usize,
}

impl ActivitySummary {
    /// 胶囊主数字：有运行项显示运行数，否则显示本批已结束数（成功＋失败）。
    fn primary(&self) -> Option<usize> {
        if self.running > 0 {
            Some(self.running)
        } else if self.succeeded + self.failed > 0 {
            Some(self.succeeded + self.failed)
        } else {
            None
        }
    }

    /// 是否有任何可展示状态（停止项单独存在时不算，胶囊隐藏）。
    fn is_visible(&self) -> bool {
        self.primary().is_some()
    }
}

fn activity_summary(cards: &[ToolCard]) -> ActivitySummary {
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
enum HistoryKind {
    Plain,
    Markdown,
}

fn history_role_kind(role: &str) -> HistoryKind {
    if role == "user" {
        HistoryKind::Plain
    } else {
        HistoryKind::Markdown
    }
}

/// 轮次导航 rail 是否显示（T464／FR-834）：至少两个可导航 query 且宽度达
/// [`RAIL_MIN_WIDTH`]；低于阈值隐藏且不预留占位。
fn rail_visible(width: f32, queries: usize) -> bool {
    queries >= 2 && width >= RAIL_MIN_WIDTH
}

/// 可导航 query 在历史中的下标（user 消息即一轮的起点）。
fn query_indexes(history: &[(String, String)]) -> Vec<usize> {
    history
        .iter()
        .enumerate()
        .filter(|(_, (role, _))| role == "user")
        .map(|(index, _)| index)
        .collect()
}

/// 第 `ordinal` 条用户消息正文（从 0 起；与 `edit_plan` 的用户消息序号同一口径）。
fn user_message(history: &[(String, String)], ordinal: usize) -> Option<&str> {
    history
        .iter()
        .filter(|(role, _)| role == "user")
        .nth(ordinal)
        .map(|(_, content)| content.as_str())
}

/// 单个导航条宽度：基准 8px；hover 峰值 24px，相邻两级 20.4px 与 15px。
fn rail_bar_width(index: usize, hovered: Option<usize>) -> f32 {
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
fn rail_offset(position: usize, queries: usize) -> f32 {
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
fn tool_diff_lines(output: &str) -> Option<Vec<whcode_app::view_source::DiffLine>> {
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
const MAX_TOOL_CARDS: usize = 20;

/// 侧栏会话列表上限（ADR-102 功能对齐）：侧栏只承载最近的一页，超出显示剩余计数，
/// 完整目录仍在「会话」视图——帧路径有界，不因会话数增长拖慢重绘。
const SIDEBAR_SESSION_ROWS: usize = 14;
/// 分屏窗格数上限（T443／FR-814）。
const MAX_PANES: u8 = 4;
/// 非焦点窗格预览条数上限（有界渲染；完整历史只在焦点窗格读取）。
const PANE_PREVIEW_ENTRIES: usize = 8;
/// 文件变更摘要条数上限（G2-03；有界）。
const FILE_CHANGES_LIMIT: usize = 8;
/// 通知队列容量（G2-03；有界，超出丢最旧）。
const NOTICE_QUEUE_CAP: usize = 8;
/// side pane 固定宽度（T443；与 whcode 右侧面板同量级）。
const SIDE_PANE_WIDTH: f32 = 340.0;
/// side pane 文件预览行数上限。
const SIDE_PREVIEW_LINES: usize = 200;
/// 文件树递归深度上限（懒加载，仅已展开路径）。
const SIDE_TREE_DEPTH: usize = 6;
/// 文件树一次渲染总行数上限。
const SIDE_TREE_ROWS: usize = 400;
/// 任务标签行数上限。
const SIDE_TASK_ROWS: usize = 100;
/// side pane 后台任务最多展示条数（有界）。
const SIDE_BACKGROUND_ROWS: usize = 8;
/// 每个后台任务收起时最多展示的输出尾部行数（有界）。
const SIDE_BACKGROUND_LINES: usize = 3;
/// 展开详情时最多展示的输出尾部行数（有界；来源尾部本身 ≤8 KiB）。
const SIDE_BACKGROUND_DETAIL_LINES: usize = 64;
/// side pane diff 标签渲染行数上限（有界）。
const SIDE_DIFF_ROWS: usize = 100;
/// 终端输出通道容量（ADR-114；读线程与 GUI 之间的有界背压）。
const TERMINAL_CHANNEL_CAP: usize = 16;
/// 终端输出缓冲行数上限（超出丢最旧并标记截断）。
const TERMINAL_BUFFER_LINES: usize = 500;
/// 终端标签单次渲染行数上限。
const TERMINAL_RENDER_LINES: usize = 200;
/// 终端输入行长度上限（字符）。
const TERMINAL_MAX_INPUT: usize = 4096;
/// 非焦点窗格单条消息渲染字符上限（防超长消息撑爆布局）。
const PANE_PREVIEW_CHARS: usize = 240;

/// 命令面板搜索框控件 id（T444／FR-815）：打开面板时把焦点交给它
/// （Check 516 判据之一：打开即焦点在搜索框）。
const PALETTE_INPUT_ID: &str = "whcode-palette-input";

/// 动态范围项（`#` 任务／`@` 文件）单次返回上限（有界；渲染另有 PALETTE_MAX_ROWS）。
const PALETTE_DYNAMIC_LIMIT: usize = 200;

/// 面板条目：静态命令，或 `#` 任务／`@` 文件动态范围项（T444 续／FR-815）。
#[derive(Debug, Clone)]
enum PaletteEntry {
    /// 注册表命令。
    Action(&'static palette::Action),
    /// 当前会话任务（展示行；确认后跳到任务视图）。
    Task { label: String },
    /// 工作区文件（相对路径）。
    File { path: String },
}
/// 命令面板可见行数上限（视图有界；超出经滚动条查看，不拉长主区）。
const PALETTE_MAX_ROWS: usize = 8;
/// 命令面板宽度（逻辑像素；whcode Command Center 为居中窄面板）。
const PALETTE_WIDTH: f32 = 560.0;

/// 读面详情／门禁摘要文本上限（ADR-091／FR-799）：事件详情与 Spec 门禁摘要各
/// 200 字符（与 TUI 事件详情的 `chars().take(200)` 同口径）；超出在字符边界截断
/// 并注明，不伪造完整内容。字段有界且无定时器（FR-714）。
const READ_DETAIL_TEXT_MAX: usize = 200;

/// 把详情／摘要文本裁到 `READ_DETAIL_TEXT_MAX` 字符（按字符边界，避免切断 UTF-8）；
/// 超出时附加截断注明，不伪造完整内容（ADR-091／FR-799）。
fn truncate_detail(text: &str) -> String {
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
enum OpMode {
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
    /// SDD 阶段推进（ADR-092／FR-800）：`spec.next`，无预览，输入为目标阶段
    /// （空＝沿状态机后继）；经命令门面执行。
    SpecNext,
    /// 人工强制越过门禁（ADR-092／FR-800）：`spec.force-advance`，两步——
    /// 先输入目标阶段冻结于 `to`，再输入必填 reason 后经门面执行。
    SpecForceAdvance { to: Option<String> },
    /// 启用运行时（ADR-092／FR-800 批 2）：`name` 由选中行冻结。
    RuntimeEnable { name: String },
    /// 停用运行时（ADR-092／FR-800 批 2）：`name` 由选中行冻结。
    RuntimeDisable { name: String },
    /// 登记本地 payload（ADR-092／FR-800 批 2）：`name` 冻结后输入
    /// `版本|哈希|本地路径` 三段（路径可含 `|` 取最后两段为哈希与路径）。
    RuntimeInstall { name: String },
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
enum CertWriteUiAction {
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
/// composer 的「@ 文件」用它列出候选路径并插入提示词；GUI 自身不遍历文件系统。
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

struct TerminalWake {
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

struct TerminalChannelState {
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
    channel: TerminalChannel,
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

pub trait ModelEditor {
    /// 追加一个模型并落盘；返回写入的配置文件路径。
    ///
    /// # Errors
    ///
    /// 名称重复、端点非法、凭据变量名为空（有鉴权协议）、文件不可写时返回可操作错误。
    fn add(&self, draft: &ModelDraft) -> Result<String, WhError>;
}

#[derive(Default)]
pub struct RunOptions {
    /// 主题（FR-612）。
    pub theme: GuiTheme,
    /// 工作区目录名（侧栏「项目」分区显示；whcode 侧栏同样按项目组织任务）。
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
    /// 工作区文件索引（「@ 文件」候选；`None` = 未接入，按钮显式禁用）。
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
enum ModelField {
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
enum FilePickerMode {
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
struct ComposerAttachment {
    /// 工作区相对路径（显示为文件名＋类别）。
    name: String,
    /// 分类（沿用 `whcode_app::media::AttachmentKind`，决定预览落点）。
    kind: whcode_app::media::AttachmentKind,
}

/// 附件候选面板单次命中上限（与 `@ 文件` 同源的有界 `FileIndex` 查询）。
const ATTACHMENT_PICKER_LIMIT: usize = 20;

/// 目标命令排队项（T447：运行时入队保序；回合结束后按 FIFO 执行）。
#[derive(Debug, Clone)]
enum PendingGoalCommand {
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
const GOAL_QUEUE_CAPACITY: usize = 8;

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
const PREVIEW_MAX_BYTES: usize = 256 * 1024;
/// 预览渲染行数上限（视图有界；超出以省略行标注）。
const PREVIEW_RENDER_LINES: usize = 400;

/// 界面偏好（T445／FR-816）：只放非敏感、可逆的展示选项；不存凭据与路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiPreferences {
    /// 主题；`None` = 沿用配置默认（不写用户偏好）。
    pub theme: Option<GuiTheme>,
    /// 字号缩放百分比（T445）；缺省字段按 [`FONT_SCALE_DEFAULT`] 处理。
    pub font_scale: u8,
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

    /// 校验偏好（T445）：字号越界显式报错，不静默夹紧。
    ///
    /// # Errors
    ///
    /// `font_scale` 不在 [`FONT_SCALE_MIN`]..=[`FONT_SCALE_MAX`] 内时返回 [`WhError`]。
    pub fn validate(&self) -> Result<(), WhError> {
        if Self::font_scale_in_range(self.font_scale) {
            Ok(())
        } else {
            Err(WhError::invalid_state(format!(
                "界面偏好字号越界：{}（允许 {FONT_SCALE_MIN}..={FONT_SCALE_MAX}）",
                self.font_scale
            )))
        }
    }
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: None,
            font_scale: FONT_SCALE_DEFAULT,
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

/// 设置面板自动化任务行的展示上限（T450／FR-821；与 `automation::MAX_TASKS` 同值）。
pub const MAX_AUTOMATION_ROWS: usize = 16;

/// 一条定时任务的只读展示行（T450／FR-821）。
///
/// 只放 `id`、启用位、间隔、空闲门控、重试上限与「是否带提示」——**不含提示正文**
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
enum SubagentEdit {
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

/// side pane 标签（T443）：文件树、任务与会话 diff，共享右侧面板。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidePaneTab {
    /// 工作区文件树（懒加载）。
    Files,
    /// 当前会话任务。
    Tasks,
    /// 当前会话 diff（只读、有界）。
    Diff,
    /// 管道式 shell 终端（ADR-114）。
    Terminal,
    /// 后台 shell 任务（FR-814／T443）：只读状态与有界尾部。
    Bash,
}

/// 界面消息（按键、窗口事件与控件回调产生；无定时器）。
#[derive(Debug, Clone)]
enum Message {
    SelectView(ViewId),
    /// 从会话详情返回项目视图（T465 二级顶栏；清除选中并回到会话列表）。
    BackToProject,
    /// ADR-102：顺序切换视图（`Tab` 前进、`Shift+Tab` 后退），免记数字键。
    CycleView(i32),
    NextSession,
    /// ADR-102 功能对齐：点击侧栏任务行直接选中该会话并进入对话（whcode 行为）。
    SelectSession(usize),
    PrevSession,
    Refresh,
    CycleTheme,
    Resized(Size),
    // —— 对话（ADR-056）——
    /// 剖面名输入。
    ChatProviderChanged(String),
    /// 模型选择（T469／FR-839；取值来自当前剖面的模型目录）。
    ChatModelChanged(String),
    /// 思考档位选择（T469／FR-839；`None` = 自动，由协议层取模型默认档位）。
    ChatThinkingChanged(Option<String>),
    /// 提示词输入。
    ChatInputChanged(String),
    /// 复制一段文本到剪贴板（T464／FR-834：用户消息的复制入口）。
    CopyText(String),
    /// `$` 技能 mention 选择（T449／FR-820）：把末尾 `$query` 替换为 `$name `。
    SkillMentionPick(String),
    /// 提交一轮对话（Phase 2：后台线程执行 `run_turn_with_progress`，界面不冻结）。
    ChatSubmit,
    /// turn 完成（后台线程 → oneshot → `Task::stream` 送达；`turn_running` 解除）。
    ChatDone(Result<String, WhError>),
    /// 流式进度（累计块数；有损——通道满即丢弃）。
    ChatProgress(u64, String),
    /// 取消正在运行的调用（按请求 ID）。
    ChatCancel,
    /// 工具调用信号（T256／FR-743）：turn 运行期间经有界通道送达（丢帧可接受）。
    ToolSignal(whcode_app::turn::TurnSignal),
    /// 待审批请求（T256／FR-745）：turn 线程阻塞等待，界面给出四态决定。
    ApprovalPending(whcode_domain::approval::ApprovalRequest),
    /// 界面决定：四态之一（本回合／仅本次／记住规则／拒绝）。
    ApprovalDecide(whcode_domain::approval::ApprovalAnswer),
    // —— 会话/任务/清理操作（ADR-056）——
    /// 操作面板输入（标题／任务 ID）。
    OpInputChanged(String),
    /// 模型目录（T393／llm.models）：拉取剖面×模型摘要显示在对话视图。
    ShowModels,
    /// 技能目录（T449／FR-820）：`/skills` 只读列出工作区技能，不执行、不发送。
    ShowSkills,
    // —— 添加模型（ADR-102 修正：让「添加模型」在界面上真实存在）——
    /// 打开添加模型表单。
    OpenModelForm,
    /// 关闭添加模型表单（不写文件）。
    CloseModelForm,
    /// 表单文本字段变更（名称／端点／模型／密钥变量名）。
    ModelFieldChanged(ModelField, String),
    /// 表单协议变更（openai／anthropic／gemini／ollama／cohere）。
    ModelProtocolChanged(String),
    /// 保存模型（写配置文件；失败显式提示原因）。
    SaveModel,
    // —— @ 文件（ADR-102 功能对齐）——
    /// 打开文件候选面板（列出工作区文件）。
    OpenFilePicker,
    /// 切换计划模式（ADR-102 composer 切换器；读 `snapshot.plan_active` 取反）。
    /// T447：退出计划模式需人工确认（进入无需确认）。
    PlanToggle,
    /// T447：确认退出计划模式（写操作恢复）。
    PlanExitConfirm,
    /// 风险确认后启用 yolo 权限模式（T442／FR-813）。
    YoloEnableConfirm,
    /// 任务视图在“按状态／按时间线”分组间切换（T442／FR-813）。
    TaskGroupToggle,
    /// 展开／收起某个后台任务的输出详情（FR-814／T443；同一任务再按即收起）。
    BackgroundExpand(String),
    /// 取消启用 yolo（保持 ask）。
    YoloEnableCancel,
    /// T447：取消退出，保持计划模式。
    PlanExitCancel,
    /// 文件候选的过滤词变更。
    FileQueryChanged(String),
    /// 把候选路径插入提示词末尾。
    InsertFile(String),
    /// 关闭文件候选面板。
    CloseFilePicker,
    // —— 附件选择面板（T463／FR-833）——
    /// 打开附件选择面板（候选与 `@ 文件` 同源，未接入索引时显式提示）。
    OpenAttachmentPicker,
    /// 附件候选的过滤词变更。
    AttachmentQueryChanged(String),
    /// 把候选路径加入附件（按文件数上限拒绝，可读反馈走 i18n 键）。
    AttachmentAdd(String),
    /// 拖拽文件到窗口（T463）：按工作区根归一为相对路径后加入附件。
    AttachmentDropped(std::path::PathBuf),
    /// 从 Composer 移除指定序号的附件。
    AttachmentRemove(usize),
    /// 打开附件预览（T463）：按预览落点路由；不可预览或未接入时显式反馈。
    AttachmentPreview(usize),
    /// 关闭附件选择面板。
    CloseAttachmentPicker,
    /// 打开文件预览候选（T446：同一候选源，选中后只读预览，不插入提示词）。
    OpenPreviewPicker,
    /// 关闭文件预览面板。
    ClosePreview,
    /// diff 视图：展开全部上下文／恢复折叠（T446 G3-04）。
    ToggleDiffFold,
    /// 置顶／取消置顶当前选中会话（T442／FR-813；经 FrontendCommand）。
    TogglePin,
    /// 标记当前选中会话已读／未读（T442／FR-813；读写游标，可撤销）。
    ToggleRead,
    /// 窗口关闭请求：先保存草稿再关闭（T442／FR-813）。
    WindowClose(window::Id),
    /// 打开辅助主视图（自动化／插件市场；T479／FR-849）。
    OpenAux(main_window::AuxView),
    /// 从辅助主视图返回工作区视图（T479）。
    CloseAux,
    /// 自绘窗控：最小化主窗口（T479；无边框窗口下使用，当前窗口有系统装饰）。
    WindowMinimize,
    /// 自绘窗控：最大化／还原主窗口（T479）。
    WindowToggleMaximize,
    /// 自绘窗控：请求关闭主窗口（T479；与 [`Message::WindowClose`] 同一保存路径）。
    WindowControlsClose,
    /// 拖动主视图顶栏（T479；仅无边框窗口的拖动区触发）。
    WindowDrag,
    /// 主视图顶栏的帮助提示展开／收起（T479）。
    AuxHelpToggle,
    /// 设置分屏窗格数（T443／FR-814；1—4）。
    PaneCount(u8),
    /// 聚焦指定窗格（T443／FR-814）。
    PaneFocus(u8),
    /// 把会话分配给指定窗格（T443／FR-814；窗格内切换，不移动焦点）。
    PaneSelect(u8, Option<String>),
    /// 关闭指定窗格（T443／FR-814；至少保留一个；不停止会话）。
    PaneClose(u8),
    /// 焦点移到下一窗格（T443／FR-814）。
    FocusNextPane,
    /// 工具卡内联 diff 展开／折叠（T446；按 tool_call_id 定位卡片）。
    ToolDiffToggle(String),
    /// 设置面板：切换到指定主题并持久化（T445）。
    ThemeSet(GuiTheme),
    /// 设置面板：恢复默认外观（撤销偏好）。
    SettingsReset,
    /// 设置面板：重新查询字体安装状态。
    FontsRefresh,
    /// 设置面板：重新查询工作区 Hook 状态（T445／FR-816；只读）。
    HooksRefresh,
    /// 设置面板：显式信任指定 Hook 并持久化（T449／FR-820；写操作，经 `HooksSource`）。
    HookTrust(String),
    /// 设置面板：撤销指定 Hook 的持久信任（T449／FR-820；写操作，经 `HooksSource`）。
    HookRevoke(String),
    /// 设置面板：重新查询工作区定时任务（T450／FR-821；只读，不调度）。
    AutomationRefresh,
    /// 设置面板：重新查询子代理模型覆盖三态（T470／FR-840；读用户级配置）。
    SubagentRefresh,
    /// 设置面板：恢复子代理模型覆盖为全部默认（T470／FR-840；写用户级配置）。
    SubagentReset,
    /// 设置面板：把某内置代理设为默认态（T470）。
    SubagentSetDefault(String),
    /// 设置面板：把某内置代理设为跟随主模型（T470）。
    SubagentSetInherit(String),
    /// 设置面板：打开某内置代理的“指定模型”表单（T470）。
    SubagentFormOpen(String),
    /// 设置面板：指定模型表单字段变更（T470）。
    SubagentFormField(SubagentFormField, String),
    /// 设置面板：保存指定模型表单（T470；写入用户级配置）。
    SubagentFormSave,
    /// 设置面板：取消指定模型表单（T470）。
    SubagentFormCancel,
    /// 设置面板：字号减小（步长 10，夹在 80..=160；T445／FR-816）。
    FontScaleDecrease,
    /// 设置面板：字号增大（步长 10，夹在 80..=160；T445／FR-816）。
    FontScaleIncrease,
    /// 设置面板：字号恢复默认（=100；撤销偏好）。
    FontScaleReset,
    /// 预览面板：以系统默认应用打开当前预览文件（T446 G3-03；仅白名单类型）。
    PreviewOpen,
    /// 打开操作面板（新建／重命名；破坏性命令先进入预览态）。
    OpStart(OpMode),
    /// 破坏性命令：先预览（confirm=false，不写库）。
    OpPreview,
    /// 破坏性命令：确认执行（confirm=true）。
    OpConfirm,
    /// 关闭操作面板（不执行任何写操作）。
    OpCancel,
    /// 任务重试（按下标索引 `snapshot.tasks`）。
    TaskRetry(usize),
    /// 任务中止（按下标索引）。
    TaskAbort(usize),
    /// 查看任务检查点（按下标索引 `snapshot.tasks`；FR-748）。
    TaskCheckpoints(usize),
    // —— B4 高级面板（T258、FR-749／750／751）——
    /// 打开／关闭高级面板（`s` 键；打开时在准备阶段取数）。
    TogglePanels,
    /// 重新读取面板数据（面板内刷新；不触库以外的副作用）。
    RefreshPanels,
    /// 撤销一条本地审批规则（工具稳定名）。
    RevokeRule(String),
    // —— 侧栏（B2，FR-746）——
    /// 侧栏搜索词（标题/ID/阶段子串，本地过滤，不触库）。
    SessionFilterChanged(String),
    /// 内容检索词（T319／FR-780：按消息正文检索，经数据源命令）。
    ContentSearchChanged(String),
    /// 执行内容检索（输入框回车或按钮）。
    ContentSearchSubmit,
    /// 侧栏排序键（最近活跃/创建/标题）。
    SessionSortChanged(SessionSort),
    /// 侧栏翻页（T442／G2-06；-1 上一页，1 下一页）。
    SessionPage(i32),
    /// 打开任务草稿（T442／G2-06；未持久 pane，首发晋升）。
    OpenDraft,
    /// 关闭任务草稿（T442／G2-06；不删除任何会话）。
    CloseDraft,
    /// 展开／收起右侧 side pane（T443）。
    ToggleSidePane,
    /// 切换 side pane 标签（T443）。
    SideTab(SidePaneTab),
    /// 展开／收起文件树目录（T443；懒加载）。
    SideToggleDir(String),
    /// 重新加载文件树根（T443）。
    SideReload,
    /// side pane 打开文件（T443；只读预览）。
    SideFileOpen(String),
    /// 关闭 side pane（T443）。
    SideClose,
    /// 展开／收起 Changes 浮层（T465／FR-835；只读快照，不触库）。
    ChangesToggle,
    /// 关闭 Changes 浮层。
    ChangesClose,
    /// 在系统默认应用打开变更文件（T465／FR-835；不内嵌浏览器）。
    ChangesOpenFile(String),
    /// 复制变更文件的相对路径引用（T465／FR-835）。
    ChangesCopyPath(String),
    /// 刷新工作区顶栏状态（T465／FR-835；显式刷新，无定时器）。
    WorkspaceStatusRefresh,
    /// 展开／收起顶部 Git 浮层（T465 续；条目只读，暂存／提交走写面）。
    GitToggle,
    /// 关闭顶部 Git 浮层。
    GitClose,
    /// 暂存／取消暂存一条路径（T465／FR-835；写面，审计先于执行）。
    GitStageToggle {
        path: String,
        stage: bool,
    },
    /// Git 提交说明输入变化。
    GitCommitInputChanged(String),
    /// 准备提交：校验说明进入确认态（不执行）。
    GitCommitPrepare,
    /// 确认提交（审计→`git commit -F -`→刷新状态）。
    GitCommitConfirm,
    /// 取消提交确认（保留输入）。
    GitCommitCancel,
    /// 分享预检：材料计数与确认令牌（T474／FR-844；不写盘）。
    SharePlanStart,
    /// 确认导出（携带预检令牌；材料变化即拒绝）。
    ShareConfirm,
    /// 取消分享（不生成包、无残留）。
    ShareCancel,
    /// 撤销预检：校验已导出包并给确认令牌（T474／FR-844；不删除）。
    ShareRevokeStart,
    /// 确认撤销（携带预检令牌；令牌不符即拒绝且不删除）。
    ShareRevokeConfirm,
    /// 取消撤销（保留已导出包）。
    ShareRevokeCancel,
    /// 收起／展开侧栏（T479；收起时主区占满，主视图顶栏让出安全区）。
    SidebarToggle,
    /// 展开／收起 Activity 胶囊详情（T462／FR-832；只读工具卡快照）。
    ActivityToggle,
    /// 关闭 Activity 详情。
    ActivityClose,
    /// 展开／收起 Todo 胶囊详情（T462／FR-832；只读待办快照）。
    TodoToggle,
    /// 关闭 Todo 详情。
    TodoClose,
    /// 轮次导航 rail 悬停（T464／FR-834；`None` = 离开）。
    RailHover(Option<usize>),
    /// 跳转到第 n 个 query（按相对偏移滚动）。
    RailJump(usize),
    /// 开始编辑第 n 条用户消息（预填草稿并显示编辑状态条）。
    EditStart(usize),
    /// 取消编辑（不发送、不写库）。
    EditCancel,
    /// 切换“编辑时同时重置文件”（T463／FR-833；默认关闭）。
    EditResetToggle,
    /// 终端行输入变更（ADR-114）。
    TerminalInputChanged(String),
    /// 终端执行当前行（ADR-114）。
    TerminalSubmit,
    /// 终端输出事件（订阅流交付；ADR-114）。
    TerminalOutput(TerminalEvent),
    /// 是否展示归档分段（含归档时活跃在前、归档在后）。
    SessionArchivedToggled(bool),
    /// Esc：有面板时取消面板，否则退出。
    EscapeKey,
    // —— ADR-091／FR-799 读面详情——
    /// 事件详情（按 `snapshot.events` 下标；`e` 键，经 `ViewSource::event_detail`）。
    EventDetail(usize),
    /// Spec 门禁摘要（`v`／`z`／`o`；`kind` 取 validate／analyze／converge）。
    SpecGate(&'static str),
    // —— ADR-092／FR-800 批 2 运行时视图——
    /// 选中运行时行（按下标索引 `runtime_entries`）；随后读取其状态（probe=false）。
    RuntimeSelect(usize),
    // —— 命令面板与快捷键（T444／FR-815）——
    /// 平台主修饰键／Alt 组合键（`Ctrl+K` 等）；按注册表生效绑定派发。
    Shortcut(palette::Shortcut),
    /// 命令面板查询词。
    PaletteQueryChanged(String),
    /// 命令面板范围筛选（`All` ＋ 六来源）。
    PaletteScope(palette::Scope),
    /// 命令面板选中上／下移（`-1`／`+1`，循环）。
    PaletteMove(i32),
    /// 执行当前选中命令（Enter）。
    PaletteConfirm,
    /// 鼠标点选并执行指定行（下标对当前过滤结果）。
    PaletteRun(usize),
    /// 关闭命令面板（Esc／再按一次面板快捷键）。
    PaletteClose,
    /// 字符键（门控在 update：对话视图／操作面板打开时忽略全局快捷键）。
    Key(char),
}

/// 应用状态：只读快照 + 交互状态（对话与写操作，ADR-056）。
struct State {
    source: Rc<dyn ViewSource>,
    texts: I18n,
    /// 主题（同时用于 iced 主题与滚动条样式）。
    theme: GuiTheme,
    /// 字号缩放百分比（T445／FR-816）：默认 100，范围 80..=160。
    font_scale: u8,
    view: ViewId,
    /// 会话选择位置（`None` = 未选择）。
    selected: Option<usize>,
    /// 任务草稿（T442／G2-06）：草稿 pane 未持久，首次发送晋升为正式会话。
    draft_active: bool,
    /// 会话 ID清单（准备层给出，`j`/`k` 在其中移动）。
    session_ids: Vec<String>,
    /// 当前视图快照。
    snapshot: ViewSnapshot,
    /// 当前窗口逻辑尺寸（状态栏显示，FR-712 口径）。
    size: Size,
    /// 写命令执行器（`None` = 装配未接入，写操作显式提示）。
    executor: Option<Rc<dyn CommandExecutor>>,
    /// LLM 执行器（`None` = 装配未接入，对话显式提示）。`Arc`：ChatSubmit 时克隆进
    /// 后台线程（Phase 2）。
    llm: Option<std::sync::Arc<dyn GuiLlmExecutor>>,
    /// turn 运行中（后台线程持有连接锁）：期间除进度/完成/窗口事件外的一切交互
    /// 冻结在当前画面（数据锁被占用，冻结优于阻塞等待）。
    turn_running: bool,
    /// 当前 turn 的预生成请求 ID（ADR-087 修订）：取消按钮直达执行器，不再从
    /// 完成摘要反解析；完成后随 ChatDone 复位。
    active_request_id: Option<String>,
    /// 当前 turn 的累计块数（进度回调经有损通道送达）。
    chat_progress: u64,
    /// 当前 turn 的流式正文缓冲（FR-741 逐块增量呈现；有界——
    /// `CHAT_STREAMING_CAP_BYTES` 截断，turn 输出预算 1 MiB 为天然上界）。
    chat_streaming: String,
    /// 对话历史缓存（FR-741：提交前与完成后各刷新一次——turn 运行期间连接锁
    /// 被后台线程持有，**不得**触库读历史；缓存渲染另有条数封顶）。
    chat_history: Vec<(String, String)>,
    /// 对话视图：剖面名（默认取执行器剖面清单首项）。
    chat_provider: String,
    /// 对话视图：模型覆盖（T469／FR-839；`None` = 剖面默认模型）。
    chat_model: Option<String>,
    /// 对话视图：思考档位（T469／FR-839；`None` = 自动，由协议层取模型默认档位）。
    chat_thinking: Option<String>,
    /// 剖面模型目录缓存（T469／FR-839；`None` = 未读取或读取失败，错误另存）。
    chat_catalogue: Option<Vec<whcode_app::llm::ProfileCatalogue>>,
    /// 模型目录读取失败文案（未接线／剖面不可用时显式，不伪造目录）。
    chat_catalogue_error: Option<String>,
    /// 对话视图：提示词输入。
    chat_input: String,
    /// 草稿归属会话（T442）：切换会话时据此保存／恢复，避免把 A 的草稿写给 B。
    draft_owner: Option<String>,
    /// 上次已持久化的草稿内容；与当前输入相同则跳过写入（避免每次切换都留审计）。
    draft_saved: Option<String>,
    /// 当前会话文件变更摘要（T442／G2-03；最近 N 条，按路径聚合）。
    file_changes: Option<Vec<(String, i64)>>,
    /// 当前会话待办快照（T462／FR-832；最近一次整表替换，有界）。
    todos: Option<whcode_app::todo::TodoView>,
    /// Todo 胶囊详情是否展开（T462／FR-832；只读快照）。
    todo_open: bool,
    /// Changes 浮层是否展开（T465／FR-835；消费既有只读快照，不另开查询）。
    changes_open: bool,
    /// 顶部 Git 浮层是否展开（T465 续；列出 porcelain 变更条目，只读）。
    git_open: bool,
    /// 分享来源（T474／FR-844；`None` = 未接入）。
    share_source: Option<Rc<dyn ShareSource>>,
    /// 分享预检结果（材料计数、降级摘要与确认令牌；`None` = 未预检）。
    share_plan: Option<whcode_app::share::SharePlan>,
    /// 分享反馈（预检失败、导出结果或未接入说明）。
    share_status: Option<String>,
    /// 最近一次成功导出的工作区相对路径（撤销入口据此定位；`None` = 本次会话未导出）。
    share_last_out: Option<String>,
    /// 撤销预检结果（`None` = 未预检；撤销确认后清空）。
    share_revoke: Option<whcode_app::share::ShareRevokePlan>,
    /// Activity 胶囊详情是否展开（T462／FR-832；只读工具卡快照）。
    activity_open: bool,
    /// 轮次导航 rail 当前悬停的 query 序号（T464／FR-834；只影响条宽）。
    rail_hover: Option<usize>,
    /// 正在编辑的用户消息序号（从 0 起；`None` = 普通发送；T464／FR-834）。
    editing_user: Option<usize>,
    /// 编辑时是否同时重置被回退轮次改过的文件（T463／FR-833；默认只回退对话）。
    edit_reset_files: bool,
    /// 有界通知队列（T442／G2-03；最多 8 条，超出丢最旧）。
    notices: std::collections::VecDeque<(String, String)>,
    /// 当前 turn 的会话（完成通知路由用）。
    active_turn_session: Option<String>,
    /// 分屏窗格数（T443／FR-814；1—4）。
    pane_count: u8,
    /// 焦点窗格（0 起；`< pane_count`）。
    pane_focus: u8,
    /// 各窗格会话（固定 4 槽，只有前 `pane_count` 个有效）。
    pane_sessions: [Option<String>; 4],
    /// 各窗格宽度比例（与 `pane_count` 对应槽有效）。
    pane_widths: [f32; 4],
    /// 非焦点窗格的对话预览缓存（每窗格至多 `PANE_PREVIEW_ENTRIES` 条）。
    pane_previews: [Vec<(String, String)>; 4],
    /// 模型目录摘要（T393／llm.models；`None`＝未请求）。
    model_status: Option<String>,
    /// 对话视图：最近一次结果摘要或错误（不复制模型正文）。
    chat_last: Option<String>,
    /// 操作面板模式（`None` = 关闭）。
    op_mode: Option<OpMode>,
    /// 操作面板输入（标题／任务 ID）。
    op_input: String,
    /// 操作面板反馈行（预览结果或错误）。
    op_feedback: Option<String>,
    /// 侧栏搜索词（FR-746；本地过滤，不触库）。
    session_filter: String,
    /// 侧栏分页序号（T442／G2-06；每页 `SIDEBAR_SESSION_ROWS` 条，数据源本身有上限）。
    session_page: usize,
    /// 内容检索词（T319／FR-780；经数据源命令，最新命中优先）。
    content_query: String,
    /// 内容检索命中（有界：默认 20 条；检索失败时清空并写状态行）。
    content_hits: Vec<whcode_app::ContentHit>,
    /// 内容检索状态行（错误或计数摘要；`None` = 无）。
    content_status: Option<String>,
    /// 侧栏排序键。
    session_sort: SessionSort,
    /// 是否展示归档分段。
    session_show_archived: bool,
    /// 未过滤的会话行（目录视图的原始集合；过滤/排序只作用于快照副本）。
    all_sessions: Vec<ViewSessionRow>,
    /// 侧栏常驻会话目录（ADR-102 功能对齐）：过滤＋排序后的结果，任何视图下都在，
    /// 与主区当前快照解耦——whcode 的侧栏任务列表同样常驻。
    sidebar_sessions: Vec<ViewSessionRow>,
    /// 工作区目录名（侧栏「项目」分区；空串表示装配未提供）。
    workspace_name: String,
    /// 工作区根目录（T463 拖拽附件归一化；`None` = 未注入，拖拽显式拒绝）。
    workspace_root: Option<std::path::PathBuf>,
    /// 工作区 Git 状态（T465／FR-835；显式刷新，`None` = 尚未取得）。
    workspace_status: Option<whcode_app::workspace::WorkspaceStatus>,
    /// 工作区状态失败原因（未接线或进程失败；与快照互斥）。
    workspace_status_error: Option<String>,
    /// Git 提交说明输入（T465／FR-835；提交确认后清空）。
    git_commit_message: String,
    /// 已校验待确认的提交说明（`Some` = 确认态；不等于输入即重新准备）。
    git_commit_confirm: Option<String>,
    /// Git 写面反馈（暂存／提交结果或失败原因）。
    git_write_status: Option<String>,
    /// 模型配置写面（`None` = 未接入，保存时显式提示）。
    model_editor: Option<Rc<dyn ModelEditor>>,
    /// 添加模型表单（`Some` = 表单打开）。
    model_form: Option<ModelDraft>,
    /// 表单反馈（保存成功路径或失败原因）。
    model_form_status: Option<String>,
    /// 工作区文件索引（`None` = 未接入）。
    file_index: Option<Rc<dyn FileIndex>>,
    /// 文件候选面板：过滤词与命中（`Some` = 面板打开）。
    file_picker: Option<(String, Vec<String>)>,
    /// 候选面板用途：插入提示词或只读预览。
    file_picker_mode: FilePickerMode,
    /// Composer 附件（T463／FR-833；有界，最多 `whcode_app::media::MAX_ATTACHMENTS`）。
    attachments: Vec<ComposerAttachment>,
    /// 附件选择面板：过滤词与候选路径（`Some` = 面板打开）。
    attachment_picker: Option<(String, Vec<String>)>,
    /// 附件操作反馈行（超限拒绝／未接入；`None` = 无反馈）。
    attachment_feedback: Option<String>,
    /// 工作区文件只读预览（T446；`None` = 未打开或未接入）。
    file_previewer: Option<Rc<dyn FilePreviewer>>,
    /// 工作区文件树（T443 side pane）。
    workspace_tree: Option<Rc<dyn WorkspaceTree>>,
    /// 右侧面板是否展开。
    side_pane_open: bool,
    /// 右侧面板活动标签。
    side_tab: SidePaneTab,
    /// 已加载目录（key = 相对目录；空串为根）。
    tree_entries: std::collections::BTreeMap<String, FileTreeListing>,
    /// 已展开目录。
    tree_expanded: std::collections::BTreeSet<String>,
    /// 文件树状态行（加载失败等；成功时清空）。
    tree_status: Option<String>,
    /// side pane 内的文件预览（与对话区预览独立）。
    side_preview: Option<FilePreview>,
    /// side pane 任务标签的只读快照（选中会话变化时重取）。
    side_tasks: Vec<whcode_app::view_source::TaskRow>,
    /// 任务视图是否按时间线分组（false＝按状态；T442／FR-813）。
    task_timeline: bool,
    /// 已展开详情的后台任务 id（`None`＝全部收起）。
    background_expanded: Option<String>,
    /// 后台 shell 任务行与最近一次读取错误（FR-814／T443）。
    background_tasks: Vec<BackgroundTaskRow>,
    background_error: Option<String>,
    background_source: Option<Rc<dyn BackgroundTaskSource>>,
    /// side pane diff 标签的行（选中会话变化时重取；渲染层再有界）。
    side_diff: Vec<whcode_app::view_source::DiffLine>,
    /// 终端宿主（ADR-114；`None` = 未接入）。
    terminal_host: Option<Rc<dyn TerminalHost>>,
    /// 当前终端会话（单会话上限；关闭标签或重载时回收）。
    terminal_session: Option<Box<dyn TerminalSession>>,
    /// 终端输出通道（订阅身份；关闭后置 `None`）。
    terminal_channel: Option<TerminalChannel>,
    /// 终端输出行（有界环形，渲染再有界）。
    terminal_lines: VecDeque<String>,
    /// 终端输出是否已截断。
    terminal_truncated: bool,
    /// 终端状态行（未接入／启动失败／进程退出；显式，不伪造）。
    terminal_status: Option<String>,
    /// 终端行输入。
    terminal_input: String,
    /// 当前预览（路径／内容／截断标记；`Some` = 面板打开）。
    preview: Option<FilePreview>,
    /// 预览错误行（读取失败原因；`None` = 无）。
    preview_status: Option<String>,
    /// 目标命令待执行队列（T447／FR-818）：运行中按提交顺序排队，回合结束后依次执行；
    /// 容量 [`GOAL_QUEUE_CAPACITY`]，满则显式拒绝（不静默丢弃）。
    pending_goal: VecDeque<PendingGoalCommand>,
    /// 计划模式退出确认（T447：退出需人工确认；`false` = 无待确认）。
    plan_exit_pending: bool,
    /// 权限模式切到 yolo 的风险确认待决（确认前不执行，可取消）。
    yolo_pending: bool,
    /// diff 是否展开全部上下文（T446 G3-04；默认折叠，仅变更与邻近上下文可见）。
    diff_expanded: bool,
    /// 界面偏好读写（T445；`None` = 未接入）。
    settings: Option<Rc<dyn SettingsStore>>,
    /// 偏好保存反馈（成功后路径或失败原因；`None` = 无）。
    settings_status: Option<String>,
    /// 字体状态来源与上次查询结果（T445；`None` = 未接入／未查询）。
    fonts_source: Option<Rc<dyn FontsSource>>,
    fonts: Option<Vec<FontRow>>,
    /// 字体查询反馈（错误或未接入说明）。
    fonts_status: Option<String>,
    /// 工作区 Hook 状态来源与上次查询结果（T445／FR-816；`None` = 未接入／未查询）。
    hooks_source: Option<Rc<dyn HooksSource>>,
    hooks: Option<Vec<HookStatusRow>>,
    /// Hook 查询反馈（错误或未接入说明）。
    hooks_status: Option<String>,
    /// 工作区自动化任务来源与上次查询结果（T450／FR-821；`None` = 未接入／未查询）。
    automation_source: Option<Rc<dyn AutomationSource>>,
    automation_tasks: Option<Vec<AutomationTaskRow>>,
    /// 自动化任务查询反馈（错误或未接入说明）。
    automation_status: Option<String>,
    /// 辅助主视图（自动化／插件市场；T479／FR-849）：`None`＝工作区视图。
    aux_view: Option<main_window::AuxView>,
    /// 主视图顶栏帮助提示是否展开（T479）。
    aux_help: bool,
    /// 主视图顶栏配置（窗控风格由装配根注入；当前窗口有系统装饰，故不画自绘窗控）。
    main_chrome: main_window::Chrome,
    /// 侧栏是否收起（T479；收起后主区占满，顶栏左侧让出安全区）。
    sidebar_collapsed: bool,
    /// 子代理模型覆盖来源与上次查询结果（T470／FR-840；`None` = 未接入／未查询）。
    subagent_source: Option<Rc<dyn SubagentModelSource>>,
    subagent_rows: Option<Vec<SubagentModelRow>>,
    /// 子代理模型覆盖的来源反馈（错误、未接入或重置结果）。
    subagent_status: Option<String>,
    /// 指定模型表单（T470；`None` = 关闭）。
    subagent_form: Option<SubagentForm>,
    /// 最近一次查看的检查点（FR-748；空＝尚未查看）。
    checkpoints: Vec<CheckpointItem>,
    /// 检查点所属任务。
    checkpoint_task: Option<String>,
    /// 工具卡（T256／FR-743）：本次对话期间的调用状态（有界，旧卡先移除）。
    tool_cards: Vec<ToolCard>,
    /// 当前待审批请求（T256／FR-745；`None` = 无）。
    approval: Option<whcode_domain::approval::ApprovalRequest>,
    /// 审批反馈行（决定结果或错误）。
    approval_status: Option<String>,
    /// 本次 turn 的审批应答面（turn 运行期间存在；决定经它交给等待线程）。
    approvals: Option<std::sync::Arc<GuiApprovals>>,
    /// 高级面板是否打开（T258；`s` 切换）。
    panels_open: bool,
    /// 高级面板快照（准备阶段生成；turn 运行期间不刷新）。
    panels: PanelsSnapshot,
    /// 面板反馈行（撤销结果或错误）。
    panel_status: Option<String>,
    // —— ADR-091／FR-799 读面详情（有界，无定时器）——
    /// 事件视图选中行（按 `snapshot.events` 下标）；`None` = 未选择。
    event_selected: Option<usize>,
    /// 事件详情文本（`e` 键，经 `ViewSource::event_detail`；有界 200 字符）。
    event_detail: Option<String>,
    /// Spec 门禁摘要文本（`v`／`z`／`o`，经 `spec_gate_summary`；有界 200 字符）。
    spec_summary: Option<String>,
    // —— ADR-092／FR-800 批 2 运行时视图（按需读取，无定时器）——
    /// 运行时声明清单（`runtime_entries`，probe=false；`None`＝尚未读取）。
    runtime_entries: Option<Vec<whcode_app::runtime_mgmt::RuntimeEntry>>,
    /// 运行时视图选中行下标；`None` = 未选择。
    runtime_selected: Option<usize>,
    /// 选中运行时状态（`runtime_status_view`，probe=false）。
    runtime_status: Option<whcode_app::runtime_mgmt::RuntimeStatusView>,
    /// 证书库状态（ADR-092 批 3；高级面板打开时按需读取，不含私钥）。
    tls_status: Option<whcode_domain::TlsStatus>,
    // —— 命令面板与快捷键（T444／FR-815）——
    /// 面板状态（打开、查询、范围、选中）。
    palette: palette::PaletteState,
    /// 生效绑定与冲突（装配期由覆盖项构造）。
    bindings: palette::Bindings,
    /// 覆盖装载异常（防御性提示；正常由配置校验在装配期拦截）。
    palette_notice: Option<String>,
}

impl State {
    fn new(
        source: Rc<dyn ViewSource>,
        texts: I18n,
        theme: GuiTheme,
        executor: Option<Rc<dyn CommandExecutor>>,
        llm: Option<std::sync::Arc<dyn GuiLlmExecutor>>,
    ) -> Self {
        // 侧栏目录常驻（Sessions 快照），主区按默认视图取自己的快照（ADR-102）。
        let sessions_snapshot = source.snapshot(ViewId::Sessions, None);
        let session_ids = sessions_snapshot
            .sessions
            .iter()
            .map(|row| row.id.clone())
            .collect::<Vec<_>>();
        let sidebar_sessions = sessions_snapshot.sessions.clone();
        let snapshot = source.snapshot(ViewId::Chat, None);
        let chat_provider = llm
            .as_ref()
            .and_then(|llm| llm.profiles().into_iter().next())
            .unwrap_or_default();
        // T469／FR-839：模型目录在装配时读一次（内存注册表，无网络）；失败显式留错，
        // 选择器不渲染伪造目录。
        let (chat_catalogue, chat_catalogue_error) = match llm.as_ref() {
            Some(llm) => match llm.model_catalogue() {
                Ok(catalogue) => (Some(catalogue), None),
                Err(err) => (None, Some(err.to_string())),
            },
            None => (None, None),
        };
        let mut state = Self {
            source,
            texts,
            theme,
            font_scale: FONT_SCALE_DEFAULT,
            view: ViewId::Chat,
            selected: None,
            session_ids,
            snapshot,
            sidebar_sessions,
            workspace_name: String::new(),
            workspace_root: None,
            workspace_status: None,
            workspace_status_error: None,
            git_commit_message: String::new(),
            git_commit_confirm: None,
            git_write_status: None,
            model_editor: None,
            model_form: None,
            model_form_status: None,
            file_index: None,
            file_picker: None,
            file_picker_mode: FilePickerMode::Insert,
            attachments: Vec::new(),
            attachment_picker: None,
            attachment_feedback: None,
            file_previewer: None,
            workspace_tree: None,
            side_pane_open: false,
            side_tab: SidePaneTab::Files,
            tree_entries: std::collections::BTreeMap::new(),
            tree_expanded: std::collections::BTreeSet::new(),
            tree_status: None,
            side_preview: None,
            side_tasks: Vec::new(),
            task_timeline: false,
            background_expanded: None,
            background_tasks: Vec::new(),
            background_error: None,
            background_source: None,
            side_diff: Vec::new(),
            terminal_host: None,
            terminal_session: None,
            terminal_channel: None,
            terminal_lines: VecDeque::new(),
            terminal_truncated: false,
            terminal_status: None,
            terminal_input: String::new(),
            preview: None,
            preview_status: None,
            pending_goal: VecDeque::new(),
            plan_exit_pending: false,
            yolo_pending: false,
            diff_expanded: false,
            settings: None,
            settings_status: None,
            fonts_source: None,
            fonts: None,
            fonts_status: None,
            hooks_source: None,
            hooks: None,
            hooks_status: None,
            automation_source: None,
            automation_tasks: None,
            automation_status: None,
            // T479：默认工作区视图；窗口保留系统装饰，故顶栏不画自绘窗控。
            aux_view: None,
            aux_help: false,
            main_chrome: main_window::Chrome::desktop(main_window::WindowControls::System),
            sidebar_collapsed: false,
            subagent_source: None,
            subagent_rows: None,
            subagent_status: None,
            subagent_form: None,
            size: WINDOW_SIZE,
            executor,
            llm,
            turn_running: false,
            chat_progress: 0,
            active_request_id: None,
            chat_streaming: String::new(),
            chat_history: Vec::new(),
            chat_provider,
            chat_model: None,
            chat_thinking: None,
            chat_catalogue,
            chat_catalogue_error,
            chat_input: String::new(),
            draft_owner: None,
            draft_saved: None,
            draft_active: false,
            file_changes: None,
            todos: None,
            todo_open: false,
            changes_open: false,
            git_open: false,
            share_source: None,
            share_plan: None,
            share_status: None,
            share_last_out: None,
            share_revoke: None,
            activity_open: false,
            rail_hover: None,
            editing_user: None,
            edit_reset_files: false,
            notices: std::collections::VecDeque::new(),
            active_turn_session: None,
            pane_count: 1,
            pane_focus: 0,
            pane_sessions: std::array::from_fn(|_| None),
            pane_widths: [0.25; 4],
            pane_previews: std::array::from_fn(|_| Vec::new()),
            model_status: None,
            chat_last: None,
            op_mode: None,
            op_input: String::new(),
            op_feedback: None,
            session_filter: String::new(),
            session_page: 0,
            content_query: String::new(),
            content_hits: Vec::new(),
            content_status: None,
            session_sort: SessionSort::LastActive,
            session_show_archived: false,
            all_sessions: Vec::new(),
            checkpoints: Vec::new(),
            checkpoint_task: None,
            tool_cards: Vec::new(),
            approval: None,
            approval_status: None,
            approvals: None,
            panels_open: false,
            panels: PanelsSnapshot::default(),
            panel_status: None,
            event_selected: None,
            event_detail: None,
            spec_summary: None,
            runtime_entries: None,
            runtime_selected: None,
            runtime_status: None,
            tls_status: None,
            palette: palette::PaletteState::default(),
            // 默认绑定不可能解析失败（注册表单测锁定）；失败也保留空表而不是 panic。
            bindings: palette::Bindings::resolve(&[]).unwrap_or_default(),
            palette_notice: None,
        };
        // 初始化即走一次准备层：默认进入对话时历史缓存与侧栏目录都要就位
        // （ADR-102：不能等用户第一次点击才填内容）。
        state.prepare();
        // 布局只在有会话时恢复：空工作区保持单窗格，也不向执行器发无意义读取。
        if !state.session_ids.is_empty() {
            state.load_layout();
            state.prepare();
            state.restore_draft();
            state.refresh_panes();
        }
        state
    }

    /// 应用快捷键覆盖（T444／FR-815；装配根在构造后注入）。
    ///
    /// 正常由配置加载期校验拦截非法项；这里仍显式记录异常并从默认绑定开始——
    /// 面板打不开比带着错误绑定静默执行更糟，因此保留默认值并提示。
    fn set_shortcuts(&mut self, overrides: &[(String, String)]) {
        match palette::Bindings::resolve(overrides) {
            Ok(bindings) => {
                self.bindings = bindings;
                self.palette_notice = None;
            }
            Err(err) => {
                self.bindings = palette::Bindings::resolve(&[]).unwrap_or_default();
                self.palette_notice = Some(format!(
                    "{}: {err}",
                    self.texts.resolve("gui.palette.error")
                ));
            }
        }
    }

    /// 加载当前会话的文件变更摘要（T442／G2-03；来源：前像表聚合，有界）。
    fn load_file_changes(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            self.file_changes = None;
            return;
        };
        match executor.execute(FrontendCommand::FileChanges {
            session_id: session,
            limit: FILE_CHANGES_LIMIT,
        }) {
            Ok(whcode_app::commands::CommandOutcome::FileChanges(summary)) => {
                self.file_changes = Some(summary.files.into_iter().zip(summary.counts).collect());
            }
            Ok(_) => self.file_changes = None,
            Err(err) => {
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")))
            }
        }
    }

    /// 加载当前会话待办（T462／FR-832；最近一次整表快照，有界）。
    ///
    /// 无快照是正确的空（`seq = None`），与读取失败区分：失败保留 `None` 并给出提示，
    /// 不把“读不到”伪装成“没有待办”。
    fn load_todos(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            self.todos = None;
            return;
        };
        match executor.execute(FrontendCommand::Todos {
            session_id: session,
        }) {
            Ok(whcode_app::commands::CommandOutcome::Todos(view)) => {
                if view.items.is_empty() {
                    self.todo_open = false;
                }
                self.todos = Some(view);
            }
            Ok(_) => self.todos = None,
            Err(err) => {
                self.todos = None;
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 通知路由（T442／G2-03）：焦点会话的完成不重复提示；其他会话进有界队列。
    fn route_notice(&mut self, session: &str, kind: &str) {
        let focused = self.selected_session().as_deref() == Some(session);
        if focused && self.view == ViewId::Chat {
            return;
        }
        let label = match kind {
            "turn_finished" => self
                .texts
                .resolve_fmt("gui.notice.turn", &[("session", session)]),
            _ => kind.to_string(),
        };
        self.notices.push_back((session.to_string(), label));
        while self.notices.len() > NOTICE_QUEUE_CAP {
            self.notices.pop_front();
        }
    }

    /// 确保文件树根已加载（T443；失败显式写入状态行）。
    fn ensure_tree_root(&mut self) {
        if self.tree_entries.contains_key("") {
            return;
        }
        self.load_tree_dir("");
    }

    /// 读取当前会话任务快照（T443；只读、界面层有界渲染）。
    fn load_side_tasks(&mut self) {
        self.side_tasks = self
            .source
            .snapshot(ViewId::Tasks, self.selected_session().as_deref())
            .tasks;
    }

    /// 应用窗口尺寸并执行自动收起策略（FR-814／T443；上游
    /// workspace-resize-auto-collapse 的策略）：只在**变窄**时触发；side pane 只隐藏
    /// 容器，不清标签与内容；窗口放大后不自动恢复（由用户手动打开）。
    /// 对话区宽度按实际面板宽度计算（侧栏固定宽＋side pane 固定宽）。
    fn apply_window_size(&mut self, size: iced::Size) {
        let narrowed = size.width < self.size.width;
        self.size = size;
        if narrowed && self.side_pane_open {
            let sidebar = f32::from(whcode_domain::theme_tokens::spec::SIDEBAR_WIDTH);
            let conversation = size.width - sidebar - SIDE_PANE_WIDTH;
            if conversation < 480.0 {
                self.side_pane_open = false;
            }
        }
    }

    /// 读取后台 shell 任务（FR-814／T443；只读，渲染层有界）。
    ///
    /// 来源未注入时显式置空并记错误，不伪造“没有任务”。
    fn load_background_tasks(&mut self) {
        let Some(source) = &self.background_source else {
            self.background_tasks.clear();
            self.background_error = Some(self.texts.resolve("gui.chat.not_supported").to_string());
            return;
        };
        match source.tasks() {
            Ok(tasks) => {
                self.background_tasks = tasks;
                self.background_error = None;
            }
            Err(err) => {
                self.background_tasks.clear();
                self.background_error = Some(format!("背景任务读取失败：{err}"));
            }
        }
    }

    /// 读取当前会话 diff（T443 side pane；只读，渲染层再按 SIDE_DIFF_ROWS 有界）。
    fn load_side_diff(&mut self) {
        self.side_diff = self
            .source
            .snapshot(ViewId::Diff, self.selected_session().as_deref())
            .diff;
    }

    /// 打开终端会话（ADR-114；单会话上限）：宿主缺失、启动失败均显式提示。
    fn ensure_terminal_open(&mut self) {
        if self.terminal_session.is_some() {
            return;
        }
        let Some(host) = self.terminal_host.clone() else {
            self.terminal_status = Some(self.texts.resolve("gui.chat.not_supported").to_string());
            return;
        };
        let (channel, sender) = TerminalChannel::pair();
        match host.open(sender) {
            Ok(session) => {
                self.terminal_session = Some(session);
                self.terminal_channel = Some(channel);
                self.terminal_status = None;
                self.terminal_lines.clear();
                self.terminal_truncated = false;
            }
            Err(err) => {
                self.terminal_status =
                    Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 重载终端：先回收旧会话，再重新打开（ADR-114）。
    fn restart_terminal(&mut self) {
        self.close_terminal();
        self.ensure_terminal_open();
    }

    /// 回收终端会话（幂等）：关进程、断订阅通道。
    fn close_terminal(&mut self) {
        if let Some(mut session) = self.terminal_session.take() {
            session.close();
        }
        self.terminal_channel = None;
        self.terminal_status = None;
    }

    /// 追加终端输出（ADR-114）：有界，丢最旧并标记截断；退出事件显式提示。
    fn append_terminal_output(&mut self, event: &TerminalEvent) {
        self.terminal_truncated |= event.truncated;
        for line in &event.lines {
            self.terminal_lines.push_back(line.clone());
            while self.terminal_lines.len() > TERMINAL_BUFFER_LINES {
                self.terminal_lines.pop_front();
                self.terminal_truncated = true;
            }
        }
        if event.exited {
            self.terminal_status = Some(self.texts.resolve("gui.side.terminal_exited").to_string());
        }
    }

    /// 懒加载一个目录（T443）；条目上限由数据源保证，错误不伪装为空目录。
    fn load_tree_dir(&mut self, dir: &str) {
        let Some(tree) = self.workspace_tree.clone() else {
            self.tree_status = Some(self.texts.resolve("gui.side.no_tree").to_string());
            return;
        };
        match tree.entries(dir) {
            Ok(listing) => {
                self.tree_entries.insert(dir.to_string(), listing);
                self.tree_status = None;
            }
            Err(err) => {
                self.tree_status = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 目录展开／收起：首次展开时懒加载；收起只隐藏，缓存保留。
    fn toggle_tree_dir(&mut self, path: &str) {
        if self.tree_expanded.contains(path) {
            self.tree_expanded.remove(path);
            return;
        }
        self.tree_expanded.insert(path.to_string());
        if !self.tree_entries.contains_key(path) {
            self.load_tree_dir(path);
        }
    }

    /// side pane 只读预览：有界字节上限；失败显式写入状态行。
    fn open_side_file(&mut self, path: &str) {
        let Some(previewer) = self.file_previewer.clone() else {
            self.tree_status = Some(self.texts.resolve("gui.preview.no_previewer").to_string());
            return;
        };
        match previewer.preview(path, PREVIEW_MAX_BYTES) {
            Ok(preview) => {
                self.side_preview = Some(preview);
                self.tree_status = None;
            }
            Err(err) => {
                self.side_preview = None;
                self.tree_status = Some(format!(
                    "{}: {err}",
                    self.texts.resolve("gui.preview.error")
                ));
            }
        }
    }

    /// 把会话指派给焦点窗格（T443；单窗格时即唯一窗格）。
    fn assign_focused_pane(&mut self, session: Option<String>) {
        let index = usize::from(self.pane_focus).min(usize::from(self.pane_count) - 1);
        self.pane_sessions[index] = session;
    }

    /// 把会话分配给指定窗格（T443；窗格内切换）。
    ///
    /// 焦点窗格走既有选中／草稿流程（切换前保存、切换后恢复）；非焦点窗格只替换
    /// 绑定并刷新有界预览。越界窗格号或不存在的会话标识显式忽略，不改任何状态。
    fn assign_pane(&mut self, index: u8, session: Option<String>) -> bool {
        let slot = usize::from(index);
        if slot >= usize::from(self.pane_count) {
            return false;
        }
        if let Some(id) = session.as_deref()
            && !self.session_ids.iter().any(|row| row == id)
        {
            return false;
        }
        if slot == usize::from(self.pane_focus) {
            self.save_draft();
            self.draft_active = false;
            self.selected = session
                .as_deref()
                .and_then(|id| self.session_ids.iter().position(|row| row == id));
            self.pane_sessions[slot] = session;
            self.view = ViewId::Chat;
            self.prepare();
            self.restore_draft();
        } else {
            self.pane_sessions[slot] = session;
        }
        self.refresh_panes();
        self.persist_layout();
        true
    }

    /// 设置窗格数（1—4）：等分宽度、补齐会话、校正焦点与选区，并持久化布局。
    fn set_pane_count(&mut self, count: u8) {
        let count = count.clamp(1, MAX_PANES);
        if count == self.pane_count {
            return;
        }
        let was = usize::from(self.pane_count);
        self.pane_count = count;
        let now = usize::from(count);
        // 新窗格优先填入尚未占用的会话；没有就留空。
        if now > was {
            let mut used: std::collections::BTreeSet<String> = self
                .pane_sessions
                .iter()
                .take(was)
                .flatten()
                .cloned()
                .collect();
            for slot in was..now {
                let candidate = self
                    .session_ids
                    .iter()
                    .find(|id| !used.contains(*id))
                    .cloned();
                if let Some(id) = candidate {
                    used.insert(id.clone());
                    self.pane_sessions[slot] = Some(id);
                }
            }
        }
        if usize::from(self.pane_focus) >= now {
            self.pane_focus = (now - 1) as u8;
        }
        let share = 1.0 / f32::from(count);
        for width in self.pane_widths.iter_mut().take(now) {
            *width = share;
        }
        self.sync_selection_to_focus();
        self.persist_layout();
        self.refresh_panes();
    }

    /// 聚焦窗格：先保存旧焦点草稿，再从新焦点会话恢复草稿。
    fn focus_pane(&mut self, index: u8) {
        if index >= self.pane_count || index == self.pane_focus {
            return;
        }
        self.save_draft();
        self.pane_focus = index;
        self.sync_selection_to_focus();
        self.prepare();
        self.restore_draft();
        self.refresh_panes();
        self.persist_layout();
    }

    /// 关闭窗格（至少保留一个）：只移除视图槽位，不向会话发任何停止命令。
    fn close_pane(&mut self, index: u8) {
        if self.pane_count <= 1 || index >= self.pane_count {
            return;
        }
        let index = usize::from(index);
        let count = usize::from(self.pane_count);
        for slot in index..count - 1 {
            self.pane_sessions[slot] = self.pane_sessions[slot + 1].take();
            self.pane_previews[slot] = std::mem::take(&mut self.pane_previews[slot + 1]);
        }
        self.pane_sessions[count - 1] = None;
        self.pane_previews[count - 1].clear();
        self.pane_widths.copy_within(index + 1..count, index);
        let new_count = count - 1;
        self.pane_count = u8::try_from(new_count).unwrap_or(1);
        if usize::from(self.pane_focus) >= new_count {
            self.pane_focus = (new_count - 1) as u8;
        } else if usize::from(self.pane_focus) > index {
            self.pane_focus -= 1;
        }
        let share = 1.0 / f32::from(self.pane_count);
        for width in self.pane_widths.iter_mut().take(new_count) {
            *width = share;
        }
        self.sync_selection_to_focus();
        self.prepare();
        self.restore_draft();
        self.refresh_panes();
        self.persist_layout();
    }

    /// 选区跟随焦点窗格（找不到会话即清空选区；空窗格不借用别的会话）。
    fn sync_selection_to_focus(&mut self) {
        let session = self.pane_sessions[usize::from(self.pane_focus)].clone();
        self.selected = session.and_then(|id| self.session_ids.iter().position(|row| *row == id));
    }

    /// 刷新非焦点窗格的预览缓存（有界；数据源返回空即空，不伪造历史）。
    fn refresh_panes(&mut self) {
        if self.pane_count <= 1 {
            return;
        }
        for index in 0..usize::from(self.pane_count) {
            if index == usize::from(self.pane_focus) {
                continue;
            }
            let Some(session) = self.pane_sessions[index].clone() else {
                self.pane_previews[index].clear();
                continue;
            };
            self.pane_previews[index] = self
                .source
                .conversation_tail(&session, PANE_PREVIEW_ENTRIES);
        }
    }

    /// 读取持久化布局（T443）：只接受已知会话标识，已删除会话的槽位清空。
    fn load_layout(&mut self) {
        let Some(executor) = self.executor.clone() else {
            return;
        };
        match executor.execute(FrontendCommand::LayoutLoad) {
            Ok(whcode_app::commands::CommandOutcome::Layout(Some(layout))) => {
                self.pane_count = layout.pane_count.clamp(1, MAX_PANES);
                self.pane_focus = layout.focus.min(self.pane_count - 1);
                let count = usize::from(self.pane_count);
                for index in 0..count {
                    let session = layout
                        .sessions
                        .get(index)
                        .cloned()
                        .flatten()
                        .filter(|id| self.session_ids.iter().any(|row| row == id));
                    self.pane_sessions[index] = session;
                    self.pane_widths[index] = layout
                        .widths
                        .get(index)
                        .copied()
                        .filter(|width| width.is_finite() && *width > 0.0)
                        .unwrap_or(1.0 / f32::from(self.pane_count));
                }
                if self.pane_count > 1 {
                    self.sync_selection_to_focus();
                }
            }
            Ok(_) => {}
            // 布局读取失败不阻断启动：显式提示并保持单窗格默认。
            Err(err) => {
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 持久化布局（窗格数／焦点／会话／宽度）；仅多窗格时写库。
    fn persist_layout(&mut self) {
        if self.pane_count <= 1 {
            return;
        }
        let Some(executor) = self.executor.clone() else {
            return;
        };
        let count = usize::from(self.pane_count);
        let widths: Vec<u16> = self
            .pane_widths
            .iter()
            .take(count)
            .map(|width| (width.clamp(0.01, 1.0) * 10_000.0).round() as u16)
            .collect();
        let result = executor.execute(FrontendCommand::LayoutSave {
            pane_count: self.pane_count,
            focus: self.pane_focus,
            sessions: self.pane_sessions.iter().take(count).cloned().collect(),
            widths,
        });
        if let Err(err) = result {
            self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
        }
    }

    /// 保存界面偏好（T445）：未接入时显式提示，失败不静默。
    fn save_preferences(&mut self) {
        let Some(store) = self.settings.clone() else {
            self.settings_status = Some(self.texts.resolve("gui.settings.no_store").to_string());
            return;
        };
        let preferences = UiPreferences {
            theme: Some(self.theme),
            font_scale: self.font_scale,
        };
        self.settings_status = Some(match store.save(&preferences) {
            Ok(()) => self.texts.resolve("gui.settings.saved").to_string(),
            Err(err) => self
                .texts
                .resolve_fmt("gui.settings.save_failed", &[("error", &err.to_string())]),
        });
    }

    /// 设置字号（T445）：夹紧到合法区间并立即持久化（与主题共用同一保存路径）。
    fn set_font_scale(&mut self, scale: u8) {
        self.font_scale = UiPreferences::clamp_font_scale(scale);
        set_font_scale_percent(self.font_scale);
        self.save_preferences();
    }

    /// 查询字体安装状态（T445；只读，不触发安装）。
    fn refresh_fonts(&mut self) {
        match self.fonts_source.clone() {
            Some(source) => match source.fonts() {
                Ok(rows) => {
                    self.fonts = Some(rows);
                    self.fonts_status = None;
                }
                Err(err) => {
                    self.fonts = None;
                    self.fonts_status =
                        Some(self.texts.resolve_fmt(
                            "gui.settings.fonts_failed",
                            &[("error", &err.to_string())],
                        ));
                }
            },
            None => {
                self.fonts = None;
                self.fonts_status = Some(
                    self.texts
                        .resolve("gui.settings.fonts_no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 查询工作区 Hook 状态（T445／FR-816；只读，不执行任何 Hook）。
    fn refresh_hooks(&mut self) {
        match self.hooks_source.clone() {
            Some(source) => match source.hooks() {
                Ok(rows) => {
                    self.hooks = Some(rows);
                    self.hooks_status = None;
                }
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status =
                        Some(self.texts.resolve_fmt(
                            "gui.settings.hooks.failed",
                            &[("error", &err.to_string())],
                        ));
                }
            },
            None => {
                self.hooks = None;
                self.hooks_status = Some(
                    self.texts
                        .resolve("gui.settings.hooks.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 显式信任指定 Hook 并持久化，成功后刷新（T449／FR-820；写操作，只经来源）。
    ///
    /// 失败时清空展示并给出可操作错误，不把“假信任”留在界面；成功则重新拉取，
    /// 由来源的真实持久态决定展示，不在本地伪造。
    fn trust_hook(&mut self, id: &str) {
        if let Some(source) = self.hooks_source.clone() {
            match source.trust_hook(id) {
                Ok(()) => self.refresh_hooks(),
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status = Some(self.texts.resolve_fmt(
                        "gui.settings.hooks.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 撤销指定 Hook 的持久信任，成功后刷新（T449／FR-820；写操作，只经来源）。
    fn revoke_hook(&mut self, id: &str) {
        if let Some(source) = self.hooks_source.clone() {
            match source.revoke_hook(id) {
                Ok(()) => self.refresh_hooks(),
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status = Some(self.texts.resolve_fmt(
                        "gui.settings.hooks.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 查询工作区定时任务（T450／FR-821；只读，不调度、不 tick、不写库）。
    fn refresh_automation(&mut self) {
        match self.automation_source.clone() {
            Some(source) => match source.tasks() {
                Ok(rows) => {
                    self.automation_tasks = Some(rows);
                    self.automation_status = None;
                }
                Err(err) => {
                    self.automation_tasks = None;
                    self.automation_status = Some(self.texts.resolve_fmt(
                        "gui.settings.automation.failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            None => {
                self.automation_tasks = None;
                self.automation_status = Some(
                    self.texts
                        .resolve("gui.settings.automation.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 刷新内置子代理的模型覆盖三态（T470／FR-840；读用户级配置，不触库）。
    fn refresh_subagent_models(&mut self) {
        match self.subagent_source.clone() {
            Some(source) => match source.rows() {
                Ok(rows) => {
                    self.subagent_rows = Some(rows);
                    self.subagent_status = None;
                }
                Err(err) => {
                    self.subagent_rows = None;
                    self.subagent_status = Some(self.texts.resolve_fmt(
                        "gui.settings.subagent.failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            None => {
                self.subagent_rows = None;
                self.subagent_status = Some(
                    self.texts
                        .resolve("gui.settings.subagent.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 恢复全部默认（T470／FR-840）：写入后立即回读，状态行给出可读结果。
    fn reset_subagent_models(&mut self) {
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        match source.reset() {
            Ok(()) => {
                // 先回读（失败时保留错误状态），成功才标注重置完成。
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.reset_done")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 把某代理切到默认／跟随主模型（T470；即时写回用户级配置）。
    fn set_subagent_state(&mut self, agent: &str, edit: SubagentEdit) {
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        let result = match edit {
            SubagentEdit::Default => source.set_default(agent),
            SubagentEdit::InheritParent => source.set_inherit_parent(agent),
        };
        match result {
            Ok(()) => {
                self.subagent_form = None;
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.updated")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 打开指定模型表单（T470）；若当前为指定模型，预填其值。
    fn open_subagent_form(&mut self, agent: &str) {
        let (provider, model, thought) = self
            .subagent_rows
            .as_ref()
            .and_then(|rows| rows.iter().find(|row| row.agent == agent))
            .and_then(|row| match &row.state {
                SubagentModelState::Explicit {
                    provider,
                    model,
                    thought,
                } => Some((provider.clone(), model.clone(), thought.clone())),
                _ => None,
            })
            .unwrap_or_default();
        self.subagent_form = Some(SubagentForm {
            agent: agent.to_string(),
            provider,
            model,
            thought: thought.unwrap_or_default(),
        });
    }

    /// 保存指定模型表单（T470）：空标识显式报错，成功后回读并关闭表单。
    fn save_subagent_form(&mut self) {
        let Some(form) = self.subagent_form.clone() else {
            return;
        };
        if form.provider.trim().is_empty() || form.model.trim().is_empty() {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.need_ids")
                    .to_string(),
            );
            return;
        }
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        match source.set_explicit(
            &form.agent,
            &form.provider,
            &form.model,
            if form.thought.trim().is_empty() {
                None
            } else {
                Some(form.thought.as_str())
            },
        ) {
            Ok(()) => {
                self.subagent_form = None;
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.updated")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 回合结束后按 FIFO 执行等待的目标命令（T447：入队保序）。
    ///
    /// 执行失败逐条显式落 `op_feedback`，不阻断后续条目；队列在取出前复制，
    /// 避免执行期间再次提交造成顺序漂移。
    fn drain_pending_goals(&mut self) {
        if self.pending_goal.is_empty() {
            return;
        }
        let Some(session) = self.selected_session().as_deref().map(str::to_string) else {
            self.pending_goal.clear();
            return;
        };
        if self.executor.is_none() {
            self.pending_goal.clear();
            self.op_feedback = Some(self.texts.resolve("gui.op.not_supported").to_string());
            return;
        }
        let queued: Vec<PendingGoalCommand> = self.pending_goal.drain(..).collect();
        for command in queued {
            execute_goal(self, session.clone(), command);
        }
    }

    /// 当前面板可见条目（按查询与范围过滤）。
    ///
    /// `#` 前缀检索当前会话任务、`@` 前缀检索工作区文件（T444 续／FR-815）；
    /// 两者都是有界的动态范围项，来源缺失时是正确的空。其余查询走命令注册表。
    fn palette_visible(&self) -> Vec<PaletteEntry> {
        let query = self.palette.query.trim();
        if let Some(needle) = query.strip_prefix('#') {
            let needle = needle.trim().to_lowercase();
            return self
                .snapshot
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| {
                    needle.is_empty()
                        || task.title.to_lowercase().contains(&needle)
                        || task.id.to_lowercase().contains(&needle)
                })
                .take(PALETTE_DYNAMIC_LIMIT)
                .map(|(_, task)| PaletteEntry::Task {
                    label: format!("{} {}", task.id, task.title),
                })
                .collect();
        }
        if let Some(needle) = query.strip_prefix('@') {
            let Some(index) = &self.file_index else {
                return Vec::new();
            };
            return index
                .files(needle.trim(), PALETTE_DYNAMIC_LIMIT)
                .into_iter()
                .map(|path| PaletteEntry::File { path })
                .collect();
        }
        palette::filter(&self.texts, &self.palette, palette::registry())
            .into_iter()
            .map(PaletteEntry::Action)
            .collect()
    }

    /// 冲突提示串（同一快捷键多动作；面板页脚显式展示，不静默）。
    fn palette_conflicts_text(&self) -> Option<String> {
        if self.bindings.conflicts.is_empty() {
            return None;
        }
        let pairs: Vec<String> = self
            .bindings
            .conflicts
            .iter()
            .map(|conflict| {
                let ids: Vec<&str> = conflict.actions.clone();
                format!("{} → {}", conflict.shortcut.display(), ids.join(" / "))
            })
            .collect();
        Some(
            self.texts
                .resolve_fmt("gui.palette.conflict", &[("conflicts", &pairs.join("; "))]),
        )
    }

    /// 目录视图重建（FR-746）：过滤 → 排序 → 分组序，并同步 `session_ids`
    /// （选中下标与 `NextSession`/`PrevSession` 依赖该顺序）。
    fn apply_session_view(&mut self) {
        let needle = self.session_filter.trim().to_lowercase();
        let mut rows: Vec<ViewSessionRow> = self
            .all_sessions
            .iter()
            .filter(|row| self.session_show_archived || !row.archived)
            .filter(|row| {
                needle.is_empty()
                    || row.title.to_lowercase().contains(&needle)
                    || row.id.to_lowercase().contains(&needle)
                    || row.stage.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        rows.sort_by(|left, right| {
            let group_rank = |row: &ViewSessionRow| (u8::from(row.archived), u8::from(!row.pinned));
            group_rank(left)
                .cmp(&group_rank(right))
                .then_with(|| match self.session_sort {
                    SessionSort::LastActive => right.last_active_at_ms.cmp(&left.last_active_at_ms),
                    SessionSort::Created => right.created_at_ms.cmp(&left.created_at_ms),
                    SessionSort::Title => {
                        left.title.to_lowercase().cmp(&right.title.to_lowercase())
                    }
                })
                .then_with(|| left.id.cmp(&right.id))
        });
        self.sidebar_sessions = rows.clone();
        if self.view == ViewId::Sessions {
            self.snapshot.sessions = rows;
        }
        // 选中下标以侧栏目录为准（主区可能是对话等非会话视图，其快照不含目录）。
        self.session_ids = self
            .sidebar_sessions
            .iter()
            .map(|row| row.id.clone())
            .collect();
        if self.session_ids.is_empty() {
            self.selected = None;
        } else if self
            .selected
            .is_some_and(|index| index >= self.session_ids.len())
        {
            self.selected = Some(self.session_ids.len() - 1);
        }
    }

    /// 侧栏页数（至少 1；数据源本身按 `MAX_LIST_LIMIT` 有界）。
    fn session_pages(&self) -> usize {
        self.sidebar_sessions
            .len()
            .div_ceil(SIDEBAR_SESSION_ROWS)
            .max(1)
    }

    /// 当前页的全局下标区间 `[start, end)`；越界页夹到末页。
    fn session_page_rows(&self) -> (usize, usize) {
        let page = self.session_page.min(self.session_pages() - 1);
        let start = page * SIDEBAR_SESSION_ROWS;
        (
            start,
            (start + SIDEBAR_SESSION_ROWS).min(self.sidebar_sessions.len()),
        )
    }

    /// 以当前选择重新准备快照（准备层；帧路径不查询）。
    fn prepare(&mut self) {
        self.snapshot = self
            .source
            .snapshot(self.view, self.selected_session().as_deref());
        // 侧栏目录常驻：切视图是低频路径，这里多取一次会话快照换取侧栏始终有内容。
        self.all_sessions = self.source.snapshot(ViewId::Sessions, None).sessions;
        self.apply_session_view();
        if self.view == ViewId::Chat {
            self.refresh_chat_history();
        }
        if self.view == ViewId::Runtime {
            // 声明清单按需读取（probe=false，不启动子进程；无定时器）。
            self.runtime_entries = Some(self.source.runtime_entries());
        }
    }

    /// 读取选中运行时状态（ADR-092／FR-800 批 2；probe=false，显式选中才读，不探测）。
    fn runtime_status(&mut self, name: &str) {
        match self.source.runtime_status_view(name) {
            Ok(view) => self.runtime_status = Some(view),
            Err(err) => {
                self.runtime_status = None;
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 对话历史刷新（FR-741）：仅在连接锁空闲时调用（prepare／提交前／完成后）。
    fn refresh_chat_history(&mut self) {
        self.chat_history = self
            .selected_session()
            .map(|session| self.source.conversation_tail(&session, CHAT_HISTORY_MAX))
            .unwrap_or_default();
    }

    fn selected_session(&self) -> Option<String> {
        self.selected
            .and_then(|index| self.session_ids.get(index))
            .cloned()
    }

    /// 当前选中会话是否置顶（侧栏目录与 `session_ids` 同序）。
    fn selected_pinned(&self) -> bool {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .is_some_and(|row| row.pinned)
    }

    /// 当前选中会话的未读数（T442／FR-813；0 表示已读）。
    fn selected_unread(&self) -> u64 {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map_or(0, |row| row.unread)
    }

    /// 读取选中会话的草稿并填入输入框（T442／FR-813；无草稿即空）。
    fn restore_draft(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            return;
        };
        match executor.execute(FrontendCommand::DraftLoad {
            session_id: session.clone(),
        }) {
            Ok(whcode_app::commands::CommandOutcome::Draft { body, .. }) => {
                self.chat_input = body.unwrap_or_default();
                self.draft_saved = Some(self.chat_input.clone());
                self.draft_owner = Some(session);
            }
            Ok(_) => {}
            Err(err) => {
                self.draft_owner = Some(session);
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 保存当前会话草稿（仅在归属匹配且内容有变化时写库；空内容等价清空）。
    ///
    /// 失败显式提示但不阻断切换：草稿是便利状态，不是事实源。
    fn save_draft(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            return;
        };
        if self.draft_owner.as_deref() != Some(session.as_str()) {
            return;
        }
        if self.draft_saved.as_deref() == Some(self.chat_input.as_str()) {
            return;
        }
        let result = if self.chat_input.is_empty() {
            executor.execute(FrontendCommand::DraftClear {
                session_id: session.clone(),
            })
        } else {
            executor.execute(FrontendCommand::DraftSave {
                session_id: session.clone(),
                body: self.chat_input.clone(),
            })
        };
        if let Err(err) = result {
            self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
        } else {
            self.draft_saved = Some(self.chat_input.clone());
        }
    }

    /// 帧标题（与 TUI 同一词条：`tui.title`）。
    fn title(&self) -> String {
        self.texts.resolve_fmt(
            "tui.title",
            &[
                ("app", self.texts.resolve("app.title")),
                ("view", self.texts.resolve(self.view.title_key())),
                ("index", &self.view.index().to_string()),
                ("count", &VIEW_COUNT.to_string()),
            ],
        )
    }

    /// 会话标识（状态栏用）：未选择时显示显式占位（不渲染空串）。
    fn session_label(&self) -> String {
        match self.selected_session() {
            Some(id) => self
                .texts
                .resolve_fmt("cui.record.session", &[("session", &id)]),
            None => self.texts.resolve("gui.session.none").to_string(),
        }
    }

    /// 顶栏标题（ADR-102）：当前会话标题；没有会话时是「开始新对话」。
    /// 可用模型清单（LLM 执行器的剖面名；无执行器或未配置时为空）。
    fn model_options(&self) -> Vec<String> {
        self.llm
            .as_ref()
            .map(|llm| llm.profiles())
            .unwrap_or_default()
    }

    /// 重读剖面模型目录（T469；内存注册表，无网络）；失败显式留错并清空旧目录，
    /// 不让过期目录冒充当前状态。
    fn refresh_chat_catalogue(&mut self) {
        let Some(llm) = self.llm.clone() else {
            self.chat_catalogue = None;
            self.chat_catalogue_error = None;
            return;
        };
        match llm.model_catalogue() {
            Ok(catalogue) => {
                self.chat_catalogue = Some(catalogue);
                self.chat_catalogue_error = None;
            }
            Err(err) => {
                self.chat_catalogue = None;
                self.chat_catalogue_error = Some(err.to_string());
            }
        }
    }

    /// 当前剖面的模型目录项（剖面名为空时取首项，与提交口径一致）。
    fn current_profile_catalogue(&self) -> Option<&whcode_app::llm::ProfileCatalogue> {
        let catalogue = self.chat_catalogue.as_ref()?;
        let name = self.chat_provider.trim();
        if name.is_empty() {
            catalogue.first()
        } else {
            catalogue.iter().find(|entry| entry.name == name)
        }
    }

    /// 当前生效模型（会话级选择；未选择时为剖面默认模型）。
    fn effective_chat_model(&self) -> Option<String> {
        self.chat_model.clone().or_else(|| {
            self.current_profile_catalogue()
                .map(|profile| profile.default_model.clone())
        })
    }

    /// 当前生效模型声明的思考档位（T469；空 = 未声明，不渲染档位控件）。
    fn current_thought_levels(&self) -> Vec<whcode_app::llm::ThoughtLevel> {
        let Some(profile) = self.current_profile_catalogue() else {
            return Vec::new();
        };
        let model = self.chat_model.as_deref().unwrap_or(&profile.default_model);
        profile
            .models
            .iter()
            .find(|option| option.id == model)
            .map(|option| option.thought_levels.clone())
            .unwrap_or_default()
    }

    /// 切换剖面（T469）：模型与档位选择随剖面失效（新目录可能不含旧模型），
    /// 目录重读；旧的显式选择不跨剖面沿用，避免把 A 的模型名发给 B。
    fn set_chat_provider(&mut self, value: String) {
        self.chat_provider = value;
        self.chat_model = None;
        self.chat_thinking = None;
        self.refresh_chat_catalogue();
    }

    /// 切换模型（T469）：新模型未声明当前档位时失效留空（不补默认、不改写值）。
    fn set_chat_model(&mut self, value: String) {
        self.chat_model = Some(value);
        if let Some(selected) = self.chat_thinking.as_deref() {
            let declared = self
                .current_thought_levels()
                .iter()
                .any(|level| level.value == selected);
            if !declared {
                self.chat_thinking = None;
            }
        }
    }

    fn current_session_title(&self) -> String {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map(|row| row.title.clone())
            .unwrap_or_else(|| self.texts.resolve("gui.chat.new").to_string())
    }

    /// 顶栏副标题：会话阶段与状态；无会话时为空（不占位）。
    fn current_session_meta(&self) -> String {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map(|row| format!("{} · {}", row.stage, row.status))
            .unwrap_or_default()
    }

    /// 状态栏：键位提示 + 窗口尺寸 + 当前主题（与 TUI 同一批词条）。
    fn footer(&self) -> String {
        // ADR-102：底栏说「怎么操作」与当前主题；窗口尺寸对用户无操作含义，
        // 不再复用 TUI 的 cols／rows 模板（终端族与应用族文案分离）。
        self.texts.resolve_fmt(
            "gui.footer",
            &[
                ("theme", self.theme.name()),
                ("session", &self.session_label()),
            ],
        )
    }
}

/// 启动 GUI 闭环。
///
/// `source` 由装配根构造（只读快照生成方），生命周期须覆盖整个应用；
/// 调用方负责在无交互环境时不要进入本函数。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run(source: Box<dyn ViewSource>, options: RunOptions) -> iced::Result {
    run_with_automation(source, options, None, None)
}

/// 启动 GUI 闭环并注入工作区 Hook 状态来源（T445／FR-816）。
///
/// `hooks` 为 `None` 时设置面板的 Hook 节显式显示“未接入”，不伪造空列表。装配根
/// 接入前仍可调用 [`run`]（本参数的缺省形态），因此既有调用点无需因为本节改动而调整。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run_with_hooks(
    source: Box<dyn ViewSource>,
    options: RunOptions,
    hooks: Option<Rc<dyn HooksSource>>,
) -> iced::Result {
    run_with_automation(source, options, hooks, None)
}

/// 启动 GUI 闭环并注入工作区 Hook 与定时任务来源（T450／FR-821）。
///
/// `hooks` 与 `automation` 为 `None` 时，设置面板对应节显式显示“未接入”，不伪造
/// 空列表。两者都是只读快照：GUI 不调度、不 tick、不写库。既有调用点仍可走 [`run`]
/// 或 [`run_with_hooks`]（后者的 `automation` 缺省为 `None`）。
///
/// # Errors
///
/// 窗口创建或渲染后端初始化失败时返回 `iced::Error`。
pub fn run_with_automation(
    source: Box<dyn ViewSource>,
    options: RunOptions,
    hooks: Option<Rc<dyn HooksSource>>,
    automation: Option<Rc<dyn AutomationSource>>,
) -> iced::Result {
    let source: Rc<dyn ViewSource> = Rc::from(source);
    let RunOptions {
        theme,
        texts,
        workspace,
        workspace_root,
        command_executor,
        llm_executor,
        model_editor,
        file_index,
        file_previewer,
        workspace_tree,
        terminal_host,
        background_tasks,
        settings,
        fonts,
        subagent_models,
        shortcuts,
        share_source,
    } = options;
    // 执行器以 Rc 共享进状态闭包（iced 的状态构造器要求可重复调用；Rc 克隆即可）。
    let executor_shared: Option<Rc<dyn CommandExecutor>> = command_executor.map(Rc::from);
    let llm_shared: Option<std::sync::Arc<dyn GuiLlmExecutor>> = llm_executor;
    let model_editor_shared: Option<Rc<dyn ModelEditor>> = model_editor;
    let file_index_shared: Option<Rc<dyn FileIndex>> = file_index;
    let file_previewer_shared: Option<Rc<dyn FilePreviewer>> = file_previewer;
    let workspace_tree_shared: Option<Rc<dyn WorkspaceTree>> = workspace_tree;
    let terminal_host_shared: Option<Rc<dyn TerminalHost>> = terminal_host;
    let background_tasks_shared: Option<Rc<dyn BackgroundTaskSource>> = background_tasks;
    // 拖拽附件的工作区根（T463）：随 RunOptions 注入，不在 GUI 内探测目录。
    let workspace_root_shared: Option<std::path::PathBuf> = workspace_root;
    let settings_shared: Option<Rc<dyn SettingsStore>> = settings;
    let fonts_shared: Option<Rc<dyn FontsSource>> = fonts;
    let hooks_shared: Option<Rc<dyn HooksSource>> = hooks;
    let automation_shared: Option<Rc<dyn AutomationSource>> = automation;
    let subagent_shared: Option<Rc<dyn SubagentModelSource>> = subagent_models;
    let share_shared: Option<Rc<dyn ShareSource>> = share_source;

    let mut app = iced::application(
        move || {
            let mut state = State::new(
                Rc::clone(&source),
                texts.clone(),
                theme,
                executor_shared.clone(),
                llm_shared.clone(),
            );
            // 侧栏项目名与模型写面在构造后注入（State::new 签名不变，测试不动）。
            state.workspace_name = workspace.clone();
            state.workspace_root = workspace_root_shared.clone();
            state.model_editor = model_editor_shared.clone();
            state.file_index = file_index_shared.clone();
            state.file_previewer = file_previewer_shared.clone();
            state.workspace_tree = workspace_tree_shared.clone();
            state.terminal_host = terminal_host_shared.clone();
            state.background_source = background_tasks_shared.clone();
            state.settings = settings_shared.clone();
            // 字号随 ui.json 恢复（主题已由装配根按偏好设置；字号由本层读回）。
            // 读取失败沿用默认 100——装配根已就同一文件显式告警，这里不重复报错。
            if let Some(store) = settings_shared.as_ref()
                && let Ok(preferences) = store.load()
            {
                state.font_scale = preferences.font_scale;
                set_font_scale_percent(preferences.font_scale);
            }
            state.fonts_source = fonts_shared.clone();
            state.hooks_source = hooks_shared.clone();
            state.automation_source = automation_shared.clone();
            state.subagent_source = subagent_shared.clone();
            state.share_source = share_shared.clone();
            // 子代理模型覆盖（T470）：启动读一次；用户级配置损坏不阻断启动，设置区显式提示。
            if subagent_shared.is_some() {
                state.refresh_subagent_models();
            }
            // 工作区顶栏状态（T465／FR-835）：启动读一次；git 不可用不阻断启动，
            // 顶栏显示显式失败原因（零变更与“未取得”不混淆）。
            match executor_shared.as_ref() {
                Some(executor) => match executor.workspace_status() {
                    Ok(view) => state.workspace_status = Some(view),
                    Err(error) => state.workspace_status_error = Some(error.to_string()),
                },
                None => {
                    state.workspace_status_error =
                        Some(state.texts.resolve("gui.workspace.unavailable").to_string())
                }
            }
            // 快捷键覆盖（T444）：非法项已在配置加载期拒绝；这里仍走一次显式解算。
            state.set_shortcuts(&shortcuts);
            state
        },
        update,
        view,
    )
    .title(|state: &State| state.title())
    .theme(|state: &State| state.theme.iced())
    .subscription(subscription)
    .window(window::Settings {
        size: WINDOW_SIZE,
        position: window::Position::Centered,
        // 图标缺失不阻止启动（取 `None` 即系统默认图标）：图标是标识，不是功能。
        icon: window::icon::from_rgba(
            WINDOW_ICON_RGBA.to_vec(),
            WINDOW_ICON_SIZE,
            WINDOW_ICON_SIZE,
        )
        .ok(),
        ..window::Settings::default()
    })
    .default_font(Font::with_name("Inter"));
    for bytes in [FONT_INTER, FONT_NOTO, FONT_JETBRAINS, FONT_SARASA] {
        app = app.font(bytes.to_vec());
    }
    app.run()
}

/// 字符是否属于 CJK 区（汉字、假名、CJK 标点与全角符号）。
fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF
    )
}

/// 四类文本的字体（FR-716）：比例／等宽 × 拉丁／CJK。
fn font_for(cjk: bool, mono: bool) -> Font {
    match (mono, cjk) {
        (false, false) => Font::with_name("Inter"),
        (false, true) => Font::with_name("Noto Sans CJK SC"),
        (true, false) => Font::with_name("JetBrains Mono"),
        (true, true) => Font::with_name("Sarasa Mono SC"),
    }
}

/// 按字号缩放百分比换算显示尺寸（T445；设置面板字号预览行显式用）。
fn scaled_font(base: f32, scale: u8) -> f32 {
    base * f32::from(scale) / 100.0
}

/// 进程级字号百分比（T445 全局渲染缩放）：所有视图文本经此换算。
///
/// GUI 视图在单一主线程构建；字号设置消息与启动恢复在改动时写入，渲染时读取。
/// 默认 100（不缩放）。测试不断言渲染尺寸，故静态取值不造成断言污染；需要尺寸的
/// 测试在末尾复位，避免跨用例串扰。
static FONT_SCALE_PERCENT: AtomicU32 = AtomicU32::new(FONT_SCALE_DEFAULT as u32);

/// 读取当前全局字号百分比。
fn current_font_scale_percent() -> u32 {
    FONT_SCALE_PERCENT.load(Ordering::Relaxed)
}

/// 同步进程级字号缩放（字号设置消息与启动恢复调用）。
fn set_font_scale_percent(scale: u8) {
    FONT_SCALE_PERCENT.store(u32::from(scale), Ordering::Relaxed);
}

/// 全局渲染缩放后的文本字号（T445；跨整棵视图树生效，默认不缩放）。
fn scaled_size(base: f32) -> f32 {
    base * current_font_scale_percent() as f32 / 100.0
}

/// 按“拉丁 / CJK”切分文本，保证每段显式使用对应字体（不依赖回退顺序）。
fn split_runs(line: &str) -> Vec<(bool, &str)> {
    let mut runs: Vec<(bool, &str)> = Vec::new();
    let mut start = 0;
    let mut current: Option<bool> = None;
    for (index, ch) in line.char_indices() {
        let cjk = is_cjk(ch);
        match current {
            Some(value) if value == cjk => {}
            Some(value) => {
                runs.push((value, &line[start..index]));
                start = index;
                current = Some(cjk);
            }
            None => current = Some(cjk),
        }
    }
    if let Some(value) = current {
        runs.push((value, &line[start..]));
    }
    runs
}

/// 一行富文本：按字符类别分段指定字体。
fn rich_line(line: &str, mono: bool, size: f32) -> Element<'static, Message> {
    let spans: Vec<text::Span<'static, (), Font>> = split_runs(line)
        .into_iter()
        .map(|(cjk, run)| {
            span(run.to_string())
                .font(font_for(cjk, mono))
                .size(scaled_size(size))
        })
        .collect();
    rich_text(spans).into()
}

/// 单色富文本行（diff 着色用；字体选择与 [`rich_line`] 同源，不改字形）。
fn colored_line(line: &str, mono: bool, size: f32, color: Color) -> Element<'static, Message> {
    let spans: Vec<text::Span<'static, (), Font>> = split_runs(line)
        .into_iter()
        .map(|(cjk, run)| {
            span(run.to_string())
                .font(font_for(cjk, mono))
                .size(scaled_size(size))
                .color(color)
        })
        .collect();
    rich_text(spans).into()
}

/// diff 行色（T260）：`+` 增、`-` 删、其余上下文；颜色只作增强，前缀始终保留。
fn diff_line_color(theme: GuiTheme, marker: char) -> Color {
    let (added, removed) = theme.diff_colors();
    let (_, foreground) = theme.colors();
    match marker {
        '+' => added,
        '-' => removed,
        _ => foreground,
    }
}

/// RTL 行序镜像（FR-766／T279）：LTR 保持登记序，RTL 反转使逻辑首项出现在最右。
///
/// 只重排容器的子项顺序，不改元素自身样式与文本内容（字形走向与 BiDi 由系统
/// 文本栈处理）；GUI 界面不使用方向性字形，箭头翻转因此不涉及。
fn mirrored_order<T>(rtl: bool, children: Vec<T>) -> Vec<T> {
    if rtl {
        let mut ordered = children;
        ordered.reverse();
        ordered
    } else {
        children
    }
}

fn update(state: &mut State, message: Message) -> Task<Message> {
    // turn 运行中：后台线程持有连接锁——除进度/完成/窗口事件外的一切消息冻结在
    // 当前画面（任何触库操作都会阻塞等待锁，冻结优于卡死；完成后自动刷新）。
    if state.turn_running {
        match message {
            Message::ChatProgress(count, delta) => {
                state.chat_progress = count;
                append_streaming(&mut state.chat_streaming, &delta);
            }
            // 工具信号与审批必须照常处理：turn 线程可能正阻塞等待决定。
            Message::ToolSignal(signal) => apply_tool_signal(state, signal),
            // 工具卡内联 diff 展开／折叠只改视图状态、不触库，运行期也须可达（T446）。
            Message::ToolDiffToggle(id) => toggle_tool_diff(state, &id),
            // 取消必须穿透冻结门：取消经标记目录跨线程生效（不触库、不取连接锁）；
            // ADR-087 修订前该消息被冻结吞掉，运行中取消按钮实际不可达。
            Message::ChatCancel => chat_cancel(state),
            Message::ApprovalPending(request) => {
                state.approval = Some(request);
                state.approval_status = None;
            }
            Message::ApprovalDecide(answer) => decide_approval(state, answer),
            // 面板关闭不触库；打开要取数，turn 期间保持冻结（不阻塞界面）。
            Message::TogglePanels => {
                state.panels_open = false;
                state.panel_status = None;
            }
            // T447：目标命令穿透冻结门——只入队（不触库），回合结束后按序执行；
            // 普通提示仍冻结并显式提示忙碌。
            Message::ChatSubmit => {
                let parsed = whcode_app::parse_goal_command(state.chat_input.trim());
                if matches!(parsed, whcode_app::ParsedGoal::NotGoal) {
                    state.chat_last = Some(state.texts.resolve("gui.palette.busy").to_string());
                } else {
                    handle_goal_input(state, parsed);
                }
            }
            Message::ChatDone(result) => {
                state.turn_running = false;
                state.active_request_id = None;
                state.chat_progress = 0;
                state.chat_streaming.clear();
                state.approval = None;
                state.approvals = None;
                match result {
                    Ok(summary) => {
                        state.chat_last = Some(summary);
                        // 附件一次性消费（T463）：成功后清空 Composer 附件列表。
                        state.attachments.clear();
                        state.attachment_feedback = None;
                        state.prepare();
                        if let Some(session) = state.active_turn_session.clone() {
                            state.load_file_changes();
                            state.load_todos();
                            state.route_notice(&session, "turn_finished");
                        }
                    }
                    Err(err) => {
                        state.chat_last =
                            Some(format!("{}: {err}", state.texts.resolve("gui.chat.error")));
                    }
                }
                // T447：回合结束后按入队顺序执行等待的目标命令（保序，不丢弃）。
                state.drain_pending_goals();
            }
            Message::Resized(size) => state.apply_window_size(size),
            // 命令面板开关与浏览不触库（T444）；执行类消息在冻结门内显式提示忙碌。
            Message::Shortcut(shortcut) => {
                let opens = state
                    .bindings
                    .action_for(shortcut)
                    .is_some_and(|action| action.effect == palette::Effect::OpenPalette);
                if opens {
                    state.palette.toggle();
                    if state.palette.open {
                        return iced::widget::operation::focus(PALETTE_INPUT_ID);
                    }
                    return Task::none();
                }
                state.palette_notice = Some(state.texts.resolve("gui.palette.busy").to_string());
            }
            Message::PaletteQueryChanged(query) => {
                if state.palette.open {
                    state.palette.set_query(query);
                }
            }
            Message::PaletteScope(scope) => {
                if state.palette.open {
                    state.palette.set_scope(scope);
                }
            }
            Message::PaletteMove(delta) => {
                if state.palette.open {
                    let len = state.palette_visible().len();
                    state.palette.selected =
                        palette::moved_selection(state.palette.selected, delta, len);
                }
            }
            Message::PaletteClose => state.palette.close(),
            Message::PaletteConfirm | Message::PaletteRun(_) => {
                state.palette_notice = Some(state.texts.resolve("gui.palette.busy").to_string());
            }
            _ => {}
        }
        return Task::none();
    }
    match message {
        // —— 命令面板与快捷键（T444／FR-815）——
        Message::Shortcut(shortcut) => return palette_shortcut(state, shortcut),
        Message::PaletteQueryChanged(query) => {
            if state.palette.open {
                state.palette.set_query(query);
            }
            return Task::none();
        }
        Message::PaletteScope(scope) => {
            if state.palette.open {
                state.palette.set_scope(scope);
            }
            return Task::none();
        }
        Message::PaletteMove(delta) => {
            if state.palette.open {
                let len = state.palette_visible().len();
                state.palette.selected =
                    palette::moved_selection(state.palette.selected, delta, len);
            }
            return Task::none();
        }
        Message::PaletteConfirm => {
            if state.palette.open {
                return palette_confirm(state, None);
            }
            return Task::none();
        }
        Message::PaletteRun(index) => {
            if state.palette.open {
                return palette_confirm(state, Some(index));
            }
            return Task::none();
        }
        Message::PaletteClose => {
            state.palette.close();
            return Task::none();
        }
        Message::ContentSearchChanged(text) => {
            state.content_query = text;
            return Task::none();
        }
        Message::ContentSearchSubmit => {
            // turn 运行期间消息被 update 顶部的冻结门拦截，不会到达这里；
            // 连接锁被后台线程持有，任何触库动作都必须等待——冻结优于卡死。
            let needle = state.content_query.trim().to_string();
            if needle.is_empty() {
                state.content_status =
                    Some(state.texts.resolve("gui.content.empty_query").to_string());
                return Task::none();
            }
            match state
                .source
                .content_search(&needle, whcode_app::CONTENT_SEARCH_DEFAULT_LIMIT)
            {
                Ok(hits) => {
                    state.content_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.content.hits", &[("count", &hits.len().to_string())]),
                    );
                    state.content_hits = hits;
                }
                Err(err) => {
                    // 显式失败：数据源不支持、检索词非法或存储错误都可见。
                    state.content_hits.clear();
                    state.content_status = Some(err.message);
                }
            }
            return Task::none();
        }
        Message::SessionFilterChanged(text) => {
            state.session_filter = text;
            state.session_page = 0;
            state.apply_session_view();
            return Task::none();
        }
        Message::SessionPage(delta) => {
            state.session_page = state
                .session_page
                .saturating_add_signed(delta as isize)
                .min(state.session_pages().saturating_sub(1));
            return Task::none();
        }
        Message::OpenDraft => {
            // 切换走当前会话前先存草稿（有归属才写）。
            state.save_draft();
            state.draft_active = true;
            state.selected = None;
            state.view = ViewId::Chat;
            state.prepare();
            return Task::none();
        }
        Message::CloseDraft => {
            state.draft_active = false;
            state.prepare();
            return Task::none();
        }
        Message::ToggleSidePane => {
            state.side_pane_open = !state.side_pane_open;
            if state.side_pane_open {
                match state.side_tab {
                    SidePaneTab::Files => state.ensure_tree_root(),
                    SidePaneTab::Tasks => state.load_side_tasks(),
                    SidePaneTab::Diff => state.load_side_diff(),
                    SidePaneTab::Terminal => state.ensure_terminal_open(),
                    SidePaneTab::Bash => state.load_background_tasks(),
                }
            }
            return Task::none();
        }
        Message::SideTab(tab) => {
            state.side_tab = tab;
            match tab {
                SidePaneTab::Files => state.ensure_tree_root(),
                SidePaneTab::Tasks => state.load_side_tasks(),
                SidePaneTab::Diff => state.load_side_diff(),
                SidePaneTab::Terminal => state.ensure_terminal_open(),
                SidePaneTab::Bash => state.load_background_tasks(),
            }
            return Task::none();
        }
        Message::SideToggleDir(path) => {
            state.toggle_tree_dir(&path);
            return Task::none();
        }
        Message::SideReload => {
            state.tree_entries.clear();
            state.tree_expanded.clear();
            state.side_preview = None;
            match state.side_tab {
                SidePaneTab::Files => state.ensure_tree_root(),
                SidePaneTab::Tasks => state.load_side_tasks(),
                SidePaneTab::Diff => state.load_side_diff(),
                SidePaneTab::Terminal => state.restart_terminal(),
                SidePaneTab::Bash => state.load_background_tasks(),
            }
            return Task::none();
        }
        Message::SideFileOpen(path) => {
            state.open_side_file(&path);
            return Task::none();
        }
        Message::SideClose => {
            // 关闭面板即回收终端（ADR-114：显式释放，不残留子进程）。
            state.close_terminal();
            state.side_pane_open = false;
            return Task::none();
        }
        Message::ChangesToggle => {
            state.changes_open = !state.changes_open;
            return Task::none();
        }
        Message::ChangesClose => {
            state.changes_open = false;
            return Task::none();
        }
        Message::GitToggle => {
            state.git_open = !state.git_open;
            if state.git_open && state.workspace_status.is_none() {
                // 首次打开若无快照，显式读一次（与顶栏刷新同源）。
                let _ = update(state, Message::WorkspaceStatusRefresh);
            }
            return Task::none();
        }
        Message::GitClose => {
            state.git_open = false;
            return Task::none();
        }
        // T474／FR-844：分享预检 → 确认导出两段式；取消不生成包。
        Message::SharePlanStart => {
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(session_id) = state.selected_session() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_session").to_string());
                return Task::none();
            };
            match source.plan(&session_id) {
                Ok(plan) => {
                    state.share_plan = Some(plan);
                    state.share_status = None;
                }
                Err(error) => {
                    state.share_plan = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareConfirm => {
            let Some(plan) = state.share_plan.clone() else {
                return Task::none();
            };
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            // 固定工作区内相对路径；装配根负责目录创建、越界拒绝与不覆盖。
            let out = format!(".whcode/share/{}.json", plan.session_id);
            match source.export(&plan.session_id, &out, &plan.confirmation) {
                Ok(export) => {
                    state.share_plan = None;
                    state.share_last_out = Some(out);
                    state.share_revoke = None;
                    state.share_status = Some(state.texts.resolve_fmt(
                        "gui.share.done",
                        &[("path", &export.path), ("hash", &export.sha256)],
                    ));
                }
                Err(error) => {
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareCancel => {
            state.share_plan = None;
            state.share_status = None;
            state.share_revoke = None;
            return Task::none();
        }
        Message::ShareRevokeStart => {
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(out) = state.share_last_out.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            match source.plan_revoke(&out) {
                Ok(plan) => {
                    state.share_revoke = Some(plan);
                    state.share_status = None;
                }
                Err(error) => {
                    state.share_revoke = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareRevokeConfirm => {
            let Some(plan) = state.share_revoke.clone() else {
                return Task::none();
            };
            let Some(source) = state.share_source.clone() else {
                state.share_status = Some(state.texts.resolve("gui.share.no_source").to_string());
                return Task::none();
            };
            let Some(out) = state.share_last_out.clone() else {
                return Task::none();
            };
            match source.revoke(&out, &plan.confirmation) {
                Ok(revoked) => {
                    state.share_revoke = None;
                    state.share_last_out = None;
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.revoked", &[("path", &revoked.path)]),
                    );
                }
                Err(error) => {
                    state.share_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.share.failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::ShareRevokeCancel => {
            state.share_revoke = None;
            return Task::none();
        }
        Message::SidebarToggle => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            // 顶栏安全区与布局同源：收起时左侧让出浮层区域。
            state.main_chrome.sidebar_collapsed = state.sidebar_collapsed;
            return Task::none();
        }
        Message::ChangesOpenFile(path) => {
            let Some(previewer) = state.file_previewer.clone() else {
                state.op_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            state.op_feedback = match previewer.open(&path) {
                Ok(()) => Some(state.texts.resolve("gui.changes.opened").to_string()),
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        Message::ChangesCopyPath(path) => {
            state.op_feedback = Some(state.texts.resolve("gui.changes.copied").to_string());
            return iced::clipboard::write(path);
        }
        Message::WorkspaceStatusRefresh => {
            let status = match state.executor.as_ref() {
                Some(executor) => executor.workspace_status(),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match status {
                Ok(view) => {
                    state.workspace_status = Some(view);
                    state.workspace_status_error = None;
                }
                Err(error) => {
                    state.workspace_status = None;
                    state.workspace_status_error = Some(error.to_string());
                }
            }
            return Task::none();
        }
        Message::GitStageToggle { path, stage } => {
            let result = match state.executor.as_ref() {
                Some(executor) => executor.git_stage(std::slice::from_ref(&path), stage),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match result {
                Ok(_) => {
                    state.git_write_status =
                        Some(state.texts.resolve("gui.git.stage_done").to_string());
                    // 暂存与取消暂存都会改变索引侧计数，统一刷新一次。
                    let _ = update(state, Message::WorkspaceStatusRefresh);
                }
                Err(error) => {
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.stage_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitInputChanged(value) => {
            state.git_commit_message = value;
            state.git_commit_confirm = None;
            return Task::none();
        }
        Message::GitCommitPrepare => {
            match whcode_app::workspace::validate_commit_message(&state.git_commit_message) {
                Ok(message) => {
                    state.git_commit_confirm = Some(message);
                    state.git_write_status = None;
                }
                Err(error) => {
                    state.git_commit_confirm = None;
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitConfirm => {
            let Some(message) = state.git_commit_confirm.clone() else {
                return Task::none();
            };
            let result = match state.executor.as_ref() {
                Some(executor) => executor.git_commit(&message),
                None => Err(whcode_domain::WhError::invalid_state(
                    state.texts.resolve("gui.workspace.unavailable").to_string(),
                )),
            };
            match result {
                Ok(outcome) => {
                    state.git_commit_confirm = None;
                    state.git_commit_message.clear();
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_done", &[("message", &outcome.message)]),
                    );
                    let _ = update(state, Message::WorkspaceStatusRefresh);
                }
                Err(error) => {
                    state.git_write_status = Some(
                        state
                            .texts
                            .resolve_fmt("gui.git.commit_failed", &[("error", &error.to_string())]),
                    );
                }
            }
            return Task::none();
        }
        Message::GitCommitCancel => {
            state.git_commit_confirm = None;
            return Task::none();
        }
        Message::ActivityToggle => {
            state.activity_open = !state.activity_open;
            return Task::none();
        }
        Message::ActivityClose => {
            state.activity_open = false;
            return Task::none();
        }
        Message::TodoToggle => {
            state.todo_open = !state.todo_open;
            return Task::none();
        }
        Message::TodoClose => {
            state.todo_open = false;
            return Task::none();
        }
        Message::RailHover(position) => {
            state.rail_hover = position;
            return Task::none();
        }
        Message::RailJump(position) => {
            let queries = query_indexes(&state.chat_history).len();
            let fraction = rail_offset(position, queries);
            return iced::widget::operation::snap_to(
                iced::widget::Id::new(CHAT_SCROLL_ID),
                iced::widget::operation::RelativeOffset::<Option<f32>> {
                    x: None,
                    y: Some(fraction),
                },
            );
        }
        Message::EditStart(ordinal) => {
            if let Some(text) = user_message(&state.chat_history, ordinal) {
                state.editing_user = Some(ordinal);
                state.chat_input = text.to_string();
            }
            return Task::none();
        }
        Message::EditCancel => {
            state.editing_user = None;
            return Task::none();
        }
        Message::EditResetToggle => {
            state.edit_reset_files = !state.edit_reset_files;
            return Task::none();
        }
        Message::TerminalInputChanged(text) => {
            state.terminal_input = text.chars().take(TERMINAL_MAX_INPUT).collect();
            return Task::none();
        }
        Message::TerminalSubmit => {
            let line = std::mem::take(&mut state.terminal_input);
            match state.terminal_session.as_mut() {
                Some(session) => {
                    if let Err(err) = session.write_line(&line) {
                        state.terminal_status =
                            Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
                    }
                }
                None => {
                    state.terminal_status =
                        Some(state.texts.resolve("gui.chat.not_supported").to_string())
                }
            }
            return Task::none();
        }
        Message::TerminalOutput(event) => {
            state.append_terminal_output(&event);
            return Task::none();
        }
        Message::SessionSortChanged(sort) => {
            state.session_page = 0;
            state.session_sort = sort;
            state.apply_session_view();
            return Task::none();
        }
        Message::SessionArchivedToggled(on) => {
            state.session_show_archived = on;
            state.apply_session_view();
            return Task::none();
        }
        Message::ChatProgress(_, _) | Message::ChatDone(_) => {
            // turn 未在运行（完成后送达的尾消息），无状态可更新。
        }
        // 迟到的工具/审批消息：turn 已结束，不留下悬挂对话框。
        Message::ToolSignal(_) | Message::ApprovalPending(_) | Message::ApprovalDecide(_) => {}
        Message::SelectView(view) => {
            state.aux_view = None;
            state.view = view;
            state.prepare();
            return Task::none();
        }
        Message::BackToProject => {
            state.save_draft();
            state.selected = None;
            state.view = ViewId::Sessions;
            state.prepare();
            return Task::none();
        }
        // ADR-102：Tab 环序切换（-1 后退、+1 前进），到端点回绕。
        // 输入态（操作面板／对话输入）与 turn 运行期间不切换——键盘归输入控件。
        Message::CycleView(step) => {
            if state.op_mode.is_some() || state.view == ViewId::Chat || state.turn_running {
                return Task::none();
            }
            let count = ViewId::ALL.len() as i32;
            let current = ViewId::ALL
                .iter()
                .position(|item| *item == state.view)
                .unwrap_or(0) as i32;
            let next = (current + step).rem_euclid(count);
            if let Some(view) = ViewId::ALL.get(next as usize).copied() {
                state.view = view;
                state.prepare();
            }
            return Task::none();
        }
        Message::SelectSession(index) => {
            if index < state.session_ids.len() {
                state.save_draft();
                state.draft_active = false;
                state.aux_view = None;
                state.selected = Some(index);
                state.assign_focused_pane(state.session_ids.get(index).cloned());
                state.view = ViewId::Chat;
                state.prepare();
                state.load_todos();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::NextSession => {
            if !state.session_ids.is_empty() {
                state.save_draft();
                state.draft_active = false;
                state.selected = Some(
                    state
                        .selected
                        .map_or(0, |index| (index + 1).min(state.session_ids.len() - 1)),
                );
                state.view = ViewId::Sessions;
                state.assign_focused_pane(state.selected_session());
                state.prepare();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::PrevSession => {
            if !state.session_ids.is_empty() {
                state.save_draft();
                state.draft_active = false;
                state.selected = Some(state.selected.map_or(0, |index| index.saturating_sub(1)));
                state.view = ViewId::Sessions;
                state.assign_focused_pane(state.selected_session());
                state.prepare();
                state.restore_draft();
                state.refresh_panes();
                state.persist_layout();
            }
            return Task::none();
        }
        Message::WindowClose(id) => {
            state.save_draft();
            return iced::window::close(id);
        }
        // T479：辅助主视图（自动化／插件市场）与主视图顶栏。
        Message::OpenAux(aux) => {
            state.aux_view = Some(aux);
            if aux == main_window::AuxView::Automations {
                state.refresh_automation();
            }
            return Task::none();
        }
        Message::CloseAux => {
            state.aux_view = None;
            state.aux_help = false;
            return Task::none();
        }
        Message::AuxHelpToggle => {
            state.aux_help = !state.aux_help;
            return Task::none();
        }
        Message::WindowDrag => {
            return iced::window::oldest().and_then(iced::window::drag);
        }
        Message::WindowMinimize => {
            return iced::window::oldest().and_then(|id| iced::window::minimize(id, true));
        }
        Message::WindowToggleMaximize => {
            return iced::window::oldest().and_then(iced::window::toggle_maximize);
        }
        Message::WindowControlsClose => {
            state.save_draft();
            return iced::window::oldest().and_then(iced::window::close);
        }
        Message::PaneCount(count) => {
            state.set_pane_count(count);
            return Task::none();
        }
        Message::PaneFocus(index) => {
            state.focus_pane(index);
            return Task::none();
        }
        Message::PaneSelect(index, session) => {
            state.assign_pane(index, session);
            return Task::none();
        }
        Message::PaneClose(index) => {
            state.close_pane(index);
            return Task::none();
        }
        Message::ToolDiffToggle(id) => {
            toggle_tool_diff(state, &id);
            return Task::none();
        }
        Message::FocusNextPane => {
            if state.pane_count > 1 {
                state.focus_pane((state.pane_focus + 1) % state.pane_count);
            }
            return Task::none();
        }
        Message::Refresh => {
            state.prepare();
            return Task::none();
        }
        Message::CycleTheme => {
            state.theme = state.theme.next();
            return Task::none();
        }
        Message::ThemeSet(theme) => {
            state.theme = theme;
            state.save_preferences();
            return Task::none();
        }
        Message::SettingsReset => {
            state.theme = GuiTheme::default();
            state.save_preferences();
            return Task::none();
        }
        Message::FontsRefresh => {
            state.refresh_fonts();
            return Task::none();
        }
        Message::HooksRefresh => {
            state.refresh_hooks();
            return Task::none();
        }
        Message::HookTrust(id) => {
            state.trust_hook(&id);
            return Task::none();
        }
        Message::HookRevoke(id) => {
            state.revoke_hook(&id);
            return Task::none();
        }
        Message::AutomationRefresh => {
            state.refresh_automation();
            return Task::none();
        }
        Message::SubagentRefresh => {
            state.refresh_subagent_models();
            return Task::none();
        }
        Message::SubagentReset => {
            state.reset_subagent_models();
            return Task::none();
        }
        Message::SubagentSetDefault(agent) => {
            state.set_subagent_state(&agent, SubagentEdit::Default);
            return Task::none();
        }
        Message::SubagentSetInherit(agent) => {
            state.set_subagent_state(&agent, SubagentEdit::InheritParent);
            return Task::none();
        }
        Message::SubagentFormOpen(agent) => {
            state.open_subagent_form(&agent);
            return Task::none();
        }
        Message::SubagentFormField(field, value) => {
            if let Some(form) = state.subagent_form.as_mut() {
                match field {
                    SubagentFormField::Provider => form.provider = value,
                    SubagentFormField::Model => form.model = value,
                    SubagentFormField::Thought => form.thought = value,
                }
            }
            return Task::none();
        }
        Message::SubagentFormSave => {
            state.save_subagent_form();
            return Task::none();
        }
        Message::SubagentFormCancel => {
            state.subagent_form = None;
            return Task::none();
        }
        Message::FontScaleDecrease => {
            let next = state.font_scale.saturating_sub(FONT_SCALE_STEP);
            state.set_font_scale(next);
            return Task::none();
        }
        Message::FontScaleIncrease => {
            let next = state.font_scale.saturating_add(FONT_SCALE_STEP);
            state.set_font_scale(next);
            return Task::none();
        }
        Message::FontScaleReset => {
            state.set_font_scale(FONT_SCALE_DEFAULT);
            return Task::none();
        }
        Message::PreviewOpen => {
            let Some(previewer) = state.file_previewer.clone() else {
                state.preview_status =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            let Some(preview) = state.preview.clone() else {
                return Task::none();
            };
            state.preview_status = match previewer.open(&preview.path) {
                Ok(()) => None,
                Err(err) => Some(
                    state
                        .texts
                        .resolve_fmt("gui.preview.open_failed", &[("error", &err.to_string())]),
                ),
            };
            return Task::none();
        }
        Message::Resized(size) => {
            state.apply_window_size(size);
            return Task::none();
        }
        Message::Key(key) => {
            // 命令面板打开时键盘由搜索框接管（T444）：裸字符不触发全局快捷键。
            if state.palette.open {
                return Task::none();
            }
            // 面板打开时只接受 `s`（关闭）与 Esc（关闭）；其余键不穿透到视图切换。
            if state.panels_open {
                if key == 's' {
                    let _ = update(state, Message::TogglePanels);
                }
                return Task::none();
            }
            // 全局快捷键仅在「无文本输入场景」生效：对话视图与操作面板打开时，
            // 键盘由文本输入控件接管（数字与 j/k/r/t/q 是内容而非命令）。
            if state.op_mode.is_some() || state.view == ViewId::Chat {
                return Task::none();
            }
            match key {
                '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8' => {
                    let index = (key.to_digit(10).unwrap_or(1) as usize).saturating_sub(1);
                    if let Some(view) = ViewId::ALL.get(index).copied() {
                        let _ = update(state, Message::SelectView(view));
                    }
                    return Task::none();
                }
                // ADR-092／FR-800 批 2：第 11 视图（数字键已用尽，取 `-`）。
                '-' => {
                    let _ = update(state, Message::SelectView(ViewId::Runtime));
                    return Task::none();
                }
                'j' => {
                    let _ = update(state, Message::NextSession);
                    return Task::none();
                }
                'k' => {
                    let _ = update(state, Message::PrevSession);
                    return Task::none();
                }
                'r' => {
                    let _ = update(state, Message::Refresh);
                    return Task::none();
                }
                't' => {
                    let _ = update(state, Message::CycleTheme);
                    return Task::none();
                }
                's' => {
                    let _ = update(state, Message::TogglePanels);
                    return Task::none();
                }
                // ADR-091／FR-799 读面详情键位（按视图门控，避开全局键位）。
                'e' if state.view == ViewId::Events => {
                    let index = state.event_selected.unwrap_or(0);
                    let _ = update(state, Message::EventDetail(index));
                    return Task::none();
                }
                'v' if state.view == ViewId::Spec => {
                    let _ = update(state, Message::SpecGate("validate"));
                    return Task::none();
                }
                'z' if state.view == ViewId::Spec => {
                    let _ = update(state, Message::SpecGate("analyze"));
                    return Task::none();
                }
                'o' if state.view == ViewId::Spec => {
                    let _ = update(state, Message::SpecGate("converge"));
                    return Task::none();
                }
                // ADR-092／FR-800：Spec 写面键位（与 TUI 同语义，按视图门控）。
                'n' if state.view == ViewId::Spec => {
                    let _ = update(state, Message::OpStart(OpMode::SpecNext));
                    return Task::none();
                }
                'F' if state.view == ViewId::Spec => {
                    let _ = update(
                        state,
                        Message::OpStart(OpMode::SpecForceAdvance { to: None }),
                    );
                    return Task::none();
                }
                'q' => return iced::exit(),
                _ => return Task::none(),
            }
        }
        Message::EscapeKey => {
            if state.palette.open {
                state.palette.close();
            } else if state.panels_open {
                state.panels_open = false;
                state.panel_status = None;
            } else if state.op_mode.take().is_some() {
                state.op_input.clear();
                state.op_feedback = None;
            } else {
                return iced::exit();
            }
        }
        Message::ChatProviderChanged(value) => state.set_chat_provider(value),
        Message::ChatModelChanged(value) => state.set_chat_model(value),
        Message::ChatThinkingChanged(value) => state.chat_thinking = value,
        Message::ChatInputChanged(value) => state.chat_input = value,
        Message::CopyText(text) => return iced::clipboard::write(text),
        Message::SkillMentionPick(name) => apply_skill_mention(&mut state.chat_input, &name),
        Message::ChatSubmit => {
            return match state.editing_user {
                Some(ordinal) => edit_submit(state, ordinal),
                None => chat_submit(state),
            };
        }
        Message::ChatCancel => chat_cancel(state),
        Message::ShowModels => {
            state.model_status = match state.llm.as_ref() {
                Some(llm) => Some(match llm.model_summary() {
                    Ok(summary) => summary,
                    Err(err) => format!("llm.models 失败：{err}"),
                }),
                None => Some("llm.models: not_supported（未注入 LLM 执行器）".to_string()),
            };
            return Task::none();
        }
        Message::ShowSkills => {
            state.chat_last = Some(skill_catalog_line(state));
            return Task::none();
        }
        // —— 添加模型（ADR-102）——
        Message::OpenModelForm => {
            state.model_form = Some(ModelDraft::default());
            state.model_form_status = None;
            return Task::none();
        }
        Message::CloseModelForm => {
            state.model_form = None;
            state.model_form_status = None;
            return Task::none();
        }
        Message::ModelFieldChanged(field, value) => {
            if let Some(draft) = state.model_form.as_mut() {
                match field {
                    ModelField::Name => draft.name = value,
                    ModelField::BaseUrl => draft.base_url = value,
                    ModelField::Model => draft.model = value,
                    ModelField::Credential => draft.credential_env = value,
                }
            }
            return Task::none();
        }
        Message::ModelProtocolChanged(value) => {
            if let Some(draft) = state.model_form.as_mut() {
                draft.protocol = value;
            }
            return Task::none();
        }
        Message::SaveModel => {
            let Some(draft) = state.model_form.clone() else {
                return Task::none();
            };
            let Some(editor) = state.model_editor.clone() else {
                state.model_form_status =
                    Some(state.texts.resolve("gui.model.no_editor").to_string());
                return Task::none();
            };
            state.model_form_status = Some(match editor.add(&draft) {
                Ok(path) => {
                    state.model_form = None;
                    state
                        .texts
                        .resolve_fmt("gui.model.saved", &[("path", &path)])
                }
                Err(err) => state
                    .texts
                    .resolve_fmt("gui.model.save_failed", &[("error", &err.to_string())]),
            });
            return Task::none();
        }
        Message::PlanToggle => {
            if state.snapshot.plan_active {
                // T447：退出计划模式恢复写操作，需人工确认；运行中拒绝。
                if state.turn_running {
                    state.op_feedback = Some(state.texts.resolve("gui.plan.busy").to_string());
                    return Task::none();
                }
                state.plan_exit_pending = true;
                return Task::none();
            }
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionPlanSet {
                    session_id: session,
                    active: true,
                },
            );
            return Task::none();
        }
        Message::PlanExitConfirm => {
            state.plan_exit_pending = false;
            if let Some(session) = state.selected_session() {
                execute(
                    state,
                    FrontendCommand::SessionPlanSet {
                        session_id: session,
                        active: false,
                    },
                );
            }
            return Task::none();
        }
        Message::PlanExitCancel => {
            state.plan_exit_pending = false;
            return Task::none();
        }
        Message::YoloEnableConfirm => {
            state.yolo_pending = false;
            if let Some(session) = state.selected_session() {
                execute(
                    state,
                    FrontendCommand::SessionPermissionModeSet {
                        session_id: session,
                        mode: "yolo".to_string(),
                    },
                );
            }
            return Task::none();
        }
        Message::YoloEnableCancel => {
            state.yolo_pending = false;
            return Task::none();
        }
        Message::TaskGroupToggle => {
            state.task_timeline = !state.task_timeline;
            return Task::none();
        }
        Message::BackgroundExpand(task_id) => {
            state.background_expanded = if state.background_expanded.as_deref() == Some(&task_id) {
                None
            } else {
                Some(task_id)
            };
            return Task::none();
        }
        Message::OpenFilePicker => {
            if let Some(index) = state.file_index.clone() {
                state.file_picker_mode = FilePickerMode::Insert;
                state.file_picker = Some((String::new(), index.files("", 20)));
            }
            return Task::none();
        }
        Message::OpenPreviewPicker => {
            // 预览入口（T446）：未接入预览器时显式提示，不打开一个必然失败的面板。
            if state.file_previewer.is_none() {
                state.op_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            }
            if let Some(index) = state.file_index.clone() {
                state.file_picker_mode = FilePickerMode::Preview;
                state.file_picker = Some((String::new(), index.files("", 20)));
            }
            return Task::none();
        }
        Message::FileQueryChanged(query) => {
            if let Some(index) = state.file_index.clone() {
                let hits = index.files(&query, 20);
                state.file_picker = Some((query, hits));
            }
            return Task::none();
        }
        Message::InsertFile(path) => {
            state.file_picker = None;
            if state.file_picker_mode == FilePickerMode::Preview {
                // 只读预览：路径与大小校验在装配根；错误显式展示，不显示空内容。
                state.preview_status = None;
                match state.file_previewer.clone() {
                    Some(previewer) => match previewer.preview(&path, PREVIEW_MAX_BYTES) {
                        Ok(preview) => state.preview = Some(preview),
                        Err(err) => {
                            state.preview = None;
                            state.preview_status = Some(format!(
                                "{}: {err}",
                                state.texts.resolve("gui.preview.error")
                            ));
                        }
                    },
                    None => {
                        state.preview_status =
                            Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                    }
                }
                return Task::none();
            }
            if !state.chat_input.is_empty() && !state.chat_input.ends_with(' ') {
                state.chat_input.push(' ');
            }
            state.chat_input.push_str(&path);
            return Task::none();
        }
        Message::CloseFilePicker => {
            state.file_picker = None;
            return Task::none();
        }
        Message::OpenAttachmentPicker => {
            // 候选与 `@ 文件` 同源；未接入索引时显式提示，不伪造候选。
            match state.file_index.clone() {
                Some(index) => {
                    state.attachment_feedback = None;
                    state.attachment_picker =
                        Some((String::new(), index.files("", ATTACHMENT_PICKER_LIMIT)));
                }
                None => {
                    state.attachment_picker = None;
                    state.attachment_feedback =
                        Some(state.texts.resolve("gui.attachment.no_index").to_string());
                }
            }
            return Task::none();
        }
        Message::AttachmentQueryChanged(query) => {
            if let Some(index) = state.file_index.clone() {
                let hits = index.files(&query, ATTACHMENT_PICKER_LIMIT);
                state.attachment_picker = Some((query, hits));
            }
            return Task::none();
        }
        Message::AttachmentAdd(path) => {
            state.attachment_picker = None;
            push_composer_attachment(state, path);
            return Task::none();
        }
        Message::AttachmentDropped(path) => {
            // 拖拽路径是系统给的绝对路径；必须落在注入的工作区根内，再归一为相对路径。
            let Some(root) = state.workspace_root.as_deref() else {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            };
            let Ok(relative) = path.strip_prefix(root) else {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            };
            let name = relative.to_string_lossy().replace('\\', "/");
            if name.is_empty() {
                state.attachment_feedback = Some(
                    state
                        .texts
                        .resolve("gui.attachment.outside_workspace")
                        .to_string(),
                );
                return Task::none();
            }
            push_composer_attachment(state, name);
            return Task::none();
        }
        Message::AttachmentPreview(index) => {
            use whcode_app::media::{PreviewTarget, preview_target};
            let Some(item) = state.attachments.get(index).cloned() else {
                return Task::none();
            };
            // 图片对话框在 GUI 未实现；不可预览类型与图片都显式告知，不打开必然失败的面板。
            if matches!(
                preview_target(item.kind, true),
                PreviewTarget::None | PreviewTarget::ImageDialog
            ) {
                state.attachment_feedback =
                    Some(state.texts.resolve("gui.attachment.no_preview").to_string());
                return Task::none();
            }
            let Some(previewer) = state.file_previewer.clone() else {
                state.attachment_feedback =
                    Some(state.texts.resolve("gui.preview.no_previewer").to_string());
                return Task::none();
            };
            state.preview_status = None;
            match previewer.preview(&item.name, PREVIEW_MAX_BYTES) {
                Ok(preview) => state.preview = Some(preview),
                Err(err) => {
                    state.preview = None;
                    state.preview_status =
                        Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
                }
            }
            state.attachment_feedback = None;
            return Task::none();
        }
        Message::AttachmentRemove(index) => {
            if index < state.attachments.len() {
                state.attachments.remove(index);
            }
            return Task::none();
        }
        Message::CloseAttachmentPicker => {
            state.attachment_picker = None;
            return Task::none();
        }
        Message::ClosePreview => {
            state.preview = None;
            state.preview_status = None;
            return Task::none();
        }
        Message::ToggleDiffFold => {
            state.diff_expanded = !state.diff_expanded;
            return Task::none();
        }
        Message::OpInputChanged(value) => state.op_input = value,
        Message::TogglePin => {
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionPin {
                    session_id: session,
                    pinned: !state.selected_pinned(),
                },
            );
            return Task::none();
        }
        Message::ToggleRead => {
            let Some(session) = state.selected_session() else {
                state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            execute(
                state,
                FrontendCommand::SessionReadMark {
                    session_id: session,
                    read: state.selected_unread() > 0,
                },
            );
            return Task::none();
        }
        Message::OpStart(mode) => {
            state.op_mode = Some(mode);
            state.op_input.clear();
            state.op_feedback = None;
        }
        Message::OpPreview => op_preview(state),
        Message::OpConfirm => op_confirm(state),
        Message::RuntimeSelect(index) => {
            let name = state
                .runtime_entries
                .as_ref()
                .and_then(|entries| entries.get(index))
                .map(|entry| entry.name.clone());
            if let Some(name) = name {
                state.runtime_selected = Some(index);
                state.runtime_status(&name);
            }
        }
        Message::OpCancel => {
            state.op_mode = None;
            state.op_input.clear();
            state.op_feedback = None;
        }
        Message::TaskRetry(index) => task_action(state, index, false),
        Message::TaskAbort(index) => task_action(state, index, true),
        Message::TaskCheckpoints(index) => {
            let task = state.snapshot.tasks.get(index).map(|row| row.id.clone());
            state.checkpoints = task
                .as_deref()
                .map(|task| state.source.checkpoints(task))
                .unwrap_or_default();
            state.checkpoint_task = task;
            return Task::none();
        }
        // —— ADR-091／FR-799 读面详情（有界、按需查询、无定时器）——
        Message::EventDetail(index) => {
            state.event_selected = Some(index);
            state.event_detail = Some(match state.snapshot.events.get(index) {
                None => state
                    .texts
                    .resolve("gui.detail.index_out_of_range")
                    .to_string(),
                Some(row) => {
                    let event_id = format!("E-{}", row.seq);
                    match state.source.event_detail(&event_id) {
                        Ok(summary) => truncate_detail(&summary),
                        Err(err) => {
                            format!("{}：{}", state.texts.resolve("gui.detail.failed"), err)
                        }
                    }
                }
            });
            return Task::none();
        }
        Message::SpecGate(kind) => {
            state.spec_summary = Some(match state.selected_session() {
                None => state.texts.resolve("gui.detail.no_session").to_string(),
                Some(session) => match state.source.spec_gate_summary(&session, kind) {
                    Ok(summary) => truncate_detail(&summary),
                    Err(err) => format!("{}：{}", state.texts.resolve("gui.detail.failed"), err),
                },
            });
            return Task::none();
        }
        Message::TogglePanels => {
            if state.panels_open {
                state.panels_open = false;
                state.panel_status = None;
                return Task::none();
            }
            state.panels_open = true;
            state.panel_status = None;
            refresh_panels(state);
            state.refresh_fonts();
            state.refresh_hooks();
            state.refresh_automation();
            return Task::none();
        }
        Message::RefreshPanels => {
            if !state.turn_running {
                refresh_panels(state);
                state.refresh_fonts();
                state.refresh_hooks();
                state.refresh_automation();
            }
            return Task::none();
        }
        Message::RevokeRule(tool) => {
            let Some(executor) = state.executor.clone() else {
                state.panel_status = Some(state.texts.resolve("gui.op.not_supported").to_string());
                return Task::none();
            };
            match executor.execute(FrontendCommand::ApprovalRuleRevoke {
                tool: tool.clone(),
                now_ms: now_ms(),
            }) {
                Ok(whcode_app::CommandOutcome::ApprovalRuleRevoked { removed, .. }) => {
                    let key = if removed {
                        "settings.panels.rules.revoked"
                    } else {
                        "settings.panels.rules.missing"
                    };
                    state.panel_status = Some(state.texts.resolve_fmt(key, &[("tool", &tool)]));
                }
                Ok(_) => {
                    state.panel_status = Some(
                        state
                            .texts
                            .resolve("settings.panels.rules.failed")
                            .to_string(),
                    );
                }
                Err(err) => {
                    state.panel_status = Some(format!(
                        "{}: {err}",
                        state.texts.resolve("settings.panels.rules.failed")
                    ));
                }
            }
            refresh_panels(state);
            return Task::none();
        }
    }
    Task::none()
}

/// 高级面板取数（准备阶段；调用方保证连接锁空闲）。
fn refresh_panels(state: &mut State) {
    state.panels = state.source.panels(state.selected_session().as_deref());
    // ADR-092／FR-800 批 3：证书状态按需读取（不探测网络、不含私钥）。
    // 数据源不支持时保持 None（面板显式提示，不伪造证书状态）。
    state.tls_status = state.source.tls_status().ok();
}

/// 工具卡内联 diff 展开／折叠（T446；按 tool_call_id 定位，未知 id 不改状态）。
/// 只改视图状态、不触库，因此在 turn 冻结门内外都可达。
fn toggle_tool_diff(state: &mut State, tool_call_id: &str) {
    if let Some(card) = state
        .tool_cards
        .iter_mut()
        .find(|card| card.tool_call_id == tool_call_id)
    {
        card.diff_expanded = !card.diff_expanded;
    }
}

/// 工具信号 → 卡片状态（T256／FR-743）。Started 建卡（“运行中”），Finished 落终态、
/// 输出、错误码与实测时长。信号有损：丢掉的 Finished 只留下“运行中”的卡，不伪造完成。
fn apply_tool_signal(state: &mut State, signal: whcode_app::turn::TurnSignal) {
    use whcode_app::turn::TurnSignal;
    match signal {
        TurnSignal::ToolStarted {
            tool_call_id,
            tool_name,
            exec_id,
            ..
        } => {
            if state.tool_cards.len() >= MAX_TOOL_CARDS {
                state.tool_cards.remove(0);
            }
            state.tool_cards.push(ToolCard {
                tool_call_id,
                tool_name,
                exec_id,
                state: None,
                output: None,
                error_code: None,
                duration_ms: None,
                diff_expanded: false,
            });
        }
        TurnSignal::ToolFinished {
            tool_call_id,
            exec_id,
            state: term,
            output_value,
            error_code,
            duration_ms,
            ..
        } => {
            let Some(card) = state
                .tool_cards
                .iter_mut()
                .find(|card| card.tool_call_id == tool_call_id)
            else {
                // Started 帧丢失：不为孤立的完成事件伪造工具名。
                return;
            };
            if card.exec_id != exec_id {
                return;
            }
            card.state = Some(term);
            card.output = output_value;
            card.error_code = error_code;
            card.duration_ms = Some(duration_ms);
        }
    }
}

/// 四态决定（T256／FR-745）：把答案交给等待中的 turn 线程；失败显式可见。
fn decide_approval(state: &mut State, answer: whcode_domain::approval::ApprovalAnswer) {
    let (Some(approvals), Some(request)) = (state.approvals.as_ref(), state.approval.as_ref())
    else {
        return;
    };
    let id = request.id.clone();
    match approvals.decide(&id, answer) {
        Ok(()) => {
            state.approval = None;
            state.approval_status = Some(state.texts.resolve("gui.approval.decided").to_string());
        }
        Err(err) => {
            state.approval_status = Some(format!(
                "{}: {err}",
                state.texts.resolve("gui.approval.failed")
            ));
        }
    }
}

/// 对话提交（ADR-056）：同步 `run_turn`——执行期间界面阻塞，与 TUI 同语义。
/// 对话提交（ADR-056 Phase 2）：后台线程执行 `run_turn_with_progress`，界面不冻结。
/// 对话流式缓冲上限（FR-741 有界性；与 turn 单次输出预算 1 MiB 同量级——
/// 达到上限即停止追加，块计数照常，截断点落在字符边界）。
const CHAT_STREAMING_CAP_BYTES: usize = 1024 * 1024;
/// 对话历史拉取条数（≤ `MAX_CONVERSATION_TAIL`；渲染时再按行封顶）。
const CHAT_HISTORY_MAX: usize = 50;
/// 对话历史渲染条数上限（视图有界；仅呈现最近若干条，超出部分省略）。
const CHAT_HISTORY_RENDER: usize = 20;
/// 对话正文渲染行数上限（视图有界；超限以省略行“…”标注）。
const CHAT_RENDER_MAX_LINES: usize = 400;
/// 会话区底部 dock 预留高度（FR-812）：composer 覆盖在滚动视口底部，
/// 正文末尾留出同等高度，滚到底时最后一条消息不被输入卡遮住。
/// 取两行控件＋内边距的保守值；控件尺寸变化时由 GUI 冒烟复核。
const CHAT_DOCK_RESERVE: f32 = 132.0;
/// Changes 浮层的文件行上限（展示有界；总数另注）。
const CHANGES_PANEL_ROWS: usize = 8;
/// Changes 浮层的 Git 行上限。
const CHANGES_GIT_ROWS: usize = 12;
/// 轮次导航 rail 的显示阈值（4.2.0 上游：会话容器 ≥800px 且至少两个可导航 query）。
const RAIL_MIN_WIDTH: f32 = 800.0;
/// rail 的点击热区宽度（山峰峰值）。
const RAIL_HOT_ZONE: f32 = 24.0;
/// 对话滚动区 ID（rail 跳转目标）。
const CHAT_SCROLL_ID: &str = "chat-transcript";

/// 追加流式增量到缓冲（有界：超 `CHAT_STREAMING_CAP_BYTES` 截断并忽略后续）。
fn append_streaming(buffer: &mut String, delta: &str) {
    if buffer.len() >= CHAT_STREAMING_CAP_BYTES {
        return;
    }
    buffer.push_str(delta);
    if buffer.len() > CHAT_STREAMING_CAP_BYTES {
        let mut cut = CHAT_STREAMING_CAP_BYTES;
        while !buffer.is_char_boundary(cut) {
            cut -= 1;
        }
        buffer.truncate(cut);
    }
}

/// FR-741 markdown 最小集（标题／无序列表／代码围栏／行内码）的行级投影——
/// 纯函数可测；不引入第三方渲染器（零新增依赖、渲染预算可控），最小集之外的
/// 语法按普通文本呈现（显式口径，不伪造完整 markdown 支持）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MdLineKind {
    Heading,
    Bullet,
    Text,
    Code,
}

/// 一行投影：`kind` 决定前缀与字号，`segs` 内 `bool`＝行内码（等宽字体）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct MdLine {
    kind: MdLineKind,
    segs: Vec<(bool, String)>,
}

/// 行内切分：把 `` `code` `` 段与普通段分开（按反引号配对，奇数段为行内码）。
fn split_inline_code(line: &str) -> Vec<(bool, String)> {
    let mut parts = Vec::new();
    for (index, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        parts.push((index % 2 == 1, part.to_string()));
    }
    if parts.is_empty() {
        parts.push((false, String::new()));
    }
    parts
}

/// 把对话正文投影为行列表（FR-741 最小集；空行产出空 Text 行保结构）。
fn md_project(text: &str) -> Vec<MdLine> {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for raw in text.lines() {
        if raw.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            lines.push(MdLine {
                kind: MdLineKind::Code,
                segs: vec![(true, raw.to_string())],
            });
            continue;
        }
        let trimmed = raw.trim_start();
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            lines.push(MdLine {
                kind: MdLineKind::Heading,
                segs: split_inline_code(trimmed[hashes..].trim_start()),
            });
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            lines.push(MdLine {
                kind: MdLineKind::Bullet,
                segs: split_inline_code(rest),
            });
            continue;
        }
        lines.push(MdLine {
            kind: MdLineKind::Text,
            segs: split_inline_code(raw),
        });
    }
    lines
}

/// 投影为视图元素（有界：最多 `CHAT_RENDER_MAX_LINES` 行，超限以“…”行标注）。
fn md_elements(text: &str) -> Vec<Element<'static, Message>> {
    let mut elements = Vec::new();
    for line in md_project(text).into_iter().take(CHAT_RENDER_MAX_LINES) {
        let size = scaled_size(match line.kind {
            MdLineKind::Heading => 18.0,
            _ => 14.0,
        });
        let mut spans: Vec<text::Span<'static, (), Font>> = Vec::new();
        if line.kind == MdLineKind::Bullet {
            spans.push(
                span("• ".to_string())
                    .font(font_for(false, false))
                    .size(size),
            );
        }
        if line.segs.is_empty() {
            spans.push(
                span(" ".to_string())
                    .font(font_for(false, false))
                    .size(size),
            );
        }
        for (mono, part) in line.segs {
            spans.push(span(part).font(font_for(false, mono)).size(size));
        }
        elements.push(rich_text(spans).into());
    }
    if md_project(text).len() > CHAT_RENDER_MAX_LINES {
        elements.push(rich_line("…", false, FONT_CAPTION));
    }
    elements
}

/// 进度经有界通道 `try_send` 送达（满即丢弃——进度是有损信号）；完成消息经 oneshot
/// 保证送达。执行期间 `turn_running` 冻结其余交互。
/// 草稿晋升标题（首发输入首行截断 60 字符；空输入回默认）。
fn draft_title(input: &str) -> String {
    let first = input.lines().next().unwrap_or_default().trim();
    let title: String = first.chars().take(60).collect();
    if title.trim().is_empty() {
        "新任务".to_string()
    } else {
        title
    }
}

/// T447：聊天输入中的 `/goal`／`/target` 路由——不落模型；运行时入队保序。
fn handle_goal_input(state: &mut State, parsed: whcode_app::ParsedGoal) {
    state.chat_input.clear();
    match parsed {
        whcode_app::ParsedGoal::NotGoal => {}
        whcode_app::ParsedGoal::Empty => {
            state.chat_last = Some(state.texts.resolve("gui.goal.empty").to_string());
        }
        whcode_app::ParsedGoal::Unsupported(action) => {
            state.chat_last = Some(
                state
                    .texts
                    .resolve_fmt("gui.goal.unsupported", &[("action", action)]),
            );
        }
        whcode_app::ParsedGoal::Invalid(reason) => {
            state.chat_last = Some(
                state
                    .texts
                    .resolve_fmt("gui.goal.invalid", &[("reason", reason)]),
            );
        }
        whcode_app::ParsedGoal::Resume => dispatch_goal(state, PendingGoalCommand::Resume),
        whcode_app::ParsedGoal::Set { text, verify, .. } => {
            dispatch_goal(state, PendingGoalCommand::Set { text, verify });
        }
        whcode_app::ParsedGoal::SetVerify { command } => {
            dispatch_goal(state, PendingGoalCommand::SetVerify(command));
        }
        whcode_app::ParsedGoal::Verify => dispatch_goal(state, PendingGoalCommand::Verify),
    }
}

/// 目标命令落点：运行中入队（有界、保序），空闲直接执行。
fn dispatch_goal(state: &mut State, command: PendingGoalCommand) {
    let Some(session) = state.selected_session().as_deref().map(str::to_string) else {
        state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
        return;
    };
    if state.turn_running {
        if state.pending_goal.len() >= GOAL_QUEUE_CAPACITY {
            state.chat_last = Some(state.texts.resolve_fmt(
                "gui.goal.queue_full",
                &[("max", &GOAL_QUEUE_CAPACITY.to_string())],
            ));
            return;
        }
        state.pending_goal.push_back(command);
        let position = state.pending_goal.len();
        state.chat_last = Some(
            state
                .texts
                .resolve_fmt("gui.goal.queued", &[("n", &position.to_string())]),
        );
        return;
    }
    execute_goal(state, session, command);
}

/// 经命令门面执行一条目标命令（与面板／Web 同一路径）。
fn execute_goal(state: &mut State, session_id: String, command: PendingGoalCommand) {
    let command = match command {
        PendingGoalCommand::Set { text, verify } => FrontendCommand::GoalSet {
            session_id,
            text,
            verify,
        },
        PendingGoalCommand::SetVerify(command) => FrontendCommand::GoalVerifySet {
            session_id,
            command,
        },
        PendingGoalCommand::Resume => FrontendCommand::GoalResume { session_id },
        PendingGoalCommand::Verify => {
            // 用户驱动验证（ADR-122 §2.2）：经装配根执行器（持连接、工作区与 shell 治理）。
            let Some(executor) = state.executor.clone() else {
                state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
                return;
            };
            match executor.verify_goal(&session_id) {
                Ok(outcome) => {
                    let key = if outcome.passed {
                        "gui.goal.verify_passed"
                    } else {
                        "gui.goal.verify_failed"
                    };
                    state.chat_last = Some(
                        state
                            .texts
                            .resolve_fmt(key, &[("n", &outcome.iteration.to_string())]),
                    );
                }
                Err(err) => {
                    state.chat_last = Some(
                        state
                            .texts
                            .resolve_fmt("gui.goal.verify_error", &[("error", &err.to_string())]),
                    );
                }
            }
            state.prepare();
            return;
        }
    };
    execute(state, command);
}

/// 草稿 pane 首发晋升（T442／G2-06）：创建正式会话并原地绑定；失败显式提示。
///
/// 返回 `false` 时调用方不继续提交（未接入执行器、门面拒绝或返回形状不符）。
fn promote_draft(state: &mut State) -> bool {
    let Some(executor) = state.executor.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return false;
    };
    let title = draft_title(&state.chat_input);
    match executor.execute(FrontendCommand::SessionNew {
        title,
        model: None,
        now_ms: now_ms(),
    }) {
        Ok(whcode_app::commands::CommandOutcome::Session(row)) => {
            if let Some(index) = state.session_ids.iter().position(|id| *id == row.id) {
                state.selected = Some(index);
            }
            state.draft_active = false;
            state.assign_focused_pane(Some(row.id.clone()));
            state.prepare();
            true
        }
        Ok(_) => {
            state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
            false
        }
        Err(err) => {
            state.chat_last = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")));
            false
        }
    }
}

/// 技能目录摘要（T449／FR-820）：`/skills` 显式触发一次扫描；只读列出前 8 项，
/// 不执行 Hook、不注入正文、不发送模型。
fn skill_catalog_line(state: &State) -> String {
    let panels = state.source.panels(state.selected_session().as_deref());
    if panels.skills.is_empty() {
        return state.texts.resolve("gui.skill.empty").to_string();
    }
    let names: Vec<String> = panels
        .skills
        .iter()
        .take(8)
        .map(|skill| format!("${}", skill.name))
        .collect();
    state.texts.resolve_fmt(
        "gui.skill.list",
        &[
            ("count", &panels.skills.len().to_string()),
            ("names", &names.join(" · ")),
        ],
    )
}

/// `$` mention 查询（T449／FR-820）：取输入末尾 token；以 `$` 开头时返回其后的前缀。
fn skill_mention_query(input: &str) -> Option<&str> {
    input.split_whitespace().last()?.strip_prefix('$')
}

/// 按前缀过滤技能名（大小写不敏感；最多 8 项，与 `/skills` 摘要同界）。
fn skill_mention_candidates(state: &State, query: &str) -> Vec<String> {
    let panels = state.source.panels(state.selected_session().as_deref());
    let lower = query.to_lowercase();
    panels
        .skills
        .iter()
        .filter(|skill| lower.is_empty() || skill.name.to_lowercase().starts_with(&lower))
        .take(8)
        .map(|skill| skill.name.clone())
        .collect()
}

/// 把输入末尾的 `$query` 替换为 `$name `；末尾没有 mention 时追加（不误改历史 `$`）。
fn apply_skill_mention(input: &mut String, name: &str) {
    let mention = format!("${name}");
    if let Some(pos) = input.rfind('$') {
        let tail = &input[pos + 1..];
        if !tail.contains(char::is_whitespace) {
            input.truncate(pos);
            input.push_str(&mention);
            input.push(' ');
            return;
        }
    }
    if !input.is_empty() && !input.ends_with(' ') {
        input.push(' ');
    }
    input.push_str(&mention);
    input.push(' ');
}

/// 编辑提交（T464／FR-834）：先按编辑计划回退到目标轮次之前，再重发新文本。
///
/// 回退失败不发送、不勾销编辑态；回退成功后清空编辑态并复用普通发送。
fn edit_submit(state: &mut State, ordinal: usize) -> Task<Message> {
    let Some(session) = state.selected_session() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
        return Task::none();
    };
    let Some(plan) = state.source.edit_plan(&session, ordinal) else {
        state.chat_last = Some(state.texts.resolve("gui.chat.edit_failed").to_string());
        return Task::none();
    };
    let Some(executor) = state.executor.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return Task::none();
    };
    // T463／FR-833：勾选“同时重置文件”走装配根的先恢复后回退；未勾选保持原回退。
    let reset_files = state.edit_reset_files;
    let outcome = if reset_files {
        match executor.edit_replace(&session, plan.message_seq, true) {
            Ok(applied) => Some(format!(
                "{}：{}",
                state.texts.resolve("gui.chat.edited"),
                state.texts.resolve_fmt(
                    "gui.chat.edit_restored",
                    &[("n", &applied.restored_files.to_string())],
                )
            )),
            Err(err) => {
                state.chat_last = Some(format!(
                    "{}: {err}",
                    state.texts.resolve("gui.chat.edit_failed")
                ));
                return Task::none();
            }
        }
    } else {
        match executor.execute(FrontendCommand::SessionRewind {
            session_id: session,
            to_seq: plan.rewind_to_seq,
        }) {
            Ok(rewound) => Some(op_outcome_text(&rewound)),
            Err(err) => {
                state.chat_last = Some(format!(
                    "{}: {err}",
                    state.texts.resolve("gui.chat.edit_failed")
                ));
                return Task::none();
            }
        }
    };
    state.op_feedback = outcome;
    state.editing_user = None;
    state.edit_reset_files = false;
    state.prepare();
    chat_submit(state)
}

fn chat_submit(state: &mut State) -> Task<Message> {
    // 斜杠命令（ADR-102 功能对齐）：GUI 本地动作，不经模型、不写事件。
    // whcode composer 支持 `/` 唤起命令；这里给出等价的最小命令集，全部对应既有动作。
    let typed = state.chat_input.trim().to_string();
    // T447／FR-818：`/goal`／`/target` 是会话状态命令，不落模型、不降级为普通提示。
    let goal = whcode_app::parse_goal_command(&typed);
    if !matches!(goal, whcode_app::ParsedGoal::NotGoal) {
        handle_goal_input(state, goal);
        return Task::none();
    }
    if let Some(rest) = typed.strip_prefix('/') {
        let name = rest.split_whitespace().next().unwrap_or_default();
        let action = match name {
            "new" => Some(Message::OpStart(OpMode::SessionNew)),
            "rename" => Some(Message::OpStart(OpMode::SessionRename)),
            "archive" => Some(Message::OpStart(OpMode::SessionArchive { archived: true })),
            "unarchive" => Some(Message::OpStart(OpMode::SessionArchive { archived: false })),
            "delete" => Some(Message::OpStart(OpMode::SessionDelete)),
            "models" => Some(Message::ShowModels),
            "skill" | "skills" => Some(Message::ShowSkills),
            "theme" => Some(Message::CycleTheme),
            "help" => None,
            _ => {
                state.chat_input.clear();
                state.chat_last = Some(
                    state
                        .texts
                        .resolve_fmt("gui.chat.slash.unknown", &[("name", name)]),
                );
                return Task::none();
            }
        };
        state.chat_input.clear();
        match action {
            Some(message) => return update(state, message),
            None => {
                state.chat_last = Some(state.texts.resolve("gui.chat.slash.help").to_string());
                return Task::none();
            }
        }
    }
    let Some(llm) = state.llm.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return Task::none();
    };
    if state.chat_input.trim().is_empty() {
        state.chat_last = Some(state.texts.resolve("gui.chat.empty").to_string());
        return Task::none();
    }
    let session = match state.selected_session() {
        Some(session) => session,
        None => {
            // 任务草稿首发：未持久草稿 pane 在此刻晋升为正式会话（whcode draft 语义）。
            if !state.draft_active {
                state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            }
            if !promote_draft(state) {
                return Task::none();
            }
            let Some(session) = state.selected_session() else {
                state.chat_last = Some(state.texts.resolve("gui.chat.none").to_string());
                return Task::none();
            };
            session
        }
    };
    let provider = if state.chat_provider.trim().is_empty() {
        llm.profiles().into_iter().next().unwrap_or_default()
    } else {
        state.chat_provider.trim().to_string()
    };
    // T469／FR-839：模型与思考档位取提交时快照（None = 剖面默认／自动档位）；
    // 后台线程只持有这两个字符串，不再读界面状态。
    let model = state
        .chat_model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let thinking_level = state
        .chat_thinking
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let prompt = std::mem::take(&mut state.chat_input);
    // 草稿已转为正式提示：清空持久化草稿（保留 draft_owner，后续输入继续归属本会话）。
    state.save_draft();
    state.active_turn_session = state.selected_session();
    // 提交前最后一次读历史（连接锁仍空闲；turn 运行期间不再触库）。
    state.refresh_chat_history();
    // ADR-087 修订：request_id 提交前预生成（确定性取消），运行中存于状态供
    // Esc／取消按钮直达执行器，不再从完成摘要反解析。
    let request_id = whcode_app::llm::generate_request_id(&session, &provider, &prompt, now_ms());
    // 附件（T463／ADR-128）：GUI 只传工作区相对路径，字节读取与上限裁决在应用层。
    let attachment_specs: Vec<whcode_app::attachments::AttachmentSpec> = state
        .attachments
        .iter()
        .map(|item| whcode_app::attachments::AttachmentSpec::WorkspaceFile(item.name.clone()))
        .collect();
    state.turn_running = true;
    state.active_request_id = Some(request_id.clone());
    state.chat_progress = 0;
    state.chat_streaming.clear();
    state.tool_cards.clear();
    state.approval = None;
    state.approval_status = None;
    let (progress_tx, progress_rx) = mpsc::channel::<Message>(8);
    // 工具信号与审批走同一条有界通道（64）：卡片丢帧可接受；审批发送失败按不可用处理。
    let (signal_tx, signal_rx) = mpsc::channel::<Message>(64);
    let approvals = std::sync::Arc::new(GuiApprovals {
        inner: whcode_app::approval::InteractiveApprovals::new(),
        tx: signal_tx.clone(),
    });
    state.approvals = Some(std::sync::Arc::clone(&approvals));
    let (done_tx, done_rx) = oneshot::channel::<Result<String, WhError>>();
    std::thread::spawn(move || {
        let progress = |count: u64, delta: &str| {
            // 有界通道 try_send（&mut self，故每次克隆 Sender 保持 Fn）；满即丢弃
            // （进度是有损信号；完成消息走 oneshot 保证送达）。
            let mut sender = progress_tx.clone();
            let _ = sender.try_send(Message::ChatProgress(count, delta.to_string()));
        };
        let observer = |signal: whcode_app::turn::TurnSignal| {
            let mut sender = signal_tx.clone();
            let _ = sender.try_send(Message::ToolSignal(signal));
        };
        let result = llm.run_with_progress(
            &session,
            &provider,
            model.as_deref(),
            thinking_level.as_deref(),
            &prompt,
            &request_id,
            &attachment_specs,
            &progress,
            Some(&observer),
            Some(approvals.as_ref() as &dyn whcode_app::approval::ApprovalAnswerer),
        );
        let _ = done_tx.send(result);
    });
    let done_stream = iced::futures::stream::once(async move {
        match done_rx.await {
            Ok(result) => Message::ChatDone(result),
            Err(_) => Message::ChatDone(Err(WhError::invalid_state(
                "对话完成通道关闭（后台线程提前终止）",
            ))),
        }
    });
    Task::stream(progress_rx.chain(signal_rx).chain(done_stream))
}

/// 取消正在运行的调用（ADR-087 修订：请求 ID 取提交前预生成的
/// `active_request_id`——不再从完成摘要反解析，运行中取消才真正可达）。
fn chat_cancel(state: &mut State) {
    let Some(llm) = state.llm.as_ref() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.not_supported").to_string());
        return;
    };
    let Some(request_id) = state.active_request_id.clone() else {
        state.chat_last = Some(state.texts.resolve("gui.chat.no_request").to_string());
        return;
    };
    match llm.cancel(&request_id) {
        Ok(summary) => state.chat_last = Some(summary),
        Err(err) => {
            state.chat_last = Some(format!("{}: {err}", state.texts.resolve("gui.chat.error")));
        }
    }
}

/// 会话/任务/清理写命令统一入口：Capability 与确认语义由 `execute_command` 承担。
fn execute(state: &mut State, command: FrontendCommand) {
    let Some(executor) = state.executor.as_ref() else {
        state.op_feedback = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return;
    };
    match executor.execute(command) {
        Ok(outcome) => {
            state.op_feedback = Some(op_outcome_text(&outcome));
            state.op_mode = None;
            state.op_input.clear();
            // 写后刷新（FR-624 手动刷新语义的对齐：本端写入后本地立即可见）。
            state.prepare();
        }
        Err(err) => {
            state.op_feedback = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")))
        }
    }
}

/// 操作面板预览（破坏性命令 confirm=false；不写库、不写审计）。
fn op_preview(state: &mut State) {
    let Some(mode) = state.op_mode.clone() else {
        return;
    };
    let Some(executor) = state.executor.as_ref() else {
        state.op_feedback = Some(state.texts.resolve("gui.op.not_supported").to_string());
        return;
    };
    let Some(session) = state.selected_session() else {
        state.op_feedback = Some(state.texts.resolve("gui.chat.none").to_string());
        return;
    };
    let now = now_ms();
    let outcome = match mode {
        OpMode::SessionArchive { archived } => executor.execute(FrontendCommand::SessionArchive {
            session_id: session,
            archived,
            confirm: false,
            now_ms: now,
        }),
        OpMode::SessionDelete => executor.execute(FrontendCommand::SessionDelete {
            session_id: session,
            confirm: false,
            now_ms: now,
        }),
        OpMode::Purge { before_ms } => executor.execute(FrontendCommand::PurgePreview {
            before_ms,
            now_ms: now,
        }),
        // T393：fork／rewind／plan 无预览语义（Confirmation::None），输入即确认；
        // restore 走破坏族两段式（预览不写工作区）。
        OpMode::SessionNew
        | OpMode::SessionRename
        | OpMode::SessionFork
        | OpMode::SessionRewind
        | OpMode::SessionPlanSet
        | OpMode::SessionPermissionModeSet
        | OpMode::SpecNext
        | OpMode::RuntimeEnable { .. }
        | OpMode::RuntimeDisable { .. }
        | OpMode::RuntimeInstall { .. }
        | OpMode::ApprovalRuleWrite
        | OpMode::EventsExport
        | OpMode::CertWrite { .. } => return,
        // ADR-092：spec.force-advance 两步——首步（to=None）把输入冻结为目标阶段；
        // 次步由 OpConfirm 读取 reason。首步不产生预览 outcome（Confirmation::ReasonRequired）。
        OpMode::SpecForceAdvance { to: None } => {
            let taken = std::mem::take(&mut state.op_input);
            if taken.trim().is_empty() {
                state.op_feedback = Some("强制放行：目标阶段不能为空".to_string());
                return;
            }
            state.op_mode = Some(OpMode::SpecForceAdvance {
                to: Some(taken.trim().to_string()),
            });
            state.op_input.clear();
            state.op_feedback = Some("强制放行：请输入理由（reason）后确认".to_string());
            return;
        }
        OpMode::SpecForceAdvance { to: Some(_) } => return,
        OpMode::SessionRestore { exec_id } => {
            if exec_id.is_empty() {
                // 首次预览：取输入并冻结执行 ID（确认阶段不再重读）。
                let taken = std::mem::take(&mut state.op_input);
                state.op_mode = Some(OpMode::SessionRestore {
                    exec_id: taken.clone(),
                });
                executor.execute(FrontendCommand::SessionRestore {
                    session_id: session,
                    exec_id: taken,
                    workspace: std::path::PathBuf::new(),
                    confirm: false,
                })
            } else {
                return;
            }
        }
    };
    match outcome {
        Ok(result) => {
            // 预览不关面板：下一步 OpConfirm 才执行（FR-623 两段式）。
            state.op_feedback = Some(op_outcome_text(&result));
        }
        Err(err) => {
            state.op_feedback = Some(format!("{}: {err}", state.texts.resolve("gui.op.error")))
        }
    }
}

/// 操作面板确认执行（confirm=true）。
fn op_confirm(state: &mut State) {
    let Some(mode) = state.op_mode.clone() else {
        return;
    };
    let now = now_ms();
    let command = match mode {
        OpMode::SessionNew => {
            let title = std::mem::take(&mut state.op_input);
            FrontendCommand::SessionNew {
                title,
                model: None,
                now_ms: now,
            }
        }
        OpMode::SessionRename => {
            let title = std::mem::take(&mut state.op_input);
            FrontendCommand::SessionRename {
                session_id: state.selected_session().unwrap_or_default(),
                title,
                now_ms: now,
            }
        }
        OpMode::SessionArchive { archived } => FrontendCommand::SessionArchive {
            session_id: state.selected_session().unwrap_or_default(),
            archived,
            confirm: true,
            now_ms: now,
        },
        OpMode::SessionDelete => FrontendCommand::SessionDelete {
            session_id: state.selected_session().unwrap_or_default(),
            confirm: true,
            now_ms: now,
        },
        OpMode::Purge { before_ms } => FrontendCommand::PurgeExecute {
            before_ms,
            confirm: true,
            now_ms: now,
        },
        OpMode::SessionFork => {
            let at_seq = std::mem::take(&mut state.op_input);
            let Ok(at_seq) = at_seq.trim().parse::<i64>() else {
                state.op_mode = None;
                state.op_feedback = Some("分叉序号必须是非负整数（0＝空分叉）".to_string());
                return;
            };
            FrontendCommand::SessionFork {
                source_session: state.selected_session().unwrap_or_default(),
                at_seq,
                title: None,
                now_ms: now,
            }
        }
        OpMode::SessionRewind => {
            let to_seq = std::mem::take(&mut state.op_input);
            let Ok(to_seq) = to_seq.trim().parse::<i64>() else {
                state.op_mode = None;
                state.op_feedback = Some("回退序号必须是非负整数（0＝会话起点）".to_string());
                return;
            };
            FrontendCommand::SessionRewind {
                session_id: state.selected_session().unwrap_or_default(),
                to_seq,
            }
        }
        OpMode::SessionRestore { exec_id } => FrontendCommand::SessionRestore {
            session_id: state.selected_session().unwrap_or_default(),
            // 执行 ID 由预览阶段冻结（FR-776：确认执行与预览同一目标）。
            exec_id,
            workspace: std::path::PathBuf::new(),
            confirm: true,
        },
        OpMode::SessionPlanSet => {
            let active_input = std::mem::take(&mut state.op_input);
            let active = match active_input.trim().to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => {
                    state.op_mode = None;
                    state.op_feedback = Some("计划模式：请输入 on 或 off".to_string());
                    return;
                }
            };
            FrontendCommand::SessionPlanSet {
                session_id: state.selected_session().unwrap_or_default(),
                active,
            }
        }
        OpMode::SessionPermissionModeSet => {
            let mode_input = std::mem::take(&mut state.op_input);
            match mode_input.trim().to_ascii_lowercase().as_str() {
                // 进入 yolo 是提权：先进入风险确认，确认前不执行（与上游确认框同语义）。
                "yolo" => {
                    state.op_mode = None;
                    state.yolo_pending = true;
                    return;
                }
                // 降回 ask 是收紧，无需确认。
                "ask" => FrontendCommand::SessionPermissionModeSet {
                    session_id: state.selected_session().unwrap_or_default(),
                    mode: "ask".to_string(),
                },
                _ => {
                    state.op_mode = None;
                    state.op_feedback = Some("权限模式：请输入 ask 或 yolo".to_string());
                    return;
                }
            }
        }
        // ADR-092／FR-800：spec.next 经门面推进（输入为空＝沿状态机后继）。
        OpMode::SpecNext => {
            let to_input = std::mem::take(&mut state.op_input);
            let to = if to_input.trim().is_empty() {
                None
            } else {
                Some(to_input.trim().to_string())
            };
            FrontendCommand::SpecNext {
                session_id: state.selected_session().unwrap_or_default(),
                to,
                workspace: std::path::PathBuf::new(),
            }
        }
        // ADR-092／FR-800：spec.force-advance 理由必填（FR-312），审计由门面落表。
        OpMode::SpecForceAdvance { to } => {
            let reason = std::mem::take(&mut state.op_input);
            if reason.trim().is_empty() {
                state.op_feedback = Some("强制放行：理由不能为空".to_string());
                return;
            }
            let Some(to) = to else {
                state.op_feedback = Some("强制放行：缺少目标阶段".to_string());
                return;
            };
            FrontendCommand::SpecForceAdvance {
                session_id: state.selected_session().unwrap_or_default(),
                to,
                reason: reason.trim().to_string(),
                workspace: std::path::PathBuf::new(),
            }
        }
        // ADR-092／FR-800 批 2：运行时启用／停用（name 由选中行冻结，审计由门面落表）。
        OpMode::RuntimeEnable { name } => FrontendCommand::RuntimeEnable {
            name,
            now_ms: now_ms(),
        },
        OpMode::RuntimeDisable { name } => FrontendCommand::RuntimeDisable {
            name,
            now_ms: now_ms(),
        },
        // ADR-092／FR-800 批 2：本地 payload 登记——输入 `版本|哈希|本地路径`，
        // 仅哈希比对不联网（FR-703）；三段皆必填，路径原样保留（不拼工作区）。
        OpMode::RuntimeInstall { name } => {
            let input = std::mem::take(&mut state.op_input);
            let parts: Vec<&str> = input.split('|').map(str::trim).collect();
            if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
                state.op_feedback = Some("安装：请按“版本|哈希|本地路径”填写三段".to_string());
                return;
            }
            FrontendCommand::RuntimeInstall {
                name,
                version: parts[0].to_string(),
                hash: parts[1].to_string(),
                payload: std::path::PathBuf::from(parts[2]),
                now_ms: now_ms(),
            }
        }
        // ADR-092／FR-800 批 3：审批规则写入——`工具名|allow|deny`（Ask 由门面拒绝）。
        OpMode::ApprovalRuleWrite => {
            let input = std::mem::take(&mut state.op_input);
            let parts: Vec<&str> = input.split('|').map(str::trim).collect();
            if parts.len() != 2 || parts[0].is_empty() {
                state.op_feedback = Some("规则：请按“工具名|allow|deny”填写".to_string());
                return;
            }
            let Some(rule) = whcode_domain::approval::ApprovalRule::parse(parts[1]) else {
                state.op_feedback = Some("规则：仅 allow／deny（ask 不支持记住）".to_string());
                return;
            };
            if rule == whcode_domain::approval::ApprovalRule::Ask {
                state.op_feedback = Some("规则：ask 不支持记住，请选 allow／deny".to_string());
                return;
            }
            FrontendCommand::ApprovalRuleWrite {
                tool: parts[0].to_string(),
                rule,
                now_ms: now_ms(),
            }
        }
        // ADR-092／FR-800 批 3：事件导出——`after_seq|limit`（默认 0|1000，有界）。
        OpMode::EventsExport => {
            let input = std::mem::take(&mut state.op_input);
            let parts: Vec<&str> = input.split('|').map(str::trim).collect();
            let (after, limit) = if input.trim().is_empty() {
                (0_i64, 1000_usize)
            } else if parts.len() != 2 {
                state.op_feedback = Some("导出：请按“起始序号|条数”填写（留空取默认）".to_string());
                return;
            } else {
                let Ok(after) = parts[0].parse::<i64>() else {
                    state.op_feedback = Some("导出：起始序号须为整数".to_string());
                    return;
                };
                let Ok(limit) = parts[1].parse::<usize>() else {
                    state.op_feedback = Some("导出：条数须为正整数".to_string());
                    return;
                };
                (after, limit)
            };
            FrontendCommand::EventsExport {
                session_id: state.selected_session().unwrap_or_default(),
                after_seq: after,
                limit,
                level: whcode_domain::trace::TraceLevel::Redacted,
            }
        }
        // ADR-092／FR-800 批 3：证书写（不含私钥上传——避免凭据进入输入控件）。
        OpMode::CertWrite(action) => {
            let input = std::mem::take(&mut state.op_input);
            let now = now_ms();
            use whcode_app::commands::CertWriteAction;
            let cert_action = match action {
                CertWriteUiAction::SetModes => {
                    let parts: Vec<&str> = input.split('|').map(str::trim).collect();
                    if parts.len() != 3 {
                        state.op_feedback = Some(
                            "档位：请按“出站|入站|确认”填写（如 builtin|builtin|false）"
                                .to_string(),
                        );
                        return;
                    }
                    let Ok(outbound) = whcode_domain::TrustMode::parse(parts[0]) else {
                        state.op_feedback = Some("档位：出站须为 builtin／system".to_string());
                        return;
                    };
                    let inbound = match parts[1] {
                        "builtin" => whcode_domain::InboundMode::Builtin,
                        "external" => whcode_domain::InboundMode::External,
                        "off" => whcode_domain::InboundMode::Off,
                        _ => {
                            state.op_feedback =
                                Some("档位：入站须为 builtin／external／off".to_string());
                            return;
                        }
                    };
                    let confirm = matches!(parts[2], "true" | "yes" | "1");
                    if inbound == whcode_domain::InboundMode::Off && !confirm {
                        state.op_feedback =
                            Some("降档到明文 HTTP 须显式确认（第三段 true）".to_string());
                        return;
                    }
                    CertWriteAction::SetModes {
                        outbound,
                        inbound,
                        confirm,
                        now_ms: now,
                    }
                }
                CertWriteUiAction::WriteExtraCa => {
                    if input.trim().is_empty() {
                        state.op_feedback = Some("CA：PEM 内容不能为空".to_string());
                        return;
                    }
                    CertWriteAction::WriteCa {
                        kind: whcode_app::cert::CaKind::Extra,
                        pem: input,
                        confirm: false,
                        now_ms: now,
                    }
                }
                CertWriteUiAction::ResetBuiltinCa => CertWriteAction::ResetCa {
                    kind: whcode_app::cert::CaKind::Builtin,
                    now_ms: now,
                },
                CertWriteUiAction::RegenerateServer => CertWriteAction::RegenerateServer {
                    required_sans: Vec::new(),
                    now_ms: now,
                },
            };
            FrontendCommand::CertWrite(cert_action)
        }
    };
    execute(state, command);
}

/// 任务操作（retry/abort；按下标索引快照任务行）。
fn task_action(state: &mut State, index: usize, abort: bool) {
    let Some(task) = state.snapshot.tasks.get(index) else {
        return;
    };
    let task_id = task.id.clone();
    let now = now_ms();
    let command = if abort {
        FrontendCommand::TaskAbort {
            task_id,
            now_ms: now,
        }
    } else {
        FrontendCommand::TaskRetry {
            task_id,
            now_ms: now,
        }
    };
    execute(state, command);
}

/// `CommandOutcome` 的人可读摘要（不复制模型正文；事件已入库）。
#[allow(clippy::match_same_arms)]
fn op_outcome_text(outcome: &whcode_app::commands::CommandOutcome) -> String {
    match outcome {
        whcode_app::commands::CommandOutcome::Session(row) => {
            format!("session={} title={}", row.id, row.title)
        }
        whcode_app::commands::CommandOutcome::SessionArchivePreview {
            session,
            target_archived,
        } => format!(
            "preview: session={} -> archived={}",
            session.id, target_archived
        ),
        whcode_app::commands::CommandOutcome::SessionDeletePreview(preview) => {
            format!("preview: sessions={}", preview.counts.sessions)
        }
        whcode_app::commands::CommandOutcome::SessionDeleted(result) => {
            format!("deleted_sessions={}", result.deleted_sessions.len())
        }
        whcode_app::commands::CommandOutcome::Task(row) => {
            format!("task={} status={}", row.id, row.status.as_str())
        }
        whcode_app::commands::CommandOutcome::PurgePreview(preview) => {
            format!("preview: cutoff_ms={}", preview.cutoff_ms)
        }
        whcode_app::commands::CommandOutcome::PurgeExecuted(result) => {
            format!(
                "purged: sessions={} tasks={}",
                result.deleted.sessions, result.deleted.tasks
            )
        }
        whcode_app::commands::CommandOutcome::ApprovalRuleRevoked { tool, removed } => {
            format!("approval_rule={tool} removed={removed}")
        }
        // T391（ADR-089 批 2）：fork／rewind／restore／plan 门面结果的人可读摘要。
        whcode_app::commands::CommandOutcome::SessionForked(fork) => format!(
            "forked: {} <- {} at={} events={}",
            fork.session.id, fork.source_session, fork.forked_at_seq, fork.inherited_events
        ),
        whcode_app::commands::CommandOutcome::SessionRewound(view) => format!(
            "rewound: target={}",
            view.target_seq
                .map(|seq| seq.to_string())
                .unwrap_or("none".into())
        ),
        whcode_app::commands::CommandOutcome::PreimageRestorePreview(rows) => {
            format!("restore preview: files={}", rows.len())
        }
        whcode_app::commands::CommandOutcome::PreimageRestored { results } => {
            format!("restored: files={}", results.len())
        }
        // T465／FR-835：工作区 Git 写面结果（路径数与是否真正提交，不回显说明正文）。
        whcode_app::commands::CommandOutcome::GitStaged(outcome) => {
            format!(
                "git staged={} paths={}",
                outcome.staged,
                outcome.paths.len()
            )
        }
        whcode_app::commands::CommandOutcome::GitCommitted(outcome) => {
            format!("git committed={}", outcome.committed)
        }
        whcode_app::commands::CommandOutcome::PlanSet(plan) => {
            format!("plan_mode={}", plan.active)
        }
        whcode_app::commands::CommandOutcome::PermissionModeSet(mode) => {
            format!("permission_mode={}", mode.mode)
        }
        whcode_app::commands::CommandOutcome::Goal(goal) => {
            format!("goal status={} seq={}", goal.status, goal.seq)
        }
        whcode_app::commands::CommandOutcome::Draft { session_id, body } => {
            format!("draft session={session_id} present={}", body.is_some())
        }
        whcode_app::commands::CommandOutcome::Layout(layout) => match layout {
            Some(layout) => format!("layout panes={} focus={}", layout.pane_count, layout.focus),
            None => "layout=default".to_string(),
        },
        whcode_app::commands::CommandOutcome::FileChanges(summary) => {
            format!("file_changes files={}", summary.files.len())
        }
        whcode_app::commands::CommandOutcome::Todos(view) => {
            format!(
                "todos items={} seq={}",
                view.items.len(),
                view.seq.is_some()
            )
        }
        whcode_app::commands::CommandOutcome::SpecAdvanced(row) => {
            format!("session={} stage={}", row.id, row.stage)
        }
        // ADR-092／FR-800 批 2：运行时管理结果（不回显凭据，仅稳定名与状态）。
        whcode_app::commands::CommandOutcome::RuntimeStatus(view) => {
            format!(
                "runtime={} enabled={} version={}",
                view.name, view.enabled, view.version
            )
        }
        // ADR-092／FR-800 批 3：审批规则写入／事件导出（有界摘要，不回显正文）。
        whcode_app::commands::CommandOutcome::ApprovalRuleWritten { tool, rule } => {
            format!("approval_rule={tool} rule={}", rule.as_str())
        }
        whcode_app::commands::CommandOutcome::EventsExported(export) => {
            format!(
                "export: events={} states={} trace={} redacted={}",
                export.events.len(),
                export.states.len(),
                export.trace_level,
                export.redacted
            )
        }
        // ADR-092／FR-800 批 3：证书写结果只显示档位与重启提示，不回显 PEM／私钥。
        whcode_app::commands::CommandOutcome::CertWritten(status) => {
            format!(
                "cert: outbound={} inbound={} restart_required={}",
                status.outbound.mode.as_str(),
                status.inbound.mode.as_str(),
                status.restart_required
            )
        }
    }
}

/// 毫秒时钟（与 TUI 的 now_ms 同口径：系统墙钟）。
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|delta| delta.as_millis() as u64)
        .unwrap_or(0)
}

fn subscription(state: &State) -> Subscription<Message> {
    let events = iced::event::listen_raw(handle_event);
    match state.terminal_channel.as_ref() {
        // ADR-114：终端输出由读线程唤醒订阅流，不引入定时器或轮询线程。
        Some(channel) => Subscription::batch([
            events,
            Subscription::run_with(channel.clone(), |channel: &TerminalChannel| {
                TerminalStream {
                    channel: channel.clone(),
                }
            })
            .map(Message::TerminalOutput),
        ]),
        None => events,
    }
}

/// 原始事件 → 消息。`RedrawRequested` 必须返回 `None`（否则会形成无限重绘循环）。
///
/// 字符键统一以 [`Message::Key`] 送入 update——全局快捷键的门控在 update 内按状态裁决
/// （对话视图输入中／操作面板打开时停用，由文本输入控件接管键盘）；`listen_raw` 只收
/// fn 指针，无法闭包捕获状态。
///
/// 命令面板（T444）：带平台主修饰键／Alt 的字符键转成 [`Message::Shortcut`]（不再进
/// [`Message::Key`]）；上下键与回车转成面板导航消息——面板未开时 update 侧忽略，
/// 不干扰输入控件自身的按键处理。
fn handle_event(
    event: iced::Event,
    _status: iced::event::Status,
    window_id: window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
        // T463：系统拖拽落下的文件按工作区根归一后加入附件（越界显式拒绝）。
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::AttachmentDropped(path))
        }
        iced::Event::Window(window::Event::CloseRequested) => Some(Message::WindowClose(window_id)),
        // F6：焦点在窗格间轮转（T443／FR-814）；单窗格时 update 侧忽略。
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: Key::Named(key::Named::F6),
            ..
        }) => Some(Message::FocusNextPane),
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            match key {
                // ADR-102：Tab 环序切换视图（Shift+Tab 反向）；输入态由 update 侧门控拦截。
                Key::Named(key::Named::Tab) => {
                    Some(Message::CycleView(if modifiers.shift() { -1 } else { 1 }))
                }
                Key::Named(key::Named::Escape) => Some(Message::EscapeKey),
                // 面板导航（T444）：面板未开时是 no-op（update 侧门控）。
                Key::Named(key::Named::ArrowUp) => Some(Message::PaletteMove(-1)),
                Key::Named(key::Named::ArrowDown) => Some(Message::PaletteMove(1)),
                Key::Named(key::Named::Enter) => Some(Message::PaletteConfirm),
                Key::Character(character) => {
                    let key = palette::Key::from_char(character.chars().next()?)?;
                    if modifiers.command() || modifiers.alt() {
                        Some(Message::Shortcut(palette::Shortcut {
                            primary: modifiers.command(),
                            alt: modifiers.alt(),
                            shift: modifiers.shift(),
                            key,
                        }))
                    } else {
                        Some(Message::Key(character.chars().next()?))
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// 命令效果 → 界面消息（T444／FR-815）。
///
/// 每个效果都落到既有消息：菜单路径怎么写，面板路径就怎么写——权限检查与审计因此
/// 不分叉（写命令仍经 `FrontendCommand` 与执行器门控）。
fn palette_effect_message(effect: palette::Effect) -> Option<Message> {
    match effect {
        palette::Effect::OpenPalette => None,
        palette::Effect::NewSession => Some(Message::OpStart(OpMode::SessionNew)),
        palette::Effect::Settings => Some(Message::TogglePanels),
        palette::Effect::View(id) => ViewId::ALL
            .iter()
            .copied()
            .find(|view| view.as_str() == id)
            .map(Message::SelectView),
        palette::Effect::Refresh => Some(Message::Refresh),
        palette::Effect::CycleTheme => Some(Message::CycleTheme),
        palette::Effect::TogglePlan => Some(Message::PlanToggle),
        palette::Effect::AddModel => Some(Message::OpenModelForm),
        palette::Effect::FilePicker => Some(Message::OpenFilePicker),
        palette::Effect::PreviewPicker => Some(Message::OpenPreviewPicker),
        palette::Effect::EventsExport => Some(Message::OpStart(OpMode::EventsExport)),
        palette::Effect::Quit => Some(Message::PaletteClose),
    }
}

/// 执行面板选中命令（Enter 或点选；`index` 为 `None` 时取键盘选中行）。
fn palette_confirm(state: &mut State, index: Option<usize>) -> Task<Message> {
    let visible = state.palette_visible();
    let entry = index
        .and_then(|index| visible.get(index).cloned())
        .or_else(|| visible.get(state.palette.selected).cloned());
    let Some(entry) = entry else {
        return Task::none();
    };
    state.palette.close();
    match entry {
        PaletteEntry::Action(action) => {
            let effect = action.effect;
            if effect == palette::Effect::Quit {
                return iced::exit();
            }
            match palette_effect_message(effect) {
                Some(message) => update(state, message),
                None => Task::none(),
            }
        }
        // 任务项：跳到任务视图（同一选中会话的任务已在快照里，不重查）。
        PaletteEntry::Task { .. } => update(state, Message::SelectView(ViewId::Tasks)),
        // 文件项：与 @ mention 同语义，只把路径插入输入框，不读文件、不发模型。
        PaletteEntry::File { path } => {
            if !state.chat_input.is_empty() && !state.chat_input.ends_with(' ') {
                state.chat_input.push(' ');
            }
            state.chat_input.push_str(&format!("@{path} "));
            state.view = ViewId::Chat;
            Task::none()
        }
    }
}

/// 快捷键派发（T444）：按生效绑定找动作；冲突或未绑定时不执行。
fn palette_shortcut(state: &mut State, shortcut: palette::Shortcut) -> Task<Message> {
    let Some(action) = state.bindings.action_for(shortcut) else {
        if state
            .bindings
            .conflicts
            .iter()
            .any(|conflict| conflict.shortcut == shortcut)
        {
            state.palette_notice = state.palette_conflicts_text();
        }
        return Task::none();
    };
    let effect = action.effect;
    if effect == palette::Effect::OpenPalette {
        state.palette.toggle();
        if state.palette.open {
            state.palette_notice = state.palette_conflicts_text();
            return iced::widget::operation::focus(PALETTE_INPUT_ID);
        }
        return Task::none();
    }
    state.palette.close();
    if effect == palette::Effect::Quit {
        return iced::exit();
    }
    match palette_effect_message(effect) {
        Some(message) => update(state, message),
        None => Task::none(),
    }
}

/// 内容检索面板（T319／FR-780）：输入框＋命中列表。与侧栏过滤的分工——过滤只在
/// 已准备的会话目录上做本地子串匹配；这里经数据源命令检索**消息正文**（FR-780），
/// 命中按最新优先、有界（默认 20 条）。输入焦点语义与侧栏过滤一致：数字键在输入框
/// 聚焦时仍会触发全局视图切换（既有行为，本批不改）。
fn content_search_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let input = text_input(
        state.texts.resolve("gui.content.placeholder"),
        state.content_query.as_str(),
    )
    .on_input(Message::ContentSearchChanged)
    .on_submit(Message::ContentSearchSubmit)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    let run = button(rich_line(
        state.texts.resolve("gui.content.run"),
        false,
        FONT_SM,
    ))
    .on_press(Message::ContentSearchSubmit)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    let mut panel = column![row!(input, run).spacing(SPF_1)].spacing(SPF_1);
    if let Some(status) = &state.content_status {
        panel = panel.push(rich_line(status, false, FONT_SM));
    }
    for hit in state.content_hits.iter().take(20) {
        panel = panel.push(rich_line(
            &format!("[{}] {} {}", hit.session_id, hit.role, hit.snippet),
            false,
            FONT_SM,
        ));
    }
    panel.into()
}

/// 命令面板覆盖层（T444／FR-815）：半透明背板（点按关闭）＋居中窄卡片。
///
/// 卡片只承载面板本体；背板承载“点外部关闭”，不吞卡片内的输入与按钮事件
/// （stack 自上而下派发，卡片所在层在上）。
fn palette_overlay(state: &State) -> Element<'_, Message> {
    let backdrop = mouse_area(
        container(column![])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::PaletteClose);
    let card = container(palette_panel(state))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::Alignment::Center)
        .align_y(iced::Alignment::Start)
        .padding(Padding::from([72.0, 0.0]));
    stack(vec![backdrop.into(), card.into()])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// 命令面板本体（T444／FR-815）：搜索框 → 范围 tabs → 窗口化结果列表 → 页脚。
///
/// 结果列表按选中位置开窗（最多 [`PALETTE_MAX_ROWS`] 行）：选中行始终可见，
/// 不依赖滚动条自动滚动；总数 21 行，窗口化足以覆盖全部键盘可达性。
fn palette_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let rtl = is_rtl_locale(&state.texts.locale);
    let input = text_input(
        state.texts.resolve("gui.palette.search"),
        state.palette.query.as_str(),
    )
    .id(PALETTE_INPUT_ID)
    .on_input(Message::PaletteQueryChanged)
    .on_submit(Message::PaletteConfirm)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));

    // 范围 tabs：All ＋ 六来源（来源标签来自文本层；小号胶囊按钮，可横向滚动）。
    let scope_button = |scope: palette::Scope| -> Element<'_, Message> {
        let theme = state.theme;
        let selected = state.palette.scope == scope;
        button(rich_line(
            state.texts.resolve(scope.label_key()),
            false,
            FONT_XS,
        ))
        .on_press(Message::PaletteScope(scope))
        .padding([SP_0_5, SP_1_5])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if selected {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        })
        .into()
    };
    let mut tabs: Vec<Element<'_, Message>> = vec![scope_button(palette::Scope::All)];
    tabs.extend(
        palette::Source::ALL
            .into_iter()
            .map(|source| scope_button(palette::Scope::Source(source))),
    );
    let tabs = scrollable(row(mirrored_order(rtl, tabs)).spacing(SPF_1))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Fill);

    // 结果：按选中位置开窗；每行 = 名称（填充）＋来源＋快捷键。
    let visible = state.palette_visible();
    let len = visible.len();
    let start = if len > PALETTE_MAX_ROWS {
        state
            .palette
            .selected
            .saturating_sub(PALETTE_MAX_ROWS / 2)
            .min(len - PALETTE_MAX_ROWS)
    } else {
        0
    };
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for (offset, entry) in visible
        .iter()
        .enumerate()
        .skip(start)
        .take(PALETTE_MAX_ROWS)
    {
        let selected = offset == state.palette.selected;
        let (label, tag, shortcut) = match entry {
            PaletteEntry::Action(action) => (
                action.display_name(&state.texts),
                action.source_label(&state.texts),
                state
                    .bindings
                    .shortcut_for(action.id)
                    .map(palette::Shortcut::display)
                    .unwrap_or_default(),
            ),
            PaletteEntry::Task { label } => (label.clone(), "#".to_string(), String::new()),
            PaletteEntry::File { path } => (path.clone(), "@".to_string(), String::new()),
        };
        let theme = state.theme;
        let row_children: Vec<Element<'_, Message>> = vec![
            rich_line(&label, false, FONT_SM),
            colored_line(&tag, false, FONT_XS, control_colors(theme).subtle),
            colored_line(&shortcut, false, FONT_XS, control_colors(theme).subtle),
        ];
        rows.push(
            button(row(mirrored_order(rtl, row_children)).spacing(SPF_2))
                .on_press(Message::PaletteRun(offset))
                .width(Length::Fill)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(
                        theme,
                        if selected {
                            Emphasis::Secondary
                        } else {
                            Emphasis::Ghost
                        },
                        status,
                    )
                })
                .into(),
        );
    }
    if rows.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.palette.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }

    let mut footer: Vec<Element<'_, Message>> = vec![colored_line(
        state.texts.resolve("gui.palette.hint"),
        false,
        FONT_XS,
        control_colors(theme).subtle,
    )];
    if let Some(conflicts) = state.palette_conflicts_text() {
        // 冲突提示只靠文案承载（ADR-041：不引入主题外颜色），不做颜色-only 表达。
        footer.push(colored_line(&conflicts, false, FONT_XS, theme.colors().1));
    }
    if let Some(notice) = state.palette_notice.as_deref() {
        footer.push(colored_line(
            notice,
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
    }

    let body = column![
        rich_line(state.texts.resolve("gui.palette.title"), false, FONT_LG),
        input,
        tabs,
        column(rows).spacing(SPF_0_5),
        column(footer).spacing(SPF_0_5),
    ]
    .spacing(SPF_2);
    container(body)
        .width(Length::Fixed(PALETTE_WIDTH))
        .padding(SP_3)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 冻结值合法性由 `whcode-domain::theme_tokens` 测试保证，此处只做不可失败解析的
/// 显式收口（失败即冻结值被改动，属编译期常量缺陷，panic 信息可定位）。
/// 冻结色值（`#RRGGBB`）→ iced 颜色；非法值即模块不变量失败。
fn token_color(hex: &str) -> Color {
    let (r, g, b) = whcode_domain::theme_tokens::parse_rgb(hex)
        .expect("theme_tokens 冻结色值必须为合法 #RRGGBB（模块测试保证）");
    Color::from_rgb8(r, g, b)
}

fn whcode_colors(tokens: whcode_domain::theme_tokens::ThemeTokens) -> (Color, Color) {
    (
        token_color(tokens.background),
        token_color(tokens.foreground),
    )
}

/// 解析 `#RRGGBB` 或 `rgba(r,g,b,a)` 为 iced 颜色（ADR-102 扩展语义色板用）。
///
/// 冻结值合法性由 `whcode-domain::theme_tokens` 的测试保证；此处只做不可失败收口，
/// 非法输入退化为透明（渲染不得 panic）。
fn token_color_any(value: &str) -> Color {
    if let Some((r, g, b)) = whcode_domain::theme_tokens::parse_rgb(value) {
        return Color::from_rgb8(r, g, b);
    }
    let inner = value
        .strip_prefix("rgba(")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_default();
    let parts: Vec<f32> = inner
        .split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    match parts.as_slice() {
        [r, g, b, a] => Color::from_rgba(*r / 255.0, *g / 255.0, *b / 255.0, *a),
        _ => Color::TRANSPARENT,
    }
}

/// 主题的扩展语义色板；四套铁律主题（eink／amoled／terminal-green）无此表，返回 `None`
/// 并回退既有纯反色观感（ADR-102：新增不覆盖）。
fn ui_palette(theme: GuiTheme) -> Option<&'static whcode_domain::theme_tokens::UiPalette> {
    match theme {
        GuiTheme::WhcodeDay => Some(whcode_domain::theme_tokens::WHCODE_DAY.ui),
        GuiTheme::WhcodeNight => Some(whcode_domain::theme_tokens::WHCODE_NIGHT.ui),
        _ => None,
    }
}

/// 侧栏条目样式（ADR-102）：选中用 `card_selected` 圆角块、悬停用弱表面、未选中透明；
/// 文字选中为主前景、未选中为次级前景。
/// 四套铁律主题无扩展色板时保持原纯反色（不改变其观感）。
fn sidebar_style(theme: GuiTheme, selected: bool, status: button::Status) -> button::Style {
    let (background, foreground) = theme.colors();
    if ui_palette(theme).is_none() {
        return button::Style {
            background: Some(Background::Color(if selected {
                foreground
            } else {
                background
            })),
            text_color: if selected { background } else { foreground },
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        };
    }
    let colors = control_colors(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let fill = if selected {
        colors.card_selected
    } else if hovered {
        colors.ghost_hover
    } else {
        Color::TRANSPARENT
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: if selected { foreground } else { colors.subtle },
        border: iced::border::rounded(f32::from(whcode_domain::theme_tokens::spec::RADIUS_LG)),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 控件强调级别（ADR-102 应用族视觉语言）：主操作填充、次操作描边、弱操作文字色。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    /// 主操作：`primary` 填充 + `primary_foreground` 文字。
    Primary,
    /// 次操作：`secondary` 填充 + 1px 描边。
    Secondary,
    /// 弱操作：透明底，悬停出 `surface_hover`。
    Ghost,
}

/// 控件配色。whcode 系取 `theme_tokens` 冻结语义色板；四套铁律主题回退
/// 「背景＋前景」双色（边框也取前景，不引入色板外色值，守住 ADR-041 决策 2）。
struct ControlColors {
    primary: Color,
    primary_foreground: Color,
    secondary: Color,
    ghost_hover: Color,
    border: Color,
    border_hover: Color,
    text: Color,
    subtle: Color,
    card: Color,
    input: Color,
    input_focused: Color,
    selection: Color,
    tag: Color,
    card_selected: Color,
}

fn control_colors(theme: GuiTheme) -> ControlColors {
    let (background, foreground) = theme.colors();
    let tokens = match theme {
        GuiTheme::WhcodeDay => Some(whcode_domain::theme_tokens::WHCODE_DAY),
        GuiTheme::WhcodeNight => Some(whcode_domain::theme_tokens::WHCODE_NIGHT),
        _ => None,
    };
    let Some(tokens) = tokens else {
        // 四套铁律主题：层级只由反显表达（ADR-041 决策 2）。
        return ControlColors {
            primary: foreground,
            primary_foreground: background,
            secondary: background,
            ghost_hover: foreground,
            border: foreground,
            border_hover: foreground,
            text: foreground,
            subtle: foreground,
            card: background,
            input: background,
            input_focused: background,
            selection: foreground,
            tag: background,
            card_selected: foreground,
        };
    };
    let ui = tokens.ui;
    ControlColors {
        primary: token_color_any(ui.primary),
        primary_foreground: token_color_any(ui.primary_foreground),
        secondary: token_color_any(ui.secondary),
        ghost_hover: token_color_any(tokens.surface_hover),
        border: token_color_any(tokens.border),
        border_hover: token_color_any(tokens.border_hover),
        text: foreground,
        subtle: token_color_any(ui.foreground_subtle),
        card: token_color_any(tokens.card),
        input: token_color_any(ui.input),
        input_focused: token_color_any(ui.input_focused),
        selection: token_color_any(tokens.selected),
        tag: token_color_any(ui.tag),
        card_selected: token_color_any(ui.card_selected),
    }
}

/// 控件圆角（`md`：按钮与输入框；whcode 的 `--radius-md` 同档）。
fn control_radius() -> iced::border::Radius {
    iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_MD))
}

/// 操作按钮样式（ADR-102）：默认／悬停／按下／禁用四态都有可见反馈，
/// 让「哪里可点」由填充与描边表达，而不是靠用户记忆键位。
fn control_button_style(
    theme: GuiTheme,
    emphasis: Emphasis,
    status: button::Status,
) -> button::Style {
    let colors = control_colors(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let disabled = matches!(status, button::Status::Disabled);
    let radius = control_radius();
    let (fill, text_color, border) = match emphasis {
        Emphasis::Primary => (
            if disabled {
                colors.secondary
            } else {
                colors.primary
            },
            if disabled {
                colors.subtle
            } else {
                colors.primary_foreground
            },
            Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius,
            },
        ),
        Emphasis::Secondary => (
            if hovered {
                colors.ghost_hover
            } else {
                colors.secondary
            },
            colors.text,
            Border {
                color: if hovered {
                    colors.border_hover
                } else {
                    colors.border
                },
                width: 1.0,
                radius,
            },
        ),
        Emphasis::Ghost => (
            if hovered {
                colors.ghost_hover
            } else {
                Color::TRANSPARENT
            },
            if disabled { colors.subtle } else { colors.text },
            Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius,
            },
        ),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color,
        border,
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 卡片容器样式（ADR-102）：`card` 底 + 1px `border` + `xl` 圆角。
/// 不用投影：whcode 的 elevation 在原生渲染里以边框＋底纹近似（预算中性）。
fn card_style(theme: GuiTheme) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        text_color: None,
        background: Some(Background::Color(colors.card)),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_XL)),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 1px 分隔线（ADR-102 细粒度对齐）：whcode 的顶栏有 `border-b`、状态栏有上边线，
/// iced 的 Border 四边同宽，故用 1px 空容器画单边线。
fn hairline<'a>(theme: GuiTheme) -> Element<'a, Message> {
    let color = control_colors(theme).border;
    container(column![])
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_theme| container::Style {
            background: Some(Background::Color(color)),
            ..container::Style::default()
        })
        .into()
}

/// 主输入区外壳样式（ADR-102）：`card` 底 + 1px 边框 + `2xl` 圆角。
///
/// whcode DESIGN：普通输入是 `rounded-lg`，只有「主聊天输入壳」是获批的 `rounded-2xl` 例外。
fn composer_style(theme: GuiTheme) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        text_color: None,
        background: Some(Background::Color(colors.card)),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_2XL)),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 轮次导航条样式（T464／FR-834）：悬停峰值用主文字色，其余用次级色。
fn rail_segment_style(theme: GuiTheme, active: bool) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        background: Some(Background::Color(if active {
            colors.primary
        } else {
            colors.subtle
        })),
        border: Border {
            radius: iced::border::radius(2.0),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// 侧栏面板样式（ADR-102）：`sidebar` 底 + 1px 边框 + `xl` 圆角——whcode 的侧栏
/// 是一块独立面板，靠边框与主区分隔（四套铁律主题无边框，保持原观感）。
fn sidebar_panel_style(theme: GuiTheme) -> container::Style {
    let colors = control_colors(theme);
    let tokens = match theme {
        GuiTheme::WhcodeDay => Some(whcode_domain::theme_tokens::WHCODE_DAY),
        GuiTheme::WhcodeNight => Some(whcode_domain::theme_tokens::WHCODE_NIGHT),
        _ => None,
    };
    let Some(tokens) = tokens else {
        return container::Style {
            text_color: None,
            background: None,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        };
    };
    container::Style {
        text_color: None,
        background: Some(Background::Color(token_color_any(tokens.sidebar))),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_XL)),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 输入框样式（ADR-102）：`input` 底 + 1px 边框；聚焦换 `input_focused` 底与
/// `primary` 边框——聚焦位置一眼可辨。
fn field_style(theme: GuiTheme, status: text_input::Status) -> text_input::Style {
    let colors = control_colors(theme);
    let focused = matches!(status, text_input::Status::Focused { .. });
    let hovered = matches!(
        status,
        text_input::Status::Hovered | text_input::Status::Focused { is_hovered: true }
    );
    text_input::Style {
        background: Background::Color(if focused {
            colors.input_focused
        } else {
            colors.input
        }),
        border: Border {
            color: if focused {
                colors.primary
            } else if hovered {
                colors.border_hover
            } else {
                colors.border
            },
            width: 1.0,
            radius: control_radius(),
        },
        icon: colors.subtle,
        placeholder: colors.subtle,
        value: colors.text,
        selection: colors.selection,
    }
}

/// 快捷键徽章／状态标记样式（ADR-102）：`tag` 底 + `sm` 圆角，用于行内状态标记
/// （如会话的「归档」），不做键位提示——键位不再是界面元素。
fn badge_style(theme: GuiTheme) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        text_color: Some(colors.subtle),
        background: Some(Background::Color(colors.tag)),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_SM)),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 侧栏分组标题（ADR-102 功能对齐）：whcode 的分区语义（任务／项目／视图），
/// 用小号次级前景色，只做分组不做交互。
fn sidebar_section<'a>(state: &'a State, key: &'static str) -> Element<'a, Message> {
    let subtle = control_colors(state.theme).subtle;
    container(colored_line(
        state.texts.resolve(key),
        false,
        FONT_SM,
        subtle,
    ))
    .padding([SP_1, SP_2_5])
    .width(Length::Fill)
    .into()
}

/// 会话详情标签（ADR-102）：只在**选中具体会话**后出现。
///
/// 事件／diff／Spec／任务这些是「这个会话」的诊断面，不是全局导航——用户明确要求不要
/// 塞进侧栏。未选会话（空态）时整行不出现，界面只剩对话与输入。
fn session_tabs(state: &State) -> Option<Element<'_, Message>> {
    if state.selected.is_none() || state.panels_open {
        return None;
    }
    let theme = state.theme;
    let tab = |item: ViewId| -> Element<'_, Message> {
        let selected = state.view == item;
        let emphasis = if selected {
            Emphasis::Secondary
        } else {
            Emphasis::Ghost
        };
        button(rich_line(
            state.texts.resolve(item.title_key()),
            false,
            FONT_SM,
        ))
        .on_press(Message::SelectView(item))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, emphasis, status))
        .into()
    };
    let split = ViewId::ALL.len().div_ceil(2);
    let first: Vec<Element<'_, Message>> = ViewId::ALL[..split].iter().map(|i| tab(*i)).collect();
    let second: Vec<Element<'_, Message>> = ViewId::ALL[split..].iter().map(|i| tab(*i)).collect();
    Some(
        column![row(first).spacing(SPF_1), row(second).spacing(SPF_1)]
            .spacing(SPF_1)
            .into(),
    )
}

/// 相对更新时间（侧栏任务行右侧）：与 whcode 任务行一致显示「多久前更新」。
///
/// 只在重绘时读一次系统时间——不建定时器（FR-714）。
fn relative_time_label(state: &State, then_ms: i64) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(then_ms);
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    if minutes < 1 {
        return state.texts.resolve("gui.time.now").to_string();
    }
    if minutes < 60 {
        return state
            .texts
            .resolve_fmt("gui.time.minutes", &[("n", &minutes.to_string())]);
    }
    let hours = minutes / 60;
    if hours < 24 {
        return state
            .texts
            .resolve_fmt("gui.time.hours", &[("n", &hours.to_string())]);
    }
    state
        .texts
        .resolve_fmt("gui.time.days", &[("n", &(hours / 24).to_string())])
}

/// 侧栏标题截断（字符边界，避免 UTF-8 截断 panic）；侧栏宽度有限，长标题必有省略号。
fn sidebar_title(text: &str) -> String {
    const MAX: usize = 18;
    let mut out: String = text.chars().take(MAX).collect();
    if text.chars().count() > MAX {
        out.push('…');
    }
    out
}

/// 侧栏任务行（ADR-102 功能对齐）：会话标题 + 选中竖条，点击直接进入对话。
///
/// 这是 whcode 侧栏「任务列表」的等价物——侧栏承载**真实数据**（有哪些会话），
/// 不再是内部视图的目录。
fn sidebar_session(state: &State, index: usize) -> Element<'_, Message> {
    let theme = state.theme;
    let selected = state.selected == Some(index);
    let raw = state
        .sidebar_sessions
        .get(index)
        .map(|row| row.title.as_str())
        .unwrap_or_default();
    let title = if raw.trim().is_empty() {
        state
            .sidebar_sessions
            .get(index)
            .map(|row| row.id.clone())
            .unwrap_or_else(|| format!("{index}"))
    } else {
        sidebar_title(raw)
    };
    let bar_color = if selected {
        control_colors(theme).text
    } else {
        Color::TRANSPARENT
    };
    let bar = container(column![])
        .width(Length::Fixed(2.0))
        // 固定行高：`Fill` 会向父容器要剩余高度，把每个会话行撑成一大块空白。
        .height(Length::Fixed(16.0))
        .style(move |_theme| container::Style {
            background: Some(Background::Color(bar_color)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: iced::border::radius(1.0_f32),
            },
            ..container::Style::default()
        });
    let stamp = state
        .sidebar_sessions
        .get(index)
        .map(|row| relative_time_label(state, row.last_active_at_ms))
        .unwrap_or_default();
    // 活泼性（FR-813）：侧栏与主视图一致，运行中会话前缀原生 ● 。
    let active = state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| state.snapshot.active_sessions.contains(&row.id));
    // 置顶（T442）：原生文本标记，置顶行在排序中优先；不与活跃圆点混用颜色。
    let pinned = state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| row.pinned);
    let mut title_text = if active {
        format!("● {title}")
    } else {
        title.clone()
    };
    if pinned {
        title_text = format!("★ {title_text}");
    }
    let body = row![
        bar,
        container(rich_line(&title_text, false, FONT_BASE)).width(Length::Fill),
        colored_line(&stamp, false, FONT_XS, control_colors(theme).subtle),
    ]
    .spacing(SPF_1_5)
    .align_y(iced::Alignment::Center);
    let body = if state
        .sidebar_sessions
        .get(index)
        .is_some_and(|row| row.archived)
    {
        body.push(
            container(rich_line(
                state.texts.resolve("gui.session.archived"),
                false,
                FONT_XS,
            ))
            .padding([1, SP_1])
            .style(move |_theme| badge_style(theme)),
        )
    } else {
        body
    };
    button(body)
        .on_press(Message::SelectSession(index))
        .width(Length::Fill)
        .padding([SP_1, SP_2_5])
        .style(move |_theme, status| sidebar_style(theme, selected, status))
        .into()
}

/// diff 渲染行上限（与数据面 `MAX_CONVERGE_DIFFERENCES=200` 同口径；此处截断只作防御）。
const MAX_RENDERED_DIFF_ROWS: usize = 200;

/// diff 视图（T260／FR-622）：unified 文本行＋3px 内嵌左色条；`+`／`-`／上下文三态
/// 着色，`+`／`-` 前缀始终保留（状态不只靠颜色，ui-design §3）。数据面已按 200 行
/// 截断并显式置 `truncated`，此处不再扩展读取面。
///
/// T446 G3-04：默认折叠长段上下文（可展开），行文本经 `whcode_app::diff_fold::redact_diff_text` 脱敏；
/// 着色与左色条只依赖 marker，折叠行用次级前景色。
fn diff_body(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let theme = state.theme;
    let capped: Vec<whcode_app::view_source::DiffLine> = state
        .snapshot
        .diff
        .iter()
        .take(MAX_RENDERED_DIFF_ROWS)
        .cloned()
        .collect();
    if capped.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), true, FONT_LG);
    }
    let rows = fold_diff_lines(&capped, state.diff_expanded);
    let lines: Vec<Element<'_, Message>> = rows
        .into_iter()
        .map(|render_row| match render_row {
            DiffRenderRow::Line { marker, text } => {
                let color = diff_line_color(theme, marker);
                let bar: Element<'_, Message> = container("")
                    .width(Length::Fixed(3.0))
                    .height(Length::Fixed(20.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color)),
                        ..container::Style::default()
                    })
                    .into();
                let body = colored_line(&format!("{marker}{text}"), true, FONT_BASE, color);
                row(mirrored_order(rtl, vec![bar, body]))
                    .spacing(SPF_2)
                    .into()
            }
            DiffRenderRow::Folded(count) => {
                let label = state
                    .texts
                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]);
                colored_line(&label, false, FONT_SM, control_colors(theme).subtle)
            }
        })
        .collect();
    let toggle_key = if state.diff_expanded {
        "gui.diff.collapse"
    } else {
        "gui.diff.expand"
    };
    let toggle = button(colored_line(
        state.texts.resolve(toggle_key),
        false,
        FONT_SM,
        control_colors(theme).subtle,
    ))
    .on_press(Message::ToggleDiffFold)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    column![
        toggle,
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| theme.scrollbar())
            .height(Length::Fill)
    ]
    .spacing(SPF_1)
    .into()
}

/// 只读正文（既有渲染路径；Chat 视图不经过这里）。
fn read_body(state: &State, mono: bool) -> Element<'_, Message> {
    let lines = state.snapshot.render_lines_limited(500);
    if lines.is_empty() {
        rich_line(state.texts.resolve("tui.empty"), mono, FONT_LG)
    } else {
        scrollable(
            column(
                lines
                    .into_iter()
                    .map(|line| rich_line(line.as_str(), mono, FONT_LG))
                    .collect::<Vec<_>>(),
            )
            .spacing(SPF_1),
        )
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
    }
}

/// 事件视图正文（ADR-091／FR-799）：每行可点击选中并取详情；选中态用 `> ` 前缀
/// （与 `ViewSnapshot::render_lines` 同源视觉语法，不依赖颜色）。
fn events_body(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let lines: Vec<Element<'_, Message>> = state
        .snapshot
        .events
        .iter()
        .enumerate()
        .take(200)
        .map(|(index, row)| {
            let marker = if state.event_selected == Some(index) {
                "> "
            } else {
                "  "
            };
            let label = format!("{marker}{} {} {}", row.seq, row.kind, row.summary);
            button(rich_line(&label, false, FONT_BASE))
                .on_press(Message::EventDetail(index))
                .width(Length::Fill)
                .padding([SP_0_5, SP_1_5])
                .style(move |_theme, status| {
                    sidebar_style(theme, state.event_selected == Some(index), status)
                })
                .into()
        })
        .collect();
    if lines.is_empty() {
        rich_line(state.texts.resolve("tui.empty"), false, FONT_LG)
    } else {
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| state.theme.scrollbar())
            .height(Length::Fill)
            .into()
    }
}

/// 读面详情区（ADR-091／FR-799）：`events.show` 与 Spec 门禁摘要的 GUI 呈现。/// 数据在准备/按键时按需查询（无定时器、无常驻线程），渲染只读缓存字段。
fn detail_panel(state: &State) -> Element<'_, Message> {
    let label = state.texts.resolve("gui.detail.panel");
    let hint = match state.view {
        ViewId::Events => state.texts.resolve("gui.detail.hint.events"),
        ViewId::Spec => state.texts.resolve("gui.detail.hint.spec"),
        _ => "",
    };
    let text = match state.view {
        ViewId::Events => state.event_detail.as_deref(),
        ViewId::Spec => state.spec_summary.as_deref(),
        _ => None,
    };
    let body = match text {
        Some(value) => value.to_string(),
        None => state.texts.resolve("gui.detail.none").to_string(),
    };
    column![
        rich_line(label, false, FONT_BASE),
        rich_line(hint, false, FONT_SM),
        rich_line(body.as_str(), false, FONT_CAPTION),
    ]
    .spacing(3)
    .into()
}

/// 读面正文（ADR-091）：Events 用可点击行＋详情；Spec 用只读正文＋门禁摘要。
fn read_detail_body(state: &State) -> Element<'_, Message> {
    let main = match state.view {
        ViewId::Events => events_body(state),
        _ => read_body(state, false),
    };
    column![main, detail_panel(state)].spacing(SPF_2).into()
}

/// 对话视图（ADR-056）：剖面 + 提示词 + 发送/取消 + 最近结果。
/// 文件候选面板（ADR-102「@ 文件」）：过滤框 + 有界候选列表，点击插入提示词。
fn file_picker_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let (query, hits) = state.file_picker.clone().unwrap_or_default();
    let input = text_input(state.texts.resolve("gui.file.filter"), query.as_str())
        .on_input(Message::FileQueryChanged)
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
    let mut list = column![].spacing(SPF_0_5);
    if hits.is_empty() {
        list = list.push(colored_line(
            state.texts.resolve("gui.file.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    for hit in hits {
        let label = hit.clone();
        list = list.push(
            button(rich_line(&label, true, FONT_SM))
                .on_press(Message::InsertFile(hit))
                .width(Length::Fill)
                .padding([3, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::CloseFilePicker)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    container(
        column![
            row![container(input).width(Length::Fill), close]
                .spacing(SPF_1_5)
                .align_y(iced::Alignment::Center),
            scrollable(list).height(Length::Fixed(170.0)),
        ]
        .spacing(SPF_1_5),
    )
    .padding(SP_2_5)
    .width(Length::Fill)
    .style(move |_theme| card_style(theme))
    .into()
}

/// 附件类别的短标签（T463／FR-833）：类别名走文本层，十六套目录同键。
/// 把工作区相对路径加入 Composer 附件（选择面板与拖拽共用，T463／FR-833）。
///
/// 同路径去重、数量上限拒绝（反馈带实际上限）、类别按 `media::classify_attachment`
/// 判定；三者与既有选择面板口径一致，不因入口不同而分叉。
fn push_composer_attachment(state: &mut State, path: String) {
    if state
        .attachments
        .iter()
        .any(|item| item.name.as_str() == path.as_str())
    {
        state.attachment_feedback = None;
        return;
    }
    if state.attachments.len() >= whcode_app::media::MAX_ATTACHMENTS {
        let max = whcode_app::media::MAX_ATTACHMENTS.to_string();
        state.attachment_feedback = Some(
            state
                .texts
                .resolve_fmt("gui.attachment.limit", &[("max", &max)]),
        );
        return;
    }
    let kind = whcode_app::media::classify_attachment(&path, None, &[]);
    state
        .attachments
        .push(ComposerAttachment { name: path, kind });
    state.attachment_feedback = None;
}

fn attachment_kind_label(
    texts: &whcode_domain::i18n::I18n,
    kind: whcode_app::media::AttachmentKind,
) -> &str {
    use whcode_app::media::AttachmentKind;
    let key = match kind {
        AttachmentKind::Image(_) => "gui.attachment.kind_image",
        AttachmentKind::Text => "gui.attachment.kind_text",
        AttachmentKind::Pdf => "gui.attachment.kind_pdf",
        AttachmentKind::Video => "gui.attachment.kind_video",
        AttachmentKind::Office => "gui.attachment.kind_office",
        AttachmentKind::Other => "gui.attachment.kind_other",
    };
    texts.resolve(key)
}

/// 附件选择面板（T463／FR-833）：与 `@ 文件` 同源的 `FileIndex` 候选；选中即加入附件，
/// 分类由 `whcode_app::media::classify_attachment` 判定，数量上限由 `MAX_ATTACHMENTS` 拒绝。
fn attachment_picker_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let (query, hits) = state.attachment_picker.clone().unwrap_or_default();
    let input = text_input(state.texts.resolve("gui.file.filter"), query.as_str())
        .on_input(Message::AttachmentQueryChanged)
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
    let mut list = column![].spacing(SPF_0_5);
    if hits.is_empty() {
        list = list.push(colored_line(
            state.texts.resolve("gui.file.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    for hit in hits {
        let label = hit.clone();
        list = list.push(
            button(rich_line(&label, true, FONT_SM))
                .on_press(Message::AttachmentAdd(hit))
                .width(Length::Fill)
                .padding([3, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::CloseAttachmentPicker)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let header: Vec<Element<'_, Message>> = vec![
        colored_line(
            state.texts.resolve("gui.attachment.title"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ),
        container(column![]).width(Length::Fill).into(),
        close.into(),
    ];
    let header = row(header)
        .spacing(SPF_1_5)
        .align_y(iced::Alignment::Center);
    container(
        column![header, input, scrollable(list).height(Length::Fixed(170.0))].spacing(SPF_1_5),
    )
    .padding(SP_2_5)
    .width(Length::Fill)
    .style(move |_theme| card_style(theme))
    .into()
}
/// 文件只读预览面板（T446／FR-817）：标题＋路径＋截断／错误行＋有界正文。
///
/// GUI 不读文件系统：内容由装配根 [`FilePreviewer`] 校验后给出；本面板只渲染，
/// 行数封顶 [`PREVIEW_RENDER_LINES`]，超出以省略行标注（不伪造完整内容）。
fn preview_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::ClosePreview)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut head: Vec<Element<'_, Message>> = vec![rich_line(
        state.texts.resolve("gui.preview.title"),
        false,
        FONT_LG,
    )];
    if let Some(preview) = &state.preview {
        head.push(colored_line(&preview.path, false, FONT_XS, subtle));
    }
    head.push(container(column![]).width(Length::Fill).into());
    head.push(close.into());
    let mut body =
        column![row(head).spacing(SPF_1_5).align_y(iced::Alignment::Center)].spacing(SPF_1_5);
    if let Some(status) = state.preview_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_SM, theme.colors().1));
    }
    if let Some(preview) = &state.preview {
        if preview.truncated {
            body = body.push(colored_line(
                &state.texts.resolve_fmt(
                    "gui.preview.truncated",
                    &[("limit", &PREVIEW_MAX_BYTES.to_string())],
                ),
                false,
                FONT_XS,
                subtle,
            ));
        }
        match preview.kind {
            PreviewKind::Text => {
                let lines: Vec<Element<'_, Message>> = preview
                    .content
                    .lines()
                    .take(PREVIEW_RENDER_LINES)
                    .map(|line| colored_line(line, true, FONT_SM, theme.colors().1))
                    .collect();
                body = body
                    .push(scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fixed(240.0)));
            }
            // 二进制（图片/文档）：不内嵌渲染（ADR-026），给出提示与“系统打开”入口。
            PreviewKind::Image | PreviewKind::Document => {
                let hint_key = match preview.kind {
                    PreviewKind::Image => "gui.preview.kind_image",
                    PreviewKind::Document => "gui.preview.kind_document",
                    PreviewKind::Text => unreachable!("Text 已单独处理"),
                };
                body = body.push(colored_line(
                    state.texts.resolve(hint_key),
                    false,
                    FONT_SM,
                    theme.colors().1,
                ));
                body = body.push(
                    button(rich_line(
                        state.texts.resolve("gui.preview.open"),
                        false,
                        FONT_SM,
                    ))
                    .on_press(Message::PreviewOpen)
                    .padding([SP_1, SP_2_5])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Secondary, status)
                    }),
                );
            }
        }
    }
    container(body)
        .padding(SP_2_5)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 添加模型表单（ADR-102）：名称／协议／端点／模型标识／密钥变量名，保存写
/// `profiles.json`（由装配根的 [`ModelEditor`] 落盘，GUI 自身不触文件系统）。
fn model_form_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let draft = state.model_form.clone().unwrap_or_default();
    let field = |placeholder: &str, value: &str, kind: ModelField| {
        text_input(placeholder, value)
            .on_input(move |text| Message::ModelFieldChanged(kind, text))
            .padding([SP_1_5, SP_2])
            .width(Length::Fill)
            .style(move |_theme, status| field_style(theme, status))
    };
    let protocol_options: Vec<String> = MODEL_PROTOCOLS
        .iter()
        .map(|item| (*item).to_string())
        .collect();
    let protocol = pick_list(
        protocol_options,
        Some(draft.protocol.clone()),
        Message::ModelProtocolChanged,
    )
    .padding([SP_1, SP_2])
    .text_size(FONT_SM)
    .width(Length::Fixed(130.0));
    let save = button(rich_line(
        state.texts.resolve("gui.model.save"),
        false,
        FONT_CAPTION,
    ))
    .on_press(Message::SaveModel)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
    let cancel = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_CAPTION,
    ))
    .on_press(Message::CloseModelForm)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        rich_line(state.texts.resolve("gui.model.add"), false, FONT_BASE),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![
                field(
                    state.texts.resolve("gui.model.name"),
                    draft.name.as_str(),
                    ModelField::Name,
                )
                .into(),
                protocol.into(),
            ],
        ))
        .spacing(SPF_1_5),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![
                field(
                    state.texts.resolve("gui.model.base_url"),
                    draft.base_url.as_str(),
                    ModelField::BaseUrl,
                )
                .into(),
                field(
                    state.texts.resolve("gui.model.model_id"),
                    draft.model.as_str(),
                    ModelField::Model,
                )
                .into(),
            ],
        ))
        .spacing(SPF_1_5),
        field(
            state.texts.resolve("gui.model.credential"),
            draft.credential_env.as_str(),
            ModelField::Credential,
        ),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![save.into(), cancel.into()],
        ))
        .spacing(SPF_1_5),
    ]
    .spacing(SPF_1_5);
    if let Some(status) = state.model_form_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    container(body)
        .padding(SP_3)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 右侧 side pane（T443）：文件树与当前任务两个标签；宽度固定、内容有界。
fn side_pane(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let tabs = row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            side_tab_button(state, SidePaneTab::Files, "gui.side.files"),
            side_tab_button(state, SidePaneTab::Tasks, "gui.side.tasks"),
            side_tab_button(state, SidePaneTab::Diff, "gui.side.diff"),
            side_tab_button(state, SidePaneTab::Terminal, "gui.side.terminal"),
            side_tab_button(state, SidePaneTab::Bash, "gui.side.bash"),
        ],
    ))
    .spacing(SPF_1);
    let refresh = button(colored_line("↻", false, FONT_SM, subtle))
        .on_press(Message::SideReload)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let header = row![
        tabs,
        refresh,
        container(
            button(colored_line("×", false, FONT_SM, subtle))
                .on_press(Message::SideClose)
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        )
        .width(Length::Fill)
        .align_x(iced::alignment::Horizontal::Right),
    ]
    .align_y(iced::Alignment::Center)
    .spacing(SPF_1);
    let body: Element<'_, Message> = match state.side_tab {
        SidePaneTab::Files => side_files(state),
        SidePaneTab::Tasks => side_tasks(state),
        SidePaneTab::Diff => side_diff(state),
        SidePaneTab::Terminal => side_terminal(state),
        SidePaneTab::Bash => side_bash(state),
    };
    container(column![header, hairline(theme), body].spacing(SPF_1))
        .padding(SP_2)
        .width(Length::Fixed(SIDE_PANE_WIDTH))
        .height(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

fn side_tab_button<'a>(
    state: &'a State,
    tab: SidePaneTab,
    key: &'static str,
) -> Element<'a, Message> {
    let theme = state.theme;
    let active = state.side_tab == tab;
    button(rich_line(state.texts.resolve(key), active, FONT_SM))
        .on_press(Message::SideTab(tab))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if active {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        })
        .into()
}

/// 文件树标签：懒加载目录 + 只读预览；错误与截断显式。
fn side_files(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut column_body = column![].spacing(SPF_0_5);
    if let Some(status) = state.tree_status.as_deref() {
        column_body = column_body.push(colored_line(status, false, FONT_CAPTION, subtle));
    }
    if state.workspace_tree.is_none() {
        return column_body.into();
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    tree_rows(state, "", 0, &mut rows);
    let tree = scrollable(column(rows).spacing(SPF_0_5)).height(Length::Fixed(260.0));
    column_body = column_body.push(tree);
    if let Some(preview) = state.side_preview.as_ref() {
        column_body = column_body.push(hairline(state.theme));
        column_body = column_body.push(rich_line(&preview.path, true, FONT_CAPTION));
        let mut lines: Vec<Element<'_, Message>> = Vec::new();
        for (count, line) in preview.content.lines().enumerate() {
            if count >= SIDE_PREVIEW_LINES {
                break;
            }
            lines.push(colored_line(line, false, FONT_CAPTION, subtle));
        }
        column_body =
            column_body.push(scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fill));
    }
    column_body.height(Length::Fill).into()
}

fn tree_rows<'a>(state: &'a State, dir: &str, depth: usize, out: &mut Vec<Element<'a, Message>>) {
    if depth > SIDE_TREE_DEPTH || out.len() >= SIDE_TREE_ROWS {
        return;
    }
    let Some(listing) = state.tree_entries.get(dir) else {
        return;
    };
    let subtle = control_colors(state.theme).subtle;
    let indent = "  ".repeat(depth);
    for entry in &listing.entries {
        if out.len() >= SIDE_TREE_ROWS {
            return;
        }
        if entry.is_dir {
            let marker = if state.tree_expanded.contains(&entry.path) {
                "▾"
            } else {
                "▸"
            };
            let label = format!("{indent}{marker} {}", entry.name);
            out.push(
                button(colored_line(&label, false, FONT_SM, subtle))
                    .on_press(Message::SideToggleDir(entry.path.clone()))
                    .padding([SP_0_5, SP_1])
                    .width(Length::Fill)
                    .style(move |_theme, status| {
                        control_button_style(state.theme, Emphasis::Ghost, status)
                    })
                    .into(),
            );
            if state.tree_expanded.contains(&entry.path) {
                tree_rows(state, &entry.path, depth + 1, out);
            }
        } else {
            let label = format!("{indent}· {}", entry.name);
            out.push(
                button(colored_line(&label, false, FONT_SM, subtle))
                    .on_press(Message::SideFileOpen(entry.path.clone()))
                    .padding([SP_0_5, SP_1])
                    .width(Length::Fill)
                    .style(move |_theme, status| {
                        control_button_style(state.theme, Emphasis::Ghost, status)
                    })
                    .into(),
            );
        }
    }
    if listing.truncated {
        out.push(colored_line(
            state.texts.resolve("gui.side.truncated"),
            false,
            FONT_CAPTION,
            subtle,
        ));
    }
}

/// 任务标签：当前会话任务（只读、有界）。
fn side_tasks(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if state.side_tasks.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        ));
    }
    for task in state.side_tasks.iter().take(SIDE_TASK_ROWS) {
        rows.push(rich_line(
            &format!("[{}] {}", task.status, task.title),
            false,
            FONT_SM,
        ));
    }
    scrollable(column(rows).spacing(SPF_0_5))
        .height(Length::Fill)
        .into()
}

/// side pane 后台 Bash 标签（FR-814／T443）：任务状态与有界尾部，只读。
fn side_bash(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if let Some(error) = &state.background_error {
        rows.push(colored_line(error, false, FONT_SM, subtle));
    }
    if state.background_tasks.is_empty() {
        rows.push(colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        ));
    }
    for task in state.background_tasks.iter().take(SIDE_BACKGROUND_ROWS) {
        let exit = task
            .exit_code
            .map(|code| format!(" · {code}"))
            .unwrap_or_default();
        let expanded = state.background_expanded.as_deref() == Some(task.task_id.as_str());
        // 标题即展开开关（同一任务再按收起）；行数始终有界。
        rows.push(
            button(rich_line(
                &format!(
                    "{}{} [{}]{}",
                    if expanded { "▾ " } else { "▸ " },
                    task.task_id,
                    task.status,
                    exit
                ),
                false,
                FONT_SM,
            ))
            .on_press(Message::BackgroundExpand(task.task_id.clone()))
            .padding([SP_0_5, SP_1])
            .style(move |_theme, status| control_button_style(state.theme, Emphasis::Ghost, status))
            .into(),
        );
        let limit = if expanded {
            SIDE_BACKGROUND_DETAIL_LINES
        } else {
            SIDE_BACKGROUND_LINES
        };
        for line in tail_lines(&task.output_tail, limit) {
            rows.push(colored_line(&line, false, FONT_XS, subtle));
        }
    }
    scrollable(column(rows).spacing(SPF_0_5))
        .height(Length::Fill)
        .into()
}

/// 取文本尾部最多 `max` 行（有界；不复制全文）。
fn tail_lines(text: &str, max: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(max)..]
        .iter()
        .map(|line| (*line).to_string())
        .collect()
}

/// side pane diff 标签（T443）：复用当前会话 diff 快照，只读、有界（≤SIDE_DIFF_ROWS）。
/// 折叠与脱敏沿用 Diff 视图同一口径（`fold_diff_lines`／`redact_diff_text`）。
fn side_diff(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    if state.side_diff.is_empty() {
        return colored_line(
            state.texts.resolve("gui.side.empty"),
            false,
            FONT_SM,
            subtle,
        );
    }
    let capped: Vec<whcode_app::view_source::DiffLine> = state
        .side_diff
        .iter()
        .take(SIDE_DIFF_ROWS)
        .cloned()
        .collect();
    let toggle_key = if state.diff_expanded {
        "gui.diff.collapse"
    } else {
        "gui.diff.expand"
    };
    let toggle = button(colored_line(
        state.texts.resolve(toggle_key),
        false,
        FONT_SM,
        subtle,
    ))
    .on_press(Message::ToggleDiffFold)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let lines: Vec<Element<'_, Message>> = fold_diff_lines(&capped, state.diff_expanded)
        .into_iter()
        .map(|render_row| match render_row {
            DiffRenderRow::Line { marker, text } => {
                let color = diff_line_color(theme, marker);
                let bar: Element<'_, Message> = container("")
                    .width(Length::Fixed(3.0))
                    .height(Length::Fixed(18.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color)),
                        ..container::Style::default()
                    })
                    .into();
                let body = colored_line(&format!("{marker}{text}"), true, FONT_SM, color);
                row(mirrored_order(
                    is_rtl_locale(&state.texts.locale),
                    vec![bar, body],
                ))
                .spacing(SPF_2)
                .into()
            }
            DiffRenderRow::Folded(count) => colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]),
                false,
                FONT_CAPTION,
                subtle,
            ),
        })
        .collect();
    column![
        toggle,
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| theme.scrollbar())
            .height(Length::Fill)
    ]
    .into()
}

/// 终端标签（ADR-114）：只读输出（最近 200 行）＋行输入；无 PTY、无 ANSI。
fn side_terminal(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let mut body = column![].spacing(SPF_1);
    if let Some(status) = state.terminal_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_CAPTION, subtle));
    }
    if state.terminal_truncated {
        body = body.push(colored_line(
            state.texts.resolve("gui.side.terminal_truncated"),
            false,
            FONT_CAPTION,
            subtle,
        ));
    }
    let skip = state
        .terminal_lines
        .len()
        .saturating_sub(TERMINAL_RENDER_LINES);
    let lines: Vec<Element<'_, Message>> = state
        .terminal_lines
        .iter()
        .skip(skip)
        .map(|line| colored_line(line, true, FONT_CAPTION, subtle))
        .collect();
    let output = scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fill);
    let input = text_input(
        state.texts.resolve("gui.side.terminal_input"),
        &state.terminal_input,
    )
    .on_input(Message::TerminalInputChanged)
    .on_submit(Message::TerminalSubmit)
    .padding(SP_1)
    .size(FONT_SM);
    let run = button(rich_line(
        state.texts.resolve("gui.side.terminal_run"),
        false,
        FONT_SM,
    ))
    .on_press(Message::TerminalSubmit)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    body.push(output)
        .push(row![input, run].spacing(SPF_1))
        .into()
}

/// 分屏工作区（T443／FR-814）：1 个窗格走既有单栏；2—4 个窗格按宽度比例并排。
///
/// 焦点窗格沿用完整对话面板（历史＋composer），非焦点窗格只读最近若干条预览——
/// 输入焦点唯一，避免同一份 `chat_input` 被多个窗格同时改写。关闭窗格不发会话命令，
/// 会话继续在后台运行。
fn chat_workspace(state: &State) -> Element<'_, Message> {
    let workspace: Element<'_, Message> = if state.pane_count <= 1 {
        chat_panel(state)
    } else {
        let mut columns: Vec<Element<'_, Message>> = Vec::new();
        for index in 0..usize::from(state.pane_count) {
            let focused = index == usize::from(state.pane_focus);
            let body: Element<'_, Message> = if focused {
                chat_panel(state)
            } else {
                pane_transcript(state, index)
            };
            let portion = (state.pane_widths[index].clamp(0.05, 1.0) * 1000.0).round() as u16;
            columns.push(
                container(column![pane_header(state, index, focused), body])
                    .width(Length::FillPortion(portion))
                    .height(Length::Fill)
                    .into(),
            );
        }
        row(columns).spacing(SPF_2).height(Length::Fill).into()
    };
    column![pane_count_strip(state), workspace]
        .spacing(SPF_1)
        .height(Length::Fill)
        .into()
}

/// 窗格数快捷条（T443）：四个小按钮直达 1—4 窗格；当前值高亮。
fn pane_count_strip(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut buttons: Vec<Element<'_, Message>> = Vec::new();
    for count in 1..=MAX_PANES {
        let current = state.pane_count == count;
        let button = button(colored_line(
            &format!("{count}"),
            current,
            if current { FONT_SM } else { FONT_BASE },
            control_colors(theme).subtle,
        ))
        .on_press_maybe(
            state
                .executor
                .is_some()
                .then_some(Message::PaneCount(count)),
        )
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        buttons.push(button.into());
    }
    container(row(buttons).spacing(SPF_1))
        .width(Length::Fill)
        .into()
}

/// 窗格标题栏：序号、焦点标记、会话标题与关闭按钮（焦点点击切换）。
/// 窗格会话选择项（T443）：显示标题，值保持稳定会话标识。
#[derive(Clone, PartialEq, Eq)]
struct PaneChoice {
    id: String,
    title: String,
}

impl std::fmt::Display for PaneChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.title)
    }
}

fn pane_header(state: &State, index: usize, focused: bool) -> Element<'_, Message> {
    let theme = state.theme;
    let session_id = state.pane_sessions[index].as_deref();
    let title = session_id
        .and_then(|id| {
            state
                .sidebar_sessions
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.title.clone())
        })
        .unwrap_or_else(|| state.texts.resolve("gui.pane.empty").to_string());
    let marker = if focused { "> " } else { "  " };
    let label = format!("{marker}{}. {title}", index + 1);
    let focus_button = button(rich_line(&label, focused, FONT_SM))
        .on_press(Message::PaneFocus(index as u8))
        .padding([SP_1, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut row_items: Vec<Element<'_, Message>> = vec![focus_button.into()];
    if state.pane_count > 1 {
        // 窗格内切换会话（T443）：选择器直接改本窗格绑定，不先移动焦点。
        let choices: Vec<PaneChoice> = state
            .sidebar_sessions
            .iter()
            .map(|row| PaneChoice {
                id: row.id.clone(),
                title: row.title.clone(),
            })
            .collect();
        let selected =
            session_id.and_then(|id| choices.iter().find(|choice| choice.id == id).cloned());
        let selector = pick_list(choices, selected, move |choice: PaneChoice| {
            Message::PaneSelect(index as u8, Some(choice.id))
        })
        .text_size(FONT_XS)
        .width(Length::Fixed(110.0))
        .placeholder(state.texts.resolve("gui.pane.select"));
        row_items.push(selector.into());
        let close = button(colored_line(
            "×",
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ))
        .on_press(Message::PaneClose(index as u8))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        row_items.push(close.into());
    }
    container(row(row_items).spacing(SPF_1))
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 非焦点窗格：只读对话预览（有界条数与字符数；空会话不伪造历史）。
fn pane_transcript(state: &State, index: usize) -> Element<'_, Message> {
    let entries = &state.pane_previews[index];
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    if entries.is_empty() {
        lines.push(colored_line(
            state.texts.resolve("gui.pane.empty"),
            false,
            FONT_SM,
            control_colors(state.theme).subtle,
        ));
    } else {
        for (role, content) in entries {
            let mut text = String::new();
            for (count, ch) in content.chars().enumerate() {
                if count >= PANE_PREVIEW_CHARS {
                    text.push('…');
                    break;
                }
                text.push(ch);
            }
            lines.push(rich_line(&format!("[{role}] {text}"), false, FONT_SM));
        }
    }
    scrollable(column(lines).spacing(SPF_1))
        .height(Length::Fill)
        .into()
}

/// Activity 胶囊与详情（T462／FR-832）：主数字与失败数分列，停止只在详情。
///
/// 只读 `tool_cards` 快照；详情行数有界（[`ACTIVITY_PANEL_ROWS`]），超出注总数。
/// Activity 胶囊文案（T462／FR-832）：有运行项显示运行数，否则显示已结束数；失败单独追加。
fn activity_label(state: &State, activity: ActivitySummary) -> String {
    let base = match activity.primary() {
        Some(number) if activity.running > 0 => state
            .texts
            .resolve_fmt("gui.activity.active", &[("n", &number.to_string())]),
        Some(number) => state
            .texts
            .resolve_fmt("gui.activity.finished", &[("n", &number.to_string())]),
        None => state.texts.resolve("gui.activity.title").to_string(),
    };
    if activity.failed > 0 {
        format!(
            "{base} · {}",
            state.texts.resolve_fmt(
                "gui.activity.failed",
                &[("n", &activity.failed.to_string())]
            )
        )
    } else {
        base
    }
}

/// 会话摘要的胶囊顺序与文案（T462／FR-832）：Goal → Todo → Changes → Activity。
/// 空类别不占位，顺序固定；Todo 只读最近一次整表快照。
fn summary_capsule_labels(state: &State) -> Vec<(&'static str, String)> {
    let mut labels = Vec::new();
    if !state.snapshot.goal_summary.is_empty() {
        labels.push(("goal", state.snapshot.goal_summary.clone()));
    }
    if let Some(view) = state.todos.as_ref().filter(|view| !view.items.is_empty()) {
        let counts = whcode_app::counts_by_status(&view.items);
        let done = counts.get("completed").copied().unwrap_or(0);
        labels.push((
            "todo",
            state.texts.resolve_fmt(
                "gui.todo.count",
                &[
                    ("done", &done.to_string()),
                    ("total", &view.items.len().to_string()),
                ],
            ),
        ));
    }
    if let Some(changes) = state
        .file_changes
        .as_deref()
        .filter(|changes| !changes.is_empty())
    {
        labels.push((
            "changes",
            state
                .texts
                .resolve_fmt("gui.changes.count", &[("n", &changes.len().to_string())]),
        ));
    }
    let activity = activity_summary(&state.tool_cards);
    if activity.is_visible() {
        labels.push(("activity", activity_label(state, activity)));
    }
    labels
}

/// Activity 详情（T462／FR-832）：头部＋有界列表，只在展开时调用。
fn activity_details(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    let header: Vec<Element<'_, Message>> = vec![
        rich_line(state.texts.resolve("gui.activity.title"), false, FONT_XS),
        container(column![]).width(Length::Fill).into(),
        button(rich_line(
            state.texts.resolve("gui.activity.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ActivityClose)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    ];
    lines.push(row(header).align_y(iced::Alignment::Center).into());
    if state.tool_cards.is_empty() {
        lines.push(colored_line(
            state.texts.resolve("gui.activity.empty"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
    } else {
        for card in state.tool_cards.iter().take(ACTIVITY_PANEL_ROWS) {
            let status = card
                .state
                .as_deref()
                .unwrap_or(state.texts.resolve("gui.tool.running"));
            let suffix = card
                .error_code
                .as_deref()
                .map(|code| format!(" · {code}"))
                .unwrap_or_default();
            lines.push(colored_line(
                &format!("{} [{status}]{suffix}", card.tool_name),
                false,
                FONT_XS,
                control_colors(theme).subtle,
            ));
        }
        let more = state.tool_cards.len().saturating_sub(ACTIVITY_PANEL_ROWS);
        if more > 0 {
            lines.push(colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.activity.more", &[("n", &more.to_string())]),
                false,
                FONT_XS,
                control_colors(theme).subtle,
            ));
        }
    }
    container(column(lines).spacing(SPF_0_5))
        .width(Length::Fill)
        .into()
}

/// 待办状态文案（T462／FR-832）：三态翻译，未知状态原样显示（有界，不丢信息）。
fn todo_status_label(state: &State, status: &str) -> String {
    match status {
        "pending" => state.texts.resolve("gui.todo.pending").to_string(),
        "in_progress" => state.texts.resolve("gui.todo.in_progress").to_string(),
        "completed" => state.texts.resolve("gui.todo.completed").to_string(),
        other => other.to_string(),
    }
}

/// Todo 详情（T462／FR-832）：头部＋有界列表，只在展开时调用。
fn todo_details(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    let header: Vec<Element<'_, Message>> = vec![
        rich_line(state.texts.resolve("gui.todo.title"), false, FONT_XS),
        container(column![]).width(Length::Fill).into(),
        button(rich_line(
            state.texts.resolve("gui.todo.close"),
            false,
            FONT_XS,
        ))
        .on_press(Message::TodoClose)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    ];
    lines.push(row(header).align_y(iced::Alignment::Center).into());
    let items = state.todos.as_ref().map(|view| &view.items);
    match items {
        Some(items) if !items.is_empty() => {
            for item in items.iter().take(TODO_PANEL_ROWS) {
                let status = todo_status_label(state, &item.status);
                lines.push(colored_line(
                    &format!("[{status}] {}", item.content.replace(['\n', '\r'], " ")),
                    false,
                    FONT_XS,
                    control_colors(theme).subtle,
                ));
            }
            let more = items.len().saturating_sub(TODO_PANEL_ROWS);
            if more > 0 {
                lines.push(colored_line(
                    &state
                        .texts
                        .resolve_fmt("gui.todo.more", &[("n", &more.to_string())]),
                    false,
                    FONT_XS,
                    control_colors(theme).subtle,
                ));
            }
        }
        _ => lines.push(colored_line(
            state.texts.resolve("gui.todo.empty"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        )),
    }
    container(column(lines).spacing(SPF_0_5))
        .width(Length::Fill)
        .into()
}

fn chat_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    // 模型：从注册表里选（ADR-102 修正）——此前是自由文本，用户既看不见有哪些模型，
    // 也无从添加。选项来自 LLM 执行器的剖面清单。
    let model_options = state.model_options();
    let model_selected = (!state.chat_provider.is_empty()).then(|| state.chat_provider.clone());
    let model_picker = pick_list(model_options, model_selected, Message::ChatProviderChanged)
        .placeholder(state.texts.resolve("gui.chat.model.choose"))
        .padding([SP_1, SP_2])
        .text_size(FONT_SM)
        .width(Length::Fixed(210.0));
    // 模型级选择（T469／FR-839）：当前剖面的模型目录；未声明目录时不渲染，
    // 不伪造空清单。选中值未选择时显示剖面默认模型（与提交口径一致）。
    let profile_models: Vec<String> = state
        .current_profile_catalogue()
        .map(|profile| {
            profile
                .models
                .iter()
                .map(|option| option.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let chat_model_selected = state
        .effective_chat_model()
        .filter(|id| profile_models.contains(id));
    let chat_model_picker = (!profile_models.is_empty()).then(|| {
        pick_list(
            profile_models,
            chat_model_selected,
            Message::ChatModelChanged,
        )
        .placeholder(state.texts.resolve("gui.chat.model.choose"))
        .padding([SP_1, SP_2])
        .text_size(FONT_SM)
        .width(Length::Fixed(180.0))
    });
    // 思考档位（T469／FR-839）：只渲染当前模型声明的档位（顺序即声明顺序）；
    // “自动”= 未请求（协议层取模型默认）；失效档位已在状态切换时留空，不在此补。
    let thought_levels = state.current_thought_levels();
    let thinking_chip = |value: Option<String>, label: String| {
        let active = state.chat_thinking == value;
        button(rich_line(&label, false, FONT_XS))
            .on_press_maybe(
                (!state.turn_running).then_some(Message::ChatThinkingChanged(value.clone())),
            )
            .padding([SP_1, SP_2])
            .style(move |_theme, status| {
                control_button_style(
                    theme,
                    if active {
                        Emphasis::Secondary
                    } else {
                        Emphasis::Ghost
                    },
                    status,
                )
            })
    };
    let mut thinking_chips: Vec<Element<'_, Message>> = Vec::new();
    if !thought_levels.is_empty() {
        thinking_chips.push(colored_line(
            state.texts.resolve("gui.chat.thinking"),
            false,
            FONT_XS,
            control_colors(theme).subtle,
        ));
        thinking_chips.push(
            thinking_chip(
                None,
                state.texts.resolve("gui.chat.thinking.auto").to_string(),
            )
            .into(),
        );
        for level in &thought_levels {
            let label = if level.label.trim().is_empty() {
                level.value.clone()
            } else {
                level.label.clone()
            };
            thinking_chips.push(thinking_chip(Some(level.value.clone()), label).into());
        }
    }
    // 计划模式切换器（ADR-102：whcode 把权限模式放在 composer 内，一眼可见当前态）。
    // 状态取自 `snapshot.plan_active`（`plan::is_active` 的只读镜像），不本地缓存，
    // 避免与命令层真实状态漂移。
    let plan_active = state.snapshot.plan_active;
    let plan_label = state.texts.resolve(if plan_active {
        "gui.plan.on"
    } else {
        "gui.plan.off"
    });
    let plan_toggle = button(rich_line(plan_label, false, FONT_SM))
        .on_press_maybe(
            (!state.turn_running && state.executor.is_some()).then_some(Message::PlanToggle),
        )
        .padding([SP_1, SP_2])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if plan_active {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        });
    let provider_label = state.texts.resolve("gui.chat.provider");
    let input = text_input(
        state.texts.resolve("gui.chat.prompt.placeholder"),
        state.chat_input.as_str(),
    )
    .on_input(Message::ChatInputChanged)
    .on_submit(Message::ChatSubmit)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    // turn 运行中：发送禁用（面板开新 turn 会与连接锁竞争）、取消保持可用
    // （取消经标记目录跨线程生效，不触库）；状态行呈现运行进度或最近结果。
    // 发送是主操作（ADR-102 `primary` 填充），取消与模型目录为次／弱操作。
    let send = button(rich_line(
        state.texts.resolve("gui.chat.send"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe((!state.turn_running && state.llm.is_some()).then_some(Message::ChatSubmit))
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
    let cancel = button(rich_line(
        state.texts.resolve("gui.chat.cancel"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(state.turn_running.then_some(Message::ChatCancel))
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    // 模型目录（T393／llm.models）：只读视图动作，经执行器摘要。
    let models = button(rich_line(
        state.texts.resolve("gui.chat.models"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::ShowModels)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    // Changes 浮层开关（T465／FR-835）：只展开既有文件变更与 diff 快照，不触发新查询。
    let changes_button = button(rich_line(
        state.texts.resolve("gui.changes.title"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::ChangesToggle)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let pick_file = button(rich_line(
        state.texts.resolve("gui.file.at"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(
        state
            .file_index
            .is_some()
            .then_some(Message::OpenFilePicker),
    )
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    // 附件入口（T463／FR-833）：与 `@ 文件` 同源；索引未接入时打开给出显式提示，
    // 故按钮始终可点（不以禁用掩盖未接入）。
    let attach = button(rich_line(
        state.texts.resolve("gui.attachment.add"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::OpenAttachmentPicker)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let add_model = button(rich_line(
        state.texts.resolve("gui.model.add"),
        false,
        FONT_BASE,
    ))
    .on_press(Message::OpenModelForm)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
    // 正文区（FR-741）：历史（缓存快照，仅最近 CHAT_HISTORY_RENDER 条）→
    // 运行中＝进度行＋流式增量（markdown 最小集投影，有界）；完成后＝最近结果投影；
    // 未选会话＝提示。条目格式“[role] 正文”（状态不依赖颜色，ui-design §3）。
    let skipped = state.chat_history.len().saturating_sub(CHAT_HISTORY_RENDER);
    let mut body: Vec<Element<'_, Message>> = Vec::new();
    if skipped > 0 {
        body.push(rich_line(
            &format!("…（更早 {skipped} 条已省略）"),
            false,
            FONT_SM,
        ));
    }
    let history_start = state.chat_history.len().saturating_sub(CHAT_HISTORY_RENDER);
    // canEdit 由 `whcode_app::edit` 单一裁决（T464／FR-834）：最后一条用户消息、无进行中回合。
    let user_count = state
        .chat_history
        .iter()
        .filter(|(role, _)| role == "user")
        .count();
    let mut user_ordinal = state.chat_history[..history_start]
        .iter()
        .filter(|(role, _)| role == "user")
        .count();
    for (role, content) in state.chat_history.iter().skip(history_start) {
        let line = format!("[{role}] {content}");
        match history_role_kind(role) {
            HistoryKind::Plain => {
                body.push(rich_line(&line, false, FONT_SM));
                let mut actions: Vec<Element<'_, Message>> = vec![
                    button(rich_line(
                        state.texts.resolve("gui.chat.copy"),
                        false,
                        FONT_XS,
                    ))
                    .on_press(Message::CopyText(content.clone()))
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                ];
                if whcode_app::edit::can_edit_user_message(
                    user_ordinal,
                    user_count,
                    state.turn_running,
                ) {
                    actions.push(
                        button(rich_line(
                            state.texts.resolve("gui.chat.edit"),
                            false,
                            FONT_XS,
                        ))
                        .on_press(Message::EditStart(user_ordinal))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                    );
                }
                body.push(row(actions).spacing(SPF_1_5).into());
                user_ordinal += 1;
            }
            HistoryKind::Markdown => body.extend(md_elements(&line)),
        }
    }
    if state.turn_running {
        // ADR-087 修订：轮头行（请求短码）——与 TUI 对话流同一词条，四端口径一致。
        if let Some(request_id) = state.active_request_id.as_deref() {
            body.push(rich_line(
                state
                    .texts
                    .resolve_fmt("tui.chat.turn.header", &[("request", request_id)])
                    .as_str(),
                false,
                FONT_CAPTION,
            ));
        }
        body.push(rich_line(
            state
                .texts
                .resolve_fmt(
                    "gui.chat.progress",
                    &[("chunks", &state.chat_progress.to_string())],
                )
                .as_str(),
            false,
            13.0,
        ));
        body.extend(md_elements(state.chat_streaming.as_str()));
    } else {
        // 空态由下方居中的欢迎块承担（ADR-102：不留一片空白，也不把提示塞进对话流）。
        if let Some(text) = state.chat_last.as_deref() {
            body.extend(md_elements(text));
        }
    }
    // 文件变更摘要（T442／G2-03）：前像表聚合、最近 8 条；来源可定位，不含正文。
    if let Some(changes) = state.file_changes.as_ref()
        && !changes.is_empty()
    {
        let paths: Vec<String> = changes
            .iter()
            .take(3)
            .map(|(path, _)| path.clone())
            .collect();
        let more = changes.len().saturating_sub(paths.len());
        let label = if more > 0 {
            state.texts.resolve_fmt(
                "gui.workspace.files_more",
                &[
                    ("n", &changes.len().to_string()),
                    ("more", &format!("+{more}")),
                ],
            )
        } else {
            state
                .texts
                .resolve_fmt("gui.workspace.files", &[("n", &changes.len().to_string())])
        };
        body.push(rich_line(&label, true, FONT_CAPTION));
        if !paths.is_empty() {
            body.push(colored_line(
                &paths.join("，"),
                false,
                FONT_CAPTION,
                control_colors(theme).subtle,
            ));
        }
    }
    // 工具卡（T256／FR-743）：本次对话的工具调用状态、输出与实测时长。卡片数有界
    // （`MAX_TOOL_CARDS`），状态文本不依赖颜色（ui-design §3）。
    if !state.tool_cards.is_empty() {
        let title = state.texts.resolve("gui.tool.title");
        body.push(rich_line(title, false, FONT_CAPTION));
        for card in &state.tool_cards {
            let status = card.state.as_deref().map_or_else(
                || state.texts.resolve("gui.tool.running").to_string(),
                str::to_string,
            );
            let mut line = format!("{} [{status}]", card.tool_name);
            if let Some(ms) = card.duration_ms {
                line.push_str(&format!(" · {ms} ms"));
            }
            if let Some(code) = card.error_code.as_deref() {
                line.push_str(&format!(" · {code}"));
            }
            body.push(rich_line(&line, true, FONT_SM));
            body.push(rich_line(&card.exec_id, true, FONT_XS));
            if let Some(output) = card.output.as_deref() {
                if let Some(diff) = tool_diff_lines(output) {
                    // 工具卡内联 diff（T446）：折叠长上下文、行文本二次脱敏，与 side pane 同口径。
                    let toggle_key = if card.diff_expanded {
                        "gui.diff.collapse"
                    } else {
                        "gui.diff.expand"
                    };
                    body.push(
                        button(rich_line(state.texts.resolve(toggle_key), false, FONT_XS))
                            .on_press(Message::ToolDiffToggle(card.tool_call_id.clone()))
                            .padding([SP_1, SP_2])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                    );
                    for render_row in fold_diff_lines(&diff, card.diff_expanded) {
                        match render_row {
                            DiffRenderRow::Line { marker, text } => {
                                body.push(colored_line(
                                    &format!("{marker}{text}"),
                                    true,
                                    FONT_XS,
                                    diff_line_color(theme, marker),
                                ));
                            }
                            DiffRenderRow::Folded(count) => body.push(colored_line(
                                &state
                                    .texts
                                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]),
                                false,
                                FONT_XS,
                                control_colors(theme).subtle,
                            )),
                        }
                    }
                } else {
                    // 输出有界：卡片只呈现前 200 字符（完整结果在事件表与 tool 消息里）。
                    let shown: String = output.chars().take(200).collect();
                    body.push(rich_line(&shown, false, FONT_XS));
                }
            }
        }
    }
    // 四态审批（T256／FR-745）：turn 线程阻塞等待，决定经审批面回传。
    if let Some(request) = state.approval.as_ref() {
        let heading = state.texts.resolve("gui.approval.title");
        body.push(rich_line(heading, false, FONT_BASE));
        body.push(rich_line(
            &format!(
                "{}: {}",
                state.texts.resolve("gui.approval.tool"),
                request.tool
            ),
            false,
            13.0,
        ));
        body.push(rich_line(
            &format!(
                "{}: {}",
                state.texts.resolve("gui.approval.exec"),
                request.exec_id
            ),
            true,
            12.0,
        ));
        if let Some(reason) = request.display_reason.as_deref() {
            body.push(rich_line(
                &format!("{}: {reason}", state.texts.resolve("gui.approval.reason")),
                false,
                FONT_SM,
            ));
        }
        let answer_button = |key: &'static str, answer| {
            button(rich_line(state.texts.resolve(key), false, FONT_CAPTION))
                .padding([SP_1, SP_2])
                .on_press(Message::ApprovalDecide(answer))
        };
        body.push(
            row(mirrored_order(
                is_rtl_locale(&state.texts.locale),
                vec![
                    answer_button(
                        "gui.approval.approve_turn",
                        whcode_domain::approval::ApprovalAnswer::ApproveTurn,
                    )
                    .into(),
                    answer_button(
                        "gui.approval.approve_once",
                        whcode_domain::approval::ApprovalAnswer::Approve,
                    )
                    .into(),
                    answer_button(
                        "gui.approval.remember",
                        whcode_domain::approval::ApprovalAnswer::ApproveRemember,
                    )
                    .into(),
                    answer_button(
                        "gui.approval.reject",
                        whcode_domain::approval::ApprovalAnswer::RejectRemember,
                    )
                    .into(),
                ],
            ))
            .spacing(SPF_2)
            .into(),
        );
    }
    if let Some(status) = state.approval_status.as_deref() {
        body.push(rich_line(status, false, FONT_SM));
    }
    body.push(rich_line(
        state.texts.resolve("gui.chat.history.hint"),
        false,
        FONT_CAPTION,
    ));
    if let Some(models) = state.model_status.as_deref() {
        body.push(rich_line(models, true, FONT_SM));
    }
    // ADR-102 主界面对齐（whcode composer 形制）：对话流占满上方，输入区固定在底部；
    // 输入框满宽，发送／取消／模型在下一行——不再把输入框挤在按钮中间。
    let subtle = control_colors(state.theme).subtle;
    // 空态判定看「有没有对话内容」，不看 body 是否为空——提示行也会进 body，
    // 用 body.is_empty() 会让欢迎块永远不出现（实测：左上角一行提示 + 大片空白）。
    let empty = state.chat_history.is_empty()
        && state.chat_last.is_none()
        && state.chat_streaming.is_empty()
        && !state.turn_running;
    // 通知路由（G2-03）：最新一条完成通知；队列有界，焦点会话不重复提示。
    if let Some((_, label)) = state.notices.back() {
        body.push(colored_line(
            label,
            false,
            FONT_CAPTION,
            control_colors(theme).tag,
        ));
    }
    let conversation: Element<'_, Message> = if empty {
        // whcode 空态：居中欢迎语 + 一个可点入口，而不是左上角一行提示加大片空白。
        let chooser = button(rich_line(
            state.texts.resolve("gui.chat.pick_session"),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::SelectView(ViewId::Sessions))
        .padding([SP_1_5, SP_3])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        container(
            column![
                rich_line(state.texts.resolve("gui.chat.new"), false, FONT_XL),
                colored_line(
                    state.texts.resolve("gui.chat.hint"),
                    false,
                    FONT_CAPTION,
                    subtle
                ),
                chooser,
            ]
            .spacing(SPF_2_5)
            .align_x(iced::Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        // FR-812：composer 以 dock 形态覆盖在会话区底部；正文末尾预留 dock 高度，
        // 滚动到底时最后一条消息不被输入卡遮住（原生端无 CSS sticky 的等价实现）。
        let transcript = scrollable(
            container(column(body))
                .width(Length::Fill)
                .padding(Padding::default().bottom(CHAT_DOCK_RESERVE)),
        )
        .id(iced::widget::Id::new(CHAT_SCROLL_ID))
        .height(Length::Fill);
        // 轮次导航 rail（T464／FR-834）：≥2 个 query 且宽度达阈值才出现；
        // 低于阈值完全隐藏，不预留 48px 占位。
        let queries = query_indexes(&state.chat_history);
        if rail_visible(state.size.width, queries.len()) {
            let mut bars: Vec<Element<'_, Message>> = Vec::new();
            for position in 0..queries.len() {
                let width = rail_bar_width(position, state.rail_hover);
                let active = state.rail_hover == Some(position);
                bars.push(
                    mouse_area(
                        container(column![])
                            .width(Length::Fixed(width))
                            .height(Length::FillPortion(1))
                            .style(move |_theme| rail_segment_style(theme, active)),
                    )
                    .on_enter(Message::RailHover(Some(position)))
                    .on_exit(Message::RailHover(None))
                    .on_press(Message::RailJump(position))
                    .into(),
                );
            }
            row![
                container(column(bars).spacing(SPF_1).align_x(iced::Alignment::Center))
                    .width(Length::Fixed(RAIL_HOT_ZONE))
                    .height(Length::Fill)
                    .padding(
                        Padding::default()
                            .top(f32::from(SP_2))
                            .bottom(CHAT_DOCK_RESERVE),
                    ),
                transcript,
            ]
            .into()
        } else {
            transcript.into()
        }
    };
    // whcode composer：输入框与操作同在一个圆角卡片里——上为输入、下为模型与按钮，
    // 发送在最右（主操作），不再是三行分离控件。
    let composer_theme = state.theme;
    let rtl = is_rtl_locale(&state.texts.locale);
    let mut composer_column = column![].spacing(SPF_2);
    // 摘要胶囊（T462／FR-832）：Goal → Todo → Changes → Activity，空类别不占位。
    let capsules = summary_capsule_labels(state);
    if !capsules.is_empty() {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        for (kind, label) in capsules {
            items.push(match kind {
                "todo" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::TodoToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                "changes" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::ChangesToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                "activity" => button(rich_line(&label, false, FONT_XS))
                    .on_press(Message::ActivityToggle)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                _ => container(rich_line(&label, false, FONT_XS))
                    .padding([SP_1, SP_2])
                    .into(),
            });
        }
        composer_column = composer_column.push(row(items).spacing(SPF_1_5));
    }
    if state.activity_open {
        composer_column = composer_column.push(activity_details(state));
    }
    if state.todo_open {
        composer_column = composer_column.push(todo_details(state));
    }
    // 编辑状态条（T464／FR-834）：说明正在编辑哪条消息，可取消；发送时先回退再重发。
    // 勾选“同时重置文件”才把被回退轮次改过的文件写回（T463／FR-833；默认只回退对话）。
    if state.editing_user.is_some() {
        composer_column = composer_column.push(
            row(vec![
                colored_line(
                    state.texts.resolve("gui.chat.editing"),
                    false,
                    FONT_XS,
                    subtle,
                ),
                button(rich_line(
                    if state.edit_reset_files {
                        state.texts.resolve("gui.chat.edit_reset_on")
                    } else {
                        state.texts.resolve("gui.chat.edit_reset_off")
                    },
                    false,
                    FONT_XS,
                ))
                .on_press(Message::EditResetToggle)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
                .into(),
                button(rich_line(
                    state.texts.resolve("gui.chat.edit_cancel"),
                    false,
                    FONT_XS,
                ))
                .on_press(Message::EditCancel)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
                .into(),
            ])
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // 附件条目（T463／FR-833）：已添加项按“文件名 · 类别”展示，可逐个移除；
    // 数量受 `MAX_ATTACHMENTS` 约束，超限拒绝的反馈行在 dock 之外单独呈现。
    if !state.attachments.is_empty() {
        let mut chips: Vec<Element<'_, Message>> = Vec::new();
        for (index, item) in state.attachments.iter().enumerate() {
            chips.push(
                row(vec![
                    // 标签即预览入口（T463）：按落点路由；不可预览时 update 侧显式反馈。
                    button(colored_line(
                        &format!(
                            "{} · {}",
                            item.name,
                            attachment_kind_label(&state.texts, item.kind)
                        ),
                        false,
                        FONT_XS,
                        subtle,
                    ))
                    .on_press(Message::AttachmentPreview(index))
                    .padding([SP_0_5, SP_0_5])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                    button(rich_line(
                        state.texts.resolve("gui.attachment.remove"),
                        false,
                        FONT_XS,
                    ))
                    .on_press(Message::AttachmentRemove(index))
                    .padding([SP_0_5, SP_1])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    })
                    .into(),
                ])
                .spacing(SPF_0_5)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        composer_column = composer_column.push(row(chips).spacing(SPF_1_5));
    }
    composer_column = composer_column.push(
        // 第一行：输入框 + 发送（发送在输入框右端，whcode 形态）。
        row(mirrored_order(
            rtl,
            vec![container(input).width(Length::Fill).into(), send.into()],
        ))
        .spacing(SPF_2)
        .align_y(iced::Alignment::Center),
    );
    composer_column = composer_column.push(
        // 第二行：模型选择（左）与次要动作（右）。
        row(mirrored_order(rtl, {
            let mut items: Vec<Element<'_, Message>> = vec![
                colored_line(provider_label, false, FONT_XS, subtle),
                model_picker.into(),
            ];
            // T469／FR-839：模型覆盖与思考档位紧随剖面选择；未声明不渲染。
            if let Some(picker) = chat_model_picker {
                items.push(picker.into());
            }
            items.append(&mut thinking_chips);
            items.extend([
                // 计划模式紧随模型选择（whcode 权限模式同位置）。
                plan_toggle.into(),
                container(column![]).width(Length::Fill).into(),
                changes_button.into(),
                pick_file.into(),
                attach.into(),
                models.into(),
                add_model.into(),
                cancel.into(),
            ]);
            items
        }))
        .spacing(SPF_1_5)
        .align_y(iced::Alignment::Center),
    );
    // T447：退出计划模式需人工确认（进入无需确认）。
    if state.plan_exit_pending {
        let yes = button(rich_line(
            state.texts.resolve("gui.plan.exit_yes"),
            false,
            FONT_SM,
        ))
        .on_press(Message::PlanExitConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
        let no = button(rich_line(
            state.texts.resolve("gui.plan.exit_no"),
            false,
            FONT_SM,
        ))
        .on_press(Message::PlanExitCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        composer_column = composer_column.push(
            row(mirrored_order(
                rtl,
                vec![
                    colored_line(
                        state.texts.resolve("gui.plan.exit_confirm"),
                        false,
                        FONT_XS,
                        subtle,
                    ),
                    yes.into(),
                    no.into(),
                ],
            ))
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // T442／FR-813：切到 yolo 前先做风险确认（确认前不执行，可取消）。
    if state.yolo_pending {
        let yes = button(rich_line(
            state.texts.resolve("gui.yolo.enable"),
            false,
            FONT_SM,
        ))
        .on_press(Message::YoloEnableConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
        let no = button(rich_line(
            state.texts.resolve("gui.yolo.cancel"),
            false,
            FONT_SM,
        ))
        .on_press(Message::YoloEnableCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        composer_column = composer_column.push(
            row(mirrored_order(
                rtl,
                vec![
                    colored_line(
                        state.texts.resolve("gui.yolo.confirm"),
                        false,
                        FONT_XS,
                        subtle,
                    ),
                    yes.into(),
                    no.into(),
                ],
            ))
            .spacing(SPF_1_5)
            .align_y(iced::Alignment::Center),
        );
    }
    // T449／FR-820：`$` 技能 mention 选择器——只把技能名插入输入框，不扫描正文、
    // 不执行 Hook、不发送模型；候选来自既有技能目录快照，按前缀过滤且最多 8 项。
    if let Some(query) = skill_mention_query(&state.chat_input).map(str::to_string) {
        let candidates = skill_mention_candidates(state, &query);
        if !candidates.is_empty() {
            let mut chips: Vec<Element<'_, Message>> = Vec::new();
            for name in candidates {
                chips.push(
                    button(rich_line(&format!("${name}"), false, FONT_SM))
                        .on_press(Message::SkillMentionPick(name))
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        })
                        .into(),
                );
            }
            composer_column = composer_column.push(row(chips).spacing(SPF_1_5));
        }
    }
    // Changes 浮层（T465／FR-835）：Agent 文件区与独立 Git 区，各自由有界快照渲染，
    // 不新增查询、不混合计数。
    if state.changes_open {
        let mut lines: Vec<Element<'_, Message>> = Vec::new();
        let header: Vec<Element<'_, Message>> = vec![
            rich_line(state.texts.resolve("gui.changes.title"), false, FONT_SM),
            container(column![]).width(Length::Fill).into(),
            button(rich_line(
                state.texts.resolve("gui.changes.close"),
                false,
                FONT_XS,
            ))
            .on_press(Message::ChangesClose)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        ];
        lines.push(row(header).align_y(iced::Alignment::Center).into());
        match state.file_changes.as_deref() {
            Some(changes) if !changes.is_empty() => {
                for (path, count) in changes.iter().take(CHANGES_PANEL_ROWS) {
                    lines.push(
                        row(vec![
                            container(colored_line(
                                &format!("{path} · {count}"),
                                false,
                                FONT_XS,
                                subtle,
                            ))
                            .width(Length::Fill)
                            .into(),
                            button(rich_line(
                                state.texts.resolve("gui.changes.open"),
                                false,
                                FONT_XS,
                            ))
                            .on_press(Message::ChangesOpenFile(path.clone()))
                            .padding([SP_0_5, SP_1])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                            button(rich_line(
                                state.texts.resolve("gui.changes.copy"),
                                false,
                                FONT_XS,
                            ))
                            .on_press(Message::ChangesCopyPath(path.clone()))
                            .padding([SP_0_5, SP_1])
                            .style(move |_theme, status| {
                                control_button_style(theme, Emphasis::Ghost, status)
                            })
                            .into(),
                        ])
                        .spacing(SPF_1_5)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                let more = changes.len().saturating_sub(CHANGES_PANEL_ROWS);
                if more > 0 {
                    lines.push(colored_line(
                        &state
                            .texts
                            .resolve_fmt("gui.changes.more", &[("n", &more.to_string())]),
                        false,
                        FONT_XS,
                        subtle,
                    ));
                }
            }
            _ => lines.push(colored_line(
                state.texts.resolve("gui.changes.empty"),
                false,
                FONT_XS,
                subtle,
            )),
        }
        lines.push(rich_line(
            state.texts.resolve("gui.changes.git"),
            false,
            FONT_XS,
        ));
        if state.side_diff.is_empty() {
            lines.push(colored_line(
                state.texts.resolve("gui.changes.git_empty"),
                false,
                FONT_XS,
                subtle,
            ));
        } else {
            for line in state.side_diff.iter().take(CHANGES_GIT_ROWS) {
                lines.push(colored_line(
                    &format!("{}{}", line.marker, line.text),
                    true,
                    FONT_XS,
                    diff_line_color(theme, line.marker),
                ));
            }
            let more = state.side_diff.len().saturating_sub(CHANGES_GIT_ROWS);
            if more > 0 {
                lines.push(colored_line(
                    &state
                        .texts
                        .resolve_fmt("gui.changes.git_more", &[("n", &more.to_string())]),
                    false,
                    FONT_XS,
                    subtle,
                ));
            }
        }
        composer_column = composer_column.push(
            container(column(lines).spacing(SPF_0_5))
                .padding(SP_2)
                .width(Length::Fill)
                .style(move |_theme| composer_style(composer_theme)),
        );
    }
    let composer = container(composer_column)
        .padding(SP_3)
        .width(Length::Fill)
        .style(move |_theme| composer_style(composer_theme));
    // FR-812：composer 以 dock 形态覆盖在会话可视区底部（原生端对 sticky 的等价实现）；
    // 表单等面板在 dock 之外，出现时压缩会话区高度，不遮挡正文。
    let docked: Element<'_, Message> = stack(vec![
        conversation,
        container(composer)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(iced::Alignment::End)
            .into(),
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
    let mut tail: Vec<Element<'_, Message>> = Vec::new();
    if state.model_form.is_some() {
        tail.push(model_form_panel(state));
    }
    if state.file_picker.is_some() {
        tail.push(file_picker_panel(state));
    }
    if state.attachment_picker.is_some() {
        tail.push(attachment_picker_panel(state));
    }
    // 文件只读预览（T446）：错误行存在也渲染面板（显式失败，不留空）。
    if state.preview.is_some() || state.preview_status.is_some() {
        tail.push(preview_panel(state));
    }
    // 保存成功后的提示（表单已关闭时也要能看到结果与路径）。
    if state.model_form.is_none()
        && let Some(status) = state.model_form_status.as_deref()
    {
        tail.push(colored_line(status, false, FONT_SM, subtle));
    }
    // 附件反馈（超限拒绝／未接入）：与面板并存也显式可见，不静默丢弃。
    if let Some(feedback) = state.attachment_feedback.as_deref() {
        tail.push(colored_line(feedback, false, FONT_SM, subtle));
    }
    if tail.is_empty() {
        docked
    } else {
        column![docked, column(tail).spacing(SPF_2_5)]
            .spacing(SPF_2_5)
            .into()
    }
}

/// 会话操作按钮行（Sessions 视图；执行器未接入时按钮显式禁用提示走反馈行）。
fn op_buttons(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some();
    let item = |label: &str, message: Message| -> Element<'_, Message> {
        let theme = state.theme;
        let item = button(rich_line(label, false, FONT_CAPTION))
            .padding([SP_1, SP_2])
            .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
        if enabled {
            item.on_press(message).into()
        } else {
            // 执行器未接入：按钮保持可见但落到 Disabled 态（不静默无响应）。
            item.into()
        }
    };
    // 两行排布（ADR-102）：十个动作在一行会超出窗口右边界（实测 Plan mode 被裁掉）。
    let rtl = is_rtl_locale(&state.texts.locale);
    let primary_row = row(mirrored_order(
        rtl,
        vec![
            item(
                state.texts.resolve("gui.op.new"),
                Message::OpStart(OpMode::SessionNew),
            ),
            item(
                state.texts.resolve("gui.op.rename"),
                Message::OpStart(OpMode::SessionRename),
            ),
            item(
                state.texts.resolve("gui.op.archive"),
                Message::OpStart(OpMode::SessionArchive { archived: true }),
            ),
            item(
                state.texts.resolve("gui.op.restore"),
                Message::OpStart(OpMode::SessionArchive { archived: false }),
            ),
            item(
                state.texts.resolve("gui.op.delete"),
                Message::OpStart(OpMode::SessionDelete),
            ),
        ],
    ))
    .spacing(SPF_1_5);
    let secondary_row = row(mirrored_order(
        rtl,
        vec![
            item(
                state.texts.resolve("gui.op.purge"),
                Message::OpStart(OpMode::Purge {
                    before_ms: purge_cutoff_ms(),
                }),
            ),
            // T393（ADR-089 批 4）：fork／rewind／restore／plan 写面对等入口。
            item(
                state.texts.resolve("gui.op.fork"),
                Message::OpStart(OpMode::SessionFork),
            ),
            item(
                state.texts.resolve("gui.op.rewind"),
                Message::OpStart(OpMode::SessionRewind),
            ),
            item(
                state.texts.resolve("gui.op.preimage"),
                Message::OpStart(OpMode::SessionRestore {
                    exec_id: String::new(),
                }),
            ),
            item(
                state.texts.resolve("gui.op.plan"),
                Message::OpStart(OpMode::SessionPlanSet),
            ),
            item(
                state.texts.resolve("gui.op.permission"),
                Message::OpStart(OpMode::SessionPermissionModeSet),
            ),
        ],
    ))
    .spacing(SPF_1_5);
    let buttons = column![primary_row, secondary_row].spacing(SPF_1_5);
    if enabled {
        return buttons.into();
    }
    // 按钮全灰时显式说明原因（ADR-102：可点与不可点都要有可见理由，不静默无响应）。
    column![
        buttons,
        colored_line(
            state.texts.resolve("gui.op.not_supported"),
            false,
            FONT_SM,
            control_colors(state.theme).subtle,
        )
    ]
    .spacing(SPF_1)
    .into()
}

/// Spec 视图写命令按钮（ADR-092／FR-800）：阶段推进与强制放行（reason 必填）。
/// 无执行器时按钮不响应（与 op_buttons 同口径，不静默成功）。
fn spec_controls(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some();
    let item = |label: &str, message: Message| -> Element<'_, Message> {
        let theme = state.theme;
        let item = button(rich_line(label, false, FONT_CAPTION))
            .padding([SP_1, SP_2])
            .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
        if enabled {
            item.on_press(message).into()
        } else {
            item.into()
        }
    };
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            item(
                state.texts.resolve("gui.op.spec.next"),
                Message::OpStart(OpMode::SpecNext),
            ),
            item(
                state.texts.resolve("gui.op.spec.force"),
                Message::OpStart(OpMode::SpecForceAdvance { to: None }),
            ),
        ],
    ))
    .spacing(SPF_1_5)
    .into()
}

/// 运行时视图写命令按钮（ADR-092／FR-800 批 2）：启用／停用／登记本地 payload。
/// 无选中行或无执行器时不响应（不静默成功）；install 需要选中行冻结 name。
fn runtime_controls(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some() && state.runtime_selected.is_some();
    let selected = state
        .runtime_entries
        .as_ref()
        .and_then(|entries| state.runtime_selected.and_then(|i| entries.get(i)))
        .map(|entry| entry.name.clone());
    let item = |label: String, message: Option<Message>| -> Element<'_, Message> {
        let theme = state.theme;
        let item = button(rich_line(&label, false, FONT_CAPTION))
            .padding([SP_1, SP_2])
            .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
        match message {
            Some(message) if enabled => item.on_press(message).into(),
            _ => item.into(),
        }
    };
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            item(
                state.texts.resolve("gui.op.runtime.enable").to_string(),
                selected
                    .clone()
                    .map(|name| Message::OpStart(OpMode::RuntimeEnable { name })),
            ),
            item(
                state.texts.resolve("gui.op.runtime.disable").to_string(),
                selected
                    .clone()
                    .map(|name| Message::OpStart(OpMode::RuntimeDisable { name })),
            ),
            item(
                state.texts.resolve("gui.op.runtime.install").to_string(),
                selected.map(|name| Message::OpStart(OpMode::RuntimeInstall { name })),
            ),
        ],
    ))
    .spacing(SPF_1_5)
    .into()
}

/// 事件视图导出按钮（ADR-092／FR-800 批 3）：有界文本呈现＋手动保存；无原生
/// 保存对话框依赖（不新增 crate，ADR-026／027 不变），在 ADR-092 如实登记偏离。
fn events_controls(state: &State) -> Element<'_, Message> {
    let enabled = state.executor.is_some();
    let theme = state.theme;
    let button = button(rich_line(
        state.texts.resolve("gui.op.export"),
        false,
        FONT_CAPTION,
    ))
    .padding([SP_1, SP_2])
    .style(move |_t, status| control_button_style(theme, Emphasis::Secondary, status));
    let button = if enabled {
        button.on_press(Message::OpStart(OpMode::EventsExport))
    } else {
        button
    };
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![button.into()],
    ))
    .into()
}

/// 运行时视图正文（ADR-092／FR-800 批 2）：声明清单行 + 选中状态；无定时器，
/// 清单在 prepare 阶段按需读取（probe=false），选中才读状态。
fn runtime_body(state: &State) -> Element<'_, Message> {
    let mut rows = column![].spacing(SPF_0_5);
    match state.runtime_entries.as_ref() {
        None => {
            rows = rows.push(rich_line(
                state.texts.resolve("tui.empty"),
                false,
                FONT_CAPTION,
            ))
        }
        Some(entries) if entries.is_empty() => {
            rows = rows.push(rich_line(
                state.texts.resolve("tui.empty"),
                false,
                FONT_CAPTION,
            ));
        }
        Some(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                let marker = if state.runtime_selected == Some(index) {
                    "> "
                } else {
                    "  "
                };
                let label = format!(
                    "{marker}{} [{}] default={} {}",
                    entry.name, entry.capability, entry.default_enabled, entry.enable_requirement
                );
                rows = rows.push(
                    button(rich_line(label.as_str(), false, FONT_SM))
                        .on_press(Message::RuntimeSelect(index))
                        .padding([SP_0_5, SP_1_5]),
                );
            }
        }
    }
    if let Some(view) = state.runtime_status.as_ref() {
        rows = rows.push(rich_line(
            &format!(
                "{}: enabled={} version={} available={}",
                view.name,
                view.enabled,
                if view.version.is_empty() {
                    "-"
                } else {
                    &view.version
                },
                view.available.map_or("?".to_string(), |v| v.to_string())
            ),
            false,
            12.0,
        ));
    }
    scrollable(rows.height(Length::Fill)).into()
}

/// 清理截止：默认早于 30 天（预览面板可改天数——op_input 即天数文本）。
fn purge_cutoff_ms() -> i64 {
    now_ms() as i64 - 30 * 24 * 60 * 60 * 1000
}

/// 操作面板（op_mode 激活时渲染在正文上方）：输入 + 预览/确认/取消 + 反馈行。
fn op_panel(state: &State) -> Element<'_, Message> {
    let mode = state.op_mode.clone().unwrap_or(OpMode::SessionNew);
    let needs_input = matches!(
        mode,
        OpMode::SessionNew
            | OpMode::SessionRename
            | OpMode::Purge { .. }
            | OpMode::SessionFork
            | OpMode::SessionRewind
            | OpMode::SessionRestore { .. }
            | OpMode::SessionPlanSet
            | OpMode::SessionPermissionModeSet
            | OpMode::SpecNext
            | OpMode::SpecForceAdvance { .. }
            | OpMode::RuntimeInstall { .. }
            | OpMode::ApprovalRuleWrite
            | OpMode::EventsExport
            | OpMode::CertWrite { .. }
    );
    let destructive = matches!(
        mode,
        OpMode::SessionArchive { .. }
            | OpMode::SessionDelete
            | OpMode::Purge { .. }
            | OpMode::SessionRestore { .. }
    );
    let placeholder = match mode {
        OpMode::SessionNew | OpMode::SessionRename => state.texts.resolve("gui.op.input.title"),
        OpMode::Purge { .. } => state.texts.resolve("gui.op.input.days"),
        _ => "",
    };
    let mut panel = column![];
    let theme = state.theme;
    if needs_input {
        panel = panel.push(
            text_input(placeholder, state.op_input.as_str())
                .on_input(Message::OpInputChanged)
                .on_submit(Message::OpConfirm)
                .padding([SP_1_5, SP_2])
                .width(Length::Fill)
                .style(move |_theme, status| field_style(theme, status)),
        );
    }
    let mut actions: Vec<Element<'_, Message>> = Vec::new();
    if destructive {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.preview"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpPreview)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status))
            .into(),
        );
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.confirm"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpConfirm)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status))
            .into(),
        );
    } else {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.op.confirm"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::OpConfirm)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status))
            .into(),
        );
    }
    actions.push(
        button(rich_line(
            state.texts.resolve("gui.op.cancel"),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::OpCancel)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    );
    panel = panel
        .push(row(mirrored_order(is_rtl_locale(&state.texts.locale), actions)).spacing(SPF_1_5));
    if let Some(feedback) = state.op_feedback.as_deref() {
        panel = panel.push(rich_line(feedback, false, FONT_CAPTION));
    }
    panel.spacing(SPF_1_5).into()
}

/// 检查点面板（FR-748）：列表＋差分摘要；回滚未实现时显式标注“仅浏览”。
fn checkpoint_panel(state: &State) -> Element<'_, Message> {
    let mut body = column![].spacing(SPF_0_5);
    body = body.push(rich_line(
        state.texts.resolve("gui.checkpoints.title"),
        false,
        FONT_BASE,
    ));
    if state.checkpoint_task.is_none() {
        body = body.push(rich_line(
            state.texts.resolve("gui.checkpoints.hint"),
            false,
            FONT_SM,
        ));
        return body.into();
    }
    body = body.push(rich_line(
        state.texts.resolve("gui.checkpoints.degraded"),
        false,
        FONT_SM,
    ));
    if state.checkpoints.is_empty() {
        body = body.push(rich_line(
            state.texts.resolve("gui.checkpoints.empty"),
            false,
            FONT_SM,
        ));
    }
    for point in state.checkpoints.iter().take(50) {
        body = body.push(rich_line(
            &format!("#{} {} {}", point.step, point.id, point.summary),
            true,
            FONT_SM,
        ));
    }
    scrollable(body).height(Length::Fixed(160.0)).into()
}

/// 侧栏控件（FR-746）：搜索、排序三键、归档分段开关。全部本地作用于已准备的
/// 快照（不触库）；无控件时（窄窗口以外的场景）仍可用既有键盘导航。
fn session_controls(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let search = text_input(
        state.texts.resolve("gui.session.search"),
        state.session_filter.as_str(),
    )
    .on_input(Message::SessionFilterChanged)
    .padding([SP_1_5, SP_2])
    .width(Length::Fill)
    .style(move |_theme, status| field_style(theme, status));
    let sort_button = |sort: SessionSort, key: &'static str| {
        let label = if state.session_sort == sort {
            "• "
        } else {
            ""
        };
        let emphasis = if state.session_sort == sort {
            Emphasis::Secondary
        } else {
            Emphasis::Ghost
        };
        button(rich_line(
            &format!("{label}{}", state.texts.resolve(key)),
            false,
            FONT_SM,
        ))
        .on_press(Message::SessionSortChanged(sort))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, emphasis, status))
    };
    let archived = button(rich_line(
        &format!(
            "{}: {}",
            state.texts.resolve("gui.session.archived"),
            if state.session_show_archived {
                state.texts.resolve("gui.session.on")
            } else {
                state.texts.resolve("gui.session.off")
            }
        ),
        false,
        12.0,
    ))
    .on_press(Message::SessionArchivedToggled(
        !state.session_show_archived,
    ))
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        vec![
            search.into(),
            sort_button(SessionSort::LastActive, "gui.session.sort.recent").into(),
            sort_button(SessionSort::Created, "gui.session.sort.created").into(),
            sort_button(SessionSort::Title, "gui.session.sort.title").into(),
            archived.into(),
        ],
    ))
    .spacing(SPF_1)
    .into()
}

/// 会话行文本（FR-746）：选中标记 + 活性标记 + `id 标题 [阶段]`。
///
/// 活性标记（FR-813）：存在未结束 turn 的会话前缀 `● `（原生文本，非 Web/HTML）。
fn session_line(session: &ViewSessionRow, selected: bool, active: bool) -> String {
    let marker = if selected { "> " } else { "  " };
    let dot = if active { "● " } else { "" };
    let pin = if session.pinned { "★ " } else { "" };
    let unread = if session.unread > 0 {
        format!("•{} ", session.unread)
    } else {
        String::new()
    };
    // 任务进度（T442／G2-06）：读取层 join 的派生计数，不复制任务状态。
    let tasks = if session.tasks_total > 0 {
        format!(" ·{}/{}", session.tasks_active, session.tasks_total)
    } else {
        String::new()
    };
    format!(
        "{marker}{dot}{pin}{unread}{} {} [{}]{tasks}",
        session.id, session.title, session.stage
    )
}

/// 侧栏分组（T442／G2-06）：置顶独立分区，活跃次之，归档末位（与 Web `SessionGroup` 同源）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarGroup {
    Pinned,
    Active,
    Archived,
}

/// 会话行所属分区：归档优先判定，其次置顶，其余为活跃。
fn sidebar_group(session: &ViewSessionRow) -> SidebarGroup {
    if session.archived {
        SidebarGroup::Archived
    } else if session.pinned {
        SidebarGroup::Pinned
    } else {
        SidebarGroup::Active
    }
}

/// 会话目录体（FR-746）：置顶／活跃／归档分组标题 + 行（T442／G2-06，与 Web 同源）。
fn session_body(state: &State) -> Element<'_, Message> {
    let mut lines: Vec<String> = Vec::new();
    let mut last: Option<SidebarGroup> = None;
    for (index, session) in state.snapshot.sessions.iter().enumerate() {
        let group = sidebar_group(session);
        if last != Some(group) {
            last = Some(group);
            lines.push(match group {
                SidebarGroup::Pinned => state.texts.resolve("gui.session.group.pinned").to_string(),
                SidebarGroup::Active => state.texts.resolve("gui.session.group.active").to_string(),
                SidebarGroup::Archived => state
                    .texts
                    .resolve("gui.session.group.archived")
                    .to_string(),
            });
        }
        let selected = state.selected == Some(index);
        let active = state.snapshot.active_sessions.contains(&session.id);
        lines.push(session_line(session, selected, active));
    }
    if lines.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), false, FONT_LG);
    }
    scrollable(
        column(
            lines
                .into_iter()
                .map(|line| rich_line(&line, false, FONT_BASE))
                .collect::<Vec<_>>(),
        )
        .spacing(SPF_0_5),
    )
    .style(move |_, _| state.theme.scrollbar())
    .height(Length::Fill)
    .into()
}

/// 任务分组：状态稳定名的展示序（运行中→阻塞→失败→可调度→待办→完成→中止→
/// 中断→未知；未知状态按字典序并入末组，不丢弃任何任务）。
fn task_group_rank(status: &str) -> u8 {
    match status {
        "running" => 0,
        "blocked" => 1,
        "failed" => 2,
        "ready" => 3,
        "pending" => 4,
        "completed" => 5,
        "aborted" => 6,
        "interrupted" => 7,
        _ => 8,
    }
}

/// 按状态分组任务下标（保留原始下标，供行内动作继续按原索引执行）。
fn grouped_task_indexes(tasks: &[ViewTaskRow]) -> Vec<(String, Vec<usize>)> {
    let mut statuses: Vec<String> = tasks.iter().map(|task| task.status.clone()).collect();
    statuses.sort_by(|left, right| {
        task_group_rank(left)
            .cmp(&task_group_rank(right))
            .then_with(|| left.cmp(right))
    });
    statuses.dedup();
    statuses
        .into_iter()
        .map(|status| {
            let indexes = tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| task.status == status)
                .map(|(index, _)| index)
                .collect();
            (status, indexes)
        })
        .collect()
}

/// 按最近更新时间分桶（近 24 小时／近 7 天／更早；组内保持原索引顺序）。
///
/// 时间取任务行的 `updated_at_ms`；`now_ms` 由调用方给出（测试可固定）。
fn timeline_task_indexes(tasks: &[ViewTaskRow], now_ms: i64) -> Vec<(String, Vec<usize>)> {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    let mut buckets: [(&str, Vec<usize>); 3] = [
        ("recent24h", Vec::new()),
        ("week", Vec::new()),
        ("earlier", Vec::new()),
    ];
    for (index, task) in tasks.iter().enumerate() {
        let age = now_ms.saturating_sub(task.updated_at_ms);
        let slot = if age <= DAY_MS {
            0
        } else if age <= 7 * DAY_MS {
            1
        } else {
            2
        };
        buckets[slot].1.push(index);
    }
    buckets
        .into_iter()
        .filter(|(_, indexes)| !indexes.is_empty())
        .map(|(bucket, indexes)| (bucket.to_string(), indexes))
        .collect()
}

/// 任务面板体（FR-747／T442）：按状态分组（whcode 任务侧栏的分组视图），组内保留
/// 依赖缩进与重试计数；行数有界（≤50）。
fn task_body(state: &State) -> Element<'_, Message> {
    if state.snapshot.tasks.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), false, FONT_LG);
    }
    let mut elements: Vec<Element<'_, Message>> = Vec::new();
    if !state.snapshot.summary.is_empty() {
        elements.push(rich_line(&state.snapshot.summary, false, FONT_SM));
    }
    let shown = state.snapshot.tasks.len().min(50);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let groups = if state.task_timeline {
        timeline_task_indexes(&state.snapshot.tasks[..shown], now_ms)
    } else {
        grouped_task_indexes(&state.snapshot.tasks[..shown])
    };
    let subtle = control_colors(state.theme).subtle;
    // 分组口径切换（状态 ↔ 时间线）：一个可逆的视图选项，不改数据。
    elements.push(
        button(colored_line(
            state.texts.resolve(if state.task_timeline {
                "gui.task.group_timeline"
            } else {
                "gui.task.group_status"
            }),
            false,
            FONT_XS,
            subtle,
        ))
        .on_press(Message::TaskGroupToggle)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(state.theme, Emphasis::Ghost, status))
        .into(),
    );
    for (status, indexes) in groups {
        // 组标题：分组名＋计数（数据标签，不做颜色-only 表达）。
        let label = if state.task_timeline {
            state
                .texts
                .resolve(&format!("gui.task.bucket.{status}"))
                .to_string()
        } else {
            status.clone()
        };
        elements.push(colored_line(
            &format!("— {label} ({}) —", indexes.len()),
            false,
            FONT_XS,
            subtle,
        ));
        for index in indexes {
            let task = &state.snapshot.tasks[index];
            let indent = if task.parent_id.is_some() {
                "  ↳ "
            } else {
                ""
            };
            let retries = if task.retry_count > 0 {
                format!(
                    " · {}",
                    state.texts.resolve_fmt(
                        "gui.task.retries",
                        &[("count", &task.retry_count.to_string())]
                    )
                )
            } else {
                String::new()
            };
            elements.push(rich_line(
                &format!(
                    "{indent}{} {} [{}]{}",
                    task.id, task.title, task.status, retries
                ),
                true,
                FONT_BASE,
            ));
        }
    }
    scrollable(column(elements).spacing(SPF_0_5))
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}

/// 任务行按钮（Tasks 视图）：每行 retry/abort（与 TUI 的 R/X 同语义，ADR-056）。
fn task_buttons(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let theme = state.theme;
    let mut rows = column![].spacing(SPF_0_5);
    for (index, task) in state.snapshot.tasks.iter().take(50).enumerate() {
        let label = format!("{} {} {}", task.id, task.status.as_str(), task.title);
        let retry = button(rich_line(
            state.texts.resolve("gui.task.retry"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskRetry(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let abort = button(rich_line(
            state.texts.resolve("gui.task.abort"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskAbort(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        let points = button(rich_line(
            state.texts.resolve("gui.checkpoints.open"),
            false,
            FONT_SM,
        ))
        .on_press(Message::TaskCheckpoints(index))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        rows = rows.push(
            row(mirrored_order(
                rtl,
                vec![
                    rich_line(label.as_str(), false, FONT_CAPTION),
                    retry.into(),
                    abort.into(),
                    points.into(),
                ],
            ))
            .spacing(SPF_1_5),
        );
    }
    if state.snapshot.tasks.is_empty() {
        rows = rows.push(rich_line(
            state.texts.resolve("tui.empty"),
            false,
            FONT_CAPTION,
        ));
    }
    scrollable(rows.height(Length::Fill)).into()
}

/// 工作区顶栏状态行（T465／FR-835）：路径、分支与变更计数；非 Git 与失败都显式。
///
/// 只消费执行器返回的快照（不触库、不执行命令）；刷新是显式按钮，无定时器。
fn workspace_bar(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let refresh = button(rich_line(
        state.texts.resolve("gui.workspace.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::WorkspaceStatusRefresh)
    .padding([SP_0_5, SP_1_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));

    let label = match (
        state.workspace_status.as_ref(),
        state.workspace_status_error.as_deref(),
    ) {
        (Some(view), _) if !view.is_repository => state.texts.resolve_fmt(
            "gui.workspace.not_repo",
            &[("path", &short_path(&view.root))],
        ),
        (Some(view), _) => {
            let branch = view.branch.as_deref().map_or_else(
                || state.texts.resolve("gui.workspace.detached").to_string(),
                str::to_string,
            );
            state.texts.resolve_fmt(
                "gui.workspace.summary",
                &[
                    ("path", &short_path(&view.root)),
                    ("branch", &branch),
                    ("changed", &view.changed().to_string()),
                    ("staged", &view.staged.to_string()),
                    ("unstaged", &view.unstaged.to_string()),
                    ("untracked", &view.untracked.to_string()),
                ],
            )
        }
        (None, Some(error)) => state
            .texts
            .resolve_fmt("gui.workspace.error", &[("error", error)]),
        (None, None) => state.texts.resolve("gui.workspace.unavailable").to_string(),
    };
    let git = button(rich_line(
        state.texts.resolve("gui.git.title"),
        false,
        FONT_XS,
    ))
    .on_press(Message::GitToggle)
    .padding([SP_0_5, SP_1_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row![
        container(colored_line(&label, false, FONT_XS, subtle)).width(Length::Fill),
        refresh,
        git,
    ]
    .spacing(SPF_1)
    .align_y(iced::Alignment::Center)
    .into()
}

/// 顶部 Git 浮层（T465 续）：列 porcelain 变更条目（≤12 行＋其余计数），只读。
///
/// 不执行暂存／提交等写操作（登记为未取得）；条目路径来自有界解析，不在日志或事件中落盘。
fn git_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(colored_line("×", false, FONT_SM, subtle))
        .on_press(Message::GitClose)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        row![
            rich_line(state.texts.resolve("gui.git.title"), false, FONT_BASE),
            container(close)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .align_y(iced::Alignment::Center),
    ]
    .spacing(SPF_0_5);

    match (
        state.workspace_status.as_ref(),
        state.workspace_status_error.as_deref(),
    ) {
        (Some(view), _) if !view.is_repository => {
            body = body.push(colored_line(
                state.texts.resolve("gui.git.not_repo"),
                false,
                FONT_XS,
                subtle,
            ));
        }
        (Some(view), _) => {
            if view.entries.is_empty() {
                body = body.push(colored_line(
                    state.texts.resolve("gui.git.empty"),
                    false,
                    FONT_XS,
                    subtle,
                ));
            } else {
                const MAX_GIT_ROWS: usize = 12;
                for entry in view.entries.iter().take(MAX_GIT_ROWS) {
                    let mut line = format!("{}  {}", entry.code(), entry.path);
                    if entry.conflicted {
                        line.push_str(" · ");
                        line.push_str(state.texts.resolve("gui.git.conflicted"));
                    }
                    if let Some(orig) = entry.orig_path.as_deref() {
                        line.push_str(" ← ");
                        line.push_str(orig);
                    }
                    let mut row_items: Vec<Element<'_, Message>> =
                        vec![rich_line(&line, false, FONT_XS)];
                    // 暂存写面（T465／FR-835）：有索引变化给“取消暂存”，否则给“暂存”；
                    // 冲突条目不提供单边动作（需先解决冲突）。
                    if !entry.conflicted {
                        let staged = entry.index != '.' && entry.index != '?';
                        let key = if staged {
                            "gui.git.unstage"
                        } else {
                            "gui.git.stage"
                        };
                        row_items.push(
                            button(rich_line(state.texts.resolve(key), false, FONT_XS))
                                .on_press(Message::GitStageToggle {
                                    path: entry.path.clone(),
                                    stage: !staged,
                                })
                                .padding([SP_0_5, SP_1])
                                .style(move |_theme, status| {
                                    control_button_style(theme, Emphasis::Ghost, status)
                                })
                                .into(),
                        );
                    }
                    body = body.push(
                        row(row_items)
                            .spacing(SPF_1)
                            .align_y(iced::Alignment::Center),
                    );
                }
                let rest = view.entries.len().saturating_sub(MAX_GIT_ROWS);
                if rest > 0 {
                    let count = rest.to_string();
                    body = body.push(colored_line(
                        &state.texts.resolve_fmt("gui.git.more", &[("n", &count)]),
                        false,
                        FONT_XS,
                        subtle,
                    ));
                }
            }
        }
        (None, Some(error)) => {
            body = body.push(colored_line(error, false, FONT_XS, subtle));
        }
        (None, None) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.git.unavailable"),
                false,
                FONT_XS,
                subtle,
            ));
        }
    }
    // 提交写面（T465／FR-835）：输入→校验确认→提交；确认态与输入分离，改输入即撤销确认。
    body = body.push(
        text_input(
            state.texts.resolve("gui.git.commit_placeholder"),
            &state.git_commit_message,
        )
        .on_input(Message::GitCommitInputChanged)
        .padding([SP_1, SP_2])
        .size(FONT_XS),
    );
    if let Some(message) = state.git_commit_confirm.as_deref() {
        body = body.push(colored_line(
            &state
                .texts
                .resolve_fmt("gui.git.commit_confirm", &[("message", message)]),
            false,
            FONT_XS,
            subtle,
        ));
        let confirm = button(rich_line(
            state.texts.resolve("gui.git.commit"),
            false,
            FONT_XS,
        ))
        .on_press(Message::GitCommitConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::GitCommitCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    } else {
        body = body.push(
            button(rich_line(
                state.texts.resolve("gui.git.commit"),
                false,
                FONT_XS,
            ))
            .on_press(Message::GitCommitPrepare)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    if let Some(status) = state.git_write_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    container(body)
        .padding(SP_2)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 主视图 48px 顶栏（T479／FR-849）：面包屑在左、按钮区在右；按钮区不参与拖动。
///
/// 与上游一致：自动化与插件市场两个主视图共用这条顶栏，且不渲染工作区顶栏。
/// 差异：WHCode 主窗口保留系统装饰，`main_chrome` 为 [`main_window::WindowControls::System`]，
/// 故当前不画自绘窗控；无边框窗口批次注入 `Inline` 后，同一顶栏即渲染三按钮与拖动区
/// （`docs/automations-main-window-drag-region.md`）。
fn main_view_header(state: &State, aux: main_window::AuxView) -> Element<'_, Message> {
    let theme = state.theme;
    let chrome = state.main_chrome;
    let subtle = control_colors(theme).subtle;
    // 侧栏收起时左侧让出左上角浮层；展开时面包屑紧贴内容区左缘。
    let leading = main_window::leading_inset(chrome.sidebar_collapsed);

    let breadcrumb = container(
        button(rich_line(
            state.texts.resolve(aux.title_key()),
            false,
            FONT_SM,
        ))
        .on_press(Message::CloseAux)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
    )
    .padding(Padding::ZERO.left(leading));

    // 拖动区只在无边框窗口（内联窗控）时需要；按钮区永远在它之外。
    let drag: Element<'_, Message> = if chrome.shows_window_controls() {
        mouse_area(
            container(colored_line("", false, FONT_XS, subtle))
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::WindowDrag)
        .into()
    } else {
        container("")
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let mut buttons: Vec<Element<'_, Message>> = Vec::new();
    if chrome.shows_help() {
        buttons.push(
            button(colored_line(
                "?",
                false,
                FONT_SM,
                control_colors(theme).text,
            ))
            .on_press(Message::AuxHelpToggle)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        );
    }
    if chrome.shows_window_controls() {
        let control = |label: &'static str, message: Message| -> Element<'_, Message> {
            button(colored_line(
                label,
                false,
                FONT_SM,
                control_colors(theme).text,
            ))
            .on_press(message)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into()
        };
        buttons.push(control("–", Message::WindowMinimize));
        buttons.push(control("□", Message::WindowToggleMaximize));
        buttons.push(control("×", Message::WindowControlsClose));
    }

    let header = container(
        row![
            breadcrumb,
            drag,
            row(buttons)
                .spacing(SPF_0_5)
                .align_y(iced::Alignment::Center),
        ]
        .align_y(iced::Alignment::Center),
    )
    .padding([SP_0_5, SP_1])
    .height(Length::Fixed(main_window::HEADER_HEIGHT))
    .width(Length::Fill)
    .style(move |_theme| card_style(theme));

    if state.aux_help {
        column![
            header,
            colored_line(
                state.texts.resolve("gui.main_view.help.hint"),
                false,
                FONT_CAPTION,
                subtle,
            ),
        ]
        .spacing(SPF_1)
        .into()
    } else {
        header.into()
    }
}

/// 辅助主视图正文（T479）：自动化复用既有只读任务快照；插件市场显式未接入。
fn aux_body(state: &State, aux: main_window::AuxView) -> Element<'_, Message> {
    match aux {
        main_window::AuxView::Automations => automation_main_view(state),
        main_window::AuxView::Marketplace => marketplace_main_view(state),
    }
}

/// 自动化主视图：与设置面板同源的只读任务列表（不调度、不 tick、无执行按钮）。
fn automation_main_view(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let refresh = button(rich_line(
        state.texts.resolve("gui.settings.automation.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::AutomationRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));

    let mut body = column![
        rich_line(state.texts.resolve("gui.aux.automations"), false, FONT_LG),
        refresh,
    ]
    .spacing(SPF_1_5);
    if let Some(status) = state.automation_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    match state.automation_tasks.as_deref() {
        Some(rows) if !rows.is_empty() => {
            for row in rows.iter().take(MAX_AUTOMATION_ROWS) {
                let state_label = state.texts.resolve(if row.enabled {
                    "gui.settings.automation.enabled"
                } else {
                    "gui.settings.automation.disabled"
                });
                let interval_ms = row.interval_ms.to_string();
                let interval = state
                    .texts
                    .resolve_fmt("gui.settings.automation.interval", &[("ms", &interval_ms)]);
                let mut line = format!("{} · {} · {}", row.id, state_label, interval);
                if row.idle_only {
                    line.push_str(" · ");
                    line.push_str(state.texts.resolve("gui.settings.automation.idle_only"));
                }
                body = body.push(rich_line(&line, false, FONT_XS));
            }
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.hint"),
                false,
                FONT_CAPTION,
                subtle,
            ));
        }
        Some(_) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.empty"),
                false,
                FONT_CAPTION,
                subtle,
            ))
        }
        None => {
            body = body.push(colored_line(
                state.texts.resolve("gui.marketplace.unavailable"),
                false,
                FONT_CAPTION,
                subtle,
            ))
        }
    }
    scrollable(body)
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}

/// 插件市场主视图：数据源尚未接入，显式说明而不是伪造列表。
fn marketplace_main_view(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    column![
        rich_line(state.texts.resolve("gui.aux.marketplace"), false, FONT_LG),
        colored_line(
            state.texts.resolve("gui.marketplace.unavailable"),
            false,
            FONT_CAPTION,
            subtle,
        ),
    ]
    .spacing(SPF_1_5)
    .into()
}

/// 分享预检与确认面板（T474／FR-844）：先预览材料与降级，再凭令牌导出。
///
/// 取消不生成包；导出路径固定在工作区内，由装配根拒绝越界与覆盖。
fn share_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(colored_line("×", false, FONT_SM, subtle))
        .on_press(Message::ShareCancel)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        row![
            rich_line(state.texts.resolve("gui.share.title"), false, FONT_BASE),
            container(close)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .align_y(iced::Alignment::Center),
    ]
    .spacing(SPF_0_5);

    if let Some(plan) = state.share_plan.as_ref() {
        let events = plan.events.to_string();
        let tasks = plan.tasks.to_string();
        body = body.push(colored_line(
            &state.texts.resolve_fmt(
                "gui.share.materials",
                &[("events", &events), ("tasks", &tasks)],
            ),
            false,
            FONT_XS,
            subtle,
        ));
        if plan.truncated {
            body = body.push(colored_line(
                state.texts.resolve("gui.share.truncated"),
                false,
                FONT_XS,
                subtle,
            ));
        }
        let degraded = plan.degraded.total();
        if degraded > 0 {
            let count = degraded.to_string();
            body = body.push(colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.share.degraded", &[("n", &count)]),
                false,
                FONT_XS,
                subtle,
            ));
        }
        let confirm = button(rich_line(
            state.texts.resolve("gui.share.confirm"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    }
    // 撤销（T474）：已导出包可两段式删除；预检显示将删除字节数，确认才删除。
    if let Some(plan) = state.share_revoke.as_ref() {
        let bytes = plan.bytes.to_string();
        body = body.push(colored_line(
            &state
                .texts
                .resolve_fmt("gui.share.revoke_materials", &[("bytes", &bytes)]),
            false,
            FONT_XS,
            subtle,
        ));
        let confirm = button(rich_line(
            state.texts.resolve("gui.share.revoke_confirm"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    } else if state.share_plan.is_none() && state.share_last_out.is_some() {
        let revoke = button(rich_line(
            state.texts.resolve("gui.share.revoke"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeStart)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(revoke);
    }
    if let Some(status) = state.share_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    container(body)
        .padding(SP_2)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 任务／项目二级顶栏（T465）：项目名 › 当前视图；点项目名返回会话列表。
///
/// 只在选中会话且设置面板关闭时出现（与诊断标签同一条件），不占未选会话时的空间。
fn project_subheader(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let project = button(colored_line(&state.workspace_name, false, FONT_SM, subtle))
        .on_press(Message::BackToProject)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row![
        project,
        colored_line("›", false, FONT_SM, subtle),
        colored_line(
            state.texts.resolve(state.view.title_key()),
            false,
            FONT_SM,
            subtle,
        ),
    ]
    .spacing(SPF_0_5)
    .align_y(iced::Alignment::Center)
    .into()
}

/// 路径展示截断（保留尾部；只影响显示，不改变任何判定）。
fn short_path(path: &str) -> String {
    const MAX_CHARS: usize = 80;
    let count = path.chars().count();
    if count <= MAX_CHARS {
        path.to_string()
    } else {
        let tail: String = path.chars().skip(count - MAX_CHARS).collect();
        format!("…{tail}")
    }
}

fn view(state: &State) -> Element<'_, Message> {
    // ADR-102 功能对齐（whcode 侧栏组织）：顶部「新建会话」主操作 → 「视图」分区 →
    // 「设置」分区。文字是功能名，右侧数字是该功能的数据条数，不再是内部键位。
    let action_theme = state.theme;
    let new_session = button(rich_line(
        state.texts.resolve("gui.sidebar.new_session"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(
        state
            .executor
            .is_some()
            .then_some(Message::OpStart(OpMode::SessionNew)),
    )
    .width(Length::Fill)
    .padding([SP_2, SP_2_5])
    .style(move |_theme, status| control_button_style(action_theme, Emphasis::Primary, status));

    let mut items: Vec<Element<'_, Message>> = vec![new_session.into()];
    // 任务草稿（T442／G2-06）：未持久草稿 pane；首发才创建会话。
    let draft_button = button(rich_line(
        state.texts.resolve("gui.draft.open"),
        false,
        FONT_BASE,
    ))
    .on_press_maybe(state.executor.is_some().then_some(Message::OpenDraft))
    .padding([SP_2, SP_2_5])
    .width(Length::Fill)
    .style(move |_theme, status| control_button_style(action_theme, Emphasis::Secondary, status));
    items.push(draft_button.into());
    if state.draft_active {
        let draft_theme = state.theme;
        let draft_close = button(colored_line(
            "×",
            false,
            FONT_SM,
            control_colors(draft_theme).subtle,
        ))
        .on_press(Message::CloseDraft)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(draft_theme, Emphasis::Ghost, status));
        items.push(
            container(
                row![
                    colored_line(
                        state.texts.resolve("gui.draft.active"),
                        true,
                        FONT_SM,
                        control_colors(state.theme).text,
                    ),
                    container(draft_close)
                        .width(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Right),
                ]
                .align_y(iced::Alignment::Center),
            )
            .padding([SP_1, SP_2])
            .width(Length::Fill)
            .into(),
        );
    }
    // 「会话」分区：真实会话列表（whcode 侧栏任务列表的等价物）。
    items.push(sidebar_section(state, "gui.sidebar.group.sessions"));
    if state.sidebar_sessions.is_empty() {
        let subtle = control_colors(state.theme).subtle;
        items.push(
            container(colored_line(
                state.texts.resolve("gui.sidebar.empty"),
                false,
                FONT_SM,
                subtle,
            ))
            .padding([SP_1, SP_2])
            .width(Length::Fill)
            .into(),
        );
    } else {
        // 分页（T442／G2-06）：每页固定 14 行，页数与数据源上限共同保证渲染有界。
        let pages = state.session_pages();
        let page = state.session_page.min(pages - 1);
        let (start, end) = state.session_page_rows();
        for index in start..end {
            items.push(sidebar_session(state, index));
        }
        if pages > 1 {
            let subtle = control_colors(state.theme).subtle;
            let prev = button(colored_line("‹", false, FONT_SM, subtle))
                .on_press_maybe((page > 0).then_some(Message::SessionPage(-1)))
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| {
                    control_button_style(action_theme, Emphasis::Ghost, status)
                });
            let next = button(colored_line("›", false, FONT_SM, subtle))
                .on_press_maybe((page + 1 < pages).then_some(Message::SessionPage(1)))
                .padding([SP_0_5, SP_1])
                .style(move |_theme, status| {
                    control_button_style(action_theme, Emphasis::Ghost, status)
                });
            items.push(
                container(
                    row![
                        prev,
                        colored_line(&format!("{}/{}", page + 1, pages), false, FONT_XS, subtle),
                        next,
                    ]
                    .spacing(SPF_1)
                    .align_y(iced::Alignment::Center),
                )
                .padding([SP_0_5, SP_2])
                .width(Length::Fill)
                .into(),
            );
        }
    }
    // 归档开关（whcode 的「归档任务」等价物）。
    let archive_theme = state.theme;
    let archive_label = format!(
        "{}: {}",
        state.texts.resolve("gui.session.archived"),
        if state.session_show_archived {
            state.texts.resolve("gui.session.on")
        } else {
            state.texts.resolve("gui.session.off")
        }
    );
    items.push(
        button(rich_line(&archive_label, false, FONT_SM))
            .on_press(Message::SessionArchivedToggled(
                !state.session_show_archived,
            ))
            .width(Length::Fill)
            .padding([5, SP_2])
            .style(move |_theme, status| {
                control_button_style(archive_theme, Emphasis::Ghost, status)
            })
            .into(),
    );
    // 「项目」分区：当前工作区（whcode 侧栏按项目组织任务；本仓库单工作区，故为一行）。
    items.push(sidebar_section(state, "gui.sidebar.group.project"));
    let project_theme = state.theme;
    let project_label = if state.workspace_name.is_empty() {
        "—".to_string()
    } else {
        sidebar_title(&state.workspace_name)
    };
    items.push(
        container(colored_line(
            &project_label,
            false,
            FONT_SM,
            control_colors(project_theme).subtle,
        ))
        .padding([SP_1, SP_2])
        .width(Length::Fill)
        .into(),
    );

    // 主视图入口（T479）：自动化与插件市场不渲染工作区顶栏，用 48px 主视图顶栏。
    items.push(sidebar_section(state, "gui.sidebar.group.views"));
    for aux in [
        main_window::AuxView::Automations,
        main_window::AuxView::Marketplace,
    ] {
        let selected = state.aux_view == Some(aux);
        let aux_theme = state.theme;
        items.push(
            button(rich_line(
                state.texts.resolve(aux.title_key()),
                false,
                FONT_BASE,
            ))
            .on_press(Message::OpenAux(aux))
            .width(Length::Fill)
            .padding([7, SP_2])
            .style(move |_theme, status| sidebar_style(aux_theme, selected, status))
            .into(),
        );
    }

    items.push(sidebar_section(state, "gui.sidebar.group.settings"));

    let panel_selected = state.panels_open;
    let panel_theme = state.theme;
    items.push(
        button(rich_line(
            state.texts.resolve("settings.panels.open"),
            false,
            FONT_BASE,
        ))
        .on_press(Message::TogglePanels)
        .width(Length::Fill)
        .padding([7, SP_2])
        .style(move |_theme, status| sidebar_style(panel_theme, panel_selected, status))
        .into(),
    );
    // 固定 264（whcode 的默认与最小宽度相同，不随窗口收窄）。
    let sidebar_theme = state.theme;
    let sidebar_width = f32::from(whcode_domain::theme_tokens::spec::SIDEBAR_WIDTH);
    let sidebar = container(column![
        container(rich_line("WHCode", false, FONT_BASE)).padding([SP_1, SP_1_5]),
        column(items).spacing(SPF_0_5),
    ])
    .padding(SP_2)
    .width(Length::Fixed(sidebar_width))
    .height(Length::Fill)
    .style(move |_theme| sidebar_panel_style(sidebar_theme));

    let body: Element<'_, Message> = if state.panels_open {
        panels_panel(state)
    } else if let Some(aux) = state.aux_view {
        // T479：辅助主视图（自动化／插件市场）不渲染工作区顶栏与诊断标签。
        aux_body(state, aux)
    } else {
        match state.view {
            ViewId::Chat => chat_workspace(state),
            // 台账视图（FR-787／FR-794）：四节统一文本行，只读。
            ViewId::Ledger => read_body(state, false),
            ViewId::Sessions if state.op_mode.is_some() => {
                column![op_panel(state), read_body(state, false)]
                    .spacing(SPF_2)
                    .into()
            }
            ViewId::Sessions => column![
                op_buttons(state),
                session_controls(state),
                content_search_panel(state),
                session_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Tasks => column![
                task_buttons(state),
                task_body(state),
                checkpoint_panel(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Diff => diff_body(state),
            // ADR-091／FR-799：Events 支持选中详情；Spec 支持门禁摘要。
            ViewId::Events if state.op_mode.is_some() => column![
                op_panel(state),
                events_controls(state),
                read_detail_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Events => column![events_controls(state), read_detail_body(state)]
                .spacing(SPF_2)
                .into(),
            // ADR-092／FR-800：Spec 视图接入阶段推进与强制放行写面。
            ViewId::Spec if state.op_mode.is_some() => column![
                op_panel(state),
                spec_controls(state),
                read_detail_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Spec => column![spec_controls(state), read_detail_body(state)]
                .spacing(SPF_2)
                .into(),
            // ADR-092／FR-800 批 2：运行时视图接入清单、状态与写面按钮。
            ViewId::Runtime if state.op_mode.is_some() => column![
                op_panel(state),
                runtime_controls(state),
                runtime_body(state)
            ]
            .spacing(SPF_2)
            .into(),
            ViewId::Runtime => column![runtime_controls(state), runtime_body(state)]
                .spacing(SPF_2)
                .into(),
            _ => read_body(state, false),
        }
    };

    // 顶栏（whcode 形制）：左侧当前会话标题（无会话则「开始新对话」），右侧少量动作；
    // 不再有视图标签行与 KPI 条——主区只讲当前对话这一件事。
    let main_theme = state.theme;
    let subtle = control_colors(main_theme).subtle;
    let title_text = state.current_session_title();
    let meta_text = state.current_session_meta();
    let mut title_col = column![rich_line(&title_text, false, FONT_XL)].spacing(SPF_0_5);
    if !meta_text.is_empty() {
        title_col = title_col.push(colored_line(&meta_text, false, FONT_CAPTION, subtle));
    }

    let mut actions: Vec<Element<'_, Message>> = Vec::new();
    // 选中会话后的行级动作（whcode 任务行的重命名／归档／删除菜单，这里放在顶栏，
    // 因为 iced 没有右键菜单；动作与 whcode 同名同义）。
    if state.selected.is_some() && !state.panels_open {
        let quick = |key: &'static str, message: Message| -> Element<'_, Message> {
            button(rich_line(state.texts.resolve(key), false, FONT_SM))
                .on_press(message)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(main_theme, Emphasis::Ghost, status)
                })
                .into()
        };
        actions.push(quick(
            "gui.op.rename",
            Message::OpStart(OpMode::SessionRename),
        ));
        // 置顶／取消置顶（T442）：组织态写入经命令门面与审计。
        actions.push(quick(
            if state.selected_pinned() {
                "gui.op.unpin"
            } else {
                "gui.op.pin"
            },
            Message::TogglePin,
        ));
        // 未读标记（T442）：未读 > 0 时按钮推进游标，已读时回到未读（可撤销）。
        actions.push(quick(
            if state.selected_unread() > 0 {
                "gui.op.mark_read"
            } else {
                "gui.op.mark_unread"
            },
            Message::ToggleRead,
        ));
        actions.push(quick("gui.side.toggle", Message::ToggleSidePane));
        actions.push(quick(
            "gui.op.archive",
            Message::OpStart(OpMode::SessionArchive { archived: true }),
        ));
        actions.push(quick(
            "gui.op.delete",
            Message::OpStart(OpMode::SessionDelete),
        ));
    }
    if state.view != ViewId::Chat {
        // 进入诊断视图后必须能一键回到对话（否则用户会卡在诊断页）。
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.chat.back"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::SelectView(ViewId::Chat))
            .padding([5, SP_2_5])
            .style(move |_theme, status| {
                control_button_style(main_theme, Emphasis::Secondary, status)
            })
            .into(),
        );
    }
    // T474／FR-844：分享入口只在选中会话时出现；预检→确认两段式。
    if state.selected.is_some() && !state.panels_open {
        actions.push(
            button(rich_line(
                state.texts.resolve("gui.share.title"),
                false,
                FONT_CAPTION,
            ))
            .on_press(Message::SharePlanStart)
            .padding([5, SP_2_5])
            .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
            .into(),
        );
    }
    // T479：侧栏收起／展开（收起后主区占满，主视图顶栏左侧让出安全区）。
    actions.push(
        button(rich_line(
            state.texts.resolve(if state.sidebar_collapsed {
                "gui.sidebar.expand"
            } else {
                "gui.sidebar.collapse"
            }),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::SidebarToggle)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
        .into(),
    );
    // 顶栏右侧常驻「设置」入口（whcode 也在顶栏给设置）。
    actions.push(
        button(rich_line(
            state.texts.resolve("gui.sidebar.group.settings"),
            false,
            FONT_CAPTION,
        ))
        .on_press(Message::TogglePanels)
        .padding([5, SP_2_5])
        .style(move |_theme, status| control_button_style(main_theme, Emphasis::Ghost, status))
        .into(),
    );
    let header = row(mirrored_order(
        is_rtl_locale(&state.texts.locale),
        std::iter::once(title_col.width(Length::Fill).into())
            .chain(actions)
            .collect(),
    ))
    .spacing(SPF_2)
    .align_y(iced::Alignment::Center);

    let body = match session_tabs(state) {
        // T465 二级顶栏：项目 › 当前视图，位于诊断标签之上。
        Some(tabs) => column![project_subheader(state), tabs, body]
            .spacing(SPF_2_5)
            .into(),
        None => body,
    };
    // T479：两个辅助主视图用 48px 主视图顶栏替代工作区顶栏与常规标题行。
    let top: Element<'_, Message> = match state.aux_view {
        Some(aux) => main_view_header(state, aux),
        None => column![workspace_bar(state), header].spacing(SPF_3).into(),
    };
    let mut card_body = column![top];
    if state.git_open {
        card_body = card_body.push(git_panel(state));
    }
    if state.share_plan.is_some()
        || state.share_status.is_some()
        || state.share_revoke.is_some()
        || state.share_last_out.is_some()
    {
        card_body = card_body.push(share_panel(state));
    }
    card_body = card_body.push(hairline(main_theme)).push(body);
    let card = container(card_body.spacing(SPF_3).height(Length::Fill))
        .padding(SP_4)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| card_style(main_theme));

    let main = column![
        card,
        hairline(main_theme),
        colored_line(state.footer().as_str(), false, FONT_SM, subtle),
    ]
    .spacing(SPF_1_5)
    .width(Length::Fill)
    .height(Length::Fill);

    // side pane（T443）：展开时贴在主面板一侧；RTL 时整体镜像到左侧。
    let rtl_shell = is_rtl_locale(&state.texts.locale);
    let main: Element<'_, Message> = if state.side_pane_open {
        if rtl_shell {
            row![side_pane(state), main].spacing(SPF_2).into()
        } else {
            row![main, side_pane(state)].spacing(SPF_2).into()
        }
    } else {
        main.into()
    };
    // 外壳行序镜像（FR-766／T279）：RTL 时导航栏在右、主面板在左。
    // T479：侧栏收起时只渲染主区（不预留 264px 占位）。
    let shell = if state.sidebar_collapsed {
        row![main]
    } else if rtl_shell {
        row![main, sidebar].spacing(SPF_2)
    } else {
        row![sidebar, main].spacing(SPF_2)
    };
    let base: Element<'_, Message> = container(shell)
        .padding(SP_2)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    // 命令面板（T444）：覆盖在整壳之上；关闭时零开销（不构造覆盖层）。
    if state.palette.open {
        stack(vec![base, palette_overlay(state)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        base
    }
}

/// 子代理状态词条键（稳定码 → 文本层）。
fn subagent_state_key(state: SubagentState) -> &'static str {
    match state {
        SubagentState::Running => "settings.panels.state.running",
        SubagentState::Ok => "settings.panels.state.ok",
        SubagentState::Failed => "settings.panels.state.failed",
    }
}

/// MCP 状态词条键（配置态与观测态分开：Ok 表示最近一次调用成功）。
fn mcp_state_key(status: McpStatus) -> &'static str {
    match status {
        McpStatus::Configured => "settings.panels.mcp.configured",
        McpStatus::Ok => "settings.panels.mcp.observed_ok",
        McpStatus::Disabled => "settings.panels.mcp.disabled",
        McpStatus::Running => "settings.panels.state.running",
        McpStatus::Failed => "settings.panels.state.failed",
    }
}

/// 高级面板（T258／FR-749／750／751）：四段只读信息 + 规则撤销。
///
/// 帧路径只消费 [`PanelsSnapshot`]（准备阶段生成）；不查询、不序列化、不 spawn。
fn panels_panel(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let empty = || {
        rich_line(
            state.texts.resolve("settings.panels.empty"),
            false,
            FONT_CAPTION,
        )
    };
    let heading = |key: &'static str| rich_line(state.texts.resolve(key), false, FONT_LG);
    let mut body = column![].spacing(SPF_1_5);

    body = body.push(
        button(rich_line(
            state.texts.resolve("settings.panels.refresh"),
            false,
            FONT_CAPTION,
        ))
        .padding([SP_0_5, SP_2])
        .on_press(Message::RefreshPanels),
    );
    if let Some(status) = state.panel_status.as_deref() {
        body = body.push(rich_line(status, false, FONT_CAPTION));
    }

    // 外观（T445／FR-816）：六套主题直接可选，改动立即持久化；恢复默认可撤销。
    body = body.push(heading("gui.settings.appearance"));
    let mut themes: Vec<Element<'_, Message>> = Vec::new();
    let theme = state.theme;
    for candidate in [
        GuiTheme::WhcodeNight,
        GuiTheme::WhcodeDay,
        GuiTheme::AmoledNight,
        GuiTheme::TerminalGreen,
        GuiTheme::EinkDay,
        GuiTheme::EinkNight,
    ] {
        let selected = candidate == state.theme;
        themes.push(
            button(rich_line(candidate.name(), false, FONT_XS))
                .on_press(Message::ThemeSet(candidate))
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(
                        theme,
                        if selected {
                            Emphasis::Secondary
                        } else {
                            Emphasis::Ghost
                        },
                        status,
                    )
                })
                .into(),
        );
    }
    themes.push(
        button(rich_line(
            state.texts.resolve("gui.settings.reset"),
            false,
            FONT_XS,
        ))
        .on_press(Message::SettingsReset)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into(),
    );
    body = body.push(row(themes).spacing(SPF_1).wrap());
    if let Some(status) = state.settings_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }

    // 字号（T445／FR-816）：减／增按钮（步长 10，夹在 80..=160）与恢复默认，改动经
    // 与主题相同的保存路径落盘。当前为「部分应用」：百分比即时作用到本段预览行，
    // 全局字体缩放需改造全部字号常量，另行推进（注释与报告如实标注，不伪造）。
    body = body.push(heading("gui.settings.font_scale.title"));
    let scale = state.font_scale;
    let font_scale_control = |label: &str, message: Message, emphasis: Emphasis| {
        button(rich_line(label, false, FONT_XS))
            .on_press(message)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, emphasis, status))
    };
    let decrease = font_scale_control(
        state.texts.resolve("gui.settings.font_scale.decrease"),
        Message::FontScaleDecrease,
        Emphasis::Ghost,
    );
    let increase = font_scale_control(
        state.texts.resolve("gui.settings.font_scale.increase"),
        Message::FontScaleIncrease,
        Emphasis::Ghost,
    );
    let reset = font_scale_control(
        state.texts.resolve("gui.settings.font_scale.reset"),
        Message::FontScaleReset,
        Emphasis::Ghost,
    );
    let percent = state.texts.resolve_fmt(
        "gui.settings.font_scale.value",
        &[("percent", &scale.to_string())],
    );
    let preview = colored_line(
        &percent,
        false,
        scaled_font(FONT_SM, scale),
        control_colors(state.theme).text,
    );
    let controls: Vec<Element<'_, Message>> =
        vec![decrease.into(), increase.into(), reset.into(), preview];
    body = body.push(
        row(controls)
            .spacing(SPF_1)
            .align_y(iced::Alignment::Center),
    );

    // 供应商（T445）：目录摘要只读展示；刷新经既有 LLM 目录命令。
    body = body.push(heading("gui.settings.providers"));
    let refresh_models = button(rich_line(
        state.texts.resolve("gui.settings.models_refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::ShowModels)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    body = body.push(refresh_models);
    match state.model_status.as_deref() {
        Some(status) => body = body.push(rich_line(status, false, FONT_SM)),
        None => body = body.push(empty()),
    }

    // 字体（T445）：内置字体安装状态；只读查询，不触发安装。
    body = body.push(heading("gui.settings.fonts"));
    let refresh_fonts = button(rich_line(
        state.texts.resolve("gui.settings.fonts_refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::FontsRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    body = body.push(refresh_fonts);
    if let Some(status) = state.fonts_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }
    match state.fonts.as_deref() {
        Some(rows) if !rows.is_empty() => {
            let complete = rows.iter().filter(|row| row.complete).count();
            body = body.push(rich_line(
                &state.texts.resolve_fmt(
                    "gui.settings.fonts_summary",
                    &[
                        ("complete", &complete.to_string()),
                        ("total", &rows.len().to_string()),
                    ],
                ),
                false,
                FONT_SM,
            ));
            for row in rows.iter().take(8) {
                let state_label = if row.complete {
                    state.texts.resolve("gui.settings.font_ok")
                } else {
                    state.texts.resolve("gui.settings.font_missing")
                };
                body = body.push(rich_line(
                    &format!("{} · {}", row.family, state_label),
                    false,
                    FONT_XS,
                ));
            }
        }
        Some(_) | None => body = body.push(empty()),
    }

    // Hook（T445／FR-816；“插件／Hook 设置面”登记缺口；T449／FR-820 信任审批）。只读列出
    // 工作区 Hook 与信任态；每行给“信任/撤销”按钮，经由 `HooksSource` 写路径持久化并审计，
    // 不执行 Hook、不注入正文。
    body = body.push(heading("gui.settings.hooks.title"));
    let refresh_hooks = button(rich_line(
        state.texts.resolve("gui.settings.hooks.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::HooksRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    body = body.push(refresh_hooks);
    if let Some(status) = state.hooks_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }
    match state.hooks.as_deref() {
        Some(rows) if !rows.is_empty() => {
            for row in rows.iter().take(MAX_HOOK_ROWS) {
                let trust = if row.trusted {
                    state.texts.resolve("gui.settings.hooks.trusted")
                } else {
                    state.texts.resolve("gui.settings.hooks.pending")
                };
                // 已信任给“撤销”，待审批给“信任”；变更经 HooksSource 写路径，不在本地伪造。
                let (action_label, action_msg) = if row.trusted {
                    (
                        state.texts.resolve("gui.settings.hooks.revoke"),
                        Message::HookRevoke(row.id.clone()),
                    )
                } else {
                    (
                        state.texts.resolve("gui.settings.hooks.trust"),
                        Message::HookTrust(row.id.clone()),
                    )
                };
                let action = button(rich_line(action_label, false, FONT_XS))
                    .on_press(action_msg)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    });
                body = body.push(
                    row![
                        rich_line(
                            &format!("{} · {} · {}", row.id, row.event, trust),
                            false,
                            FONT_XS,
                        ),
                        action,
                    ]
                    .spacing(SPF_1)
                    .align_y(iced::Alignment::Center),
                );
                if row.script_unbound {
                    body = body.push(colored_line(
                        state.texts.resolve("gui.settings.hooks.script_unbound"),
                        false,
                        FONT_CAPTION,
                        control_colors(state.theme).subtle,
                    ));
                }
            }
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.hooks.hint"),
                false,
                FONT_CAPTION,
                control_colors(state.theme).subtle,
            ));
        }
        Some(_) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.hooks.empty"),
                false,
                FONT_CAPTION,
                control_colors(state.theme).subtle,
            ))
        }
        None => body = body.push(empty()),
    }

    // 自动化任务（T450／FR-821）：只读列出工作区定时任务，与 CUI `automation list`／
    // Web `GET /api/automation` 同口径。不调度、不 tick、不提供执行按钮，行内不含提示正文。
    body = body.push(heading("gui.settings.automation.title"));
    let refresh_automation = button(rich_line(
        state.texts.resolve("gui.settings.automation.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::AutomationRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    body = body.push(refresh_automation);
    if let Some(status) = state.automation_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }
    match state.automation_tasks.as_deref() {
        Some(rows) if !rows.is_empty() => {
            for row in rows.iter().take(MAX_AUTOMATION_ROWS) {
                let state_label = state.texts.resolve(if row.enabled {
                    "gui.settings.automation.enabled"
                } else {
                    "gui.settings.automation.disabled"
                });
                let interval_ms = row.interval_ms.to_string();
                let interval = state
                    .texts
                    .resolve_fmt("gui.settings.automation.interval", &[("ms", &interval_ms)]);
                let max_retries = row.max_retries.to_string();
                let retries = state.texts.resolve_fmt(
                    "gui.settings.automation.retries",
                    &[("count", &max_retries)],
                );
                let prompt = state.texts.resolve(if row.has_prompt {
                    "gui.settings.automation.has_prompt"
                } else {
                    "gui.settings.automation.no_prompt"
                });
                let mut line = format!("{} · {} · {}", row.id, state_label, interval);
                if row.idle_only {
                    line.push_str(" · ");
                    line.push_str(state.texts.resolve("gui.settings.automation.idle_only"));
                }
                line.push_str(" · ");
                line.push_str(&retries);
                line.push_str(" · ");
                line.push_str(prompt);
                body = body.push(rich_line(&line, false, FONT_XS));
            }
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.hint"),
                false,
                FONT_CAPTION,
                control_colors(state.theme).subtle,
            ));
        }
        Some(_) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.empty"),
                false,
                FONT_CAPTION,
                control_colors(state.theme).subtle,
            ))
        }
        None => body = body.push(empty()),
    }

    // 子代理模型覆盖（T470／FR-840）：用户级配置目录（工作区之外），只读三态；重置写回默认。
    body = body.push(heading("gui.settings.subagent.title"));
    let refresh_subagent = button(rich_line(
        state.texts.resolve("gui.settings.subagent.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::SubagentRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let reset_subagent = button(rich_line(
        state.texts.resolve("gui.settings.subagent.reset"),
        false,
        FONT_XS,
    ))
    .on_press_maybe(
        state
            .subagent_source
            .is_some()
            .then_some(Message::SubagentReset),
    )
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    body = body.push(row![refresh_subagent, reset_subagent].spacing(SPF_1));
    if let Some(status) = state.subagent_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }
    match state.subagent_rows.as_deref() {
        Some(rows) if !rows.is_empty() => {
            for row in rows
                .iter()
                .take(whcode_app::subagent_model::BUILTIN_AGENTS.len())
            {
                let mut line = format!("{} · ", row.agent);
                match &row.state {
                    SubagentModelState::Default => {
                        line.push_str(state.texts.resolve("gui.settings.subagent.state_default"));
                    }
                    SubagentModelState::InheritParent => {
                        line.push_str(state.texts.resolve("gui.settings.subagent.state_inherit"));
                    }
                    SubagentModelState::Explicit {
                        provider,
                        model,
                        thought,
                    } => {
                        line.push_str(state.texts.resolve("gui.settings.subagent.state_explicit"));
                        line.push_str(&format!(" {provider}/{model}"));
                        if let Some(thought) = thought.as_deref() {
                            line.push_str(&format!(" @{thought}"));
                        }
                    }
                }
                body = body.push(rich_line(&line, false, FONT_XS));
                let actionable = state.subagent_source.is_some();
                let set_default = button(rich_line(
                    state.texts.resolve("gui.settings.subagent.act_default"),
                    false,
                    FONT_XS,
                ))
                .on_press_maybe(
                    actionable.then_some(Message::SubagentSetDefault(row.agent.clone())),
                )
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
                let set_inherit = button(rich_line(
                    state.texts.resolve("gui.settings.subagent.act_inherit"),
                    false,
                    FONT_XS,
                ))
                .on_press_maybe(
                    actionable.then_some(Message::SubagentSetInherit(row.agent.clone())),
                )
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
                let set_explicit = button(rich_line(
                    state.texts.resolve("gui.settings.subagent.act_explicit"),
                    false,
                    FONT_XS,
                ))
                .on_press_maybe(actionable.then_some(Message::SubagentFormOpen(row.agent.clone())))
                .padding([SP_1, SP_2])
                .style(move |_theme, status| {
                    control_button_style(theme, Emphasis::Secondary, status)
                });
                body = body.push(row![set_default, set_inherit, set_explicit].spacing(SPF_1));
            }
        }
        Some(_) => body = body.push(empty()),
        None => body = body.push(empty()),
    }

    // 指定模型表单（T470）：provider／model／thought 三输入＋保存／取消。
    if let Some(form) = state.subagent_form.as_ref() {
        body = body.push(rich_line(
            state.texts.resolve("gui.settings.subagent.form_title"),
            false,
            FONT_XS,
        ));
        let provider = text_input(
            state.texts.resolve("gui.settings.subagent.form_provider"),
            form.provider.as_str(),
        )
        .on_input(|value| Message::SubagentFormField(SubagentFormField::Provider, value))
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
        let model = text_input(
            state.texts.resolve("gui.settings.subagent.form_model"),
            form.model.as_str(),
        )
        .on_input(|value| Message::SubagentFormField(SubagentFormField::Model, value))
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
        let thought = text_input(
            state.texts.resolve("gui.settings.subagent.form_thought"),
            form.thought.as_str(),
        )
        .on_input(|value| Message::SubagentFormField(SubagentFormField::Thought, value))
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
        body = body.push(provider);
        body = body.push(model);
        body = body.push(thought);
        let save = button(rich_line(
            state.texts.resolve("gui.settings.subagent.form_save"),
            false,
            FONT_XS,
        ))
        .on_press(Message::SubagentFormSave)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.settings.subagent.form_cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::SubagentFormCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![save, cancel].spacing(SPF_1));
    }

    // 用量锚点（FR-816）：最近一次成功请求的实测校准；无则显“正确的空”。
    // 行内只放数据字段名与数值（不含本地化散文），标题走 i18n。
    body = body.push(heading("settings.panels.usage.title"));
    match state.panels.usage.as_ref() {
        Some(usage) => {
            let ratio = usage
                .chars_per_token
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "-".to_string());
            let line = format!(
                "{}/{} · prompt_tokens {} · completion_tokens {} · prompt_chars {} · chars/token {}",
                usage.provider,
                usage.model,
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.prompt_chars,
                ratio
            );
            body = body.push(rich_line(&line, false, FONT_SM));
        }
        None => body = body.push(empty()),
    }

    // 快捷键清单（FR-815／FR-816）：默认绑定与用户覆盖都可见，冲突同行提示——
    // 设置页是“可发现”的落点，用户不必先记住快捷键才能找到命令。
    body = body.push(heading("settings.panels.shortcuts.title"));
    for (id, shortcut) in &state.bindings.entries {
        if let Some(action) = palette::action(id) {
            body = body.push(rich_line(
                &format!(
                    "{} — {}",
                    action.display_name(&state.texts),
                    shortcut.display()
                ),
                false,
                FONT_SM,
            ));
        }
    }
    if let Some(conflicts) = state.palette_conflicts_text() {
        body = body.push(colored_line(
            &conflicts,
            false,
            FONT_XS,
            control_colors(state.theme).subtle,
        ));
    }

    // 子代理运行（FR-749）：状态 + 产出摘要 + 终止原因/轮数/时长。
    body = body.push(heading("settings.panels.subagents.title"));
    if state.panels.subagents.is_empty() {
        body = body.push(empty());
    } else {
        for run in state.panels.subagents.iter().take(32) {
            let mut line = format!(
                "{} · {}",
                run.exec_id,
                state.texts.resolve(subagent_state_key(run.state))
            );
            if let Some(reason) = run.termination.as_deref() {
                line.push_str(&format!(" · {reason}"));
            }
            if let Some(iterations) = run.iterations {
                line.push_str(" · ");
                line.push_str(&state.texts.resolve_fmt(
                    "settings.panels.subagents.iterations",
                    &[("n", &iterations.to_string())],
                ));
            }
            if let Some(ms) = run.duration_ms {
                line.push_str(&format!(" · {ms} ms"));
            }
            if let Some(code) = run.error_code.as_deref() {
                line.push_str(&format!(" · {code}"));
            }
            body = body.push(rich_line(&line, true, FONT_SM));
            if let Some(summary) = run.output_summary.as_deref() {
                body = body.push(rich_line(summary, false, FONT_SM));
            }
        }
    }

    // 技能库（FR-750）：名称 — 描述；可达性问题逐条列出。
    body = body.push(heading("settings.panels.skills.title"));
    if state.panels.skills.is_empty() {
        body = body.push(empty());
    } else {
        for skill in state.panels.skills.iter().take(32) {
            body = body.push(rich_line(
                &format!("{} — {}", skill.name, skill.description),
                false,
                FONT_CAPTION,
            ));
            body = body.push(rich_line(&skill.path, true, FONT_XS));
            if !skill.issues.is_empty() {
                body = body.push(rich_line(
                    &state.texts.resolve_fmt(
                        "settings.panels.skills.issues",
                        &[("count", &skill.issues.len().to_string())],
                    ),
                    false,
                    FONT_XS,
                ));
            }
        }
    }
    for warning in state.panels.skill_warnings.iter().take(8) {
        body = body.push(rich_line(warning, false, FONT_XS));
    }

    // MCP 服务器（FR-750）：配置态 + 超时/输出上限 + 事件窗口内观测到的工具。
    body = body.push(heading("settings.panels.mcp.title"));
    if let Some(error) = state.panels.mcp_error.as_deref() {
        body = body.push(rich_line(error, false, FONT_SM));
    } else if !state.panels.mcp_configured {
        body = body.push(rich_line(
            state.texts.resolve("settings.panels.mcp.unconfigured"),
            false,
            FONT_CAPTION,
        ));
    } else if state.panels.mcp.is_empty() {
        body = body.push(empty());
    } else {
        for server in state.panels.mcp.iter().take(8) {
            let enabled = if server.enabled { "" } else { " · off" };
            body = body.push(rich_line(
                &format!(
                    "{} · {}{} · {} · {}",
                    server.name,
                    server.transport,
                    enabled,
                    state.texts.resolve(mcp_state_key(server.status)),
                    state.texts.resolve_fmt(
                        "settings.panels.mcp.timeout",
                        &[
                            ("ms", &server.timeout_ms.to_string()),
                            ("bytes", &server.max_output_bytes.to_string()),
                        ],
                    ),
                ),
                true,
                12.0,
            ));
            if !server.tools.is_empty() {
                body = body.push(rich_line(
                    &state.texts.resolve_fmt(
                        "settings.panels.mcp.tools",
                        &[("tools", &server.tools.join(", "))],
                    ),
                    false,
                    FONT_XS,
                ));
            }
        }
    }

    // 审批规则（FR-751／ADR-092 批 3）：tokens 来自本地表；撤销即写 `permission_change` 审计；
    // 写入经 OpMode::ApprovalRuleWrite（工具名|allow|deny，ask 不支持记住）。
    body = body.push(heading("settings.panels.rules.title"));
    body = body.push(
        button(rich_line(
            state.texts.resolve("settings.approvals.save"),
            false,
            FONT_SM,
        ))
        .on_press(Message::OpStart(OpMode::ApprovalRuleWrite))
        .padding([SP_0_5, SP_1_5]),
    );
    if let Some(error) = state.panels.error.as_deref()
        && state.panels.rules.is_empty()
    {
        body = body.push(rich_line(error, false, FONT_SM));
    } else if state.panels.rules.is_empty() {
        body = body.push(rich_line(
            state.texts.resolve("settings.approvals.empty"),
            false,
            FONT_CAPTION,
        ));
    } else {
        for rule in &state.panels.rules {
            let label = format!("{} · {}", rule.tool, rule.rule.as_str());
            let revoke_theme = state.theme;
            let revoke = button(rich_line(
                state.texts.resolve("settings.approvals.revoke"),
                false,
                FONT_SM,
            ))
            .padding([SP_1, SP_2])
            .on_press(Message::RevokeRule(rule.tool.clone()))
            .style(move |_theme, status| {
                control_button_style(revoke_theme, Emphasis::Ghost, status)
            });
            body = body.push(
                row(mirrored_order(
                    rtl,
                    vec![rich_line(label.as_str(), true, FONT_CAPTION), revoke.into()],
                ))
                .spacing(SPF_2),
            );
        }
    }

    // 证书库（ADR-092／FR-800 批 3，ADR-040 决策 4 修订）：按需读状态（不含私钥），
    // 写操作经门面，私钥上传不在 GUI 提供（避免凭据进入输入控件）。
    body = body.push(heading("settings.panels.cert.title"));
    match state.tls_status.as_ref() {
        None => body = body.push(rich_line(state.texts.resolve("tui.empty"), false, FONT_SM)),
        Some(tls) => {
            let summary = format!(
                "{} / {} · cert={} key={} · restart={}",
                tls.outbound.mode.as_str(),
                tls.inbound.mode.as_str(),
                tls.inbound.cert_present,
                tls.inbound.key_present,
                tls.restart_required
            );
            body = body.push(rich_line(summary.as_str(), false, FONT_SM));
        }
    }
    for (label, action) in [
        ("settings.panels.cert.modes", CertWriteUiAction::SetModes),
        (
            "settings.panels.cert.ca.write",
            CertWriteUiAction::WriteExtraCa,
        ),
        (
            "settings.panels.cert.ca.reset",
            CertWriteUiAction::ResetBuiltinCa,
        ),
        (
            "settings.panels.cert.regenerate",
            CertWriteUiAction::RegenerateServer,
        ),
    ] {
        body = body.push(
            button(rich_line(state.texts.resolve(label), false, FONT_SM))
                .on_press(Message::OpStart(OpMode::CertWrite(action)))
                .padding([SP_0_5, SP_1_5]),
        );
    }

    scrollable(body)
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-102 校准守卫：GUI 间距必须落在 `spec::SPACE_SCALE`，或为登记在案的亚网格微调。
    ///
    /// 1／3／5／7 是图标基线对齐与 1px 描边补偿的亚像素微调（spec 注释已登记），
    /// 其余取值一律须走 `SP_*` 常量——否则改 spec 不会生效，重演字号那类漂移。
    #[test]
    fn spacing_uses_spec_scale_or_registered_micro_adjustments() {
        use whcode_domain::theme_tokens::spec;
        assert_eq!(
            spec::SPACE_SCALE,
            &[2, 4, 6, 8, 10, 12, 16, 24],
            "间距档位变更须同步本守卫与 CSS 的 --space-* 变量"
        );
        const MICRO: [u16; 4] = [1, 3, 5, 7];
        let source = include_str!("lib.rs");
        for (index, line) in source.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") || trimmed.starts_with("///") {
                continue;
            }
            for call in [".padding(", ".spacing("] {
                let Some(start) = line.find(call) else {
                    continue;
                };
                let rest = &line[start + call.len()..];
                let Some(end) = rest.find(')') else { continue };
                for arg in rest[..end].split(',') {
                    let arg = arg.trim().trim_start_matches('[').trim_end_matches(']');
                    // 常量引用（SP_x／SPF_x）里的数字不是字面量，跳过。
                    if arg.starts_with("SP_") || arg.starts_with("SPF_") {
                        continue;
                    }
                    let Ok(value) = arg.parse::<u16>() else {
                        continue;
                    };
                    assert!(
                        spec::SPACE_SCALE.contains(&value) || MICRO.contains(&value),
                        "第 {} 行间距 {value} 不在 SPACE_SCALE 或微调白名单：{line}",
                        index + 1
                    );
                }
            }
        }
    }

    /// ADR-102 校准守卫：GUI 字号必须全部来自 spec 七级别名常量，不得回潮为字面量。
    ///
    /// 校准前散落 11／15／20 三个不在七级内的值，且 62 处为硬编码——改 spec 不生效。
    /// 本测试在编译期常量上做**值域断言**，并静态扫描源码禁止字号字面量（含游离值）。
    #[test]
    fn font_sizes_come_only_from_spec_scale() {
        use whcode_domain::theme_tokens::spec;
        let scale = [
            f32::from(spec::UI_FONT_2XS),
            f32::from(spec::UI_FONT_XS),
            f32::from(spec::UI_FONT_SM),
            f32::from(spec::UI_FONT_CAPTION),
            f32::from(spec::UI_FONT_BASE),
            f32::from(spec::UI_FONT_LG),
            f32::from(spec::UI_FONT_XL),
        ];
        for value in [FONT_XS, FONT_SM, FONT_CAPTION, FONT_BASE, FONT_LG, FONT_XL] {
            assert!(
                scale.contains(&value),
                "GUI 字号 {value} 不在 spec 七级内：{scale:?}"
            );
        }
        // 静态扫描：rich_line／colored_line 的字号位与 text_size 不得出现小数字面量。
        let source = include_str!("lib.rs");
        for (index, line) in source.lines().enumerate() {
            if line.trim_start().starts_with("//") || line.contains("assert") {
                continue;
            }
            let suspicious = (line.contains("rich_line(") || line.contains("colored_line("))
                && line
                    .split(',')
                    .any(|part| part.trim().trim_end_matches(')').parse::<f32>().is_ok());
            assert!(
                !suspicious,
                "第 {} 行出现字号字面量，须改用 FONT_* 常量：{line}",
                index + 1
            );
        }
        // 跨行形态：字号单独成行（rich_line 后换行、再写 false、再写字号、再闭合），
        // 按行扫描会漏——向上回看 6 行是否处于 rich_line／colored_line 调用中。
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let token = line.trim().trim_end_matches(',');
            if token.parse::<f32>().is_err() {
                continue;
            }
            let context = lines[index.saturating_sub(6)..index].join(" ");
            assert!(
                !(context.contains("rich_line(") || context.contains("colored_line(")),
                "第 {} 行出现跨行字号字面量 {token}，须改用 FONT_* 常量",
                index + 1
            );
        }
    }

    /// RTL 行序镜像（FR-766／T279）：LTR 保持登记序；RTL 反转；空行序恒空。
    #[test]
    fn mirrored_order_reverses_children_only_in_rtl() {
        assert_eq!(mirrored_order(false, vec![1, 2, 3]), vec![1, 2, 3]);
        assert_eq!(mirrored_order(true, vec![1, 2, 3]), vec![3, 2, 1]);
        assert_eq!(mirrored_order(false, Vec::<u8>::new()), Vec::<u8>::new());
        assert_eq!(mirrored_order(true, Vec::<u8>::new()), Vec::<u8>::new());
        assert_eq!(mirrored_order(true, vec!["唯一"]), vec!["唯一"]);
    }

    /// 方向判定随会话语言（FR-766／ADR-062）：阿拉伯语／乌尔都语开镜像，其余保持。
    #[test]
    fn gui_direction_follows_locale() {
        assert!(is_rtl_locale("ar"));
        assert!(is_rtl_locale("ur-PK"));
        assert!(!is_rtl_locale("zh-CN"));
        assert!(!is_rtl_locale("en"));
    }

    #[test]
    fn theme_names_round_trip_and_unknown_is_rejected() {
        for theme in [
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
            GuiTheme::AmoledNight,
            GuiTheme::TerminalGreen,
            GuiTheme::WhcodeDay,
            GuiTheme::WhcodeNight,
        ] {
            assert_eq!(GuiTheme::parse(theme.name()), Some(theme));
        }
        assert_eq!(GuiTheme::parse("solarized"), None);
    }

    #[test]
    fn theme_colors_are_exact() {
        assert_eq!(GuiTheme::EinkDay.colors(), (Color::WHITE, Color::BLACK));
        assert_eq!(GuiTheme::EinkNight.colors(), (Color::BLACK, Color::WHITE));
        let (background, foreground) = GuiTheme::AmoledNight.colors();
        assert_eq!(background, Color::BLACK);
        assert!((foreground.r - 0.902).abs() < f32::EPSILON);
        assert_eq!(foreground.r, foreground.g);
        assert_eq!(foreground.g, foreground.b);
        // terminal-green：OLED 兼容纯黑底 + 荧光绿字（#00FF00，绿通道满幅）。
        let (background, foreground) = GuiTheme::TerminalGreen.colors();
        assert_eq!(background, Color::BLACK);
        assert_eq!(foreground.r, 0.0);
        assert!((foreground.g - 1.0).abs() < f32::EPSILON);
        assert_eq!(foreground.b, 0.0);
        // whcode 系：从 theme_tokens 冻结值解析（FR-739/740，2026-11-06 用户批准）。
        let (background, foreground) = GuiTheme::WhcodeDay.colors();
        assert_eq!(background, Color::from_rgb8(0xf8, 0xf8, 0xf8));
        assert_eq!(foreground, Color::from_rgb8(0x26, 0x26, 0x26));
        let (background, foreground) = GuiTheme::WhcodeNight.colors();
        assert_eq!(background, Color::from_rgb8(0x16, 0x16, 0x16));
        assert_eq!(foreground, Color::from_rgb8(0xd4, 0xd4, 0xd4));
    }

    #[test]
    fn theme_cycle_returns_to_start_after_six_steps() {
        let mut theme = GuiTheme::EinkDay;
        let mut seen = Vec::new();
        for _ in 0..6 {
            theme = theme.next();
            seen.push(theme.name());
        }
        assert_eq!(
            seen,
            [
                "eink-night",
                "amoled-night",
                "terminal-green",
                "whcode-day",
                "whcode-night",
                "eink-day"
            ]
        );
        assert_eq!(theme, GuiTheme::EinkDay);
    }

    /// 默认主题为 whcode-night（2026-11-06 用户批准切换，ADR-057/FR-739）。
    #[test]
    fn default_theme_is_whcode_night() {
        assert_eq!(GuiTheme::default(), GuiTheme::WhcodeNight);
        let (background, _foreground) = GuiTheme::default().colors();
        assert_eq!(background, Color::from_rgb8(0x16, 0x16, 0x16));
    }

    #[test]
    fn scrollbar_uses_only_theme_colors() {
        for theme in [
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
            GuiTheme::AmoledNight,
        ] {
            let (background, foreground) = theme.colors();
            let style = theme.scrollbar();
            let rail = style.vertical_rail;
            assert_eq!(rail.background, Some(Background::Color(background)));
            assert_eq!(rail.scroller.background, Background::Color(foreground));
        }
    }

    #[test]
    fn runs_split_latin_and_cjk() {
        assert_eq!(
            split_runs("会话 Sessions 1/6 核对"),
            vec![(true, "会话"), (false, " Sessions 1/6 "), (true, "核对")]
        );
        assert!(split_runs("").is_empty());
        assert_eq!(split_runs("sessions"), vec![(false, "sessions")]);
        assert_eq!(split_runs("会话"), vec![(true, "会话")]);
    }

    #[test]
    fn font_selection_covers_four_categories() {
        assert_eq!(font_for(false, false), Font::with_name("Inter"));
        assert_eq!(font_for(true, false), Font::with_name("Noto Sans CJK SC"));
        assert_eq!(font_for(false, true), Font::with_name("JetBrains Mono"));
        assert_eq!(font_for(true, true), Font::with_name("Sarasa Mono SC"));
    }

    #[test]
    fn cjk_ranges_cover_punctuation_and_fullwidth() {
        assert!(is_cjk('会'));
        assert!(is_cjk('，'));
        assert!(is_cjk('（'));
        assert!(!is_cjk('S'));
        // 通用标点（U+2014）由 Inter/Noto 的拉丁子集覆盖，不按 CJK 切段。
        assert!(!is_cjk('—'));
    }

    /// 单会话测试源（ADR-102 后默认进入对话）：选中会话必须来自真实快照路径，
    /// 手工塞 `session_ids` 会被 `prepare()` 按数据源覆盖——测试也走同一路径。
    struct SingleSessionSource;

    impl ViewSource for SingleSessionSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            let mut snapshot = ViewSnapshot::empty(view);
            if view == ViewId::Sessions {
                snapshot.sessions = vec![ViewSessionRow {
                    id: "S-1".to_string(),
                    title: "测试会话".to_string(),
                    stage: "specify".to_string(),
                    status: "active".to_string(),
                    archived: false,
                    created_at_ms: 1,
                    last_active_at_ms: 1,
                    pinned: false,
                    unread: 0,
                    tasks_total: 0,
                    tasks_active: 0,
                }];
            }
            snapshot
        }
    }

    /// ADR-102：添加模型表单链路——打开、填字段、保存关闭并给出保存位置。
    #[test]
    fn model_form_opens_fills_and_saves() {
        struct StubEditor;
        impl ModelEditor for StubEditor {
            fn add(&self, draft: &ModelDraft) -> Result<String, WhError> {
                Ok(format!("/tmp/{}", draft.name))
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.model_editor = Some(Rc::new(StubEditor));
        assert!(state.model_editor.is_some());
        let _ = update(&mut state, Message::OpenModelForm);
        assert!(state.model_form.is_some(), "点击后表单必须打开");
        let _ = update(
            &mut state,
            Message::ModelFieldChanged(ModelField::Name, "m1".into()),
        );
        let _ = update(
            &mut state,
            Message::ModelFieldChanged(ModelField::BaseUrl, "https://x".into()),
        );
        let _ = update(
            &mut state,
            Message::ModelFieldChanged(ModelField::Model, "gpt".into()),
        );
        let _ = update(
            &mut state,
            Message::ModelFieldChanged(ModelField::Credential, "KEY".into()),
        );
        let _ = update(&mut state, Message::SaveModel);
        assert!(state.model_form.is_none(), "保存成功后表单关闭");
        assert!(
            state
                .model_form_status
                .as_deref()
                .unwrap_or_default()
                .contains("m1"),
            "必须显示保存位置：{:?}",
            state.model_form_status
        );
    }

    /// ADR-102 主界面对齐：打开即对话（whcode 行为），侧栏目录与主区视图解耦。
    #[test]
    fn defaults_to_chat_with_sidebar_sessions() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert_eq!(state.view, ViewId::Chat, "默认视图必须是对话");
        assert_eq!(state.sidebar_sessions.len(), 1, "侧栏目录必须常驻");
        assert_eq!(state.session_ids, vec!["S-1".to_string()]);
    }

    /// 空数据源状态（T199 顶栏/KPI/状态栏取证；不触库）。
    fn empty_state() -> State {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        State::new(source, I18n::default(), GuiTheme::EinkDay, None, None)
    }

    /// B2（FR-746）：目录视图过滤/排序/归档分组——与 Web `session_directory`
    /// 同规则（含归档时活跃在前、归档在后；标题序大小写不敏感）。
    #[test]
    fn session_directory_filters_sorts_and_groups_archived() {
        let mut state = empty_state();
        let row = |id: &str, title: &str, archived: bool, stamp: i64| ViewSessionRow {
            id: id.to_string(),
            title: title.to_string(),
            stage: "plan".to_string(),
            status: "active".to_string(),
            archived,
            created_at_ms: stamp,
            last_active_at_ms: stamp,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
        };
        state.all_sessions = vec![
            row("S-1", "Alpha", false, 10),
            row("S-2", "beta", true, 30),
            row("S-3", "Gamma", false, 20),
        ];
        state.session_sort = SessionSort::Title;
        state.apply_session_view();
        assert_eq!(
            state.session_ids,
            vec!["S-1", "S-3"],
            "默认不含归档，标题序"
        );

        state.session_show_archived = true;
        state.apply_session_view();
        assert_eq!(
            state.session_ids,
            vec!["S-1", "S-3", "S-2"],
            "归档排在活跃之后"
        );

        state.session_filter = "gam".to_string();
        state.apply_session_view();
        assert_eq!(state.session_ids, vec!["S-3"], "标题子串过滤");

        state.session_filter = String::new();
        state.session_sort = SessionSort::LastActive;
        state.apply_session_view();
        assert_eq!(
            state.session_ids,
            vec!["S-3", "S-1", "S-2"],
            "最近活跃降序，归档仍排后"
        );
    }

    /// FR-813：会话行活性标记只在给定时出现，且与选中标记共存（原生文本，非 HTML）。
    #[test]
    fn session_line_marks_active_session() {
        let row = ViewSessionRow {
            id: "S-7".to_string(),
            title: "运行中".to_string(),
            stage: "plan".to_string(),
            status: "active".to_string(),
            archived: false,
            created_at_ms: 1,
            last_active_at_ms: 1,
            pinned: false,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
        };
        let idle = session_line(&row, false, false);
        assert_eq!(idle, "  S-7 运行中 [plan]", "非活跃无圆点");
        let active = session_line(&row, false, true);
        assert!(active.contains("● S-7"), "活跃须带圆点：{active}");
        let selected_active = session_line(&row, true, true);
        assert!(
            selected_active.starts_with("> ● "),
            "选中与活性标记共存：{selected_active}"
        );
        // 置顶标记（T442）：原生文本前缀，与活跃圆点共存。
        let pinned_row = ViewSessionRow {
            pinned: true,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
            ..row.clone()
        };
        let pinned = session_line(&pinned_row, false, false);
        assert!(pinned.contains("★ S-7"), "置顶须带星标：{pinned}");
        // 未读标记（T442）：原生文本计数，与置顶、活跃标记共存。
        let unread_row = ViewSessionRow {
            unread: 3,
            tasks_total: 0,
            tasks_active: 0,
            ..row.clone()
        };
        let unread = session_line(&unread_row, false, false);
        assert!(unread.contains("•3 S-7"), "未读须带计数标记：{unread}");
        let both = ViewSessionRow {
            pinned: true,
            unread: 2,
            tasks_total: 0,
            tasks_active: 0,
            ..row.clone()
        };
        let both = session_line(&both, true, true);
        assert!(
            both.starts_with("> ● ★ •2 S-7"),
            "选中、活跃、置顶与未读标记须共存：{both}"
        );
        // 任务进度（G2-06）：读取层 join 的进行中／总数。
        let tasked = ViewSessionRow {
            tasks_total: 4,
            tasks_active: 2,
            ..row.clone()
        };
        let tasked = session_line(&tasked, false, false);
        assert!(
            tasked.ends_with("·2/4"),
            "任务进度须按 进行中/总数 展示：{tasked}"
        );
    }

    /// T442／FR-813：草稿按会话保存，重启后恢复；内容未变不重复写。
    #[test]
    fn draft_saves_and_restores_for_selected_session() {
        use std::cell::RefCell;
        struct DraftExecutor {
            body: RefCell<Option<String>>,
            writes: RefCell<usize>,
        }
        impl CommandExecutor for DraftExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                match command {
                    FrontendCommand::DraftSave { session_id, body } => {
                        *self.body.borrow_mut() = Some(body);
                        *self.writes.borrow_mut() += 1;
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    FrontendCommand::DraftLoad { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: self.body.borrow().clone(),
                        })
                    }
                    FrontendCommand::DraftClear { session_id } => {
                        *self.body.borrow_mut() = None;
                        *self.writes.borrow_mut() += 1;
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    _ => Err(WhError::invalid_state("测试只接受草稿命令")),
                }
            }
        }
        let executor = Rc::new(DraftExecutor {
            body: RefCell::new(None),
            writes: RefCell::new(0),
        });
        let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor_dyn),
            None,
        );
        state.selected = Some(0);
        state.restore_draft();
        assert!(state.chat_input.is_empty(), "无草稿时输入为空");
        state.chat_input = "半句提示词".to_string();
        state.save_draft();
        assert_eq!(executor.writes.borrow().clone(), 1, "内容变化须写一次");
        assert_eq!(
            executor.body.borrow().as_deref(),
            Some("半句提示词"),
            "草稿正文须持久化"
        );
        state.save_draft();
        assert_eq!(executor.writes.borrow().clone(), 1, "内容未变不重复写");

        // 重启：新状态从执行器读回同一草稿。
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
        let mut restarted = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor_dyn),
            None,
        );
        restarted.selected = Some(0);
        restarted.restore_draft();
        assert_eq!(restarted.chat_input, "半句提示词", "重启后草稿必须恢复");
    }

    /// T442／G2-06：侧栏分页有界——每页固定行数、末页夹紧、筛选回第一页。
    #[test]
    fn sidebar_pages_are_bounded_and_clamped() {
        struct BulkSource;
        impl ViewSource for BulkSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                let mut snapshot = ViewSnapshot::empty(view);
                if view == ViewId::Sessions {
                    snapshot.sessions = (0..30)
                        .map(|index| ViewSessionRow {
                            id: format!("S-{index:02}"),
                            title: format!("会话 {index}"),
                            stage: "plan".to_string(),
                            status: "active".to_string(),
                            archived: false,
                            created_at_ms: 1_000 - index,
                            last_active_at_ms: 1_000 - index,
                            pinned: false,
                            unread: 0,
                            tasks_total: 0,
                            tasks_active: 0,
                        })
                        .collect();
                }
                snapshot
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(BulkSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert_eq!(state.session_pages(), 3, "30 条按 14 行分 3 页");
        assert_eq!(state.session_page_rows(), (0, 14));
        let _ = update(&mut state, Message::SessionPage(1));
        assert_eq!(state.session_page, 1);
        assert_eq!(state.session_page_rows(), (14, 28));
        let _ = update(&mut state, Message::SessionPage(5));
        assert_eq!(state.session_page, 2, "越界翻页夹到末页");
        assert_eq!(state.session_page_rows(), (28, 30), "末页只渲染余下 2 条");
        let _ = update(&mut state, Message::SessionFilterChanged("会话 2".into()));
        assert_eq!(state.session_page, 0, "筛选后回到第一页");
    }

    /// T443：side pane 懒加载文件树与只读预览；目录按需读取、越界由数据源拒绝。
    #[test]
    fn side_pane_loads_tree_lazily_and_previews_files() {
        struct Tree;
        impl WorkspaceTree for Tree {
            fn entries(&self, dir: &str) -> Result<FileTreeListing, WhError> {
                match dir {
                    "" => Ok(FileTreeListing {
                        entries: vec![
                            FileTreeEntry {
                                name: "src".to_string(),
                                path: "src".to_string(),
                                is_dir: true,
                            },
                            FileTreeEntry {
                                name: "README.md".to_string(),
                                path: "README.md".to_string(),
                                is_dir: false,
                            },
                        ],
                        truncated: false,
                    }),
                    "src" => Ok(FileTreeListing {
                        entries: vec![FileTreeEntry {
                            name: "main.rs".to_string(),
                            path: "src/main.rs".to_string(),
                            is_dir: false,
                        }],
                        truncated: false,
                    }),
                    _ => Err(WhError::invalid_state("越界")),
                }
            }
        }
        struct Previewer;
        impl FilePreviewer for Previewer {
            fn preview(&self, relative_path: &str, _max: usize) -> Result<FilePreview, WhError> {
                Ok(FilePreview {
                    path: relative_path.to_string(),
                    kind: PreviewKind::Text,
                    content: "fn main() {}".to_string(),
                    truncated: false,
                })
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.workspace_tree = Some(Rc::new(Tree));
        state.file_previewer = Some(Rc::new(Previewer));
        let _ = update(&mut state, Message::ToggleSidePane);
        assert!(state.side_pane_open);
        assert_eq!(state.tree_entries.get("").map(|l| l.entries.len()), Some(2));
        let _ = update(&mut state, Message::SideToggleDir("src".to_string()));
        assert!(state.tree_expanded.contains("src"));
        assert_eq!(
            state.tree_entries.get("src").map(|l| l.entries.len()),
            Some(1)
        );
        let _ = update(&mut state, Message::SideFileOpen("src/main.rs".to_string()));
        assert_eq!(
            state
                .side_preview
                .as_ref()
                .map(|preview| preview.path.as_str()),
            Some("src/main.rs")
        );
        let _ = update(&mut state, Message::SideTab(SidePaneTab::Tasks));
        assert_eq!(state.side_tab, SidePaneTab::Tasks);
        let _ = update(&mut state, Message::SideClose);
        assert!(!state.side_pane_open);
    }

    /// T443：side pane diff 标签载入当前会话 diff 快照；空快照显式空态，渲染有界。
    #[test]
    fn side_pane_diff_tab_loads_bounded_snapshot() {
        struct DiffSource;
        impl ViewSource for DiffSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                let mut snapshot = ViewSnapshot::empty(view);
                if view == ViewId::Diff {
                    snapshot.diff = (0..SIDE_DIFF_ROWS + 5)
                        .map(|index| whcode_app::view_source::DiffLine {
                            marker: ' ',
                            text: format!("line {index}"),
                        })
                        .collect();
                }
                snapshot
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(DiffSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(&mut state, Message::ToggleSidePane);
        let _ = update(&mut state, Message::SideTab(SidePaneTab::Diff));
        assert_eq!(state.side_tab, SidePaneTab::Diff);
        assert_eq!(
            state.side_diff.len(),
            SIDE_DIFF_ROWS + 5,
            "快照全量载入，渲染时再截断"
        );
        let _ = side_pane(&state);

        // 空快照显式空态，不 panic、不伪造。
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut empty = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(&mut empty, Message::ToggleSidePane);
        let _ = update(&mut empty, Message::SideTab(SidePaneTab::Diff));
        assert!(empty.side_diff.is_empty(), "无 diff 快照时为空");
        let _ = side_pane(&empty);
    }

    /// ADR-114：订阅流按读线程唤醒交付，关闭且排空后结束。
    #[test]
    fn terminal_stream_delivers_and_ends_after_close() {
        use iced::futures::Stream;
        use iced::futures::task::noop_waker;
        use std::task::Context;

        let (channel, sender) = TerminalChannel::pair();
        let mut stream = TerminalStream {
            channel: channel.clone(),
        };
        let waker = noop_waker();
        let mut context = Context::from_waker(&waker);
        assert!(matches!(
            std::pin::Pin::new(&mut stream).poll_next(&mut context),
            std::task::Poll::Pending
        ));

        assert!(sender.send(TerminalEvent {
            lines: vec!["hello".to_string()],
            truncated: false,
            exited: false,
        }));
        match std::pin::Pin::new(&mut stream).poll_next(&mut context) {
            std::task::Poll::Ready(Some(event)) => assert_eq!(event.lines, ["hello"]),
            other => panic!("应交付已发送事件：{other:?}"),
        }
        sender.close();
        assert!(matches!(
            std::pin::Pin::new(&mut stream).poll_next(&mut context),
            std::task::Poll::Ready(None)
        ));
    }

    /// ADR-114：终端标签打开会话、提交行、有界输出与关闭回收。
    #[test]
    fn side_pane_terminal_opens_submits_and_closes() {
        use std::cell::{Cell, RefCell};
        struct FakeSession {
            written: Rc<RefCell<Vec<String>>>,
            closed: Rc<Cell<bool>>,
            output: TerminalSender,
        }
        impl TerminalSession for FakeSession {
            fn write_line(&mut self, line: &str) -> Result<(), WhError> {
                self.written.borrow_mut().push(line.to_string());
                Ok(())
            }
            fn is_running(&mut self) -> bool {
                !self.closed.get()
            }
            fn close(&mut self) {
                self.closed.set(true);
                self.output.close();
            }
        }
        struct FakeHost {
            written: Rc<RefCell<Vec<String>>>,
            closed: Rc<Cell<bool>>,
        }
        impl TerminalHost for FakeHost {
            fn open(&self, output: TerminalSender) -> Result<Box<dyn TerminalSession>, WhError> {
                Ok(Box::new(FakeSession {
                    written: self.written.clone(),
                    closed: self.closed.clone(),
                    output,
                }))
            }
        }
        let written = Rc::new(RefCell::new(Vec::new()));
        let closed = Rc::new(Cell::new(false));
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.terminal_host = Some(Rc::new(FakeHost {
            written: written.clone(),
            closed: closed.clone(),
        }));
        let _ = update(&mut state, Message::ToggleSidePane);
        let _ = update(&mut state, Message::SideTab(SidePaneTab::Terminal));
        assert!(state.terminal_session.is_some(), "切到终端标签即打开会话");
        assert!(state.terminal_channel.is_some());

        let _ = update(
            &mut state,
            Message::TerminalInputChanged("echo whcode".to_string()),
        );
        let _ = update(&mut state, Message::TerminalSubmit);
        assert_eq!(written.borrow().as_slice(), ["echo whcode"]);
        assert!(state.terminal_input.is_empty(), "提交后清空输入");

        // 有界：超过缓冲上限时丢最旧并标记截断。
        let mut event = TerminalEvent {
            lines: (0..TERMINAL_BUFFER_LINES + 25)
                .map(|index| format!("line {index}"))
                .collect(),
            truncated: false,
            exited: false,
        };
        let _ = update(&mut state, Message::TerminalOutput(event.clone()));
        assert_eq!(state.terminal_lines.len(), TERMINAL_BUFFER_LINES);
        assert!(state.terminal_truncated, "超限必须标记截断");
        event.lines.clear();
        event.exited = true;
        let _ = update(&mut state, Message::TerminalOutput(event));
        assert!(state.terminal_status.is_some(), "退出必须显式提示");
        let _ = side_pane(&state);

        let _ = update(&mut state, Message::SideClose);
        assert!(closed.get(), "关闭面板必须回收会话");
        assert!(state.terminal_channel.is_none());
    }

    /// T442／G2-06：任务草稿 pane 不落库，首发晋升为正式会话；关闭不删会话。
    #[test]
    fn draft_pane_promotes_on_first_send_and_closes() {
        use std::cell::RefCell;
        struct PromoteExecutor {
            calls: RefCell<Vec<FrontendCommand>>,
        }
        impl CommandExecutor for PromoteExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command.clone());
                match command {
                    FrontendCommand::SessionNew { title, .. } => Ok(
                        whcode_app::commands::CommandOutcome::Session(whcode_app::SessionRow {
                            id: "S-1".to_string(),
                            title,
                            created_at_ms: 1,
                            last_active_at_ms: 1,
                            model: None,
                            archived: false,
                            status: "active".to_string(),
                            stage: "specify".to_string(),
                            pinned: false,
                            unread: 0,
                            tasks_total: 0,
                            tasks_active: 0,
                            cwd: None,
                        }),
                    ),
                    _ => Err(WhError::invalid_state("测试只接受 SessionNew")),
                }
            }
        }
        let executor = Rc::new(PromoteExecutor {
            calls: RefCell::new(Vec::new()),
        });
        let executor_dyn: Rc<dyn CommandExecutor> = executor.clone();
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor_dyn),
            None,
        );
        let _ = update(&mut state, Message::OpenDraft);
        assert!(state.draft_active, "打开草稿 pane");
        assert!(state.selected.is_none(), "草稿不绑定既有会话");
        assert!(
            executor
                .calls
                .borrow()
                .iter()
                .all(|command| !matches!(command, FrontendCommand::SessionNew { .. })),
            "打开草稿不得创建会话"
        );
        state.chat_input = "首行标题\n正文".to_string();
        assert!(promote_draft(&mut state), "首发必须晋升成功");
        assert!(!state.draft_active);
        assert_eq!(state.selected, Some(0), "晋升后选中新会话");
        match executor
            .calls
            .borrow()
            .iter()
            .find(|command| matches!(command, FrontendCommand::SessionNew { .. }))
        {
            Some(FrontendCommand::SessionNew { title, .. }) => {
                assert_eq!(title, "首行标题", "标题取输入首行");
            }
            other => panic!("晋升命令应为 SessionNew：{other:?}"),
        }
        let _ = update(&mut state, Message::OpenDraft);
        let _ = update(&mut state, Message::CloseDraft);
        assert!(!state.draft_active, "关闭草稿不删除会话");
    }

    /// T442／G2-03：通知路由抑制焦点会话、队列有界（丢最旧）。
    #[test]
    fn notices_are_bounded_and_suppress_focused_session() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.selected = Some(0);
        state.view = ViewId::Chat;
        state.route_notice("S-1", "turn_finished");
        assert!(state.notices.is_empty(), "焦点会话不重复提示");
        state.route_notice("S-2", "turn_finished");
        assert_eq!(state.notices.len(), 1, "非焦点会话进队列");
        state.view = ViewId::Sessions;
        state.route_notice("S-1", "turn_finished");
        assert_eq!(state.notices.len(), 2, "离开对话视图后即路由");
        for index in 0..20 {
            state.route_notice(&format!("S-x{index}"), "turn_finished");
        }
        assert_eq!(state.notices.len(), NOTICE_QUEUE_CAP, "队列有界");
        assert_eq!(
            state.notices.back().map(|item| item.0.as_str()),
            Some("S-x19"),
            "丢最旧、保留最新"
        );
    }

    /// T443／FR-814：窗格增删、焦点轮转与布局持久化；关闭窗格不发会话停止命令。
    #[test]
    fn panes_split_focus_and_close_without_stopping_sessions() {
        use std::cell::RefCell;
        struct LayoutExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for LayoutExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command.clone());
                match command {
                    FrontendCommand::LayoutLoad => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    FrontendCommand::LayoutSave { .. } => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    FrontendCommand::DraftLoad { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    FrontendCommand::DraftSave { session_id, .. }
                    | FrontendCommand::DraftClear { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
                }
            }
        }
        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(LayoutExecutor {
            calls: Rc::clone(&calls),
        });
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );
        let _ = update(&mut state, Message::SelectSession(0));
        let _ = update(&mut state, Message::PaneCount(3));
        assert_eq!(state.pane_count, 3, "窗格数须按请求设置");
        assert_eq!(
            state.pane_sessions[0].as_deref(),
            Some("S-1"),
            "首窗格保留会话"
        );
        let total: f32 = state.pane_widths.iter().take(3).sum();
        assert!((total - 1.0).abs() < 0.01, "宽度须归一化：{total}");

        // 焦点轮转到空窗格：不借用其他窗格的会话。
        let _ = update(&mut state, Message::FocusNextPane);
        assert_eq!(state.pane_focus, 1);
        assert!(state.selected.is_none(), "空窗格无会话");
        let _ = update(&mut state, Message::PaneFocus(0));
        assert_eq!(state.selected, Some(0), "回到首窗格即恢复会话");

        // 关闭窗格只移除视图槽位；至少保留一个。
        let _ = update(&mut state, Message::PaneClose(2));
        assert_eq!(state.pane_count, 2);
        let _ = update(&mut state, Message::PaneClose(1));
        assert_eq!(state.pane_count, 1);
        let _ = update(&mut state, Message::PaneClose(0));
        assert_eq!(state.pane_count, 1, "最后一个窗格不可关闭");
        assert!(
            calls
                .borrow()
                .iter()
                .all(|command| !matches!(command, FrontendCommand::TaskAbort { .. })),
            "关闭窗格不得发会话停止命令"
        );
        assert!(
            calls
                .borrow()
                .iter()
                .any(|command| matches!(command, FrontendCommand::LayoutSave { .. })),
            "窗格变化须持久化布局"
        );
    }

    /// T443／FR-814：窗格内切换会话——只改目标窗格绑定，不移动焦点；越界与未知会话显式忽略。
    #[test]
    fn pane_session_selector_switches_without_moving_focus() {
        use std::cell::RefCell;
        struct TwoSessionSource;
        impl ViewSource for TwoSessionSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                let mut snapshot = ViewSnapshot::empty(view);
                if view == ViewId::Sessions {
                    let row = |id: &str, title: &str| ViewSessionRow {
                        id: id.to_string(),
                        title: title.to_string(),
                        stage: "specify".to_string(),
                        status: "active".to_string(),
                        archived: false,
                        created_at_ms: 1,
                        last_active_at_ms: 1,
                        pinned: false,
                        unread: 0,
                        tasks_total: 0,
                        tasks_active: 0,
                    };
                    snapshot.sessions = vec![row("S-1", "一号会话"), row("S-2", "二号会话")];
                }
                snapshot
            }
        }
        struct RecordingExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for RecordingExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command.clone());
                match command {
                    FrontendCommand::LayoutLoad | FrontendCommand::LayoutSave { .. } => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    FrontendCommand::DraftLoad { session_id }
                    | FrontendCommand::DraftSave { session_id, .. }
                    | FrontendCommand::DraftClear { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
                }
            }
        }
        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(RecordingExecutor {
            calls: Rc::clone(&calls),
        });
        let source: Rc<dyn ViewSource> = Rc::new(TwoSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );
        let _ = update(&mut state, Message::SelectSession(0));
        let _ = update(&mut state, Message::PaneCount(2));
        assert_eq!(state.pane_count, 2);
        assert_eq!(state.pane_sessions[1].as_deref(), Some("S-2"));

        // 非焦点窗格切到 S-1：焦点与主选区都不动，绑定与持久化更新。
        let saves_before = calls
            .borrow()
            .iter()
            .filter(|command| matches!(command, FrontendCommand::LayoutSave { .. }))
            .count();
        let _ = update(&mut state, Message::PaneSelect(1, Some("S-1".into())));
        assert_eq!(state.pane_focus, 0, "窗格内切换不得移动焦点");
        assert_eq!(state.selected, Some(0), "主选区保持焦点窗格会话");
        assert_eq!(state.pane_sessions[1].as_deref(), Some("S-1"));
        let saves_after = calls
            .borrow()
            .iter()
            .filter(|command| matches!(command, FrontendCommand::LayoutSave { .. }))
            .count();
        assert!(saves_after > saves_before, "切换后须持久化布局");

        // 越界窗格号与未知会话标识显式忽略。
        let before = state.pane_sessions.clone();
        let _ = update(&mut state, Message::PaneSelect(9, Some("S-1".into())));
        let _ = update(&mut state, Message::PaneSelect(1, Some("S-404".into())));
        assert_eq!(state.pane_sessions, before, "非法选择不得改绑定");
        assert_eq!(state.pane_focus, 0);
    }

    /// T443／FR-814：持久化布局在启动时恢复（已知会话才恢复，焦点唯一）。
    #[test]
    fn persisted_layout_restores_on_startup() {
        struct StoredLayoutExecutor;
        impl CommandExecutor for StoredLayoutExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                match command {
                    FrontendCommand::LayoutLoad => Ok(
                        whcode_app::commands::CommandOutcome::Layout(Some(whcode_app::GuiLayout {
                            pane_count: 2,
                            focus: 1,
                            sessions: vec![Some("S-1".to_string()), None],
                            widths: vec![0.5, 0.5],
                        })),
                    ),
                    FrontendCommand::LayoutSave { .. } => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    FrontendCommand::DraftLoad { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    FrontendCommand::DraftSave { session_id, .. }
                    | FrontendCommand::DraftClear { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    _ => Err(WhError::invalid_state("测试只接受布局与草稿命令")),
                }
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(Rc::new(StoredLayoutExecutor)),
            None,
        );
        assert_eq!(state.pane_count, 2, "启动恢复窗格数");
        assert_eq!(state.pane_focus, 1, "启动恢复焦点");
        assert_eq!(state.pane_sessions[0].as_deref(), Some("S-1"));
        assert_eq!(state.pane_widths[0], 0.5);
    }

    /// T442／FR-813：置顶会话在侧栏排序中优先（归档仍排最后）。
    #[test]
    fn pinned_sessions_sort_first_in_sidebar() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let row = |id: &str, pinned: bool, archived: bool, stamp: i64| ViewSessionRow {
            id: id.to_string(),
            title: id.to_string(),
            stage: "plan".to_string(),
            status: "active".to_string(),
            archived,
            created_at_ms: stamp,
            last_active_at_ms: stamp,
            pinned,
            unread: 0,
            tasks_total: 0,
            tasks_active: 0,
        };
        state.all_sessions = vec![
            row("S-new", false, false, 30),
            row("S-old", false, false, 10),
            row("S-pin", true, false, 5),
            row("S-arc", true, true, 40),
        ];
        state.session_show_archived = true;
        state.session_sort = SessionSort::LastActive;
        state.apply_session_view();
        assert_eq!(
            state.session_ids,
            vec!["S-pin", "S-new", "S-old", "S-arc"],
            "置顶优先、归档最后"
        );
        assert!(state.sidebar_sessions[0].pinned);
        // 分区口径（T442／G2-06）：置顶／活跃／归档三段，与 Web `SessionGroup` 同源。
        assert_eq!(
            sidebar_group(&state.sidebar_sessions[0]),
            SidebarGroup::Pinned
        );
        assert_eq!(
            sidebar_group(&state.sidebar_sessions[1]),
            SidebarGroup::Active
        );
        assert_eq!(
            sidebar_group(&state.sidebar_sessions[3]),
            SidebarGroup::Archived
        );
    }

    /// T199：窗口标题与网络层同源词条（应用名 + 视图序号），状态栏含主题名。
    #[test]
    fn title_and_status_bar_use_shared_text_layer() {
        let state = empty_state();
        assert!(
            state.title().contains("旺皇大模型执行框架"),
            "标题须含应用名：{}",
            state.title()
        );
        assert!(
            state.title().contains(&format!("对话 (7/{VIEW_COUNT})")),
            "标题须含视图序号：{}",
            state.title()
        );
        assert_eq!(
            state.session_label(),
            "未选择会话",
            "未选择时必须有显式占位"
        );
        assert!(
            state.footer().contains("eink-day"),
            "状态栏须显示主题名：{}",
            state.footer()
        );
        assert!(
            state.footer().contains("Tab"),
            "状态栏须给出视图切换的可操作提示：{}",
            state.footer()
        );
    }

    /// T199：侧栏选中态只用主题两色（反显），不引入灰色、边框或阴影。
    #[test]
    fn sidebar_selection_inverts_theme_colors_only() {
        for theme in [
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
            GuiTheme::AmoledNight,
            GuiTheme::TerminalGreen,
        ] {
            let (background, foreground) = theme.colors();
            let selected = sidebar_style(theme, true, button::Status::Active);
            assert_eq!(selected.background, Some(Background::Color(foreground)));
            assert_eq!(selected.text_color, background);
            let normal = sidebar_style(theme, false, button::Status::Active);
            assert_eq!(normal.background, Some(Background::Color(background)));
            assert_eq!(normal.text_color, foreground);
            assert_eq!(normal.border, Border::default(), "侧栏不得加边框");
            assert_eq!(normal.shadow, Shadow::default(), "侧栏不得加阴影");
        }
    }

    /// ADR-102：whcode 系控件三档强调必须有可见差异（主操作填充、次操作描边、
    /// 弱操作透明），否则「哪里可点」又退回靠记忆键位。
    #[test]
    fn control_emphasis_levels_are_visually_distinct() {
        let theme = GuiTheme::WhcodeNight;
        let tokens = whcode_domain::theme_tokens::WHCODE_NIGHT;
        let ui = tokens.ui;
        let primary = control_button_style(theme, Emphasis::Primary, button::Status::Active);
        let secondary = control_button_style(theme, Emphasis::Secondary, button::Status::Active);
        let ghost = control_button_style(theme, Emphasis::Ghost, button::Status::Active);
        assert_eq!(
            primary.background,
            Some(Background::Color(token_color_any(ui.primary))),
            "主操作必须有填充"
        );
        assert_eq!(primary.text_color, token_color_any(ui.primary_foreground));
        assert_eq!(
            secondary.background,
            Some(Background::Color(token_color_any(tokens.ui.secondary)))
        );
        assert!(secondary.border.width > 0.0, "次操作必须有描边");
        assert_eq!(
            ghost.background,
            Some(Background::Color(Color::TRANSPARENT))
        );
        assert_eq!(ghost.border.width, 0.0, "弱操作默认无边框");
    }

    /// ADR-102：聚焦态边框换 `primary`，聚焦位置可辨。
    ///
    /// 实测口径：whcode `zai-dark` 的 `--color-input` 与 `--color-input-focused` 同值
    /// （#2b2b2b），聚焦差异只由边框承担——断言按真实 token 写，不假设底色必然变化。
    #[test]
    fn field_style_marks_focus() {
        let theme = GuiTheme::WhcodeNight;
        let tokens = whcode_domain::theme_tokens::WHCODE_NIGHT;
        let active = field_style(theme, text_input::Status::Active);
        let focused = field_style(theme, text_input::Status::Focused { is_hovered: false });
        assert_eq!(active.border.color, token_color_any(tokens.border));
        assert_eq!(focused.border.color, token_color_any(tokens.ui.primary));
        assert_ne!(
            active.border.color, focused.border.color,
            "聚焦边框必须与默认边框不同，否则焦点不可见"
        );
        assert!(
            focused.border.width > 0.0,
            "聚焦边框必须有宽度，否则颜色差异不可见"
        );
    }

    /// ADR-041 守住：四套铁律主题仍只用主题两色，不引入第三色值。
    #[test]
    fn iron_themes_keep_two_color_discipline() {
        for theme in [
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
            GuiTheme::AmoledNight,
            GuiTheme::TerminalGreen,
        ] {
            let (_, foreground) = theme.colors();
            let style = control_button_style(theme, Emphasis::Secondary, button::Status::Active);
            assert_eq!(
                style.border.color, foreground,
                "边框必须是前景色，不得引入第三色值"
            );
            let card = card_style(theme);
            assert_eq!(card.border.color, foreground);
            assert_eq!(card.shadow, Shadow::default(), "铁律主题不得加阴影");
        }
    }

    /// Phase 2 测试桩：记录调用的 LLM 执行器（不触库）。
    struct StubLlm {
        fail: bool,
        /// 收到的 run_with_progress 请求 ID（取消确定性断言用，ADR-087 修订）。
        sent_requests: std::sync::Mutex<Vec<String>>,
        /// cancel 收到的请求 ID。
        cancels: std::sync::Mutex<Vec<String>>,
    }
    impl GuiLlmExecutor for StubLlm {
        fn run_with_progress(
            &self,
            _session_id: &str,
            _provider: &str,
            _model: Option<&str>,
            _thinking_level: Option<&str>,
            _prompt: &str,
            request_id: &str,
            _attachments: &[whcode_app::attachments::AttachmentSpec],
            progress: whcode_app::turn::TurnProgress<'_>,
            observer: Option<whcode_app::turn::TurnObserver<'_>>,
            _approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
        ) -> Result<String, WhError> {
            self.sent_requests
                .lock()
                .expect("锁")
                .push(request_id.to_string());
            if let Some(observer) = observer {
                observer(whcode_app::turn::TurnSignal::ToolStarted {
                    tool_call_id: "call-1".to_string(),
                    tool_name: "read_file".to_string(),
                    exec_id: "TX-1-0-0".to_string(),
                    iteration: 0,
                });
                observer(whcode_app::turn::TurnSignal::ToolFinished {
                    tool_call_id: "call-1".to_string(),
                    exec_id: "TX-1-0-0".to_string(),
                    state: "completed".to_string(),
                    side_effect: Some("read_only".to_string()),
                    output_value: Some("读到 3 行".to_string()),
                    error_code: None,
                    duration_ms: 7,
                });
            }
            progress(1, "你");
            progress(2, "好");
            if self.fail {
                return Err(WhError::invalid_state("stub 失败"));
            }
            Ok("provider=stub chunks=2 completed=true request_id=R-1".to_string())
        }

        fn cancel(&self, request_id: &str) -> Result<String, WhError> {
            self.cancels
                .lock()
                .expect("锁")
                .push(request_id.to_string());
            Ok("cancelled".to_string())
        }

        fn profiles(&self) -> Vec<String> {
            vec!["stub".to_string()]
        }
    }

    fn interactive_state_with(llm: std::sync::Arc<StubLlm>) -> State {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, Some(llm));
        // 预置选中会话（对话提交的前置；目录来自数据源快照）。
        state.selected = Some(0);
        state.chat_input = "提示词".to_string();
        state
    }

    fn interactive_state(fail: bool) -> State {
        interactive_state_with(std::sync::Arc::new(StubLlm {
            fail,
            sent_requests: std::sync::Mutex::new(Vec::new()),
            cancels: std::sync::Mutex::new(Vec::new()),
        }))
    }

    /// ADR-087 修订（Check 477）：取消使用提交前预生成的 request_id（不再反解析
    /// 完成摘要），提交即存 active_request_id，完成后复位。
    #[test]
    fn chat_cancel_uses_pregenerated_request_id() {
        let stub = std::sync::Arc::new(StubLlm {
            fail: false,
            sent_requests: std::sync::Mutex::new(Vec::new()),
            cancels: std::sync::Mutex::new(Vec::new()),
        });
        let mut state = interactive_state_with(std::sync::Arc::clone(&stub));
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(state.turn_running, "提交后必须进入运行态");
        let request_id = state
            .active_request_id
            .clone()
            .expect("提交必须预生成 request_id");
        assert!(
            request_id.starts_with("llm-"),
            "预生成 ID 格式：{request_id}"
        );
        // 执行器登记发生在后台线程——有界轮询等待登记完成再断言（主线程先断言
        // 会与线程启动竞态，并经毒丸放大为工作线程 panic）。
        let mut delivered = false;
        for _ in 0..100 {
            let sent = stub.sent_requests.lock().expect("锁");
            if !sent.is_empty() {
                delivered = true;
                break;
            }
            drop(sent);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(delivered, "执行器未在时限内收到请求");
        let sent = stub.sent_requests.lock().expect("锁");
        assert_eq!(
            sent.as_slice(),
            [request_id.as_str()],
            "执行器必须收到同一预生成 ID"
        );
        drop(sent);
        let _ = update(&mut state, Message::ChatCancel);
        let cancels = stub.cancels.lock().expect("锁");
        assert_eq!(cancels.len(), 1, "取消恰好一次到达执行器");
        assert_eq!(cancels[0], request_id, "取消必须携带预生成 ID");
        drop(cancels);
        // 完成后复位（Task 不在单测中执行，手动派发 ChatDone）。
        let _ = update(
            &mut state,
            Message::ChatDone(Ok("provider=stub completed=true request_id=R-1".to_string())),
        );
        assert!(!state.turn_running, "完成后解除运行态");
        assert!(state.active_request_id.is_none(), "完成后必须复位请求 ID");
    }

    /// T469／FR-839：模型级选择与思考档位——目录来自执行器；换模型时未声明档位
    /// 失效留空；提交把模型与档位透传给执行器；换剖面清空旧选择。
    #[test]
    fn chat_model_and_thinking_selection_flow() {
        use std::sync::Mutex;

        struct CatalogueLlm {
            catalogue: Vec<whcode_app::llm::ProfileCatalogue>,
            captured: Mutex<Vec<(Option<String>, Option<String>)>>,
        }
        impl GuiLlmExecutor for CatalogueLlm {
            fn run_with_progress(
                &self,
                _session_id: &str,
                _provider: &str,
                model: Option<&str>,
                thinking_level: Option<&str>,
                _prompt: &str,
                _request_id: &str,
                _attachments: &[whcode_app::attachments::AttachmentSpec],
                _progress: whcode_app::turn::TurnProgress<'_>,
                _observer: Option<whcode_app::turn::TurnObserver<'_>>,
                _approvals: Option<&dyn whcode_app::approval::ApprovalAnswerer>,
            ) -> Result<String, WhError> {
                self.captured.lock().expect("锁").push((
                    model.map(str::to_string),
                    thinking_level.map(str::to_string),
                ));
                Ok("provider=stub completed=true".to_string())
            }
            fn cancel(&self, _request_id: &str) -> Result<String, WhError> {
                Ok(String::new())
            }
            fn profiles(&self) -> Vec<String> {
                self.catalogue
                    .iter()
                    .map(|profile| profile.name.clone())
                    .collect()
            }
            fn model_catalogue(&self) -> Result<Vec<whcode_app::llm::ProfileCatalogue>, WhError> {
                Ok(self.catalogue.clone())
            }
        }

        let level = |value: &str| whcode_app::llm::ThoughtLevel {
            value: value.to_string(),
            label: String::new(),
        };
        let model =
            |id: &str, levels: Vec<whcode_app::llm::ThoughtLevel>| whcode_app::llm::ModelOption {
                id: id.to_string(),
                label: id.to_string(),
                capabilities: Vec::new(),
                thought_level_default: levels.first().map(|level| level.value.clone()),
                thought_levels: levels,
            };
        let llm = std::sync::Arc::new(CatalogueLlm {
            catalogue: vec![
                whcode_app::llm::ProfileCatalogue {
                    name: "zai".to_string(),
                    protocol: "openai".to_string(),
                    default_model: "GLM-5.4".to_string(),
                    models: vec![
                        model("GLM-5.4", vec![level("low"), level("high")]),
                        model("GLM-5.3", vec![level("low")]),
                    ],
                },
                whcode_app::llm::ProfileCatalogue {
                    name: "other".to_string(),
                    protocol: "openai".to_string(),
                    default_model: "plain".to_string(),
                    models: vec![model("plain", Vec::new())],
                },
            ],
            captured: Mutex::new(Vec::new()),
        });
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            Some(llm.clone()),
        );
        state.selected = Some(0);
        state.chat_input = "提示词".to_string();
        // 目录在装配时读入；默认模型声明 low／high 两档。
        assert_eq!(state.chat_provider, "zai");
        assert_eq!(state.effective_chat_model().as_deref(), Some("GLM-5.4"));
        assert_eq!(
            state
                .current_thought_levels()
                .iter()
                .map(|level| level.value.as_str())
                .collect::<Vec<_>>(),
            ["low", "high"]
        );

        // 选档后切到只声明 low 的模型：high 失效留空（不补默认）。
        let _ = update(
            &mut state,
            Message::ChatThinkingChanged(Some("high".to_string())),
        );
        let _ = update(&mut state, Message::ChatModelChanged("GLM-5.3".to_string()));
        assert_eq!(state.chat_thinking, None, "新模型未声明 high，失效留空");
        // 选新模型声明内的档位后提交：模型与档位透传执行器。
        let _ = update(
            &mut state,
            Message::ChatThinkingChanged(Some("low".to_string())),
        );
        let _ = update(&mut state, Message::ChatSubmit);
        let mut captured = None;
        for _ in 0..100 {
            let guard = llm.captured.lock().expect("锁");
            if let Some(item) = guard.first() {
                captured = Some(item.clone());
                break;
            }
            drop(guard);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            captured,
            Some((Some("GLM-5.3".to_string()), Some("low".to_string()))),
            "提交必须携带会话级模型与档位"
        );
        // 单测不执行 Task：手动派发 ChatDone 解除运行态（运行期其余消息被冻结门挡住）。
        let _ = update(
            &mut state,
            Message::ChatDone(Ok("provider=stub completed=true".to_string())),
        );

        // 换剖面：模型与档位选择作废，目录重读（新剖面无档位声明）。
        let _ = update(
            &mut state,
            Message::ChatProviderChanged("other".to_string()),
        );
        assert_eq!(state.chat_model, None, "换剖面清空模型选择");
        assert_eq!(state.chat_thinking, None, "换剖面清空档位选择");
        assert_eq!(state.effective_chat_model().as_deref(), Some("plain"));
        assert!(state.current_thought_levels().is_empty());
    }

    /// Phase 2：ChatDone 正确解除 turn_running 并落结果（成功路径）。
    #[test]
    fn chat_done_clears_running_and_records_summary() {
        let mut state = interactive_state(false);
        state.turn_running = true;
        let _ = update(
            &mut state,
            Message::ChatDone(Ok("provider=stub chunks=2 completed=true".to_string())),
        );
        assert!(!state.turn_running, "完成后必须解除运行态");
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("provider=stub")),
            "完成后必须呈现摘要：{:?}",
            state.chat_last
        );
    }

    /// Phase 2：ChatDone 错误路径同样解除运行态（不把失败伪装成成功）。
    #[test]
    fn chat_done_error_clears_running_and_records_error() {
        let mut state = interactive_state(true);
        state.turn_running = true;
        let _ = update(
            &mut state,
            Message::ChatDone(Err(WhError::invalid_state("失败"))),
        );
        assert!(!state.turn_running, "失败后必须解除运行态");
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("失败")),
            "失败必须可见：{:?}",
            state.chat_last
        );
    }

    /// T393（llm.models）：ShowModels 经执行器拉取摘要；未接线执行器显式 not_supported。
    #[test]
    fn show_models_records_summary_or_explicit_unsupported() {
        // interactive_state 注入 StubLlm（未实现 model_summary → 默认 not_supported）。
        let mut state = interactive_state(false);
        let _ = update(&mut state, Message::ShowModels);
        assert!(
            state
                .model_status
                .as_deref()
                .is_some_and(|text| text.contains("not_supported")),
            "未接线的执行器必须显式 not_supported：{:?}",
            state.model_status
        );
        // 无执行器：同样显式不可用（不伪造目录）。
        let mut state = interactive_state(false);
        state.llm = None;
        let _ = update(&mut state, Message::ShowModels);
        assert!(
            state
                .model_status
                .as_deref()
                .is_some_and(|text| text.contains("not_supported")),
            "无执行器必须显式 not_supported：{:?}",
            state.model_status
        );
    }

    /// FR-741：进度增量逐块累积到流式缓冲；完成后清空（正文落 chat_last）。
    #[test]
    fn chat_progress_appends_streaming_and_done_clears_it() {
        let mut state = interactive_state(false);
        state.turn_running = true;
        let _ = update(&mut state, Message::ChatProgress(1, "你".to_string()));
        let _ = update(&mut state, Message::ChatProgress(2, "好".to_string()));
        assert_eq!(state.chat_progress, 2);
        assert_eq!(state.chat_streaming, "你好");
        let _ = update(
            &mut state,
            Message::ChatDone(Ok("provider=stub chunks=2".to_string())),
        );
        assert!(state.chat_streaming.is_empty(), "完成后缓冲必须清空");
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("provider=stub")),
        );
    }

    /// FR-741 有界性：流式缓冲超限截断且截断点落在字符边界（不得 panic）。
    #[test]
    fn streaming_buffer_is_bounded_on_char_boundary() {
        let mut buffer = String::new();
        let cjk_chunk = "你好世界".repeat(64);
        for _ in 0..((CHAT_STREAMING_CAP_BYTES / cjk_chunk.len()) + 8) {
            append_streaming(&mut buffer, &cjk_chunk);
        }
        assert!(
            buffer.len() <= CHAT_STREAMING_CAP_BYTES,
            "缓冲必须有界：{}",
            buffer.len()
        );
        assert!(buffer.is_char_boundary(buffer.len()));
    }

    /// FR-741 markdown 最小集投影：标题／无序列表／代码围栏／行内码；其余按普通文本。
    #[test]
    fn md_project_covers_minimal_markdown() {
        let text =
            "# 标题\n\n- 项目 `code` 一\n* 项目二\n```rust\nlet a = 1;\n```\n普通 `行内` 文本";
        let lines = md_project(text);
        assert_eq!(lines.len(), 6, "空行产出空 Text 行：{lines:?}");
        assert_eq!(lines[0].kind, MdLineKind::Heading);
        assert_eq!(lines[0].segs, vec![(false, "标题".to_string())]);
        assert_eq!(lines[1].kind, MdLineKind::Text);
        assert_eq!(lines[2].kind, MdLineKind::Bullet);
        assert_eq!(
            lines[2].segs,
            vec![
                (false, "项目 ".to_string()),
                (true, "code".to_string()),
                (false, " 一".to_string())
            ]
        );
        assert_eq!(lines[3].kind, MdLineKind::Bullet);
        assert_eq!(lines[4].kind, MdLineKind::Code);
        assert_eq!(lines[4].segs, vec![(true, "let a = 1;".to_string())]);
        assert_eq!(lines[5].kind, MdLineKind::Text);
    }

    /// FR-741 有界渲染：超过 CHAT_RENDER_MAX_LINES 行时以“…”行标注。
    #[test]
    fn md_elements_caps_rendered_lines() {
        let text = "- 项\n".repeat(CHAT_RENDER_MAX_LINES + 25);
        let elements = md_elements(text.as_str());
        assert_eq!(
            elements.len(),
            CHAT_RENDER_MAX_LINES + 1,
            "渲染行必须封顶并以省略行标注"
        );
    }

    /// FR-741：对话历史经数据源读入缓存（进入对话视图即刷新；数据形状为
    /// `(role, content)` 时间正序）。
    #[test]
    fn chat_history_loads_from_source_on_view_enter() {
        struct HistorySource;
        impl whcode_app::view_source::ViewSource for HistorySource {
            fn snapshot(
                &self,
                view: ViewId,
                _session: Option<&str>,
            ) -> whcode_app::view_source::ViewSnapshot {
                let mut snapshot = whcode_app::view_source::ViewSnapshot::empty(view);
                if view == ViewId::Sessions {
                    snapshot.sessions = vec![ViewSessionRow {
                        id: "S-1".to_string(),
                        title: "历史测试".to_string(),
                        stage: "specify".to_string(),
                        status: "active".to_string(),
                        archived: false,
                        created_at_ms: 1,
                        last_active_at_ms: 1,
                        pinned: false,
                        unread: 0,
                        tasks_total: 0,
                        tasks_active: 0,
                    }];
                }
                snapshot
            }
            fn conversation_tail(&self, session_id: &str, max: usize) -> Vec<(String, String)> {
                assert_eq!(session_id, "S-1");
                assert!(max <= 100, "拉取数不得超过 app 层上限");
                vec![
                    ("user".to_string(), "你好".to_string()),
                    ("assistant".to_string(), "# 回答\n- 要点".to_string()),
                ]
            }
        }
        let source: std::rc::Rc<dyn whcode_app::view_source::ViewSource> =
            std::rc::Rc::new(HistorySource);
        let mut state = State::new(source, I18n::default(), GuiTheme::default(), None, None);
        state.selected = Some(0);
        let _ = update(&mut state, Message::SelectView(ViewId::Chat));
        assert_eq!(state.chat_history.len(), 2, "进入对话视图必须刷新历史缓存");
        assert_eq!(
            state.chat_history[0],
            ("user".to_string(), "你好".to_string())
        );
    }

    /// Phase 2：turn 运行中冻结交互（视图切换/刷新被忽略），进度可见。
    #[test]
    fn turn_running_freezes_interactions_and_shows_progress() {
        let mut state = interactive_state(false);
        state.turn_running = true;
        state.chat_progress = 7;
        let _ = update(&mut state, Message::SelectView(ViewId::Tasks));
        let _ = update(&mut state, Message::Refresh);
        let _ = update(&mut state, Message::ChatProgress(9, String::new()));
        assert_eq!(state.view, ViewId::Chat, "运行中不得切换视图");
        assert_eq!(state.chat_progress, 9, "进度必须更新");
        assert!(state.turn_running, "进度不得解除运行态");
    }

    /// Phase 2：ChatSubmit 设运行态；无执行器/无会话/空提示词显式提示且不进入运行态。
    #[test]
    fn chat_submit_guards_are_explicit() {
        let mut state = interactive_state(false);
        state.llm = None;
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("not_supported")),
            "无执行器必须显式提示：{:?}",
            state.chat_last
        );

        let mut state = interactive_state(false);
        state.chat_input = "  ".to_string();
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("为空")),
            "空提示词必须显式提示：{:?}",
            state.chat_last
        );

        let mut state = interactive_state(false);
        state.selected = None;
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("未选择会话")),
            "无会话必须显式提示：{:?}",
            state.chat_last
        );
    }

    /// T462／FR-832：批次收起边界——提交即清空工具卡，历史活动不混入当前批次计数。
    #[test]
    fn turn_submit_clears_tool_cards_batch_boundary() {
        let mut state = interactive_state(false);
        state.tool_cards = vec![
            tool_card("shell", None, None),
            tool_card("read_file", Some("completed"), None),
        ];
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(state.turn_running, "提交后进入运行态");
        assert!(
            state.tool_cards.is_empty(),
            "提交即开启新批次：旧卡必须清空，活动胶囊只计新批"
        );
    }

    /// T256／FR-743：工具信号建卡与落终态；卡片数有界（旧卡先移除）。
    #[test]
    fn tool_signals_build_and_settle_bounded_cards() {
        let mut state = interactive_state(false);
        state.turn_running = true;
        let _ = update(
            &mut state,
            Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
                tool_call_id: "call-1".to_string(),
                tool_name: "read_file".to_string(),
                exec_id: "TX-1-0-0".to_string(),
                iteration: 0,
            }),
        );
        assert_eq!(state.tool_cards.len(), 1);
        assert_eq!(state.tool_cards[0].state, None, "Started 后为运行中");
        let _ = update(
            &mut state,
            Message::ToolSignal(whcode_app::turn::TurnSignal::ToolFinished {
                tool_call_id: "call-1".to_string(),
                exec_id: "TX-1-0-0".to_string(),
                state: "completed".to_string(),
                side_effect: Some("read_only".to_string()),
                output_value: Some("正文".to_string()),
                error_code: None,
                duration_ms: 42,
            }),
        );
        assert_eq!(state.tool_cards[0].state.as_deref(), Some("completed"));
        assert_eq!(state.tool_cards[0].duration_ms, Some(42));
        assert_eq!(state.tool_cards[0].output.as_deref(), Some("正文"));

        for index in 0..(MAX_TOOL_CARDS + 5) {
            let _ = update(
                &mut state,
                Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
                    tool_call_id: format!("call-{index}"),
                    tool_name: "shell".to_string(),
                    exec_id: format!("TX-{index}"),
                    iteration: 0,
                }),
            );
        }
        assert_eq!(
            state.tool_cards.len(),
            MAX_TOOL_CARDS,
            "卡片必须有界（旧卡先移除）"
        );
        assert_eq!(
            state
                .tool_cards
                .last()
                .map(|card| card.tool_call_id.as_str()),
            Some("call-24"),
            "最新卡在末尾"
        );
    }

    /// T446：工具卡输出是 unified diff 时按 diff 渲染（折叠、脱敏、可展开）；
    /// 非 diff 输出保持纯文本；未知 id 不改状态。
    #[test]
    fn tool_card_renders_unified_diff_and_toggles_fold() {
        let diff_text = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,3 @@\n 上下文\n-旧行\n+新行\n+新行2\n";
        let lines = tool_diff_lines(diff_text).expect("含文件头与块头应识别为 diff");
        assert!(lines.iter().any(|line| line.marker == '+'), "保留新增行");
        assert!(lines.iter().any(|line| line.marker == '-'), "保留删除行");
        assert!(
            tool_diff_lines("普通输出\n没有块头").is_none(),
            "非 diff 输出不得误判"
        );

        let mut state = interactive_state(false);
        // 工具信号只在 turn 运行期进入（既有用例同口径；非运行期消息被冻结）。
        state.turn_running = true;
        let _ = update(
            &mut state,
            Message::ToolSignal(whcode_app::turn::TurnSignal::ToolStarted {
                tool_call_id: "call-1".to_string(),
                tool_name: "apply_patch".to_string(),
                exec_id: "TX-1".to_string(),
                iteration: 0,
            }),
        );
        let _ = update(
            &mut state,
            Message::ToolSignal(whcode_app::turn::TurnSignal::ToolFinished {
                tool_call_id: "call-1".to_string(),
                exec_id: "TX-1".to_string(),
                state: "completed".to_string(),
                side_effect: None,
                output_value: Some(diff_text.to_string()),
                error_code: None,
                duration_ms: 12,
            }),
        );
        assert!(!state.tool_cards[0].diff_expanded, "默认折叠");
        let _ = update(&mut state, Message::ToolDiffToggle("call-1".to_string()));
        assert!(state.tool_cards[0].diff_expanded);
        let _ = update(&mut state, Message::ToolDiffToggle("call-1".to_string()));
        assert!(!state.tool_cards[0].diff_expanded);
        let unknown = state.tool_cards[0].diff_expanded;
        let _ = update(&mut state, Message::ToolDiffToggle("nope".to_string()));
        assert_eq!(
            state.tool_cards[0].diff_expanded, unknown,
            "未知 id 不改状态"
        );
        // 渲染不 panic（折叠与展开两态）。
        let element = chat_panel(&state);
        drop(element);
        state.tool_cards[0].diff_expanded = true;
        let element = chat_panel(&state);
        drop(element);
    }

    /// T256／FR-745：四态决定经审批面回传等待中的 turn 线程；已结算后不残留对话框。
    #[test]
    fn approval_decision_reaches_waiting_turn_thread() {
        use whcode_app::approval::ApprovalAnswerer;

        let mut state = interactive_state(false);
        state.turn_running = true;
        let (tx, _rx) = mpsc::channel::<Message>(8);
        let approvals = std::sync::Arc::new(GuiApprovals {
            inner: whcode_app::approval::InteractiveApprovals::new(),
            tx,
        });
        state.approvals = Some(std::sync::Arc::clone(&approvals));
        let request = whcode_domain::approval::ApprovalRequest::new(
            "AR-GUI",
            "TX-1",
            "shell",
            "S-1",
            whcode_domain::approval::ApprovalRule::Ask,
            Some("测试请求".to_string()),
            1,
        )
        .expect("请求");
        let _ = update(&mut state, Message::ApprovalPending(request.clone()));
        assert!(state.approval.is_some(), "待审批必须可见");

        let waiter = {
            let approvals = std::sync::Arc::clone(&approvals);
            let request = request.clone();
            std::thread::spawn(move || approvals.inner.answer(&request, 5_000))
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while approvals.pending().is_empty() {
            assert!(std::time::Instant::now() < deadline, "请求未登记");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = update(
            &mut state,
            Message::ApprovalDecide(whcode_domain::approval::ApprovalAnswer::ApproveTurn),
        );
        assert!(state.approval.is_none(), "决定后对话框必须关闭");
        assert_eq!(
            waiter.join().expect("等待线程").expect("应答"),
            Some(whcode_domain::approval::ApprovalAnswer::ApproveTurn)
        );

        // 已结算后的重复决定：显式失败可见，不伪装成功。
        let _ = update(
            &mut state,
            Message::ApprovalDecide(whcode_domain::approval::ApprovalAnswer::RejectRemember),
        );
        assert!(state.approval.is_none(), "无待审批时不得重新打开对话框");
    }

    /// T260／FR-622：diff 行色取自冻结终端调色板；既有四套无调色板时回落前景色，
    /// 不引入主题外颜色。`+`／`-`／上下文三态映射独立于颜色（标记字符保留）。
    #[test]
    fn diff_colors_follow_theme_tokens_and_legacy_fallback() {
        let day = GuiTheme::WhcodeDay.diff_colors();
        assert_eq!(day.0, token_color("#1e8a3e"));
        assert_eq!(day.1, token_color("#e03131"));
        let night = GuiTheme::WhcodeNight.diff_colors();
        assert_eq!(night.0, token_color("#46bf72"));
        assert_eq!(night.1, token_color("#ff5c5c"));
        for theme in [
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
            GuiTheme::AmoledNight,
            GuiTheme::TerminalGreen,
        ] {
            let (_, foreground) = theme.colors();
            assert_eq!(
                theme.diff_colors(),
                (foreground, foreground),
                "{theme:?} 不得引入主题外颜色"
            );
        }
        assert_eq!(diff_line_color(GuiTheme::WhcodeNight, '+'), night.0);
        assert_eq!(diff_line_color(GuiTheme::WhcodeNight, '-'), night.1);
        assert_eq!(
            diff_line_color(GuiTheme::WhcodeNight, ' '),
            GuiTheme::WhcodeNight.colors().1
        );
    }

    /// T446 G3-04：diff 视图折叠开关走消息更新，视图可构建；空 diff 仍是正确空态。
    #[test]
    fn diff_fold_toggle_updates_state_and_builds_view() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.view = ViewId::Diff;
        let _ = update(&mut state, Message::ToggleDiffFold);
        assert!(state.diff_expanded);
        let _ = update(&mut state, Message::ToggleDiffFold);
        assert!(!state.diff_expanded);
        let _element = view(&state);
    }

    /// T445／FR-816：UiPreferences 默认字号 100；合法区间 80..=160；越界校验显式失败。
    #[test]
    fn ui_preferences_font_scale_defaults_and_validates() {
        assert_eq!(UiPreferences::default().font_scale, 100, "默认字号 100");
        assert!(UiPreferences::font_scale_in_range(FONT_SCALE_MIN));
        assert!(UiPreferences::font_scale_in_range(FONT_SCALE_MAX));
        assert!(!UiPreferences::font_scale_in_range(FONT_SCALE_MIN - 1));
        assert!(!UiPreferences::font_scale_in_range(FONT_SCALE_MAX + 1));
        assert!(
            UiPreferences {
                theme: None,
                font_scale: 100
            }
            .validate()
            .is_ok()
        );
        assert!(
            UiPreferences {
                theme: None,
                font_scale: 79
            }
            .validate()
            .is_err()
        );
        assert!(
            UiPreferences {
                theme: None,
                font_scale: 161
            }
            .validate()
            .is_err()
        );
        // 夹紧用于按钮步进（加载路径不夹紧，越界必须报错）。
        assert_eq!(UiPreferences::clamp_font_scale(70), 80);
        assert_eq!(UiPreferences::clamp_font_scale(170), 160);
        assert_eq!(UiPreferences::clamp_font_scale(120), 120);
    }

    /// T445／FR-816：字号减／增／恢复默认走消息更新，夹在 80..=160，经
    /// SettingsStore 落盘；外观节可构建（字号控件与预览行）。
    #[test]
    fn font_scale_controls_adjust_clamp_persist_and_build_panel() {
        struct RecordingStore {
            saved: std::cell::RefCell<Option<UiPreferences>>,
        }
        impl SettingsStore for RecordingStore {
            fn load(&self) -> Result<UiPreferences, WhError> {
                Ok(UiPreferences::default())
            }
            fn save(&self, preferences: &UiPreferences) -> Result<(), WhError> {
                *self.saved.borrow_mut() = Some(*preferences);
                Ok(())
            }
        }

        // 全局渲染缩放与控件同测：同一进程级比例，串行断言避免多用例并行改写。
        assert_eq!(current_font_scale_percent(), 100, "默认不缩放");
        assert_eq!(scaled_size(14.0), 14.0);

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.panels_open = true;
        assert_eq!(state.font_scale, 100, "默认字号 100");
        let store = Rc::new(RecordingStore {
            saved: std::cell::RefCell::new(None),
        });
        let stored: Rc<dyn SettingsStore> = store.clone();
        state.settings = Some(stored);

        let _ = update(&mut state, Message::FontScaleIncrease);
        assert_eq!(state.font_scale, 110);
        assert_eq!(current_font_scale_percent(), 110, "消息同步全局比例");
        assert!((scaled_size(10.0) - 11.0).abs() < f32::EPSILON);
        assert_eq!(
            store.saved.borrow().as_ref().map(|prefs| prefs.font_scale),
            Some(110),
            "增大后立即落盘"
        );

        let _ = update(&mut state, Message::FontScaleDecrease);
        assert_eq!(state.font_scale, 100, "再减小回到 100");

        // 上限夹紧：160 再增仍是 160。
        state.font_scale = FONT_SCALE_MAX;
        let _ = update(&mut state, Message::FontScaleIncrease);
        assert_eq!(state.font_scale, FONT_SCALE_MAX);
        // 下限夹紧：80 再减仍是 80。
        state.font_scale = FONT_SCALE_MIN;
        let _ = update(&mut state, Message::FontScaleDecrease);
        assert_eq!(state.font_scale, FONT_SCALE_MIN);

        // 恢复默认=100，可撤销。
        state.font_scale = 140;
        let _ = update(&mut state, Message::FontScaleReset);
        assert_eq!(state.font_scale, 100);
        assert_eq!(
            store.saved.borrow().as_ref().map(|prefs| prefs.font_scale),
            Some(100),
            "恢复默认后落盘为 100"
        );

        // 外观节（字号控件所在）可构建，不 panic。
        let _element = panels_panel(&state);

        // 比例换算边界：150% 放大、80% 缩小；末尾复位，避免跨用例残留。
        set_font_scale_percent(150);
        assert!((scaled_size(14.0) - 21.0).abs() < f32::EPSILON, "150% 放大");
        set_font_scale_percent(FONT_SCALE_MIN);
        assert!((scaled_size(20.0) - 16.0).abs() < 0.001, "80% 缩小");
        set_font_scale_percent(FONT_SCALE_DEFAULT);
        assert_eq!(current_font_scale_percent(), 100);
    }

    /// T445／FR-816：Hook 节只读列出工作区 Hook 与信任态；空目录给出放置位置；
    /// 只展示、不执行、不注入正文（展示行不含命令）。
    #[test]
    fn hooks_section_lists_trust_state_and_placement_hint() {
        use whcode_app::hooks::{HookDefinition, HookEvent, HookRegistry};

        assert_eq!(
            MAX_HOOK_ROWS,
            whcode_app::hooks::MAX_HOOKS,
            "展示上限与注册上限同一口径（16）"
        );

        let mut registry = HookRegistry::new();
        registry
            .register(HookDefinition {
                id: "fmt".to_string(),
                event: HookEvent::PreTool,
                matcher: Some("write_file".to_string()),
                command: "cargo fmt --all".to_string(),
                script_sha256: None,
                script_problem: None,
            })
            .expect("注册 fmt");
        registry
            .register(HookDefinition {
                id: "audit".to_string(),
                event: HookEvent::SessionEnd,
                matcher: None,
                command: "echo audit".to_string(),
                script_sha256: None,
                script_problem: None,
            })
            .expect("注册 audit");
        registry.trust("fmt").expect("显式信任");

        // 信任态取自既有 ready 判定：已信任进 ready，未信任留在 untrusted。
        let rows = hook_status_rows(&registry);
        assert_eq!(rows.len(), 2, "注册序全量列出");
        assert_eq!(rows[0].id, "fmt");
        assert_eq!(rows[0].event, "pre_tool");
        assert!(rows[0].trusted, "显式信任后为已信任");
        assert_eq!(rows[1].id, "audit");
        assert_eq!(rows[1].event, "session_end");
        assert!(!rows[1].trusted, "未信任=待审批");
        assert!(
            rows.iter().all(|row| row.script_unbound),
            "命令式写法两条都视为未绑定入口脚本"
        );
        let mut bound = registry.clone();
        bound
            .register(HookDefinition {
                id: "bound".to_string(),
                event: HookEvent::PreTool,
                matcher: None,
                command: "./scripts/fmt.ps1".to_string(),
                script_sha256: None,
                script_problem: None,
            })
            .expect("注册 bound");
        let bound_row = hook_status_rows(&bound)
            .into_iter()
            .find(|row| row.id == "bound")
            .expect("含 bound 行");
        assert!(!bound_row.script_unbound, "相对脚本路径视为已绑定入口脚本");
        assert!(
            rows.iter()
                .all(|row| !row.id.contains("cargo") && !row.event.contains("cargo")),
            "展示行只含 ID／事件／信任态，不含命令正文"
        );

        struct StubHooks(Vec<HookStatusRow>);
        impl HooksSource for StubHooks {
            fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError> {
                Ok(self.0.clone())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.panels_open = true;

        // 未注入：显式“未接入”，不伪造空列表。
        let _ = update(&mut state, Message::HooksRefresh);
        assert!(state.hooks.is_none());
        assert!(state.hooks_status.is_some(), "未接入必须显式说明");

        // 注入只读行：仅更新展示状态，不执行任何 Hook（本用例没有执行器或线程）。
        state.hooks_source = Some(Rc::new(StubHooks(rows)));
        let _ = update(&mut state, Message::HooksRefresh);
        assert_eq!(state.hooks.as_ref().map(Vec::len), Some(2));
        assert!(state.hooks_status.is_none());
        let _ = panels_panel(&state);

        // 空目录：正确的空 + 放置位置提示（.whcode/hooks.json）。
        state.hooks_source = Some(Rc::new(StubHooks(Vec::new())));
        let _ = update(&mut state, Message::HooksRefresh);
        assert_eq!(state.hooks.as_ref().map(Vec::len), Some(0));
        let empty_hint = state.texts.resolve("gui.settings.hooks.empty");
        assert!(empty_hint.contains(".whcode/hooks.json"), "{empty_hint}");
        let _ = panels_panel(&state);
    }

    /// T449／FR-820：GUI 信任审批面板——待审批行给“信任”、已信任行给“撤销”，
    /// 变更经 `HooksSource` 写路径（此处为记录桩）并刷新；成功后展示随来源更新。
    /// 本用例不执行任何 Hook、不触库、不开线程。
    #[test]
    fn hook_trust_and_revoke_call_source_and_refresh() {
        use std::cell::RefCell;

        struct TrustStub {
            rows: RefCell<Vec<HookStatusRow>>,
        }
        impl HooksSource for TrustStub {
            fn hooks(&self) -> Result<Vec<HookStatusRow>, WhError> {
                Ok(self.rows.borrow().clone())
            }
            fn trust_hook(&self, id: &str) -> Result<(), WhError> {
                for row in self.rows.borrow_mut().iter_mut() {
                    if row.id == id {
                        row.trusted = true;
                    }
                }
                Ok(())
            }
            fn revoke_hook(&self, id: &str) -> Result<(), WhError> {
                for row in self.rows.borrow_mut().iter_mut() {
                    if row.id == id {
                        row.trusted = false;
                    }
                }
                Ok(())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.panels_open = true;
        state.hooks_source = Some(Rc::new(TrustStub {
            rows: RefCell::new(vec![HookStatusRow {
                id: "fmt".to_string(),
                event: "pre_tool".to_string(),
                trusted: false,
                script_unbound: true,
            }]),
        }));

        let _ = update(&mut state, Message::HooksRefresh);
        assert_eq!(
            state.hooks.as_ref().map(|rows| rows[0].trusted),
            Some(false),
            "初始为待审批"
        );

        // 信任：经来源写路径 → 刷新为已信任，面板可构建。
        let _ = update(&mut state, Message::HookTrust("fmt".to_string()));
        assert_eq!(
            state.hooks.as_ref().map(|rows| rows[0].trusted),
            Some(true),
            "信任后刷新为已信任"
        );
        let _ = panels_panel(&state);

        // 撤销：回到待审批。
        let _ = update(&mut state, Message::HookRevoke("fmt".to_string()));
        assert_eq!(
            state.hooks.as_ref().map(|rows| rows[0].trusted),
            Some(false),
            "撤销后回到待审批"
        );
        let _ = panels_panel(&state);
    }

    /// T450／FR-821：自动化任务节只读列出启用位与间隔等字段；空目录给出提示；
    /// 未注入显式“未接入”，不伪造空列表。本用例不触发任何调度或执行路径。
    #[test]
    fn automation_section_lists_task_state_without_prompt_body() {
        assert_eq!(
            MAX_AUTOMATION_ROWS,
            whcode_app::automation::MAX_TASKS,
            "展示上限与任务上限同一口径（16）"
        );

        let rows = vec![
            AutomationTaskRow {
                id: "nightly".to_string(),
                enabled: true,
                interval_ms: 3_000,
                idle_only: false,
                max_retries: 2,
                has_prompt: true,
            },
            AutomationTaskRow {
                id: "quiet".to_string(),
                enabled: false,
                interval_ms: 60_000,
                idle_only: true,
                max_retries: 3,
                has_prompt: false,
            },
        ];

        struct StubAutomation(Vec<AutomationTaskRow>);
        impl AutomationSource for StubAutomation {
            fn tasks(&self) -> Result<Vec<AutomationTaskRow>, WhError> {
                Ok(self.0.clone())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.panels_open = true;

        // 未注入：显式“未接入”，不伪造空列表。
        let _ = update(&mut state, Message::AutomationRefresh);
        assert!(state.automation_tasks.is_none());
        assert!(state.automation_status.is_some(), "未接入必须显式说明");

        // 注入只读行：仅更新展示状态（无执行器、无线程，不触发任何调度）。
        state.automation_source = Some(Rc::new(StubAutomation(rows)));
        let _ = update(&mut state, Message::AutomationRefresh);
        assert_eq!(state.automation_tasks.as_ref().map(Vec::len), Some(2));
        assert!(state.automation_status.is_none());
        assert!(state.automation_tasks.as_ref().unwrap()[0].enabled);
        assert_eq!(
            state.automation_tasks.as_ref().unwrap()[0].interval_ms,
            3_000
        );
        assert!(!state.automation_tasks.as_ref().unwrap()[1].enabled);
        assert!(state.automation_tasks.as_ref().unwrap()[1].idle_only);
        let _ = panels_panel(&state);

        // 空目录：正确的空 + 提示。
        state.automation_source = Some(Rc::new(StubAutomation(Vec::new())));
        let _ = update(&mut state, Message::AutomationRefresh);
        assert_eq!(state.automation_tasks.as_ref().map(Vec::len), Some(0));
        let empty_hint = state.texts.resolve("gui.settings.automation.empty");
        assert!(!empty_hint.is_empty(), "空目录须给出提示：{empty_hint}");
        let _ = panels_panel(&state);
    }

    /// 命中清空；turn 运行期间显式拒绝——不伪造“无命中”。
    /// 内容检索（T319／FR-780）：命中来自数据源且状态行给出计数；非法词/空词显式报错、
    /// 命中清空；turn 运行期间显式拒绝——不伪造“无命中”。
    #[test]
    fn content_search_uses_data_source_and_reports_errors() {
        struct SearchSource;
        impl ViewSource for SearchSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn content_search(
                &self,
                needle: &str,
                limit: usize,
            ) -> Result<Vec<whcode_app::ContentHit>, WhError> {
                let _ = limit;
                if needle == "坏词" {
                    return Err(WhError::invalid_state("搜索词超过 128 字符"));
                }
                Ok(vec![whcode_app::ContentHit {
                    session_id: "S-1".to_string(),
                    session_title: "检索会话".to_string(),
                    message_id: "M-1".to_string(),
                    role: "assistant".to_string(),
                    snippet: format!("…{needle}…"),
                }])
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(SearchSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);

        let _ = update(&mut state, Message::ContentSearchChanged("台账".into()));
        let _ = update(&mut state, Message::ContentSearchSubmit);
        assert_eq!(state.content_hits.len(), 1);
        assert_eq!(state.content_hits[0].session_id, "S-1");
        assert!(
            state
                .content_status
                .as_deref()
                .unwrap_or_default()
                .contains('1'),
            "状态行给出命中计数：{:?}",
            state.content_status
        );

        // 非法词：错误可见且命中清空（不是把错误画成“无命中”）。
        let _ = update(&mut state, Message::ContentSearchChanged("坏词".into()));
        let _ = update(&mut state, Message::ContentSearchSubmit);
        assert!(state.content_hits.is_empty());
        assert!(
            state
                .content_status
                .as_deref()
                .unwrap_or_default()
                .contains("128"),
            "{:?}",
            state.content_status
        );

        // 空词：显式提示，不触发数据源。
        let _ = update(&mut state, Message::ContentSearchChanged(String::new()));
        let _ = update(&mut state, Message::ContentSearchSubmit);
        assert!(
            state
                .content_status
                .as_deref()
                .unwrap_or_default()
                .contains("空"),
            "{:?}",
            state.content_status
        );

        // turn 运行期间：update 顶部冻结门拦截一切输入——状态与命中保持不变。
        let status_before = state.content_status.clone();
        let hits_before = state.content_hits.len();
        state.turn_running = true;
        let _ = update(&mut state, Message::ContentSearchChanged("台账".into()));
        let _ = update(&mut state, Message::ContentSearchSubmit);
        assert_eq!(state.content_status, status_before, "冻结期间状态不变");
        assert_eq!(state.content_hits.len(), hits_before);
        assert_eq!(
            state.content_query, "",
            "冻结门连输入更新一并拦截（既有口径）"
        );
    }

    /// B4 面板数据流（T258／FR-749／750／751）：打开时准备阶段取数；turn 运行中
    /// 拒绝打开（不阻塞界面）；撤销规则经命令门面执行，结果行可见。
    #[test]
    fn panels_open_fetch_and_revoke_rule() {
        struct StubSource;
        impl ViewSource for StubSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn panels(&self, _session: Option<&str>) -> PanelsSnapshot {
                let mut snapshot = PanelsSnapshot::default();
                snapshot.subagents.push(whcode_app::panels::SubagentRunRow {
                    exec_id: "TX-1".to_string(),
                    state: SubagentState::Ok,
                    output_summary: Some("子任务完成".to_string()),
                    termination: Some("model_finished".to_string()),
                    iterations: Some(2),
                    duration_ms: Some(42),
                    error_code: None,
                });
                snapshot.skills.push(whcode_app::panels::SkillRow {
                    name: "review".to_string(),
                    description: "评审".to_string(),
                    path: "/work/.whcode/skills/review/SKILL.md".to_string(),
                    issues: Vec::new(),
                });
                snapshot.mcp_configured = true;
                snapshot.mcp.push(whcode_app::panels::McpServerRow {
                    name: "local".to_string(),
                    transport: "stdio".to_string(),
                    enabled: true,
                    timeout_ms: 5_000,
                    max_output_bytes: 65_536,
                    status: McpStatus::Ok,
                    tools: vec!["search".to_string()],
                });
                snapshot
                    .rules
                    .push(whcode_app::approval_rules::ApprovalRuleView {
                        tool: "shell".to_string(),
                        rule: whcode_domain::approval::ApprovalRule::Deny,
                    });
                snapshot
            }
        }
        struct RecordingExecutor {
            calls: Rc<std::cell::RefCell<usize>>,
        }
        impl CommandExecutor for RecordingExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                *self.calls.borrow_mut() += 1;
                match command {
                    FrontendCommand::ApprovalRuleRevoke { tool, .. } => {
                        Ok(whcode_app::commands::CommandOutcome::ApprovalRuleRevoked {
                            tool,
                            removed: true,
                        })
                    }
                    FrontendCommand::DraftLoad { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    FrontendCommand::DraftSave { session_id, .. }
                    | FrontendCommand::DraftClear { session_id } => {
                        Ok(whcode_app::commands::CommandOutcome::Draft {
                            session_id,
                            body: None,
                        })
                    }
                    FrontendCommand::LayoutLoad => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    FrontendCommand::LayoutSave { .. } => {
                        Ok(whcode_app::commands::CommandOutcome::Layout(None))
                    }
                    _ => Err(WhError::invalid_state("测试不接受其他命令")),
                }
            }
        }
        let calls = Rc::new(std::cell::RefCell::new(0_usize));
        let source: Rc<dyn ViewSource> = Rc::new(StubSource);
        let executor: Rc<dyn CommandExecutor> = Rc::new(RecordingExecutor {
            calls: Rc::clone(&calls),
        });
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );

        // turn 运行中：取数冻结（连接锁由 turn 线程持有），面板保持关闭、不读数据。
        state.turn_running = true;
        let _ = update(&mut state, Message::TogglePanels);
        assert!(!state.panels_open);
        assert!(
            state.panels.subagents.is_empty(),
            "turn 运行中不得取面板数据"
        );
        state.turn_running = false;

        let _ = update(&mut state, Message::TogglePanels);
        assert!(state.panels_open);
        assert_eq!(state.panels.subagents.len(), 1);
        assert_eq!(state.panels.skills.len(), 1);
        assert_eq!(state.panels.mcp.len(), 1);
        assert_eq!(state.panels.rules.len(), 1);

        let _ = update(&mut state, Message::RevokeRule("shell".to_string()));
        assert_eq!(*calls.borrow(), 1, "撤销必须经命令门面");
        assert!(
            state
                .panel_status
                .as_deref()
                .is_some_and(|text| text.contains("shell"))
        );

        // turn 开始后可关闭（不触库），但不得重新打开取数。
        state.turn_running = true;
        let _ = update(&mut state, Message::TogglePanels);
        assert!(!state.panels_open);
        let _ = update(&mut state, Message::TogglePanels);
        assert!(!state.panels_open, "turn 运行中不得打开面板");
        state.turn_running = false;

        let _ = update(&mut state, Message::TogglePanels);
        assert!(state.panels_open);
        let _ = update(&mut state, Message::EscapeKey);
        assert!(!state.panels_open, "Esc 关闭面板");
    }

    /// B4 面板文案（T258／FR-749／750／751）：GUI 引用的每个键在十三套目录中
    /// 都必须是译文；回退成键名即失败。
    #[test]
    fn panel_texts_resolve_in_every_catalog() {
        const KEYS: &[&str] = &[
            "settings.panels.title",
            "settings.panels.open",
            "settings.panels.refresh",
            "settings.panels.empty",
            "settings.panels.subagents.title",
            "settings.panels.subagents.iterations",
            "settings.panels.skills.title",
            "settings.panels.skills.issues",
            "settings.panels.mcp.title",
            "settings.panels.mcp.unconfigured",
            "settings.panels.mcp.configured",
            "settings.panels.mcp.disabled",
            "settings.panels.mcp.observed_ok",
            "settings.panels.mcp.timeout",
            "settings.panels.mcp.tools",
            "settings.panels.rules.title",
            "settings.panels.rules.revoked",
            "settings.panels.rules.missing",
            "settings.panels.rules.failed",
            "settings.panels.state.running",
            "settings.panels.state.ok",
            "settings.panels.state.failed",
            "settings.approvals.empty",
            "settings.approvals.revoke",
            // ADR-092／FR-800 批 1：Spec 写面按钮（十三套目录均须有译文，不得回退键名）。
            "gui.op.spec.next",
            "gui.op.spec.force",
            // ADR-092／FR-800 批 2：运行时视图标题与写面按钮。
            "view.runtime",
            "gui.op.runtime.enable",
            "gui.op.runtime.disable",
            "gui.op.runtime.install",
            // ADR-092／FR-800 批 3：事件导出按钮与证书面板。
            "gui.op.export",
            "settings.panels.cert.title",
            "settings.panels.cert.modes",
            "settings.panels.cert.ca.write",
            "settings.panels.cert.ca.reset",
            "settings.panels.cert.regenerate",
            // T445／FR-816：设置面板快捷键清单标题。
            "settings.panels.shortcuts.title",
            // T445／FR-816：设置面板 Hook 节（标题／刷新／信任态／空态／未接入／失败／
            // 只读提示）——十三套目录均须有译文，不得回退键名。
            "gui.settings.hooks.title",
            "gui.settings.hooks.refresh",
            "gui.settings.hooks.failed",
            "gui.settings.hooks.no_source",
            "gui.settings.hooks.empty",
            "gui.settings.hooks.trusted",
            "gui.settings.hooks.pending",
            "gui.settings.hooks.hint",
            // FR-842／TB-19：未绑定入口脚本提示（十三套目录均须有译文）。
            "gui.settings.hooks.script_unbound",
            // 未绑定提示的绑定建议（CUI hook list 复用，十三套目录均须有译文）。
            "hook.script_unbound.advice",
        ];
        for (locale, _) in whcode_domain::i18n::BUILTIN_LOCALES {
            let texts = I18n::load(locale, whcode_domain::i18n::LocaleSource::Explicit);
            for key in KEYS {
                assert_ne!(texts.resolve(key), *key, "{locale} 缺 {key}");
            }
        }
    }

    /// ADR-092／FR-800 批 1：Spec 写面经按钮／键位入 GUI——正向（空输入沿后继、
    /// 带目标、reason 必填）、失败（空目标／空 reason 不执行）、键位门控（仅 Spec 视图）。
    /// 以命令记录断言门面形状；落库与审计由 whcode-app 单点保证，本端不伪造。
    #[test]
    fn spec_write_surfaces_positive_failure_and_key_gated() {
        use std::cell::RefCell;

        struct CaptureExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for CaptureExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command);
                Ok(whcode_app::commands::CommandOutcome::PlanSet(
                    whcode_app::PlanView {
                        active: false,
                        seq: None,
                    },
                ))
            }
        }
        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(CaptureExecutor {
            calls: Rc::clone(&calls),
        });
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );
        state.selected = Some(0);

        // 键位门控：非 Spec 视图按 n／F 不进入写模式。
        let _ = update(&mut state, Message::SelectView(ViewId::Events));
        let _ = update(&mut state, Message::Key('n'));
        assert!(state.op_mode.is_none(), "非 Spec 视图 n 不得触发写面");
        let _ = update(&mut state, Message::Key('F'));
        assert!(state.op_mode.is_none(), "非 Spec 视图 F 不得触发写面");

        // 正向 1：spec.next 空输入＝沿状态机后继（to=None）。
        let _ = update(&mut state, Message::SelectView(ViewId::Spec));
        let _ = update(&mut state, Message::Key('n'));
        assert!(matches!(state.op_mode, Some(OpMode::SpecNext)));
        let _ = update(&mut state, Message::OpConfirm);
        match calls.borrow().last().expect("next 应发命令") {
            FrontendCommand::SpecNext { to: None, .. } => {}
            other => panic!("空输入应发 to=None，实际 {other:?}"),
        }
        assert!(state.op_mode.is_none(), "成功后退出操作面板");

        // 正向 2：spec.next 带目标阶段（to=Some）。
        let _ = update(&mut state, Message::Key('n'));
        let _ = update(&mut state, Message::OpInputChanged("plan".into()));
        let _ = update(&mut state, Message::OpConfirm);
        match calls.borrow().last().expect("next 应发命令") {
            FrontendCommand::SpecNext { to: Some(to), .. } if to == "plan" => {}
            other => panic!("带目标应发 to=plan，实际 {other:?}"),
        }

        // 正向 3：spec.force-advance 两步——首步冻结目标、次步读 reason。
        let before = calls.borrow().len();
        let _ = update(&mut state, Message::Key('F'));
        assert!(matches!(
            state.op_mode,
            Some(OpMode::SpecForceAdvance { to: None })
        ));
        let _ = update(&mut state, Message::OpInputChanged(String::new()));
        let _ = update(&mut state, Message::OpPreview);
        assert!(
            state
                .op_feedback
                .as_deref()
                .unwrap_or_default()
                .contains("不能为空"),
            "空目标须显式拒绝：{:?}",
            state.op_feedback
        );
        assert_eq!(calls.borrow().len(), before, "空目标不得发命令");

        let _ = update(&mut state, Message::OpInputChanged("plan".into()));
        let _ = update(&mut state, Message::OpPreview);
        assert!(matches!(
            state.op_mode,
            Some(OpMode::SpecForceAdvance { to: Some(_) })
        ));
        let _ = update(&mut state, Message::OpInputChanged(String::new()));
        let _ = update(&mut state, Message::OpConfirm);
        assert_eq!(calls.borrow().len(), before, "空 reason 不得发命令");
        assert!(
            state
                .op_feedback
                .as_deref()
                .unwrap_or_default()
                .contains("理由"),
            "空 reason 须显式拒绝：{:?}",
            state.op_feedback
        );

        let _ = update(&mut state, Message::OpInputChanged("人工放行".into()));
        let _ = update(&mut state, Message::OpConfirm);
        match calls.borrow().last().expect("force 应发命令") {
            FrontendCommand::SpecForceAdvance { to, reason, .. } => {
                assert_eq!(to, "plan");
                assert_eq!(reason, "人工放行");
            }
            other => panic!("force 形状不符：{other:?}"),
        }
    }

    /// ADR-092／FR-800 批 2：运行时视图——清单按需读取（probe=false）、选中读状态、
    /// 三写面经门面（enable/disable/install），install 三段解析与失败路径不执行。
    #[test]
    fn runtime_view_reads_and_write_surfaces_positive_failure() {
        use std::cell::RefCell;

        struct RuntimeSource;
        impl ViewSource for RuntimeSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn runtime_entries(&self) -> Vec<whcode_app::runtime_mgmt::RuntimeEntry> {
                vec![whcode_app::runtime_mgmt::RuntimeEntry {
                    name: "python".to_string(),
                    capability: "restricted",
                    available: None, // 界面口径不探测
                    unsupported: vec![],
                    default_enabled: false,
                    enable_requirement: "需显式 opt-in",
                }]
            }
            fn runtime_status_view(
                &self,
                name: &str,
            ) -> Result<whcode_app::runtime_mgmt::RuntimeStatusView, WhError> {
                if name != "python" {
                    return Err(WhError::invalid_state("未登记运行时"));
                }
                Ok(whcode_app::runtime_mgmt::RuntimeStatusView {
                    schema_version: whcode_domain::SCHEMA_VERSION,
                    name: name.to_string(),
                    capability: "restricted",
                    available: None,
                    unsupported: vec![],
                    enabled: false,
                    version: String::new(),
                    payload_path: None,
                    default_enabled: false,
                    enable_requirement: "需显式 opt-in".to_string(),
                })
            }
        }
        struct CaptureExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for CaptureExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command);
                Ok(whcode_app::commands::CommandOutcome::RuntimeStatus(
                    whcode_app::runtime_mgmt::RuntimeStatusView {
                        schema_version: whcode_domain::SCHEMA_VERSION,
                        name: "python".to_string(),
                        capability: "restricted",
                        available: None,
                        unsupported: vec![],
                        enabled: true,
                        version: "3.12".to_string(),
                        payload_path: None,
                        default_enabled: false,
                        enable_requirement: "需显式 opt-in".to_string(),
                    },
                ))
            }
        }

        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(CaptureExecutor {
            calls: Rc::clone(&calls),
        });
        let source: Rc<dyn ViewSource> = Rc::new(RuntimeSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );

        // 正向：切到运行时视图，清单按需读取；选中行读状态（probe=false）。
        let _ = update(&mut state, Message::SelectView(ViewId::Runtime));
        assert_eq!(state.runtime_entries.as_ref().map(Vec::len), Some(1));
        assert!(state.runtime_status.is_none(), "未选中不得伪造状态");
        let _ = update(&mut state, Message::RuntimeSelect(0));
        assert_eq!(state.runtime_selected, Some(0));
        assert_eq!(
            state.runtime_status.as_ref().map(|v| v.name.as_str()),
            Some("python")
        );
        assert!(
            state
                .runtime_status
                .as_ref()
                .is_some_and(|v| v.available.is_none())
        );

        // 正向：enable / disable 经门面（name 由选中行冻结）。
        let _ = update(
            &mut state,
            Message::OpStart(OpMode::RuntimeEnable {
                name: "python".into(),
            }),
        );
        let _ = update(&mut state, Message::OpConfirm);
        assert!(
            matches!(calls.borrow().last(), Some(FrontendCommand::RuntimeEnable { name, .. }) if name == "python")
        );
        let _ = update(
            &mut state,
            Message::OpStart(OpMode::RuntimeDisable {
                name: "python".into(),
            }),
        );
        let _ = update(&mut state, Message::OpConfirm);
        assert!(
            matches!(calls.borrow().last(), Some(FrontendCommand::RuntimeDisable { name, .. }) if name == "python")
        );

        // 失败路径：install 三段不足不发命令，且反馈可见。
        let before = calls.borrow().len();
        let _ = update(
            &mut state,
            Message::OpStart(OpMode::RuntimeInstall {
                name: "python".into(),
            }),
        );
        let _ = update(&mut state, Message::OpInputChanged("3.12|abc".into()));
        let _ = update(&mut state, Message::OpConfirm);
        assert_eq!(calls.borrow().len(), before, "install 段数不足不得发命令");
        assert!(
            state
                .op_feedback
                .as_deref()
                .unwrap_or_default()
                .contains("版本"),
            "{:?}",
            state.op_feedback
        );

        // 正向：install 三段完整，本地路径原样传递（不联网）。
        let _ = update(
            &mut state,
            Message::OpInputChanged("3.12|abc|C:/tmp/payload.bin".into()),
        );
        let _ = update(&mut state, Message::OpConfirm);
        match calls.borrow().last().expect("install 应发命令") {
            FrontendCommand::RuntimeInstall {
                name,
                version,
                hash,
                payload,
                ..
            } => {
                assert_eq!(name, "python");
                assert_eq!(version, "3.12");
                assert_eq!(hash, "abc");
                assert_eq!(payload.to_string_lossy(), "C:/tmp/payload.bin");
            }
            other => panic!("install 形状不符：{other:?}"),
        }

        // 失败路径：未登记运行时状态读取显式错误，不伪造启用。
        let err = state.source.runtime_status_view("nope");
        assert!(err.is_err(), "未登记运行时必须报错");
    }

    /// ADR-092／FR-800 批 3：证书面——读状态不含私钥、写经门面（降档确认），
    /// 私钥上传不在 GUI（OpMode 无 WriteServer 变体）。
    #[test]
    fn cert_panel_reads_public_state_and_write_requires_confirm() {
        use std::cell::RefCell;

        struct CertSource;
        impl ViewSource for CertSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn tls_status(&self) -> Result<whcode_domain::TlsStatus, WhError> {
                Ok(whcode_domain::TlsStatus {
                    schema_version: whcode_domain::SETTINGS_SCHEMA_VERSION,
                    outbound: whcode_domain::OutboundStatus {
                        mode: whcode_domain::TrustMode::Builtin,
                        source: "builtin".to_string(),
                        builtin: None,
                        extra: None,
                        system_root_count: None,
                        effective_root_count: Some(0),
                    },
                    inbound: whcode_domain::ServerCertStatus {
                        mode: whcode_domain::InboundMode::Builtin,
                        cert_present: true,
                        key_present: true, // 只报存在性，不含内容
                        subject: None,
                        sans: vec![],
                        not_before: None,
                        not_after: None,
                        sha256: None,
                        days_remaining: None,
                    },
                    restart_required: false,
                    notes: vec![],
                })
            }
        }
        struct CaptureExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for CaptureExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command);
                Err(WhError::invalid_state("测试执行器不落证书文件"))
            }
        }

        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(CaptureExecutor {
            calls: Rc::clone(&calls),
        });
        let source: Rc<dyn ViewSource> = Rc::new(CertSource);
        let mut state = State::new(
            source,
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );

        // 正向：刷新面板时读证书状态（不含私钥内容）。
        let _ = update(&mut state, Message::RefreshPanels);
        assert!(state.tls_status.is_some(), "证书状态应已读取");
        assert!(
            state
                .tls_status
                .as_ref()
                .is_some_and(|v| v.inbound.key_present)
        );

        // 失败路径：降档到 off 未确认不得发命令。
        let _ = update(
            &mut state,
            Message::OpStart(OpMode::CertWrite(CertWriteUiAction::SetModes)),
        );
        let _ = update(
            &mut state,
            Message::OpInputChanged("builtin|off|false".into()),
        );
        let _ = update(&mut state, Message::OpConfirm);
        assert!(calls.borrow().is_empty(), "未确认的降档不得发命令");
        assert!(
            state
                .op_feedback
                .as_deref()
                .unwrap_or_default()
                .contains("确认"),
            "{:?}",
            state.op_feedback
        );

        // 正向：显式确认后发 SetModes 命令。
        let _ = update(
            &mut state,
            Message::OpInputChanged("builtin|off|true".into()),
        );
        let _ = update(&mut state, Message::OpConfirm);
        match calls.borrow().last().expect("确认后应发命令") {
            FrontendCommand::CertWrite(whcode_app::commands::CertWriteAction::SetModes {
                inbound,
                confirm,
                ..
            }) => {
                assert_eq!(*inbound, whcode_domain::InboundMode::Off);
                assert!(*confirm);
            }
            other => panic!("证书写形状不符：{other:?}"),
        }

        // 空数据源：证书状态不伪造（保持 None）。
        let empty: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut empty_state = State::new(empty, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(&mut empty_state, Message::RefreshPanels);
        assert!(
            empty_state.tls_status.is_none(),
            "不支持的数据源不得伪造证书状态"
        );
    }

    /// ADR-091／FR-799：GUI 读面详情（events.show / spec.*）——正向、失败、有界、
    /// 键位门控。数据源默认不支持时显式说明，不伪造空结果。
    #[test]
    fn read_detail_surfaces_positive_failure_bounded_and_key_gated() {
        struct DetailSource {
            long: bool,
            fail: bool,
        }
        impl ViewSource for DetailSource {
            fn snapshot(&self, view: ViewId, session: Option<&str>) -> ViewSnapshot {
                let mut snapshot = ViewSnapshot::empty(view);
                if view == ViewId::Sessions {
                    snapshot.sessions = vec![ViewSessionRow {
                        id: "S-1".to_string(),
                        title: "详情测试".to_string(),
                        stage: "specify".to_string(),
                        status: "active".to_string(),
                        archived: false,
                        created_at_ms: 1,
                        last_active_at_ms: 1,
                        pinned: false,
                        unread: 0,
                        tasks_total: 0,
                        tasks_active: 0,
                    }];
                }
                if view == ViewId::Events {
                    snapshot.events.push(whcode_app::view_source::EventRow {
                        seq: 7,
                        kind: "session.new".to_string(),
                        summary: "会话创建".to_string(),
                    });
                }
                let _ = session;
                snapshot
            }
            fn event_detail(&self, event_id: &str) -> Result<String, WhError> {
                if self.fail {
                    return Err(WhError::new(
                        whcode_domain::ErrorCode::NotFound,
                        "事件不存在",
                    ));
                }
                Ok(if self.long {
                    "长".repeat(READ_DETAIL_TEXT_MAX + 50)
                } else {
                    format!("事件详情 {event_id}")
                })
            }
            fn spec_gate_summary(&self, session: &str, kind: &str) -> Result<String, WhError> {
                if self.fail {
                    return Err(WhError::new(
                        whcode_domain::ErrorCode::InvalidState,
                        "产物读取失败",
                    ));
                }
                Ok(format!("{session}/{kind} 摘要"))
            }
        }

        // 正向：事件详情与三类门禁摘要可读。
        let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
            long: false,
            fail: false,
        });
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.selected = Some(0);
        let _ = update(&mut state, Message::SelectView(ViewId::Events));
        let _ = update(&mut state, Message::EventDetail(0));
        assert_eq!(state.event_selected, Some(0));
        assert!(state.event_detail.as_deref().unwrap().contains("E-7"));
        for kind in ["validate", "analyze", "converge"] {
            let _ = update(&mut state, Message::SpecGate(kind));
            assert!(state.spec_summary.as_deref().unwrap().contains(kind));
        }

        // 失败路径：错误显式说明，不伪造空。
        let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
            long: false,
            fail: true,
        });
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.selected = Some(0);
        let _ = update(&mut state, Message::SelectView(ViewId::Events));
        let _ = update(&mut state, Message::EventDetail(0));
        assert!(state.event_detail.as_deref().unwrap().contains("失败"));
        let _ = update(&mut state, Message::SpecGate("validate"));
        assert!(state.spec_summary.as_deref().unwrap().contains("失败"));

        // 有界：超 200 字符按字符边界截断并注明。
        let source: Rc<dyn ViewSource> = Rc::new(DetailSource {
            long: true,
            fail: false,
        });
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(&mut state, Message::SelectView(ViewId::Events));
        let _ = update(&mut state, Message::EventDetail(0));
        let detail = state.event_detail.as_deref().unwrap();
        assert!(detail.contains("已截断"), "超限必须注明截断");
        assert!(detail.chars().count() <= READ_DETAIL_TEXT_MAX + 10);

        // 无数据源：event_detail 默认返回 not_supported，显式说明。
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(&mut state, Message::EventDetail(0));
        assert!(state.event_detail.is_some(), "失败也要写状态，不留空");
    }

    /// ADR-091／FR-799：键位门控——e 仅 Events 视图、v/z/o 仅 Spec 视图生效；
    /// 其他视图的同类字符键不改变详情状态。
    #[test]
    fn read_detail_keys_are_view_gated() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        // 会话视图下按 e / v / z / o 均不改变详情字段。
        for key in ['e', 'v', 'z', 'o'] {
            let _ = update(&mut state, Message::Key(key));
        }
        assert!(state.event_detail.is_none());
        assert!(state.spec_summary.is_none());
        // 切到 Events 视图后 e 生效（默认选中 0）。
        let _ = update(&mut state, Message::SelectView(ViewId::Events));
        let _ = update(&mut state, Message::Key('e'));
        assert!(state.event_detail.is_some(), "Events 视图 e 必须触发详情");
        // 切到 Spec 视图后 v/z/o 生效。
        let _ = update(&mut state, Message::SelectView(ViewId::Spec));
        let _ = update(&mut state, Message::Key('v'));
        assert!(state.spec_summary.is_some(), "Spec 视图 v 必须触发门禁摘要");
    }

    /// T444／FR-815：Cmd／Ctrl+K 打开面板，过滤与范围筛选作用于注册表，Enter 执行走
    /// 与菜单同一消息（视图切换），Esc 只关面板不退出。
    #[test]
    fn palette_opens_filters_and_executes_via_menu_messages() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let open = palette::Shortcut::parse("primary+k").expect("默认面板快捷键");
        let _ = update(&mut state, Message::Shortcut(open));
        assert!(state.palette.open, "Ctrl/Cmd+K 必须打开面板");
        assert!(state.palette.query.is_empty(), "打开时查询清空");

        // 别名过滤（中文别名在中文文本层下同样命中）。
        let _ = update(&mut state, Message::PaletteQueryChanged("刷新".to_string()));
        let visible = state.palette_visible();
        assert_eq!(visible.len(), 1);
        match &visible[0] {
            PaletteEntry::Action(action) => assert_eq!(action.id, "panel.refresh"),
            other => panic!("应为命令条目：{other:?}"),
        }

        // 范围过滤：切到导航后只剩导航类命令。
        let _ = update(
            &mut state,
            Message::PaletteScope(palette::Scope::Source(palette::Source::Navigation)),
        );
        let _ = update(&mut state, Message::PaletteQueryChanged(String::new()));
        assert!(state.palette_visible().iter().all(|entry| matches!(
            entry,
            PaletteEntry::Action(action) if action.source == palette::Source::Navigation
        )));

        // Enter 执行选中项：导航首项是会话视图——与菜单同一 Message 路径。
        state.palette.selected = 0;
        let _ = update(&mut state, Message::PaletteConfirm);
        assert!(!state.palette.open, "执行后面板关闭");
        assert_eq!(state.view, ViewId::Sessions);

        // Esc：只关面板（不触发退出分支）。
        let _ = update(&mut state, Message::Shortcut(open));
        assert!(state.palette.open);
        let _ = update(&mut state, Message::EscapeKey);
        assert!(!state.palette.open);

        // 关闭态 Enter 是 no-op（不误执行任何命令）。
        let _ = update(&mut state, Message::PaletteConfirm);
        assert_eq!(state.view, ViewId::Sessions);
    }

    /// T444／FR-815：同一快捷键绑定到多个动作时，冲突显式提示且按该键不执行任何动作。
    #[test]
    fn palette_conflict_is_surfaced_and_not_executed() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.set_shortcuts(&[
            ("theme.cycle".to_string(), "primary+k".to_string()),
            ("palette.open".to_string(), "primary+k".to_string()),
        ]);
        assert_eq!(state.bindings.conflicts.len(), 1, "冲突必须被检测");
        assert!(state.palette_conflicts_text().is_some(), "冲突提示必须可见");
        let shortcut = palette::Shortcut::parse("primary+k").expect("解析");
        let _ = update(&mut state, Message::Shortcut(shortcut));
        assert!(!state.palette.open, "冲突快捷键不得执行任一动作");
        assert!(state.palette_notice.is_some(), "冲突必须显式提示");

        // 合法覆盖生效（不再是冲突）：面板可打开。
        state.set_shortcuts(&[("palette.open".to_string(), "primary+shift+p".to_string())]);
        assert!(state.bindings.conflicts.is_empty());
        let rebound = palette::Shortcut::parse("primary+shift+p").expect("解析");
        let _ = update(&mut state, Message::Shortcut(rebound));
        assert!(state.palette.open, "覆盖后的快捷键必须生效");
    }

    /// T444／FR-815：面板打开时构造视图不 panic（覆盖层与结果窗口化），空结果走
    /// 正确的空文案而不是错误。
    #[test]
    fn palette_view_builds_with_empty_results() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let open = palette::Shortcut::parse("primary+k").expect("解析");
        let _ = update(&mut state, Message::Shortcut(open));
        let _ = update(
            &mut state,
            Message::PaletteQueryChanged("不存在的命令词".to_string()),
        );
        assert!(state.palette_visible().is_empty());
        let _element = view(&state);
    }

    /// T444 续／FR-815：`#` 检索任务、`@` 检索文件；有界，来源缺失时是正确的空。
    #[test]
    fn palette_searches_tasks_and_files_by_prefix() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.snapshot.tasks = vec![
            ViewTaskRow {
                id: "T-1".to_string(),
                title: "构建".to_string(),
                status: "pending".to_string(),
                retry_count: 0,
                parent_id: None,
                updated_at_ms: 0,
            },
            ViewTaskRow {
                id: "T-2".to_string(),
                title: "测试".to_string(),
                status: "ready".to_string(),
                retry_count: 0,
                parent_id: None,
                updated_at_ms: 0,
            },
        ];
        state.palette.open();
        state.palette.set_query("#测试".to_string());
        let visible = state.palette_visible();
        assert_eq!(visible.len(), 1);
        match &visible[0] {
            PaletteEntry::Task { label } => assert!(label.contains("T-2"), "{label}"),
            other => panic!("应为任务条目：{other:?}"),
        }
        // 选中任务后确认：跳到任务视图。
        state.palette.selected = 0;
        let _ = update(&mut state, Message::PaletteConfirm);
        assert_eq!(state.view, ViewId::Tasks);

        // 无文件来源：正确的空，不是错误。
        state.palette.open();
        state.palette.set_query("@main".to_string());
        assert!(state.palette_visible().is_empty(), "无文件索引时返回空");
        // 有来源时按子串检索，选中后插入 @ 路径并回到对话视图。
        struct FakeIndex;
        impl FileIndex for FakeIndex {
            fn files(&self, needle: &str, limit: usize) -> Vec<String> {
                vec!["src/main.rs".to_string()]
                    .into_iter()
                    .filter(|path| path.contains(needle))
                    .take(limit)
                    .collect()
            }
        }
        state.file_index = Some(Rc::new(FakeIndex));
        let visible = state.palette_visible();
        assert_eq!(visible.len(), 1);
        assert!(matches!(&visible[0], PaletteEntry::File { path } if path == "src/main.rs"));
        state.palette.selected = 0;
        let _ = update(&mut state, Message::PaletteConfirm);
        let mentions_file = state.chat_input.contains("@src/main.rs");
        assert!(mentions_file, "确认文件候选必须写入 @ 引用");
        assert_eq!(state.view, ViewId::Chat);
    }

    /// T442：任务分组按状态稳定序排列；未知状态并入末组；下标保留原始次序
    /// （行内 retry／abort 仍按原索引执行）。
    #[test]
    fn task_grouping_is_stable_and_keeps_original_indexes() {
        let task = |id: &str, status: &str| ViewTaskRow {
            id: id.to_string(),
            title: format!("任务 {id}"),
            status: status.to_string(),
            retry_count: 0,
            parent_id: None,
            updated_at_ms: 0,
        };
        let tasks = vec![
            task("T-3", "completed"),
            task("T-1", "running"),
            task("T-5", "weird"),
            task("T-2", "blocked"),
            task("T-4", "running"),
        ];
        let groups = grouped_task_indexes(&tasks);
        let order: Vec<&str> = groups.iter().map(|(status, _)| status.as_str()).collect();
        assert_eq!(order, vec!["running", "blocked", "completed", "weird"]);
        assert_eq!(groups[0].1, vec![1, 4], "组内保留原始下标与顺序");
        assert_eq!(groups[1].1, vec![3]);
        assert_eq!(groups[2].1, vec![0]);
        assert_eq!(groups[3].1, vec![2], "未知状态不丢弃");
        // 空列表：空分组（正确的空，不伪造分组标题）。
        assert!(grouped_task_indexes(&[]).is_empty());

        // 视图构建冒烟：Tasks 视图按分组渲染，不 panic。
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.view = ViewId::Tasks;
        state.snapshot.tasks = tasks;
        let _element = view(&state);
    }

    /// T446／FR-817：预览入口走同一文件候选源；成功显示有界正文，失败显式报错；
    /// 未注入预览器时显式提示而不是打开必然失败的面板。
    #[test]
    fn file_preview_flow_is_explicit_and_native() {
        struct StubIndex;
        impl FileIndex for StubIndex {
            fn files(&self, _needle: &str, _limit: usize) -> Vec<String> {
                vec!["src/main.rs".to_string()]
            }
        }
        struct StubPreviewer {
            fail: bool,
        }
        impl FilePreviewer for StubPreviewer {
            fn preview(
                &self,
                relative_path: &str,
                _max_bytes: usize,
            ) -> Result<FilePreview, WhError> {
                if self.fail {
                    return Err(WhError::invalid_state("预览路径越出工作区根"));
                }
                Ok(FilePreview {
                    path: relative_path.to_string(),
                    kind: PreviewKind::Text,
                    content: "fn main() {}".to_string(),
                    truncated: false,
                })
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        // 未接入：显式提示，不打开面板。
        let _ = update(&mut state, Message::OpenPreviewPicker);
        assert!(state.file_picker.is_none());
        assert!(state.op_feedback.is_some(), "未接入必须显式提示");

        let mut state = State::new(
            Rc::new(whcode_app::view_source::EmptyViewSource),
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            None,
        );
        state.file_index = Some(Rc::new(StubIndex));
        state.file_previewer = Some(Rc::new(StubPreviewer { fail: false }));
        let _ = update(&mut state, Message::OpenPreviewPicker);
        assert!(state.file_picker.is_some(), "预览入口复用候选面板");
        assert_eq!(state.file_picker_mode, FilePickerMode::Preview);
        let _ = update(&mut state, Message::InsertFile("src/main.rs".to_string()));
        assert!(state.file_picker.is_none(), "选中后关闭候选面板");
        let preview_path = state.preview.as_ref().map(|preview| preview.path.clone());
        let preview_has_body = state
            .preview
            .as_ref()
            .is_some_and(|preview| preview.content.contains("fn main"));
        assert_eq!(preview_path.as_deref(), Some("src/main.rs"));
        assert!(preview_has_body);
        assert!(state.chat_input.is_empty(), "预览不得写入提示词");
        {
            // 视图借用 state；先释放再继续改状态（后续还要测失败路径）。
            let _element = view(&state);
        }
        let _ = update(&mut state, Message::ClosePreview);
        assert!(state.preview.is_none());

        // 失败路径：显式错误行，preview 保持空（不显示空内容冒充成功）。
        state.file_previewer = Some(Rc::new(StubPreviewer { fail: true }));
        let _ = update(&mut state, Message::OpenPreviewPicker);
        let _ = update(&mut state, Message::InsertFile("src/main.rs".to_string()));
        assert!(state.preview.is_none());
        assert!(state.preview_status.is_some(), "失败必须显式可见");
        let _element = view(&state);
    }

    /// T463／FR-833：附件数量受 `MAX_ATTACHMENTS` 约束；添加第 11 个被拒且计数不变，
    /// 并给出可读反馈。
    #[test]
    fn attachment_limit_rejects_eleventh_and_keeps_count() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        for i in 0..whcode_app::media::MAX_ATTACHMENTS {
            let _ = update(
                &mut state,
                Message::AttachmentAdd(format!("src/file{i}.txt")),
            );
        }
        assert_eq!(
            state.attachments.len(),
            whcode_app::media::MAX_ATTACHMENTS,
            "上限内逐个加入"
        );
        let _ = update(
            &mut state,
            Message::AttachmentAdd("src/overflow.txt".to_string()),
        );
        assert_eq!(
            state.attachments.len(),
            whcode_app::media::MAX_ATTACHMENTS,
            "超限后计数不变"
        );
        assert!(state.attachment_feedback.is_some(), "超限必须给可读反馈");
    }

    /// T463／FR-833：移除附件后计数下降，且视图仍可构建（不 panic）。
    #[test]
    fn attachment_remove_lowers_count_and_view_builds() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(
            &mut state,
            Message::AttachmentAdd("src/main.rs".to_string()),
        );
        let _ = update(
            &mut state,
            Message::AttachmentAdd("docs/spec.pdf".to_string()),
        );
        assert_eq!(state.attachments.len(), 2, "两个不同路径均加入");
        let _ = update(&mut state, Message::AttachmentRemove(0));
        assert_eq!(state.attachments.len(), 1, "移除后计数下降");
        let _ = view(&state);
    }

    /// T463／FR-833：拖拽文件按工作区根归一为相对路径；越界与未注入根时显式拒绝。
    #[test]
    fn dropped_attachment_relativizes_and_rejects_outside() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let root = std::env::temp_dir().join(format!("whcode-gui-drop-{}", std::process::id()));
        state.workspace_root = Some(root.clone());
        let _ = update(
            &mut state,
            Message::AttachmentDropped(root.join("src").join("main.rs")),
        );
        assert_eq!(state.attachments.len(), 1);
        assert_eq!(state.attachments[0].name, "src/main.rs", "归一为相对路径");
        // 重复拖拽同一文件不改变计数。
        let _ = update(
            &mut state,
            Message::AttachmentDropped(root.join("src").join("main.rs")),
        );
        assert_eq!(state.attachments.len(), 1);
        // 工作区外的绝对路径显式拒绝且不加入。
        let outside = std::env::temp_dir().join(format!(
            "whcode-gui-drop-outside-{}.txt",
            std::process::id()
        ));
        let _ = update(&mut state, Message::AttachmentDropped(outside));
        assert_eq!(state.attachments.len(), 1);
        assert!(state.attachment_feedback.is_some(), "越界必须可读反馈");
        // 未注入工作区根：同样显式拒绝，不猜目录。
        state.workspace_root = None;
        let _ = update(
            &mut state,
            Message::AttachmentDropped(root.join("docs").join("spec.md")),
        );
        assert_eq!(state.attachments.len(), 1);
        assert!(state.attachment_feedback.is_some(), "未注入根必须可读反馈");
    }

    /// T463／FR-833：附件标签按落点路由到只读预览；不可预览类型与未接入预览器显式反馈。
    #[test]
    fn attachment_preview_routes_and_feedback_on_unsupported() {
        struct AnyPreviewer;
        impl FilePreviewer for AnyPreviewer {
            fn preview(
                &self,
                relative_path: &str,
                _max_bytes: usize,
            ) -> Result<FilePreview, WhError> {
                Ok(FilePreview {
                    path: relative_path.to_string(),
                    kind: PreviewKind::Text,
                    content: "body".to_string(),
                    truncated: false,
                })
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.file_previewer = Some(Rc::new(AnyPreviewer));
        let _ = update(
            &mut state,
            Message::AttachmentAdd("src/main.rs".to_string()),
        );
        let _ = update(
            &mut state,
            Message::AttachmentAdd("archive.zip".to_string()),
        );
        assert_eq!(state.attachments.len(), 2);
        // 文本进只读预览。
        let _ = update(&mut state, Message::AttachmentPreview(0));
        assert_eq!(
            state.preview.as_ref().map(|preview| preview.path.as_str()),
            Some("src/main.rs")
        );
        assert!(state.attachment_feedback.is_none());
        // 不可预览类型：不开面板、给出显式反馈。
        let _ = update(&mut state, Message::AttachmentPreview(1));
        assert!(state.attachment_feedback.is_some(), "不可预览必须显式反馈");
        // 未接入预览器：同样显式反馈，不静默。
        state.file_previewer = None;
        let _ = update(&mut state, Message::AttachmentPreview(0));
        assert!(state.attachment_feedback.is_some(), "未接入必须显式反馈");
        let _ = view(&state);
    }

    /// T446 G3-03：二进制预览不内嵌渲染、显式提示与“系统打开”入口；打开失败显式可见；
    /// 默认 `open` 拒绝在未接入时可见。
    #[test]
    fn binary_preview_shows_hint_and_open_path() {
        struct BinaryPreviewer;
        impl FilePreviewer for BinaryPreviewer {
            fn preview(
                &self,
                relative_path: &str,
                _max_bytes: usize,
            ) -> Result<FilePreview, WhError> {
                Ok(FilePreview {
                    path: relative_path.to_string(),
                    kind: PreviewKind::Document,
                    content: String::new(),
                    truncated: false,
                })
            }
        }
        struct NoopOpener;
        impl FilePreviewer for NoopOpener {
            fn preview(
                &self,
                _relative_path: &str,
                _max_bytes: usize,
            ) -> Result<FilePreview, WhError> {
                Ok(FilePreview {
                    path: "x.png".to_string(),
                    kind: PreviewKind::Image,
                    content: String::new(),
                    truncated: false,
                })
            }
        }
        struct StubIndex;
        impl FileIndex for StubIndex {
            fn files(&self, _needle: &str, _limit: usize) -> Vec<String> {
                vec!["deck.pptx".to_string()]
            }
        }
        // 二进制：显示类型提示与打开按钮。
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.file_index = Some(Rc::new(StubIndex));
        state.file_previewer = Some(Rc::new(BinaryPreviewer));
        let _ = update(&mut state, Message::OpenPreviewPicker);
        let _ = update(&mut state, Message::InsertFile("deck.pptx".to_string()));
        assert_eq!(
            state.preview.as_ref().map(|p| p.kind),
            Some(PreviewKind::Document)
        );
        {
            let _element = view(&state);
        }

        // 打开失败显式可见。
        let _ = update(&mut state, Message::PreviewOpen);
        assert!(state.preview_status.is_some(), "打开失败必须显式可见");

        // 未接入预览器时打开显式提示。
        let mut state = State::new(
            Rc::new(whcode_app::view_source::EmptyViewSource),
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            None,
        );
        let _ = update(&mut state, Message::PreviewOpen);
        assert!(state.preview_status.is_some());
        // 默认实现拒绝：显式错误（NoopOpener 未覆盖 open）。
        state.file_previewer = Some(Rc::new(NoopOpener));
        state.preview = Some(FilePreview {
            path: "x.png".to_string(),
            kind: PreviewKind::Image,
            content: String::new(),
            truncated: false,
        });
        state.preview_status = None;
        let _ = update(&mut state, Message::PreviewOpen);
        assert!(state.preview_status.is_some(), "未覆盖 open 必须显式拒绝");
    }

    /// T442／FR-813：切到 yolo 必须风险确认（确认前不执行、可取消）；切回 ask 直接执行。
    #[test]
    fn yolo_enable_requires_risk_confirmation() {
        use std::sync::Mutex;
        struct Recorder(Mutex<Vec<String>>);
        impl CommandExecutor for Recorder {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                let label = match command {
                    FrontendCommand::SessionPermissionModeSet { mode, .. } => {
                        format!("mode:{mode}")
                    }
                    _ => "other".to_string(),
                };
                self.0.lock().expect("锁").push(label);
                Ok(whcode_app::commands::CommandOutcome::PermissionModeSet(
                    whcode_app::PermissionModeView {
                        mode: "yolo".to_string(),
                        seq: Some(1),
                        yolo: true,
                    },
                ))
            }
        }
        let recorder = Rc::new(Recorder(Mutex::new(Vec::new())));
        let mut state = interactive_state(false);
        state.executor = Some(recorder.clone());

        // 输入 yolo：先进入风险确认，不执行。
        state.op_mode = Some(OpMode::SessionPermissionModeSet);
        state.op_input = "yolo".to_string();
        let _ = update(&mut state, Message::OpConfirm);
        assert!(state.yolo_pending, "启用 yolo 须进入风险确认");
        assert!(recorder.0.lock().expect("锁").is_empty(), "确认前不得执行");

        // 取消：保持原状。
        let _ = update(&mut state, Message::YoloEnableCancel);
        assert!(!state.yolo_pending);
        assert!(recorder.0.lock().expect("锁").is_empty());

        // 再次输入并确认：执行 yolo。
        state.op_mode = Some(OpMode::SessionPermissionModeSet);
        state.op_input = "yolo".to_string();
        let _ = update(&mut state, Message::OpConfirm);
        let _ = update(&mut state, Message::YoloEnableConfirm);
        assert!(!state.yolo_pending);
        assert_eq!(
            recorder.0.lock().expect("锁").last().map(String::as_str),
            Some("mode:yolo")
        );

        // 切回 ask：收紧权限，无需确认。
        state.op_mode = Some(OpMode::SessionPermissionModeSet);
        state.op_input = "ask".to_string();
        let _ = update(&mut state, Message::OpConfirm);
        assert!(!state.yolo_pending, "收紧权限不需确认");
        assert_eq!(
            recorder.0.lock().expect("锁").last().map(String::as_str),
            Some("mode:ask")
        );
    }

    /// T447／FR-818：`/goal` 不落模型；运行中入队并按提交顺序执行；队列满显式背压；
    /// 计划模式退出需人工确认（进入无需确认）。
    #[test]
    fn goal_commands_enqueue_in_order_and_plan_exit_requires_confirmation() {
        use std::sync::Mutex;
        struct Recorder(Mutex<Vec<String>>);
        impl CommandExecutor for Recorder {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                let label = match command {
                    FrontendCommand::GoalSet { text, .. } => format!("set:{text}"),
                    FrontendCommand::GoalResume { .. } => "resume".to_string(),
                    FrontendCommand::SessionPlanSet { active, .. } => format!("plan:{active}"),
                    _ => "other".to_string(),
                };
                self.0.lock().expect("锁").push(label);
                Ok(whcode_app::commands::CommandOutcome::Goal(
                    whcode_app::GoalView {
                        text: "goal".to_string(),
                        status: "active".to_string(),
                        seq: 1,
                        verify: None,
                    },
                ))
            }
        }
        let recorder = Rc::new(Recorder(Mutex::new(Vec::new())));
        let mut state = interactive_state(false);
        state.executor = Some(recorder.clone());
        state.turn_running = true;

        for input in ["/goal 完成 G4", "/target 替换目标", "/goal resume"] {
            state.chat_input = input.to_string();
            let _ = update(&mut state, Message::ChatSubmit);
        }
        assert_eq!(state.pending_goal.len(), 3, "运行中目标命令入队");
        assert!(
            recorder.0.lock().expect("锁").is_empty(),
            "运行中不得立即执行"
        );

        // 队列有界：第 9 条显式背压。
        for index in 0..6 {
            state.chat_input = format!("/goal 排队 {index}");
            let _ = update(&mut state, Message::ChatSubmit);
        }
        assert_eq!(state.pending_goal.len(), GOAL_QUEUE_CAPACITY);
        state.chat_input = "/goal 第九条".to_string();
        let _ = update(&mut state, Message::ChatSubmit);
        assert_eq!(
            state.pending_goal.len(),
            GOAL_QUEUE_CAPACITY,
            "满载不得丢弃已有条目"
        );
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|text| text.contains("队列已满") || text.contains("queue")),
            "满载必须显式提示：{:?}",
            state.chat_last
        );

        // 回合结束按 FIFO 执行（首 3 条 + 5 条）。
        let _ = update(&mut state, Message::ChatDone(Ok("done".to_string())));
        assert!(state.pending_goal.is_empty());
        let executed = recorder.0.lock().expect("锁").clone();
        assert_eq!(executed.len(), GOAL_QUEUE_CAPACITY);
        assert_eq!(executed[0], "set:完成 G4");
        assert_eq!(executed[1], "set:替换目标");
        assert_eq!(executed[2], "resume");
        assert_eq!(executed[3], "set:排队 0");

        // 计划模式：进入直接执行；退出先确认，确认后执行 off。
        state.snapshot.plan_active = false;
        let _ = update(&mut state, Message::PlanToggle);
        assert_eq!(
            recorder.0.lock().expect("锁").last().map(String::as_str),
            Some("plan:true")
        );
        state.snapshot.plan_active = true;
        let before = recorder.0.lock().expect("锁").len();
        let _ = update(&mut state, Message::PlanToggle);
        assert!(state.plan_exit_pending, "退出计划模式须进入确认");
        assert_eq!(
            recorder.0.lock().expect("锁").len(),
            before,
            "确认前不得执行"
        );
        let _ = update(&mut state, Message::PlanExitCancel);
        assert!(!state.plan_exit_pending);
        assert_eq!(recorder.0.lock().expect("锁").len(), before);
        let _ = update(&mut state, Message::PlanToggle);
        let _ = update(&mut state, Message::PlanExitConfirm);
        assert!(!state.plan_exit_pending);
        assert_eq!(
            recorder.0.lock().expect("锁").last().map(String::as_str),
            Some("plan:false")
        );
    }

    /// T449／FR-820：`/skills` 只读列出技能目录，不发送模型；空目录显式说明。
    #[test]
    fn skills_slash_lists_catalog_without_model_call() {
        struct SkillSource;
        impl ViewSource for SkillSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
                let mut panels = whcode_app::view_source::PanelsSnapshot::default();
                panels.skills.push(whcode_app::panels::SkillRow {
                    name: "alpha".to_string(),
                    description: "整理代码".to_string(),
                    path: ".whcode/skills/alpha/SKILL.md".to_string(),
                    issues: Vec::new(),
                });
                panels
            }
        }
        let mut state = State::new(
            Rc::new(SkillSource),
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            None,
        );
        state.chat_input = "/skills".to_string();
        let _ = update(&mut state, Message::ChatSubmit);
        let line = state.chat_last.clone().unwrap_or_default();
        assert!(line.contains("$alpha"), "技能名必须可见：{line}");
        assert!(line.contains('1'), "计数必须可见：{line}");
        assert!(state.chat_input.is_empty(), "命令文本不得留在输入框");
        assert!(state.llm.is_none(), "不得依赖模型执行器");

        // 空目录：正确的空说明（不是错误，也不伪造技能）。
        struct EmptySkills;
        impl ViewSource for EmptySkills {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
        }
        let mut state = State::new(
            Rc::new(EmptySkills),
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            None,
        );
        state.chat_input = "/skill".to_string();
        let _ = update(&mut state, Message::ChatSubmit);
        assert!(
            state
                .chat_last
                .as_deref()
                .is_some_and(|line| line.contains("SKILL.md")),
            "空目录必须给出放置位置：{:?}",
            state.chat_last
        );
    }

    /// T449／FR-820：`$` 技能 mention 选择器按前缀过滤，只插入文本，不发模型。
    #[test]
    fn skill_mention_picker_filters_and_inserts_without_model_call() {
        struct MentionSource;
        impl ViewSource for MentionSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
                let mut panels = whcode_app::view_source::PanelsSnapshot::default();
                for (name, description) in [("alpha", "整理代码"), ("review", "评审变更")] {
                    panels.skills.push(whcode_app::panels::SkillRow {
                        name: name.to_string(),
                        description: description.to_string(),
                        path: format!(".whcode/skills/{name}/SKILL.md"),
                        issues: Vec::new(),
                    });
                }
                panels
            }
        }
        let mut state = State::new(
            Rc::new(MentionSource),
            I18n::default(),
            GuiTheme::EinkDay,
            None,
            None,
        );
        state.chat_input = "帮我 $re".to_string();
        assert_eq!(skill_mention_query(&state.chat_input), Some("re"));
        assert_eq!(skill_mention_candidates(&state, "re"), ["review"]);
        let _ = update(&mut state, Message::SkillMentionPick("review".to_string()));
        assert_eq!(state.chat_input, "帮我 $review ");
        assert!(state.llm.is_none(), "mention 不得依赖模型执行器");
        assert!(state.chat_last.is_none(), "mention 不产生对话输出");

        // 空前缀列出全部（有界）；非 mention 输入不触发。
        assert_eq!(skill_mention_query("帮我 $"), Some(""));
        assert_eq!(skill_mention_candidates(&state, "").len(), 2);
        assert_eq!(skill_mention_query("普通提示"), None);

        // 历史 `$` 不在末尾时只追加，不误替换。
        let mut input = "$alpha 再写".to_string();
        apply_skill_mention(&mut input, "review");
        assert_eq!(input, "$alpha 再写 $review ");
    }

    /// T465／FR-835：Changes 浮层只消费既有快照，开关可逆，超限行按常量截断。
    #[test]
    fn changes_panel_toggles_and_renders_bounded_snapshot() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.file_changes = Some(
            (0..CHANGES_PANEL_ROWS + 2)
                .map(|index| (format!("f{index}.md"), 1))
                .collect(),
        );
        state.side_diff = (0..CHANGES_GIT_ROWS + 1)
            .map(|index| whcode_app::view_source::DiffLine {
                marker: '+',
                text: format!("line {index}"),
            })
            .collect();
        assert!(!state.changes_open, "默认收起");
        let _ = update(&mut state, Message::ChangesToggle);
        assert!(state.changes_open);
        // 渲染只读快照：不触库、不 panic；文件与 Git 行都按上限截断。
        let _ = chat_panel(&state);
        let _ = update(&mut state, Message::ChangesClose);
        assert!(!state.changes_open, "关闭可逆");
    }

    /// T465／FR-835：变更行可系统打开与复制引用；未接入预览器时显式提示，
    /// 不静默成功。
    #[test]
    fn changes_rows_open_in_system_and_copy_reference() {
        use std::cell::Cell;
        struct CountingOpener(Rc<Cell<usize>>);
        impl FilePreviewer for CountingOpener {
            fn preview(&self, _path: &str, _max: usize) -> Result<FilePreview, WhError> {
                Err(WhError::invalid_state("测试不提供预览"))
            }
            fn open(&self, _path: &str) -> Result<(), WhError> {
                self.0.set(self.0.get() + 1);
                Ok(())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let opened = Rc::new(Cell::new(0));
        state.file_previewer = Some(Rc::new(CountingOpener(Rc::clone(&opened))));

        let _ = update(&mut state, Message::ChangesOpenFile("a.md".to_string()));
        assert_eq!(opened.get(), 1, "打开交给装配根，不由 GUI 读文件");
        assert!(
            state
                .op_feedback
                .as_deref()
                .is_some_and(|text| text.contains("已打开")),
            "打开成功有可读反馈"
        );

        let _ = update(&mut state, Message::ChangesCopyPath("a.md".to_string()));
        assert!(
            state
                .op_feedback
                .as_deref()
                .is_some_and(|text| text.contains("已复制路径")),
            "复制引用有可读反馈"
        );

        state.file_previewer = None;
        let _ = update(&mut state, Message::ChangesOpenFile("a.md".to_string()));
        assert!(
            state
                .op_feedback
                .as_deref()
                .is_some_and(|text| text.contains("未接入")),
            "未接入预览器必须显式提示"
        );
    }

    /// T465／FR-835：顶栏状态来自执行器快照；未接线与非 Git 都显式，不冒充零变更。
    #[test]
    fn workspace_status_refresh_reads_executor_and_marks_non_repo() {
        struct StatusExecutor(whcode_app::workspace::WorkspaceStatus);
        impl CommandExecutor for StatusExecutor {
            fn execute(
                &self,
                _command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                Err(WhError::invalid_state("测试不执行写命令"))
            }
            fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
                Ok(self.0.clone())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let status = whcode_app::workspace::WorkspaceStatus {
            root: "D:/ws".to_string(),
            is_repository: true,
            branch: Some("main".to_string()),
            staged: 1,
            unstaged: 2,
            untracked: 3,
            entries: Vec::new(),
        };
        state.executor = Some(Rc::new(StatusExecutor(status)));
        let _ = update(&mut state, Message::WorkspaceStatusRefresh);
        let view = state.workspace_status.as_ref().expect("状态已取得");
        assert_eq!(view.branch.as_deref(), Some("main"));
        assert_eq!(view.changed(), 6, "计数口径：已暂存＋未暂存＋未跟踪");
        assert!(state.workspace_status_error.is_none());

        let non_repo = whcode_app::workspace::WorkspaceStatus::not_a_repository("D:/plain");
        state.executor = Some(Rc::new(StatusExecutor(non_repo)));
        let _ = update(&mut state, Message::WorkspaceStatusRefresh);
        assert!(
            state
                .workspace_status
                .as_ref()
                .is_some_and(|view| !view.is_repository),
            "非 Git 工作区是显式空态"
        );

        state.executor = None;
        let _ = update(&mut state, Message::WorkspaceStatusRefresh);
        assert!(state.workspace_status.is_none());
        assert!(
            state
                .workspace_status_error
                .as_deref()
                .is_some_and(|error| error.contains("不可用")),
            "未接线必须显式失败"
        );
    }

    /// T465 续：Git 浮层可开可关；首次打开时若无快照会显式读取一次。
    #[test]
    fn git_panel_toggles_and_reads_status_when_missing() {
        struct StatusExecutor(whcode_app::workspace::WorkspaceStatus);
        impl CommandExecutor for StatusExecutor {
            fn execute(
                &self,
                _command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                Err(WhError::invalid_state("测试不执行写命令"))
            }
            fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
                Ok(self.0.clone())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let status = whcode_app::workspace::WorkspaceStatus {
            root: "D:/ws".to_string(),
            is_repository: true,
            branch: Some("main".to_string()),
            staged: 1,
            unstaged: 0,
            untracked: 1,
            entries: vec![
                whcode_app::workspace::GitEntry {
                    path: "src/app.rs".to_string(),
                    index: '.',
                    worktree: 'M',
                    conflicted: false,
                    orig_path: None,
                },
                whcode_app::workspace::GitEntry {
                    path: "new.rs".to_string(),
                    index: '?',
                    worktree: '?',
                    conflicted: false,
                    orig_path: None,
                },
            ],
        };
        state.executor = Some(Rc::new(StatusExecutor(status)));
        assert!(!state.git_open, "默认收起");

        let _ = update(&mut state, Message::GitToggle);
        assert!(state.git_open, "打开");
        assert!(state.workspace_status.is_some(), "首次打开读取状态");
        let _ = view(&state);

        let _ = update(&mut state, Message::GitClose);
        assert!(!state.git_open, "关闭可逆");
        let _ = update(&mut state, Message::GitToggle);
        assert!(state.git_open, "再次打开");
    }

    /// T465／FR-835：暂存与提交都经执行器；提交需先校验确认，改输入撤销确认。
    #[test]
    fn git_stage_and_commit_go_through_executor_with_confirmation() {
        use std::cell::RefCell;

        struct GitExecutor {
            staged: RefCell<Vec<(String, bool)>>,
            committed: RefCell<Vec<String>>,
            status_reads: RefCell<usize>,
        }
        impl CommandExecutor for GitExecutor {
            fn execute(
                &self,
                _command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                Err(WhError::invalid_state("测试不执行写命令"))
            }
            fn workspace_status(&self) -> Result<whcode_app::workspace::WorkspaceStatus, WhError> {
                *self.status_reads.borrow_mut() += 1;
                Ok(whcode_app::workspace::WorkspaceStatus {
                    root: "D:/ws".to_string(),
                    is_repository: true,
                    branch: Some("main".to_string()),
                    staged: 1,
                    unstaged: 0,
                    untracked: 0,
                    entries: vec![whcode_app::workspace::GitEntry {
                        path: "src/app.rs".to_string(),
                        index: 'M',
                        worktree: '.',
                        conflicted: false,
                        orig_path: None,
                    }],
                })
            }
            fn git_stage(
                &self,
                paths: &[String],
                stage: bool,
            ) -> Result<whcode_app::workspace::StageOutcome, WhError> {
                for path in paths {
                    self.staged.borrow_mut().push((path.clone(), stage));
                }
                Ok(whcode_app::workspace::StageOutcome {
                    staged: stage,
                    paths: paths.to_vec(),
                })
            }
            fn git_commit(
                &self,
                message: &str,
            ) -> Result<whcode_app::workspace::CommitOutcome, WhError> {
                self.committed.borrow_mut().push(message.to_string());
                Ok(whcode_app::workspace::CommitOutcome {
                    message: message.to_string(),
                    committed: true,
                })
            }
        }
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let executor = Rc::new(GitExecutor {
            staged: RefCell::new(Vec::new()),
            committed: RefCell::new(Vec::new()),
            status_reads: RefCell::new(0),
        });
        state.executor = Some(executor.clone());
        state.workspace_status = Some(whcode_app::workspace::WorkspaceStatus {
            root: "D:/ws".to_string(),
            is_repository: true,
            branch: Some("main".to_string()),
            staged: 0,
            unstaged: 1,
            untracked: 0,
            entries: vec![whcode_app::workspace::GitEntry {
                path: "src/app.rs".to_string(),
                index: '.',
                worktree: 'M',
                conflicted: false,
                orig_path: None,
            }],
        });
        state.git_open = true;
        let _ = view(&state);

        let _ = update(
            &mut state,
            Message::GitStageToggle {
                path: "src/app.rs".to_string(),
                stage: true,
            },
        );
        assert_eq!(
            executor.staged.borrow().as_slice(),
            [("src/app.rs".to_string(), true)]
        );
        assert!(state.git_write_status.is_some(), "暂存结果可读");
        // 刷新有界：一次写动作触发恰好一次状态读取（无定时器、无重复刷新），
        // 顶栏计数与条目来自同一快照（changed = staged + unstaged + untracked）。
        assert_eq!(*executor.status_reads.borrow(), 1, "暂存后只刷新一次");
        let refreshed = state.workspace_status.as_ref().expect("刷新后状态在");
        assert_eq!(
            refreshed.changed(),
            refreshed.staged + refreshed.unstaged + refreshed.untracked,
            "计数口径一致"
        );
        assert_eq!(
            refreshed.changed(),
            refreshed.entries.len(),
            "计数与条目一致"
        );

        // 空说明不进入确认态。
        let _ = update(
            &mut state,
            Message::GitCommitInputChanged("   ".to_string()),
        );
        let _ = update(&mut state, Message::GitCommitPrepare);
        assert!(state.git_commit_confirm.is_none());
        assert!(state.git_write_status.is_some(), "空说明必须显式拒绝");

        let _ = update(
            &mut state,
            Message::GitCommitInputChanged("修复暂存写面".to_string()),
        );
        let _ = update(&mut state, Message::GitCommitPrepare);
        assert_eq!(
            state.git_commit_confirm.as_deref(),
            Some("修复暂存写面"),
            "校验后进入确认态"
        );
        // 改输入即撤销确认。
        let _ = update(&mut state, Message::GitCommitInputChanged("改".to_string()));
        assert!(state.git_commit_confirm.is_none());

        let _ = update(
            &mut state,
            Message::GitCommitInputChanged("修复暂存写面".to_string()),
        );
        let _ = update(&mut state, Message::GitCommitPrepare);
        let _ = update(&mut state, Message::GitCommitConfirm);
        assert_eq!(
            executor.committed.borrow().as_slice(),
            ["修复暂存写面".to_string()]
        );
        assert!(state.git_commit_message.is_empty(), "提交后清空输入");
        assert!(state.git_commit_confirm.is_none());
        assert_eq!(*executor.status_reads.borrow(), 2, "提交后只刷新一次");
        assert!(
            state
                .git_write_status
                .as_deref()
                .is_some_and(|text| !text.is_empty()),
            "提交结果可读"
        );
    }

    /// T465／FR-835：长路径显示保留尾部且不改变判定。
    #[test]
    fn short_path_keeps_tail_and_bounds_display() {
        assert_eq!(short_path("D:/ws"), "D:/ws");
        let long = format!("D:/{}/tail", "x".repeat(200));
        let shown = short_path(&long);
        assert!(shown.chars().count() <= 81, "显示有界");
        assert!(shown.starts_with('…') && shown.ends_with("tail"));
    }

    /// T470／FR-840：子代理三态刷新与恢复默认都显式；未接入不得冒充全默认。
    #[test]
    fn subagent_settings_refresh_and_reset_are_explicit() {
        use std::cell::{Cell, RefCell};
        struct StubSource {
            rows: RefCell<Vec<SubagentModelRow>>,
            resets: Cell<usize>,
        }
        impl SubagentModelSource for StubSource {
            fn rows(&self) -> Result<Vec<SubagentModelRow>, WhError> {
                Ok(self.rows.borrow().clone())
            }
            fn reset(&self) -> Result<(), WhError> {
                self.resets.set(self.resets.get() + 1);
                self.rows.borrow_mut().clear();
                Ok(())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let stub = Rc::new(StubSource {
            rows: RefCell::new(vec![
                SubagentModelRow {
                    agent: "general-purpose".to_string(),
                    state: SubagentModelState::InheritParent,
                },
                SubagentModelRow {
                    agent: "Explore".to_string(),
                    state: SubagentModelState::Explicit {
                        provider: "zai".to_string(),
                        model: "GLM-5.4".to_string(),
                        thought: Some("high".to_string()),
                    },
                },
            ]),
            resets: Cell::new(0),
        });
        state.subagent_source = Some(stub.clone());
        let _ = update(&mut state, Message::SubagentRefresh);
        assert_eq!(
            state.subagent_rows.as_ref().map(Vec::len),
            Some(2),
            "三态行来自来源"
        );
        assert_eq!(
            state.subagent_rows.as_ref().and_then(|rows| rows.first()),
            Some(&SubagentModelRow {
                agent: "general-purpose".to_string(),
                state: SubagentModelState::InheritParent,
            })
        );

        let _ = update(&mut state, Message::SubagentReset);
        assert_eq!(stub.resets.get(), 1, "恢复默认由来源执行");
        assert!(
            state
                .subagent_status
                .as_deref()
                .is_some_and(|text| text.contains("已恢复全部默认")),
            "重置有可读反馈"
        );
        assert_eq!(
            state.subagent_rows.as_ref().map(Vec::len),
            Some(0),
            "重置后回读为空（来源语义）"
        );

        state.subagent_source = None;
        let _ = update(&mut state, Message::SubagentRefresh);
        assert!(state.subagent_rows.is_none());
        assert!(
            state
                .subagent_status
                .as_deref()
                .is_some_and(|text| text.contains("未接入")),
            "未接线必须显式"
        );
    }

    /// T470／FR-840：三态编辑——即时切换（默认／跟随）与指定模型表单都由来源写入，
    /// 成功后回读，空标识显式报错，取消可逆。
    #[test]
    fn subagent_three_state_edit_writes_through_source() {
        use std::cell::{Cell, RefCell};
        struct EditSource {
            rows: RefCell<Vec<SubagentModelRow>>,
            log: RefCell<Vec<String>>,
            fail_explicit: Cell<bool>,
        }
        impl SubagentModelSource for EditSource {
            fn rows(&self) -> Result<Vec<SubagentModelRow>, WhError> {
                Ok(self.rows.borrow().clone())
            }
            fn reset(&self) -> Result<(), WhError> {
                self.rows.borrow_mut().clear();
                Ok(())
            }
            fn set_default(&self, agent: &str) -> Result<(), WhError> {
                self.log.borrow_mut().push(format!("default:{agent}"));
                self.rows.borrow_mut().retain(|row| row.agent != agent);
                self.rows.borrow_mut().push(SubagentModelRow {
                    agent: agent.to_string(),
                    state: SubagentModelState::Default,
                });
                Ok(())
            }
            fn set_inherit_parent(&self, agent: &str) -> Result<(), WhError> {
                self.log.borrow_mut().push(format!("inherit:{agent}"));
                self.rows.borrow_mut().retain(|row| row.agent != agent);
                self.rows.borrow_mut().push(SubagentModelRow {
                    agent: agent.to_string(),
                    state: SubagentModelState::InheritParent,
                });
                Ok(())
            }
            fn set_explicit(
                &self,
                agent: &str,
                provider: &str,
                model: &str,
                thought: Option<&str>,
            ) -> Result<(), WhError> {
                if self.fail_explicit.get() {
                    return Err(WhError::invalid_state("测试拒绝写入"));
                }
                self.log.borrow_mut().push(format!(
                    "explicit:{agent}:{provider}:{model}:{}",
                    thought.unwrap_or_default()
                ));
                self.rows.borrow_mut().retain(|row| row.agent != agent);
                self.rows.borrow_mut().push(SubagentModelRow {
                    agent: agent.to_string(),
                    state: SubagentModelState::Explicit {
                        provider: provider.to_string(),
                        model: model.to_string(),
                        thought: thought.map(str::to_string),
                    },
                });
                Ok(())
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let edit = Rc::new(EditSource {
            rows: RefCell::new(vec![SubagentModelRow {
                agent: "general-purpose".to_string(),
                state: SubagentModelState::InheritParent,
            }]),
            log: RefCell::new(Vec::new()),
            fail_explicit: Cell::new(false),
        });
        state.subagent_source = Some(edit.clone());
        let _ = update(&mut state, Message::SubagentRefresh);

        // 即时切到默认：来源写入并回读为默认态。
        let _ = update(
            &mut state,
            Message::SubagentSetDefault("general-purpose".to_string()),
        );
        assert_eq!(
            edit.log.borrow().last().map(String::as_str),
            Some("default:general-purpose")
        );
        assert_eq!(
            state.subagent_rows.as_ref().and_then(|rows| rows.first()),
            Some(&SubagentModelRow {
                agent: "general-purpose".to_string(),
                state: SubagentModelState::Default,
            }),
            "写入后回读默认态"
        );

        // 即时切到跟随主模型。
        let _ = update(
            &mut state,
            Message::SubagentSetInherit("general-purpose".to_string()),
        );
        assert_eq!(
            edit.log.borrow().last().map(String::as_str),
            Some("inherit:general-purpose")
        );

        // 打开指定模型表单：非指定态不带预填值。
        let _ = update(
            &mut state,
            Message::SubagentFormOpen("general-purpose".to_string()),
        );
        let form = state.subagent_form.as_ref().expect("表单已打开");
        assert_eq!(form.agent, "general-purpose");
        assert!(form.provider.is_empty() && form.model.is_empty() && form.thought.is_empty());

        // 填写后保存：来源收到去空思考档位。
        let _ = update(
            &mut state,
            Message::SubagentFormField(SubagentFormField::Provider, "zai".to_string()),
        );
        let _ = update(
            &mut state,
            Message::SubagentFormField(SubagentFormField::Model, "GLM-5.4".to_string()),
        );
        let _ = update(
            &mut state,
            Message::SubagentFormField(SubagentFormField::Thought, "  ".to_string()),
        );
        let _ = update(&mut state, Message::SubagentFormSave);
        assert_eq!(
            edit.log.borrow().last().map(String::as_str),
            Some("explicit:general-purpose:zai:GLM-5.4:"),
            "空白思考档位按 None 传给来源"
        );
        assert!(state.subagent_form.is_none(), "保存成功后关闭表单");

        // 重开指定模型表单：预填既有值。
        let _ = update(
            &mut state,
            Message::SubagentFormOpen("general-purpose".to_string()),
        );
        let form = state.subagent_form.as_ref().expect("表单已打开");
        assert_eq!(form.provider, "zai");
        assert_eq!(form.model, "GLM-5.4");
        assert!(form.thought.is_empty(), "无思考档位则预填空");

        // 空标识显式报错，不落来源、不关闭表单。
        let calls_before = edit.log.borrow().len();
        state.subagent_form = Some(SubagentForm {
            agent: "general-purpose".to_string(),
            provider: "  ".to_string(),
            model: "GLM-5.4".to_string(),
            thought: String::new(),
        });
        let _ = update(&mut state, Message::SubagentFormSave);
        assert_eq!(edit.log.borrow().len(), calls_before, "空标识不写来源");
        assert!(state.subagent_form.is_some(), "失败不关闭表单");
        assert!(
            state
                .subagent_status
                .as_deref()
                .is_some_and(|text| text.contains("指定模型需要")),
            "空标识必须显式报错"
        );

        // 来源失败：状态显式、表单保留。
        edit.fail_explicit.set(true);
        state.subagent_form = Some(SubagentForm {
            agent: "general-purpose".to_string(),
            provider: "zai".to_string(),
            model: "GLM-5.4".to_string(),
            thought: String::new(),
        });
        let _ = update(&mut state, Message::SubagentFormSave);
        assert!(
            state
                .subagent_status
                .as_deref()
                .is_some_and(|text| text.contains("测试拒绝写入")),
            "来源失败必须显式"
        );
        assert!(state.subagent_form.is_some(), "失败不关闭表单");

        // 取消可逆。
        let _ = update(&mut state, Message::SubagentFormCancel);
        assert!(state.subagent_form.is_none(), "取消关闭表单");
    }

    fn tool_card(name: &str, state: Option<&str>, error: Option<&str>) -> ToolCard {
        ToolCard {
            tool_call_id: format!("call-{name}"),
            tool_name: name.to_string(),
            exec_id: format!("exec-{name}"),
            state: state.map(str::to_string),
            output: None,
            error_code: error.map(str::to_string),
            duration_ms: None,
            diff_expanded: false,
        }
    }

    /// T462／FR-832：活动计数按状态分列；停止只在详情，不进入胶囊数字。
    #[test]
    fn activity_summary_counts_states_and_hides_stopped() {
        let cards = vec![
            tool_card("a", None, None),
            tool_card("b", Some("completed"), None),
            tool_card("c", Some("failed"), None),
            tool_card("d", Some("completed"), Some("io_error")),
            tool_card("e", Some("cancelled"), None),
            tool_card("f", Some("timed_out"), None),
        ];
        let summary = activity_summary(&cards);
        assert_eq!(summary.running, 1);
        assert_eq!(summary.succeeded, 1);
        assert_eq!(summary.failed, 3, "failed＋错误码＋timed_out");
        assert_eq!(summary.stopped, 1);
        assert_eq!(summary.primary(), Some(1), "有运行项显示运行数");
        assert!(summary.is_visible());

        let ended = activity_summary(&[
            tool_card("b", Some("completed"), None),
            tool_card("c", Some("failed"), None),
        ]);
        assert_eq!(ended.primary(), Some(2), "无运行项显示已结束数");

        let stopped_only = activity_summary(&[tool_card("e", Some("cancelled"), None)]);
        assert_eq!(stopped_only.primary(), None);
        assert!(!stopped_only.is_visible(), "只有停止项时胶囊隐藏");
    }

    /// T462／FR-832：胶囊开关可逆，详情渲染只读工具卡快照。
    #[test]
    fn activity_capsule_toggles_details() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.tool_cards = vec![tool_card("shell", None, None)];
        assert!(!state.activity_open, "默认收起");
        let _ = update(&mut state, Message::ActivityToggle);
        assert!(state.activity_open);
        let _ = chat_panel(&state);
        let _ = update(&mut state, Message::ActivityClose);
        assert!(!state.activity_open, "关闭可逆");
    }

    /// T462／FR-832：摘要胶囊固定 Goal → Changes → Activity，空类别不占位。
    #[test]
    fn summary_capsule_labels_keep_order_and_skip_empty() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert!(summary_capsule_labels(&state).is_empty(), "全空不占位");

        state.snapshot.goal_summary = "目标：对齐".to_string();
        state.todos = Some(whcode_app::todo::TodoView {
            seq: Some(1),
            items: vec![
                whcode_app::todo::TodoEntry {
                    content: "写 ADR".to_string(),
                    status: "completed".to_string(),
                },
                whcode_app::todo::TodoEntry {
                    content: "补测试".to_string(),
                    status: "in_progress".to_string(),
                },
            ],
            truncated: false,
        });
        state.file_changes = Some(vec![("a.md".to_string(), 2)]);
        state.tool_cards = vec![tool_card("shell", None, None)];
        let labels = summary_capsule_labels(&state);
        let kinds: Vec<&str> = labels.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec!["goal", "todo", "changes", "activity"],
            "顺序固定：Goal → Todo → Changes → Activity"
        );
        assert_eq!(labels[0].1, "目标：对齐");
        assert!(
            labels[1].1.contains("1/2"),
            "Todo 完成计数：{}",
            labels[1].1
        );
        assert!(labels[2].1.contains('1'), "Changes 计数：{}", labels[2].1);

        // 只有停止项时 Activity 不出现，其它类别仍在。
        state.tool_cards = vec![tool_card("shell", Some("cancelled"), None)];
        let kinds: Vec<&str> = summary_capsule_labels(&state)
            .iter()
            .map(|(kind, _)| *kind)
            .collect();
        assert_eq!(kinds, vec!["goal", "todo", "changes"]);
    }

    /// T462／FR-832：Todo 胶囊可展开／关闭；三态文案走目录，未知状态原样显示。
    #[test]
    fn todo_capsule_toggles_details_and_labels_statuses() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert!(!state.todo_open, "默认收起");

        let _ = update(&mut state, Message::TodoToggle);
        assert!(state.todo_open);
        let _ = update(&mut state, Message::TodoClose);
        assert!(!state.todo_open);

        let in_progress = state.texts.resolve("gui.todo.in_progress").to_string();
        assert_eq!(todo_status_label(&state, "in_progress"), in_progress);
        assert_eq!(todo_status_label(&state, "unknown"), "unknown");

        state.todos = Some(whcode_app::todo::TodoView {
            seq: Some(7),
            items: Vec::new(),
            truncated: false,
        });
        assert!(
            summary_capsule_labels(&state)
                .iter()
                .all(|(kind, _)| *kind != "todo"),
            "空清单不占位"
        );
    }

    /// T464／FR-834：用户消息纯文本渲染，assistant／tool 仍走 markdown。
    #[test]
    fn history_roles_render_plain_for_user_only() {
        assert_eq!(history_role_kind("user"), HistoryKind::Plain);
        assert_eq!(history_role_kind("assistant"), HistoryKind::Markdown);
        assert_eq!(history_role_kind("tool"), HistoryKind::Markdown);
    }

    /// FR-814／T443：后台任务详情展开是单任务、可逆的。
    #[test]
    fn background_detail_expansion_is_single_and_reversible() {
        let mut state = interactive_state(false);
        let _ = update(&mut state, Message::BackgroundExpand("BG-1".to_string()));
        assert_eq!(state.background_expanded.as_deref(), Some("BG-1"));
        let _ = update(&mut state, Message::BackgroundExpand("BG-2".to_string()));
        assert_eq!(
            state.background_expanded.as_deref(),
            Some("BG-2"),
            "同一时刻只展开一个"
        );
        let _ = update(&mut state, Message::BackgroundExpand("BG-2".to_string()));
        assert_eq!(state.background_expanded, None, "再按即收起");
    }

    /// FR-814／T443：窗口变窄时自动收起 side pane；放大不自动恢复，手动打开后保持。
    #[test]
    fn narrowing_window_auto_collapses_side_pane_without_restoring() {
        let mut state = interactive_state(false);
        state.size = iced::Size::new(1400.0, 900.0);
        state.side_pane_open = true;
        // 1400 - 264 - 340 = 796 ≥ 480：不变。
        let _ = update(&mut state, Message::Resized(iced::Size::new(1200.0, 900.0)));
        assert!(state.side_pane_open, "对话区仍宽，不收起");
        // 1200 - 264 - 340 = 596；再窄到 1000 → 396 < 480：收起。
        let _ = update(&mut state, Message::Resized(iced::Size::new(1000.0, 900.0)));
        assert!(!state.side_pane_open, "变窄且对话区 <480 必须收起");
        // 放大不自动恢复。
        let _ = update(&mut state, Message::Resized(iced::Size::new(1400.0, 900.0)));
        assert!(!state.side_pane_open, "放大不自动恢复（用户手动打开）");
        // 手动打开后在足够宽的窗口保持。
        state.side_pane_open = true;
        let _ = update(&mut state, Message::Resized(iced::Size::new(1300.0, 900.0)));
        assert!(state.side_pane_open, "足够宽时手动打开的面保持");
    }

    /// T442／FR-813：时间线分组按更新时间分桶，边界与空组正确。
    #[test]
    fn timeline_grouping_buckets_by_age_with_fixed_now() {
        let now = 1_000_000_000_000i64;
        let day = 24 * 60 * 60 * 1000i64;
        let task = |id: &str, updated: i64| ViewTaskRow {
            id: id.to_string(),
            title: id.to_string(),
            status: "pending".to_string(),
            retry_count: 0,
            parent_id: None,
            updated_at_ms: updated,
        };
        let tasks = vec![
            task("fresh", now - day / 2),
            task("edge", now - day),
            task("week", now - 3 * day),
            task("old", now - 30 * day),
        ];
        let groups = timeline_task_indexes(&tasks, now);
        let names: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["recent24h", "week", "earlier"]);
        assert_eq!(groups[0].1, vec![0, 1], "24 小时边界含在最近组");
        assert_eq!(groups[1].1, vec![2]);
        assert_eq!(groups[2].1, vec![3]);
        assert!(timeline_task_indexes(&[], now).is_empty(), "空输入无组");
    }

    /// FR-814／T443：后台 Bash 标签从注入来源读取，渲染取有界尾部；失败显式。
    #[test]
    fn background_bash_tab_loads_bounded_rows() {
        struct FakeSource;
        impl BackgroundTaskSource for FakeSource {
            fn tasks(&self) -> Result<Vec<BackgroundTaskRow>, WhError> {
                Ok(vec![BackgroundTaskRow {
                    task_id: "BG-1".to_string(),
                    status: "running".to_string(),
                    exit_code: None,
                    output_tail: "一\n二\n三\n四\n五".to_string(),
                    truncated: true,
                }])
            }
        }
        struct FailingSource;
        impl BackgroundTaskSource for FailingSource {
            fn tasks(&self) -> Result<Vec<BackgroundTaskRow>, WhError> {
                Err(WhError::internal("不可读".to_string()))
            }
        }
        let mut state = interactive_state(false);
        state.background_source = Some(Rc::new(FakeSource));
        state.load_background_tasks();
        assert_eq!(state.background_tasks.len(), 1);
        assert!(state.background_error.is_none());
        assert_eq!(
            tail_lines(
                &state.background_tasks[0].output_tail,
                SIDE_BACKGROUND_LINES
            ),
            vec!["三", "四", "五"],
            "只保留尾部且有界"
        );

        state.background_source = Some(Rc::new(FailingSource));
        state.load_background_tasks();
        assert!(state.background_tasks.is_empty());
        assert!(state.background_error.is_some(), "失败显式，不伪造空列表");
    }

    /// T464／FR-834：rail 阈值与条宽山峰。
    #[test]
    fn rail_visibility_and_peak_widths() {
        assert!(!rail_visible(799.0, 3), "低于 800px 隐藏");
        assert!(rail_visible(800.0, 2), "达阈值且两个 query");
        assert!(!rail_visible(1200.0, 1), "单个 query 不需要导航");
        assert_eq!(rail_bar_width(0, None), 8.0, "无悬停为基准宽");
        assert_eq!(rail_bar_width(3, Some(3)), RAIL_HOT_ZONE);
        assert_eq!(rail_bar_width(2, Some(3)), 20.4);
        assert_eq!(rail_bar_width(4, Some(3)), 20.4);
        assert_eq!(rail_bar_width(1, Some(3)), 15.0);
        assert_eq!(rail_bar_width(0, Some(3)), 8.0, "两级之外回到基准");
    }

    /// T464／FR-834：query 下标与跳转偏移有界。
    #[test]
    fn rail_query_indexes_and_offsets() {
        let history = vec![
            ("user".to_string(), "a".to_string()),
            ("assistant".to_string(), "b".to_string()),
            ("user".to_string(), "c".to_string()),
        ];
        assert_eq!(query_indexes(&history), vec![0, 2]);
        assert_eq!(rail_offset(0, 3), 0.0);
        assert!((rail_offset(1, 3) - 1.0 / 3.0).abs() < f32::EPSILON);
        assert!((rail_offset(2, 3) - 2.0 / 3.0).abs() < f32::EPSILON);
        assert_eq!(rail_offset(9, 0), 0.0, "无 query 不除零");
    }

    /// T464／FR-834：编辑入口预填最后一条用户消息，取消不改历史。
    #[test]
    fn edit_start_prefills_and_cancel_clears() {
        let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.chat_history = vec![
            ("user".to_string(), "旧文本".to_string()),
            ("assistant".to_string(), "回答".to_string()),
        ];
        assert_eq!(user_message(&state.chat_history, 0), Some("旧文本"));
        assert_eq!(user_message(&state.chat_history, 1), None);

        let _ = update(&mut state, Message::EditStart(0));
        assert_eq!(state.editing_user, Some(0));
        assert_eq!(state.chat_input, "旧文本");

        let _ = update(&mut state, Message::EditCancel);
        assert_eq!(state.editing_user, None);
        assert_eq!(state.chat_history.len(), 2, "取消不改历史");
    }

    /// T464／FR-834：编辑提交先回退到计划边界，再走普通发送。
    #[test]
    fn edit_submit_rewinds_before_resending() {
        use std::cell::RefCell;

        struct EditSource;
        impl ViewSource for EditSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn edit_plan(
                &self,
                _session_id: &str,
                user_index: usize,
            ) -> Option<whcode_app::edit::EditPlan> {
                (user_index == 0).then(|| whcode_app::edit::EditPlan {
                    message_seq: 5,
                    rewind_to_seq: 3,
                    draft: "旧文本".to_string(),
                })
            }
        }
        struct RewindExecutor {
            calls: Rc<RefCell<Vec<FrontendCommand>>>,
        }
        impl CommandExecutor for RewindExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                self.calls.borrow_mut().push(command.clone());
                match command {
                    FrontendCommand::SessionRewind { .. } => {
                        Ok(whcode_app::commands::CommandOutcome::SessionRewound(
                            whcode_app::rewind::RewindView {
                                target_seq: Some(3),
                                rewind_seq: Some(4),
                            },
                        ))
                    }
                    _ => Err(WhError::invalid_state("测试只接受回退命令")),
                }
            }
        }

        let llm = std::sync::Arc::new(StubLlm {
            fail: false,
            sent_requests: std::sync::Mutex::new(Vec::new()),
            cancels: std::sync::Mutex::new(Vec::new()),
        });
        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(RewindExecutor {
            calls: Rc::clone(&calls),
        });
        let mut state = State::new(
            Rc::new(whcode_app::view_source::EmptyViewSource),
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            Some(llm),
        );
        state.session_ids = vec!["S-1".to_string()];
        state.selected = Some(0);
        state.source = Rc::new(EditSource);
        state.chat_history = vec![
            ("user".to_string(), "旧文本".to_string()),
            ("assistant".to_string(), "回答".to_string()),
        ];
        let _ = update(&mut state, Message::EditStart(0));
        let _ = update(&mut state, Message::ChatSubmit);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1, "只发一条回退命令");
        assert!(matches!(
            calls[0],
            FrontendCommand::SessionRewind { to_seq: 3, .. }
        ));
        assert_eq!(state.editing_user, None, "回退成功后退出编辑态");
    }

    /// T463／FR-833：勾选“同时重置文件”时编辑提交走装配根的 `edit_replace`，
    /// 未勾选时保持回退命令；切换可逆、发送前自动复位。
    #[test]
    fn edit_submit_resets_files_only_when_toggled() {
        use std::cell::RefCell;

        struct ResetExecutor {
            calls: Rc<RefCell<Vec<String>>>,
        }
        impl CommandExecutor for ResetExecutor {
            fn execute(
                &self,
                command: FrontendCommand,
            ) -> Result<whcode_app::commands::CommandOutcome, WhError> {
                match command {
                    FrontendCommand::SessionRewind { .. } => {
                        self.calls.borrow_mut().push("rewind".to_string());
                        Ok(whcode_app::commands::CommandOutcome::SessionRewound(
                            whcode_app::rewind::RewindView {
                                target_seq: Some(3),
                                rewind_seq: Some(4),
                            },
                        ))
                    }
                    other => {
                        self.calls.borrow_mut().push(format!("command:{other:?}"));
                        Err(WhError::invalid_state("测试只接受回退命令"))
                    }
                }
            }
            fn edit_replace(
                &self,
                session_id: &str,
                _message_seq: i64,
                _reset_files: bool,
            ) -> Result<whcode_app::edit::EditApplied, WhError> {
                self.calls
                    .borrow_mut()
                    .push(format!("edit-replace:{session_id}"));
                Ok(whcode_app::edit::EditApplied {
                    rewind: whcode_app::rewind::RewindView {
                        target_seq: Some(3),
                        rewind_seq: Some(5),
                    },
                    restored_files: 2,
                })
            }
        }

        struct EditSource;
        impl ViewSource for EditSource {
            fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
                ViewSnapshot::empty(view)
            }
            fn edit_plan(
                &self,
                _session_id: &str,
                user_index: usize,
            ) -> Option<whcode_app::edit::EditPlan> {
                (user_index == 0).then(|| whcode_app::edit::EditPlan {
                    message_seq: 5,
                    rewind_to_seq: 3,
                    draft: "旧文本".to_string(),
                })
            }
        }

        let calls = Rc::new(RefCell::new(Vec::new()));
        let executor: Rc<dyn CommandExecutor> = Rc::new(ResetExecutor {
            calls: Rc::clone(&calls),
        });
        let mut state = State::new(
            Rc::new(whcode_app::view_source::EmptyViewSource),
            I18n::default(),
            GuiTheme::EinkDay,
            Some(executor),
            None,
        );
        state.session_ids = vec!["S-1".to_string()];
        state.selected = Some(0);
        state.source = Rc::new(EditSource);
        state.chat_history = vec![
            ("user".to_string(), "旧文本".to_string()),
            ("assistant".to_string(), "回答".to_string()),
        ];

        let _ = update(&mut state, Message::EditStart(0));
        let _ = update(&mut state, Message::ChatSubmit);
        assert_eq!(
            calls.borrow().as_slice(),
            &["rewind".to_string()],
            "默认不勾选：只回退对话"
        );
        assert!(!state.edit_reset_files, "发送后复位");
        assert_eq!(state.editing_user, None);

        // 第一次提交后的 `prepare()` 用空视图源刷新目录与历史；第二轮重新填充。
        state.session_ids = vec!["S-1".to_string()];
        state.selected = Some(0);
        state.chat_history = vec![
            ("user".to_string(), "旧文本".to_string()),
            ("assistant".to_string(), "回答".to_string()),
        ];
        let _ = update(&mut state, Message::EditStart(0));
        assert_eq!(state.editing_user, Some(0), "第二次进入编辑态");
        let _ = update(&mut state, Message::EditResetToggle);
        assert!(state.edit_reset_files, "切换可开");
        assert!(!state.turn_running, "编辑期间 turn 未运行");
        let _ = update(&mut state, Message::ChatSubmit);
        assert_eq!(
            state.editing_user, None,
            "编辑提交已执行（未执行则仍停留在编辑态）"
        );
        assert_eq!(
            calls.borrow().as_slice(),
            &["rewind".to_string(), "edit-replace:S-1".to_string()],
            "勾选时走装配根的编辑重置"
        );
        assert!(!state.edit_reset_files, "发送后复位");
    }

    /// T479：辅助主视图可打开、展开帮助并返回；两视图都走主视图顶栏且可构建。
    #[test]
    fn aux_view_opens_with_main_header_and_closes() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert!(state.aux_view.is_none(), "默认是工作区视图");

        let _ = update(
            &mut state,
            Message::OpenAux(main_window::AuxView::Automations),
        );
        assert_eq!(state.aux_view, Some(main_window::AuxView::Automations));
        let _ = view(&state);

        let _ = update(&mut state, Message::AuxHelpToggle);
        assert!(state.aux_help, "帮助提示可展开");
        let _ = view(&state);

        let _ = update(&mut state, Message::CloseAux);
        assert!(state.aux_view.is_none(), "返回工作区视图");
        assert!(!state.aux_help, "返回时帮助提示复位");
        let _ = view(&state);
    }

    /// T479：选择工作区视图或会话都会离开辅助主视图，避免顶栏与正文错位。
    #[test]
    fn selecting_workspace_view_leaves_aux_view() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let _ = update(
            &mut state,
            Message::OpenAux(main_window::AuxView::Marketplace),
        );
        assert_eq!(state.aux_view, Some(main_window::AuxView::Marketplace));
        let _ = update(&mut state, Message::SelectView(ViewId::Chat));
        assert!(state.aux_view.is_none());
    }

    /// T474／FR-844：分享预检→确认两段式；取消清空且不导出。
    #[test]
    fn share_plan_then_confirm_exports_and_cancel_clears() {
        use std::cell::RefCell;
        struct StubShare {
            exports: RefCell<Vec<String>>,
        }
        impl ShareSource for StubShare {
            fn plan(&self, session_id: &str) -> Result<whcode_app::share::SharePlan, WhError> {
                Ok(whcode_app::share::SharePlan {
                    session_id: session_id.to_string(),
                    events: 2,
                    tasks: 1,
                    truncated: false,
                    degraded: whcode_app::share::ShareIssueSummary::default(),
                    confirmation: "token-1".to_string(),
                })
            }
            fn export(
                &self,
                _session_id: &str,
                out: &str,
                confirmation: &str,
            ) -> Result<whcode_app::share::ShareExport, WhError> {
                assert_eq!(confirmation, "token-1", "确认令牌原样回传");
                self.exports.borrow_mut().push(out.to_string());
                Ok(whcode_app::share::ShareExport {
                    path: out.to_string(),
                    sha256: "abc".to_string(),
                    bytes: 1,
                    events: 2,
                    tasks: 1,
                    truncated: false,
                    redacted: true,
                    trace_level: "redacted".to_string(),
                    degraded: 0,
                })
            }
            fn plan_revoke(
                &self,
                out: &str,
            ) -> Result<whcode_app::share::ShareRevokePlan, WhError> {
                Ok(whcode_app::share::ShareRevokePlan {
                    path: out.to_string(),
                    bytes: 1,
                    confirmation: "revoke-1".to_string(),
                })
            }
            fn revoke(
                &self,
                out: &str,
                confirmation: &str,
            ) -> Result<whcode_app::share::ShareRevoke, WhError> {
                assert_eq!(confirmation, "revoke-1", "撤销令牌原样回传");
                Ok(whcode_app::share::ShareRevoke {
                    path: out.to_string(),
                    bytes: 1,
                })
            }
        }

        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        let share = Rc::new(StubShare {
            exports: RefCell::new(Vec::new()),
        });
        state.share_source = Some(share.clone());
        state.selected = Some(0);

        let _ = update(&mut state, Message::SharePlanStart);
        let plan = state.share_plan.as_ref().expect("预检结果");
        assert_eq!(plan.events, 2);
        assert!(state.share_status.is_none());
        let _ = view(&state);

        let _ = update(&mut state, Message::ShareCancel);
        assert!(state.share_plan.is_none(), "取消清空");
        assert!(share.exports.borrow().is_empty(), "取消不导出");

        let _ = update(&mut state, Message::SharePlanStart);
        let _ = update(&mut state, Message::ShareConfirm);
        assert!(state.share_plan.is_none(), "确认后清空");
        assert_eq!(share.exports.borrow().len(), 1, "确认后导出一次");
        assert!(
            state
                .share_status
                .as_deref()
                .is_some_and(|text| text.contains("abc")),
            "导出结果可读"
        );

        // 撤销两段式（T474）：预检不删除；确认后清空状态并给出结果。
        let _ = update(&mut state, Message::ShareRevokeStart);
        let revoke = state.share_revoke.as_ref().expect("撤销预检");
        assert_eq!(revoke.bytes, 1);
        let _ = view(&state);
        let _ = update(&mut state, Message::ShareRevokeConfirm);
        assert!(state.share_revoke.is_none(), "确认后清空撤销状态");
        assert!(state.share_last_out.is_none(), "撤销后不再提供入口");
        assert!(
            state
                .share_status
                .as_deref()
                .is_some_and(|text| !text.is_empty()),
            "撤销结果可读"
        );
    }

    /// T479：侧栏收起后主视图顶栏安全区生效，切换可逆且视图可构建。
    #[test]
    fn sidebar_toggle_syncs_safe_area_and_is_reversible() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        assert!(!state.sidebar_collapsed, "默认展开");
        assert_eq!(
            main_window::leading_inset(state.main_chrome.sidebar_collapsed),
            0.0
        );

        let _ = update(&mut state, Message::SidebarToggle);
        assert!(state.sidebar_collapsed, "收起");
        assert_eq!(
            main_window::leading_inset(state.main_chrome.sidebar_collapsed),
            main_window::TOP_OVERLAY_WIDTH,
            "收起时顶栏让出安全区"
        );
        let _ = view(&state);

        let _ = update(&mut state, Message::SidebarToggle);
        assert!(!state.sidebar_collapsed, "展开可逆");
        assert_eq!(
            main_window::leading_inset(state.main_chrome.sidebar_collapsed),
            0.0
        );
    }

    /// T465：二级顶栏返回项目视图——清除选中并回到会话列表，视图可重建。
    #[test]
    fn project_subheader_returns_to_sessions() {
        let source: Rc<dyn ViewSource> = Rc::new(SingleSessionSource);
        let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
        state.selected = Some(0);
        state.view = ViewId::Chat;
        let _ = view(&state);

        let _ = update(&mut state, Message::BackToProject);
        assert!(state.selected.is_none(), "返回项目后不保留选中");
        assert_eq!(state.view, ViewId::Sessions);
        let _ = view(&state);
    }
}
