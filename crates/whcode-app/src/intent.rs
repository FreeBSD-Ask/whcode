//! # 输入意图解析（4.2.0 `input intent` 的 WHCode 对齐口径；z.A.001／FR-810）
//!
//! 一次“发送”不是只有文本一种形态：4.2.0 在准入前先解析输入的可见命令，把提交意图
//! 分为普通文本、Goal 命令、压缩、恢复 Goal 与选区副会话；编辑替换走同一解析后再执行。
//! 本模块是**纯解析**（无 SQL、无 IO、无状态）的单一事实源：
//!
//! - [`resolve_submission_kind`]：普通发送的意图（`/side`、`/btw` 也在此识别）；
//! - [`resolve_replacement_kind`]：编辑替换的意图（旧客户端缺省替换类型时兼容
//!   bare Goal objective，与上游 4.2.0 一致）。
//!
//! 执行分派属于前端／命令门面（Goal 走命令面、压缩走压缩入口）；本模块只回答“这是什么”。

use whcode_domain::WhError;

/// 可见 slash 命令的解析结果（4.2.0 `parseV4VisibleSlashCommand` 的 WHCode 子集）。
///
/// 只解析纯文本；带附件或上下文附件时上游不解析，调用方应直接按普通文本处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibleSlashCommand {
    /// `/compact` 或 `/compress`。
    Compact,
    /// `/goal <目标>`、`/target <目标>` 或 `/goal replace <目标>`。
    SendGoalCommand {
        /// 目标正文（已去掉 `replace` 前缀与首尾空白）。
        objective: String,
    },
    /// `/goal resume`。
    ResumeGoal,
    /// `/goal` 或 `/target` 无参数，或 `replace` 后为空。
    EmptyGoal,
    /// `/goal pause|clear|show`：上游不支持的 Goal 动作。
    UnsupportedGoal {
        /// 动作名。
        action: String,
    },
    /// `/side <选区>` 或 `/btw <选区>`：选区副会话。
    SideSession {
        /// 选区／副会话提示正文。
        objective: String,
    },
}

/// 解析纯文本输入中的可见 slash 命令；非命令或未知命令返回 `None`。
#[must_use]
pub fn parse_visible_slash_command(text: &str) -> Option<VisibleSlashCommand> {
    let rest = text.trim().strip_prefix('/')?;
    let (command, args) = match rest.split_once(char::is_whitespace) {
        Some((command, args)) => (command.to_ascii_lowercase(), args.trim()),
        None => (rest.to_ascii_lowercase(), ""),
    };
    match command.as_str() {
        "compact" | "compress" => Some(VisibleSlashCommand::Compact),
        "side" | "btw" => Some(VisibleSlashCommand::SideSession {
            objective: args.to_string(),
        }),
        "goal" | "target" => {
            if args.is_empty() {
                return Some(VisibleSlashCommand::EmptyGoal);
            }
            let action = args
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            match action.as_str() {
                "resume" => Some(VisibleSlashCommand::ResumeGoal),
                "pause" | "clear" | "show" => Some(VisibleSlashCommand::UnsupportedGoal { action }),
                "replace" => {
                    let offset = args.find(char::is_whitespace).unwrap_or(args.len());
                    let objective = args[offset..].trim();
                    if objective.is_empty() {
                        Some(VisibleSlashCommand::EmptyGoal)
                    } else {
                        Some(VisibleSlashCommand::SendGoalCommand {
                            objective: objective.to_string(),
                        })
                    }
                }
                _ => Some(VisibleSlashCommand::SendGoalCommand {
                    objective: args.to_string(),
                }),
            }
        }
        _ => None,
    }
}

/// 被编辑消息的原始输入类型（上游 `originalKind` 只有两种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginalInputKind {
    /// 普通文本。
    SendText,
    /// Goal 命令（含 bare objective）。
    SendGoalCommand,
}

impl OriginalInputKind {
    /// 稳定字符串（与 4.2.0 协议同名；用于事件载荷与 HTTP 字段）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SendText => "sendText",
            Self::SendGoalCommand => "sendGoalCommand",
        }
    }

    /// 从稳定字符串解析（0 信任：未知值返回 `None`，调用方按缺席处理）。
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "sendText" => Some(Self::SendText),
            "sendGoalCommand" => Some(Self::SendGoalCommand),
            _ => None,
        }
    }
}

/// 提交／替换的输入类型（4.2.0 `ReplacementInputKind` 的对齐子集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplacementInputKind {
    /// 普通文本。
    SendText,
    /// Goal 命令。
    SendGoalCommand,
    /// 压缩摘要。
    Compact,
    /// 恢复 Goal。
    ResumeGoal,
    /// 选区副会话（`/side`、`/btw`）。
    CreateSelectionSideSession,
}

impl ReplacementInputKind {
    /// 稳定字符串（与 4.2.0 协议同名；用于事件载荷与 HTTP 字段）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SendText => "sendText",
            Self::SendGoalCommand => "sendGoalCommand",
            Self::Compact => "compact",
            Self::ResumeGoal => "resumeGoal",
            Self::CreateSelectionSideSession => "createSelectionSideSession",
        }
    }

    /// 从稳定字符串解析（0 信任：未知值返回 `None`，调用方按缺席处理）。
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "sendText" => Some(Self::SendText),
            "sendGoalCommand" => Some(Self::SendGoalCommand),
            "compact" => Some(Self::Compact),
            "resumeGoal" => Some(Self::ResumeGoal),
            "createSelectionSideSession" => Some(Self::CreateSelectionSideSession),
            _ => None,
        }
    }
}

/// 由原消息正文判定原始输入类型。
#[must_use]
pub fn original_input_kind(text: &str) -> OriginalInputKind {
    match parse_visible_slash_command(text) {
        Some(VisibleSlashCommand::SendGoalCommand { .. }) => OriginalInputKind::SendGoalCommand,
        _ => OriginalInputKind::SendText,
    }
}

/// 解析普通发送（非编辑替换）的提交意图。
///
/// 空 Goal 与上游不支持的 Goal 动作不是可执行提交：显式拒绝（不把命令文本当提示词
/// 发给模型，也不伪造已执行）。
///
/// # Errors
///
/// 输入是空 Goal、空副会话或上游不支持的 Goal 动作时返回 `invalid_state`。
pub fn resolve_submission_kind(text: &str) -> Result<ReplacementInputKind, WhError> {
    match parse_visible_slash_command(text) {
        None => Ok(ReplacementInputKind::SendText),
        Some(VisibleSlashCommand::Compact) => Ok(ReplacementInputKind::Compact),
        Some(VisibleSlashCommand::ResumeGoal) => Ok(ReplacementInputKind::ResumeGoal),
        Some(VisibleSlashCommand::SendGoalCommand { .. }) => {
            Ok(ReplacementInputKind::SendGoalCommand)
        }
        Some(VisibleSlashCommand::SideSession { objective }) => {
            if objective.trim().is_empty() {
                return Err(WhError::invalid_state(
                    "副会话需要选区或提示正文（/side <内容>、/btw <内容>）",
                ));
            }
            Ok(ReplacementInputKind::CreateSelectionSideSession)
        }
        Some(VisibleSlashCommand::EmptyGoal) => Err(WhError::invalid_state(
            "Goal 需要目标正文（/goal <目标>、/goal replace <目标>、/goal resume）",
        )),
        Some(VisibleSlashCommand::UnsupportedGoal { action }) => {
            Err(WhError::invalid_state(format!(
                "Goal 动作暂不支持：{action}（可用：/goal <目标>、/goal replace <目标>、/goal resume）"
            )))
        }
    }
}

/// 解析编辑后新输入的最终类型（4.2.0 `resolveReplacementSubmission` 的对齐子集）。
///
/// 未显式给出替换类型时：`/compact` 优先；原消息是 Goal 命令则保持 Goal（bare objective
/// 兼容）；否则为普通文本。显式给出时按新文本重新解析；只有显式要求副会话时才识别
/// `/side`／`/btw`。
#[must_use]
pub fn resolve_replacement_kind(
    text: &str,
    explicit: Option<ReplacementInputKind>,
    original: OriginalInputKind,
) -> ReplacementInputKind {
    if explicit.is_none() {
        return match parse_visible_slash_command(text) {
            Some(VisibleSlashCommand::Compact) => ReplacementInputKind::Compact,
            _ if original == OriginalInputKind::SendGoalCommand => {
                ReplacementInputKind::SendGoalCommand
            }
            _ => ReplacementInputKind::SendText,
        };
    }
    if explicit == Some(ReplacementInputKind::CreateSelectionSideSession) {
        let command = text
            .trim()
            .strip_prefix('/')
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or("")
            .to_ascii_lowercase();
        if command == "side" || command == "btw" {
            return ReplacementInputKind::CreateSelectionSideSession;
        }
    }
    match parse_visible_slash_command(text) {
        Some(VisibleSlashCommand::Compact) => ReplacementInputKind::Compact,
        Some(VisibleSlashCommand::SendGoalCommand { .. }) => ReplacementInputKind::SendGoalCommand,
        Some(VisibleSlashCommand::ResumeGoal) => ReplacementInputKind::ResumeGoal,
        Some(VisibleSlashCommand::SideSession { .. }) => {
            ReplacementInputKind::CreateSelectionSideSession
        }
        _ => ReplacementInputKind::SendText,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::ErrorCode;

    /// 可见 slash 命令按 4.2.0 语义解析；未知命令与普通文本不认。
    #[test]
    fn visible_slash_command_parses_goal_family_and_side() {
        assert_eq!(
            parse_visible_slash_command("/compact"),
            Some(VisibleSlashCommand::Compact)
        );
        assert_eq!(
            parse_visible_slash_command("/compress"),
            Some(VisibleSlashCommand::Compact)
        );
        assert_eq!(
            parse_visible_slash_command("/goal resume"),
            Some(VisibleSlashCommand::ResumeGoal)
        );
        assert_eq!(
            parse_visible_slash_command("/goal replace 新目标"),
            Some(VisibleSlashCommand::SendGoalCommand {
                objective: "新目标".to_string()
            })
        );
        assert_eq!(
            parse_visible_slash_command("/target 做 X"),
            Some(VisibleSlashCommand::SendGoalCommand {
                objective: "做 X".to_string()
            })
        );
        assert_eq!(
            parse_visible_slash_command("/goal"),
            Some(VisibleSlashCommand::EmptyGoal)
        );
        assert_eq!(
            parse_visible_slash_command("/side 看看这段"),
            Some(VisibleSlashCommand::SideSession {
                objective: "看看这段".to_string()
            })
        );
        assert_eq!(
            parse_visible_slash_command("/btw 顺便问"),
            Some(VisibleSlashCommand::SideSession {
                objective: "顺便问".to_string()
            })
        );
        assert_eq!(parse_visible_slash_command("普通文本"), None);
        assert_eq!(parse_visible_slash_command("/unknown"), None);
    }

    /// 普通发送的意图：文本、Goal、压缩、恢复 Goal、副会话；空 Goal／空副会话显式拒绝。
    #[test]
    fn submission_kind_resolution_is_explicit() {
        assert_eq!(
            resolve_submission_kind("继续"),
            Ok(ReplacementInputKind::SendText)
        );
        assert_eq!(
            resolve_submission_kind("/goal 做 X"),
            Ok(ReplacementInputKind::SendGoalCommand)
        );
        assert_eq!(
            resolve_submission_kind("/compact"),
            Ok(ReplacementInputKind::Compact)
        );
        assert_eq!(
            resolve_submission_kind("/goal resume"),
            Ok(ReplacementInputKind::ResumeGoal)
        );
        assert_eq!(
            resolve_submission_kind("/side 看看"),
            Ok(ReplacementInputKind::CreateSelectionSideSession)
        );
        for text in ["/goal", "/goal   ", "/side", "/btw   "] {
            let err = resolve_submission_kind(text).expect_err("空命令必须拒绝");
            assert_eq!(err.code, ErrorCode::InvalidState);
        }
        let err = resolve_submission_kind("/goal show").expect_err("不支持的动作必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    /// 未显式给替换类型时：compact 优先，Goal 保持 Goal，其他为普通文本。
    #[test]
    fn replacement_kind_resolution_matches_42_semantics() {
        assert_eq!(
            resolve_replacement_kind("继续", None, OriginalInputKind::SendGoalCommand),
            ReplacementInputKind::SendGoalCommand,
            "Goal 的 bare objective 保持 Goal"
        );
        assert_eq!(
            resolve_replacement_kind("继续", None, OriginalInputKind::SendText),
            ReplacementInputKind::SendText
        );
        assert_eq!(
            resolve_replacement_kind("/compact", None, OriginalInputKind::SendText),
            ReplacementInputKind::Compact
        );
        assert_eq!(
            resolve_replacement_kind(
                "/side 看看",
                Some(ReplacementInputKind::CreateSelectionSideSession),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::CreateSelectionSideSession
        );
        assert_eq!(
            resolve_replacement_kind(
                "普通文本",
                Some(ReplacementInputKind::CreateSelectionSideSession),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::SendText,
            "显式副会话但文本不是 side／btw 时退回普通文本"
        );
        assert_eq!(
            resolve_replacement_kind(
                "/goal 做 Y",
                Some(ReplacementInputKind::SendText),
                OriginalInputKind::SendText
            ),
            ReplacementInputKind::SendGoalCommand,
            "显式类型不阻止新文本本身是 Goal 命令"
        );
    }

    /// 协议字符串往返：五种替换类型与两种原始类型全部可逆，未知值按缺席。
    #[test]
    fn kind_strings_round_trip_and_reject_unknown() {
        for kind in [
            ReplacementInputKind::SendText,
            ReplacementInputKind::SendGoalCommand,
            ReplacementInputKind::Compact,
            ReplacementInputKind::ResumeGoal,
            ReplacementInputKind::CreateSelectionSideSession,
        ] {
            assert_eq!(ReplacementInputKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ReplacementInputKind::parse("bogus"), None);
        for kind in [
            OriginalInputKind::SendText,
            OriginalInputKind::SendGoalCommand,
        ] {
            assert_eq!(OriginalInputKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(OriginalInputKind::parse("bogus"), None);
    }
}
