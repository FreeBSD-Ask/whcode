//! 设置页二级导航与设置搜索测试（z.M.088／FR-816）。

use super::*;

/// z.M.088：分区标题按本地化文本匹配，大小写不敏感；空白查询不匹配任何分区。
#[test]
fn settings_sections_match_localized_headings() {
    let zh = I18n::default();
    assert!(settings_section_matches(
        SettingsSection::Appearance,
        "外观",
        &zh
    ));
    assert!(settings_section_matches(
        SettingsSection::Appearance,
        "外",
        &zh
    ));
    assert!(settings_section_matches(
        SettingsSection::Usage,
        " 用量 ",
        &zh
    ));
    assert!(!settings_section_matches(
        SettingsSection::Usage,
        "供应商",
        &zh
    ));
    assert!(!settings_section_matches(
        SettingsSection::Usage,
        "   ",
        &zh
    ));
    let en = I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
    assert!(settings_section_matches(
        SettingsSection::Appearance,
        "APPEAR",
        &en
    ));
    assert!(settings_section_matches(SettingsSection::Cert, "cert", &en));
}

/// z.M.088：空查询按二级导航选择（`None` = 全部）；查询非空时全局按标题过滤并覆盖导航选择。
#[test]
fn settings_section_visibility_follows_navigation_and_search() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    for section in SettingsSection::ALL {
        assert!(
            settings_section_visible(&state, section),
            "缺省应显示全部分区：{section:?}"
        );
    }
    state.settings_section = Some(SettingsSection::Usage);
    assert!(settings_section_visible(&state, SettingsSection::Usage));
    assert!(!settings_section_visible(
        &state,
        SettingsSection::Appearance
    ));
    state.settings_section = None;
    state.settings_filter = " 用量 ".to_string();
    assert!(settings_section_visible(&state, SettingsSection::Usage));
    assert!(!settings_section_visible(
        &state,
        SettingsSection::Appearance
    ));
    // 搜索覆盖当前导航选择：选中外观但查询“用量”时应显示用量、隐藏外观。
    state.settings_section = Some(SettingsSection::Appearance);
    assert!(settings_section_visible(&state, SettingsSection::Usage));
    assert!(!settings_section_visible(
        &state,
        SettingsSection::Appearance
    ));
    state.settings_filter = "不存在的分区".to_string();
    assert!(!settings_section_visible(&state, SettingsSection::Usage));
}

/// z.M.088：导航与搜索消息只更新本地界面状态，并经 `panels_panel` 可构建。
#[test]
fn settings_navigation_updates_state_and_renders_panels() {
    let source: Rc<dyn ViewSource> = Rc::new(whcode_app::view_source::EmptyViewSource);
    let mut state = State::new(source, I18n::default(), GuiTheme::EinkDay, None, None);
    state.panels_open = true;
    let _task = update(
        &mut state,
        Message::SettingsSectionPick(Some(SettingsSection::Cert)),
    );
    assert_eq!(state.settings_section, Some(SettingsSection::Cert));
    discard(panels_panel(&state));
    let _task = update(
        &mut state,
        Message::SettingsFilterChanged("用量".to_string()),
    );
    assert_eq!(state.settings_filter, "用量");
    discard(panels_panel(&state));
    let _task = update(&mut state, Message::SettingsSectionPick(None));
    assert_eq!(state.settings_section, None);
    let _task = update(&mut state, Message::SettingsFilterChanged(String::new()));
    assert!(state.settings_filter.is_empty());
    discard(panels_panel(&state));
}
