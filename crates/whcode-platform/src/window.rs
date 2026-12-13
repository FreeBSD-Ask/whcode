//! 桌面窗口装饰风格（T479／FR-849）。
//!
//! 平台差异必须收敛在本 crate（NFR-101）：GUI 顶栏不判断平台或 UA，只消费这里注入的
//! 风格。上游 ZCode 的规则是 Windows／Linux 主窗口无边框、自绘窗控，macOS 用系统红绿灯；
//! WHCode 当前 GUI 窗口保留系统装饰（`window::Settings` 默认），因此装配根注入的风格
//! 如实反映“系统绘制窗控”，自绘窗控只在无装饰窗口下启用（见
//! `docs/automations-main-window-drag-region.md` 的差异登记）。

/// 桌面窗口的窗控呈现方式（GUI 顶栏据此决定是否画最小化／最大化／关闭）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowControlsStyle {
    /// 前端自绘窗控（无边框窗口）。
    Inline,
    /// 系统绘制窗控（macOS 红绿灯等），顶栏不再画窗控。
    System,
}

/// 当前平台的窗控风格。
///
/// macOS 由系统画红绿灯；其余桌面平台按上游规则为自绘。WHCode 的窗口当前有系统装饰，
/// 装配根据此把 [`WindowControlsStyle::System`] 传给 GUI，避免出现双份窗控。
#[must_use]
pub const fn window_controls_style() -> WindowControlsStyle {
    #[cfg(target_os = "macos")]
    {
        WindowControlsStyle::System
    }
    #[cfg(not(target_os = "macos"))]
    {
        WindowControlsStyle::Inline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 风格与平台一致：macOS 系统窗控，其余自绘。
    #[test]
    fn style_matches_platform() {
        #[cfg(target_os = "macos")]
        assert_eq!(window_controls_style(), WindowControlsStyle::System);
        #[cfg(not(target_os = "macos"))]
        assert_eq!(window_controls_style(), WindowControlsStyle::Inline);
    }
}
