//! 主题枚举与布局刻度常量（GuiTheme 与间距／字号／窗口常量）。

use crate::*;

use iced::widget::{container, scrollable};
use iced::{Background, Border, Color, Shadow, Size, Theme};

/// 窗口初始逻辑尺寸（与 FR-712 的预算口径一致）。
pub(crate) const WINDOW_SIZE: Size = Size::new(1200.0, 800.0);

/// 窗口图标（FR-765、ADR-061）：`assets/brand/logo.svg` 经
/// `.github/scripts/make-brand-assets.py` 派生的 64×64 原始 RGBA。
///
/// 用原始 RGBA 而不是 PNG：GUI 不为一张图标引入图像解码依赖（依赖最小化，NFR-215）。
pub(crate) const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../assets/brand/icon-64.rgba");
/// 图标边长（像素），与生成脚本的 `GUI_ICON_SIZE` 必须一致。
pub(crate) const WINDOW_ICON_SIZE: u32 = 64;

/// 内置字体子集（FR-716／ADR-028）：完整字体在 `assets/fonts/source`，
/// 这里只嵌入 `.github/scripts/subset-fonts.py` 生成的子集，避免整份 CJK 字体常驻。
pub(crate) const FONT_INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.subset.ttf");
pub(crate) const FONT_NOTO: &[u8] =
    include_bytes!("../assets/fonts/NotoSansCJKsc-Regular.subset.otf");
pub(crate) const FONT_JETBRAINS: &[u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.subset.ttf");
pub(crate) const FONT_SARASA: &[u8] =
    include_bytes!("../assets/fonts/SarasaMonoSC-Regular.subset.ttf");

/// GUI 主题（六套：既有四套铁律精确色值 FR-612／FR-713；whcode 系 FR-739 为
/// GUI 间距（u16 形态，取自 `theme_tokens::spec`；1／3／5／7 为亚网格微调，允许字面量）。
pub(crate) const SP_0_5: u16 = whcode_domain::theme_tokens::spec::SPACE_0_5;
pub(crate) const SP_1: u16 = whcode_domain::theme_tokens::spec::SPACE_1;
pub(crate) const SP_1_5: u16 = whcode_domain::theme_tokens::spec::SPACE_1_5;
pub(crate) const SP_2: u16 = whcode_domain::theme_tokens::spec::SPACE_2;
pub(crate) const SP_2_5: u16 = whcode_domain::theme_tokens::spec::SPACE_2_5;
pub(crate) const SP_3: u16 = whcode_domain::theme_tokens::spec::SPACE_3;
pub(crate) const SP_4: u16 = whcode_domain::theme_tokens::spec::SPACE_4;
pub(crate) const SP_5: u16 = whcode_domain::theme_tokens::spec::SPACE_5;

/// GUI 间距的 f32 形态（`spacing` 接受 `Into<Pixels>`，`Pixels: From<f32>`）。
pub(crate) const SPF_0_5: f32 = SP_0_5 as f32;
pub(crate) const SPF_1: f32 = SP_1 as f32;
pub(crate) const SPF_1_5: f32 = SP_1_5 as f32;
pub(crate) const SPF_2: f32 = SP_2 as f32;
pub(crate) const SPF_2_5: f32 = SP_2_5 as f32;
pub(crate) const SPF_3: f32 = SP_3 as f32;

/// 无边框窗口右上角自绘窗控单按钮宽（对齐 Windows 原生 caption button 列宽，逻辑像素）。
pub(crate) const CAPTION_BUTTON_WIDTH: f32 = 46.0;
/// 无边框窗口右上角自绘窗控单按钮高（对齐 Windows 原生 caption button 行高，逻辑像素）。
pub(crate) const CAPTION_BUTTON_HEIGHT: f32 = 32.0;
/// 顶栏窗控区总宽（主菜单＋最小化／最大化／关闭，含 2px 间距）。
pub(crate) const CAPTION_CLUSTER_WIDTH: f32 = CAPTION_BUTTON_WIDTH * 4.0 + SPF_0_5 * 3.0;

/// GUI 字号（f32 形态，唯一取自 `theme_tokens::spec` 的七级体系）。
///
/// ADR-102 校准：此前散落 11／15／20 三个**不在七级内**的字面量，且改动 spec 常量
/// 不会生效。现统一为别名常量——改 spec 即全局生效，代码里不再出现字号字面量。
pub(crate) const FONT_XS: f32 = whcode_domain::theme_tokens::spec::UI_FONT_XS as f32;
pub(crate) const FONT_SM: f32 = whcode_domain::theme_tokens::spec::UI_FONT_SM as f32;
pub(crate) const FONT_CAPTION: f32 = whcode_domain::theme_tokens::spec::UI_FONT_CAPTION as f32;
pub(crate) const FONT_BASE: f32 = whcode_domain::theme_tokens::spec::UI_FONT_BASE as f32;
pub(crate) const FONT_LG: f32 = whcode_domain::theme_tokens::spec::UI_FONT_LG as f32;
pub(crate) const FONT_XL: f32 = whcode_domain::theme_tokens::spec::UI_FONT_XL as f32;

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
    pub(crate) const fn next(self) -> Self {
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
    pub(crate) fn iced(self) -> Theme {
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
    pub(crate) fn scrollbar(self) -> scrollable::Style {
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
