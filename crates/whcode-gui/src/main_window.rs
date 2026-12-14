//! 主视图 48px 顶栏与左侧安全区（T479／FR-849）。
//!
//! 上游依据：4.2.0 基线提交 `82a618d4` 的 `docs/automations-main-window-drag-region.md`。
//! 自动化与插件市场两个主视图不渲染工作区顶栏，而是共用这条 48px 顶栏：面包屑在左、
//! 按钮区在右；按钮区不参与窗口拖动，其余部分可拖动。
//!
//! 边界：本模块只做布局裁决与可见性判定（纯数据、无平台分支、不建线程）；平台窗控风格
//! 由装配根经 `whcode-platform` 注入，Web／手机远控不渲染该顶栏（它们是别的前端）。

/// 顶栏高度（与上游 `h-12` 一致）。
pub const HEADER_HEIGHT: f32 = 48.0;

/// 左上角浮层操作区的宽度：侧栏收起时顶栏左侧让出这块安全区。
pub const TOP_OVERLAY_WIDTH: f32 = 120.0;

/// 辅助主视图：不渲染工作区顶栏，改用 48px 主视图顶栏（自动化、插件市场）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuxView {
    /// 自动化任务主视图。
    Automations,
    /// 插件市场主视图。
    Marketplace,
}

impl AuxView {
    /// 顶栏面包屑与入口的文本键。
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Automations => "gui.aux.automations",
            Self::Marketplace => "gui.aux.marketplace",
        }
    }

    /// 稳定标识（测试与诊断）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automations => "automations",
            Self::Marketplace => "marketplace",
        }
    }
}

/// 渲染表面（桌面 GUI 才会绘制桌面顶栏）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// 桌面 GUI。
    Desktop,
    /// 浏览器 Web 前端。
    Web,
    /// 手机远控前端。
    Mobile,
}

impl Surface {
    /// 是否渲染桌面顶栏：只有桌面渲染；Web 与手机远控不渲染。
    #[must_use]
    pub const fn renders_desktop_header(self) -> bool {
        matches!(self, Self::Desktop)
    }
}

/// 窗控风格（由平台层注入，顶栏内不判断平台）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowControls {
    /// 自绘最小化／最大化／关闭（Windows、Linux 的无边框窗口）。
    Inline,
    /// 系统绘制（macOS 红绿灯等），顶栏不再画窗控。
    System,
}

/// 顶栏配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chrome {
    /// 渲染表面。
    pub surface: Surface,
    /// 窗控风格。
    pub window_controls: WindowControls,
    /// 侧栏是否收起（收起时左上角浮层悬浮在顶栏上）。
    pub sidebar_collapsed: bool,
}

impl Chrome {
    /// 桌面默认：系统窗控、侧栏展开。
    #[must_use]
    pub const fn desktop(window_controls: WindowControls) -> Self {
        Self {
            surface: Surface::Desktop,
            window_controls,
            sidebar_collapsed: false,
        }
    }

    /// 帮助按钮：桌面三平台都显示；Web 与手机远控不渲染顶栏，故也没有按钮。
    #[must_use]
    pub const fn shows_help(self) -> bool {
        self.surface.renders_desktop_header()
    }

    /// 自绘窗控：仅桌面且风格为内联时显示（macOS 由系统画）。
    #[must_use]
    pub const fn shows_window_controls(self) -> bool {
        self.surface.renders_desktop_header()
            && matches!(self.window_controls, WindowControls::Inline)
    }

    /// 自绘窗控的按钮数（最小化、最大化／还原、关闭）；不显示时为 0。
    #[must_use]
    pub const fn window_control_count(self) -> usize {
        if self.shows_window_controls() { 3 } else { 0 }
    }
}

/// 左侧安全区：侧栏收起时让出左上角浮层，展开时不加留白。
#[must_use]
pub const fn leading_inset(sidebar_collapsed: bool) -> f32 {
    if sidebar_collapsed {
        TOP_OVERLAY_WIDTH
    } else {
        0.0
    }
}

/// 顶栏几何分区：左侧安全区、可拖动区、右侧按钮区。
///
/// 不变量：`leading + drag_width + buttons_width <= total_width`，按钮区永远在拖动区
/// 右侧且不重叠；窗口过窄时先压缩拖动区（饱和到 0），不出现负宽度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderLayout {
    /// 左侧安全区。
    pub leading: f32,
    /// 可拖动区宽度。
    pub drag_width: f32,
    /// 右侧按钮区宽度。
    pub buttons_width: f32,
}

impl HeaderLayout {
    /// 按钮区起点（拖动区终点）。
    #[must_use]
    pub fn buttons_start(&self) -> f32 {
        self.leading + self.drag_width
    }

    /// 是否仍有可拖动宽度。
    #[must_use]
    pub fn drags(&self) -> bool {
        self.drag_width > 0.0
    }
}

/// 计算顶栏分区（纯几何；`total_width` 为内容区宽度）。
#[must_use]
pub fn header_layout(total_width: f32, chrome: Chrome, buttons_width: f32) -> HeaderLayout {
    let total = total_width.max(0.0);
    let leading = leading_inset(chrome.sidebar_collapsed).min(total);
    let buttons = buttons_width.max(0.0).min(total - leading);
    let drag_width = (total - leading - buttons).max(0.0);
    HeaderLayout {
        leading,
        drag_width,
        buttons_width: buttons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 侧栏展开不加留白，收起让出浮层宽度。
    #[test]
    fn leading_inset_follows_sidebar_state() {
        assert_eq!(leading_inset(false), 0.0);
        assert_eq!(leading_inset(true), TOP_OVERLAY_WIDTH);
    }

    /// Web 与手机远控不渲染桌面顶栏；桌面渲染。
    #[test]
    fn only_desktop_renders_header() {
        assert!(Surface::Desktop.renders_desktop_header());
        assert!(!Surface::Web.renders_desktop_header());
        assert!(!Surface::Mobile.renders_desktop_header());
        let web = Chrome {
            surface: Surface::Web,
            window_controls: WindowControls::Inline,
            sidebar_collapsed: false,
        };
        assert!(!web.shows_help());
        assert_eq!(web.window_control_count(), 0);
    }

    /// 桌面上自绘窗控三按钮与帮助按钮并存；拖动区与按钮区不重叠。
    #[test]
    fn inline_controls_are_reachable_without_covering_drag_region() {
        let chrome = Chrome::desktop(WindowControls::Inline);
        assert!(chrome.shows_help());
        assert_eq!(chrome.window_control_count(), 3);

        let buttons_width = 3.0 * 32.0 + 32.0; // 三个窗控 + 帮助
        let layout = header_layout(1200.0, chrome, buttons_width);
        assert!(layout.drags(), "宽窗口必须保留拖动区");
        assert!(
            layout.buttons_start() >= layout.leading,
            "按钮区不得进入左侧安全区"
        );
        assert!(
            (layout.buttons_start() + layout.buttons_width) <= 1200.0,
            "按钮区不得越出右缘"
        );
        assert!(layout.drag_width > 0.0);
    }

    /// 系统窗控（macOS）不画自绘窗控，但帮助按钮仍显示。
    #[test]
    fn system_controls_hide_inline_buttons_but_keep_help() {
        let chrome = Chrome::desktop(WindowControls::System);
        assert!(chrome.shows_help());
        assert!(!chrome.shows_window_controls());
        assert_eq!(chrome.window_control_count(), 0);
    }

    /// 侧栏收起时顶栏左侧让出安全区；窗口过窄时拖动区饱和为 0 而不越界。
    #[test]
    fn collapsed_sidebar_reserves_leading_space_and_layout_stays_bounded() {
        let mut chrome = Chrome::desktop(WindowControls::Inline);
        chrome.sidebar_collapsed = true;
        let layout = header_layout(200.0, chrome, 128.0);
        assert_eq!(layout.leading, TOP_OVERLAY_WIDTH);
        assert_eq!(layout.buttons_width, 80.0);
        assert_eq!(layout.drag_width, 0.0);
        assert!(!layout.drags());
        assert!((layout.buttons_start() + layout.buttons_width) <= 200.0);

        let narrow = header_layout(64.0, chrome, 128.0);
        assert_eq!(narrow.leading, 64.0);
        assert_eq!(narrow.buttons_width, 0.0);
        assert_eq!(narrow.drag_width, 0.0);
    }
}
