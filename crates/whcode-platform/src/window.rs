//! 桌面窗口装饰风格、Windows 构建号与内容圆角外沿（T479／FR-849、ADR-146 z.M.074）。
//!
//! 平台差异必须收敛在本 crate（NFR-101）：GUI 顶栏不判断平台或 UA，只消费这里注入的
//! 风格与圆角口径。上游 4.2.0 的规则是 Windows／Linux 主窗口无边框、自绘窗控，macOS
//! 用系统红绿灯；内容面板外沿按 Windows 11／10 与最大化状态裁决（见对等矩阵
//! `ui-surface-registry.toml` 的 z.M.074 条目）。

use std::sync::OnceLock;

/// Windows 11 的 DWM 圆角能力边界（build ≥ 22000，`docs/ui/windows-titlebar-menu.md`）。
const WINDOWS_11_BUILD: u32 = 22_000;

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
/// macOS 由系统画红绿灯；其余桌面平台按上游规则为自绘（无边框窗口）。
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

/// 当前系统的构建号（ADR-146 D5）。
///
/// 仅 Windows 有值：经 `reg` 只读查询 `CurrentBuild`（不引入 Win32 FFI／`unsafe`，NFR-215）；
/// 非 Windows 或查询失败返回 `None`（不把未知状态误判为某个 Windows 版本）。
#[must_use]
pub fn os_build() -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                "/v",
                "CurrentBuild",
            ])
            .output();
        output
            .ok()
            .and_then(|out| parse_current_build(&String::from_utf8_lossy(&out.stdout)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// 内容面板外沿的圆角口径（ADR-146 D5）。
///
/// 只描述“按系统裁决出的外沿语义”，GUI 据此在普通／最大化时选择圆角或直角；不判断
/// 平台本身（判定由本模块完成）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopCornerProfile {
    /// Windows 11（build ≥ 22000）：DWM 原生圆角；最大化时内容面板转直角。
    Windows11,
    /// Windows 10：保持既有外圆角与完整弱边框。
    Windows10,
    /// 非 Windows 或构建号未知：保持改动前样式，不误判为 Windows 10。
    Unknown,
}

/// 当前进程的内容圆角口径（惰性查询一次并缓存）。
#[must_use]
pub fn desktop_corner_profile() -> DesktopCornerProfile {
    static PROFILE: OnceLock<DesktopCornerProfile> = OnceLock::new();
    *PROFILE.get_or_init(compute_corner_profile)
}

fn compute_corner_profile() -> DesktopCornerProfile {
    classify_build(os_build())
}

/// 构建号 → 圆角口径（纯函数；`None` 表示未知）。
fn classify_build(build: Option<u32>) -> DesktopCornerProfile {
    match build {
        Some(value) if value >= WINDOWS_11_BUILD => DesktopCornerProfile::Windows11,
        Some(_) => DesktopCornerProfile::Windows10,
        None => DesktopCornerProfile::Unknown,
    }
}

/// 无边框窗口的平台专属设置（z.M.074／ADR-146 D1）。
///
/// Windows：开启无边框窗口阴影与 DWM 圆角（`undecorated_shadow`／`corner_preference:
/// Round`）；其余平台返回 iced 的默认平台设置（不套用 Windows 语义）。所有平台分支
/// 收敛在本 crate（NFR-101）：前端只按结果构造 `window::Settings`。
///
/// 仅在启用 `iced` feature 时可用（依赖 iced 的 crate 启用，NFR-102）。
#[cfg(feature = "iced")]
#[must_use]
pub fn window_platform_specific() -> iced_core::window::settings::PlatformSpecific {
    #[cfg(target_os = "windows")]
    {
        use iced_core::window::settings::{PlatformSpecific, platform::CornerPreference};
        PlatformSpecific {
            drag_and_drop: true,
            skip_taskbar: false,
            undecorated_shadow: true,
            corner_preference: CornerPreference::Round,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Linux／macOS／其他：沿用 iced 默认平台设置（不套用 Windows 的阴影与圆角语义）。
        iced_core::window::settings::PlatformSpecific::default()
    }
}

/// 从 `reg query ... /v CurrentBuild` 输出中解析构建号（容错：找不到即 `None`）。
#[cfg(any(target_os = "windows", test))]
fn parse_current_build(text: &str) -> Option<u32> {
    for line in text.lines() {
        if line.contains("CurrentBuild") {
            return line.split_whitespace().next_back()?.parse().ok();
        }
    }
    None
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

    /// 构建号解析：命中行末位数字；无命中返回 `None`。
    #[test]
    fn parse_current_build_reads_last_token() {
        let sample = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    CurrentBuild    REG_SZ    22631\r\n";
        assert_eq!(parse_current_build(sample), Some(22_631));
        assert_eq!(parse_current_build("no build here"), None);
    }

    /// 口径分类：≥ 22000 为 Windows 11，低于为 Windows 10，缺失为未知。
    #[test]
    fn profile_classifies_build_thresholds() {
        assert_eq!(
            classify_build(Some(22_000)),
            DesktopCornerProfile::Windows11
        );
        assert_eq!(
            classify_build(Some(22_631)),
            DesktopCornerProfile::Windows11
        );
        assert_eq!(
            classify_build(Some(19_045)),
            DesktopCornerProfile::Windows10
        );
        assert_eq!(classify_build(None), DesktopCornerProfile::Unknown);
    }

    /// 口径在进程内稳定（缓存语义）。
    #[test]
    fn profile_is_stable_across_calls() {
        assert_eq!(desktop_corner_profile(), desktop_corner_profile());
    }

    /// 平台专属设置（需 `iced` feature）：Windows 开阴影与 DWM 圆角，其余平台为默认。
    #[cfg(all(feature = "iced", test))]
    #[test]
    fn window_platform_specific_follows_platform() {
        let spec = window_platform_specific();
        #[cfg(target_os = "windows")]
        {
            use iced_core::window::settings::platform::CornerPreference;
            assert!(spec.drag_and_drop);
            assert!(!spec.skip_taskbar);
            assert!(spec.undecorated_shadow);
            assert_eq!(spec.corner_preference, CornerPreference::Round);
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert_eq!(
                spec,
                iced_core::window::settings::PlatformSpecific::default()
            );
        }
    }
}
