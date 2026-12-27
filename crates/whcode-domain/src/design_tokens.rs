//! # 界面排版角色表（REC-001／005 增量一；上游 `text-ui-*` 对位）
//!
//! 单一事实源：九个界面文字角色到像素的映射，全部以基础字号 `--ui-font-size`
//! （默认 [`DEFAULT_UI_FONT_SIZE_PX`]＝14px）表达。上游证据：`local/zcode-src/DESIGN.md`
//! （commit 82a618d4）Typography 节 `text-ui-*` 表——`xl`＝基础＋4、`lg`＝＋2、
//! `base`＝＋0、`caption`＝−1、`sm`＝−2、`xs`＝−4、`2xs`＝−5；共享设置标题
//! `settings-title`＝＋10、`settings-title-lg`＝＋16。
//!
//! ## 口径
//!
//! - **角色先于数值**：调用方按内容角色选 [`TypeRole`]，不按视觉偏好手写像素；
//! - **2xs 是受限例外**（上游明文）：低于 `xs` 下限，仅少数紧凑标注可用；
//! - 本模块是角色表与**数值单一事实源**：`theme_tokens::spec` 的圆角／字号常量由此派生；
//!   终端强调映射（[`TypeRole::terminal_emphasis`]／[`Elevation::terminal_border`]）供
//!   TUI 消费；CUI 为纯文本 CLI、无终端样式面（无 ratatui／crossterm 依赖），按有意差异
//!   登记，不适用 px 字号／圆角／阴影；
//! - 与主题色值表（`theme_tokens`）互不依赖：色值表管颜色，本表管字号；既有六套主题
//!   的精确色值不因本表受到任何影响。

/// 默认基础字号（px）；对应上游 `--ui-font-size` 缺省 14px 与设置页 Appearance 默认值。
pub const DEFAULT_UI_FONT_SIZE_PX: i32 = 14;

/// 界面排版角色（上游 `text-ui-*` 九项的稳定枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TypeRole {
    /// 一级阅读标题（Markdown `h1` 等）。
    Xl,
    /// 二级阅读标题（Markdown `h2` 等）。
    Lg,
    /// 正文与主界面文字（`h3`—`h6`、常见按钮、区块标题）。
    Base,
    /// 紧凑辅助文字（比正文低一档）。
    Caption,
    /// 次级说明（辅助信息、帮助文字、Tooltip、行内代码）。
    Sm,
    /// 最小常规标注（`xs` 为常规下限）。
    Xs,
    /// 受限例外（低于 `xs` 下限，仅少数紧凑标注）。
    TwoXs,
    /// 共享设置页区块标题（默认字号）。
    SettingsTitle,
    /// 共享设置页区块标题（大屏档）。
    SettingsTitleLg,
}

impl TypeRole {
    /// 全部角色（稳定顺序：字号由大到小后接设置标题两档）。
    pub const ALL: [TypeRole; 9] = [
        TypeRole::Xl,
        TypeRole::Lg,
        TypeRole::Base,
        TypeRole::Caption,
        TypeRole::Sm,
        TypeRole::Xs,
        TypeRole::TwoXs,
        TypeRole::SettingsTitle,
        TypeRole::SettingsTitleLg,
    ];

    /// 稳定键名（与上游 `text-ui-*` 同名；配置与 CSS 变量名共用）。
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Xl => "text-ui-xl",
            Self::Lg => "text-ui-lg",
            Self::Base => "text-ui-base",
            Self::Caption => "text-ui-caption",
            Self::Sm => "text-ui-sm",
            Self::Xs => "text-ui-xs",
            Self::TwoXs => "text-ui-2xs",
            Self::SettingsTitle => "text-ui-settings-title",
            Self::SettingsTitleLg => "text-ui-settings-title-lg",
        }
    }

    /// 相对基础字号的像素偏移（上游表的差值列）。
    #[must_use]
    pub const fn delta_px(self) -> i32 {
        match self {
            Self::Xl => 4,
            Self::Lg => 2,
            Self::Base => 0,
            Self::Caption => -1,
            Self::Sm => -2,
            Self::Xs => -4,
            Self::TwoXs => -5,
            Self::SettingsTitle => 10,
            Self::SettingsTitleLg => 16,
        }
    }

    /// 给定基础字号时的像素值。
    ///
    /// 下界钳制为 1px：极端小的基础字号不会产生 0 或负像素（上游未定义该情形，
    /// 这里给出可判定的保守边界，不静默产出非法值）。
    #[must_use]
    pub const fn px(self, ui_font_size_px: i32) -> i32 {
        let value = ui_font_size_px + self.delta_px();
        if value < 1 { 1 } else { value }
    }

    /// 默认基础字号（14px）下的像素值（上游表的默认列）。
    #[must_use]
    pub const fn default_px(self) -> i32 {
        self.px(DEFAULT_UI_FONT_SIZE_PX)
    }
}

/// 圆角层级（上游 `DESIGN.md` Radius 节 `rounded-*` 类名对位）。
///
/// 像素值按 Tailwind v4 默认标度落值（克隆不含 `node_modules`，标 `[待验证]`：
/// 若实机对照不同，按上游 DESIGN.md 修订触发重估）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Radius {
    /// `rounded-sm`（最小层级，嵌套下限）。
    Sm,
    /// `rounded-md`。
    Md,
    /// `rounded-lg`（基本控件缺省）。
    Lg,
    /// `rounded-xl`（首个圆角容器缺省）。
    Xl,
    /// `rounded-2xl`（仅上游批准的例外：主输入壳、会话状态浮层、Toast、品牌图标底板等）。
    TwoXl,
    /// `rounded-full`（圆；不参与容器嵌套层级）。
    Full,
}

impl Radius {
    /// 全部层级。
    pub const ALL: [Radius; 6] = [
        Radius::Sm,
        Radius::Md,
        Radius::Lg,
        Radius::Xl,
        Radius::TwoXl,
        Radius::Full,
    ];

    /// 稳定类名（与上游 `rounded-*` 同名）。
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sm => "rounded-sm",
            Self::Md => "rounded-md",
            Self::Lg => "rounded-lg",
            Self::Xl => "rounded-xl",
            Self::TwoXl => "rounded-2xl",
            Self::Full => "rounded-full",
        }
    }

    /// 圆角像素值（Tailwind v4 默认标度；`Full` 用 9999 表示胶囊／圆）。
    #[must_use]
    pub const fn px(self) -> i32 {
        match self {
            Self::Sm => 4,
            Self::Md => 6,
            Self::Lg => 8,
            Self::Xl => 12,
            Self::TwoXl => 16,
            Self::Full => 9999,
        }
    }

    /// 基本控件在给定最近圆角父容器下的缺省圆角（上游 Radius 节 Basic controls 表）：
    /// 无父容器或 `xl` 及以上 → `lg`；`lg` → `md`；`md`／`sm` → `sm`。
    ///
    /// `Full` 不属容器层级（上游表未列），缺省按 `lg` 保守处理。
    #[must_use]
    pub const fn control_for(container: Option<Radius>) -> Radius {
        match container {
            None | Some(Radius::Xl | Radius::TwoXl | Radius::Full) => Radius::Lg,
            Some(Radius::Lg) => Radius::Md,
            Some(Radius::Md | Radius::Sm) => Radius::Sm,
        }
    }
}

/// 层级（上游 `DESIGN.md` Elevation and Depth 节的四级；克制使用阴影，
/// 先靠背景对比、边框与圆角分层，再考虑阴影强度）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Elevation {
    /// 无阴影（结构来自背景对比）。
    Base,
    /// 轻微边框分隔（不上阴影）。
    Surface,
    /// 菜单／浮层／对话框（上游 `shadow-md`）。
    Overlay,
    /// Toast、重要浮动卡片或罕见强调面板（上游 `shadow-lg`）。
    Attention,
}

/// 会话状态浮层的专用阴影变量（上游：`--shadow-status-panel`，软而宽扩散、无重底边；
/// 聚焦时保留）。
pub const STATUS_PANEL_SHADOW_VAR: &str = "--shadow-status-panel";

impl Elevation {
    /// 全部层级（由低到高）。
    pub const ALL: [Elevation; 4] = [
        Elevation::Base,
        Elevation::Surface,
        Elevation::Overlay,
        Elevation::Attention,
    ];

    /// 稳定键名。
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Surface => "surface",
            Self::Overlay => "overlay",
            Self::Attention => "attention",
        }
    }

    /// 上游阴影类名（`none` 表示不使用阴影；`Surface` 以边框为主，同样不上阴影）。
    #[must_use]
    pub const fn shadow(self) -> &'static str {
        match self {
            Self::Base | Self::Surface => "none",
            Self::Overlay => "shadow-md",
            Self::Attention => "shadow-lg",
        }
    }

    /// 终端是否以边框承载该层级（TUI 消费，REC-001 四端消费）：
    /// `Overlay`／`Attention` 为浮层，画边框区分；`Base`／`Surface` 靠底纹与留白，不画框。
    #[must_use]
    pub const fn terminal_border(self) -> bool {
        matches!(self, Self::Overlay | Self::Attention)
    }
}

/// 终端强调档（TUI 消费；终端无 px 字号，用字重与明暗表达排版角色）。
///
/// 映射口径：标题类角色（`xl`／`lg`／设置标题两档）→ [`Emphasis::Strong`]；
/// 正文 → [`Emphasis::Normal`]；低于正文的辅助角色（`caption`／`sm`／`xs`／`2xs`）→
/// [`Emphasis::Muted`]。这是语义消费，不是像素复制：终端字号由用户终端决定，本档只
/// 决定字重／明暗。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Emphasis {
    /// 强调（加粗）：标题类。
    Strong,
    /// 常规（默认字重）：正文。
    Normal,
    /// 弱化（变暗）：辅助与最小标注。
    Muted,
}

impl TypeRole {
    /// 终端强调档（TUI 消费）：把排版角色映射为终端可表达的字重／明暗。
    #[must_use]
    pub const fn terminal_emphasis(self) -> Emphasis {
        match self {
            Self::Xl | Self::Lg | Self::SettingsTitle | Self::SettingsTitleLg => Emphasis::Strong,
            Self::Base => Emphasis::Normal,
            Self::Caption | Self::Sm | Self::Xs | Self::TwoXs => Emphasis::Muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn default_values_match_upstream_table() {
        let table = [
            (TypeRole::Xl, 18),
            (TypeRole::Lg, 16),
            (TypeRole::Base, 14),
            (TypeRole::Caption, 13),
            (TypeRole::Sm, 12),
            (TypeRole::Xs, 10),
            (TypeRole::TwoXs, 9),
            (TypeRole::SettingsTitle, 24),
            (TypeRole::SettingsTitleLg, 30),
        ];
        for (role, expected) in table {
            assert_eq!(role.default_px(), expected, "{} 默认像素", role.key());
        }
    }

    #[test]
    fn values_follow_custom_base_font_size() {
        for role in TypeRole::ALL {
            assert_eq!(
                role.px(16),
                role.delta_px() + 16,
                "{} 在 16px 基础下的像素",
                role.key()
            );
            assert_eq!(
                role.px(DEFAULT_UI_FONT_SIZE_PX) + 2,
                role.px(16),
                "{} 随基础字号平移",
                role.key()
            );
        }
    }

    #[test]
    fn keys_are_unique_and_roles_cover_all() {
        let keys: BTreeSet<&'static str> = TypeRole::ALL.iter().map(|role| role.key()).collect();
        assert_eq!(keys.len(), TypeRole::ALL.len(), "角色键必须唯一");
        assert!(keys.contains("text-ui-xl"));
        assert!(keys.contains("text-ui-2xs"));
        assert!(keys.contains("text-ui-settings-title-lg"));
    }

    #[test]
    fn tiny_base_font_size_is_clamped_to_one() {
        assert_eq!(TypeRole::TwoXs.px(1), 1, "不得产出 0 或负像素");
        assert_eq!(TypeRole::TwoXs.px(4), 1);
    }

    #[test]
    fn radius_scale_matches_tailwind_v4_defaults() {
        assert_eq!(Radius::Sm.px(), 4);
        assert_eq!(Radius::Md.px(), 6);
        assert_eq!(Radius::Lg.px(), 8);
        assert_eq!(Radius::Xl.px(), 12);
        assert_eq!(Radius::TwoXl.px(), 16);
        assert_eq!(Radius::Full.px(), 9999);
    }

    #[test]
    fn control_radius_follows_parent_nesting_table() {
        assert_eq!(Radius::control_for(None), Radius::Lg, "无父容器缺省 lg");
        assert_eq!(
            Radius::control_for(Some(Radius::Xl)),
            Radius::Lg,
            "xl 父容器下控件仍 lg"
        );
        assert_eq!(Radius::control_for(Some(Radius::TwoXl)), Radius::Lg);
        assert_eq!(Radius::control_for(Some(Radius::Lg)), Radius::Md);
        assert_eq!(Radius::control_for(Some(Radius::Md)), Radius::Sm);
        assert_eq!(
            Radius::control_for(Some(Radius::Sm)),
            Radius::Sm,
            "sm 为下限"
        );
    }

    #[test]
    fn elevation_levels_map_to_upstream_shadows() {
        assert_eq!(Elevation::ALL.len(), 4, "四个层级");
        assert_eq!(Elevation::Base.shadow(), "none");
        assert_eq!(Elevation::Surface.shadow(), "none", "Surface 靠边框不分隔");
        assert_eq!(Elevation::Overlay.shadow(), "shadow-md");
        assert_eq!(Elevation::Attention.shadow(), "shadow-lg");
        assert_eq!(STATUS_PANEL_SHADOW_VAR, "--shadow-status-panel");
    }

    #[test]
    fn terminal_emphasis_maps_roles_to_terminal_weights() {
        assert_eq!(TypeRole::Xl.terminal_emphasis(), Emphasis::Strong);
        assert_eq!(TypeRole::Lg.terminal_emphasis(), Emphasis::Strong);
        assert_eq!(
            TypeRole::SettingsTitle.terminal_emphasis(),
            Emphasis::Strong
        );
        assert_eq!(
            TypeRole::SettingsTitleLg.terminal_emphasis(),
            Emphasis::Strong
        );
        assert_eq!(TypeRole::Base.terminal_emphasis(), Emphasis::Normal);
        assert_eq!(TypeRole::Caption.terminal_emphasis(), Emphasis::Muted);
        assert_eq!(TypeRole::Sm.terminal_emphasis(), Emphasis::Muted);
        assert_eq!(TypeRole::Xs.terminal_emphasis(), Emphasis::Muted);
        assert_eq!(TypeRole::TwoXs.terminal_emphasis(), Emphasis::Muted);
    }

    #[test]
    fn terminal_border_only_for_floating_layers() {
        assert!(!Elevation::Base.terminal_border(), "base 不画边框");
        assert!(!Elevation::Surface.terminal_border(), "surface 靠底纹");
        assert!(Elevation::Overlay.terminal_border(), "浮层画边框");
        assert!(Elevation::Attention.terminal_border(), "强调浮层画边框");
    }
}
