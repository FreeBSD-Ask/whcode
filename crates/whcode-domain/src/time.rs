//! # 时间原语：Unix 毫秒时间戳的单一语义
//!
//! 全仓只经 [`now_ms`] 读取系统时钟，不使用各处自行拼写的 `SystemTime` 转换
//! （2026-12-20 安全审计：同一时间线曾有四套失败语义：`u64::MAX`、`0`、
//! 截断与饱和）。
//!
//! 语义：早于 Unix 纪元（系统时钟错误）时饱和为 `0` 并保持可判定——调用方不得把
//! `0` 当作真实时间；审计字段在需要区分时应同时记录 `clock_error`。

/// 当前 Unix 毫秒时间戳；时钟早于纪元时返回 `0`（饱和，不 panic）。
#[must_use]
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 正常时钟下为非零且单调不减的近似值（容忍时钟粒度）。
    #[test]
    fn now_ms_is_positive_and_monotonic() {
        let first = now_ms();
        let second = now_ms();
        assert!(first > 0, "正常时钟下时间戳必须为正");
        assert!(second >= first, "时间戳不得回退：{first} → {second}");
    }
}
