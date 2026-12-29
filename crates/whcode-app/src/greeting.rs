//! 空态问候与草稿建议提示（z.M.085／FR-812）。
//!
//! 上游依据：`docs/ui/chat-empty-time-greeting.md` 与
//! `docs/ui/conversation-draft-suggested-prompts.md`（ZCode `82a618d4`）。
//! 问候按用户设备本地小时分六段（05—08 早上、09—11 上午、12—13 中午、
//! 14—17 下午、18—22 晚上、23—04 夜深）；文案走 i18n，不在组件内硬编码。
//! 建议提示为草稿空态的三条固定提示：点击只预填 Composer，不自动发送。
//!
//! 本地偏移取自 `time` 的 `local-offset`（ADR-144，与 `calendar` 同源）；
//! 取不到时显式回退 UTC，不 panic、不伪造本地时间。

use time::OffsetDateTime;

/// 六个时段的 i18n 键（顺序固定）。
pub const GREETING_KEYS: [&str; 6] = [
    "gui.chat.greeting.early",
    "gui.chat.greeting.morning",
    "gui.chat.greeting.noon",
    "gui.chat.greeting.afternoon",
    "gui.chat.greeting.evening",
    "gui.chat.greeting.late",
];

/// 三条草稿建议提示的 i18n 键（顺序固定）。
pub const SUGGESTION_KEYS: [&str; 3] = [
    "gui.chat.suggest.explain",
    "gui.chat.suggest.fix_tests",
    "gui.chat.suggest.review_changes",
];

/// 问候时段（按本地小时）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GreetingSlot {
    /// 05:00—08:59。
    Early,
    /// 09:00—11:59。
    Morning,
    /// 12:00—13:59。
    Noon,
    /// 14:00—17:59。
    Afternoon,
    /// 18:00—22:59。
    Evening,
    /// 23:00—04:59。
    Late,
}

impl GreetingSlot {
    /// 按小时（0—23，越界按 24 取模）映射到时段。
    #[must_use]
    pub fn for_hour(hour: u8) -> Self {
        match hour % 24 {
            5..=8 => Self::Early,
            9..=11 => Self::Morning,
            12..=13 => Self::Noon,
            14..=17 => Self::Afternoon,
            18..=22 => Self::Evening,
            _ => Self::Late,
        }
    }

    /// 该时段的 i18n 键。
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Early => GREETING_KEYS[0],
            Self::Morning => GREETING_KEYS[1],
            Self::Noon => GREETING_KEYS[2],
            Self::Afternoon => GREETING_KEYS[3],
            Self::Evening => GREETING_KEYS[4],
            Self::Late => GREETING_KEYS[5],
        }
    }
}

/// 当前本地小时（0—23）；本地偏移取不到时回退 UTC。
#[must_use]
pub fn local_hour() -> u8 {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .hour()
}

/// 当前本地时段。
#[must_use]
pub fn local_slot() -> GreetingSlot {
    GreetingSlot::for_hour(local_hour())
}

/// 三条建议提示的 i18n 键。
#[must_use]
pub fn suggestion_keys() -> [&'static str; 3] {
    SUGGESTION_KEYS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_upstream_boundaries() {
        let cases = [
            (0, GreetingSlot::Late),
            (4, GreetingSlot::Late),
            (5, GreetingSlot::Early),
            (8, GreetingSlot::Early),
            (9, GreetingSlot::Morning),
            (11, GreetingSlot::Morning),
            (12, GreetingSlot::Noon),
            (13, GreetingSlot::Noon),
            (14, GreetingSlot::Afternoon),
            (17, GreetingSlot::Afternoon),
            (18, GreetingSlot::Evening),
            (22, GreetingSlot::Evening),
            (23, GreetingSlot::Late),
        ];
        for (hour, expected) in cases {
            assert_eq!(GreetingSlot::for_hour(hour), expected, "hour={hour}");
        }
        assert_eq!(GreetingSlot::for_hour(24), GreetingSlot::Late);
    }

    #[test]
    fn every_slot_and_suggestion_has_a_distinct_key() {
        let mut keys: Vec<&str> = GREETING_KEYS.to_vec();
        keys.extend(SUGGESTION_KEYS);
        keys.sort_unstable();
        let unique = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), unique, "键必须唯一");
        for slot in [
            GreetingSlot::Early,
            GreetingSlot::Morning,
            GreetingSlot::Noon,
            GreetingSlot::Afternoon,
            GreetingSlot::Evening,
            GreetingSlot::Late,
        ] {
            assert!(slot.key().starts_with("gui.chat.greeting."));
        }
        assert_eq!(suggestion_keys(), SUGGESTION_KEYS);
    }

    #[test]
    fn local_hour_is_within_day() {
        assert!(local_hour() < 24);
    }
}
