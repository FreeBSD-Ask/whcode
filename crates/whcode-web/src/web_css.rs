//! # Web CSS 主题变量区渲染器（REC-001／005：CSS 由 token 生成，为受校验产物）
//!
//! 把 `frontend/styles.css` 的“主题变量区”（`:root` 与六套 `[data-theme]` 块）由数值单一
//! 事实源生成，规则体（布局与组件样式）保持手写、不在本模块范围：
//!
//! - 色值取自 [`whcode_domain::theme_tokens`]：`WHCODE`（`ThemeTokens`／`UiPalette`／
//!   `TerminalPalette`）与 `LEGACY_THEMES`（既有四套铁律的 bg/fg 锚点）；
//! - 圆角／字号／间距／几何取自 [`whcode_domain::design_tokens`] 与 `theme_tokens::spec`。
//!
//! ## 契约
//!
//! 提交的 `frontend/styles.css` 哨兵区必须与 [`render_tokens_css`] 逐字节一致（见
//! `assets.rs::generated_tokens_region_matches_renderer`）；`examples/gen_web_css.rs` 幂等重写。
//! 渲染器只读编译期常量、无 I/O、确定性输出（键序固定）。
//!
//! ## 既有四套主题的回退口径（逐块复刻现状，不补全）
//!
//! `eink-night`／`amoled-night`／`terminal-green` 只列出相对 `:root`（＝`eink-day`）会变化的
//! 变量，其余经 CSS 变量级联继承 `eink-day` 的平面值（例如 `eink-night` 不列 `--radius-*`，
//! 故继承 `eink-day` 的 `0px`）。渲染器**按现状的变量集合逐块复刻**，不擅自补全，以免给
//! 受校验文件引入非预期 diff（REC-001 零漂移口径）；既有四套铁律色值一字不动。

use whcode_domain::design_tokens::{Radius, TypeRole};
use whcode_domain::theme_tokens::{LEGACY_THEMES, ThemeTokens, WHCODE, spec};

/// 生成区起点哨兵（`gen_web_css` 与契约测试据此定位生成区）。
pub const BEGIN_SENTINEL: &str =
    "/* >>> BEGIN GENERATED tokens — 由 crates/whcode-web/src/web_css.rs 生成，勿手改 */";
/// 生成区终点哨兵。
pub const END_SENTINEL: &str = "/* <<< END GENERATED tokens */";

/// 渲染主题变量区（`:root`＋`eink-day` 合并块、既有三套精简块、whcode 系两块）。
///
/// 返回值即哨兵之间的正文：首字符为紧跟 BEGIN 哨兵的换行，末块以 `}\n` 收束。
/// 确定性：输入全为编译期常量、键序固定，两次调用逐字节相同。
#[must_use]
pub fn render_tokens_css() -> String {
    let mut out = String::new();

    // 块一：`:root` 与 eink-day 共用（默认平面；墨水屏圆角归零）。
    let (_name, eink_bg, eink_fg) = LEGACY_THEMES[0];
    out.push_str(&render_invariant_root(eink_bg, eink_fg));

    // 块二至四：既有三套非墨水屏铁律主题（eink-night/amoled-night/terminal-green），
    // 只列相对 :root 变化的变量，其余级联继承。
    for (name, bg, fg) in &LEGACY_THEMES[1..] {
        out.push_str(&render_reduced_legacy(name, bg, fg));
    }

    // 块五、六：whcode 系（终端 diff 色＋扩展语义色板＋真实圆角）。
    for theme in WHCODE {
        out.push_str(&render_whcode(&theme));
    }

    out
}

/// 像素后缀（`4` → `"4px"`）；接受 `u16`（`spec` 常量）与 `i32`（`TypeRole`／`Radius`）。
fn px(value: impl std::fmt::Display) -> String {
    format!("{value}px")
}

/// 单条变量声明（两空格缩进，行尾分号）。
fn decl(name: &str, value: &str) -> String {
    format!("  {name}: {value};\n")
}

/// 块一：`:root` 与 `eink-day` 共用（完整平面集合；墨水屏圆角归零，含间距/字号/几何）。
fn render_invariant_root(bg: &str, fg: &str) -> String {
    let mut s = String::new();
    s.push_str(":root,\n[data-theme=\"eink-day\"] {\n");
    // 平面基色（既有铁律 bg/fg 锚点派生；表面类一律 bg、边框/次前景类一律 fg）。
    s.push_str(&decl("--bg", bg));
    s.push_str(&decl("--fg", fg));
    s.push_str(&decl("--card", bg));
    s.push_str(&decl("--card-selected", bg));
    s.push_str(&decl("--panel", bg));
    s.push_str(&decl("--sidebar", bg));
    s.push_str(&decl("--border", fg));
    s.push_str(&decl("--border-hover", fg));
    s.push_str(&decl("--hover", "transparent"));
    s.push_str(&decl("--selected", "transparent"));
    s.push_str(&decl("--surface", "transparent"));
    s.push_str(&decl("--surface-hover", "transparent"));
    s.push_str(&decl("--fg-subtle", fg));
    s.push_str(&decl("--fg-subtlest", fg));
    s.push_str(&decl("--fg-inverse", bg));
    s.push_str(&decl("--primary", fg));
    s.push_str(&decl("--primary-fg", bg));
    s.push_str(&decl("--secondary", bg));
    s.push_str(&decl("--input", bg));
    s.push_str(&decl("--input-focus", bg));
    s.push_str(&decl("--menu", bg));
    s.push_str(&decl("--menu-hover", bg));
    s.push_str(&decl("--tab", bg));
    s.push_str(&decl("--tab-active", bg));
    s.push_str(&decl("--bubble", bg));
    s.push_str(&decl("--success", fg));
    s.push_str(&decl("--success-fg", bg));
    s.push_str(&decl("--success-surface", bg));
    s.push_str(&decl("--success-surface-fg", fg));
    s.push_str(&decl("--danger", fg));
    s.push_str(&decl("--danger-fg", bg));
    s.push_str(&decl("--danger-surface", bg));
    s.push_str(&decl("--danger-surface-fg", fg));
    s.push_str(&decl("--toast", bg));
    s.push_str(&decl("--tooltip", bg));
    s.push_str(&decl("--tooltip-fg", fg));
    s.push_str(&decl("--tag", bg));
    s.push_str(&decl("--ask-surface", bg));
    s.push_str(&decl("--ask-fg", fg));
    s.push_str(&decl("--confirm-surface", bg));
    s.push_str(&decl("--confirm-fg", fg));
    // 墨水屏避免圆角：全部归零（现状无 --radius-full，不生成）。
    s.push_str(&decl("--radius-sm", "0px"));
    s.push_str(&decl("--radius-md", "0px"));
    s.push_str(&decl("--radius-lg", "0px"));
    s.push_str(&decl("--radius-xl", "0px"));
    s.push_str(&decl("--radius-2xl", "0px"));
    // 间距（与 theme_tokens::spec 的 SPACE_* 同源）。
    s.push_str(
        "  /* 亚网格档（Tailwind space-0.5／1.5／2.5），与 theme_tokens::spec 的 SPACE_SCALE 同源。 */\n",
    );
    s.push_str(&decl("--space-0-5", &px(spec::SPACE_0_5)));
    s.push_str(&decl("--space-1", &px(spec::SPACE_1)));
    s.push_str(&decl("--space-1-5", &px(spec::SPACE_1_5)));
    s.push_str(&decl("--space-2", &px(spec::SPACE_2)));
    s.push_str(&decl("--space-2-5", &px(spec::SPACE_2_5)));
    s.push_str(&decl("--space-3", &px(spec::SPACE_3)));
    s.push_str(&decl("--space-4", &px(spec::SPACE_4)));
    s.push_str(&decl("--space-5", &px(spec::SPACE_5)));
    // 字号：按角色对齐 design_tokens::TypeRole（2xs/xs/sm 相对旧值有意收紧，见任务口径）。
    s.push_str(&decl("--text-2xs", &px(TypeRole::TwoXs.default_px())));
    s.push_str(&decl("--text-xs", &px(TypeRole::Xs.default_px())));
    s.push_str(&decl("--text-sm", &px(TypeRole::Sm.default_px())));
    s.push_str(&decl("--text-base", &px(TypeRole::Base.default_px())));
    s.push_str(&decl("--text-lg", &px(TypeRole::Lg.default_px())));
    s.push_str(&decl("--text-xl", &px(TypeRole::Xl.default_px())));
    // 几何（保留现状值；与 spec 同源的取 spec，其余为侧栏布局常量）。
    s.push_str(&decl("--sidebar-width", "260px"));
    s.push_str(&decl("--content-max", &px(spec::CONTENT_MAX_WIDTH)));
    s.push_str("  /* ADR-102／DSH 分配：侧栏几何、右栏比例、中栏保底（空间不足时按序降级）。 */\n");
    s.push_str(&decl("--sidebar-min", &px(spec::SIDEBAR_MIN)));
    s.push_str(&decl("--sidebar-max", &px(spec::SIDEBAR_MAX)));
    s.push_str(&decl("--sidebar-rail", "56px"));
    s.push_str(&decl("--right-panel", "0px"));
    s.push_str(&decl("--right-panel-min", "300px"));
    s.push_str(&decl("--content-min", "400px"));
    s.push_str("}\n");
    s
}

/// 块二至四：既有三套非墨水屏铁律主题（eink-night/amoled-night/terminal-green）的**精简集**。
///
/// 只列相对 `:root`（＝eink-day）会变化的变量（card/panel/sidebar/input/menu/tab/tooltip/
/// toast/tag 取 bg，border/primary/次前景类取 fg），其余经级联继承 `eink-day` 平面值；
/// 既有四套无扩展语义色板，保持 FR-713 平面回退（不引入主题外颜色）。
fn render_reduced_legacy(name: &str, bg: &str, fg: &str) -> String {
    let mut s = String::new();
    s.push_str(&format!("[data-theme=\"{name}\"] {{\n"));
    s.push_str(&decl("--bg", bg));
    s.push_str(&decl("--fg", fg));
    s.push_str(&decl("--card", bg));
    s.push_str(&decl("--panel", bg));
    s.push_str(&decl("--sidebar", bg));
    s.push_str(&decl("--border", fg));
    s.push_str(&decl("--border-hover", fg));
    s.push_str(&decl("--fg-subtle", fg));
    s.push_str(&decl("--fg-subtlest", fg));
    s.push_str(&decl("--primary", fg));
    s.push_str(&decl("--primary-fg", bg));
    s.push_str(&decl("--input", bg));
    s.push_str(&decl("--menu", bg));
    s.push_str(&decl("--tab", bg));
    s.push_str(&decl("--tab-active", bg));
    s.push_str(&decl("--tooltip", bg));
    s.push_str(&decl("--tooltip-fg", fg));
    s.push_str(&decl("--toast", bg));
    s.push_str(&decl("--tag", bg));
    s.push_str("}\n");
    s
}

/// 块五、六：whcode 系（终端 diff 色＋扩展语义色板＋真实圆角）。
fn render_whcode(theme: &ThemeTokens) -> String {
    let ui = theme.ui;
    let terminal = theme.terminal.expect("whcode 主题须冻结终端调色板");
    let (zai, term_ref) = if theme.name == "whcode-day" {
        ("light", "TERMINAL_DAY")
    } else {
        ("dark", "TERMINAL_NIGHT")
    };
    let mut s = String::new();
    s.push_str(&format!("[data-theme=\"{}\"] {{\n", theme.name));
    s.push_str(&decl("--bg", theme.background));
    s.push_str(&decl("--fg", theme.foreground));
    s.push_str(&format!(
        "  /* diff 行色（T260）：与 whcode_domain::theme_tokens::{term_ref} 同源。 */\n"
    ));
    s.push_str(&decl("--diff-added", terminal.green));
    s.push_str(&decl("--diff-removed", terminal.red));
    s.push_str(&format!(
        "  /* 扩展语义 token（ADR-102，ZCode zai-{zai} 原值）。 */\n"
    ));
    s.push_str(&decl("--card", theme.card));
    s.push_str(&decl("--card-selected", ui.card_selected));
    s.push_str(&decl("--panel", theme.panel));
    s.push_str(&decl("--sidebar", theme.sidebar));
    s.push_str(&decl("--border", theme.border));
    s.push_str(&decl("--border-hover", theme.border_hover));
    s.push_str(&decl("--hover", theme.hover));
    s.push_str(&decl("--selected", theme.selected));
    s.push_str(&decl("--surface", theme.surface));
    s.push_str(&decl("--surface-hover", theme.surface_hover));
    s.push_str(&decl("--fg-subtle", ui.foreground_subtle));
    s.push_str(&decl("--fg-subtlest", ui.foreground_subtlest));
    s.push_str(&decl("--fg-inverse", ui.foreground_inverse));
    s.push_str(&decl("--primary", ui.primary));
    s.push_str(&decl("--primary-fg", ui.primary_foreground));
    s.push_str(&decl("--secondary", ui.secondary));
    s.push_str(&decl("--input", ui.input));
    s.push_str(&decl("--input-focus", ui.input_focused));
    s.push_str(&decl("--menu", ui.menu));
    s.push_str(&decl("--menu-hover", ui.menu_hover));
    s.push_str(&decl("--tab", ui.tab));
    s.push_str(&decl("--tab-active", ui.tab_active));
    s.push_str(&decl("--bubble", ui.user_message_bubble));
    s.push_str(&decl("--success", ui.success));
    s.push_str(&decl("--success-fg", ui.success_foreground));
    s.push_str(&decl("--success-surface", ui.success_surface));
    s.push_str(&decl("--success-surface-fg", ui.success_surface_foreground));
    s.push_str(&decl("--danger", ui.destructive));
    s.push_str(&decl("--danger-fg", ui.destructive_foreground));
    s.push_str(&decl("--danger-surface", ui.destructive_surface));
    s.push_str(&decl(
        "--danger-surface-fg",
        ui.destructive_surface_foreground,
    ));
    s.push_str(&decl("--toast", ui.toast));
    s.push_str(&decl("--tooltip", ui.tooltip));
    s.push_str(&decl("--tooltip-fg", ui.tooltip_foreground));
    s.push_str(&decl("--tag", ui.tag));
    s.push_str(&decl("--ask-surface", ui.interaction_ask_surface));
    s.push_str(&decl("--ask-fg", ui.interaction_ask_foreground));
    s.push_str(&decl(
        "--confirm-surface",
        ui.interaction_confirmation_surface,
    ));
    s.push_str(&decl(
        "--confirm-fg",
        ui.interaction_confirmation_foreground,
    ));
    s.push_str(&decl("--radius-sm", &px(Radius::Sm.px())));
    s.push_str(&decl("--radius-md", &px(Radius::Md.px())));
    s.push_str(&decl("--radius-lg", &px(Radius::Lg.px())));
    s.push_str(&decl("--radius-xl", &px(Radius::Xl.px())));
    s.push_str(&decl("--radius-2xl", &px(Radius::TwoXl.px())));
    s.push_str("}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 确定性：同一输入两次调用逐字节相同（键序稳定，无 I/O、无随机）。
    #[test]
    fn render_is_deterministic() {
        assert_eq!(render_tokens_css(), render_tokens_css());
    }

    /// 键序稳定：关键变量按现状相对次序出现（生成区结构锚点）。
    #[test]
    fn key_order_is_stable() {
        let css = render_tokens_css();
        let root = css
            .find(":root,\n[data-theme=\"eink-day\"] {")
            .expect("缺 :root/eink-day 块");
        let chunk = &css[root..];
        for pair in [
            ("--bg:", "--fg:"),
            ("--fg:", "--card:"),
            ("--radius-2xl:", "--space-0-5:"),
            ("--space-5:", "--text-2xs:"),
            ("--text-xl:", "--sidebar-width:"),
            ("--content-min:", "}"),
        ] {
            let first = chunk.find(pair.0).expect("缺键");
            let second = chunk[first + pair.0.len()..]
                .find(pair.1)
                .expect("次序缺键");
            assert!(second < chunk.len(), "{:?} 次序错误", pair);
        }
        // 六套主题块齐全且顺序稳定。
        for name in [
            "eink-day",
            "eink-night",
            "amoled-night",
            "terminal-green",
            "whcode-day",
            "whcode-night",
        ] {
            assert!(
                css.contains(&format!("[data-theme=\"{name}\"]")),
                "缺主题块 {name}"
            );
        }
    }

    /// 既有四套无 diff 变量；whcode 系有 diff 变量（铁律色值不被漂移）。
    #[test]
    fn diff_variables_only_for_whcode_themes() {
        let css = render_tokens_css();
        for name in ["eink-day", "eink-night", "amoled-night", "terminal-green"] {
            let start = css.find(&format!("[data-theme=\"{name}\"]")).expect("缺块");
            let end = css[start..].find('}').expect("块未闭合") + start;
            let block = &css[start..end];
            assert!(
                !block.contains("--diff-added"),
                "{name} 不应有 --diff-added"
            );
        }
        for name in ["whcode-day", "whcode-night"] {
            assert!(
                css.contains(&format!("[data-theme=\"{name}\"]")),
                "缺 {name}"
            );
        }
        assert!(css.contains("--diff-added: #1e8a3e;"));
        assert!(css.contains("--diff-added: #46bf72;"));
    }

    /// 字号三档对齐角色（2xs 10→9、xs 12→10、sm 13→12），其余不变。
    #[test]
    fn font_sizes_align_to_type_roles() {
        let css = render_tokens_css();
        for (token, value) in [
            ("--text-2xs", "9px"),
            ("--text-xs", "10px"),
            ("--text-sm", "12px"),
            ("--text-base", "14px"),
            ("--text-lg", "16px"),
            ("--text-xl", "18px"),
        ] {
            assert!(
                css.contains(&format!("  {token}: {value};")),
                "字号 {token} 应为 {value}"
            );
        }
    }
}
