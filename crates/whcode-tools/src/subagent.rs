//! # 后台子代理派发工具（T448／FR-819／ADR-111 §2.3）
//!
//! `spawn_subagent` 是模型触发后台子代理的入口：父 turn 只登记派发意图
//! （`ToolCallStarted`，面板“运行中”），真正的子 turn 由 serve 循环在 turn 边界经
//! 子会话 `subagent:<parent>:<id>` 派发，join 后据子会话结果落 `ToolCallFinished`。
//!
//! ## 暴露条件（ADR-111 §2.3 修订）
//!
//! 只有会在 turn 边界消费 `TurnOutcome::subagent_spawns` 的装配（serve 循环）才注册本工具；
//! 其他前端不注册——模型看不到、不可触发，避免“卡片永远运行中”的悬空语义。
//!
//! ## 安全与有界
//!
//! 无 IO、无线程；每 turn 至多 `MAX_SUBAGENTS_PER_TURN`（常量在 whcode_app 的 turn 层）
//! 由 turn 循环校验；本工具只提供描述符与防御性 `execute`。

use std::path::Path;

use serde_json::{Value, json};
use whcode_domain::WhError;

use crate::registry::{
    ParamType, SideEffectScope, Tool, ToolDescriptor, ToolOutput, ToolParameter,
};

/// 工具稳定名（与 `whcode-app::turn` 的拦截分支共用）。
pub const SPAWN_SUBAGENT_TOOL: &str = "spawn_subagent";

/// 模型触发后台子代理的工具（描述符；执行由 turn 循环与 serve 派发承接）。
#[derive(Debug)]
pub struct SpawnSubagent;

impl SpawnSubagent {
    /// 目录投影用的静态描述（无运行期依赖）。
    #[must_use]
    pub fn descriptor_meta() -> ToolDescriptor {
        ToolDescriptor {
            name: SPAWN_SUBAGENT_TOOL,
            description: "把一个可独立完成的子任务委派给后台子代理：立即返回 queued，\
                 子代理在独立子会话中运行，结果在后续 turn 边界 join 回父会话。\
                 只用于可并行、可独立描述的调查或实现任务；子代理不得再委派\
                 （深度上限 1），每 turn 至多 2 个。prompt 必须非空且写清目标与验收。",
            parameters: vec![
                ToolParameter {
                    name: "prompt",
                    kind: ParamType::String,
                    required: true,
                    description: "子任务描述（非空；目标、范围与完成判据）",
                },
                ToolParameter {
                    name: "iterations_limit",
                    kind: ParamType::Integer,
                    required: false,
                    description: "子代理迭代上限（可选；不得超过当前 turn 的上限）",
                },
            ],
            side_effect_scope: SideEffectScope::SessionState,
            timeout_ms: None,
            output_schema: Some(json!({
                "type": "object",
                "required": ["state"],
                "properties": {
                    "state": { "type": "string", "const": "queued" },
                    "subagent_id": { "type": "string" },
                },
                "additionalProperties": false,
            })),
        }
    }
}

impl Tool for SpawnSubagent {
    fn descriptor(&self) -> ToolDescriptor {
        Self::descriptor_meta()
    }

    /// 防御性：本工具应在 turn 循环被拦截（需父 turn 会话与 serve 派发）；直达工具层说明接线缺失。
    fn execute(&self, _workspace: &Path, _arguments: &Value) -> Result<ToolOutput, WhError> {
        Err(WhError::invalid_state(
            "spawn_subagent 需在 turn 循环内登记并由 serve 循环派发；直达工具层不可用",
        ))
    }

    /// 模型面投影：给一句结构化摘要（终态由 join 点回填 role:tool）。
    fn render(&self, _arguments: &Value, value: &Value) -> Result<String, WhError> {
        let state = value
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("queued");
        Ok(format!("子代理：{state}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_requires_prompt_and_is_stable() {
        let descriptor = SpawnSubagent.descriptor();
        assert_eq!(descriptor.name, "spawn_subagent");
        assert!(
            descriptor
                .parameters
                .iter()
                .any(|parameter| parameter.name == "prompt" && parameter.required),
            "prompt 必填"
        );
        assert!(descriptor.output_schema.is_some());
    }

    #[test]
    fn direct_execute_is_rejected_defensively() {
        let err = SpawnSubagent
            .execute(Path::new("."), &json!({"prompt": "x"}))
            .expect_err("直达工具层须拒绝");
        assert!(err.message.contains("serve"), "{err}");
    }
}
