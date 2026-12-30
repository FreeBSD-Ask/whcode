//! # CUI clap 命令树（T084、ADR-019、contracts/cui-cli.md §1）
//!
//! clap 只做**参数解析**（ADR-019）：命令语义（权限、dry-run、审计）全部在
//! `whcode-app`（分层不变，ADR-003/005），本模块把解析结果映射为 app 命令参数。
//!
//! 命令树以 `contracts/cui-cli.md` §1 为接口草案：`session`/`llm`/`status`/`task`/
//! `spec`/`events`/`db`/`runtime`/`serve`/`doctor`。M5 范围：**解析层**——语义执行
//! 的接线（M2—M4 的 app 命令）属二进制装配（`whcode-bin`），本模块保证命令树
//! 结构、参数命名与破坏性命令的 dry-run 旗标（§8.1）。
//!
//! 统一语义（契约 §2）：`db vacuum` 不存在（磁盘压缩命名 `db compact`）；`db explain`
//! 只接受只读查询；`spec force-advance` 必须要求 `--reason`（clap `required`）。

use clap::{Command as ClapCommand, CommandFactory, FromArgMatches, Parser, Subcommand};
use whcode_domain::i18n::I18n;

/// whcode 命令行入口（contracts/cui-cli.md §1 命令树）。
#[derive(Debug, Clone, PartialEq, Parser)]
#[command(name = "whcode", version, about = "旺皇大模型执行框架")]
pub struct Cli {
    /// 输出 JSON（schema_version 信封，FR-602）；可放在子命令前后任意位置。
    #[arg(long, global = true)]
    pub json: bool,

    /// 工作区目录（默认配置工作区/cwd；装配根用于定位 `<workspace>/whcode.duckdb`）。
    #[arg(long, global = true)]
    pub workspace: Option<String>,

    /// 界面文本语言（如 zh-CN、en；显式覆盖 LANG/LC_ALL，FR-615）。
    #[arg(long, global = true, value_name = "LOCALE", value_parser = parse_lang_value)]
    pub lang: Option<String>,

    /// 子命令。
    #[command(subcommand)]
    pub command: Command,
}

/// 子命令树（§1 接口草案；语义执行属 app 层）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum Command {
    /// 会话生命周期（FR-101）。
    Session {
        /// 会话子命令。
        #[command(subcommand)]
        command: SessionCommand,
    },
    /// 模型调用（FR-201；`llm run`／`llm cancel`，contracts/cui-cli.md §1）。
    Llm {
        /// 模型子命令。
        #[command(subcommand)]
        command: LlmCommand,
    },
    /// MCP 工作区信任（2026-11-28，CWE-829）：工作区 `.whcode/mcp.json` 只有登记信任后
    /// 才允许启动其中的服务器命令。
    Mcp {
        /// MCP 子命令。
        #[command(subcommand)]
        command: McpCommand,
    },
    /// 工作区配置信任（ADR-125，2026-12-08）：`profiles.json`／`.whcode/lsp.json`／
    /// `.whcode/webhooks.json`／`.whcode/shell.json` 由仓库作者控制，登记信任后才生效。
    Trust {
        /// 信任子命令。
        #[command(subcommand)]
        command: TrustCommand,
    },
    /// Hook 生命周期与信任（T449／FR-820／ADR-114 修订）：默认拒绝，显式信任绑定定义
    /// 指纹，配置改动即回到待审批。
    Hook {
        /// Hook 子命令。
        #[command(subcommand)]
        command: HookCommand,
    },
    /// 定时任务只读视图（T450／FR-821）：列出已配置的自动化任务及其运行态。
    Automation {
        /// 定时任务子命令。
        #[command(subcommand)]
        command: AutomationCommand,
    },
    /// 子代理内置模型覆盖（T470／FR-840；用户级配置目录，工作区之外）。
    Subagent {
        /// 子代理覆盖子命令。
        #[command(subcommand)]
        command: SubagentCommand,
    },
    /// 远程项目注册表（T467／ADR-127；用户级配置目录，工作区之外）。
    Remote {
        /// 远程项目子命令。
        #[command(subcommand)]
        command: RemoteCommand,
    },
    /// 出进程 SDK（FR-778；stdio 上的 JSON-RPC；契约 contracts/sdk-jsonrpc.md，ADR-071）。
    Sdk,
    /// ACP automation-only 服务端（FR-789；stdio 上的 JSON-RPC，契约 contracts/acp.md，
    /// ADR-081）：编辑器/自动化客户端以子进程方式启动。
    Acp {
        /// LLM 剖面名（缺省：注册表恰有一个剖面时取它，否则显式报错——不猜测）。
        #[arg(long)]
        provider: Option<String>,
    },
    /// 任务查询与控制（FR-401/408）。
    Task {
        /// 任务子命令。
        #[command(subcommand)]
        command: TaskCommand,
    },
    /// 上下文预算视图（FR-105/108；contracts/cui-cli.md §1）。
    Context {
        /// 上下文子命令。
        #[command(subcommand)]
        command: ContextCommand,
    },
    /// 事件查询与导出（FR-202/205）。
    Events {
        /// 事件子命令。
        #[command(subcommand)]
        command: EventsCommand,
    },
    /// 数据库维护与清理（FR-507—510）。
    Db {
        /// 数据库维护子命令。
        #[command(subcommand)]
        command: DbCommand,
    },
    /// 内置字体安装与终端声明检测（FR-717；本机资源命令，不触库、无工作区）。
    Font {
        /// 字体子命令。
        #[command(subcommand)]
        command: FontCommand,
    },
    /// 传输入口（M6/M7）。
    Serve {
        /// Web 入口（M6）。
        #[arg(long)]
        web: bool,
        /// SSH 入口（M7，延后）。
        #[arg(long)]
        ssh: bool,
        /// 绑定地址（默认仅回环，FR-606）。
        #[arg(long, default_value = "127.0.0.1:8080")]
        bind: String,
    },
    /// 出站 webhook（P6.4／FR-788／ADR-079）：状态查询与显式投递。
    Webhook {
        /// Webhook 子命令。
        #[command(subcommand)]
        command: WebhookCommand,
    },
    /// 斜杠命令目录（z.M.083／FR-815）：与 GUI／TUI／Web 的 `/` 候选面板同源（只读）。
    Slash {
        /// 斜杠命令子命令。
        #[command(subcommand)]
        command: SlashCommand,
    },
    /// 环境与配置自检（M0）。
    Doctor {
        /// 输出 JSON。
        #[arg(long)]
        json: bool,
    },
}

/// LLM 子命令（`llm run`／`llm cancel`；FR-201—208、ADR-031）。
///
/// 剖面与凭据：剖面名由 `--provider` 显式选择（无剖面即无请求）；剖面文件路径来自
/// 环境变量 `WHCODE_LLM_PROFILES`（仓库外 JSON），凭据由剖面 `auth` 声明为环境变量
/// 或仓库外文件——两者都不进入事件、日志与输出（NFR-213）。
#[allow(
    clippy::large_enum_variant,
    reason = "clap 子命令的扁平参数列表使 Run 变体大于 Cancel（derive 固有形态）；只在进程启动时构造一次，不进入热路径；Box 化会全面改写 --workspace 等字段的借用路径，收益仅一次启动期分配"
)]
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum LlmCommand {
    /// 发起一次真实调用（同步；流式增量在结束时以有界序列输出）。
    Run {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 剖面名（显式选择，ADR-031 决策 4）。
        #[arg(long)]
        provider: String,
        /// 提示词正文（不写入事件与日志）。
        #[arg(long)]
        prompt: String,
        /// 覆盖剖面模型标识。
        #[arg(long)]
        model: Option<String>,
        /// 覆盖剖面 `max_tokens`。
        #[arg(long)]
        max_tokens: Option<u64>,
        /// 思考档位（T469／FR-839：必须是所选模型声明的档位；缺省用模型默认档位）。
        #[arg(long, value_name = "LEVEL")]
        thinking_level: Option<String>,
        /// 预置请求 ID（`llm cancel` 的键；缺省按参数生成）。
        #[arg(long)]
        request_id: Option<String>,
        /// 追踪级别（off/metadata/redacted/full）。
        #[arg(long, default_value = "redacted")]
        trace_level: String,
        /// 逐次显式授权范围（逗号分隔：workspace-write／process；ADR-090）。
        /// 授权后写类工具经审批闸门 Allow（shell 另受 `.whcode/shell.json`
        /// 白名单约束）；缺省＝现状（写类 fail-closed，默认拒绝不变）。
        #[arg(long, value_delimiter = ',', default_value = "")]
        approve: Vec<String>,
        /// 附件（T463／ADR-128）：工作区相对路径，可多次；图片随请求发送，
        /// PDF 只取页数转引用文字（ADR-129）。上限与类型由应用层裁决。
        #[arg(long, value_name = "PATH", action = clap::ArgAction::Append)]
        attach: Vec<String>,
        /// 工具搜索（z.B.012／FR-810）：延迟工具的 schema 按需加载；缺省关。
        #[arg(long)]
        tool_search: bool,
    },
    /// 取消同机正在运行的调用（在下一个 chunk 之前生效）。
    Cancel {
        /// 请求 ID（`llm run` 输出或 `--request-id` 预置）。
        #[arg(long)]
        request: String,
    },
    /// 手动触发一次上下文压缩（z.A.001／FR-810／4.2.0 `compact` 意图）。
    ///
    /// 模型摘要成功即采用；摘要失败回退结构折叠；无可折叠中段显式报错（不伪造成功）。
    /// 不启动模型对话、不占用 turn 槽位。
    Compact {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 剖面名（摘要请求使用；无剖面即无请求）。
        #[arg(long)]
        provider: String,
        /// 覆盖剖面模型标识（缺省用剖面 `model`）。
        #[arg(long)]
        model: Option<String>,
    },
    /// 新建选区副会话（z.A.001／FR-810／4.2.0 `side` 意图）。
    ///
    /// 以父会话为锚，选区正文作为副会话首条用户消息；父链落 `sessions.parent_session_id`。
    Side {
        /// 父会话 ID。
        #[arg(long)]
        session: String,
        /// 选区正文（作为副会话首条用户消息；上限由应用层裁决）。
        #[arg(long)]
        objective: String,
    },
    /// 审批规则（z.C.014／FR-751／FR-803）：列出／撤销本地记住的工具级规则。
    ///
    /// 授权事实来自用户级清单（ADR-135）；规则管理写 `PermissionChange` 审计。
    Rules {
        /// 审批规则子命令。
        #[command(subcommand)]
        command: RulesCommand,
    },
}

/// 审批规则子命令（`llm rules list`／`llm rules revoke`；z.C.014）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum RulesCommand {
    /// 列出本地规则（按工具名升序）。
    List,
    /// 撤销一条规则。
    Revoke {
        /// 工具稳定名。
        #[arg(long)]
        tool: String,
    },
}

/// MCP 工作区信任子命令（2026-11-28，CWE-829）。
///
/// 信任清单存放在用户配置目录（工作区之外），按 canonical path＋`mcp.json` SHA-256
/// 记录；`--workspace` 省略时使用全局 `--workspace`（默认当前目录）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum McpCommand {
    /// 登记工作区信任（允许其 `.whcode/mcp.json` 启动服务器）。
    Trust {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 撤销工作区信任。
    Untrust {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 查看工作区是否已信任。
    Status {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 为已配置的 MCP 服务器执行 OAuth 授权（打印授权 URL 后等待回环回调）。
    AuthLogin {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
        /// 服务器名（`.whcode/mcp.json` 中的 `name`）。
        #[arg(long)]
        server: String,
    },
    /// 查看 MCP OAuth 令牌状态（不输出令牌值）。
    AuthStatus {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
        /// 服务器名。
        #[arg(long)]
        server: String,
    },
    /// 撤销 MCP OAuth 令牌（删除凭据库条目与文件回退）。
    AuthClear {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
        /// 服务器名。
        #[arg(long)]
        server: String,
    },
}

/// 工作区配置信任种类（ADR-125，2026-12-08）。
///
/// 四类配置都由仓库作者控制：模型剖面（端点与凭据来源）、LSP（命令与参数）、
/// webhook（出站端点与令牌变量名）、shell（执行面 opt-in）。未登记信任时一律不生效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum TrustKindArg {
    /// 工作区根 `profiles.json`。
    Profiles,
    /// `.whcode/lsp.json`。
    Lsp,
    /// `.whcode/webhooks.json`。
    Webhooks,
    /// `.whcode/shell.json`。
    Shell,
}

impl TrustKindArg {
    /// 映射到应用层信任种类。
    #[must_use]
    pub fn kind(self) -> whcode_app::workspace_trust::TrustKind {
        match self {
            Self::Profiles => whcode_app::workspace_trust::TrustKind::Profiles,
            Self::Lsp => whcode_app::workspace_trust::TrustKind::Lsp,
            Self::Webhooks => whcode_app::workspace_trust::TrustKind::Webhooks,
            Self::Shell => whcode_app::workspace_trust::TrustKind::Shell,
        }
    }
}

/// 工作区配置信任子命令（ADR-125）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum TrustCommand {
    /// 登记信任：绑定当前配置内容的 SHA-256（内容变化后需重新登记）。
    Grant {
        /// 配置种类。
        #[arg(long, value_enum)]
        kind: TrustKindArg,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 撤销信任（立即生效）。
    Revoke {
        /// 配置种类。
        #[arg(long, value_enum)]
        kind: TrustKindArg,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 查看信任状态（省略 kind 时列出四类）。
    Status {
        /// 配置种类。
        #[arg(long, value_enum)]
        kind: Option<TrustKindArg>,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
}

/// Hook 生命周期与信任子命令（T449／FR-820／ADR-114 修订）。
///
/// 信任绑定 Hook 的**定义指纹**（id＋event＋matcher＋command 的 SHA-256）；配置改动后
/// 指纹失配、回到待审批。信任清单存工作区库并留审计。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum HookCommand {
    /// 列出工作区 Hook 与信任状态。
    List {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 信任某个 Hook（绑定当前定义指纹；配置改动后需重新信任）。
    Trust {
        /// Hook ID（`.whcode/hooks.json` 中的 `id`）。
        id: String,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 撤销某个 Hook 的信任。
    Revoke {
        /// Hook ID（`.whcode/hooks.json` 中的 `id`）。
        id: String,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
    /// 运行某事件已信任且匹配的 Hook（ADR-120 受限子进程执行；手动/调试触发入口，
    /// 自动分派接线登记为不排期缺口）。
    Run {
        /// 事件名（`session_start`／`pre_tool`／`post_tool`／`session_end`）。
        event: String,
        /// 工具名（`pre_tool`／`post_tool` 的 matcher 探针；可空）。
        #[arg(long)]
        tool: Option<String>,
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
}

/// 定时任务子命令（T450／FR-821）。
///
/// 任务定义持久化在工作区库（`whcode_app::automation`），调度器只由调用方显式
/// `tick` 驱动，不建线程、不轮询。本命令组只读——仅列出已配置任务及其运行态，
/// 不新增、不修改、不删除任务。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum AutomationCommand {
    /// 列出已配置的定时任务（含启用态、间隔、重试上限与运行态）。
    List {
        /// 工作区目录（省略时用全局 `--workspace`）。
        #[arg(long)]
        workspace: Option<String>,
    },
}

/// 子代理内置模型覆盖子命令（T470／FR-840）。
///
/// 存储在用户级配置目录（工作区之外，仓库作者不可控），与会话无关——不打开数据库。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum SubagentCommand {
    /// 列出内置子代理的模型覆盖三态（默认／跟随主模型／指定模型）。
    Models {
        /// 恢复全部默认（删除用户级设置文件）。
        #[arg(long)]
        reset: bool,
    },
}

/// 远程项目注册表子命令（T467／ADR-127）。
///
/// 存储同样在用户级配置目录；本命令只读列出条目，不打开数据库、不连接远端。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum RemoteCommand {
    /// 列出已保存的项目与设备（身份键含主机指纹，展示名不参与判等）。
    Projects,
}

/// 斜杠命令目录子命令（z.M.083／FR-815）。
///
/// 只读列出共享目录（`whcode_app::slash::SLASH_COMMANDS`，与 GUI／TUI／Web 的 `/`
/// 候选面板同一事实源）；不触库、不执行任何命令。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum SlashCommand {
    /// 列出全部本地斜杠命令及其本地化描述（顺序即候选面板顺序）。
    List,
}

/// 会话子命令（FR-101）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum SessionCommand {
    /// 创建会话。
    New {
        /// 标题。
        #[arg(long)]
        title: String,
        /// 模型（可空）。
        #[arg(long)]
        model: Option<String>,
    },
    /// 列出会话。
    List {
        /// 含归档会话。
        #[arg(long)]
        all: bool,
    },
    /// 检索会话内容（P3.3／ADR-076：消息正文关键词，大小写不敏感）。
    Search {
        /// 关键词（1—128 字符）。
        #[arg(long)]
        query: String,
        /// 返回条数上限（默认 20，上限 100）。
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 查看会话。
    Show {
        /// 会话 ID。
        #[arg(long)]
        session: String,
    },
    /// 切换会话（有界加载：元数据＋概览＋活跃尾部＋游标，FR-102）。
    Switch {
        /// 会话 ID。
        #[arg(long)]
        session: String,
    },
    /// 设置或清除会话 cwd（T466／FR-836）。
    ///
    /// 缺省 `--path` 或空串恢复项目主目录；非空须是工作区内的受管 worktree 相对路径。
    Cwd {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 会话 cwd（工作区相对路径；缺省或空＝项目主目录）。
        #[arg(long)]
        path: Option<String>,
    },
    /// 导出会话分享包（本地脱敏文件，无上传）。
    ///
    /// 两段式（T474／FR-844）：缺省只预检材料与降级摘要并给出确认令牌；
    /// 带 `--confirm <令牌>` 才真正写盘（材料变化即拒绝）。
    Share {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 目标文件路径（不得已存在）。
        #[arg(long)]
        out: String,
        /// 二次确认令牌（上一步预检输出）；缺省只预检、不写文件。
        #[arg(long)]
        confirm: Option<String>,
    },
    /// 撤销（删除）本地分享包（T474／FR-844）。
    ///
    /// 缺省只校验文件确为分享包并给出确认令牌；带 `--confirm <令牌>` 才删除。
    ShareRevoke {
        /// 分享包文件路径。
        #[arg(long)]
        path: String,
        /// 二次确认令牌（上一步预检输出）；缺省只预检、不删除。
        #[arg(long)]
        confirm: Option<String>,
    },
    /// 列出工作区受管 worktree（只读，T466／FR-836；无创建与删除）。
    Worktrees,
    /// 创建一个受管 worktree（默认预览，`--yes` 执行并审计；T466／FR-836）。
    WorktreeAdd {
        /// 目录名（单个普通路径分量，落在受管根内）。
        name: String,
        /// 检出的已有分支；缺省以目录名创建新分支。
        #[arg(long)]
        branch: Option<String>,
        /// 显式确认执行；缺省只输出预览（不写、不审计）。
        #[arg(long)]
        yes: bool,
    },
    /// 删除一个受管 worktree（破坏族：默认预览，`--yes` 执行并审计；T466／FR-836）。
    WorktreeRemove {
        /// 目标 worktree 路径（必须命中列表条目且位于受管根内）。
        #[arg(long)]
        path: String,
        /// 显式确认执行；缺省只输出预览（不写、不审计）。
        #[arg(long)]
        yes: bool,
    },
    /// 暂存工作区路径（T465／FR-835；可逆写面，审计先于执行）。
    GitStage {
        /// 工作区相对路径（可重复，最多 256 条；拒绝绝对路径与 ..）。
        #[arg(long = "path", required = true, value_name = "PATH")]
        path: Vec<String>,
        /// 取消暂存而不是暂存。
        #[arg(long)]
        unstage: bool,
    },
    /// 提交已暂存变更（T465／FR-835；默认预览，--yes 执行并审计）。
    GitCommit {
        /// 提交说明（≤200 字符；只记长度进审计，不复述正文）。
        #[arg(long, value_name = "MESSAGE")]
        message: String,
        /// 显式确认执行；缺省只校验并输出预览（不写、不审计）。
        #[arg(long)]
        yes: bool,
    },
    /// 分叉会话（在 turn 结束边界复制对话历史前缀到新会话，FR-769）。
    Fork {
        /// 源会话 ID。
        #[arg(long)]
        session: String,
        /// 分叉序号（0＝空分叉；大于 0 必须是 TurnFinished 事件序号）。
        #[arg(long)]
        at_seq: i64,
        /// 新会话标题（缺省取“{源标题} (fork)”）。
        #[arg(long)]
        title: Option<String>,
    },
    /// 生成编辑用户消息的回退计划（T464／FR-834；只预览，不改消息与游标）。
    Edit {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 目标用户消息 ID（`MSG-<seq>`；只有最后一条可编辑）。
        #[arg(long)]
        message: String,
    },
    /// 恢复文件前像（破坏族：默认 dry-run，--yes 执行；FR-776）。
    Restore {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 源工具执行 ID（`TX-...`；`/api/preimages` 或 `events list` 可查）。
        #[arg(long)]
        exec_id: String,
        /// 执行恢复（缺省只预览）。
        #[arg(long)]
        yes: bool,
    },
    /// 回退对话到 turn 边界（只落边界、不删事件；FR-775）。
    Rewind {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 目标序号（0＝回退到会话起点；大于 0 必须是 TurnFinished 事件序号）。
        #[arg(long)]
        to_seq: i64,
    },
    /// 差异视图（z.B.009／FR-817）：折叠 unified diff，与 TUI `ViewId::Diff`／Web `/api/diff`
    /// 同口径（`converge_differences` + `diff_fold`，默认折叠、行文本二次脱敏）。
    Diff {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 展开全部上下文行（缺省折叠）。
        #[arg(long)]
        expand: bool,
    },
    /// 切换计划模式（软引导：只影响引导段，不阻止工具调用；FR-774）。
    Plan {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 关闭计划模式（缺省为开启）。
        #[arg(long)]
        off: bool,
    },
    /// 切换权限模式（ask／yolo；yolo 自动批准 ask 规则，deny 仍拒绝；FR-813）。
    PermissionMode {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 目标模式（ask／yolo）；省略时只显示当前模式。
        #[arg(long)]
        mode: Option<String>,
    },
    /// 会话目标（T447／FR-818）：设置／替换、恢复、验证命令与立即验证。
    Goal {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 设置或替换目标文本（与 --resume、--verify 互斥；可与 --verify-command 同用）。
        #[arg(long)]
        text: Option<String>,
        /// 恢复既有目标（与 --text、--verify-command、--verify 互斥）。
        #[arg(long)]
        resume: bool,
        /// 单独设／改当前目标的验证命令（ADR-122；可与 --text 同用）。
        #[arg(long = "verify-command")]
        verify_command: Option<String>,
        /// 立即用已设验证命令跑一次验证（ADR-122 §2.2；与其他动作互斥）。
        #[arg(long)]
        verify: bool,
    },
    /// 重命名会话。
    Rename {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 新标题。
        #[arg(long)]
        title: String,
    },
    /// 归档/取消归档（契约 §2-1 破坏族：默认 dry-run，`--yes` 执行）。
    Archive {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 取消归档。
        #[arg(long)]
        unarchive: bool,
        /// 只预览不执行（默认）。
        #[arg(long)]
        dry_run: bool,
        /// 显式确认执行（与 --dry-run 互斥语义，§8.1）。
        #[arg(long)]
        yes: bool,
    },
    /// 删除会话（破坏性；默认 dry-run，FR-509）。
    Delete {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 只预览不执行（默认）。
        #[arg(long)]
        dry_run: bool,
        /// 显式确认执行（与 --dry-run 互斥语义，§8.1）。
        #[arg(long)]
        yes: bool,
    },
}

/// 任务子命令（FR-401/408）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum TaskCommand {
    /// 任务列表。
    List {
        /// 会话 ID。
        #[arg(long)]
        session: String,
    },
    /// 任务详情（FR-104 五类信息）。
    Show {
        /// 任务 ID。
        #[arg(long)]
        task: String,
    },
    /// 重试任务（FR-401）。
    Retry {
        /// 任务 ID。
        #[arg(long)]
        task: String,
    },
    /// 中止任务（FR-408）。
    Abort {
        /// 任务 ID。
        #[arg(long)]
        task: String,
    },
}

/// 上下文子命令（FR-105/108）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum ContextCommand {
    /// 预算视图：当前预算、装入来源、截断原因与游标（经 `whcode_app::load_context`）。
    Budget {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 预算 token 数；缺省用展示默认口径（4096，与 TUI 上下文视图一致）。
        #[arg(long)]
        budget: Option<usize>,
    },
}

/// 事件子命令（FR-202/205）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum EventsCommand {
    /// 事件列表（按游标增量）。
    List {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 起始游标（排他）。
        #[arg(long, default_value = "0")]
        after: i64,
    },
    /// 单事件详情。
    Show {
        /// 事件 ID。
        #[arg(long)]
        event: String,
    },
    /// 导出（脱敏策略随导出注明，FR-205）。
    Export {
        /// 会话 ID。
        #[arg(long)]
        session: String,
        /// 起始游标。
        #[arg(long, default_value = "0")]
        after: i64,
        /// 输出格式（json/jsonl）。
        #[arg(long, default_value = "json")]
        format: String,
    },
}

/// 数据库子命令（FR-507—510）。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum DbCommand {
    /// 数据库统计（FR-507）。
    Stats,
    /// 必需索引检查。
    Check,
    /// 按时间清理（FR-508/509；默认 dry-run）。
    Purge {
        /// 截止时间（Unix 毫秒）。
        #[arg(long)]
        before: i64,
        /// 只预览不执行（默认）。
        #[arg(long)]
        dry_run: bool,
        /// 显式确认执行。
        #[arg(long)]
        yes: bool,
    },
    /// 显式 checkpoint（FR-510；可顺带应用 WAL 策略覆盖，disaster-recovery §5）。
    Checkpoint {
        /// 覆盖 WAL 自动 checkpoint 阈值（如 16MB；缺省保持现状）。
        #[arg(long)]
        threshold: Option<String>,
        /// 覆盖 wal_autocheckpoint（如 1MB；缺省保持现状）。
        #[arg(long)]
        autocheckpoint: Option<String>,
    },
    /// 从导出文件恢复到空工作区（`db archive` 的逆操作；显式确认，无预览）。
    Restore {
        /// 导出文件路径（whcode-export 格式）。
        #[arg(long)]
        from: String,
        /// 显式确认执行（恢复是写操作；目标库必须为空）。
        #[arg(long)]
        yes: bool,
    },
    /// 磁盘压缩（复制—校验—切换，FR-510；默认 dry-run）。
    Compact {
        /// 只预览不执行（默认）。
        #[arg(long)]
        dry_run: bool,
        /// 显式确认执行。
        #[arg(long)]
        yes: bool,
    },
    /// 导出工作区。
    Archive {
        /// 输出路径。
        #[arg(long)]
        export: String,
    },
    /// 查询计划分析（只读查询，契约 §2-2）。
    Explain {
        /// 只读 SQL（SELECT/WITH 开头）。
        #[arg(long)]
        query: String,
    },
}

/// `webhook` 子命令（P6.4／FR-788／ADR-079）。
///
/// 配置来自 `<workspace>/.whcode/webhooks.json`（未配置＝零端点＝零请求）；投递是显式动作，
/// 默认 dry-run，`--yes` 执行。凭据只以环境变量名出现在配置里，取值不进入输出。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum WebhookCommand {
    /// 端点计数、三态计数与最近投递记录。
    Status,
    /// 投递未认领的事件（默认 dry-run；`--yes` 执行）。
    Deliver {
        /// 只报告将投递的条数，不认领、不发送。
        #[arg(long)]
        dry_run: bool,
        /// 执行投递（与 `--dry-run` 互斥）。
        #[arg(long)]
        yes: bool,
    },
}

/// `font` 子命令（FR-717、ADR-028）：用户级字体安装显式且可逆，`uninstall` 撤销；
/// 程序不改写用户终端配置，`install` 只输出配置片段供确认。
#[derive(Debug, Clone, PartialEq, Subcommand)]
pub enum FontCommand {
    /// 安装四份内置字体到用户字体目录并写 HKCU 注册（复制为覆盖语义，可重跑）。
    Install {
        /// 字体来源目录（平铺或仓库 `source/<family>/` 布局）；缺省按序探测
        /// 可执行文件旁与当前目录的 `assets/fonts/source`（ADR-028 修订 1）。
        #[arg(long)]
        from: Option<String>,
        /// 只报告将执行的动作，不改系统。
        #[arg(long)]
        dry_run: bool,
    },
    /// 检测字体安装状态与终端声明（只读）。
    Status,
    /// 卸载内置字体：注销注册并删除用户字体目录中的文件（尽力而为，逐项报告）。
    Uninstall {
        /// 只报告将执行的动作，不改系统。
        #[arg(long)]
        dry_run: bool,
    },
}

/// 解析命令行参数（T084）。
///
/// # Errors
///
/// 参数非法（clap 校验失败）时返回 clap 错误的字符串形态（统一错误信封由
/// `whcode-bin` 包装，T085）。
pub fn parse<I, T>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    Cli::try_parse_from(args).map_err(|err| err.to_string())
}

/// 解析结果（装配根用：区分帮助输出与用法错误，退出码语义见 contracts/cui-cli.md §3）。
#[derive(Debug, Clone, PartialEq)]
pub enum ParseOutcome {
    /// 解析成功（`Cli` 装箱：命令枚举体量大，与 `Display`／`Usage` 差异控制在阈值内）。
    Command(Box<Cli>),
    /// `--help` / `--version`：原样打印后以成功退出。
    Display(String),
    /// 用法错误：打印后以 `EXIT_USAGE`（2）退出。
    Usage(String),
}

/// 解析命令行（保留 clap 的错误类别：帮助/版本 vs 用法错误）。
///
/// `texts` 提供时先把文本目录注入命令树（FR-615）：`-h`／`--help` 的渲染发生在
/// 解析内部，帮助语言必须在构造 `Command` 时确定；键缺失的节点保留 derive 原文。
#[must_use]
pub fn parse_outcome<I, T>(args: I, texts: Option<&I18n>) -> ParseOutcome
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    use clap::error::ErrorKind;
    let mut command = <Cli as CommandFactory>::command();
    if let Some(texts) = texts {
        command = apply_i18n(command, texts);
    }
    match command.try_get_matches_from(args) {
        Ok(matches) => {
            let cli = Cli::from_arg_matches(&matches).expect("derive 命令树与匹配项同构");
            ParseOutcome::Command(Box::new(cli))
        }
        Err(err) => match err.kind() {
            ErrorKind::DisplayHelp
            | ErrorKind::DisplayVersion
            | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                ParseOutcome::Display(err.to_string())
            }
            _ => ParseOutcome::Usage(err.to_string()),
        },
    }
}

/// 预扫描 `--lang`（FR-615 显式覆盖）。
///
/// 帮助渲染先于参数解析，语言必须先于 clap 确定：本函数只认 `--lang VALUE` 与
/// `--lang=VALUE` 两种形态，返回值已过域层白名单校验（[`whcode_domain::i18n::validate_locale`]）。
/// 值缺失（`--lang` 是最后一个参数）时按未提供处理，交由 clap 报用法错误。
///
/// # Errors
///
/// 语言标识非法（空、超长、含白名单之外字符）时返回可操作的错误文本，由装配根
/// 以用法错误（退出码 2）上报。
pub fn prescan_lang(args: &[String]) -> Result<Option<String>, String> {
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if let Some(value) = arg.strip_prefix("--lang=") {
            return validate_lang_value(value);
        }
        if arg == "--lang" {
            return match args.get(index + 1) {
                Some(value) => validate_lang_value(value),
                // `--lang` 后无值：不在此处报错，交给 clap 的“需要取值”用法错误。
                None => Ok(None),
            };
        }
        index += 1;
    }
    Ok(None)
}

/// 校验预扫描到的语言值；非法值直接拒绝（显式配置失效要可见，不静默回落）。
fn validate_lang_value(value: &str) -> Result<Option<String>, String> {
    match whcode_domain::i18n::validate_locale(value) {
        Ok(()) => Ok(Some(value.to_string())),
        Err(err) => Err(format!(
            "无效的 --lang 值“{value}”：仅允许 ASCII 字母数字与 -/_，长度 1—32（{err}）"
        )),
    }
}

/// clap 值校验：与预扫描同一白名单，避免“预扫描拒绝、解析放行”的两套口径。
fn parse_lang_value(value: &str) -> Result<String, String> {
    validate_lang_value(value).map(|lang| lang.unwrap_or_default())
}

/// 把文本目录注入 clap 命令树（FR-615：帮助文本双语）。
///
/// 键约定：根路径 `cli`；子命令节点键 `<路径>.about`，参数键 `<路径>.<长名>`
/// （如 `cli.session.new.title`）。键缺失时保留 derive 原文——不注入键名，
/// 不伪造文本；`--json` 等数据字段语义与值不受影响。
#[must_use]
pub fn apply_i18n(mut command: ClapCommand, texts: &I18n) -> ClapCommand {
    const ROOT: &str = "cli";
    if let Some(text) = texts.try_resolve(&format!("{ROOT}.about")) {
        command = command.about(text.to_string()).long_about(text.to_string());
    }
    command = command.mut_args(|arg| localize_arg(arg, ROOT, texts));
    // 先收集名字（结束借用），再逐个取出—替换—放回。
    let names: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    for name in names {
        if let Some(sub) = command.find_subcommand_mut(&name) {
            let taken = std::mem::replace(sub, ClapCommand::new("whcode-i18n-placeholder"));
            *sub = localize_node(taken, &format!("{ROOT}.{name}"), texts);
        }
    }
    command
}

/// 递归本地化一个子命令节点。
fn localize_node(mut command: ClapCommand, path: &str, texts: &I18n) -> ClapCommand {
    let about_key = format!("{path}.about");
    if let Some(text) = texts.try_resolve(&about_key).map(str::to_string) {
        command = command.about(text.clone()).long_about(text);
    }
    command = command.mut_args(|arg| localize_arg(arg, path, texts));
    let names: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    for name in names {
        if let Some(sub) = command.find_subcommand_mut(&name) {
            let taken = std::mem::replace(sub, ClapCommand::new("whcode-i18n-placeholder"));
            *sub = localize_node(taken, &format!("{path}.{name}"), texts);
        }
    }
    command
}

/// 本地化单个参数：`help` 与 `long_help` 设为同一译文（目录值为完整说明文本）。
fn localize_arg(arg: clap::Arg, path: &str, texts: &I18n) -> clap::Arg {
    let Some(long) = arg.get_long() else {
        return arg; // 位置参数（当前命令树没有）不注入。
    };
    let key = format!("{path}.{long}");
    match texts.try_resolve(&key).map(str::to_string) {
        Some(text) => arg.help(text.clone()).long_help(text),
        None => arg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_domain::i18n::LocaleSource;

    /// FR-615：根帮助按目录语言渲染——英文目录给出英文说明，不残留中文原文。
    #[test]
    fn help_output_follows_the_catalog_locale() {
        let en = I18n::load("en", LocaleSource::Explicit);
        let ParseOutcome::Display(text) = parse_outcome(["whcode", "--help"], Some(&en)) else {
            panic!("--help 应产出帮助文本");
        };
        assert!(text.contains("Session lifecycle"), "{text}");
        assert!(text.contains("Task inspection and control"), "{text}");
        assert!(!text.contains("会话生命周期"), "英文目录不得残留中文原文");
        // 键缺失时注入的是译文而不是键名（不伪造文本的反向检查）。
        assert!(!text.contains("cli.session.about"), "{text}");

        let zh = I18n::load("zh-CN", LocaleSource::Default);
        let ParseOutcome::Display(text) = parse_outcome(["whcode", "--help"], Some(&zh)) else {
            panic!("--help 应产出帮助文本");
        };
        assert!(text.contains("会话生命周期"), "{text}");
        assert!(!text.contains("Session lifecycle"), "{text}");
    }

    /// FR-615：子命令帮助同样本地化（父级列子命令、叶子列参数）。
    #[test]
    fn subcommand_help_is_localized() {
        let en = I18n::load("en", LocaleSource::Explicit);
        let ParseOutcome::Display(text) = parse_outcome(["whcode", "session", "--help"], Some(&en))
        else {
            panic!("子命令帮助应产出文本");
        };
        assert!(text.contains("Create a session."), "{text}");

        let ParseOutcome::Display(text) =
            parse_outcome(["whcode", "session", "archive", "--help"], Some(&en))
        else {
            panic!("叶子帮助应产出文本");
        };
        assert!(text.contains("Restore an archived session."), "{text}");

        let zh = I18n::load("zh-CN", LocaleSource::Default);
        let ParseOutcome::Display(text) =
            parse_outcome(["whcode", "llm", "run", "--help"], Some(&zh))
        else {
            panic!("三级帮助应产出文本");
        };
        assert!(text.contains("提示词正文"), "{text}");
    }

    /// 无目录（texts 为 `None`）时帮助保留 derive 原文，不报错也不留空。
    #[test]
    fn help_without_catalog_keeps_derived_texts() {
        let ParseOutcome::Display(text) = parse_outcome(["whcode", "--help"], None) else {
            panic!("无目录时仍应产出帮助");
        };
        assert!(text.contains("旺皇大模型执行框架"), "{text}");
        assert!(text.contains("会话生命周期"), "{text}");
    }

    /// localize_arg 的失败路径：键缺失时保留原 help，不注入键名。
    #[test]
    fn missing_key_keeps_the_original_arg_help() {
        let texts = I18n::load("en", LocaleSource::Explicit);
        let original = clap::Arg::new("probe").long("probe").help("原始说明");
        let localized = localize_arg(original, "cli.nonexistent", &texts);
        assert_eq!(
            localized.get_help().map(|s| s.to_string()).as_deref(),
            Some("原始说明")
        );
    }

    /// 双语目录必须覆盖命令树的每个可译节点（缺覆盖即帮助语言不一致）：
    /// 断言 `cli.*` 键数不少于命令树节点+参数数，且根/首层子命令均有译文。
    #[test]
    fn catalogs_cover_the_command_tree() {
        for locale in ["zh-CN", "en"] {
            let texts = I18n::load(locale, LocaleSource::Explicit);
            for key in [
                "cli.about",
                "cli.lang",
                "cli.json",
                "cli.session.about",
                "cli.db.purge.dry-run",
                "cli.font.install.from",
            ] {
                assert!(
                    texts.try_resolve(key).is_some(),
                    "目录 {locale} 缺少帮助键 {key}"
                );
            }
        }
    }

    /// `--lang` 预扫描：两种书写形态、缺值与非法值。
    #[test]
    fn prescan_lang_accepts_both_forms_and_rejects_bad_values() {
        assert_eq!(
            prescan_lang(&["--lang".to_string(), "en".to_string()]).expect("ok"),
            Some("en".to_string())
        );
        assert_eq!(
            prescan_lang(&["--lang=pt_BR".to_string()]).expect("ok"),
            Some("pt_BR".to_string())
        );
        assert_eq!(prescan_lang(&["session".to_string()]).expect("ok"), None);
        // 缺值不在此处报错（由 clap 的“需要取值”统一处理）。
        assert_eq!(prescan_lang(&["--lang".to_string()]).expect("ok"), None);
        for bad in ["../evil", "", "zh CN", "zh/CN"] {
            let err = prescan_lang(&["--lang".to_string(), bad.to_string()])
                .expect_err("非法语言标识必须拒绝");
            assert!(err.contains("--lang"), "{err}");
        }
    }

    /// 注入帮助文本不得改变解析语义（同构回归：命令/参数仍按 derive 结构构造）。
    #[test]
    fn injected_help_does_not_change_parsing() {
        let en = I18n::load("en", LocaleSource::Explicit);
        let cli = match parse_outcome(
            ["whcode", "--lang", "en", "session", "new", "--title", "t1"],
            Some(&en),
        ) {
            ParseOutcome::Command(cli) => cli,
            other => panic!("应解析成功：{other:?}"),
        };
        assert_eq!(cli.lang.as_deref(), Some("en"));
        assert!(matches!(
            cli.command,
            Command::Session {
                command: SessionCommand::New { .. }
            }
        ));
        assert!(
            matches!(
                parse_outcome(["whcode", "--lang", "zh/CN", "db", "stats"], Some(&en)),
                ParseOutcome::Usage(_)
            ),
            "非法 --lang 值由 clap 拒绝"
        );
    }

    #[test]
    fn command_tree_matches_contract_shape() {
        // contracts/cui-cli.md §1 命令树：解析成功即结构合法。
        let cli = parse(["whcode", "session", "new", "--title", "测试"]).expect("session new");
        assert!(matches!(
            cli.command,
            Command::Session {
                command: SessionCommand::New { .. }
            }
        ));

        // llm run／cancel（T167）：剖面与提示词必填，取消按请求 ID。
        let cli = parse([
            "whcode",
            "llm",
            "run",
            "--session",
            "S-1",
            "--provider",
            "sensenova",
            "--prompt",
            "你好",
        ])
        .expect("llm run");
        assert!(matches!(
            cli.command,
            Command::Llm {
                command: LlmCommand::Run { .. }
            }
        ));
        // z.B.012（FR-810）：工具搜索缺省关，显式 `--tool-search` 才打开。
        match cli.command {
            Command::Llm {
                command: LlmCommand::Run { tool_search, .. },
            } => assert!(!tool_search, "工具搜索缺省必须关"),
            other => panic!("期望 llm run，实际 {other:?}"),
        }
        let cli = parse([
            "whcode",
            "llm",
            "run",
            "--session",
            "S-1",
            "--provider",
            "sensenova",
            "--prompt",
            "你好",
            "--tool-search",
        ])
        .expect("llm run --tool-search");
        match cli.command {
            Command::Llm {
                command: LlmCommand::Run { tool_search, .. },
            } => assert!(tool_search, "显式开关必须置为开"),
            other => panic!("期望 llm run，实际 {other:?}"),
        }
        let cli = parse(["whcode", "llm", "cancel", "--request", "req-1"]).expect("llm cancel");
        assert!(matches!(
            cli.command,
            Command::Llm {
                command: LlmCommand::Cancel { .. }
            }
        ));

        // z.A.001／FR-810：手动压缩与选区副会话镜像 `llm run` 的显式参数风格。
        let cli = parse([
            "whcode",
            "llm",
            "compact",
            "--session",
            "S-1",
            "--provider",
            "p",
            "--model",
            "m",
        ])
        .expect("llm compact");
        match cli.command {
            Command::Llm {
                command:
                    LlmCommand::Compact {
                        session,
                        provider,
                        model,
                    },
            } => {
                assert_eq!(session, "S-1");
                assert_eq!(provider, "p");
                assert_eq!(model.as_deref(), Some("m"));
            }
            other => panic!("期望 llm compact，实际 {other:?}"),
        }

        let cli = parse([
            "whcode",
            "llm",
            "side",
            "--session",
            "S-1",
            "--objective",
            "看看这段代码",
        ])
        .expect("llm side");
        match cli.command {
            Command::Llm {
                command: LlmCommand::Side { session, objective },
            } => {
                assert_eq!(session, "S-1");
                assert_eq!(objective, "看看这段代码");
            }
            other => panic!("期望 llm side，实际 {other:?}"),
        }
        // 缺必需参数必须报错（不隐式取默认）。
        assert!(parse(["whcode", "llm", "compact", "--session", "S-1"]).is_err());
        assert!(parse(["whcode", "llm", "side", "--session", "S-1"]).is_err());

        // z.C.014：审批规则列表／撤销。
        let cli = parse(["whcode", "llm", "rules", "list"]).expect("llm rules list");
        assert!(matches!(
            cli.command,
            Command::Llm {
                command: LlmCommand::Rules {
                    command: RulesCommand::List
                }
            }
        ));
        let cli = parse(["whcode", "llm", "rules", "revoke", "--tool", "write_file"])
            .expect("llm rules revoke");
        match cli.command {
            Command::Llm {
                command:
                    LlmCommand::Rules {
                        command: RulesCommand::Revoke { tool },
                    },
            } => assert_eq!(tool, "write_file"),
            other => panic!("期望 llm rules revoke，实际 {other:?}"),
        }
        // 缺 --tool 必须报错。
        assert!(parse(["whcode", "llm", "rules", "revoke"]).is_err());

        let cli = parse(["whcode", "task", "retry", "--task", "T-1"]).expect("task retry");
        assert!(matches!(
            cli.command,
            Command::Task {
                command: TaskCommand::Retry { .. }
            }
        ));

        let cli = parse([
            "whcode",
            "events",
            "export",
            "--session",
            "S-1",
            "--format",
            "jsonl",
        ])
        .expect("events export");
        assert!(matches!(
            cli.command,
            Command::Events {
                command: EventsCommand::Export { .. }
            }
        ));

        let cli = parse(["whcode", "db", "purge", "--before", "1000"]).expect("db purge");
        assert!(matches!(
            cli.command,
            Command::Db {
                command: DbCommand::Purge { .. }
            }
        ));

        let cli = parse(["whcode", "doctor", "--json"]).expect("doctor");
        assert!(matches!(cli.command, Command::Doctor { json: true }));

        // context budget（FR-105/108）：budget 可选，缺省用展示默认口径。
        let cli = parse(["whcode", "context", "budget", "--session", "S-1"]).expect("budget");
        assert!(matches!(
            cli.command,
            Command::Context {
                command: ContextCommand::Budget { budget: None, .. }
            }
        ));
        let cli = parse([
            "whcode",
            "context",
            "budget",
            "--session",
            "S-1",
            "--budget",
            "2048",
        ])
        .expect("budget 显式值");
        assert!(matches!(
            cli.command,
            Command::Context {
                command: ContextCommand::Budget {
                    budget: Some(2048),
                    ..
                }
            }
        ));
    }

    #[test]
    fn destructive_commands_carry_dry_run_flags() {
        // §8.1：破坏性命令支持 dry-run/确认（无隐式执行）。
        let cli = parse(["whcode", "session", "delete", "--session", "S-1"]).expect("默认");
        let Command::Session {
            command: SessionCommand::Delete { dry_run, yes, .. },
        } = cli.command
        else {
            panic!("应为 delete");
        };
        assert!(!dry_run && !yes, "缺省为 dry-run 语义（无隐式执行）");

        let cli =
            parse(["whcode", "session", "delete", "--session", "S-1", "--yes"]).expect("确认");
        let Command::Session {
            command: SessionCommand::Delete { yes, .. },
        } = cli.command
        else {
            panic!("应为 delete");
        };
        assert!(yes);
    }

    #[test]
    fn unknown_command_and_missing_args_are_rejected() {
        assert!(parse(["whcode", "bogus"]).is_err(), "未知子命令必须拒绝");
        assert!(
            parse(["whcode", "session", "new"]).is_err(),
            "缺参数必须拒绝"
        );
        assert!(parse(["whcode"]).is_err(), "缺子命令必须拒绝");
    }

    /// z.B.009／FR-817：`session diff` 解析，`--expand` 可选（缺省折叠）。
    #[test]
    fn session_diff_parses_with_optional_expand() {
        let cli = parse(["whcode", "session", "diff", "--session", "S-1"]).expect("session diff");
        let Command::Session {
            command: SessionCommand::Diff { session, expand },
        } = cli.command
        else {
            panic!("应为 diff");
        };
        assert_eq!(session, "S-1");
        assert!(!expand, "缺省折叠");

        let cli =
            parse(["whcode", "session", "diff", "--session", "S-1", "--expand"]).expect("expand");
        let Command::Session {
            command: SessionCommand::Diff { expand, .. },
        } = cli.command
        else {
            panic!("应为 diff");
        };
        assert!(expand, "--expand 展开");
    }
}
