//! # 子代理内置模型覆盖裁决（FR-840／TB-18）
//!
//! 内置 `general-purpose` 与 `Explore` 的模型来源有三态，互斥：
//! - **默认**：按默认规则解析（Coding Plan 下父模型为 GLM-5.4／GLM-5.3 时改用同供应商的
//!   GLM-5.3-Flash 并补最高档；其余跟随主模型）；
//! - **跟随主模型**：继承父会话主模型与 provider options；
//! - **指定模型**：使用显式选择的模型与档位，模型或档位无效即结构化报错。
//!
//! 本模块只做裁决（纯函数，不读写存储、不联网、不建线程）；设置持久化、运行态
//! （`parked`／`lost`）与 UI 接线由后续批次承担。默认规则是系统替用户选的：它解析失败时
//! 退回跟随主模型，**不**让子任务不可用；显式覆盖解析失败则必须报错。

use std::collections::{BTreeMap, BTreeSet};

/// 支持三态覆盖的内置子代理（闭集）。
pub const BUILTIN_AGENTS: [&str; 2] = ["general-purpose", "Explore"];

/// 默认规则触发时使用的模型 ID（大小写不敏感比较）。
pub const FLASH_MODEL: &str = "GLM-5.3-Flash";

/// 默认规则视为“主力 GLM”的父模型 ID（大小写不敏感）。
const HEAVY_GLM_MODELS: [&str; 2] = ["GLM-5.4", "GLM-5.3"];

/// 一次模型选择（与目录无关的最小三元组）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSelection {
    /// 供应商 ID。
    pub provider: String,
    /// 模型 ID。
    pub model: String,
    /// 思考档位（模型声明档位之一；显式覆盖时必填）。
    pub thought: Option<String>,
}

/// 目录中的一个可选模型（档位按模型声明顺序，末项为最高档）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableModel<'a> {
    /// 模型 ID。
    pub model: &'a str,
    /// 该模型声明的思考档位（空 = 不声明）。
    pub thought_levels: &'a [&'a str],
}

/// 三态之一（只读视图）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinModelState<'a> {
    /// 未设置，走默认规则。
    Default,
    /// 跟随主模型。
    InheritParent,
    /// 指定模型。
    Explicit(&'a ModelSelection),
}

/// 三态设置（互斥由 set 方法保证）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuiltinModelSettings {
    inherit_parent: BTreeSet<String>,
    explicit: BTreeMap<String, ModelSelection>,
}

impl BuiltinModelSettings {
    /// 读取某内置代理的当前态。
    #[must_use]
    pub fn state(&self, agent: &str) -> BuiltinModelState<'_> {
        if let Some(selection) = self.explicit.get(agent) {
            BuiltinModelState::Explicit(selection)
        } else if self.inherit_parent.contains(agent) {
            BuiltinModelState::InheritParent
        } else {
            BuiltinModelState::Default
        }
    }

    /// 恢复默认（清除该代理的两种覆盖）。
    pub fn set_default(&mut self, agent: &str) {
        self.inherit_parent.remove(agent);
        self.explicit.remove(agent);
    }

    /// 设为跟随主模型（与指定模型互斥）。
    pub fn set_inherit_parent(&mut self, agent: &str) {
        self.explicit.remove(agent);
        self.inherit_parent.insert(agent.to_string());
    }

    /// 设为指定模型（与跟随主模型互斥）。
    pub fn set_explicit(&mut self, agent: &str, selection: ModelSelection) {
        self.inherit_parent.remove(agent);
        self.explicit.insert(agent.to_string(), selection);
    }
}

/// 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedModel {
    /// 跟随父会话主模型（含 provider options）。
    FollowParent,
    /// 使用指定模型。
    Use {
        /// 最终选择。
        selection: ModelSelection,
        /// 裁决来源。
        reason: ResolutionReason,
    },
}

/// 使用指定模型时的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionReason {
    /// 用户显式指定。
    Explicit,
    /// 默认规则（Coding Plan 下切 Flash）。
    DefaultFlash,
}

/// 裁决失败（显式覆盖才产生错误）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelResolutionError {
    /// 不是支持三态的内置代理。
    AgentNotBuiltin,
    /// 显式模型不在当前供应商目录。
    ModelNotInCatalogue,
    /// 显式模型缺档位或档位不在声明列表。
    ReasoningLevelMissing,
}

/// 裁决内置子代理使用哪个模型。
///
/// `parent` 为父会话当前选择，`parent_is_coding_plan` 表示它属于 Coding Plan 供应商；
/// `available` 是同一供应商的模型目录。默认与跟随主模型不会失败；显式覆盖按目录校验。
///
/// # Errors
///
/// 代理不是内置代理、显式模型不在目录、显式档位缺失或非法时返回
/// [`ModelResolutionError`]。
pub fn resolve_builtin_model(
    agent: &str,
    parent: &ModelSelection,
    parent_is_coding_plan: bool,
    available: &[AvailableModel<'_>],
    settings: &BuiltinModelSettings,
) -> Result<ResolvedModel, ModelResolutionError> {
    if !BUILTIN_AGENTS.contains(&agent) {
        return Err(ModelResolutionError::AgentNotBuiltin);
    }
    match settings.state(agent) {
        BuiltinModelState::InheritParent => Ok(ResolvedModel::FollowParent),
        BuiltinModelState::Explicit(selection) => {
            let Some(entry) = available
                .iter()
                .find(|entry| entry.model.eq_ignore_ascii_case(&selection.model))
            else {
                return Err(ModelResolutionError::ModelNotInCatalogue);
            };
            let Some(thought) = selection.thought.as_deref() else {
                return Err(ModelResolutionError::ReasoningLevelMissing);
            };
            if !entry.thought_levels.contains(&thought) {
                return Err(ModelResolutionError::ReasoningLevelMissing);
            }
            Ok(ResolvedModel::Use {
                selection: ModelSelection {
                    provider: parent.provider.clone(),
                    model: entry.model.to_string(),
                    thought: Some(thought.to_string()),
                },
                reason: ResolutionReason::Explicit,
            })
        }
        BuiltinModelState::Default => {
            // 默认规则：Coding Plan 下的主力 GLM 父模型改用 Flash，并补最高档。
            // 这是系统替用户选的；补不出可执行选择时退回继承，不报错。
            let heavy = HEAVY_GLM_MODELS
                .iter()
                .any(|model| parent.model.eq_ignore_ascii_case(model));
            if parent_is_coding_plan
                && heavy
                && let Some(entry) = available
                    .iter()
                    .find(|entry| entry.model.eq_ignore_ascii_case(FLASH_MODEL))
                && let Some(thought) = entry.thought_levels.last()
            {
                return Ok(ResolvedModel::Use {
                    selection: ModelSelection {
                        provider: parent.provider.clone(),
                        model: entry.model.to_string(),
                        thought: Some((*thought).to_string()),
                    },
                    reason: ResolutionReason::DefaultFlash,
                });
            }
            Ok(ResolvedModel::FollowParent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parent(model: &str) -> ModelSelection {
        ModelSelection {
            provider: "zai".to_string(),
            model: model.to_string(),
            thought: Some("high".to_string()),
        }
    }

    fn catalogue() -> Vec<AvailableModel<'static>> {
        const LEVELS: [&str; 3] = ["low", "high", "max"];
        vec![
            AvailableModel {
                model: "GLM-5.4",
                thought_levels: &LEVELS,
            },
            AvailableModel {
                model: "GLM-5.3-Flash",
                thought_levels: &LEVELS,
            },
        ]
    }

    #[test]
    fn default_follows_parent_outside_coding_plan() {
        let available = catalogue();
        let settings = BuiltinModelSettings::default();
        let resolved =
            resolve_builtin_model("Explore", &parent("GLM-5.4"), false, &available, &settings)
                .expect("裁决");
        assert_eq!(resolved, ResolvedModel::FollowParent);
    }

    #[test]
    fn default_switches_to_flash_for_coding_plan_heavy_glm() {
        let available = catalogue();
        let settings = BuiltinModelSettings::default();
        for model in ["GLM-5.4", "glm-5.3"] {
            let resolved = resolve_builtin_model(
                "general-purpose",
                &parent(model),
                true,
                &available,
                &settings,
            )
            .expect("裁决");
            match resolved {
                ResolvedModel::Use { selection, reason } => {
                    assert_eq!(reason, ResolutionReason::DefaultFlash);
                    assert_eq!(selection.model, "GLM-5.3-Flash");
                    assert_eq!(selection.thought.as_deref(), Some("max"), "补最高档");
                    assert_eq!(selection.provider, "zai");
                }
                other => panic!("应切 Flash：{other:?}"),
            }
        }
    }

    #[test]
    fn default_falls_back_when_flash_absent() {
        let levels: [&str; 2] = ["low", "max"];
        let available = vec![AvailableModel {
            model: "GLM-5.4",
            thought_levels: &levels,
        }];
        let settings = BuiltinModelSettings::default();
        let resolved =
            resolve_builtin_model("Explore", &parent("GLM-5.4"), true, &available, &settings)
                .expect("默认规则失败不报错");
        assert_eq!(resolved, ResolvedModel::FollowParent);
    }

    #[test]
    fn explicit_requires_model_and_level_in_catalogue() {
        let available = catalogue();
        let mut settings = BuiltinModelSettings::default();
        settings.set_explicit(
            "Explore",
            ModelSelection {
                provider: "zai".to_string(),
                model: "GLM-5.4".to_string(),
                thought: Some("max".to_string()),
            },
        );
        let resolved =
            resolve_builtin_model("Explore", &parent("GLM-5.4"), true, &available, &settings)
                .expect("显式有效");
        match resolved {
            ResolvedModel::Use { selection, reason } => {
                assert_eq!(reason, ResolutionReason::Explicit);
                assert_eq!(selection.model, "GLM-5.4");
            }
            other => panic!("应使用指定模型：{other:?}"),
        }

        settings.set_explicit(
            "Explore",
            ModelSelection {
                provider: "zai".to_string(),
                model: "missing-model".to_string(),
                thought: Some("max".to_string()),
            },
        );
        assert_eq!(
            resolve_builtin_model("Explore", &parent("GLM-5.4"), true, &available, &settings),
            Err(ModelResolutionError::ModelNotInCatalogue)
        );

        settings.set_explicit(
            "Explore",
            ModelSelection {
                provider: "zai".to_string(),
                model: "GLM-5.4".to_string(),
                thought: None,
            },
        );
        assert_eq!(
            resolve_builtin_model("Explore", &parent("GLM-5.4"), true, &available, &settings),
            Err(ModelResolutionError::ReasoningLevelMissing)
        );

        settings.set_explicit(
            "Explore",
            ModelSelection {
                provider: "zai".to_string(),
                model: "GLM-5.4".to_string(),
                thought: Some("ultra".to_string()),
            },
        );
        assert_eq!(
            resolve_builtin_model("Explore", &parent("GLM-5.4"), true, &available, &settings),
            Err(ModelResolutionError::ReasoningLevelMissing)
        );
    }

    #[test]
    fn states_are_mutually_exclusive_and_clearable() {
        let mut settings = BuiltinModelSettings::default();
        let selection = ModelSelection {
            provider: "zai".to_string(),
            model: "GLM-5.4".to_string(),
            thought: Some("max".to_string()),
        };
        settings.set_explicit("Explore", selection.clone());
        assert_eq!(
            settings.state("Explore"),
            BuiltinModelState::Explicit(&selection)
        );
        settings.set_inherit_parent("Explore");
        assert_eq!(settings.state("Explore"), BuiltinModelState::InheritParent);
        settings.set_default("Explore");
        assert_eq!(settings.state("Explore"), BuiltinModelState::Default);
    }

    #[test]
    fn non_builtin_agent_is_rejected() {
        let available = catalogue();
        let settings = BuiltinModelSettings::default();
        assert_eq!(
            resolve_builtin_model(
                "custom-agent",
                &parent("GLM-5.4"),
                true,
                &available,
                &settings
            ),
            Err(ModelResolutionError::AgentNotBuiltin)
        );
    }
}
