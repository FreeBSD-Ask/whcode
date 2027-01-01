//! 子代理模型设置的用户级持久化（T470／FR-840）。
//!
//! 文件位于**用户配置目录**（`WHCODE_CONFIG_DIR` 或平台用户配置根；工作区之外）：
//! 工作区文件可被仓库作者控制，用它决定子代理模型属于供应链面（ADR-125 同类），
//! 用户级配置目录由用户掌控。读取有界（≤ [`MAX_PERSIST_FILE_BYTES`]），写入原子
//! （临时文件＋rename），缺失即全默认（正确的空），损坏即显式错误（不静默重置）。

use std::path::{Path, PathBuf};

use whcode_app::subagent_model::{MAX_PERSIST_FILE_BYTES, PersistedBuiltinModels};
use whcode_domain::WhError;

/// 文件名（用户配置目录下）。
pub(crate) const FILE_NAME: &str = "subagent-models.json";

/// 子代理模型设置存储（单一文件；装配根构造）。
pub(crate) struct SubagentModelStore {
    path: PathBuf,
}

impl SubagentModelStore {
    /// 用户配置目录下的标准文件（`WHCODE_CONFIG_DIR` 可重定向，便于测试与便携模式）。
    ///
    /// # Errors
    ///
    /// 用户配置目录不可用时返回 [`WhError`]（装配缺口显式失败）。
    pub(crate) fn for_user_config() -> Result<Self, WhError> {
        let dir = whcode_platform::paths::user_config_dir().ok_or_else(|| {
            WhError::invalid_state("用户配置目录不可用：无法定位子代理模型设置（FR-840）")
        })?;
        Ok(Self {
            path: dir.join(FILE_NAME),
        })
    }

    /// 显式路径（仅测试：生产一律走用户配置目录）。
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    /// 文件路径（诊断与错误消息）。
    #[must_use]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// 读取设置：缺失＝全默认（正确的空）；损坏／超限显式错误。
    ///
    /// # Errors
    ///
    /// 超限、JSON 解析失败或字段非法（`to_settings` 校验）时返回 [`WhError`]。
    pub(crate) fn load(&self) -> Result<PersistedBuiltinModels, WhError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PersistedBuiltinModels::empty());
            }
            Err(err) => {
                return Err(WhError::invalid_state(format!(
                    "读取子代理模型设置失败（{}）：{err}",
                    self.path.display()
                )));
            }
        };
        if bytes.len() > MAX_PERSIST_FILE_BYTES {
            return Err(WhError::invalid_state(format!(
                "子代理模型设置超过 {MAX_PERSIST_FILE_BYTES} 字节上限（{}）：请检查文件",
                self.path.display()
            )));
        }
        let parsed: PersistedBuiltinModels = serde_json::from_slice(&bytes).map_err(|err| {
            WhError::invalid_state(format!(
                "子代理模型设置解析失败（{}）：{err}",
                self.path.display()
            ))
        })?;
        parsed.to_settings().map(|_| parsed)
    }

    /// 原子写入（先校验再落盘；临时文件＋rename）。
    ///
    /// # Errors
    ///
    /// 校验失败、目录创建失败或写盘失败时返回 [`WhError`]。
    pub(crate) fn save(&self, settings: &PersistedBuiltinModels) -> Result<(), WhError> {
        // 先走裁决设置校验（同一份规则），再生成落盘内容。
        let validated = settings.to_settings()?;
        let persisted = PersistedBuiltinModels::from_settings(&validated);
        let data = serde_json::to_vec_pretty(&persisted)
            .map_err(|err| WhError::internal(format!("子代理模型设置序列化失败：{err}")))?;
        if data.len() > MAX_PERSIST_FILE_BYTES {
            return Err(WhError::internal(format!(
                "子代理模型设置序列化后超过 {MAX_PERSIST_FILE_BYTES} 字节上限"
            )));
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                WhError::invalid_state(format!("创建子代理模型设置目录失败：{err}"))
            })?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, &data)
            .map_err(|err| WhError::internal(format!("写入子代理模型设置失败：{err}")))?;
        std::fs::rename(&tmp, &self.path)
            .map_err(|err| WhError::internal(format!("替换子代理模型设置失败：{err}")))?;
        Ok(())
    }

    /// 恢复默认（清空文件为 `empty()` 形态）。
    ///
    /// # Errors
    ///
    /// 写入失败时返回 [`WhError`]。
    pub(crate) fn reset(&self) -> Result<(), WhError> {
        self.save(&PersistedBuiltinModels::empty())
    }

    /// 读—改—写（T470 三态编辑）：先读回裁决设置并校验，再原子落盘。
    fn mutate(
        &self,
        change: impl FnOnce(&mut whcode_app::subagent_model::BuiltinModelSettings),
    ) -> Result<(), WhError> {
        let mut settings = self.load()?.to_settings()?;
        change(&mut settings);
        self.save(&PersistedBuiltinModels::from_settings(&settings))
    }
}

/// GUI 侧只读来源（T470／FR-840）：三态行与恢复默认，全部经同一存储。
impl whcode_gui::SubagentModelSource for SubagentModelStore {
    fn rows(&self) -> Result<Vec<whcode_gui::SubagentModelRow>, WhError> {
        let settings = SubagentModelStore::load(self)?.to_settings()?;
        Ok(whcode_app::subagent_model::BUILTIN_AGENTS
            .iter()
            .map(|agent| whcode_gui::SubagentModelRow {
                agent: (*agent).to_string(),
                state: match settings.state(agent) {
                    whcode_app::subagent_model::BuiltinModelState::Default => {
                        whcode_gui::SubagentModelState::Default
                    }
                    whcode_app::subagent_model::BuiltinModelState::InheritParent => {
                        whcode_gui::SubagentModelState::InheritParent
                    }
                    whcode_app::subagent_model::BuiltinModelState::Explicit(selection) => {
                        whcode_gui::SubagentModelState::Explicit {
                            provider: selection.provider.clone(),
                            model: selection.model.clone(),
                            thought: selection.thought.clone(),
                        }
                    }
                },
            })
            .collect())
    }

    fn reset(&self) -> Result<(), WhError> {
        SubagentModelStore::reset(self)
    }

    fn set_default(&self, agent: &str) -> Result<(), WhError> {
        self.mutate(|settings| settings.set_default(agent))
    }

    fn set_inherit_parent(&self, agent: &str) -> Result<(), WhError> {
        self.mutate(|settings| settings.set_inherit_parent(agent))
    }

    fn set_explicit(
        &self,
        agent: &str,
        provider: &str,
        model: &str,
        thought: Option<&str>,
    ) -> Result<(), WhError> {
        let provider = provider.trim();
        let model = model.trim();
        if provider.is_empty() || model.is_empty() {
            return Err(WhError::invalid_state(
                "指定模型需要非空的 provider 与 model",
            ));
        }
        let thought = thought.map(str::trim).filter(|value| !value.is_empty());
        self.mutate(|settings| {
            settings.set_explicit(
                agent,
                whcode_app::subagent_model::ModelSelection {
                    provider: provider.to_string(),
                    model: model.to_string(),
                    thought: thought.map(str::to_string),
                },
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::subagent_model::{
        BuiltinModelSettings, ModelSelection, PERSIST_SCHEMA_VERSION,
    };

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-subagent-tests").expect("创建临时目录");
        std::fs::create_dir_all(&dir).expect("目录");
        dir.join(format!("{name}.json"))
    }

    #[test]
    fn missing_file_is_empty_defaults_and_reset_roundtrip() {
        let path = temp_path("missing");
        let _cleanup = std::fs::remove_file(&path);
        let store = SubagentModelStore::with_path(path.clone());
        let loaded = store.load().expect("缺失即默认");
        assert_eq!(loaded, PersistedBuiltinModels::empty());

        let mut settings = BuiltinModelSettings::default();
        settings.set_explicit(
            "general-purpose",
            ModelSelection {
                provider: "zai".to_string(),
                model: "GLM-5.4".to_string(),
                thought: Some("high".to_string()),
            },
        );
        store
            .save(&PersistedBuiltinModels::from_settings(&settings))
            .expect("写入");
        let reloaded = store.load().expect("读取");
        assert_eq!(reloaded.to_settings().expect("还原"), settings, "往返保真");

        store.reset().expect("恢复默认");
        assert_eq!(
            store.load().expect("读回"),
            PersistedBuiltinModels::empty(),
            "恢复默认＝全默认"
        );
        let _cleanup = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_file_is_explicit_error_not_silent_reset() {
        let path = temp_path("corrupt");
        std::fs::write(&path, b"{ not json").expect("写坏文件");
        let store = SubagentModelStore::with_path(path.clone());
        assert!(store.load().is_err(), "损坏必须显式失败");
        let _cleanup = std::fs::remove_file(&path);
    }

    #[test]
    fn save_rejects_invalid_settings_before_touching_disk() {
        let path = temp_path("invalid");
        let _cleanup = std::fs::remove_file(&path);
        let store = SubagentModelStore::with_path(path.clone());
        let mut bad = PersistedBuiltinModels::empty();
        bad.schema_version = PERSIST_SCHEMA_VERSION + 1;
        assert!(store.save(&bad).is_err(), "版本不符不落盘");
        assert!(!path.exists(), "校验失败不得创建文件");
        let _cleanup = std::fs::remove_file(&path);
    }
}
