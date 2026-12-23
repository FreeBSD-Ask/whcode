//! # 模型计量（T063、FR-207、contracts/event-schema.md §4）
//!
//! 计量来源两级：**供应商返回值**与**本地估算**。估算（启发式 token、估算成本）
//! 必须标记 `cost_is_estimate = true`；供应商返回的计量值另行保存，不得与估算混写
//! （FR-207）。估算启发式：约 4 字符 / token（对 CJK 偏高，仅作预算与展示用途，
//! 不作计量承诺——偏差记录在模块文档）。
//!
//! `RequestCompleted` 事件的载荷按 event-schema §1 示例字段输出
//! （`prompt_tokens` / `completion_tokens` / `latency_ms` / `cost_estimate` /
//! `cost_is_estimate`）。

use serde::Serialize;

/// 一次调用的计量（供应商返回或本地估算）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Usage {
    /// 提示 token 数。
    pub prompt_tokens: u64,
    /// 生成 token 数。
    pub completion_tokens: u64,
    /// 供应商返回的缓存命中提示 token；`None` ＝ 未提供或未知（不写 0 冒充）。
    pub cached_prompt_tokens: Option<u64>,
    /// 往返耗时（毫秒）。
    pub latency_ms: u64,
    /// 成本（供应商返回或估算）。
    pub cost: Option<f64>,
    /// 成本与 token 是否为估算（FR-207：估算必须标记）。
    pub cost_is_estimate: bool,
}

impl Usage {
    /// 本地估算：约 4 字符 / token，成本按估算（`cost_is_estimate = true`）。
    ///
    /// 估算用于预算与展示，不作计量承诺；供应商返回值必须另行保存（FR-207）。
    #[must_use]
    pub fn estimate(prompt: &str, completion: &str) -> Self {
        Self {
            prompt_tokens: estimate_tokens(prompt),
            completion_tokens: estimate_tokens(completion),
            cached_prompt_tokens: None,
            latency_ms: 0,
            cost: None,
            cost_is_estimate: true,
        }
    }

    /// 供应商返回的计量；`cost_is_estimate` 由 Provider 对该值的置信声明决定。
    #[must_use]
    pub fn provider_reported(
        prompt_tokens: u64,
        completion_tokens: u64,
        latency_ms: u64,
        cost: Option<f64>,
        cost_is_estimate: bool,
    ) -> Self {
        Self {
            prompt_tokens,
            completion_tokens,
            cached_prompt_tokens: None,
            latency_ms,
            cost,
            cost_is_estimate,
        }
    }

    /// 记录供应商返回的缓存命中提示 token（additive；不改变既有计量语义）。
    #[must_use]
    pub fn with_cached_prompt_tokens(mut self, cached_prompt_tokens: Option<u64>) -> Self {
        self.cached_prompt_tokens = cached_prompt_tokens;
        self
    }

    /// 缓存命中率（`cached_prompt_tokens / prompt_tokens`）；无缓存数据或提示为空时
    /// 返回 `None`，不补 0。
    #[must_use]
    pub fn cache_hit_rate(&self) -> Option<f64> {
        let cached = self.cached_prompt_tokens?;
        if self.prompt_tokens == 0 {
            return None;
        }
        Some(cached as f64 / self.prompt_tokens as f64)
    }

    /// 附加耗时（估算路径无计时，由调用方填充）。
    #[must_use]
    pub fn with_latency(mut self, latency_ms: u64) -> Self {
        self.latency_ms = latency_ms;
        self
    }

    /// `RequestCompleted` 事件载荷（event-schema §1 示例字段）。
    #[must_use]
    pub fn completion_payload(&self) -> serde_json::Value {
        serde_json::json!({
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
            "cached_prompt_tokens": self.cached_prompt_tokens,
            "latency_ms": self.latency_ms,
            "cost_estimate": self.cost,
            "cost_is_estimate": self.cost_is_estimate,
        })
    }
}

/// 启发式 token 估算：字符数除以 4 向上取整（CJK 偏高，仅预算/展示用途）。
#[must_use]
pub fn estimate_tokens(text: &str) -> u64 {
    let chars = text.chars().count() as u64;
    chars.div_ceil(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_marks_cost_as_estimate_and_uses_heuristic() {
        let usage = Usage::estimate("abcd", "x");
        assert!(usage.cost_is_estimate, "估算必须标记（FR-207）");
        assert_eq!(usage.prompt_tokens, 1);
        assert_eq!(usage.completion_tokens, 1);

        let cjk = Usage::estimate("你好世界", "");
        assert_eq!(
            cjk.prompt_tokens, 1,
            "4 CJK 字符 → 1 token（偏高仅预算用途）"
        );

        let empty = estimate_tokens("");
        assert_eq!(empty, 0);
    }

    #[test]
    fn provider_reported_keeps_claimed_estimate_flag() {
        let reported = Usage::provider_reported(2_100, 540, 7_321, Some(0.004_2), false);
        assert!(!reported.cost_is_estimate, "供应商计量不标估算");
        let payload = reported.completion_payload();
        assert_eq!(payload["prompt_tokens"], 2_100);
        assert_eq!(payload["cost_estimate"], serde_json::json!(0.004_2));
        assert_eq!(payload["cost_is_estimate"], false);

        let unsure = Usage::provider_reported(1, 1, 1, None, true);
        assert!(unsure.cost_is_estimate);
    }

    /// E 域补齐：缓存命中 token 为可选；缺失不补 0，提示为 0 不除零。
    #[test]
    fn cached_prompt_tokens_are_optional_and_never_zero_filled() {
        let usage = Usage::provider_reported(100, 5, 0, None, false);
        assert_eq!(usage.cached_prompt_tokens, None);
        assert_eq!(usage.cache_hit_rate(), None);

        let cached = usage.with_cached_prompt_tokens(Some(80));
        assert_eq!(cached.cache_hit_rate(), Some(0.8));
        assert_eq!(
            cached.completion_payload()["cached_prompt_tokens"].as_u64(),
            Some(80)
        );

        let empty =
            Usage::provider_reported(0, 0, 0, None, false).with_cached_prompt_tokens(Some(0));
        assert_eq!(empty.cache_hit_rate(), None, "提示为 0 不除零");
    }
}
