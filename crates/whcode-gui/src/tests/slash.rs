//! 斜杠命令候选测试（z.M.083／FR-815：共享目录与 `/` 候选过滤）。

use super::*;

/// z.M.083／FR-815：`/` 查询只在输入以 `/` 开头且未进参数时成立。
#[test]
fn slash_query_requires_command_prefix() {
    assert_eq!(slash_query("/"), Some(""));
    assert_eq!(slash_query("/go"), Some("go"));
    assert_eq!(slash_query("  /new"), Some("new"));
    assert_eq!(slash_query("/goal status"), None, "进入参数后不接管");
    assert_eq!(slash_query("hello /go"), None);
    assert_eq!(slash_query("$sk"), None);
    assert_eq!(slash_query(""), None);
}

/// z.M.083／FR-815：命令按模糊评分过滤、目录全量有界；技能与 `$` 面板同源并带描述；
/// 选择命令补 `/name `、选择技能补 `$name `（等价 mention，不发模型）。
#[test]
fn slash_catalog_filters_commands_and_skills() {
    struct SlashSource;
    impl ViewSource for SlashSource {
        fn snapshot(&self, view: ViewId, _session: Option<&str>) -> ViewSnapshot {
            ViewSnapshot::empty(view)
        }
        fn panels(&self, _session: Option<&str>) -> whcode_app::view_source::PanelsSnapshot {
            let mut panels = whcode_app::view_source::PanelsSnapshot::default();
            for (name, description) in [("code-review", "评审变更"), ("alpha", "整理代码")]
            {
                panels.skills.push(whcode_app::panels::SkillRow {
                    name: name.to_string(),
                    description: description.to_string(),
                    path: format!(".whcode/skills/{name}/SKILL.md"),
                    issues: Vec::new(),
                });
            }
            panels
        }
    }
    let mut state = State::new(
        Rc::new(SlashSource),
        I18n::default(),
        GuiTheme::EinkDay,
        None,
        None,
    );

    assert_eq!(
        slash_command_matches("").len(),
        whcode_app::slash::SLASH_COMMANDS.len(),
        "空查询展示全量有界目录（共享目录 whcode_app::slash 单一事实源）"
    );
    assert_eq!(
        slash_command_matches("go")
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        ["goal"]
    );
    assert!(slash_command_matches("zzz").is_empty());

    let skills = slash_skill_matches(&state, "code");
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].0, "code-review");
    assert_eq!(skills[0].1, "评审变更", "复用技能面板描述");
    assert_eq!(slash_skill_matches(&state, "").len(), 2);

    state.subagent_rows = Some(vec![
        SubagentModelRow {
            agent: "general-purpose".to_string(),
            state: SubagentModelState::Default,
        },
        SubagentModelRow {
            agent: "Explore".to_string(),
            state: SubagentModelState::InheritParent,
        },
    ]);
    assert_eq!(slash_subagent_matches(&state, "ex"), ["Explore"]);
    assert_eq!(slash_subagent_matches(&state, "").len(), 2);

    state.chat_input = "/go".to_string();
    let _task = update(&mut state, Message::SlashPick("goal".to_string()));
    assert_eq!(state.chat_input, "/goal ", "选择命令补全待执行");
    state.chat_input = "/code".to_string();
    let _task = update(
        &mut state,
        Message::SlashSkillPick("code-review".to_string()),
    );
    assert_eq!(state.chat_input, "$code-review ", "技能走 mention 语义");
    assert!(state.llm.is_none(), "候选选择不依赖模型");
    assert!(state.chat_last.is_none());
    discard(view(&state));
}
