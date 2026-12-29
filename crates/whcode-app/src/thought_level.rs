//! 思考档位展示投影（z.K.123／FR-839；上游 `chat-thought-level-control`）。
//!
//! 纯函数：档位文案词条键、关闭类判定、阶梯进度与循环切换。GUI 与 Web 共用同一口径；
//! 选中与提交始终保留声明中的原始 `value`，本模块不做持久化与协议改写。

use crate::llm::ThoughtLevel;

/// 是否为关闭类思考档位值（z.K.123；上游 `thoughtLevelLabels` 的 off 组）。
///
/// 去首尾空白、ASCII 小写比较；关闭类档位在阶梯条上视为零强度。
#[must_use]
pub fn thought_level_is_off(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "disabled" | "false" | "no" | "none" | "nothink" | "no-think" | "no_think" | "off"
    )
}

/// 思考档位展示词条键（z.K.123／FR-839；对齐上游 `thoughtLevelLabels` 词表）。
///
/// 已知档位值（去首尾空白后不区分大小写）映射到本地化词条键；未知值返回 `None`，
/// 由调用方回退到剖面提供的档位名或原始值。选中与提交始终保留原始 `value`，
/// 不合并同名选项，也不按名称猜强度。
#[must_use]
pub fn thought_level_label_key(value: &str) -> Option<&'static str> {
    if thought_level_is_off(value) {
        return Some("gui.chat.thinking.level.off");
    }
    match value.trim().to_ascii_lowercase().as_str() {
        "enable" | "enabled" | "on" | "true" => Some("gui.chat.thinking.level.on"),
        "minimal" => Some("gui.chat.thinking.level.minimal"),
        "low" => Some("gui.chat.thinking.level.low"),
        "medium" => Some("gui.chat.thinking.level.medium"),
        "high" => Some("gui.chat.thinking.level.high"),
        "xhigh" | "extra-high" | "extra_high" => Some("gui.chat.thinking.level.xhigh"),
        "max" => Some("gui.chat.thinking.level.max"),
        "ultra" => Some("gui.chat.thinking.level.ultra"),
        _ => None,
    }
}

/// 思考档位阶梯进度 `(已填充级数, 非关闭档位总数)`（z.K.123；上游 `chat-thought-level-control`）。
///
/// 仅关闭类 `value` 视为零强度；非关闭档位按其在声明顺序中的非关闭序列位置递增，
/// 关闭项不占位也不扣减后方档位。未选（自动）、失效值或关闭类选择保持零进度并保留
/// 总数占位；`total` 为 0 表示声明里只有关闭类档位。
#[must_use]
pub fn thought_level_ladder(value: Option<&str>, levels: &[ThoughtLevel]) -> (usize, usize) {
    let total = levels
        .iter()
        .filter(|level| !thought_level_is_off(&level.value))
        .count();
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return (0, total);
    };
    if thought_level_is_off(value) {
        return (0, total);
    }
    let normalized = value.to_ascii_lowercase();
    let position = levels
        .iter()
        .filter(|level| !thought_level_is_off(&level.value))
        .position(|level| level.value.trim().to_ascii_lowercase() == normalized);
    match position {
        Some(index) => (index + 1, total),
        None => (0, total),
    }
}

/// 思考档位循环切换（`Ctrl+T`，z.K.123）：按声明顺序切到下一个档位，末项回绕到首项。
///
/// `value` 为空（自动）或不在声明列表中时切到首个声明档位；单档时保持该档位不变
/// （只读）。只返回声明中的原始 `value`；声明为空时返回 `None`。
#[must_use]
pub fn thought_level_next(value: Option<&str>, levels: &[ThoughtLevel]) -> Option<String> {
    if levels.is_empty() {
        return None;
    }
    let normalized = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);
    let current = normalized.and_then(|needle| {
        levels
            .iter()
            .position(|level| level.value.trim().to_ascii_lowercase() == needle)
    });
    let next = current.map_or(0, |index| (index + 1) % levels.len());
    levels.get(next).map(|level| level.value.clone())
}
