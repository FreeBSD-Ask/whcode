//! 界面偏好持久化与字体状态注入（T445／FR-816，G3）。
//!
//! GUI 不触文件系统：偏好读写由本模块（装配根）实现，文件位于工作区配置目录
//! `ui.json`（与数据库、临时目录并列，不进仓库）。口径：
//! - **有界**：读取上限 16 KiB；超限显式报错，不截断解析；
//! - **可逆**：文件缺失返回默认值；删除或恢复默认即撤销；
//! - **无凭据**：只存主题名等展示项，不存路径、密钥与会话内容；
//! - **原子替换**：先写临时文件再 rename，避免半写状态。

use std::path::{Path, PathBuf};

use whcode_domain::{ErrorCode, WhError};
use whcode_gui::{
    FONT_SCALE_DEFAULT, FONT_SCALE_MAX, FONT_SCALE_MIN, FontRow, FontsSource, GuiTheme,
    SettingsStore, UiPreferences,
};
use whcode_platform::paths;

/// 偏好文件读取上限（字节；正常文件远小于此）。
pub(crate) const UI_SETTINGS_MAX_BYTES: u64 = 16 * 1024;

/// prompt 历史文件读取上限（字节；30 条提示词远小于此）。
pub(crate) const PROMPT_HISTORY_MAX_BYTES: u64 = 16 * 1024;

/// prompt 历史条目上限（与 Web localStorage 同口径：有界 30 条）。
pub(crate) const PROMPT_HISTORY_MAX_ENTRIES: usize = 30;

/// 偏好文件版本（结构变化时递增；未知版本按解析错误拒绝）。
const UI_SETTINGS_VERSION: u32 = 1;

/// prompt 历史文件版本（结构变化时递增；未知版本按解析错误拒绝）。
const PROMPT_HISTORY_VERSION: u32 = 1;

fn settings_err(context: &str, err: impl std::fmt::Display) -> WhError {
    WhError::new(ErrorCode::InvalidState, format!("界面偏好{context}：{err}"))
}

fn history_err(context: &str, err: impl std::fmt::Display) -> WhError {
    WhError::new(ErrorCode::InvalidState, format!("提示历史{context}：{err}"))
}

/// 工作区界面偏好存储。
pub(crate) struct WorkspaceSettingsStore {
    path: PathBuf,
    history_path: PathBuf,
}

impl WorkspaceSettingsStore {
    /// 以工作区根构造（文件位于配置目录）。
    #[must_use]
    pub(crate) fn new(workspace_root: &Path) -> Self {
        let dir = paths::workspace_config_dir(workspace_root);
        Self {
            path: dir.join("ui.json"),
            history_path: dir.join("prompt-history.json"),
        }
    }
}

impl SettingsStore for WorkspaceSettingsStore {
    fn load(&self) -> Result<UiPreferences, WhError> {
        let metadata = match std::fs::metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(UiPreferences::default());
            }
            Err(err) => return Err(settings_err("读取失败", err)),
        };
        if metadata.len() > UI_SETTINGS_MAX_BYTES {
            return Err(settings_err(
                "超过上限",
                format!("{} 字节 > {UI_SETTINGS_MAX_BYTES}", metadata.len()),
            ));
        }
        let raw =
            std::fs::read_to_string(&self.path).map_err(|err| settings_err("读取失败", err))?;
        let value: serde_json::Value =
            serde_json::from_str(&raw).map_err(|err| settings_err("解析失败", err))?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if version != u64::from(UI_SETTINGS_VERSION) {
            return Err(settings_err(
                "版本不支持",
                format!("{version}（期望 {UI_SETTINGS_VERSION}）"),
            ));
        }
        let theme = match value.get("theme").and_then(serde_json::Value::as_str) {
            None => None,
            Some(raw) => Some(GuiTheme::parse(raw).ok_or_else(|| settings_err("主题未知", raw))?),
        };
        // 字号（T445）：缺省字段按默认 100；非整数或越界显式报错，不静默夹紧。
        let font_scale = match value.get("font_scale") {
            None => FONT_SCALE_DEFAULT,
            Some(raw) => {
                let number = raw
                    .as_u64()
                    .ok_or_else(|| settings_err("字号非法", "font_scale 必须是整数百分比"))?;
                let scale = u8::try_from(number).map_err(|_| {
                    settings_err(
                        "字号越界",
                        format!("{number}（允许 {FONT_SCALE_MIN}..={FONT_SCALE_MAX}）"),
                    )
                })?;
                if !UiPreferences::font_scale_in_range(scale) {
                    return Err(settings_err(
                        "字号越界",
                        format!("{scale}（允许 {FONT_SCALE_MIN}..={FONT_SCALE_MAX}）"),
                    ));
                }
                scale
            }
        };
        // 面板宽度（z.M.072）：缺省字段为 None（按默认宽度）；非整数或越界显式报错。
        let sidebar_width = match value.get("sidebar_width") {
            None | Some(serde_json::Value::Null) => None,
            Some(raw) => {
                let number = raw
                    .as_u64()
                    .ok_or_else(|| settings_err("侧栏宽度非法", "sidebar_width 必须是整数像素"))?;
                let width = u16::try_from(number)
                    .map_err(|_| settings_err("侧栏宽度越界", format!("{number}")))?;
                if !UiPreferences::sidebar_width_in_range(width) {
                    return Err(settings_err("侧栏宽度越界", format!("{width}")));
                }
                Some(width)
            }
        };
        let side_pane_width = match value.get("side_pane_width") {
            None | Some(serde_json::Value::Null) => None,
            Some(raw) => {
                let number = raw.as_u64().ok_or_else(|| {
                    settings_err("side pane 宽度非法", "side_pane_width 必须是整数像素")
                })?;
                let width = u16::try_from(number)
                    .map_err(|_| settings_err("side pane 宽度越界", format!("{number}")))?;
                if !UiPreferences::side_pane_width_in_range(width) {
                    return Err(settings_err("side pane 宽度越界", format!("{width}")));
                }
                Some(width)
            }
        };
        Ok(UiPreferences {
            theme,
            font_scale,
            sidebar_width,
            side_pane_width,
        })
    }

    fn save(&self, preferences: &UiPreferences) -> Result<(), WhError> {
        preferences
            .validate()
            .map_err(|err| settings_err("越界", err))?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| settings_err("创建目录失败", err))?;
        }
        let value = serde_json::json!({
            "version": UI_SETTINGS_VERSION,
            "theme": preferences.theme.map(GuiTheme::name),
            "font_scale": preferences.font_scale,
            "sidebar_width": preferences.sidebar_width,
            "side_pane_width": preferences.side_pane_width,
        });
        let serialized =
            serde_json::to_string_pretty(&value).map_err(|err| settings_err("序列化失败", err))?;
        if serialized.len() as u64 > UI_SETTINGS_MAX_BYTES {
            return Err(settings_err("超过上限", "序列化结果超过 16 KiB"));
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, serialized.as_bytes())
            .map_err(|err| settings_err("写入失败", err))?;
        std::fs::rename(&temporary, &self.path).map_err(|err| settings_err("替换失败", err))
    }

    fn load_prompt_history(&self) -> Result<Vec<String>, WhError> {
        let metadata = match std::fs::metadata(&self.history_path) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(history_err("读取失败", err)),
        };
        if metadata.len() > PROMPT_HISTORY_MAX_BYTES {
            return Err(history_err(
                "超过上限",
                format!("{} 字节 > {PROMPT_HISTORY_MAX_BYTES}", metadata.len()),
            ));
        }
        let raw = std::fs::read_to_string(&self.history_path)
            .map_err(|err| history_err("读取失败", err))?;
        let value: serde_json::Value =
            serde_json::from_str(&raw).map_err(|err| history_err("解析失败", err))?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if version != u64::from(PROMPT_HISTORY_VERSION) {
            return Err(history_err(
                "版本不支持",
                format!("{version}（期望 {PROMPT_HISTORY_VERSION}）"),
            ));
        }
        let entries = value
            .get("entries")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| history_err("损坏", "entries 必须是字符串数组"))?;
        let mut out = Vec::with_capacity(entries.len());
        for entry in entries {
            let Some(text) = entry.as_str() else {
                return Err(history_err("损坏", "entries 必须是字符串数组"));
            };
            out.push(text.to_string());
        }
        Ok(out)
    }

    fn save_prompt_history(&self, entries: &[String]) -> Result<(), WhError> {
        if entries.len() > PROMPT_HISTORY_MAX_ENTRIES {
            return Err(history_err(
                "条目过多",
                format!("{} > {PROMPT_HISTORY_MAX_ENTRIES}", entries.len()),
            ));
        }
        if let Some(parent) = self.history_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| history_err("创建目录失败", err))?;
        }
        let value = serde_json::json!({
            "version": PROMPT_HISTORY_VERSION,
            "entries": entries,
        });
        let serialized =
            serde_json::to_string_pretty(&value).map_err(|err| history_err("序列化失败", err))?;
        if serialized.len() as u64 > PROMPT_HISTORY_MAX_BYTES {
            return Err(history_err("超过上限", "序列化结果超过 16 KiB"));
        }
        let temporary = self.history_path.with_extension("json.tmp");
        std::fs::write(&temporary, serialized.as_bytes())
            .map_err(|err| history_err("写入失败", err))?;
        std::fs::rename(&temporary, &self.history_path).map_err(|err| history_err("替换失败", err))
    }
}

/// 平台字体状态来源（只读查询；不触发安装/卸载副作用）。
pub(crate) struct PlatformFontsSource;

impl FontsSource for PlatformFontsSource {
    fn fonts(&self) -> Result<Vec<FontRow>, WhError> {
        let registry = crate::cui_dispatch::PlatformFontRegistry;
        let env = whcode_app::fonts::FontEnv {
            registry: &registry,
            user_fonts_dir: whcode_platform::fonts::user_fonts_dir(),
            terminal_settings: whcode_platform::fonts::windows_terminal_settings_paths(),
        };
        let report = whcode_app::fonts::status(&env);
        Ok(report
            .fonts
            .into_iter()
            .map(|font| FontRow {
                family: font.family,
                complete: font.complete,
            })
            .collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(_tag: &str) -> PathBuf {
        let dir = whcode_platform::testing::temp_dir_path("whcode-ui-prefs").expect("创建临时目录");
        let checked = dir.display().to_string();
        if checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = PathBuf::from(checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时工作区");
        dir
    }

    /// T445：偏好保存后可读回；缺失为默认；主题与字号都可撤销（恢复默认即重写）。
    #[test]
    fn preferences_roundtrip_and_missing_is_default() {
        let dir = temp_workspace("roundtrip");
        let store = WorkspaceSettingsStore::new(&dir);
        assert_eq!(store.load().expect("缺失为默认"), UiPreferences::default());
        assert_eq!(
            store.load().expect("缺失字号默认").font_scale,
            FONT_SCALE_DEFAULT,
            "缺省 font_scale 字段按 100 处理"
        );
        store
            .save(&UiPreferences {
                theme: Some(GuiTheme::EinkDay),
                font_scale: 130,
                sidebar_width: Some(300),
                side_pane_width: Some(420),
            })
            .expect("保存");
        let loaded = store.load().expect("读回");
        assert_eq!(loaded.theme, Some(GuiTheme::EinkDay));
        assert_eq!(loaded.font_scale, 130, "字号往返保真");
        assert_eq!(
            loaded.sidebar_width,
            Some(300),
            "侧栏宽度往返保真（z.M.072）"
        );
        assert_eq!(
            loaded.side_pane_width,
            Some(420),
            "side pane 宽度往返保真（z.M.072）"
        );
        store
            .save(&UiPreferences {
                theme: Some(GuiTheme::WhcodeNight),
                font_scale: FONT_SCALE_DEFAULT,
                ..UiPreferences::default()
            })
            .expect("覆盖");
        let loaded = store.load().expect("读回");
        assert_eq!(loaded.theme, Some(GuiTheme::WhcodeNight));
        assert_eq!(loaded.font_scale, FONT_SCALE_DEFAULT, "恢复默认=100 可撤销");
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T445：font_scale 缺失为 100、非整数与越界显式报错（不静默夹紧）。
    #[test]
    fn preferences_font_scale_defaults_and_rejects_invalid() {
        let dir = temp_workspace("font-scale");
        let store = WorkspaceSettingsStore::new(&dir);
        let path = paths::workspace_config_dir(&dir).join("ui.json");
        std::fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");

        // 旧文件无 font_scale 字段：缺省 100。
        std::fs::write(&path, br#"{"version":1,"theme":"whcode-night"}"#).expect("写缺省字段");
        assert_eq!(store.load().expect("缺省为默认").font_scale, 100);

        // 非整数（字符串／小数）显式报错。
        std::fs::write(&path, br#"{"version":1,"font_scale":"big"}"#).expect("写非整数");
        assert!(store.load().is_err(), "非整数必须显式报错");
        std::fs::write(&path, br#"{"version":1,"font_scale":100.5}"#).expect("写小数");
        assert!(store.load().is_err(), "小数必须显式报错");

        // 越界（低于下限／高于上限／超出 u8 范围）显式报错。
        std::fs::write(&path, br#"{"version":1,"font_scale":79}"#).expect("写下越界");
        assert!(store.load().is_err(), "低于下限必须显式报错");
        std::fs::write(&path, br#"{"version":1,"font_scale":161}"#).expect("写上越界");
        assert!(store.load().is_err(), "高于上限必须显式报错");
        std::fs::write(&path, br#"{"version":1,"font_scale":999}"#).expect("写超大");
        assert!(store.load().is_err(), "超出 u8 必须显式报错");

        // 保存越界字号被拒绝（防御性）。
        assert!(
            store
                .save(&UiPreferences {
                    theme: None,
                    font_scale: 200,
                    ..UiPreferences::default()
                })
                .is_err()
        );

        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// z.M.072：面板宽度缺省为 None（按默认）、非整数与越界显式报错；
    /// 缺省字段不改变旧文件读取（向后兼容）。
    #[test]
    fn preferences_panel_widths_default_and_reject_invalid() {
        let dir = temp_workspace("panel-widths");
        let store = WorkspaceSettingsStore::new(&dir);
        let path = paths::workspace_config_dir(&dir).join("ui.json");
        std::fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");

        // 旧文件无宽度字段：None（按默认宽度 264／340）。
        std::fs::write(&path, br#"{"version":1,"theme":"whcode-night"}"#).expect("写缺省字段");
        let loaded = store.load().expect("缺省为默认");
        assert_eq!(loaded.sidebar_width, None);
        assert_eq!(loaded.side_pane_width, None);

        // 非整数与越界显式报错。
        std::fs::write(&path, br#"{"version":1,"sidebar_width":"wide"}"#).expect("写非整数");
        assert!(store.load().is_err(), "侧栏非整数必须显式报错");
        std::fs::write(&path, br#"{"version":1,"sidebar_width":263}"#).expect("写下越界");
        assert!(store.load().is_err(), "侧栏低于 264 必须显式报错");
        std::fs::write(&path, br#"{"version":1,"side_pane_width":239}"#).expect("写下越界");
        assert!(store.load().is_err(), "side pane 低于 240 必须显式报错");
        std::fs::write(&path, br#"{"version":1,"sidebar_width":5000}"#).expect("写上越界");
        assert!(store.load().is_err(), "超过持久化上限必须显式报错");

        // 保存越界宽度被拒绝（防御性）。
        assert!(
            store
                .save(&UiPreferences {
                    sidebar_width: Some(100),
                    ..UiPreferences::default()
                })
                .is_err()
        );
        assert!(
            store
                .save(&UiPreferences {
                    side_pane_width: Some(9000),
                    ..UiPreferences::default()
                })
                .is_err()
        );

        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T445：损坏、未知主题、未知版本与超限都显式报错（不静默回落）。
    #[test]
    fn preferences_reject_corrupt_oversize_and_unknown_values() {
        let dir = temp_workspace("invalid");
        let store = WorkspaceSettingsStore::new(&dir);
        let path = paths::workspace_config_dir(&dir).join("ui.json");
        std::fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");

        std::fs::write(&path, b"{ not json").expect("写损坏");
        assert!(store.load().is_err());

        std::fs::write(&path, br#"{"version":1,"theme":"no-such-theme"}"#).expect("写未知主题");
        assert!(store.load().is_err());

        std::fs::write(&path, br#"{"version":99,"theme":"whcode-night"}"#).expect("写未知版本");
        assert!(store.load().is_err());

        let oversized = "x".repeat(UI_SETTINGS_MAX_BYTES as usize + 1);
        std::fs::write(&path, oversized.as_bytes()).expect("写超限");
        assert!(store.load().is_err());

        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// z.M.084：prompt 历史文件缺失为空、往返保真（读路径不去重）、
    /// 损坏／版本不支持／非字符串／超限与条目过多都显式报错。
    #[test]
    fn prompt_history_roundtrip_and_rejects_invalid() {
        let dir = temp_workspace("prompt-history");
        let store = WorkspaceSettingsStore::new(&dir);
        assert!(
            store.load_prompt_history().expect("缺失为空").is_empty(),
            "文件缺失返回正确的空"
        );
        let entries = vec!["A".to_string(), "A".to_string(), "B".to_string()];
        store.save_prompt_history(&entries).expect("保存");
        assert_eq!(
            store.load_prompt_history().expect("读回"),
            entries,
            "读路径不去重，原顺序保留"
        );

        // 偏好与提示历史互不外溢：保存历史不改 ui.json 读取结果。
        assert_eq!(store.load().expect("偏好仍默认"), UiPreferences::default());

        let path = paths::workspace_config_dir(&dir).join("prompt-history.json");
        std::fs::write(&path, b"{ not json").expect("写损坏");
        assert!(store.load_prompt_history().is_err(), "损坏必须显式报错");

        std::fs::write(&path, br#"{"version":99,"entries":[]}"#).expect("写未知版本");
        assert!(store.load_prompt_history().is_err(), "未知版本必须显式报错");

        std::fs::write(&path, br#"{"version":1,"entries":[1]}"#).expect("写非字符串");
        assert!(store.load_prompt_history().is_err(), "非字符串必须显式报错");

        let oversized = "x".repeat(PROMPT_HISTORY_MAX_BYTES as usize + 1);
        std::fs::write(&path, oversized.as_bytes()).expect("写超限");
        assert!(store.load_prompt_history().is_err(), "超限必须显式报错");

        let too_many: Vec<String> = (0..=PROMPT_HISTORY_MAX_ENTRIES)
            .map(|index| format!("prompt-{index}"))
            .collect();
        assert!(
            store.save_prompt_history(&too_many).is_err(),
            "超过 30 条必须显式拒绝"
        );

        let _cleanup = std::fs::remove_dir_all(&dir);
    }
}
