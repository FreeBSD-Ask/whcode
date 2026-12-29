//! # Slash 命令目录（z.M.083／FR-815）
//!
//! `/` 候选面板的命令单一事实源：GUI、TUI、Web 与 CUI 共用同一份目录、查询与
//! 补全规则（纯函数，无 IO、无状态、无容量累积）。各前端的展示形态不同
//! （GUI 面板、TUI 候选行、Web 下拉、CUI `slash list`），但“有哪些命令、怎么过滤、
//! 选中后补成什么”只有这一处定义。
//!
//! 口径（与上游 `docs/ui/slash-command-skill-suggestions.md` 一致）：
//! - 输入以 `/` 开头且尚未进入参数（首个空白前）时 [`query`] 返回命令前缀，
//!   出现空白即不再接管；
//! - 命令按前缀过滤（大小写不敏感），目录静态有界（[`SLASH_COMMANDS`]）；
//! - 技能候选与 `$` 面板同源（名称＋描述），前缀过滤、最多 [`SLASH_MENTION_LIMIT`] 项；
//! - 子代理候选为内置代理名只读展示，前缀过滤、同样有界，不发明 mention 协议；
//! - 选命令补 `/name `，选技能补 `$name `（与 `$` 面板等价 mention 语义）。

/// 一条本地斜杠命令：稳定名与 16 套语言目录的描述键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    /// 命令名（不带前导 `/`）。
    pub name: &'static str,
    /// 本地化描述键（`whcode-domain` i18n 目录）。
    pub description_key: &'static str,
}

/// 本地斜杠命令目录（顺序即展示顺序；13 条有界）。
///
/// 与 GUI composer 的 `/` 面板、TUI 候选行、Web 下拉与 CUI `slash list` 同源；
/// 增删命令只改本表（并同步 16 套语言目录的描述键）。
pub const SLASH_COMMANDS: [SlashCommand; 13] = [
    SlashCommand {
        name: "new",
        description_key: "gui.slash.desc.new",
    },
    SlashCommand {
        name: "rename",
        description_key: "gui.slash.desc.rename",
    },
    SlashCommand {
        name: "archive",
        description_key: "gui.slash.desc.archive",
    },
    SlashCommand {
        name: "unarchive",
        description_key: "gui.slash.desc.unarchive",
    },
    SlashCommand {
        name: "delete",
        description_key: "gui.slash.desc.delete",
    },
    SlashCommand {
        name: "models",
        description_key: "gui.slash.desc.models",
    },
    SlashCommand {
        name: "skill",
        description_key: "gui.slash.desc.skill",
    },
    SlashCommand {
        name: "theme",
        description_key: "gui.slash.desc.theme",
    },
    SlashCommand {
        name: "compact",
        description_key: "gui.slash.desc.compact",
    },
    SlashCommand {
        name: "side",
        description_key: "gui.slash.desc.side",
    },
    // 上游 `conversation-selection-side-chat`：`/btw` 是 `/side` 的等价别名，面板中独立展示。
    SlashCommand {
        name: "btw",
        description_key: "gui.slash.desc.btw",
    },
    SlashCommand {
        name: "goal",
        description_key: "gui.slash.desc.goal",
    },
    SlashCommand {
        name: "help",
        description_key: "gui.slash.desc.help",
    },
];

/// 技能与子代理候选的上限（与 `$` 面板同界）。
pub const SLASH_MENTION_LIMIT: usize = 8;

/// `/` 查询：输入以 `/` 开头且尚未进入参数（首个空白前）时返回命令前缀；
/// 出现空白后不再接管（用户已在填参数，面板关闭）。
#[must_use]
pub fn query(input: &str) -> Option<&str> {
    let rest = input.trim_start().strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// 上游 `promptInputTriggers.ts` 的模糊匹配评分（分值越小越优）：前缀命中 = 长度差；
/// 子串命中 = 100 + 起始下标；子序列命中 = 200 + 间隔总和 + 长度差；不匹配返回 `None`。
/// 大小写不敏感（去首尾空白）。
#[must_use]
pub fn fuzzy_score(text: &str, query: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let query = query.trim().to_lowercase();
    let text_chars: Vec<char> = text.chars().collect();
    let query_chars: Vec<char> = query.chars().collect();
    if text_chars.is_empty() {
        return None;
    }
    if query_chars.is_empty() {
        return Some(0);
    }
    if text.starts_with(&query) {
        return Some((text_chars.len() - query_chars.len()) as u32);
    }
    if let Some(byte_index) = text.find(&query) {
        return Some(100 + text[..byte_index].chars().count() as u32);
    }
    let mut score = 200u32;
    let mut search_start = 0usize;
    for target in &query_chars {
        let offset = text_chars
            .get(search_start..)?
            .iter()
            .position(|character| character == target)?;
        let found = search_start + offset;
        score += (found - search_start) as u32;
        search_start = found + 1;
    }
    Some(score + (text_chars.len() - query_chars.len()) as u32)
}

/// 建议评分：名称按价值分计，描述命中 +250 参与取小（与上游一致）。
fn score_with_description(name: &str, description: Option<&str>, query: &str) -> Option<u32> {
    let name_score = fuzzy_score(name, query);
    let description_score = description
        .and_then(|description| fuzzy_score(description, query))
        .map(|score| score.saturating_add(250));
    match (name_score, description_score) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(score), None) | (None, Some(score)) => Some(score),
        (None, None) => None,
    }
}

/// 按模糊评分过滤斜杠命令（大小写不敏感；目录静态有界 13 条，全量展示不截断）。
/// 排序：评分升序 → 目录顺序 → 名称。
#[must_use]
pub fn command_matches(query: &str) -> Vec<&'static SlashCommand> {
    let mut scored: Vec<(u32, usize, &'static SlashCommand)> = SLASH_COMMANDS
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            fuzzy_score(command.name, query).map(|score| (score, index, command))
        })
        .collect();
    scored.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then(left.1.cmp(&right.1))
            .then(left.2.name.cmp(right.2.name))
    });
    scored.into_iter().map(|(_, _, command)| command).collect()
}

/// 选中命令后的输入：`/name `（保留尾随空格，便于继续填参数）。
#[must_use]
pub fn complete_command(name: &str) -> String {
    format!("/{name} ")
}

/// 选中技能后的输入：`$name `（与 `$` 面板等价的 mention 语义，不新增 `/skill` 协议）。
#[must_use]
pub fn complete_skill(name: &str) -> String {
    format!("${name} ")
}

/// 技能候选：与 `$` 面板同源（名称＋描述），模糊评分排序（同分保持原顺序）、
/// 最多 [`SLASH_MENTION_LIMIT`] 项；空 query 列前若干项。
#[must_use]
pub fn skill_matches(skills: &[(String, String)], query: &str) -> Vec<(String, String)> {
    let mut scored: Vec<(u32, usize, &(String, String))> = skills
        .iter()
        .enumerate()
        .filter_map(|(index, skill)| {
            score_with_description(&skill.0, Some(&skill.1), query)
                .map(|score| (score, index, skill))
        })
        .collect();
    scored.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then(left.1.cmp(&right.1))
            .then(left.2.0.cmp(&right.2.0))
    });
    scored
        .into_iter()
        .take(SLASH_MENTION_LIMIT)
        .map(|(_, _, skill)| skill.clone())
        .collect()
}

/// 子代理候选：内置代理名只读展示，模糊评分排序（同分保持原顺序）、
/// 最多 [`SLASH_MENTION_LIMIT`] 项；空 query 列前若干项。
#[must_use]
pub fn subagent_matches(agents: &[String], query: &str) -> Vec<String> {
    let mut scored: Vec<(u32, usize, &String)> = agents
        .iter()
        .enumerate()
        .filter_map(|(index, name)| fuzzy_score(name, query).map(|score| (score, index, name)))
        .collect();
    scored.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then(left.1.cmp(&right.1))
            .then(left.2.cmp(right.2))
    });
    scored
        .into_iter()
        .take(SLASH_MENTION_LIMIT)
        .map(|(_, _, name)| name.clone())
        .collect()
}

/// `$` 技能 mention 查询（上游 `chat-input-yen-skill-alias`）：取输入末尾空白分隔 token；
/// 以 `$`、`¥` 或全角 `￥` 开头时返回其后的前缀（别名只影响触发识别，不改写手输字符）。
#[must_use]
pub fn skill_mention_query(input: &str) -> Option<&str> {
    let token = input.split_whitespace().last()?;
    let first = token.chars().next()?;
    matches!(first, '$' | '¥' | '￥').then(|| &token[first.len_utf8()..])
}

/// 把输入末尾的 `$query`（或其别名 `¥query`／`￥query`）替换为 `$name `；
/// 末尾没有 mention 时追加（不误改历史 `$`）。别名只影响触发，落盘仍为 `$skill`。
pub fn apply_skill_mention(input: &mut String, name: &str) {
    let mention = format!("${name}");
    if let Some(pos) = input.rfind(['$', '¥', '￥']) {
        let marker_len = input[pos..].chars().next().map_or(1, char::len_utf8);
        let tail = &input[pos + marker_len..];
        if !tail.contains(char::is_whitespace) {
            input.truncate(pos);
            input.push_str(&mention);
            input.push(' ');
            return;
        }
    }
    if !input.is_empty() && !input.ends_with(' ') {
        input.push(' ');
    }
    input.push_str(&mention);
    input.push(' ');
}

#[cfg(test)]
mod tests {
    use super::{
        SLASH_COMMANDS, SLASH_MENTION_LIMIT, apply_skill_mention, command_matches,
        complete_command, complete_skill, fuzzy_score, query, skill_matches, skill_mention_query,
        subagent_matches,
    };

    #[test]
    fn catalogue_is_bounded_unique_and_described() {
        assert_eq!(SLASH_COMMANDS.len(), 13);
        assert!(
            SLASH_COMMANDS.iter().any(|command| command.name == "btw"),
            "`/btw` 作为 `/side` 等价别名独立入目录（上游 conversation-selection-side-chat）"
        );
        let mut names: Vec<&str> = SLASH_COMMANDS.iter().map(|cmd| cmd.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SLASH_COMMANDS.len(), "命令名必须唯一");
        for command in &SLASH_COMMANDS {
            assert!(!command.name.is_empty());
            assert!(
                command.description_key.starts_with("gui.slash.desc."),
                "描述键须落在 gui.slash.desc.* 命名空间"
            );
        }
    }

    #[test]
    fn query_requires_leading_slash_and_stops_at_whitespace() {
        assert_eq!(query("/"), Some(""));
        assert_eq!(query("/co"), Some("co"));
        assert_eq!(query("  /compact"), Some("compact"));
        assert_eq!(query("/compact now"), None, "进入参数后不再接管");
        assert_eq!(query("/compact "), None);
        assert_eq!(query("compact"), None);
        assert_eq!(query(""), None);
    }

    #[test]
    fn command_matches_use_fuzzy_scoring_and_case_insensitive() {
        let all = command_matches("");
        assert_eq!(all.len(), SLASH_COMMANDS.len(), "空 query 全量");
        let matched: Vec<&str> = command_matches("C").iter().map(|cmd| cmd.name).collect();
        assert_eq!(matched, vec!["compact", "archive", "unarchive"]);
        // 前缀命中优先，子序列命中排后（上游 promptInputTriggers 评分）。
        let side: Vec<&str> = command_matches("si").iter().map(|cmd| cmd.name).collect();
        assert_eq!(side, vec!["side", "skill"]);
        let re: Vec<&str> = command_matches("re").iter().map(|cmd| cmd.name).collect();
        assert_eq!(re, vec!["rename", "archive", "unarchive"]);
        assert!(command_matches("zzz").is_empty());
    }

    #[test]
    fn fuzzy_score_ranks_prefix_substring_and_subsequence() {
        assert_eq!(fuzzy_score("compact", ""), Some(0), "空 query 命中");
        assert_eq!(fuzzy_score("compact", "co"), Some(5), "前缀 = 长度差");
        assert_eq!(
            fuzzy_score("compact", "mpa"),
            Some(102),
            "子串 = 100 + 下标"
        );
        assert_eq!(
            fuzzy_score("compact", "cct"),
            Some(208),
            "子序列 = 200 + 间隔 + 长度差"
        );
        assert_eq!(fuzzy_score("compact", "zzz"), None);
        assert_eq!(fuzzy_score("", "co"), None);
        assert_eq!(fuzzy_score("Compact", "CO"), Some(5), "大小写不敏感");
    }

    #[test]
    fn complete_command_and_skill_insert_trailing_space() {
        assert_eq!(complete_command("compact"), "/compact ");
        assert_eq!(complete_command("goal"), "/goal ");
        assert_eq!(complete_skill("code-review"), "$code-review ");
    }

    #[test]
    fn skill_and_subagent_matches_are_prefix_filtered_and_bounded() {
        let skills: Vec<(String, String)> = (0..20)
            .map(|index| (format!("skill-{index:02}"), format!("描述 {index}")))
            .collect();
        let all = skill_matches(&skills, "");
        assert_eq!(all.len(), SLASH_MENTION_LIMIT, "候选有界");
        let matched = skill_matches(&skills, "SKILL-05");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].0, "skill-05");
        let prefix = skill_matches(&skills, "skill-1");
        assert_eq!(prefix.len(), SLASH_MENTION_LIMIT, "前缀命中超过上限时截断");
        assert!(prefix.iter().all(|(name, _)| name.starts_with("skill-1")));
        let described = skill_matches(&skills, "描述 19");
        assert_eq!(described.len(), 1, "描述命中参与评分（+250）");
        assert_eq!(described[0].0, "skill-19");

        let agents: Vec<String> = (0..12).map(|index| format!("Agent{index}")).collect();
        let all_agents = subagent_matches(&agents, "");
        assert_eq!(all_agents.len(), SLASH_MENTION_LIMIT);
        let matched_agents = subagent_matches(&agents, "agent3");
        assert_eq!(matched_agents, vec!["Agent3".to_string()]);
    }

    #[test]
    fn apply_skill_mention_replaces_trailing_query_or_appends() {
        let mut input = "看看 $co".to_string();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "看看 $code-review ");
        let mut input = "前文 ".to_string();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "前文 $code-review ");
        let mut input = String::new();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "$code-review ");
        // 输入里没有 `$` token 时只追加，不改写既有文本（`/` 面板的选择走 `complete_skill`）。
        let mut input = "/ski".to_string();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "/ski $code-review ");
    }

    /// 上游 `chat-input-yen-skill-alias`：`¥`／`￥` 是 `$` 的触发别名（不改写手输字符），
    /// 选择候选后末尾 token 统一替换为 `$name `。
    #[test]
    fn yen_and_fullwidth_yen_trigger_skill_mention_without_rewriting_input() {
        assert_eq!(skill_mention_query("$code"), Some("code"));
        assert_eq!(skill_mention_query("¥code"), Some("code"));
        assert_eq!(skill_mention_query("￥code"), Some("code"));
        assert_eq!(skill_mention_query("帮我 ¥"), Some(""));
        assert_eq!(skill_mention_query("普通提示"), None);
        assert_eq!(skill_mention_query(""), None);

        let mut input = "看看 ¥co".to_string();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "看看 $code-review ");
        let mut input = "￥code".to_string();
        apply_skill_mention(&mut input, "code-review");
        assert_eq!(input, "$code-review ");
        // 已完成的 mention 不被历史 `$` 误改：末尾没有未完成的别名 token 时只追加。
        let mut input = "$code-review 再问 ¥".to_string();
        apply_skill_mention(&mut input, "other");
        assert_eq!(input, "$code-review 再问 $other ");
    }
}
