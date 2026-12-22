//! # 声明式工作流依赖调度（T448／FR-819／ADR-111 §2.7）
//!
//! 步骤以数据描述（id／依赖／提示／超时），规划期校验唯一性、依赖存在与无环；
//! 运行期由调用方按 [`WorkflowRun::ready`] 取就绪批次，交给子代理编排器执行，
//! 再以 [`WorkflowRun::complete`]／[`WorkflowRun::fail`] 记录结果。
//!
//! 关键口径：
//! - **有界**：步骤数 ≤ [`MAX_STEPS`]，提示长度 ≤ [`MAX_PROMPT_CHARS`]；
//! - **无环**：规划期用 Kahn 算法判定，环即拒绝（不静默截断依赖）；
//! - **失败隔离**：步骤失败只把其传递依赖标 `skipped`，无依赖步骤继续；
//! - **确定性**：就绪批次按声明顺序返回，不因完成顺序漂移；
//! - **不写库、不建线程**：调度纯内存，句柄与线程由调用方（父 turn）管理。

use std::collections::{BTreeMap, BTreeSet};

use whcode_domain::{ErrorCode, WhError};

/// 步骤数上限。
pub const MAX_STEPS: usize = 16;

/// 单步提示字符上限（与子代理同一口径）。
pub const MAX_PROMPT_CHARS: usize = 4000;

/// 单批最多就绪步骤（与 ADR-111 在途上限一致）。
pub const MAX_READY_BATCH: usize = 2;

/// 工作流步骤定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowStep {
    /// 步骤 ID（唯一、非空）。
    pub id: String,
    /// 依赖的步骤 ID（必须已声明）。
    pub depends_on: Vec<String>,
    /// 子代理提示（有界）。
    pub prompt: String,
    /// 步骤超时（毫秒，> 0）。
    pub timeout_ms: u64,
}

/// 步骤运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    /// 等待依赖。
    Pending,
    /// 就绪或运行中（由调用方执行）。
    Ready,
    /// 已完成。
    Completed,
    /// 失败。
    Failed,
    /// 因依赖失败而跳过。
    Skipped,
}

/// 工作流运行视图。
#[derive(Debug, Clone)]
pub struct WorkflowRun {
    steps: Vec<WorkflowStep>,
    order: Vec<String>,
    states: BTreeMap<String, StepState>,
}

fn workflow_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

impl WorkflowRun {
    /// 规划工作流：校验上限、唯一性、依赖存在与无环。
    ///
    /// # Errors
    ///
    /// 步骤超限、ID 为空／重复、提示超限、超时为 0、依赖缺失或成环时返回 [`WhError`]。
    pub fn new(steps: Vec<WorkflowStep>) -> Result<Self, WhError> {
        if steps.len() > MAX_STEPS {
            return Err(workflow_err(format!(
                "工作流步骤 {} 超过上限 {MAX_STEPS}",
                steps.len()
            )));
        }
        let mut ids = BTreeSet::new();
        for step in &steps {
            let id = step.id.trim();
            if id.is_empty() {
                return Err(workflow_err("步骤 ID 不能为空"));
            }
            if !ids.insert(id.to_string()) {
                return Err(workflow_err(format!("步骤 ID 重复：{id}")));
            }
            if step.prompt.chars().count() > MAX_PROMPT_CHARS {
                return Err(workflow_err(format!(
                    "步骤 {id} 的提示超过 {MAX_PROMPT_CHARS} 字符"
                )));
            }
            if step.timeout_ms == 0 {
                return Err(workflow_err(format!("步骤 {id} 的超时必须大于 0")));
            }
        }
        for step in &steps {
            for dep in &step.depends_on {
                if !ids.contains(dep) {
                    return Err(workflow_err(format!(
                        "步骤 {} 依赖未声明的步骤：{dep}",
                        step.id
                    )));
                }
                if dep == &step.id {
                    return Err(workflow_err(format!("步骤 {} 不得依赖自身", step.id)));
                }
            }
        }
        let order = topological_order(&steps)?;
        let states = steps
            .iter()
            .map(|step| (step.id.clone(), StepState::Pending))
            .collect();
        let mut run = Self {
            steps,
            order,
            states,
        };
        run.refresh_ready();
        Ok(run)
    }

    /// 就绪批次：依赖全部完成、尚未完成的步骤，按声明顺序，最多 [`MAX_READY_BATCH`] 个。
    #[must_use]
    pub fn ready(&self) -> Vec<&WorkflowStep> {
        self.steps
            .iter()
            .filter(|step| self.states.get(&step.id) == Some(&StepState::Ready))
            .take(MAX_READY_BATCH)
            .collect()
    }

    /// 标记步骤完成；返回是否有新的就绪步骤。
    ///
    /// # Errors
    ///
    /// 步骤不存在或状态不是就绪／运行中时返回 [`WhError`]。
    pub fn complete(&mut self, id: &str) -> Result<bool, WhError> {
        self.transition(id, StepState::Completed)
    }

    /// 标记步骤失败：其全部传递依赖标 `skipped`；失败步骤本身不可重入。
    ///
    /// # Errors
    ///
    /// 步骤不存在或状态不是就绪／运行中时返回 [`WhError`]。
    pub fn fail(&mut self, id: &str) -> Result<bool, WhError> {
        self.transition(id, StepState::Failed)?;
        let mut skipped = BTreeSet::new();
        let mut frontier = vec![id.to_string()];
        while let Some(failed) = frontier.pop() {
            for step in &self.steps {
                if step.depends_on.iter().any(|dep| dep == &failed)
                    && self.states.get(&step.id) != Some(&StepState::Completed)
                    && skipped.insert(step.id.clone())
                {
                    frontier.push(step.id.clone());
                }
            }
        }
        for id in skipped {
            self.states.insert(id, StepState::Skipped);
        }
        self.refresh_ready();
        Ok(true)
    }

    /// 步骤状态（未知步骤返回 `None`）。
    #[must_use]
    pub fn state(&self, id: &str) -> Option<StepState> {
        self.states.get(id).copied()
    }

    /// 是否全部终结（完成／失败／跳过）。
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.states.values().all(|state| {
            matches!(
                state,
                StepState::Completed | StepState::Failed | StepState::Skipped
            )
        })
    }

    /// 规划序（拓扑序，同层按声明顺序）。
    #[must_use]
    pub fn order(&self) -> &[String] {
        &self.order
    }

    fn transition(&mut self, id: &str, next: StepState) -> Result<bool, WhError> {
        let Some(state) = self.states.get_mut(id) else {
            return Err(workflow_err(format!("步骤不存在：{id}")));
        };
        if !matches!(*state, StepState::Ready) {
            return Err(workflow_err(format!(
                "步骤 {id} 当前状态 {:?} 不允许该操作",
                state
            )));
        }
        *state = next;
        self.refresh_ready();
        Ok(true)
    }

    fn refresh_ready(&mut self) {
        for step in &self.steps {
            let Some(state) = self.states.get(&step.id) else {
                continue;
            };
            if *state != StepState::Pending {
                continue;
            }
            let deps_done = step
                .depends_on
                .iter()
                .all(|dep| self.states.get(dep) == Some(&StepState::Completed));
            if deps_done {
                self.states.insert(step.id.clone(), StepState::Ready);
            }
        }
    }
}

/// Kahn 拓扑排序；同层按声明顺序（BTreeSet 按插入序无法保证，故用向量扫描）。
fn topological_order(steps: &[WorkflowStep]) -> Result<Vec<String>, WhError> {
    let mut remaining: Vec<&WorkflowStep> = steps.iter().collect();
    let mut done: BTreeSet<String> = BTreeSet::new();
    let mut order = Vec::with_capacity(steps.len());
    while !remaining.is_empty() {
        let mut progressed = false;
        let mut still = Vec::new();
        for step in remaining {
            if step.depends_on.iter().all(|dep| done.contains(dep)) {
                done.insert(step.id.clone());
                order.push(step.id.clone());
                progressed = true;
            } else {
                still.push(step);
            }
        }
        if !progressed {
            let stuck: Vec<&str> = still.iter().map(|step| step.id.as_str()).collect();
            return Err(workflow_err(format!("工作流依赖成环：{stuck:?}")));
        }
        remaining = still;
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str, deps: &[&str]) -> WorkflowStep {
        WorkflowStep {
            id: id.to_string(),
            depends_on: deps.iter().map(|dep| (*dep).to_string()).collect(),
            prompt: format!("执行 {id}"),
            timeout_ms: 1_000,
        }
    }

    #[test]
    fn topological_order_is_declaration_stable() {
        let run = WorkflowRun::new(vec![
            step("c", &["a", "b"]),
            step("a", &[]),
            step("b", &["a"]),
        ])
        .expect("规划");
        assert_eq!(run.order(), ["a", "b", "c"]);
        let ready: Vec<&str> = run.ready().iter().map(|step| step.id.as_str()).collect();
        assert_eq!(ready, ["a"], "只有无依赖步骤就绪");
    }

    #[test]
    fn ready_batch_is_bounded_and_deterministic() {
        let run =
            WorkflowRun::new(vec![step("a", &[]), step("b", &[]), step("c", &[])]).expect("规划");
        let ready: Vec<&str> = run.ready().iter().map(|step| step.id.as_str()).collect();
        assert_eq!(ready, ["a", "b"], "单批最多 2 个，按声明序");
    }

    #[test]
    fn completion_unlocks_dependents_in_order() {
        let mut run = WorkflowRun::new(vec![step("a", &[]), step("b", &["a"]), step("c", &["a"])])
            .expect("规划");
        assert_eq!(run.state("b"), Some(StepState::Pending));
        run.complete("a").expect("完成");
        assert_eq!(run.state("b"), Some(StepState::Ready));
        assert_eq!(run.state("c"), Some(StepState::Ready));
        let ready: Vec<&str> = run.ready().iter().map(|step| step.id.as_str()).collect();
        assert_eq!(ready, ["b", "c"]);
        run.complete("b").expect("完成");
        run.complete("c").expect("完成");
        assert!(run.is_finished());
    }

    #[test]
    fn failure_skips_transitive_dependents_only() {
        let mut run = WorkflowRun::new(vec![
            step("root", &[]),
            step("left", &["root"]),
            step("leaf", &["left"]),
            step("right", &["root"]),
        ])
        .expect("规划");
        run.complete("root").expect("根完成");
        run.fail("left").expect("失败");
        assert_eq!(run.state("left"), Some(StepState::Failed));
        assert_eq!(run.state("leaf"), Some(StepState::Skipped));
        assert_eq!(run.state("right"), Some(StepState::Ready), "无依赖分支继续");
        assert!(!run.is_finished());
        assert!(run.fail("left").is_err(), "失败不可重入");
    }

    #[test]
    fn planning_rejects_cycles_unknown_deps_and_bad_bounds() {
        let cycle = vec![step("a", &["b"]), step("b", &["a"])];
        assert!(WorkflowRun::new(cycle).is_err(), "环必须拒绝");
        assert!(
            WorkflowRun::new(vec![step("a", &["missing"])]).is_err(),
            "未知依赖"
        );
        assert!(
            WorkflowRun::new(vec![step("a", &[]), step("a", &[])]).is_err(),
            "重复 ID"
        );
        assert!(
            WorkflowRun::new(vec![WorkflowStep {
                timeout_ms: 0,
                ..step("a", &[])
            }])
            .is_err(),
            "超时 0"
        );
        let too_many: Vec<WorkflowStep> = (0..=MAX_STEPS)
            .map(|index| step(&format!("s{index}"), &[]))
            .collect();
        assert_eq!(
            WorkflowRun::new(too_many).expect_err("步骤上限").code,
            ErrorCode::InvalidState,
            "步骤上限"
        );
        let oversized = WorkflowStep {
            prompt: "x".repeat(MAX_PROMPT_CHARS + 1),
            ..step("a", &[])
        };
        assert_eq!(
            WorkflowRun::new(vec![oversized])
                .expect_err("提示上限")
                .code,
            ErrorCode::InvalidState,
            "提示上限"
        );
    }
}
