//! # 四端能力登记表（单一事实源；FR-619—FR-621、ADR-032、Task 169）
//!
//! 本模块是 CUI／TUI／GUI／Web 四端能力面的**唯一定义**（ADR-032 判据 2）：每条
//! [`SurfaceEntry`] 登记一个稳定 `SurfaceId` 的类别、所需 [`Capability`]、效果类别、
//! 确认与审计要求，以及四端状态 [`Support`]。前端只声明到 `SurfaceId` 的映射
//! （各端 `surface_map`），不得各自定义“支持什么”；`docs/matrices/feature-parity.md`
//! 由登记表校验（Task 171），手工漂移即对等门禁失败。
//!
//! 登记内容以 `docs/matrices/feature-parity.md` 的“对等基线”表为权威，
//! 状态记号映射如下：
//!
//! - 已实现 → [`Support::Implemented`]，锚点为真实函数名或路由（去源码核对）；
//! - 已登记排除 → [`Support::Excluded`]，理由码见 [`ExclusionReason`]（ADR-032 全表）；
//! - 预留 → [`Support::Reserved`]，带里程碑（`M8`、`M3-llm`）；
//! - 本变更新增 → 交付时已同 PR 翻转为已实现（T181 收口，2026-10-24）；
//! - 不适用 → [`Support::NotApplicable`]（判定依据写入条目注释）。
//!
//! 字段约定（登记税的最小化与诚实性）：
//!
//! - `capability` 登记**应用层执行路径实际判定的能力**（`authz::require` 调用点为准）；
//!   尚不经应用层授权的登记面（本地管理、传输、显示配置与预留面）登记占位能力并在
//!   条目注释注明——规则：Read → `SessionRead`、Write → `SessionCreate`、
//!   Destructive → `SessionDelete`（与 `maintenance.rs`“复用 session.delete，不另立
//!   授权口径”一致）。能力扩展（专属 `Capability`）属另一变更，须同 PR 更新本表。
//! - `Excluded` 的 FR／ADR 锚点由 ADR-032 理由码表统一承载（每码一行“锚点”列），
//!   [`Support::Excluded`] 变体只携带理由码。
//! - `audited` 为“是否强制审计”（contracts/app-service.md §2.1）；契约 §2 破坏族
//!   （delete/archive/purge/compact/force-advance）按契约登记为强制审计，现状未及者
//!   由写命令门面（Task 176）补齐。
//!
//! 边界：纯静态数据——无 IO、无线程、无容量累积；不依赖任何前端 crate（分层门禁
//! `test_layering` 强制）。

use std::collections::BTreeSet;

use crate::authz::Capability;

/// 前端标识（`SurfaceEntry::frontends` 的下标语义见 [`FRONTEND_ORDER`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrontendId {
    /// 命令行界面（一次性请求响应，ADR-019）。
    Cui,
    /// 终端界面（视图面，FR-601）。
    Tui,
    /// 原生桌面 GUI（FR-711；动作范围以登记表为准）。
    Gui,
    /// 原生 Web UI（FR-603）。
    Web,
}

impl FrontendId {
    /// 稳定标识（入错误详情与矩阵列名）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cui => "cui",
            Self::Tui => "tui",
            Self::Gui => "gui",
            Self::Web => "web",
        }
    }
}

/// 四端固定顺序：`SurfaceEntry::frontends` 数组按下标对应该顺序。
pub const FRONTEND_ORDER: [FrontendId; 4] = [
    FrontendId::Cui,
    FrontendId::Tui,
    FrontendId::Gui,
    FrontendId::Web,
];

/// 登记面类别：命令面或视图面（视图与“在线可见”为 View）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// 命令面（CLI 子命令、HTTP 写路由、键盘动作）。
    Command,
    /// 视图面（视图快照与在线可见，FR-601／622）。
    View,
}

impl SurfaceKind {
    /// 稳定标识。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::View => "view",
        }
    }
}

/// 效果类别（业务数据效果；仅改呈现状态的主题／语言登记为 Read 并注明）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectClass {
    /// 只读。
    Read,
    /// 写入（业务状态变更，可逆）。
    Write,
    /// 破坏性（不可逆数据删除或替换；契约 §2 确认族）。
    Destructive,
}

impl EffectClass {
    /// 稳定标识。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Destructive => "destructive",
        }
    }
}

/// 确认要求（契约 §2-1：破坏性命令必须 dry-run 或确认）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// 无需确认。
    None,
    /// 先预览（dry-run）后确认（`db restore` 为确认无预览，取最接近值并注释）。
    PreviewConfirm,
    /// 必须携带理由（`spec force-advance` 的 `--reason`，FR-312）。
    ReasonRequired,
}

impl Confirmation {
    /// 稳定标识。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::PreviewConfirm => "preview_confirm",
            Self::ReasonRequired => "reason_required",
        }
    }
}

/// 排除理由码（ADR-032 全表的蛇形码；差异只允许这些理由）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExclusionReason {
    /// GUI 全部写命令（FR-711／ADR-026／ADR-027）。
    GuiReadOnlyV1,
    /// db 维护、font、serve、doctor、bench（FR-507—510、FR-717、ADR-019、ADR-028）。
    CliLocalAdmin,
    /// CUI 无屏幕视图面（FR-602、ADR-019）。
    CuiCommandSurface,
    /// 视图面任务详情只到摘要（FR-103／104、ADR-009）。
    ViewSummaryOnly,
    /// 需要文件路径的命令输出（FR-205、FR-601／711）。
    CommandOutputOnly,
    /// 终端配色由终端模拟器控制（FR-612、ADR-014）。
    CuiNoTheme,
    /// TUI／GUI 视图面，runtime 清单不在其中（FR-601／711）。
    SixViewScope,
    /// CUI 为一次性请求响应，无在线订阅（FR-602）。
    CuiRequestOnly,
    /// GUI v1 以显式刷新为准，禁止定时器重绘（FR-711／714）。
    GuiManualRefresh,
    /// SSH／serve 等独立传输入口（FR-603／607／608）。
    TransportSpecific,
    /// 证书库设置面仅由 Web 提供（FR-626／627、ADR-040 决策 4）。
    WebSettingsOnly,
}

impl ExclusionReason {
    /// 稳定理由码（ADR-032 蛇形）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GuiReadOnlyV1 => "gui_read_only_v1",
            Self::CliLocalAdmin => "cli_local_admin",
            Self::CuiCommandSurface => "cui_command_surface",
            Self::ViewSummaryOnly => "view_summary_only",
            Self::CommandOutputOnly => "command_output_only",
            Self::CuiNoTheme => "cui_no_theme",
            Self::SixViewScope => "six_view_scope",
            Self::CuiRequestOnly => "cui_request_only",
            Self::GuiManualRefresh => "gui_manual_refresh",
            Self::TransportSpecific => "transport_specific",
            Self::WebSettingsOnly => "web_settings_only",
        }
    }
}

/// 单端支持状态（四态判定表，ADR-032；不存在第五种“说不清”）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// 已实现：该端存在到登记能力的可用映射，锚点为真实函数名或路由。
    Implemented {
        /// 前端锚点（函数名或路由）。
        anchor: &'static str,
    },
    /// 已排除：按 ADR-032 登记的理由不提供；FR／ADR 锚点见理由码表。
    Excluded {
        /// 稳定理由码。
        reason: ExclusionReason,
    },
    /// 预留：功能未交付，等待交付里程碑（含本变更内的交付任务号）。
    Reserved {
        /// 里程碑或交付任务号。
        milestone: &'static str,
    },
    /// 不适用：能力不属于该端形态范围（判定依据写入条目注释）。
    NotApplicable,
}

impl Support {
    /// 状态码（`not_supported` 详情的 `state` 字段取值，FR-620）。
    #[must_use]
    pub const fn state_code(self) -> &'static str {
        match self {
            Self::Implemented { .. } => "implemented",
            Self::Excluded { .. } => "excluded",
            Self::Reserved { .. } => "reserved",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// 单条能力登记。
#[derive(Debug, Clone, Copy)]
pub struct SurfaceEntry {
    /// 稳定 SurfaceId（如 `session.delete`、`view.diff`）。
    pub id: &'static str,
    /// 命令面／视图面。
    pub kind: SurfaceKind,
    /// 所需能力（经 `authz::require` 统一判定；占位约定见模块注释）。
    pub capability: Capability,
    /// 效果类别。
    pub effect: EffectClass,
    /// 确认要求。
    pub confirmation: Confirmation,
    /// 是否强制审计（契约 §2.1“是否强制审计”）。
    pub audited: bool,
    /// 四端状态，固定顺序 [Cui, Tui, Gui, Web]（[`FRONTEND_ORDER`]）。
    pub frontends: [Support; 4],
}

impl SurfaceEntry {
    /// 取指定端的状态。
    #[must_use]
    pub fn support(&self, frontend: FrontendId) -> &Support {
        let index = match frontend {
            FrontendId::Cui => 0,
            FrontendId::Tui => 1,
            FrontendId::Gui => 2,
            FrontendId::Web => 3,
        };
        &self.frontends[index]
    }
}

/// 稳定能力白名单（`authz::Capability` 的稳定字符串；新增能力须同 PR 扩展本表）。
const KNOWN_CAPABILITIES: [&str; 21] = [
    "session.create",
    "session.read",
    "session.rename",
    "session.archive",
    "session.plan",
    "session.permission_mode",
    "session.rewind",
    "session.restore",
    "session.delete",
    "task.read",
    "task.retry",
    "task.abort",
    "spec.advance",
    "settings.cert.read",
    "settings.cert.write",
    "approval.rule.read",
    "approval.rule.write",
    "runtime.manage",
    "hook.trust.read",
    "hook.trust.write",
    "workspace.manage",
];

/// ADR-032 理由码全表（排除登记只能引用这些码）。
const ADR032_REASON_CODES: [&str; 11] = [
    "gui_read_only_v1",
    "cli_local_admin",
    "cui_command_surface",
    "view_summary_only",
    "command_output_only",
    "cui_no_theme",
    "six_view_scope",
    "cui_request_only",
    "gui_manual_refresh",
    "transport_specific",
    "web_settings_only",
];

/// MCP 信任命令的四端状态：CUI 已实现，其余三端按本机管理排除。
const MCP_FRONTENDS: [Support; 4] = [
    Support::Implemented {
        anchor: "whcode_bin::mcp_command",
    },
    Support::Excluded {
        reason: ExclusionReason::CliLocalAdmin,
    },
    Support::Excluded {
        reason: ExclusionReason::CliLocalAdmin,
    },
    Support::Excluded {
        reason: ExclusionReason::CliLocalAdmin,
    },
];

/// 构造 MCP 信任命令的 Surface 条目（2026-11-28，CWE-829）；三命令共享同一形状。
const fn mcp_surface(id: &'static str, effect: EffectClass) -> SurfaceEntry {
    SurfaceEntry {
        id,
        kind: SurfaceKind::Command,
        capability: Capability::RuntimeManage,
        effect,
        confirmation: Confirmation::None,
        audited: false,
        frontends: MCP_FRONTENDS,
    }
}

/// 构造工作区配置信任命令的 Surface 条目（ADR-125，2026-12-08）；三命令共享同一形状。
const fn workspace_trust_surface(id: &'static str, effect: EffectClass) -> SurfaceEntry {
    SurfaceEntry {
        id,
        kind: SurfaceKind::Command,
        capability: Capability::RuntimeManage,
        effect,
        confirmation: Confirmation::None,
        audited: false,
        frontends: MCP_FRONTENDS,
    }
}

/// 构造 Hook 信任命令的 Surface 条目（T449／FR-820／ADR-114 修订）；三命令共享
/// 同一形状：只读用 `hook.trust.read`，写用 `hook.trust.write`，写路径留审计。
const fn hook_surface(
    id: &'static str,
    capability: Capability,
    effect: EffectClass,
    audited: bool,
) -> SurfaceEntry {
    SurfaceEntry {
        id,
        kind: SurfaceKind::Command,
        capability,
        effect,
        confirmation: Confirmation::None,
        audited,
        frontends: MCP_FRONTENDS,
    }
}

/// 能力登记表（对等基线逐行落实；对等基线表见 ensure-frontend-parity spec）。
pub const SURFACES: &[SurfaceEntry] = &[
    // ── session（FR-101／102；会话生命周期） ─────────────────────────────
    SurfaceEntry {
        id: "session.new",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（n → SessionNew）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_session_new（ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/new",
            },
        ],
    },
    SurfaceEntry {
        id: "session.list",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                anchor: "GET /api/sessions",
            },
        ],
    },
    SurfaceEntry {
        id: "session.search",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            // TUI：终端列表视图不做内容检索（侧栏检索语义属 GUI/Web，FR-746）。
            Support::NotApplicable,
            // GUI 侧栏内容检索（T319）：经数据源命令 `content_search`，同一权限与片段口径。
            Support::Implemented {
                anchor: "State::content_search（侧栏内容检索）",
            },
            Support::Implemented {
                anchor: "GET /api/search",
            },
        ],
    },
    SurfaceEntry {
        id: "session.show",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                // 2026-12-26：原锚点 `GET /api/status?session=` 随 ADR-131 退役
                // `spec.status` 管理面删除（现 404）；Web 打开会话由会话投影承担。
                anchor: "GET /api/chat/projection?session=",
            },
        ],
    },
    SurfaceEntry {
        id: "session.rename",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRename,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（m → SessionRename）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_session_rename（ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/rename",
            },
        ],
    },
    // 会话 cwd 切换（T466／FR-836／z.D.111）：`None` 或空＝项目主目录；非空须是工作区
    // 内受管 worktree 相对路径（`worktree::validate_session_cwd` 裁决，越界拒绝）。
    SurfaceEntry {
        id: "session.cwd",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRename,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session cwd --session --path（whcode_app::session::set_cwd）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 契约 §2-1 破坏族：archive 须预览→确认并写审计（ADR-038，2026-10-25 补齐）。
    // 四端同口径：CUI 默认 dry-run／`--yes` 执行；TUI `A` 先预览再按 y；Web
    // `/api/sessions/archive` 缺 `confirm` 只预览；GUI 只读排除。审计由 store
    // `set_archived` 在同一事务写 `session_archive`（可逆标记，重复请求同样留痕）。
    SurfaceEntry {
        id: "session.archive",
        kind: SurfaceKind::Command,
        capability: Capability::SessionArchive,
        effect: EffectClass::Write,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::request_confirm（A → SessionArchive 预览→确认）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_session_archive（预览→确认，ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/archive",
            },
        ],
    },
    SurfaceEntry {
        id: "session.delete",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command",
            },
            Support::Implemented {
                anchor: "LoopCore::request_confirm（d → SessionDelete 预览→确认）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_session_delete（预览→确认，ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/delete",
            },
        ],
    },
    // 应用层 switch_session 已交付（FR-102）；T390 CUI 接线，TUI/GUI/Web 随
    // ADR-089 批次跟进。
    SurfaceEntry {
        id: "session.switch",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::session_command（SessionCommand::Switch）",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（j/k 选择经 build_snapshot 有界加载，FR-102）",
            },
            Support::Implemented {
                anchor: "State::prepare（会话选择经 build_snapshot 有界加载，FR-102）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/switch",
            },
        ],
    },
    // ── task（FR-103／104、FR-401／408） ────────────────────────────────
    SurfaceEntry {
        id: "task.list",
        kind: SurfaceKind::Command,
        capability: Capability::TaskRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::task_command",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "GET /api/tasks?session=",
            },
        ],
    },
    SurfaceEntry {
        id: "task.overview",
        kind: SurfaceKind::Command,
        capability: Capability::TaskRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::task_command",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "GET /api/tasks",
            },
        ],
    },
    // 视图面任务详情只到摘要（VIEW_SUMMARY_ONLY）；CUI 保留五类深查。
    SurfaceEntry {
        id: "task.show",
        kind: SurfaceKind::Command,
        capability: Capability::TaskRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::task_command",
            },
            Support::Excluded {
                reason: ExclusionReason::ViewSummaryOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::ViewSummaryOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::ViewSummaryOnly,
            },
        ],
    },
    SurfaceEntry {
        id: "task.retry",
        kind: SurfaceKind::Command,
        capability: Capability::TaskRetry,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::task_command",
            },
            Support::Implemented {
                anchor: "LoopCore::task_action（R → TaskRetry）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_task_retry（ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/tasks/retry",
            },
        ],
    },
    SurfaceEntry {
        id: "task.abort",
        kind: SurfaceKind::Command,
        capability: Capability::TaskAbort,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::task_command",
            },
            Support::Implemented {
                anchor: "LoopCore::task_action（X → TaskAbort）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_task_abort（ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/tasks/abort",
            },
        ],
    },
    // ── context（FR-105／108；load_context 判 SessionRead） ─────────────
    SurfaceEntry {
        id: "context.budget",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "context_command（context budget）",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Context）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Context）",
            },
            Support::Implemented {
                anchor: "GET /api/context?session=&budget=",
            },
        ],
    },
    // ── events（FR-202／205；events_export 判 SessionRead） ─────────────
    SurfaceEntry {
        id: "events.list",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::events_command",
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Events）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Events）",
            },
            Support::Implemented {
                anchor: "GET /api/events",
            },
        ],
    },
    SurfaceEntry {
        id: "events.export",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::events_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CommandOutputOnly,
            },
            // ADR-092／FR-800 批 3：GUI 以有界文本呈现＋手动保存（无保存对话框依赖）。
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::EventsExport，ADR-092）",
            },
            Support::Implemented {
                anchor: "GET /api/events/export?format=json|jsonl",
            },
        ],
    },
    // 单事件接口已交付（app::show_event，T390）：CUI 已接线；TUI/GUI/Web 随
    // ADR-089 批次跟进（GUI 读面按 FR-711 v1 排除，见 ADR-089 复审项）。
    SurfaceEntry {
        id: "events.show",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::events_command（EventsCommand::Show）",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（e → ViewSource::event_detail）",
            },
            Support::Implemented {
                anchor: "events_body／detail_panel（e → ViewSource::event_detail，ADR-091）",
            },
            Support::Implemented {
                anchor: "GET /api/events/show?id=",
            },
        ],
    },
    // ── db（FR-507—510；维护大类复用 session.delete 能力，maintenance.rs） ─
    SurfaceEntry {
        id: "db.purge",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Implemented {
                anchor: "LoopCore::request_confirm（p → Purge 预览→确认）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_purge（预览→确认，ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/purge",
            },
        ],
    },
    SurfaceEntry {
        id: "db.stats",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "db.check",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "db.compact",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "db.archive",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // restore 确认无预览（--yes 必填）；PreviewConfirm 为三值枚举的最接近登记。
    SurfaceEntry {
        id: "db.restore",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "db.checkpoint",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "db.explain",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::db_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // ── webhook（P6.4／FR-788／ADR-079） ───────────────────────────────
    // 出站投递只在显式命令内发生（无后台循环，NFR-211）；端点来自工作区配置，
    // 未配置＝零端点＝零请求。三端不适用：本命令是 CLI 本地管理面（CliLocalAdmin）。
    SurfaceEntry {
        id: "webhook.status",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::webhook_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "webhook.deliver",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::webhook_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // ── llm（FR-201—208；T167 接线：CUI／Web 已实现，TUI 预留，GUI 只读排除） ──
    SurfaceEntry {
        id: "llm.run",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::llm_command（LlmCommand::Run → whcode_app::turn::run_turn，FR-718）",
            },
            Support::Implemented {
                anchor: "TuiAction::LlmRun（剖面名→提示词两步输入 → llm_provider::TuiLlmExecutor::run）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::submit_chat（对话视图，ADR-056；模型与思考档位经 model_catalogue 选择，T469）",
            },
            Support::Implemented {
                anchor: "POST /api/llm/run（handle_request_with_llm → whcode_app::turn::run_turn，FR-718）",
            },
        ],
    },
    // ── sdk（FR-778／T294／ADR-071：出进程 stdio JSON-RPC；机器面，非四端交互面） ──
    SurfaceEntry {
        id: "sdk.serve",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::sdk_exit（Command::Sdk → crate::sdk::run_sdk_server，ADR-071）",
            },
            Support::NotApplicable,
            Support::NotApplicable,
            Support::NotApplicable,
        ],
    },
    // ACP automation-only 服务端（FR-789／ADR-081）：审批由规则表 fail-closed 决策，
    // session/request_permission 永不发出；机器面同 sdk.serve，三端交互面不承载。
    SurfaceEntry {
        id: "acp.serve",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::acp_exit（Command::Acp → crate::acp::run_acp_server，ADR-081）",
            },
            Support::NotApplicable,
            Support::NotApplicable,
            Support::NotApplicable,
        ],
    },
    SurfaceEntry {
        id: "llm.cancel",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::llm_command（LlmCommand::Cancel → whcode_app::llm::cancel）",
            },
            Support::Implemented {
                anchor: "TuiAction::LlmCancel（请求 ID 输入 → llm_provider::TuiLlmExecutor::cancel）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::cancel_chat（ADR-056）",
            },
            Support::Implemented {
                anchor: "POST /api/llm/cancel（handle_request_with_llm）",
            },
        ],
    },
    // 手动压缩（z.A.001／FR-810／4.2.0 `compact` 意图）：与 Web 意图分派同一应用原语
    // （`whcode_app::compaction::compact_now`），三事件 manual=true，摘要失败回退结构折叠。
    SurfaceEntry {
        id: "llm.compact",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::llm_command（LlmCommand::Compact → whcode_app::compaction::compact_now）",
            },
            Support::Implemented {
                anchor: "whcode_tui::ChatState::chat_submit（/compact、/compress 后台执行 → ChatExecutor::compact）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::update（/compact、/compress 输入拦截 → GuiLlmExecutor::compact，后台 oneshot）",
            },
            Support::Implemented {
                anchor: "POST /api/llm/run 意图分派（serve_intent_dispatch → whcode_app::compaction::compact_now）",
            },
        ],
    },
    // 选区副会话（z.A.001／FR-810／4.2.0 `side` 意图）：父链落迁移 v51
    // `sessions.parent_session_id`，选区正文作为副会话首条用户消息。
    SurfaceEntry {
        id: "llm.side",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::llm_command（LlmCommand::Side → whcode_app::session::new_side_session）",
            },
            Support::Implemented {
                anchor: "whcode_tui::ChatState::chat_submit（/side、/btw 后台新建 → ChatExecutor::side_session）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::update（/side、/btw 输入拦截 → GuiLlmExecutor::side_session，后台 oneshot）",
            },
            Support::Implemented {
                anchor: "POST /api/llm/run 意图分派（serve_intent_dispatch → whcode_app::session::new_side_session）",
            },
        ],
    },
    // 模型目录（T286／FR-773／ADR-031 修订）：Web 对话页选择器与 badge 的只读数据源；
    // CUI 无视图面（命令面按 ADR-032 排除），TUI／GUI 未排期。
    SurfaceEntry {
        id: "llm.models",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（M → LlmExecutor::model_summary）",
            },
            Support::Implemented {
                anchor: "chat_panel（Message::ShowModels → GuiLlmExecutor::model_summary）",
            },
            Support::Implemented {
                anchor: "GET /api/llm/models",
            },
        ],
    },
    // ── 显示配置（FR-612／615／618／713；仅改呈现状态，不改业务数据） ─────
    SurfaceEntry {
        id: "theme.switch",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiNoTheme,
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（t → CycleTheme）",
            },
            Support::Implemented {
                anchor: "handle_event（t → CycleTheme）",
            },
            Support::Implemented {
                anchor: "data-theme + #theme-select（app.js）",
            },
        ],
    },
    SurfaceEntry {
        id: "locale",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::dispatch_code（detect_locale）",
            },
            Support::Implemented {
                anchor: "RunOptions::texts（I18n）",
            },
            Support::Implemented {
                anchor: "RunOptions::texts（I18n）",
            },
            Support::Implemented {
                anchor: "GET /api/i18n",
            },
        ],
    },
    // ── 证书库设置（FR-626／627、ADR-040 决策 4；设置面仅 Web 提供） ─────────
    // 读面：状态、CA 下载与连通性校验；视图类别（设置页），视图之外。
    // 写面：档位、根证书与服务端证书变更；降档（入站 off／空内置根／外部私钥）须确认，
    // 成功变更写 `tls_config_change` 审计（`whcode-app::cert`）。
    SurfaceEntry {
        id: "settings.cert.read",
        kind: SurfaceKind::View,
        capability: Capability::SettingsCertRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::WebSettingsOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::WebSettingsOnly,
            },
            // ADR-092／FR-800 批 3（ADR-040 决策 4 修订）：GUI 高级面板按需读证书状态（不含私钥）。
            Support::Implemented {
                anchor: "whcode_gui::State::refresh_panels（ViewSource::tls_status）",
            },
            Support::Implemented {
                anchor: "GET /api/certs（/api/certs/ca、/api/certs/server、POST /api/certs/verify）",
            },
        ],
    },
    SurfaceEntry {
        id: "settings.cert.write",
        kind: SurfaceKind::Command,
        capability: Capability::SettingsCertWrite,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::WebSettingsOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::WebSettingsOnly,
            },
            // ADR-092／FR-800 批 3：GUI 证书面经门面写（降档确认＋审计，私钥不回显）。
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::CertWrite，ADR-092）",
            },
            Support::Implemented {
                anchor: "POST /api/certs/modes｜/api/certs/ca｜/api/certs/ca/reset｜\
                         /api/certs/server｜/api/certs/server/self-signed",
            },
        ],
    },
    // ── font（FR-717、ADR-028；本机资源，不触库） ───────────────────────
    SurfaceEntry {
        id: "font.install",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::PreviewConfirm,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::font_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "font.status",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::font_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "font.uninstall",
        kind: SurfaceKind::Command,
        capability: Capability::SessionDelete,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::font_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 斜杠命令目录（z.M.083／FR-815）：只读列出与 GUI／TUI／Web 的 `/` 候选面板
    // 同源的共享目录（纯静态清单，不触库、不执行命令）；其余三端按本机管理排除，
    // 复用既有读能力 session.read（与 db.stats／font.status 同口径），不新增能力。
    SurfaceEntry {
        id: "slash.list",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::slash_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // ── 装配与诊断入口（serve 为传输入口，ADR-019／ADR-023） ─────────────
    SurfaceEntry {
        id: "serve",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode_bin::serve::serve_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "doctor",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode_bin::doctor",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // ── mcp（2026-11-28，CWE-829）：工作区信任清单，四端仅 CUI 提供 ─────────
    mcp_surface("mcp.trust", EffectClass::Write),
    mcp_surface("mcp.untrust", EffectClass::Write),
    mcp_surface("mcp.status", EffectClass::Read),
    mcp_surface("mcp.auth.login", EffectClass::Write),
    mcp_surface("mcp.auth.status", EffectClass::Read),
    mcp_surface("mcp.auth.clear", EffectClass::Write),
    // ── workspace trust（ADR-125）：profiles／lsp／webhooks／shell 配置信任清单，
    //    四端仅 CUI 提供 ───────────────────────────────────────────────────────
    workspace_trust_surface("trust.grant", EffectClass::Write),
    workspace_trust_surface("trust.revoke", EffectClass::Write),
    workspace_trust_surface("trust.status", EffectClass::Read),
    // ── hook（T449／FR-820／ADR-114 修订）：Hook 信任清单，四端仅 CUI 提供 ───
    hook_surface(
        "hook.list",
        Capability::HookTrustRead,
        EffectClass::Read,
        false,
    ),
    hook_surface(
        "hook.trust",
        Capability::HookTrustWrite,
        EffectClass::Write,
        true,
    ),
    hook_surface(
        "hook.revoke",
        Capability::HookTrustWrite,
        EffectClass::Write,
        true,
    ),
    // ADR-120：运行某事件已信任的匹配 Hook（受限子进程执行）——读信任清单门、
    // 执行属副作用、每次写审计（手动触发入口；自动分派接线登记为不排期缺口）。
    hook_surface(
        "hook.run",
        Capability::HookTrustRead,
        EffectClass::Write,
        true,
    ),
    // ── 定时任务（T450／FR-821／ADR-106） ─────────────────────────────────
    // 只读列出工作区库中的自动化任务及其运行态；调度器无后台轮询，本命令纯读。
    // CUI 提供该命令面、Web 提供只读端点（GET /api/automation，T450 同批接线）；
    // 其余两端按本机管理排除；复用既有读能力
    // session.read（与 db.stats／font.status 等本机只读面同口径），不新增能力。
    SurfaceEntry {
        id: "automation.list",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "cui_dispatch::automation_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Implemented {
                anchor: "GET /api/automation",
            },
        ],
    },
    // 子代理内置模型覆盖（T470／FR-840）：用户级配置目录（工作区之外，仓库作者
    // 不可控，ADR-125 同类），只读列出三态与 `--reset` 恢复默认。
    SurfaceEntry {
        id: "subagent.models",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode_bin::subagent_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Implemented {
                anchor: "whcode_gui 设置面板“子代理模型覆盖”（刷新三态／恢复默认／逐行编辑）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 远程项目注册表（T467／ADR-127）：用户级配置目录的只读列举；项目行与通道接线未取得，
    // GUI／TUI／Web 按局部管理面排除，待项目行批次再翻转。
    SurfaceEntry {
        id: "remote.projects",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode_bin::remote_command（remote projects，ADR-127）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    SurfaceEntry {
        id: "bench",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode_bin::bench_command",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 应用生命周期动作（q 退出）：非业务命令，登记以承载 TUI／GUI 动作清单；
    // CUI 为一次性请求响应（无退出动作），Web 由浏览器标签页生命周期承载。
    SurfaceEntry {
        id: "app.quit",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::NotApplicable,
            Support::Implemented {
                anchor: "TuiState（q 键退出）",
            },
            Support::Implemented {
                anchor: "handle_event（q/Esc → Quit）",
            },
            Support::NotApplicable,
        ],
    },
    // 独立传输入口（TRANSPORT_SPECIFIC，FR-607／608）：不属于四端对等判定，
    // 四端均不适用。
    SurfaceEntry {
        id: "ssh.transport",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::NotApplicable,
            Support::NotApplicable,
            Support::NotApplicable,
            Support::NotApplicable,
        ],
    },
    // ── 视图面（FR-601／622；视图 + 在线可见；CUI 按 CUI_COMMAND_SURFACE 排除） ──
    SurfaceEntry {
        id: "view.sessions",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Sessions）",
            },
            Support::Implemented {
                anchor: "GET /api/sessions",
            },
        ],
    },
    SurfaceEntry {
        id: "view.tasks",
        kind: SurfaceKind::View,
        capability: Capability::TaskRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Tasks）",
            },
            Support::Implemented {
                anchor: "GET /api/tasks",
            },
        ],
    },
    SurfaceEntry {
        id: "view.context",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Context）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Context）",
            },
            Support::Implemented {
                anchor: "GET /api/context?session=&budget=",
            },
        ],
    },
    SurfaceEntry {
        id: "view.events",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Events）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Events）",
            },
            Support::Implemented {
                anchor: "GET /api/events",
            },
        ],
    },
    SurfaceEntry {
        id: "view.diff",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Diff）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Diff）",
            },
            Support::Implemented {
                anchor: "GET /api/diff?session=",
            },
        ],
    },
    // 工作区文件只读预览（T446／FR-817 G3-03）：GUI 候选面板与 `GET /api/preview` 同源；
    // 文本直接展示，二进制（图片/Office/PDF）委托系统默认应用打开，桌面端不内嵌 WebView
    // （ADR-026）。CUI 命令面无此视图；TUI 不在六视图面内。
    SurfaceEntry {
        id: "view.preview",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::open_panels（文件预览候选）",
            },
            Support::Implemented {
                anchor: "GET /api/preview?path=",
            },
        ],
    },
    SurfaceEntry {
        id: "view.chat",
        kind: SurfaceKind::View,
        capability: Capability::SessionCreate,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Implemented {
                anchor: "LoopCore::prepare（ViewId::Chat）",
            },
            Support::Implemented {
                anchor: "State::prepare（ViewId::Chat）",
            },
            Support::Implemented {
                anchor: "POST /api/llm/run（Web 的对话面即 llm API）",
            },
        ],
    },
    // 在线可见（其他端更改；FR-605／624）：Web 经 WebSocket 推送；TUI 低频游标检查
    // （T178 已交付）；GUI 显式刷新（FR-711／714）。
    SurfaceEntry {
        id: "view.checkpoints",
        kind: SurfaceKind::View,
        capability: Capability::TaskRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "State::open_checkpoints（Tasks 视图内嵌）",
            },
            Support::Implemented {
                anchor: "GET /api/checkpoints?task=",
            },
        ],
    },
    SurfaceEntry {
        id: "view.changes",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiRequestOnly,
            },
            Support::Implemented {
                anchor: "LoopCore::on_idle（≥1000 ms 游标检查，推进才重绘）",
            },
            // ADR-092／FR-800：r 键显式刷新是 view.changes 的真实 GUI 锚点，
            // 由排除正名为已实现；FR-714 禁止周期定时器不变（仍无自动刷新）。
            Support::Implemented {
                anchor: "GuiAction::Refresh（r 键显式刷新，无定时器，ADR-092）",
            },
            Support::Implemented { anchor: "GET /ws" },
        ],
    },
    // ── B4 高级面板（T258／T259、FR-749／750／751） ─────────────────────
    // 只读面板：子代理运行、技能库、MCP 状态。数据来自准备阶段（事件窗口／文件扫描），
    // 不 spawn 进程、不联网；CUI 与固定视图之外，不提供。
    SurfaceEntry {
        id: "settings.subagents",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::open_panels",
            },
            Support::Implemented {
                anchor: "GET /api/subagents",
            },
        ],
    },
    SurfaceEntry {
        id: "settings.skills",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::open_panels",
            },
            Support::Implemented {
                anchor: "GET /api/skills",
            },
        ],
    },
    SurfaceEntry {
        id: "settings.mcp",
        kind: SurfaceKind::View,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::open_panels",
            },
            Support::Implemented {
                anchor: "GET /api/mcp",
            },
        ],
    },
    // 权限规则设置：读面 + 手写/撤销。撤销与写入都写 `permission_change` 审计
    // （审计失败阻断变更），与 T255／ADR-064 的“记住规则”同门面。
    SurfaceEntry {
        id: "settings.rules.read",
        kind: SurfaceKind::View,
        capability: Capability::ApprovalRuleRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            // z.C.014：`settings.rules.read` 为视图面，CUI 按 CUI_COMMAND_SURFACE 排除；
            // CUI 的等价读能力以命令形式 `llm rules list` 提供（不伪装成视图）。
            Support::Excluded {
                reason: ExclusionReason::CuiCommandSurface,
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::open_panels",
            },
            Support::Implemented {
                anchor: "GET /api/approvals/rules",
            },
        ],
    },
    SurfaceEntry {
        id: "settings.rules.write",
        kind: SurfaceKind::Command,
        capability: Capability::ApprovalRuleWrite,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: true,
        frontends: [
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            // ADR-092／FR-800 批 3：GUI 高级面板写入审批规则（审计由 app 落表）。
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::ApprovalRuleWrite，ADR-092）",
            },
            Support::Implemented {
                anchor: "POST /api/approvals/rules",
            },
        ],
    },
    SurfaceEntry {
        id: "settings.rules.revoke",
        kind: SurfaceKind::Command,
        capability: Capability::ApprovalRuleWrite,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: true,
        frontends: [
            // z.C.014（2026-12-26）：CUI `llm rules revoke` 暴露规则撤销（与 Web/GUI 同源）。
            Support::Implemented {
                anchor: "cui_dispatch::llm_command（LlmCommand::Rules::Revoke → whcode_app::approval_rules::revoke_rule）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Implemented {
                anchor: "whcode_gui::State::revoke_rule",
            },
            Support::Implemented {
                anchor: "POST /api/approvals/rules/revoke",
            },
        ],
    },
    // 会话分享（T261／FR-752；T474／FR-844）：本地脱敏导出文件（只读库＋写盘，无上传/联网）。
    // CUI、GUI 与 Web 均为预检→令牌导出两段式；TUI 按本机管理面排除。
    SurfaceEntry {
        id: "session.share",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::PreviewConfirm,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session share --session --out",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Implemented {
                anchor: "whcode_gui 顶栏分享（预检→确认，工作区内路径）",
            },
            Support::Implemented {
                anchor: "whcode_web POST /api/sessions/share/plan|export（预检→令牌导出，工作区内相对路径）",
            },
        ],
    },
    // 会话分叉（T282／FR-769／ADR-065）：在 turn 结束边界创建新会话并复制对话历史前缀。
    // 会话分叉（T282／FR-769／ADR-065）：在 turn 结束边界创建新会话并复制对话历史前缀。
    // GUI 按面登记表排除（写命令，FR-711）；TUI 随 T392 跟进；Web 已随 T391 接线。
    SurfaceEntry {
        id: "session.fork",
        kind: SurfaceKind::Command,
        capability: Capability::SessionCreate,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session fork --session --at-seq",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（F → FrontendCommand::SessionFork）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::SessionFork，ADR-056 批 4）",
            },
            Support::Implemented {
                anchor: "POST /api/sessions/fork",
            },
        ],
    },
    // 对话剪枝（T288／FR-775／ADR-068）：只落边界、不删事件；用户即决策者。
    // TUI/GUI 随 T392/T393 跟进；Web 已接线（T288 批次）。
    SurfaceEntry {
        id: "session.rewind",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRewind,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session rewind --session --to-seq",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（W → FrontendCommand::SessionRewind）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::SessionRewind，ADR-056 批 4）",
            },
            Support::Implemented {
                anchor: "GET/POST /api/rewind（app::current_rewind／rewind_session）",
            },
        ],
    },
    // 差异视图命令面（z.B.009／FR-817）：CUI 以命令提供折叠 unified diff；TUI／GUI／Web
    // 走 `view.diff` 视图面，故该命令面对这三端排除（命令输出面）。
    SurfaceEntry {
        id: "session.diff",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session diff --session --expand",
            },
            Support::Excluded {
                reason: ExclusionReason::CommandOutputOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::CommandOutputOnly,
            },
            Support::Excluded {
                reason: ExclusionReason::CommandOutputOnly,
            },
        ],
    },
    // 文件前像恢复（T289／FR-776／ADR-068）：破坏族——预览→确认→审计；
    // CUI 写面已交付；Web 随 T391 接线（预览→确认两段式）；TUI/GUI 随 T392/T393。
    SurfaceEntry {
        id: "session.restore",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRestore,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "whcode session restore --session --exec-id（默认 dry-run，--yes 执行）",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（V → SessionRestore 预览→确认）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::SessionRestore 预览→确认，ADR-056 批 4）",
            },
            Support::Implemented {
                anchor: "POST /api/preimages/restore",
            },
        ],
    },
    // 计划模式切换（T287／FR-774／ADR-067）：软引导状态，不产生门禁效力；
    // 用户即决策者（不经审批），仍落 `PlanModeChanged`（source=user）。
    SurfaceEntry {
        id: "session.plan",
        kind: SurfaceKind::Command,
        capability: Capability::SessionPlan,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session plan --session --off",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（P → FrontendCommand::SessionPlanSet）",
            },
            Support::Implemented {
                anchor: "whcode_gui::State::op_confirm（OpMode::SessionPlanSet，ADR-056 批 4）",
            },
            Support::Implemented {
                anchor: "GET/POST /api/plan（app::current_plan／set_plan）",
            },
        ],
    },
    // 权限模式切换（T442／FR-813／ADR-064 修订）：`yolo` 自动批准 `ask` 规则、
    // `deny` 仍拒绝，仍成对审计、可撤销；模型无切换工具。
    SurfaceEntry {
        id: "session.permission_mode",
        kind: SurfaceKind::Command,
        capability: Capability::SessionPermissionMode,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session permission-mode --session [--mode ask|yolo]",
            },
            // 与 MCP／Hook 信任同口径：安全类本地管理命令仅 CUI 提供（ADR-032 理由码）；
            // 模式本身在审批闸门对所有端生效。
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（K → FrontendCommand::SessionPermissionModeSet）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Implemented {
                anchor: "GET/POST /api/permission-mode（app::current_permission_mode／set_permission_mode）",
            },
        ],
    },
    // 会话目标（T447／FR-818）：`/goal`／`/target` 设置或替换，`/goal resume` 恢复；
    // 目标由会话运行时拥有，log-only `GoalChanged` 可重放。CUI／GUI／Web 已接线；
    // TUI 目标面板不在六视图面内（按 ADR-032 排除）。
    SurfaceEntry {
        id: "session.goal",
        kind: SurfaceKind::Command,
        capability: Capability::SessionPlan,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session goal --session --text|--resume",
            },
            Support::Excluded {
                reason: ExclusionReason::SixViewScope,
            },
            Support::Implemented {
                anchor: "whcode_gui::handle_goal_input（/goal／/target；运行中入队保序）",
            },
            Support::Implemented {
                anchor: "GET/POST /api/goal（app::current_goal／set_goal／resume_goal）",
            },
        ],
    },
    // 受管 worktree 清单（T466／FR-836）：只读列出并分类（主检出／受管／遗留／根外）；
    // CUI 经 gitbash 运行时执行 `git worktree list --porcelain`；其余三端待设置页，
    // 按本机管理命令口径排除（与 MCP／Hook 信任清单同形）。
    SurfaceEntry {
        id: "worktree.list",
        kind: SurfaceKind::Command,
        capability: Capability::SessionRead,
        effect: EffectClass::Read,
        confirmation: Confirmation::None,
        audited: false,
        frontends: [
            Support::Implemented {
                anchor: "whcode session worktrees（git worktree list --porcelain）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 受管 worktree 创建（T466／FR-836）：写面——默认预览，`--yes` 执行并审计；
    // 目录名必须是单个普通分量，目标已存在即拒绝。
    SurfaceEntry {
        id: "worktree.add",
        kind: SurfaceKind::Command,
        capability: Capability::WorkspaceManage,
        effect: EffectClass::Write,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "whcode session worktree-add <name>（默认预览，--yes 执行）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 受管 worktree 删除（T466／FR-836）：破坏族——默认预览，`--yes` 执行并审计；
    // 只允许删除受管根内的非主条目（锁定条目拒绝）。
    SurfaceEntry {
        id: "worktree.remove",
        kind: SurfaceKind::Command,
        capability: Capability::WorkspaceManage,
        effect: EffectClass::Destructive,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "whcode session worktree-remove --path（默认预览，--yes 执行）",
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
            Support::Excluded {
                reason: ExclusionReason::CliLocalAdmin,
            },
        ],
    },
    // 工作区 Git 暂存（T465／FR-835）：四端写面——路径经工作区相对校验，审计先于执行。
    // CUI 为命令面（`git-stage`），TUI 为 Diff 视图内 `g`／`G` 输入路径。
    SurfaceEntry {
        id: "workspace.git.stage",
        kind: SurfaceKind::Command,
        capability: Capability::WorkspaceManage,
        effect: EffectClass::Write,
        confirmation: Confirmation::None,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "whcode session git-stage --path（--unstage 取消暂存）",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（g／G → GitStage，路径输入）",
            },
            Support::Implemented {
                anchor: "whcode_gui::git_panel（暂存／取消暂存→git_stage）",
            },
            Support::Implemented {
                anchor: "POST /api/workspace/git/stage",
            },
        ],
    },
    // 工作区 Git 提交（T465／FR-835）：四端写面——说明校验后进入确认态，确认才提交；
    // 审计先于执行，提交说明只记长度不记正文。
    SurfaceEntry {
        id: "workspace.git.commit",
        kind: SurfaceKind::Command,
        capability: Capability::WorkspaceManage,
        effect: EffectClass::Write,
        confirmation: Confirmation::PreviewConfirm,
        audited: true,
        frontends: [
            Support::Implemented {
                anchor: "whcode session git-commit --message（默认预览，--yes 执行）",
            },
            Support::Implemented {
                anchor: "LoopCore::on_key_normal（c → GitCommit 确认，y 执行）",
            },
            Support::Implemented {
                anchor: "whcode_gui::git_panel（提交说明→确认→git_commit）",
            },
            Support::Implemented {
                anchor: "POST /api/workspace/git/commit（confirm=false 只预览）",
            },
        ],
    },
];

/// 按 SurfaceId 查找登记条目。
#[must_use]
pub fn find(id: &str) -> Option<&'static SurfaceEntry> {
    SURFACES.iter().find(|entry| entry.id == id)
}

/// 全量校验登记表：返回全部违例文本（空即通过）。
///
/// 检查项（Task 169.3）：SurfaceId 唯一且非空；能力在稳定能力白名单内；
/// 已实现必有前端锚点；已排除必有 ADR-032 理由码；预留必有非空里程碑；
/// 视图条目不得在 CUI 标记已实现（`CUI_COMMAND_SURFACE`）；视图条目至少被一个
/// 视图面端（TUI／GUI／Web）实现（孤儿视图条目即失败）。
#[must_use]
pub fn validate_entries(entries: &[SurfaceEntry]) -> Vec<String> {
    let mut violations = Vec::new();
    if entries.is_empty() {
        violations.push("登记表为空：至少登记一条 Surface（FR-619）".to_string());
        return violations;
    }
    let mut seen = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let label = if entry.id.is_empty() {
            format!("第 {index} 条（id 为空）")
        } else {
            entry.id.to_string()
        };
        if entry.id.is_empty() {
            violations.push(format!(
                "第 {index} 条 SurfaceId 为空（FR-619：稳定唯一标识）"
            ));
        }
        if !seen.insert(entry.id) {
            violations.push(format!("SurfaceId 重复：{}（登记表必须唯一）", entry.id));
        }
        if !KNOWN_CAPABILITIES.contains(&entry.capability.as_str()) {
            violations.push(format!(
                "{label} 能力 {} 不在稳定能力白名单（authz::Capability；新增能力须同 PR 扩展）",
                entry.capability.as_str()
            ));
        }
        for (frontend, support) in FRONTEND_ORDER.iter().zip(entry.frontends.iter()) {
            match *support {
                Support::Implemented { anchor } => {
                    if anchor.is_empty() {
                        violations.push(format!(
                            "{label} 在 {} 已实现但缺前端锚点（函数名或路由）",
                            frontend.as_str()
                        ));
                    }
                }
                Support::Excluded { reason } => {
                    if !ADR032_REASON_CODES.contains(&reason.as_str()) {
                        violations.push(format!(
                            "{label} 在 {} 的排除理由码 {} 不在 ADR-032 码表",
                            frontend.as_str(),
                            reason.as_str()
                        ));
                    }
                }
                Support::Reserved { milestone } => {
                    if milestone.is_empty() {
                        violations.push(format!(
                            "{label} 在 {} 预留但缺里程碑（ADR-032）",
                            frontend.as_str()
                        ));
                    }
                }
                Support::NotApplicable => {}
            }
        }
        if entry.kind == SurfaceKind::View {
            if matches!(entry.frontends[0], Support::Implemented { .. }) {
                violations.push(format!(
                    "{label} 为视图条目，CUI 不得标记已实现（CUI_COMMAND_SURFACE）"
                ));
            }
            let viewable = entry.frontends[1..4]
                .iter()
                .any(|support| matches!(support, Support::Implemented { .. }));
            if !viewable {
                violations.push(format!(
                    "{label} 为孤儿视图条目：TUI／GUI／Web 均未实现（FR-622）"
                ));
            }
        }
    }
    violations
}

/// 校验登记表 [`SURFACES`]：通过返回 `Ok(())`，否则返回全部违例。
///
/// # Errors
///
/// 登记表存在违例（重复 ID、缺锚点、缺里程碑等）时返回违例文本列表。
pub fn validate() -> Result<(), Vec<String>> {
    let violations = validate_entries(SURFACES);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_entry(id: &'static str) -> SurfaceEntry {
        SurfaceEntry {
            id,
            kind: SurfaceKind::Command,
            capability: Capability::SessionRead,
            effect: EffectClass::Read,
            confirmation: Confirmation::None,
            audited: false,
            frontends: [
                Support::Implemented {
                    anchor: "anchor-cui",
                },
                Support::Implemented {
                    anchor: "anchor-tui",
                },
                Support::Implemented {
                    anchor: "anchor-gui",
                },
                Support::Implemented {
                    anchor: "anchor-web",
                },
            ],
        }
    }

    #[test]
    fn registry_passes_validation() {
        assert_eq!(validate(), Ok(()), "登记表必须全量通过不变量校验");
    }

    #[test]
    fn registry_is_nonempty_and_ids_are_unique() {
        assert!(!SURFACES.is_empty());
        let ids: BTreeSet<&str> = SURFACES.iter().map(|entry| entry.id).collect();
        assert_eq!(ids.len(), SURFACES.len(), "SurfaceId 必须唯一");
        assert!(ids.iter().all(|id| !id.is_empty()));
    }

    /// 稳定能力白名单与 `authz::Capability` 一一对齐（ADR-040 决策 4：`settings.cert.read`
    /// ／`settings.cert.write` 已入白名单，供 Task 7 的登记条目引用）。
    #[test]
    fn known_capability_whitelist_matches_capability_enum() {
        let all = [
            Capability::SessionCreate,
            Capability::SessionRead,
            Capability::SessionRename,
            Capability::SessionArchive,
            Capability::SessionPlan,
            Capability::SessionPermissionMode,
            Capability::SessionRewind,
            Capability::SessionRestore,
            Capability::SessionDelete,
            Capability::TaskRead,
            Capability::TaskRetry,
            Capability::TaskAbort,
            Capability::SpecAdvance,
            Capability::SettingsCertRead,
            Capability::SettingsCertWrite,
            Capability::ApprovalRuleRead,
            Capability::ApprovalRuleWrite,
            Capability::RuntimeManage,
            Capability::HookTrustRead,
            Capability::HookTrustWrite,
            Capability::WorkspaceManage,
        ];
        assert_eq!(
            all.len(),
            KNOWN_CAPABILITIES.len(),
            "白名单必须与能力枚举一一对齐（新增能力须同 PR 扩展）"
        );
        for capability in all {
            assert!(
                KNOWN_CAPABILITIES.contains(&capability.as_str()),
                "能力 {} 必须在稳定能力白名单",
                capability.as_str()
            );
        }
        let unique: BTreeSet<&str> = KNOWN_CAPABILITIES.iter().copied().collect();
        assert_eq!(unique.len(), KNOWN_CAPABILITIES.len(), "白名单不得重复");
    }

    #[test]
    fn eight_views_plus_online_visibility_are_view_kind() {
        let views: Vec<&str> = SURFACES
            .iter()
            .filter(|entry| entry.kind == SurfaceKind::View)
            .map(|entry| entry.id)
            .collect();
        assert_eq!(
            views,
            [
                // 模型目录（T286／FR-773）：Web 选择器数据源，登记在 llm 面之后。
                "llm.models",
                // 证书设置页（T190）：仅在 Web 提供的视图面，不在固定视图内；按登记顺序居前。
                "settings.cert.read",
                "view.sessions",
                "view.tasks",
                "view.context",
                "view.events",
                "view.diff",
                "view.preview",
                "view.chat",
                "view.checkpoints",
                "view.changes",
                // B4 高级面板与审批规则读面（T258／T259）：仅 GUI／Web 的设置视图。
                "settings.subagents",
                "settings.skills",
                "settings.mcp",
                "settings.rules.read",
            ],
            "视图面条目为模型目录 + 证书设置页 + 八视图 + 检查点浏览 + 在线可见 + B4 面板（FR-601／622／624／748／749—751／773、ADR-040／092）"
        );
    }

    /// ADR-040 决策 4：证书设置两格仅在 Web 实现；CUI／TUI 按 `web_settings_only` 排除、
    /// GUI 按 `six_view_scope`／`gui_read_only_v1` 排除；写面为破坏族且强制审计。
    #[test]
    fn cert_settings_are_cui_tui_excluded_and_gui_web_implemented() {
        let read = find("settings.cert.read").expect("settings.cert.read 已登记");
        assert_eq!(read.kind, SurfaceKind::View);
        assert_eq!(read.capability, Capability::SettingsCertRead);
        assert_eq!(read.effect, EffectClass::Read);
        assert!(!read.audited, "读面不强制审计");
        for frontend in [FrontendId::Cui, FrontendId::Tui] {
            assert_eq!(
                read.support(frontend),
                &Support::Excluded {
                    reason: ExclusionReason::WebSettingsOnly
                },
                "{frontend:?} 必须按 web_settings_only 排除"
            );
        }
        // ADR-092／FR-800 批 3：GUI 读面已翻转（高级面板按需读，不含私钥）。
        assert!(matches!(
            read.support(FrontendId::Gui),
            Support::Implemented { anchor } if !anchor.is_empty()
        ));
        assert!(matches!(
            read.support(FrontendId::Web),
            Support::Implemented { anchor } if !anchor.is_empty()
        ));

        let write = find("settings.cert.write").expect("settings.cert.write 已登记");
        assert_eq!(write.kind, SurfaceKind::Command);
        assert_eq!(write.capability, Capability::SettingsCertWrite);
        assert_eq!(write.effect, EffectClass::Destructive);
        assert_eq!(write.confirmation, Confirmation::PreviewConfirm);
        assert!(write.audited, "证书变更必须写 tls_config_change 审计");
        for frontend in [FrontendId::Cui, FrontendId::Tui] {
            assert_eq!(
                write.support(frontend),
                &Support::Excluded {
                    reason: ExclusionReason::WebSettingsOnly
                }
            );
        }
        // ADR-092／FR-800 批 3：GUI 写面已翻转，但 Destructive／PreviewConfirm／审计属性保留。
        assert!(matches!(
            write.support(FrontendId::Gui),
            Support::Implemented { anchor } if !anchor.is_empty()
        ));
        assert_eq!(write.effect, EffectClass::Destructive, "证书写面仍是破坏族");
        assert_eq!(
            write.confirmation,
            Confirmation::PreviewConfirm,
            "降档须确认"
        );
        assert!(write.audited, "证书变更必须写 tls_config_change 审计");
        assert!(matches!(
            write.support(FrontendId::Web),
            Support::Implemented { anchor } if !anchor.is_empty()
        ));
    }

    /// T167 收口：`llm.run`／`llm.cancel` 随 CUI／Web／TUI 接线翻转为已实现（真实锚点）；
    /// GUI 仍按 `gui_read_only_v1` 排除——不得在无前端映射时宣称可用（ADR-032 决策 3／4）。
    #[test]
    fn llm_surfaces_track_wired_frontends() {
        for id in ["llm.run", "llm.cancel"] {
            let entry = find(id).expect("llm 面已登记");
            for frontend in [FrontendId::Cui, FrontendId::Web, FrontendId::Tui] {
                assert!(
                    matches!(
                        entry.support(frontend),
                        Support::Implemented { anchor } if !anchor.is_empty()
                    ),
                    "{id} 在 {} 必须已实现并带前端锚点，实际 {:?}",
                    frontend.as_str(),
                    entry.support(frontend)
                );
            }
        }
    }

    /// ADR-056 四端对等：GUI 业务写命令与 llm 面全部翻转为已实现（真实锚点；
    /// 破坏族仍预览→确认）。`gui_read_only_v1` 理由码保留于码表（历史口径）。
    #[test]
    fn gui_business_writes_are_implemented_with_anchors() {
        for id in [
            "session.new",
            "session.rename",
            "session.archive",
            "session.delete",
            "task.retry",
            "task.abort",
            "db.purge",
            "llm.run",
            "llm.cancel",
            "view.chat",
        ] {
            let entry = find(id).expect(id);
            assert!(
                matches!(
                    entry.support(FrontendId::Gui),
                    Support::Implemented { anchor } if !anchor.is_empty()
                ),
                "{id} 的 GUI 必须已实现并带锚点（ADR-056），实际 {:?}",
                entry.support(FrontendId::Gui)
            );
        }
    }

    /// 破坏族语义（契约 §2）：delete/purge 预览＋确认＋审计；force-advance 必带理由。
    #[test]
    fn destructive_family_carries_confirmation_and_audit() {
        for id in ["session.delete", "db.purge"] {
            let entry = find(id).expect(id);
            assert_eq!(entry.effect, EffectClass::Destructive);
            assert_eq!(entry.confirmation, Confirmation::PreviewConfirm);
            assert!(entry.audited, "{id} 必须强制审计");
        }
    }

    /// 对等基线抽查（T181 收口）：本变更交付的格已翻转为已实现；未交付者仍在预留队列。
    #[test]
    fn delivered_surfaces_are_implemented_and_pending_keep_milestones() {
        // 原“本变更新增”格：交付后同 PR 翻转为已实现并带前端锚点（ADR-032 判定表）。
        for (id, frontend) in [
            ("context.budget", FrontendId::Cui),
            ("view.context", FrontendId::Web),
            ("theme.switch", FrontendId::Web),
            ("theme.switch", FrontendId::Tui),
            ("view.changes", FrontendId::Tui),
            ("session.new", FrontendId::Tui),
            ("session.rename", FrontendId::Tui),
            ("session.archive", FrontendId::Tui),
            ("session.delete", FrontendId::Tui),
            ("task.retry", FrontendId::Tui),
            ("task.abort", FrontendId::Tui),
            ("db.purge", FrontendId::Tui),
            ("llm.run", FrontendId::Cui),
            ("llm.run", FrontendId::Web),
            ("llm.cancel", FrontendId::Cui),
            ("llm.cancel", FrontendId::Web),
            ("llm.run", FrontendId::Tui),
            ("llm.cancel", FrontendId::Tui),
            // T390—T395 对等清零（ADR-089）：原预留面在 CUI／Web 翻实现。
            ("session.fork", FrontendId::Tui),
        ] {
            let entry = find(id).unwrap_or_else(|| panic!("{id} 未登记"));
            assert!(
                matches!(entry.support(frontend), Support::Implemented { anchor } if !anchor.is_empty()),
                "{id} 在 {} 应随交付翻转为已实现（带锚点），实际 {:?}",
                frontend.as_str(),
                entry.support(frontend)
            );
        }
        // 全表零预留：任何面的任何前端都不得停在“预留”（ADR-032 缺口语义）。
        for entry in SURFACES {
            for frontend in [
                FrontendId::Cui,
                FrontendId::Tui,
                FrontendId::Gui,
                FrontendId::Web,
            ] {
                assert!(
                    !matches!(entry.support(frontend), Support::Reserved { .. }),
                    "{} 在 {} 仍为预留（对等清零未完成）",
                    entry.id,
                    frontend.as_str()
                );
            }
        }
    }

    /// 理由码全表对齐 ADR-032（未知理由码即失败）。
    #[test]
    fn exclusion_reasons_match_adr032_code_table() {
        let codes = [
            ExclusionReason::GuiReadOnlyV1,
            ExclusionReason::CliLocalAdmin,
            ExclusionReason::CuiCommandSurface,
            ExclusionReason::ViewSummaryOnly,
            ExclusionReason::CommandOutputOnly,
            ExclusionReason::CuiNoTheme,
            ExclusionReason::SixViewScope,
            ExclusionReason::CuiRequestOnly,
            ExclusionReason::GuiManualRefresh,
            ExclusionReason::TransportSpecific,
            ExclusionReason::WebSettingsOnly,
        ];
        for reason in codes {
            assert!(
                ADR032_REASON_CODES.contains(&reason.as_str()),
                "理由码 {} 必须在 ADR-032 码表",
                reason.as_str()
            );
        }
        assert_eq!(codes.len(), ADR032_REASON_CODES.len(), "码表必须一一对齐");
    }

    /// 负向自测：重复 ID 必须失败。
    #[test]
    fn duplicate_ids_fail() {
        let entries = [valid_entry("a"), valid_entry("a")];
        let violations = validate_entries(&entries);
        assert!(
            violations.iter().any(|text| text.contains("重复")),
            "重复 ID 必须报错：{violations:?}"
        );
    }

    /// 负向自测：空 ID 必须失败。
    #[test]
    fn empty_ids_fail() {
        let entries = [valid_entry("")];
        let violations = validate_entries(&entries);
        assert!(
            violations
                .iter()
                .any(|text| text.contains("SurfaceId 为空")),
            "空 ID 必须报错：{violations:?}"
        );
    }

    /// 负向自测：已实现缺锚点必须失败。
    #[test]
    fn implemented_without_anchor_fails() {
        let mut entry = valid_entry("x");
        entry.frontends[0] = Support::Implemented { anchor: "" };
        let violations = validate_entries(&[entry]);
        assert!(
            violations.iter().any(|text| text.contains("缺前端锚点")),
            "缺锚点必须报错：{violations:?}"
        );
    }

    /// 负向自测：预留缺里程碑必须失败。
    #[test]
    fn reserved_without_milestone_fails() {
        let mut entry = valid_entry("x");
        entry.frontends[1] = Support::Reserved { milestone: "" };
        let violations = validate_entries(&[entry]);
        assert!(
            violations.iter().any(|text| text.contains("缺里程碑")),
            "缺里程碑必须报错：{violations:?}"
        );
    }

    /// 负向自测：视图条目在 CUI 标记已实现必须失败。
    #[test]
    fn view_implemented_on_cui_fails() {
        let mut entry = valid_entry("view.x");
        entry.kind = SurfaceKind::View;
        let violations = validate_entries(&[entry]);
        assert!(
            violations
                .iter()
                .any(|text| text.contains("CUI 不得标记已实现")),
            "视图条目不得在 CUI 已实现：{violations:?}"
        );
    }

    /// 负向自测：孤儿视图条目（无任何视图面端实现）必须失败。
    #[test]
    fn orphan_view_entry_fails() {
        let mut entry = valid_entry("view.x");
        entry.kind = SurfaceKind::View;
        entry.frontends[0] = Support::Excluded {
            reason: ExclusionReason::CuiCommandSurface,
        };
        entry.frontends[1] = Support::Reserved { milestone: "T177" };
        entry.frontends[2] = Support::Excluded {
            reason: ExclusionReason::GuiReadOnlyV1,
        };
        entry.frontends[3] = Support::Excluded {
            reason: ExclusionReason::CuiCommandSurface,
        };
        let violations = validate_entries(&[entry]);
        assert!(
            violations.iter().any(|text| text.contains("孤儿视图条目")),
            "孤儿视图条目必须报错：{violations:?}"
        );
    }

    /// 负向自测：空登记表必须失败。
    #[test]
    fn empty_registry_fails() {
        let violations = validate_entries(&[]);
        assert!(
            violations.iter().any(|text| text.contains("登记表为空")),
            "空登记表必须报错：{violations:?}"
        );
    }

    /// `find` 只认已登记的 id。
    #[test]
    fn find_returns_registered_entries_only() {
        assert!(find("session.delete").is_some());
        assert!(find("view.diff").is_some());
        assert!(find("no.such.surface").is_none());
    }

    /// 稳定标识是外部契约（错误详情、矩阵列名、`not_supported` 的 `state`）：
    /// 四个枚举的取值不得随重构漂移。
    #[test]
    fn stable_identifiers_do_not_drift() {
        assert_eq!(
            [
                FrontendId::Cui,
                FrontendId::Tui,
                FrontendId::Gui,
                FrontendId::Web
            ]
            .map(FrontendId::as_str),
            ["cui", "tui", "gui", "web"]
        );
        assert_eq!(
            [SurfaceKind::Command, SurfaceKind::View].map(SurfaceKind::as_str),
            ["command", "view"]
        );
        assert_eq!(
            [
                EffectClass::Read,
                EffectClass::Write,
                EffectClass::Destructive
            ]
            .map(EffectClass::as_str),
            ["read", "write", "destructive"]
        );
        assert_eq!(
            [
                Confirmation::None,
                Confirmation::PreviewConfirm,
                Confirmation::ReasonRequired,
            ]
            .map(Confirmation::as_str),
            ["none", "preview_confirm", "reason_required"]
        );
        assert_eq!(
            [
                Support::Implemented { anchor: "a" },
                Support::Excluded {
                    reason: ExclusionReason::TransportSpecific,
                },
                Support::Reserved { milestone: "M7" },
                Support::NotApplicable,
            ]
            .map(Support::state_code),
            ["implemented", "excluded", "reserved", "not_applicable"]
        );
    }
}
