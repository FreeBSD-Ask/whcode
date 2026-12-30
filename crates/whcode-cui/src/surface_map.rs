//! # CUI 命令 → SurfaceId 清单（Task 170.1；FR-619—FR-621、ADR-032）
//!
//! 对 [`crate::cli::Command`] 全变体的**穷尽映射**（无通配臂）：新增命令变体若未映射
//! 即编译失败，保证“先登记后接线”（FR-619 判据）。映射目标是
//! [`whcode_app::surface::SURFACES`] 的稳定 `SurfaceId`；仅某些前端适用或被正当
//! 排除的面（如 `webhook.*`、`sdk.serve`）照常映射，状态由登记表裁量。
//! 若出现被某前端排除的面，仍由 `not_supported`（退出码 55）统一承载语义。
//!
//! 说明：顶层 `status` 与 `spec status` 同为 FR-314 状态快照面（同一应用服务
//! `build_snapshot`），故都映射 `spec.status`。

use crate::cli::{
    AutomationCommand, Command, ContextCommand, DbCommand, EventsCommand, FontCommand, HookCommand,
    LlmCommand, McpCommand, RemoteCommand, RulesCommand, SessionCommand, SlashCommand,
    SubagentCommand, TaskCommand, TrustCommand, WebhookCommand,
};
/// 把 CUI 命令映射到登记表 `SurfaceId`（穷尽匹配，无通配臂）。
#[must_use]
pub fn surface_of(command: &Command) -> &'static str {
    match command {
        Command::Session { command } => match command {
            SessionCommand::New { .. } => "session.new",
            SessionCommand::List { .. } => "session.list",
            SessionCommand::Search { .. } => "session.search",
            SessionCommand::Show { .. } => "session.show",
            SessionCommand::Switch { .. } => "session.switch",
            SessionCommand::Cwd { .. } => "session.cwd",
            SessionCommand::Share { .. } => "session.share",
            SessionCommand::ShareRevoke { .. } => "session.share",
            SessionCommand::Worktrees => "worktree.list",
            SessionCommand::WorktreeAdd { .. } => "worktree.add",
            SessionCommand::WorktreeRemove { .. } => "worktree.remove",
            // 工作区 Git 写面（T465／FR-835）：暂存可逆、提交需 --yes 确认。
            SessionCommand::GitStage { .. } => "workspace.git.stage",
            SessionCommand::GitCommit { .. } => "workspace.git.commit",
            SessionCommand::Fork { .. } => "session.fork",
            SessionCommand::Plan { .. } => "session.plan",
            SessionCommand::PermissionMode { .. } => "session.permission_mode",
            SessionCommand::Goal { .. } => "session.goal",
            SessionCommand::Rewind { .. } => "session.rewind",
            // 差异视图命令面（z.B.009／FR-817）：CUI 折叠 unified diff，与 TUI／GUI／Web
            // 的 `view.diff` 同口径（`converge_differences` + `diff_fold`）。
            SessionCommand::Diff { .. } => "session.diff",
            // 编辑入口（T464／FR-834）：只给回退计划，权限与面同 session.rewind。
            SessionCommand::Edit { .. } => "session.rewind",
            SessionCommand::Restore { .. } => "session.restore",
            SessionCommand::Rename { .. } => "session.rename",
            SessionCommand::Archive { .. } => "session.archive",
            SessionCommand::Delete { .. } => "session.delete",
        },
        // llm run／cancel（T167）：CUI 经 `whcode_app::llm` 真实执行（cui_dispatch）。
        // mcp trust／untrust／status（2026-11-28，CWE-829）：本机信任清单，四端仅 CUI 提供。
        Command::Mcp { command } => match command {
            McpCommand::Trust { .. } => "mcp.trust",
            McpCommand::Untrust { .. } => "mcp.untrust",
            McpCommand::Status { .. } => "mcp.status",
            McpCommand::AuthLogin { .. } => "mcp.auth.login",
            McpCommand::AuthStatus { .. } => "mcp.auth.status",
            McpCommand::AuthClear { .. } => "mcp.auth.clear",
        },
        // trust grant／revoke／status（ADR-125）：工作区配置信任清单，四端仅 CUI 提供。
        Command::Trust { command } => match command {
            TrustCommand::Grant { .. } => "trust.grant",
            TrustCommand::Revoke { .. } => "trust.revoke",
            TrustCommand::Status { .. } => "trust.status",
        },
        // hook list／trust／revoke（T449／FR-820／ADR-114 修订）：本机信任清单，
        // 四端仅 CUI 提供。
        Command::Hook { command } => match command {
            HookCommand::List { .. } => "hook.list",
            HookCommand::Trust { .. } => "hook.trust",
            HookCommand::Revoke { .. } => "hook.revoke",
            HookCommand::Run { .. } => "hook.run",
        },
        // automation list（T450／FR-821）：定时任务只读视图，四端仅 CUI 提供。
        Command::Automation { command } => match command {
            AutomationCommand::List { .. } => "automation.list",
        },
        // subagent models（T470／FR-840）：用户级子代理模型覆盖，四端仅 CUI 提供。
        Command::Subagent { command } => match command {
            SubagentCommand::Models { .. } => "subagent.models",
        },
        // remote projects（T467／ADR-127）：用户级远程项目注册表只读列举，仅 CUI 提供。
        Command::Remote { command } => match command {
            RemoteCommand::Projects => "remote.projects",
        },
        Command::Llm { command } => match command {
            LlmCommand::Run { .. } => "llm.run",
            LlmCommand::Cancel { .. } => "llm.cancel",
            // 手动压缩与选区副会话（z.A.001／FR-810）：应用层原语，与 Web 意图分派同源。
            LlmCommand::Compact { .. } => "llm.compact",
            LlmCommand::Side { .. } => "llm.side",
            // 审批规则列表／撤销（z.C.014／FR-751）：设置页同源面，CUI 以命令行暴露。
            LlmCommand::Rules { command } => match command {
                RulesCommand::List => "settings.rules.read",
                RulesCommand::Revoke { .. } => "settings.rules.revoke",
            },
        },
        // sdk serve（T294／FR-778／ADR-071）：出进程 stdio JSON-RPC 服务。
        Command::Sdk => "sdk.serve",
        // acp serve（T348／FR-789／ADR-081）：ACP automation-only 服务端。
        Command::Acp { .. } => "acp.serve",
        // webhook status／deliver（P6.4／FR-788／ADR-079）：CUI 显式命令；其余三端不适用。
        Command::Webhook { command } => match command {
            WebhookCommand::Status => "webhook.status",
            WebhookCommand::Deliver { .. } => "webhook.deliver",
        },
        Command::Task { command } => match command {
            TaskCommand::List { .. } => "task.list",
            TaskCommand::Show { .. } => "task.show",
            TaskCommand::Retry { .. } => "task.retry",
            TaskCommand::Abort { .. } => "task.abort",
        },
        Command::Context { command } => match command {
            ContextCommand::Budget { .. } => "context.budget",
        },
        Command::Events { command } => match command {
            EventsCommand::List { .. } => "events.list",
            // 应用层单事件接口未交付：预留（cui_dispatch 显式失败）。
            EventsCommand::Show { .. } => "events.show",
            EventsCommand::Export { .. } => "events.export",
        },
        Command::Db { command } => match command {
            DbCommand::Stats => "db.stats",
            DbCommand::Check => "db.check",
            DbCommand::Purge { .. } => "db.purge",
            DbCommand::Checkpoint { .. } => "db.checkpoint",
            DbCommand::Restore { .. } => "db.restore",
            DbCommand::Compact { .. } => "db.compact",
            DbCommand::Archive { .. } => "db.archive",
            DbCommand::Explain { .. } => "db.explain",
        },
        Command::Font { command } => match command {
            FontCommand::Install { .. } => "font.install",
            FontCommand::Status => "font.status",
            FontCommand::Uninstall { .. } => "font.uninstall",
        },
        // 斜杠命令目录（z.M.083／FR-815）：与 GUI／TUI／Web 的 `/` 候选面板同源，只读。
        Command::Slash { command } => match command {
            SlashCommand::List => "slash.list",
        },
        // serve／doctor 由装配根主入口处理（whcode_bin::serve::serve_command／whcode_bin::doctor）。
        Command::Serve { .. } => "serve",
        Command::Doctor { .. } => "doctor",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::surface::{FrontendId, Support, find};

    /// 全变体抽样断言：映射存在，且 CUI 端状态为已实现或预留（CUI 命令面无排除）。
    fn assert_mapped(command: &Command) {
        let id = surface_of(command);
        let entry = find(id).unwrap_or_else(|| panic!("{id} 未登记（映射必须是登记表条目）"));
        match entry.support(FrontendId::Cui) {
            Support::Implemented { .. } | Support::Reserved { .. } => {}
            other => panic!("命令 {id} 的 CUI 状态必须是已实现或预留，实际 {other:?}"),
        }
    }

    #[test]
    fn every_command_variant_maps_to_a_registered_surface() {
        let commands = [
            Command::Session {
                command: SessionCommand::New {
                    title: "t".into(),
                    model: None,
                },
            },
            Command::Session {
                command: SessionCommand::List { all: false },
            },
            Command::Session {
                command: SessionCommand::Show {
                    session: "S".into(),
                },
            },
            Command::Session {
                command: SessionCommand::Share {
                    session: "S".into(),
                    out: "share.json".into(),
                    confirm: None,
                },
            },
            Command::Session {
                command: SessionCommand::ShareRevoke {
                    path: "share.json".into(),
                    confirm: None,
                },
            },
            Command::Session {
                command: SessionCommand::Worktrees,
            },
            Command::Session {
                command: SessionCommand::WorktreeAdd {
                    name: "abc".into(),
                    branch: None,
                    yes: false,
                },
            },
            Command::Session {
                command: SessionCommand::WorktreeRemove {
                    path: "/repo/.whcode/worktrees/abc".into(),
                    yes: false,
                },
            },
            Command::Session {
                command: SessionCommand::GitStage {
                    path: vec!["src/app.rs".into()],
                    unstage: false,
                },
            },
            Command::Session {
                command: SessionCommand::GitCommit {
                    message: "修复".into(),
                    yes: false,
                },
            },
            Command::Session {
                command: SessionCommand::Rename {
                    session: "S".into(),
                    title: "t".into(),
                },
            },
            Command::Session {
                command: SessionCommand::Archive {
                    session: "S".into(),
                    unarchive: false,
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Session {
                command: SessionCommand::Delete {
                    session: "S".into(),
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Session {
                command: SessionCommand::Diff {
                    session: "S".into(),
                    expand: false,
                },
            },
            llm_run(),
            llm_cancel(),
            Command::Task {
                command: TaskCommand::List {
                    session: "S".into(),
                },
            },
            Command::Task {
                command: TaskCommand::Show { task: "T".into() },
            },
            Command::Task {
                command: TaskCommand::Retry { task: "T".into() },
            },
            Command::Task {
                command: TaskCommand::Abort { task: "T".into() },
            },
            Command::Context {
                command: ContextCommand::Budget {
                    session: "S".into(),
                    budget: None,
                },
            },
            Command::Events {
                command: EventsCommand::List {
                    session: "S".into(),
                    after: 0,
                },
            },
            Command::Events {
                command: EventsCommand::Show { event: "E".into() },
            },
            Command::Events {
                command: EventsCommand::Export {
                    session: "S".into(),
                    after: 0,
                    format: "json".into(),
                },
            },
            Command::Db {
                command: DbCommand::Stats,
            },
            Command::Db {
                command: DbCommand::Check,
            },
            Command::Db {
                command: DbCommand::Purge {
                    before: 0,
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Db {
                command: DbCommand::Checkpoint {
                    threshold: None,
                    autocheckpoint: None,
                },
            },
            Command::Db {
                command: DbCommand::Restore {
                    from: "p".into(),
                    yes: false,
                },
            },
            Command::Db {
                command: DbCommand::Compact {
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Db {
                command: DbCommand::Archive { export: "p".into() },
            },
            Command::Db {
                command: DbCommand::Explain {
                    query: "SELECT 1".into(),
                },
            },
            Command::Font {
                command: crate::cli::FontCommand::Install {
                    from: None,
                    dry_run: false,
                },
            },
            Command::Font {
                command: crate::cli::FontCommand::Status,
            },
            Command::Font {
                command: crate::cli::FontCommand::Uninstall { dry_run: false },
            },
            Command::Slash {
                command: SlashCommand::List,
            },
            Command::Serve {
                web: false,
                ssh: false,
                bind: "127.0.0.1:8080".into(),
            },
            Command::Doctor { json: false },
            Command::Mcp {
                command: McpCommand::Trust { workspace: None },
            },
            Command::Mcp {
                command: McpCommand::Untrust { workspace: None },
            },
            Command::Mcp {
                command: McpCommand::Status { workspace: None },
            },
            Command::Mcp {
                command: McpCommand::AuthLogin {
                    workspace: None,
                    server: "remote".into(),
                },
            },
            Command::Mcp {
                command: McpCommand::AuthStatus {
                    workspace: None,
                    server: "remote".into(),
                },
            },
            Command::Mcp {
                command: McpCommand::AuthClear {
                    workspace: None,
                    server: "remote".into(),
                },
            },
            Command::Hook {
                command: HookCommand::List { workspace: None },
            },
            Command::Hook {
                command: HookCommand::Trust {
                    id: "fmt".into(),
                    workspace: None,
                },
            },
            Command::Hook {
                command: HookCommand::Revoke {
                    id: "fmt".into(),
                    workspace: None,
                },
            },
            Command::Automation {
                command: AutomationCommand::List { workspace: None },
            },
        ];
        for command in &commands {
            assert_mapped(command);
        }
    }

    /// `llm run`／`llm cancel`／`llm compact`／`llm side` 的 CUI 形态（T167／z.A.001）：
    /// 映射正确且 CUI 端已实现。
    #[test]
    fn llm_commands_map_to_implemented_surfaces() {
        for (command, id) in [
            (llm_run(), "llm.run"),
            (llm_cancel(), "llm.cancel"),
            (llm_compact(), "llm.compact"),
            (llm_side(), "llm.side"),
            (llm_rules_revoke(), "settings.rules.revoke"),
        ] {
            assert_eq!(surface_of(&command), id);
            let entry = find(id).expect("已登记");
            match entry.support(FrontendId::Cui) {
                Support::Implemented { anchor } if !anchor.is_empty() => {}
                other => panic!("{id} 的 CUI 状态必须为已实现（带锚点），实际 {other:?}"),
            }
        }
    }

    fn llm_run() -> Command {
        Command::Llm {
            command: LlmCommand::Run {
                session: "S".into(),
                provider: "p".into(),
                prompt: "hello".into(),
                model: None,
                max_tokens: None,
                thinking_level: None,
                request_id: None,
                trace_level: "redacted".into(),
                approve: Vec::new(),
                attach: Vec::new(),
                tool_search: false,
            },
        }
    }

    fn llm_cancel() -> Command {
        Command::Llm {
            command: LlmCommand::Cancel {
                request: "req-1".into(),
            },
        }
    }

    // z.A.001／FR-810：手动压缩与选区副会话的 CUI 命令形态。
    fn llm_compact() -> Command {
        Command::Llm {
            command: LlmCommand::Compact {
                session: "S".into(),
                provider: "p".into(),
                model: None,
            },
        }
    }

    fn llm_side() -> Command {
        Command::Llm {
            command: LlmCommand::Side {
                session: "S".into(),
                objective: "看看这段".into(),
            },
        }
    }

    // z.C.014：审批规则列表／撤销的 CUI 命令形态。
    fn llm_rules_list() -> Command {
        Command::Llm {
            command: LlmCommand::Rules {
                command: RulesCommand::List,
            },
        }
    }

    fn llm_rules_revoke() -> Command {
        Command::Llm {
            command: LlmCommand::Rules {
                command: RulesCommand::Revoke {
                    tool: "write_file".into(),
                },
            },
        }
    }

    /// z.C.014：`llm rules list` 映射到 `settings.rules.read`（视图面，CUI 排除但命令可用）。
    #[test]
    fn llm_rules_list_maps_to_read_surface() {
        assert_eq!(surface_of(&llm_rules_list()), "settings.rules.read");
    }

    /// 原保留命令已随 T390—T395 清零：映射到的面在 CUI 端为已实现
    /// （登记翻转与接线一致，不残留预留样本）。
    #[test]
    fn former_retained_commands_map_to_implemented_surfaces() {
        let reserved = [Command::Events {
            command: EventsCommand::Show { event: "E".into() },
        }];
        for command in &reserved {
            let id = surface_of(command);
            let entry = find(id).expect("已登记");
            assert!(
                matches!(entry.support(FrontendId::Cui), Support::Implemented { .. }),
                "{id} 的 CUI 状态必须为已实现（T390—T395 清零）"
            );
        }
    }

    /// 已实现命令抽查：锚点语义与登记表一致。
    #[test]
    fn implemented_commands_map_to_implemented_surfaces() {
        let implemented = [
            Command::Session {
                command: SessionCommand::Delete {
                    session: "S".into(),
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Db {
                command: DbCommand::Purge {
                    before: 0,
                    dry_run: false,
                    yes: false,
                },
            },
            Command::Events {
                command: EventsCommand::Export {
                    session: "S".into(),
                    after: 0,
                    format: "json".into(),
                },
            },
            Command::Font {
                command: crate::cli::FontCommand::Status,
            },
            Command::Slash {
                command: SlashCommand::List,
            },
            Command::Context {
                command: crate::cli::ContextCommand::Budget {
                    session: "S".into(),
                    budget: None,
                },
            },
            Command::Doctor { json: false },
        ];
        for command in &implemented {
            let id = surface_of(command);
            let entry = find(id).expect("已登记");
            assert!(
                matches!(entry.support(FrontendId::Cui), Support::Implemented { .. }),
                "{id} 的 CUI 状态必须为已实现"
            );
        }
    }
}
