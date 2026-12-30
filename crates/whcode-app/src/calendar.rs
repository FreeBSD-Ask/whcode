//! # 本地日历与时间线分桶（z.M.086／FR-813／ADR-144）
//!
//! 展示层语义：按本地时区把 Unix 毫秒时间戳落到本地日历日，再按上游
//! `sidebar-task-timeline-groups.md` 的九级阶梯分桶（今天／昨天／2 天前／3 天前／
//! 本周／上周／本月／上月／更早）。自然周起点由调用方按 UI 语言给出（上游 CLDR
//! firstDay：en／ja／ko／pt-BR／id-ID／hi 从周日起，其余从周一起）。
//!
//! 边界：本模块只做只读计算，不读时钟（`now_ms` 由调用方给出），不落库、不产生副作用；
//! 本地偏移取自 `time` 的 `local-offset`（ADR-144），取不到时显式回退 UTC。
//!
//! 夏令时：日期段按本地日历计算，偏移按**每个时间戳各自求值**（不是用当前偏移套所有
//! 时间戳），故 23／25 小时的一天不会被毫秒差取整误判。

use time::{Date, Month, OffsetDateTime, UtcOffset};

/// 1970-01-01 的儒略日序号（本地日序号 = 儒略日 − 本常量）。
const EPOCH_JULIAN_DAY: i32 = 2_440_588;

/// 时间线分组（九级阶梯：今天／昨天／2 天前／3 天前／本周／上周／本月／上月／更早）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineBucket {
    /// 今天（含未来时间戳）。
    Today,
    /// 昨天。
    Yesterday,
    /// 2 或 3 天前（值为 2／3）。
    DaysAgo(i64),
    /// 本周（早于 3 天前但落在本周起点之后）。
    ThisWeek,
    /// 上周。
    LastWeek,
    /// 本月。
    ThisMonth,
    /// 上月。
    LastMonth,
    /// 更早。
    Older,
}

impl TimelineBucket {
    /// 稳定键：`today`／`yesterday`／`daysAgo:2`／`daysAgo:3`／`thisWeek`／`lastWeek`／
    /// `thisMonth`／`lastMonth`／`older`（上游 `timelineDates.ts` 同形）。
    #[must_use]
    pub fn key(self) -> String {
        match self {
            Self::Today => "today".to_string(),
            Self::Yesterday => "yesterday".to_string(),
            Self::DaysAgo(days) => format!("daysAgo:{days}"),
            Self::ThisWeek => "thisWeek".to_string(),
            Self::LastWeek => "lastWeek".to_string(),
            Self::ThisMonth => "thisMonth".to_string(),
            Self::LastMonth => "lastMonth".to_string(),
            Self::Older => "older".to_string(),
        }
    }

    /// 阶梯序（今天 0 → 更早 8），用于组顺序稳定（输入顺序无关）。
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Today => 0,
            Self::Yesterday => 1,
            Self::DaysAgo(2) => 2,
            Self::DaysAgo(_) => 3,
            Self::ThisWeek => 4,
            Self::LastWeek => 5,
            Self::ThisMonth => 6,
            Self::LastMonth => 7,
            Self::Older => 8,
        }
    }
}

/// 时间戳（Unix 毫秒）在本地日历下的日序号（自 1970-01-01 起的本地日数）。
///
/// 本地偏移取不到（系统时区不可用或时间戳越界）时显式回退 UTC。
#[must_use]
pub fn local_day_number(timestamp_ms: i64) -> i64 {
    day_number_at(timestamp_ms, local_offset_at(timestamp_ms))
}

/// 时间线分桶（九级阶梯）：`week_starts_on_sunday` 决定自然周起点。
#[must_use]
pub fn timeline_bucket(
    timestamp_ms: i64,
    now_ms: i64,
    week_starts_on_sunday: bool,
) -> TimelineBucket {
    timeline_bucket_with(
        timestamp_ms,
        now_ms,
        week_starts_on_sunday,
        &local_offset_at,
    )
}

/// 时间线桶本地化文案（九级阶梯；`daysAgo:N` 经 `{days}` 占位）。
///
/// 输入为 [`TimelineBucket::key`] 的稳定键（`today`／`yesterday`／`daysAgo:2`／
/// `thisWeek`／`lastWeek`／`thisMonth`／`lastMonth`／`older`）；键名到词条键显式映射
/// （词条键用下划线，稳定键用驼峰，不做字符串拼接）。未知键原样返回，不伪造文案。
#[must_use]
pub fn bucket_label(texts: &whcode_domain::i18n::I18n, bucket_key: &str) -> String {
    let key = match bucket_key {
        "today" => "gui.task.bucket.today",
        "yesterday" => "gui.task.bucket.yesterday",
        "thisWeek" => "gui.task.bucket.this_week",
        "lastWeek" => "gui.task.bucket.last_week",
        "thisMonth" => "gui.task.bucket.this_month",
        "lastMonth" => "gui.task.bucket.last_month",
        "older" => "gui.task.bucket.older",
        other => {
            let Some(days) = other.strip_prefix("daysAgo:") else {
                return other.to_string();
            };
            return texts.resolve_fmt("gui.task.bucket.days_ago", &[("days", days)]);
        }
    };
    texts.resolve(key).to_string()
}

/// 某时间戳的本地偏移；取不到时回退 UTC（不 panic、不依赖线程状态）。
fn local_offset_at(timestamp_ms: i64) -> UtcOffset {
    utc_datetime(timestamp_ms)
        .ok()
        .and_then(|utc| UtcOffset::local_offset_at(utc).ok())
        .unwrap_or(UtcOffset::UTC)
}

fn utc_datetime(timestamp_ms: i64) -> Result<OffsetDateTime, time::error::ComponentRange> {
    let nanos = i128::from(timestamp_ms) * 1_000_000;
    OffsetDateTime::from_unix_timestamp_nanos(nanos)
}

fn epoch_date() -> Date {
    Date::from_calendar_date(1970, Month::January, 1).unwrap_or(Date::MIN)
}

fn day_number_at(timestamp_ms: i64, offset: UtcOffset) -> i64 {
    let date = utc_datetime(timestamp_ms)
        .map(|utc| utc.to_offset(offset).date())
        .unwrap_or_else(|_| epoch_date());
    i64::from(date.to_julian_day()) - i64::from(EPOCH_JULIAN_DAY)
}

fn day_of(date: Date) -> i64 {
    i64::from(date.to_julian_day()) - i64::from(EPOCH_JULIAN_DAY)
}

/// 本月起点与上月起点的本地日序号（按 `date` 的年月求值）。
fn month_starts(date: Date) -> (i64, i64) {
    let year = date.year();
    let month = date.month();
    let first = Date::from_calendar_date(year, month, 1).map_or(0, day_of);
    let (prev_year, prev_month) = if month == Month::January {
        (year - 1, Month::December)
    } else {
        (year, month.previous())
    };
    let prev_first = Date::from_calendar_date(prev_year, prev_month, 1).map_or(0, day_of);
    (first, prev_first)
}

/// 纯函数核心：每个时间戳各自取偏移（可表达夏令时差异），`now` 的本地日期决定周／月起点。
fn timeline_bucket_with(
    timestamp_ms: i64,
    now_ms: i64,
    week_starts_on_sunday: bool,
    offset_at: &dyn Fn(i64) -> UtcOffset,
) -> TimelineBucket {
    let now_offset = offset_at(now_ms);
    let now_local = utc_datetime(now_ms)
        .map(|utc| utc.to_offset(now_offset))
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let today = day_of(now_local.date());
    let day = day_number_at(timestamp_ms, offset_at(timestamp_ms));
    let days_ago = today - day;
    let weekday = now_local.weekday().number_days_from_sunday();
    let back = (i64::from(weekday) + if week_starts_on_sunday { 0 } else { 6 }) % 7;
    let week_start = today - back;
    let (month_start, last_month_start) = month_starts(now_local.date());
    if days_ago <= 0 {
        TimelineBucket::Today
    } else if days_ago == 1 {
        TimelineBucket::Yesterday
    } else if days_ago <= 3 {
        TimelineBucket::DaysAgo(days_ago)
    } else if day >= week_start {
        TimelineBucket::ThisWeek
    } else if day >= week_start - 7 {
        TimelineBucket::LastWeek
    } else if day >= month_start {
        TimelineBucket::ThisMonth
    } else if day >= last_month_start {
        TimelineBucket::LastMonth
    } else {
        TimelineBucket::Older
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造某本地时刻（给定偏移）的 Unix 毫秒时间戳。
    fn ms_at(year: i32, month: Month, day: u8, hour: u8, offset_hours: i8) -> i64 {
        let offset = UtcOffset::from_hms(offset_hours, 0, 0).expect("偏移");
        let local = Date::from_calendar_date(year, month, day)
            .expect("日期")
            .with_hms(hour, 0, 0)
            .expect("时刻")
            .assume_offset(offset);
        local.unix_timestamp() * 1000
    }

    #[test]
    fn bucket_ladder_covers_all_nine_levels_with_fixed_offset() {
        let offset = UtcOffset::from_hms(8, 0, 0).expect("+08:00");
        let fixed = |_ms: i64| offset;
        // 2026-06-21 是周日（周一为一周起点时，本周从 06-15 开始）。
        let now = ms_at(2026, Month::June, 21, 12, 8);
        let bucket = |ms: i64| timeline_bucket_with(ms, now, false, &fixed);
        assert_eq!(bucket(now), TimelineBucket::Today);
        assert_eq!(
            bucket(now + 86_400_000),
            TimelineBucket::Today,
            "未来时间戳归今天"
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 20, 9, 8)),
            TimelineBucket::Yesterday
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 19, 9, 8)),
            TimelineBucket::DaysAgo(2)
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 18, 9, 8)),
            TimelineBucket::DaysAgo(3)
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 17, 9, 8)),
            TimelineBucket::ThisWeek
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 15, 0, 8)),
            TimelineBucket::ThisWeek,
            "本周起点含在内"
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 14, 23, 8)),
            TimelineBucket::LastWeek
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 8, 0, 8)),
            TimelineBucket::LastWeek,
            "上周起点含在内"
        );
        assert_eq!(
            bucket(ms_at(2026, Month::June, 1, 9, 8)),
            TimelineBucket::ThisMonth
        );
        assert_eq!(
            bucket(ms_at(2026, Month::May, 20, 9, 8)),
            TimelineBucket::LastMonth
        );
        assert_eq!(
            bucket(ms_at(2026, Month::April, 30, 9, 8)),
            TimelineBucket::Older
        );
        let keys: Vec<String> = [
            TimelineBucket::Today,
            TimelineBucket::Yesterday,
            TimelineBucket::DaysAgo(2),
            TimelineBucket::DaysAgo(3),
            TimelineBucket::ThisWeek,
            TimelineBucket::LastWeek,
            TimelineBucket::ThisMonth,
            TimelineBucket::LastMonth,
            TimelineBucket::Older,
        ]
        .into_iter()
        .map(TimelineBucket::key)
        .collect();
        assert_eq!(
            keys,
            [
                "today",
                "yesterday",
                "daysAgo:2",
                "daysAgo:3",
                "thisWeek",
                "lastWeek",
                "thisMonth",
                "lastMonth",
                "older"
            ],
            "九级阶梯稳定键"
        );
    }

    #[test]
    fn week_start_follows_locale_rule() {
        let offset = UtcOffset::from_hms(8, 0, 0).expect("+08:00");
        let fixed = |_ms: i64| offset;
        // 2026-06-21 周日 12:00：周一起点时本周从 06-15 开始；周日起点时本周从 06-21 开始。
        let now = ms_at(2026, Month::June, 21, 12, 8);
        let wednesday = ms_at(2026, Month::June, 17, 9, 8);
        assert_eq!(
            timeline_bucket_with(wednesday, now, false, &fixed),
            TimelineBucket::ThisWeek,
            "周一起点：06-17 属本周"
        );
        assert_eq!(
            timeline_bucket_with(wednesday, now, true, &fixed),
            TimelineBucket::LastWeek,
            "周日起点：06-17 属上周"
        );
    }

    #[test]
    fn bucket_uses_per_timestamp_offset_across_dst() {
        // 冬令时 +01:00、夏令时 +02:00；now 在夏令时。
        let dst = |ms: i64| {
            if ms < ms_at(2026, Month::April, 1, 0, 2) {
                UtcOffset::from_hms(1, 0, 0).expect("+01:00")
            } else {
                UtcOffset::from_hms(2, 0, 0).expect("+02:00")
            }
        };
        let now = ms_at(2026, Month::March, 30, 1, 2);
        // 3 月 29 日 23:30（+01:00）是本地昨天，虽与 now 的毫秒差小于 24 小时。
        let yesterday_late = ms_at(2026, Month::March, 29, 23, 1);
        assert_eq!(
            timeline_bucket_with(yesterday_late, now, false, &dst),
            TimelineBucket::Yesterday,
            "按本地日历而非毫秒差"
        );
    }

    #[test]
    fn local_day_number_matches_utc_within_one_day() {
        let now = time::OffsetDateTime::now_utc().unix_timestamp() * 1000;
        let local = local_day_number(now);
        let utc = day_number_at(now, UtcOffset::UTC);
        assert!((local - utc).abs() <= 1, "本地日与 UTC 日相差不超过 1 天");
    }

    #[test]
    fn rank_orders_ladder_from_today_to_older() {
        let mut buckets = [
            TimelineBucket::Older,
            TimelineBucket::LastWeek,
            TimelineBucket::Today,
            TimelineBucket::DaysAgo(3),
            TimelineBucket::ThisMonth,
            TimelineBucket::Yesterday,
            TimelineBucket::DaysAgo(2),
            TimelineBucket::LastMonth,
            TimelineBucket::ThisWeek,
        ];
        buckets.sort_by_key(|bucket| bucket.rank());
        assert_eq!(
            buckets,
            [
                TimelineBucket::Today,
                TimelineBucket::Yesterday,
                TimelineBucket::DaysAgo(2),
                TimelineBucket::DaysAgo(3),
                TimelineBucket::ThisWeek,
                TimelineBucket::LastWeek,
                TimelineBucket::ThisMonth,
                TimelineBucket::LastMonth,
                TimelineBucket::Older,
            ]
        );
    }

    /// z.M.086／z.L.057：九个桶稳定键都必须映射到本地化文案（不出现原始键名）。
    #[test]
    fn bucket_label_localizes_all_nine_ladder_keys() {
        let zh = whcode_domain::i18n::I18n::default();
        let en = whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        let expected = [
            ("today", "今天", "Today"),
            ("yesterday", "昨天", "Yesterday"),
            ("daysAgo:2", "2 天前", "2 days ago"),
            ("daysAgo:3", "3 天前", "3 days ago"),
            ("thisWeek", "本周", "This week"),
            ("lastWeek", "上周", "Last week"),
            ("thisMonth", "本月", "This month"),
            ("lastMonth", "上月", "Last month"),
            ("older", "更早", "Older"),
        ];
        for (key, zh_label, en_label) in expected {
            let zh_text = bucket_label(&zh, key);
            let en_text = bucket_label(&en, key);
            assert_eq!(zh_text, zh_label, "中文桶 {key}");
            assert_eq!(en_text, en_label, "英文桶 {key}");
            assert_ne!(zh_text, key, "不得回退为原始键名 {key}");
            assert_ne!(en_text, key, "不得回退为原始键名 {key}");
        }
        assert_eq!(bucket_label(&zh, "unknown"), "unknown", "未知键原样返回");
    }
}
