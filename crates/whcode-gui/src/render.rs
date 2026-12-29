//! 文本渲染、字体与样式辅助（颜色、控件样式、hairline）。

use crate::*;

use std::sync::atomic::{AtomicU32, Ordering};

use iced::widget::{button, column, container, rich_text, span, text, text_input};
use iced::{Background, Border, Color, Element, Font, Length, Shadow};

/// 字符是否属于 CJK 区（汉字、假名、CJK 标点与全角符号）。
pub(crate) fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF
    )
}

/// 四类文本的字体（FR-716）：比例／等宽 × 拉丁／CJK。
pub(crate) fn font_for(cjk: bool, mono: bool) -> Font {
    match (mono, cjk) {
        (false, false) => Font::with_name("Inter"),
        (false, true) => Font::with_name("Noto Sans CJK SC"),
        (true, false) => Font::with_name("JetBrains Mono"),
        (true, true) => Font::with_name("Sarasa Mono SC"),
    }
}

/// 按字号缩放百分比换算显示尺寸（T445；设置面板字号预览行显式用）。
pub(crate) fn scaled_font(base: f32, scale: u8) -> f32 {
    base * f32::from(scale) / 100.0
}

/// 进程级字号百分比（T445 全局渲染缩放）：所有视图文本经此换算。
///
/// GUI 视图在单一主线程构建；字号设置消息与启动恢复在改动时写入，渲染时读取。
/// 默认 100（不缩放）。测试不断言渲染尺寸，故静态取值不造成断言污染；需要尺寸的
/// 测试在末尾复位，避免跨用例串扰。
pub(crate) static FONT_SCALE_PERCENT: AtomicU32 = AtomicU32::new(FONT_SCALE_DEFAULT as u32);

/// 读取当前全局字号百分比。
pub(crate) fn current_font_scale_percent() -> u32 {
    FONT_SCALE_PERCENT.load(Ordering::Relaxed)
}

/// 同步进程级字号缩放（字号设置消息与启动恢复调用）。
pub(crate) fn set_font_scale_percent(scale: u8) {
    FONT_SCALE_PERCENT.store(u32::from(scale), Ordering::Relaxed);
}

/// 全局渲染缩放后的文本字号（T445；跨整棵视图树生效，默认不缩放）。
pub(crate) fn scaled_size(base: f32) -> f32 {
    base * current_font_scale_percent() as f32 / 100.0
}

/// 按“拉丁 / CJK”切分文本，保证每段显式使用对应字体（不依赖回退顺序）。
pub(crate) fn split_runs(line: &str) -> Vec<(bool, &str)> {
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
pub(crate) fn rich_line(line: &str, mono: bool, size: f32) -> Element<'static, Message> {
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
pub(crate) fn colored_line(
    line: &str,
    mono: bool,
    size: f32,
    color: Color,
) -> Element<'static, Message> {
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
pub(crate) fn diff_line_color(theme: GuiTheme, marker: char) -> Color {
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
pub(crate) fn mirrored_order<T>(rtl: bool, children: Vec<T>) -> Vec<T> {
    if rtl {
        let mut ordered = children;
        ordered.reverse();
        ordered
    } else {
        children
    }
}

/// 冻结值合法性由 `whcode-domain::theme_tokens` 测试保证，此处只做不可失败解析的
/// 显式收口（失败即冻结值被改动，属编译期常量缺陷，panic 信息可定位）。
/// 冻结色值（`#RRGGBB`）→ iced 颜色；非法值即模块不变量失败。
pub(crate) fn token_color(hex: &str) -> Color {
    let (r, g, b) = whcode_domain::theme_tokens::parse_rgb(hex)
        .expect("theme_tokens 冻结色值必须为合法 #RRGGBB（模块测试保证）");
    Color::from_rgb8(r, g, b)
}

pub(crate) fn whcode_colors(tokens: whcode_domain::theme_tokens::ThemeTokens) -> (Color, Color) {
    (
        token_color(tokens.background),
        token_color(tokens.foreground),
    )
}

/// 解析 `#RRGGBB` 或 `rgba(r,g,b,a)` 为 iced 颜色（ADR-102 扩展语义色板用）。
///
/// 冻结值合法性由 `whcode-domain::theme_tokens` 的测试保证；此处只做不可失败收口，
/// 非法输入退化为透明（渲染不得 panic）。
pub(crate) fn token_color_any(value: &str) -> Color {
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
pub(crate) fn ui_palette(
    theme: GuiTheme,
) -> Option<&'static whcode_domain::theme_tokens::UiPalette> {
    match theme {
        GuiTheme::WhcodeDay => Some(whcode_domain::theme_tokens::WHCODE_DAY.ui),
        GuiTheme::WhcodeNight => Some(whcode_domain::theme_tokens::WHCODE_NIGHT.ui),
        _ => None,
    }
}

/// 侧栏条目样式（ADR-102）：选中用 `card_selected` 圆角块、悬停用弱表面、未选中透明；
/// 文字选中为主前景、未选中为次级前景。
/// 四套铁律主题无扩展色板时保持原纯反色（不改变其观感）。
pub(crate) fn sidebar_style(
    theme: GuiTheme,
    selected: bool,
    status: button::Status,
) -> button::Style {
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
pub(crate) enum Emphasis {
    /// 主操作：`primary` 填充 + `primary_foreground` 文字。
    Primary,
    /// 次操作：`secondary` 填充 + 1px 描边。
    Secondary,
    /// 弱操作：透明底，悬停出 `surface_hover`。
    Ghost,
}

/// 控件配色。whcode 系取 `theme_tokens` 冻结语义色板；四套铁律主题回退
/// “背景＋前景”双色（边框也取前景，不引入色板外色值，守住 ADR-041 决策 2）。
pub(crate) struct ControlColors {
    primary: Color,
    primary_foreground: Color,
    secondary: Color,
    ghost_hover: Color,
    border: Color,
    pub(crate) border_hover: Color,
    pub(crate) text: Color,
    pub(crate) subtle: Color,
    card: Color,
    input: Color,
    input_focused: Color,
    selection: Color,
    pub(crate) tag: Color,
    card_selected: Color,
}

pub(crate) fn control_colors(theme: GuiTheme) -> ControlColors {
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
pub(crate) fn control_radius() -> iced::border::Radius {
    iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_MD))
}

/// 操作按钮样式（ADR-102）：默认／悬停／按下／禁用四态都有可见反馈，
/// 让“哪里可点”由填充与描边表达，而不是靠用户记忆键位。
pub(crate) fn control_button_style(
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
pub(crate) fn card_style(theme: GuiTheme) -> container::Style {
    card_style_radius(
        theme,
        f32::from(whcode_domain::theme_tokens::spec::RADIUS_XL),
    )
}

/// 内容面板样式（z.M.074／ADR-146 D5）：与 [`card_style`] 同底同边，圆角按
/// `main_window::content_corner_radius` 口径取值（Windows 11 最大化转直角）。
pub(crate) fn card_style_radius(theme: GuiTheme, radius: f32) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        text_color: None,
        background: Some(Background::Color(colors.card)),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(radius),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// 1px 分隔线（ADR-102 细粒度对齐）：whcode 的顶栏有 `border-b`、状态栏有上边线，
/// iced 的 Border 四边同宽，故用 1px 空容器画单边线。
pub(crate) fn hairline<'a>(theme: GuiTheme) -> Element<'a, Message> {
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
/// whcode DESIGN：普通输入是 `rounded-lg`，只有“主聊天输入壳”是获批的 `rounded-2xl` 例外。
pub(crate) fn composer_style(theme: GuiTheme) -> container::Style {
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
pub(crate) fn rail_segment_style(theme: GuiTheme, active: bool) -> container::Style {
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

/// 思考档位阶梯条分段样式（z.K.123／FR-839）：填充段用主色，未填充段用次级色降透明。
pub(crate) fn ladder_segment_style(theme: GuiTheme, filled: bool) -> container::Style {
    let colors = control_colors(theme);
    let color = if filled {
        colors.primary
    } else {
        Color {
            a: 0.25,
            ..colors.subtle
        }
    };
    container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: iced::border::radius(1.0),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// 提示气泡样式（z.K.123）：卡片底 + 1px 边框 + 中圆角，与弹出浮层同口径。
pub(crate) fn tooltip_style(theme: GuiTheme) -> container::Style {
    let colors = control_colors(theme);
    container::Style {
        text_color: Some(colors.text),
        background: Some(Background::Color(colors.card)),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: iced::border::radius(f32::from(whcode_domain::theme_tokens::spec::RADIUS_MD)),
        },
        ..container::Style::default()
    }
}

/// 侧栏面板样式（ADR-102）：`sidebar` 底 + 1px 边框 + `xl` 圆角——whcode 的侧栏
/// 是一块独立面板，靠边框与主区分隔（四套铁律主题无边框，保持原观感）。
pub(crate) fn sidebar_panel_style(theme: GuiTheme) -> container::Style {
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
pub(crate) fn field_style(theme: GuiTheme, status: text_input::Status) -> text_input::Style {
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
/// （如会话的“归档”），不做键位提示——键位不再是界面元素。
pub(crate) fn badge_style(theme: GuiTheme) -> container::Style {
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
