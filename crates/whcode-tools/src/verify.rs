//! # Goal 验证触发工具（T447／FR-818／ADR-122）
//!
//! `verify_goal` 是**模型触发验证**的入口（ADR-122 §2.2/§2.4 T4）：模型据此请求对当前目标
//! 跑一次用户所附的验证命令。真正的执行（载命令 → 白名单校验 → 治理化 shell → 落事件）在
//! `whcode-app` 的 turn 循环内完成（本 crate 是叶子、不触库）；本工具只提供**清单里的描述符**
//! 与防御性 `execute`。
//!
//! ## 安全边界（ADR-122 §2.4 T4）
//!
//! 模型只**触发**验证、**不撰写**命令——验证命令由用户在设目标时显式给定（§2.1），
//! 本工具不接受命令参数。命令不在 shell 白名单或无法执行时按未通过处理（fail-closed）。
//!
//! ## 有界性
//!
//! 无参数、无 IO、无线程；每 turn 至多一次的限制在 turn 循环（`whcode-app::turn`）内实施。

use std::path::Path;

use serde_json::{Value, json};
use whcode_domain::WhError;

use crate::registry::{SideEffectScope, Tool, ToolDescriptor, ToolOutput};

/// 工具稳定名（与 `whcode-app::turn` 的拦截分支共用）。
pub const VERIFY_GOAL_TOOL: &str = "verify_goal";

/// 模型触发目标验证的工具（描述符；执行由 turn 循环承接）。
#[derive(Debug)]
pub struct VerifyGoal;

impl VerifyGoal {
    /// 目录投影用的静态描述（无运行期依赖）。
    #[must_use]
    pub fn descriptor_meta() -> ToolDescriptor {
        ToolDescriptor {
            name: VERIFY_GOAL_TOOL,
            description: "对当前会话目标跑一次验证：执行用户在设目标时给定的验证命令，\
                 按退出码判定目标是否达成（退出 0＝通过）。命令不在 shell 白名单或无法执行时\
                 按未通过处理（fail-closed，不伪造达成）。模型只触发、不撰写命令；目标未设\
                 验证命令时调用会显式失败。每 turn 至多一次。",
            parameters: vec![],
            side_effect_scope: SideEffectScope::SessionState,
            timeout_ms: None,
            output_schema: Some(json!({
                "type": "object",
                "required": ["passed", "goal_complete"],
                "properties": {
                    "passed": { "type": "boolean" },
                    "goal_complete": { "type": "boolean" },
                    "iteration": { "type": "integer" },
                    "state": { "type": "string" },
                },
                "additionalProperties": false,
            })),
        }
    }
}

impl Tool for VerifyGoal {
    fn descriptor(&self) -> ToolDescriptor {
        Self::descriptor_meta()
    }

    /// 防御性：本工具应在 turn 循环被拦截（需连接与 shell 治理）；直达工具层说明接线缺失。
    fn execute(&self, _workspace: &Path, _arguments: &Value) -> Result<ToolOutput, WhError> {
        Err(WhError::invalid_state(
            "verify_goal 需在 turn 循环内执行（载验证命令＋治理化 shell）；直达工具层不可用",
        ))
    }

    /// 模型面投影：给一句结构化摘要（真实结果由 turn 循环回填 role:tool）。
    fn render(&self, _arguments: &Value, value: &Value) -> Result<String, WhError> {
        let passed = value
            .get("passed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let complete = value
            .get("goal_complete")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(format!(
            "目标验证：{}（目标{}）",
            if passed { "通过" } else { "未通过" },
            if complete { "已达成" } else { "未达成" }
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_is_no_arg_and_stable() {
        let descriptor = VerifyGoal.descriptor();
        assert_eq!(descriptor.name, "verify_goal");
        assert!(
            descriptor.parameters.is_empty(),
            "不接受命令参数（模型不撰写命令）"
        );
        assert!(descriptor.output_schema.is_some());
    }

    #[test]
    fn direct_execute_is_rejected_defensively() {
        let err = VerifyGoal
            .execute(Path::new("."), &json!({}))
            .expect_err("直达工具层须拒绝");
        assert!(err.message.contains("turn 循环"), "{err}");
    }
}
