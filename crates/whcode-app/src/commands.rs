//! # 前端写命令门面（FR-623、Task T176、ADR-032）
//!
//! 会话 new／rename／archive／delete、任务 retry／abort、清理 purge 的**唯一执行入口**：
//! 相同前置校验、相同 `Capability` 判定（各 app 函数内部 `require`）、相同预览／确认语义、
//! 相同审计路径与错误码。CUI／Web／TUI 都经本模块执行写命令——行为等价由此可证
//! （`tests/contract` 行为等价夹具），任何前端不得绕过门面直接调用散装 app 函数。
//!
//! 并发档案声明（ADR-015，复核增补）：本模块为**同步调用**，复用调用方现有线程模型
//! （CUI 单次请求、Web 单线程服务器、TUI 事件循环、SSH 单执行线程），不新增线程、
//! 锁或异步运行时；若实现引入任何并发原语，须先补 ADR-015 八项档案再合入。
//!
//! 呈现无关：[`CommandOutcome`] 返回 app 层数据类型（行／计数），JSON 形状与人读文案
//! 属各前端的呈现层；[`CommandExecutor`] trait 供 TUI 这类需要注入执行器的端使用
//! （装配根实现，见 `whcode-bin`）。
//!
//! 统一口径（自 CUI／Web 现状收敛，迁移后两段语义不变）：**按 ID 删除会话不套用活跃
//! 窗口保护**（[`SESSION_DELETE_ACTIVE_WINDOW_MS`] = 0）——否则“删除刚创建的会话”会被
//! 静默跳过（预览／执行同口径）；**db purge 用默认保护**（FR-508 活跃窗口可见可改）。

use duckdb::Connection;
use whcode_domain::WhError;
use whcode_domain::approval::ApprovalRule;
use whcode_domain::event::InputClientId;
use whcode_domain::tls::{InboundMode, TrustMode};
use whcode_domain::trace::TraceLevel;
use whcode_store::{PurgeCriteria, PurgePreview, PurgeProtection, PurgeResult, tasks::TaskRow};

use crate::authz::Actor;
use crate::{NewSession, Policy};
use crate::{
    abort_task, delete_session, new_session, preview_delete_session, purge_execute, purge_preview,
    rename_session, retry_task, set_session_archived, set_session_pinned, set_session_read_state,
    show_session,
};

/// 按 ID 删除会话的活跃窗口保护（毫秒）：0 = 不套用（用户点名 + 显式确认）。
pub const SESSION_DELETE_ACTIVE_WINDOW_MS: i64 = 0;

/// 前端写命令（数据形状；`now_ms` 由调用方时钟注入，便于测试与重放）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontendCommand {
    /// 新建会话。
    SessionNew {
        /// 会话标题。
        title: String,
        /// 模型标识（`None`＝剖面缺省）。
        model: Option<String>,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 重命名会话。
    SessionRename {
        /// 会话标识。
        session_id: String,
        /// 新标题。
        title: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 设置会话 cwd（T466／FR-836）：`None` 或空＝项目主目录；其余为工作区相对路径
    /// （受管 worktree；由应用层校验受管根内）。
    SessionSetCwd {
        /// 会话标识。
        session_id: String,
        /// 会话工作区相对路径（`None`／空＝主目录）。
        cwd: Option<String>,
    },
    /// 归档／取消归档：`confirm = false` 为预览（不写库、不写审计），`true` 才更新并留痕。
    SessionArchive {
        /// 会话标识。
        session_id: String,
        /// 目标归档态。
        archived: bool,
        /// 是否执行（`false`＝预览）。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 置顶／取消置顶会话（T442／FR-813）：可逆组织态，无预览两步式。
    SessionPin {
        /// 会话标识。
        session_id: String,
        /// 目标置顶态。
        pinned: bool,
    },
    /// 标记会话已读／未读（T442／FR-813）：读写游标，可撤销。
    SessionReadMark {
        /// 会话标识。
        session_id: String,
        /// 目标已读态。
        read: bool,
    },
    /// 保存会话草稿（T442／FR-813）：正文有界，写入审计不记正文。
    DraftSave {
        /// 会话标识。
        session_id: String,
        /// 草稿正文。
        body: String,
    },
    /// 读取会话草稿（T442／FR-813）：无草稿返回 `None`。
    DraftLoad {
        /// 会话标识。
        session_id: String,
    },
    /// 清空会话草稿（T442／FR-813）：显式动作，返回是否确实删除。
    DraftClear {
        /// 会话标识。
        session_id: String,
    },
    /// 保存 GUI 分屏布局（T443／FR-814）：窗格数、焦点、会话与宽度（万分比，避免浮点入命令）。
    LayoutSave {
        /// 窗格数。
        pane_count: u8,
        /// 焦点窗格索引。
        focus: u8,
        /// 各窗格会话标识。
        sessions: Vec<Option<String>>,
        /// 各窗格宽度（万分比）。
        widths: Vec<u16>,
    },
    /// 读取 GUI 分屏布局（T443／FR-814）；未保存返回 `None`。
    LayoutLoad,
    /// 读取会话文件变更摘要（T442／G2-03；前像表聚合，有界）。
    FileChanges {
        /// 会话标识。
        session_id: String,
        /// 命中上限。
        limit: usize,
    },
    /// 读取会话当前待办（T462／FR-832；最近一次整表快照，有界）。
    Todos {
        /// 会话标识。
        session_id: String,
    },
    /// 设置或替换会话目标（T447／FR-818）：空命令由应用层显式提示，不创建普通提示。
    /// `verify` 可随目标一并设置验证命令（ADR-122 §2.1），`None` 表示不带验证门。
    GoalSet {
        /// 会话标识。
        session_id: String,
        /// 目标正文。
        text: String,
        /// 验证命令（`None`＝不带验证门）。
        verify: Option<String>,
    },
    /// 单独设／改会话目标的验证命令（T447／FR-818／ADR-122 §2.1）。
    GoalVerifySet {
        /// 会话标识。
        session_id: String,
        /// 验证命令。
        command: String,
    },
    /// 恢复既有会话目标（T447／FR-818）。
    GoalResume {
        /// 会话标识。
        session_id: String,
    },
    /// 删除会话：`confirm = false` 为预览（不写库、无执行审计），`true` 才删除。
    SessionDelete {
        /// 会话标识。
        session_id: String,
        /// 是否执行（`false`＝预览）。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 重试任务。
    TaskRetry {
        /// 任务标识。
        task_id: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 中止任务。
    TaskAbort {
        /// 任务标识。
        task_id: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 清理预览：按“早于 cutoff”冻结清单，不写库。
    PurgePreview {
        /// 冻结早于此时刻的清单（毫秒）。
        before_ms: i64,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 清理执行：`confirm = false` 一律拒绝（破坏性命令无预览不执行）。
    PurgeExecute {
        /// 冻结早于此时刻的清单（毫秒）。
        before_ms: i64,
        /// 是否执行。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 列出本地审批规则（z.C.014／FR-751；设置页／TUI 展示，按工具名升序）。
    ApprovalRulesList,
    /// 撤销一条本地审批规则（T258／FR-751；设置页可撤销“记住规则”写下的 allow／deny）。
    ApprovalRuleRevoke {
        /// 工具稳定名。
        tool: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 分叉会话（T391／FR-769／ADR-065）：在 turn 结束边界复制对话历史前缀到新会话。
    SessionFork {
        /// 源会话标识。
        source_session: String,
        /// 分叉点事件序号（`at_seq`）。
        at_seq: i64,
        /// 新会话标题。
        title: Option<String>,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 回退对话到 turn 边界（T391／FR-775／ADR-068）：只落边界，不删事件。
    SessionRewind {
        /// 会话标识。
        session_id: String,
        /// 回退目标事件序号（`to_seq`）。
        to_seq: i64,
    },
    /// 检索会话内容（z.M.080／FR-780）：只读，最新命中优先、条数有界。
    SessionSearch {
        /// 会话标识。
        session_id: String,
        /// 检索词。
        needle: String,
        /// 命中上限。
        limit: usize,
    },
    /// 恢复文件前像（T391／FR-776／ADR-068；破坏族）：`confirm = false` 为预览，
    /// `true` 才写回工作区并审计。`workspace` 由装配根注入（恢复写的是工作区文件）。
    SessionRestore {
        /// 会话标识。
        session_id: String,
        /// 执行标识（前像所属轮次）。
        exec_id: String,
        /// 工作区根（注入）。
        workspace: std::path::PathBuf,
        /// 是否执行（`false`＝预览）。
        confirm: bool,
    },
    /// 暂存／取消暂存工作区路径（T465／FR-835；可逆写面）：路径在校验后按行进 stdin，
    /// 审计先于执行。`workspace` 由执行器注入（工作区相对路径的解析根）。
    GitStage {
        /// 工作区相对路径列表。
        paths: Vec<String>,
        /// `true`＝暂存，`false`＝取消暂存。
        stage: bool,
        /// 工作区根（注入）。
        workspace: std::path::PathBuf,
    },
    /// 提交已暂存变更（T465／FR-835；确认写面）：`confirm = false` 只校验并预览，
    /// `true` 才审计并执行。`workspace` 由执行器注入。
    GitCommit {
        /// 提交信息。
        message: String,
        /// 工作区根（注入）。
        workspace: std::path::PathBuf,
        /// 是否执行（`false`＝预览）。
        confirm: bool,
    },
    /// 切换计划模式（T391／FR-774／ADR-067）：软引导，不经审批，落 `PlanModeChanged`。
    SessionPlanSet {
        /// 会话标识。
        session_id: String,
        /// 目标计划模式态。
        active: bool,
    },
    /// 切换权限模式（T442／FR-813／ADR-064 修订）：用户即决策者，落
    /// `PermissionModeChanged`；`yolo` 自动批准 `ask` 规则、`deny` 仍拒绝。
    SessionPermissionModeSet {
        /// 会话标识。
        session_id: String,
        /// 权限模式名。
        mode: String,
    },
    /// 启用运行时（T406／FR-800）：审计由 `runtime_mgmt::enable` 落表。
    RuntimeEnable {
        /// 运行时名。
        name: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 停用运行时（T406／FR-800）：可撤销，审计由 `runtime_mgmt::disable` 落表。
    RuntimeDisable {
        /// 运行时名。
        name: String,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 登记本地 payload 安装（T406／FR-800）：仅本地文件哈希比对，不联网；
    /// `payload` 为本地路径，装配根可覆写为工作区内路径。
    RuntimeInstall {
        /// 运行时名。
        name: String,
        /// 版本标识。
        version: String,
        /// 本地文件哈希。
        hash: String,
        /// 本地 payload 路径。
        payload: std::path::PathBuf,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 写入/记住一条工具审批规则（ADR-092／FR-800 批 3）：`rule` 仅 Allow/Deny，
    /// Web `POST /api/approvals/rules` 同口径（拒绝 Ask）；审计由 app 落表。
    ApprovalRuleWrite {
        /// 工具稳定名。
        tool: String,
        /// 规则（Allow／Deny）。
        rule: ApprovalRule,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 导出会话事件（ADR-092／FR-800 批 3）：有界分页，脱敏口径与 CUI/Web 同构；
    /// GUI 侧以文本呈现＋手动保存（无原生保存对话框依赖，见 ADR-092 登记）。
    EventsExport {
        /// 会话标识。
        session_id: String,
        /// 起始事件序号（含）。
        after_seq: i64,
        /// 命中上限。
        limit: usize,
        /// 追踪级别。
        level: TraceLevel,
    },
    /// 证书库写操作（ADR-092／FR-800 批 3，ADR-040 决策 4 修订）：5 个子动作，
    /// 全部经装配根注入 `CertPaths`＋`StoreAudit`；降档必填 confirm，审计由 app 落表，
    /// 私钥材料只在此帧内存活、不进入日志／事件（不回显）。
    CertWrite(CertWriteAction),
}

/// 证书库写动作（T407／FR-800）：与 Web `/api/certs/*` 5 个写接口同口径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertWriteAction {
    /// 设置出站信任／入站档位；`confirm` 对入站 off（降档）必填。
    SetModes {
        /// 出站信任档位。
        outbound: TrustMode,
        /// 入站档位。
        inbound: InboundMode,
        /// 是否确认降档（入站 off 必填）。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 写入 CA 证书 PEM；写空内置 CA（降档）须 `confirm`。
    WriteCa {
        /// CA 种类（内置／自定义）。
        kind: crate::cert::CaKind,
        /// CA 证书 PEM（私钥材料不在此帧）。
        pem: String,
        /// 是否确认降档。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 重置 CA 为内置副本（不要求 confirm，Web 同口径）。
    ResetCa {
        /// CA 种类（内置／自定义）。
        kind: crate::cert::CaKind,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 上传外部服务端证书＋未加密私钥；`confirm` 必填（降档／敏感）。
    WriteServer {
        /// 服务端证书 PEM。
        cert_pem: String,
        /// 未加密服务端私钥 PEM。
        key_pem: String,
        /// 是否确认降档／敏感写。
        confirm: bool,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
    /// 重新生成自签服务端证书（SAN 列表）。
    RegenerateServer {
        /// 必需 SAN 列表。
        required_sans: Vec<String>,
        /// 命令时点（毫秒；调用方时钟注入）。
        now_ms: u64,
    },
}

/// 执行结果（呈现无关；JSON 形状由前端呈现层构造）。
#[derive(Debug, Clone, PartialEq)]
pub enum CommandOutcome {
    /// 会话行（new／rename／archive 统一返回最新行）。
    Session(whcode_store::SessionRow),
    /// 归档预览：当前行 + 目标状态，不写库。
    SessionArchivePreview {
        /// 预览时点的会话行（含当前 `archived`）。
        session: whcode_store::SessionRow,
        /// 目标归档状态。
        target_archived: bool,
    },
    /// 删除预览。
    SessionDeletePreview(PurgePreview),
    /// 删除执行结果。
    SessionDeleted(PurgeResult),
    /// 任务行（retry／abort）。
    Task(TaskRow),
    /// 清理预览。
    PurgePreview(PurgePreview),
    /// 清理执行结果。
    PurgeExecuted(PurgeResult),
    /// 审批规则列表结果（z.C.014；按工具名升序）。
    ApprovalRulesListed {
        /// 规则行。
        rules: Vec<crate::approval_rules::ApprovalRuleView>,
    },
    /// 审批规则撤销结果（`removed = false` 表示规则本就不存在，不伪造删除）。
    ApprovalRuleRevoked {
        /// 工具稳定名。
        tool: String,
        /// 是否确有删除。
        removed: bool,
    },
    /// 会话分叉结果（FR-769）。
    SessionForked(whcode_store::ForkOutcome),
    /// 对话回退结果（FR-775；只落边界）。
    SessionRewound(crate::rewind::RewindView),
    /// 会话内容检索结果（z.M.080／FR-780；最新命中优先）。
    SessionSearched(Vec<crate::search::ContentHit>),
    /// 前像恢复预览（`confirm = false`；不写工作区、不审计）。
    PreimageRestorePreview(Vec<whcode_store::preimage::PreimageRow>),
    /// 前像恢复执行结果（路径 → 动作，FR-776）。
    PreimageRestored {
        /// 恢复结果（路径 → 动作）。
        results: Vec<(String, String)>,
    },
    /// 工作区暂存／取消暂存结果（T465／FR-835）。
    GitStaged(crate::workspace::StageOutcome),
    /// 工作区提交结果（T465／FR-835；`committed = false` 表示只预览）。
    GitCommitted(crate::workspace::CommitOutcome),
    /// 计划模式切换结果（FR-774）。
    PlanSet(crate::plan::PlanView),
    /// 权限模式切换结果（T442／FR-813）。
    PermissionModeSet(crate::permission_mode::PermissionModeView),
    /// 目标设置／恢复结果（T447／FR-818）。
    Goal(crate::GoalView),
    /// 会话草稿结果（T442／FR-813；`body = None` 表示保存／清空已执行或没有草稿）。
    Draft {
        /// 会话标识。
        session_id: String,
        /// 草稿正文（`None`＝无草稿）。
        body: Option<String>,
    },
    /// GUI 分屏布局结果（T443／FR-814）。
    Layout(Option<crate::GuiLayout>),
    /// 会话文件变更摘要结果（T442／G2-03；路径与次数，不含正文）。
    FileChanges(crate::workspace::FileChangeSummary),
    /// 会话待办视图结果（T462／FR-832；最近一次整表快照）。
    Todos(crate::todo::TodoView),
    /// 运行时管理结果（T406／FR-800；声明＋探测状态合并）。
    RuntimeStatus(crate::runtime_mgmt::RuntimeStatusView),
    /// 审批规则写入结果（T407／FR-800）。
    ApprovalRuleWritten {
        /// 工具稳定名。
        tool: String,
        /// 写入的规则（Allow／Deny）。
        rule: ApprovalRule,
    },
    /// 事件导出结果（T407／FR-800；有界、脱敏）。
    EventsExported(crate::EventsExport),
    /// 证书写操作结果（T407／FR-800；`TlsStatus` 不含私钥内容；Box 避免大枚举变体）。
    CertWritten(Box<whcode_domain::TlsStatus>),
}

/// 执行器抽象（TUI 等“动作 → 门面”注入用；装配根实现持有连接与授权）。
pub trait CommandExecutor {
    /// # Errors
    ///
    /// 权限拒绝、确认缺失或存储失败时返回 [`WhError`]。
    fn execute(&self, command: FrontendCommand) -> Result<CommandOutcome, WhError>;

    /// 读取会话权限模式视图（z.K.052／FR-813 徽标）：`ask`／`yolo` 与是否处于 yolo。
    ///
    /// 装配根以 store 连接读取；未接线的端默认显式不支持（不得伪造默认值）。
    ///
    /// # Errors
    ///
    /// 权限拒绝、会话不存在或读取失败时返回 [`WhError`]。
    fn permission_mode(
        &self,
        _session_id: &str,
    ) -> Result<crate::permission_mode::PermissionModeView, WhError> {
        Err(WhError::invalid_state(
            "此端未装配权限模式读取（需 store 连接）",
        ))
    }

    /// 立即用当前目标的验证命令跑一次验证（T447／ADR-122 §2.2 用户驱动触发）。
    ///
    /// 默认实现显式不支持：验证需装配根注入 shell 治理与工作区，只有具备两者的端
    /// （TUI／GUI 经装配根执行器）覆盖；不可用的端不得静默成功。
    ///
    /// # Errors
    ///
    /// 未装配验证、权限拒绝、目标未设验证命令或执行失败时返回 [`WhError`]。
    fn verify_goal(
        &self,
        _session_id: &str,
    ) -> Result<crate::goal_verification::VerificationOutcome, WhError> {
        Err(WhError::invalid_state(
            "此端未装配目标验证（需 shell 治理与工作区）",
        ))
    }

    /// 编辑用户消息并按需重置被回退轮次改过的文件（T463／FR-833）。
    ///
    /// 装配根提供工作区；未接线的端（无工作区上下文）默认显式不支持。
    ///
    /// # Errors
    ///
    /// 未装配工作区、权限拒绝、编辑不可用或文件恢复中断时返回 [`WhError`]。
    fn edit_replace(
        &self,
        _session_id: &str,
        _message_seq: i64,
        _reset_files: bool,
    ) -> Result<crate::edit::EditApplied, WhError> {
        Err(WhError::invalid_state(
            "此端未装配编辑重置（需工作区上下文）",
        ))
    }

    /// 工作区 Git 状态（T465／FR-835）：分支、已暂存／未暂存／未跟踪计数。
    ///
    /// 装配根以受控子进程执行 `git status --porcelain=v2 --branch`，经
    /// [`crate::workspace::parse_porcelain_v2`] 有界解析；非 Git 工作区返回显式空态。
    /// 未接线的端默认显式不支持，不得伪造“零变更”。
    ///
    /// # Errors
    ///
    /// 未装配 Git 通道、进程执行失败或输出超限时返回 [`WhError`]。
    fn workspace_status(&self) -> Result<crate::workspace::WorkspaceStatus, WhError> {
        Err(WhError::invalid_state(
            "此端未装配工作区状态（需 git 通道与工作区）",
        ))
    }

    /// 暂存或取消暂存工作区路径（T465／FR-835；写面，审计先于执行）。
    ///
    /// 装配根以受控子进程执行 `git add`／`git restore --staged`，路径经
    /// [`crate::workspace::validate_stage_paths`] 校验后按行写入 stdin（不拼 shell）。
    /// 未接线的端默认显式不支持。
    ///
    /// # Errors
    ///
    /// 未装配 Git 写通道、权限拒绝、路径非法或执行失败时返回 [`WhError`]。
    fn git_stage(
        &self,
        _paths: &[String],
        _stage: bool,
    ) -> Result<crate::workspace::StageOutcome, WhError> {
        Err(WhError::invalid_state(
            "此端未装配 Git 暂存写面（需 git 通道与工作区）",
        ))
    }

    /// 提交工作区已暂存变更（T465／FR-835；写面，审计先于执行）。
    ///
    /// 说明经 [`crate::workspace::validate_commit_message`] 校验后按 stdin 传给
    /// `git commit -F -`（不拼 shell）。未接线的端默认显式不支持。
    ///
    /// # Errors
    ///
    /// 未装配 Git 写通道、权限拒绝、说明非法、无已暂存变更或执行失败时返回 [`WhError`]。
    fn git_commit(&self, _message: &str) -> Result<crate::workspace::CommitOutcome, WhError> {
        Err(WhError::invalid_state(
            "此端未装配 Git 提交写面（需 git 通道与工作区）",
        ))
    }
}

/// 执行写命令（FR-623 唯一入口）。
///
/// # Errors
///
/// 权限拒绝、确认缺失、目标不存在或存储失败时返回 [`WhError`]（与散装 app 函数同码）。
pub fn execute_command(
    conn: &mut Connection,
    policy: &dyn Policy,
    actor: &Actor,
    command: &FrontendCommand,
) -> Result<CommandOutcome, WhError> {
    match command {
        FrontendCommand::SessionNew {
            title,
            model,
            now_ms,
        } => {
            let row = new_session(
                conn,
                policy,
                actor,
                NewSession {
                    title: title.clone(),
                    model: model.clone(),
                    cwd: None,
                },
                *now_ms,
            )?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::SessionRename {
            session_id,
            title,
            now_ms: _,
        } => {
            let row = rename_session(conn, policy, actor, session_id, title)?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::SessionSetCwd { session_id, cwd } => {
            let row = crate::session::set_cwd(conn, policy, actor, session_id, cwd.as_deref())?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::SessionArchive {
            session_id,
            archived,
            confirm,
            now_ms: _,
        } => {
            if !*confirm {
                let row = show_session(conn, policy, actor, session_id)?;
                return Ok(CommandOutcome::SessionArchivePreview {
                    session: row,
                    target_archived: *archived,
                });
            }
            let ids = [session_id.as_str()];
            set_session_archived(conn, policy, actor, &ids, *archived)?;
            let row = show_session(conn, policy, actor, session_id)?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::SessionPin { session_id, pinned } => {
            let row = set_session_pinned(conn, policy, actor, session_id, *pinned)?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::GoalSet {
            session_id,
            text,
            verify,
        } => Ok(CommandOutcome::Goal(crate::set_goal_with_verify(
            conn,
            policy,
            actor,
            session_id,
            text,
            verify.as_deref(),
        )?)),
        FrontendCommand::GoalVerifySet {
            session_id,
            command,
        } => Ok(CommandOutcome::Goal(crate::set_verify_command(
            conn, policy, actor, session_id, command,
        )?)),
        FrontendCommand::GoalResume { session_id } => Ok(CommandOutcome::Goal(crate::resume_goal(
            conn, policy, actor, session_id,
        )?)),
        FrontendCommand::SessionReadMark { session_id, read } => {
            let row = set_session_read_state(conn, policy, actor, session_id, *read)?;
            Ok(CommandOutcome::Session(row))
        }
        FrontendCommand::DraftSave { session_id, body } => {
            crate::save_session_draft(conn, policy, actor, session_id, body)?;
            Ok(CommandOutcome::Draft {
                session_id: session_id.clone(),
                body: None,
            })
        }
        FrontendCommand::DraftLoad { session_id } => {
            let body = crate::load_session_draft(conn, policy, actor, session_id)?;
            Ok(CommandOutcome::Draft {
                session_id: session_id.clone(),
                body,
            })
        }
        FrontendCommand::DraftClear { session_id } => {
            crate::clear_session_draft(conn, policy, actor, session_id)?;
            Ok(CommandOutcome::Draft {
                session_id: session_id.clone(),
                body: None,
            })
        }
        FrontendCommand::LayoutSave {
            pane_count,
            focus,
            sessions,
            widths,
        } => {
            let widths: Vec<f32> = widths
                .iter()
                .map(|basis| f32::from(*basis) / 10_000.0)
                .collect();
            let widths = crate::normalize_widths(&widths, *pane_count)?;
            let layout = crate::GuiLayout {
                pane_count: *pane_count,
                focus: *focus,
                sessions: sessions.clone(),
                widths,
            };
            crate::save_gui_layout(conn, policy, actor, &layout)?;
            Ok(CommandOutcome::Layout(Some(layout)))
        }
        FrontendCommand::LayoutLoad => Ok(CommandOutcome::Layout(crate::load_gui_layout(
            conn, policy, actor,
        )?)),
        FrontendCommand::FileChanges { session_id, limit } => {
            let limit = if *limit == 0 { 8 } else { *limit };
            Ok(CommandOutcome::FileChanges(
                crate::workspace::file_change_summary(conn, policy, actor, session_id, limit)?,
            ))
        }
        FrontendCommand::Todos { session_id } => Ok(CommandOutcome::Todos(crate::todo::current(
            conn, policy, actor, session_id,
        )?)),
        FrontendCommand::SessionDelete {
            session_id,
            confirm,
            now_ms,
        } => {
            let protection = PurgeProtection {
                active_window_ms: SESSION_DELETE_ACTIVE_WINDOW_MS,
                ..PurgeProtection::default()
            };
            if !*confirm {
                let preview =
                    preview_delete_session(conn, policy, actor, session_id, &protection, *now_ms)?;
                return Ok(CommandOutcome::SessionDeletePreview(preview));
            }
            let result =
                delete_session(conn, policy, actor, session_id, true, &protection, *now_ms)?;
            Ok(CommandOutcome::SessionDeleted(result))
        }
        FrontendCommand::TaskRetry { task_id, now_ms } => {
            let row = retry_task(conn, policy, actor, task_id, *now_ms)?;
            Ok(CommandOutcome::Task(row))
        }
        FrontendCommand::TaskAbort { task_id, now_ms } => {
            let row = abort_task(conn, policy, actor, task_id, *now_ms)?;
            Ok(CommandOutcome::Task(row))
        }
        FrontendCommand::PurgePreview { before_ms, now_ms } => {
            let preview = purge_preview(
                conn,
                policy,
                actor,
                &PurgeCriteria::before(*before_ms),
                &PurgeProtection::default(),
                *now_ms,
            )?;
            Ok(CommandOutcome::PurgePreview(preview))
        }
        FrontendCommand::PurgeExecute {
            before_ms,
            confirm,
            now_ms,
        } => {
            let preview = purge_preview(
                conn,
                policy,
                actor,
                &PurgeCriteria::before(*before_ms),
                &PurgeProtection::default(),
                *now_ms,
            )?;
            let result = purge_execute(
                conn,
                policy,
                actor,
                &preview,
                *confirm,
                &PurgeProtection::default(),
                *now_ms,
            )?;
            Ok(CommandOutcome::PurgeExecuted(result))
        }
        FrontendCommand::ApprovalRulesList => {
            let rules = crate::approval_rules::list_rules(conn, policy, actor)?;
            Ok(CommandOutcome::ApprovalRulesListed { rules })
        }
        FrontendCommand::ApprovalRuleRevoke { tool, now_ms } => {
            let removed = crate::approval_rules::revoke_rule(conn, policy, actor, tool, *now_ms)?;
            Ok(CommandOutcome::ApprovalRuleRevoked {
                tool: tool.clone(),
                removed,
            })
        }
        FrontendCommand::SessionFork {
            source_session,
            at_seq,
            title,
            now_ms,
        } => {
            let outcome = crate::session::fork_session(
                conn,
                policy,
                actor,
                source_session,
                *at_seq,
                title.as_deref(),
                *now_ms,
            )?;
            Ok(CommandOutcome::SessionForked(outcome))
        }
        FrontendCommand::SessionRewind { session_id, to_seq } => {
            let view = crate::rewind_session(conn, policy, actor, session_id, *to_seq)?;
            Ok(CommandOutcome::SessionRewound(view))
        }
        FrontendCommand::SessionSearch { needle, limit, .. } => {
            let query = crate::search::ContentSearchQuery {
                needle: needle.clone(),
                limit: *limit,
            };
            let hits = crate::search::search_session_content(conn, policy, actor, &query)?;
            Ok(CommandOutcome::SessionSearched(hits))
        }
        FrontendCommand::SessionRestore {
            session_id,
            exec_id,
            workspace,
            confirm,
        } => {
            if !*confirm {
                let rows = crate::preimage::preview(conn, policy, actor, session_id, exec_id)?;
                return Ok(CommandOutcome::PreimageRestorePreview(rows));
            }
            let results =
                crate::preimage::restore(conn, policy, actor, session_id, workspace, exec_id)?;
            Ok(CommandOutcome::PreimageRestored { results })
        }
        FrontendCommand::GitStage {
            paths,
            stage,
            workspace,
        } => crate::workspace::stage_paths(conn, policy, actor, workspace, paths, *stage)
            .map(CommandOutcome::GitStaged),
        FrontendCommand::GitCommit {
            message,
            workspace,
            confirm,
        } => crate::workspace::commit(conn, policy, actor, workspace, message, *confirm)
            .map(CommandOutcome::GitCommitted),
        FrontendCommand::SessionPlanSet { session_id, active } => {
            let view = crate::set_plan(conn, policy, actor, session_id, *active)?;
            Ok(CommandOutcome::PlanSet(view))
        }
        FrontendCommand::SessionPermissionModeSet { session_id, mode } => {
            let view = crate::set_permission_mode(conn, policy, actor, session_id, mode)?;
            Ok(CommandOutcome::PermissionModeSet(view))
        }
        FrontendCommand::RuntimeEnable { name, now_ms } => {
            let view = crate::runtime_enable(conn, policy, actor, name, *now_ms)?;
            Ok(CommandOutcome::RuntimeStatus(view))
        }
        FrontendCommand::RuntimeDisable { name, now_ms } => {
            let view = crate::runtime_disable(conn, policy, actor, name, *now_ms)?;
            Ok(CommandOutcome::RuntimeStatus(view))
        }
        FrontendCommand::RuntimeInstall {
            name,
            version,
            hash,
            payload,
            now_ms,
        } => {
            let view =
                crate::runtime_install(conn, policy, actor, name, version, hash, payload, *now_ms)?;
            Ok(CommandOutcome::RuntimeStatus(view))
        }
        FrontendCommand::ApprovalRuleWrite { tool, rule, now_ms } => {
            crate::approval_rules::remember_rule(conn, policy, actor, tool, *rule, *now_ms)?;
            Ok(CommandOutcome::ApprovalRuleWritten {
                tool: tool.clone(),
                rule: *rule,
            })
        }
        FrontendCommand::EventsExport {
            session_id,
            after_seq,
            limit,
            level,
        } => {
            let export =
                crate::events_export(conn, policy, actor, session_id, *after_seq, *limit, *level)?;
            Ok(CommandOutcome::EventsExported(export))
        }
        // 证书写操作需工作区 `CertPaths`＋`CertAudit`，由装配根 `TuiCommandExecutor`
        // 注入后直接委托 `whcode_app::cert::*`（本门面不持有工作区上下文）。
        FrontendCommand::CertWrite(_) => Err(WhError::new(
            whcode_domain::ErrorCode::NotSupported,
            "证书写操作须经装配根门面执行（注入 CertPaths/CertAudit），此入口不接受",
        )),
    }
}

// ── 命令身份与幂等（T439／FR-810；对齐 4.2.0 基线 `commandId` / `baseRevision`）──────

/// `commandId` 长度上限（有界输入；与 4.2.0 基线的 ID 尺寸同量级）。
pub const MAX_COMMAND_ID_LEN: usize = 128;
/// 幂等台账容量（进程内有界；超出按最旧淘汰——老 ID 再出现按新命令执行）。
pub const MAX_COMMAND_DEDUP: usize = 128;

/// 写命令幂等身份（`commandId`）。
///
/// 只接受可打印 ASCII 标识符（字母数字与 `.`／`_`／`:`／`-`）：ID 会进入 ACK 与
/// 诊断输出，不接受空白、控制字符与非 ASCII，避免日志注入与不可见字符歧义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandId(String);

impl CommandId {
    /// 校验并构造。
    ///
    /// # Errors
    ///
    /// 空白、超长或含不允许字符时返回 `parse_error`（错误可操作）。
    pub fn parse(raw: &str) -> Result<Self, WhError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(WhError::parse_error("commandId 不得为空"));
        }
        if trimmed.len() > MAX_COMMAND_ID_LEN {
            return Err(WhError::parse_error(format!(
                "commandId 长度 {} 超过上限 {MAX_COMMAND_ID_LEN}",
                trimmed.len()
            )));
        }
        if !trimmed
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._:-".contains(character))
        {
            return Err(WhError::parse_error(
                "commandId 只允许 ASCII 字母数字与 . _ : -",
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// 原样字符串。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 带身份的命令信封：`commandId` 幂等身份＋可选 `baseRevision`（乐观并发）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandEnvelope {
    /// 幂等身份；`None` 为匿名命令（既有调用路径，无重放保护）。
    pub command_id: Option<CommandId>,
    /// 客户端所见的投影水位（`ProjectionSnapshot.seq`）；早于当前水位即 `stale`。
    pub base_revision: Option<u64>,
    /// 发起该命令的客户端安装身份（z.A.001；`None` 为匿名／旧入口）。
    ///
    /// 只透传客户端实际携带的值，不由服务端按连接、地址或 User-Agent 代填；
    /// 不参与鉴权与路由。
    pub client_id: Option<InputClientId>,
    /// 实际命令。
    pub command: FrontendCommand,
}

impl CommandEnvelope {
    /// 匿名信封（与 [`execute_command`] 等价）。
    #[must_use]
    pub fn anonymous(command: FrontendCommand) -> Self {
        Self {
            command_id: None,
            base_revision: None,
            client_id: None,
            command,
        }
    }
}

/// 写命令 ACK 状态（与 4.2.0 基线 ACK 口径同名；重放返回 `duplicate`，不再执行）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandAckStatus {
    /// 本次执行成功。
    Accepted,
    /// `commandId` 已执行过同一命令：不重复执行。
    Duplicate,
    /// `baseRevision` 早于当前水位：撤回并在最新投影上重发。
    Stale,
}

/// 写命令 ACK（与后续投影分工：ACK 只表达受理结果，状态以投影行为准）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommandAck {
    /// 幂等身份（匿名命令为 `None`）。
    pub command_id: Option<String>,
    /// 受理状态。
    pub status: CommandAckStatus,
    /// 稳定原因码（`duplicate`／`stale` 时给出）。
    pub reason_code: Option<String>,
}

/// 幂等台账（进程内、有界；跨重启的重放保护不在本层——重启后按新命令执行，
/// 这与 4.2.0 基线“commandId 属于 connection epoch”的边界一致）。
#[derive(Debug, Default)]
pub struct CommandDedup {
    entries: std::collections::VecDeque<(String, u64)>,
}

impl CommandDedup {
    /// 空台账。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 已记录的指纹（同 ID 不同指纹 = 协议冲突）。
    fn fingerprint(&self, id: &str) -> Option<u64> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == id)
            .map(|(_, fingerprint)| *fingerprint)
    }

    fn record(&mut self, id: &str, fingerprint: u64) {
        self.entries.retain(|(existing, _)| existing != id);
        self.entries.push_back((id.to_string(), fingerprint));
        while self.entries.len() > MAX_COMMAND_DEDUP {
            self.entries.pop_front();
        }
    }

    fn forget(&mut self, id: &str) {
        self.entries.retain(|(existing, _)| existing != id);
    }

    /// 台账条目数（诊断与有界性测试）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 命令指纹（冲突检测，非安全职责：Debug 形状变化只影响“同 ID 换命令”的判定精度）。
fn command_fingerprint(command: &FrontendCommand) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{command:?}").hash(&mut hasher);
    hasher.finish()
}

/// 带身份执行写命令：`baseRevision` 校验 → `commandId` 重放判定 → 执行 → 记账。
///
/// 语义（与 whcode ACK 对齐）：
/// - `baseRevision < current_revision`：`stale`，**不执行**（客户端需拉最新投影重发）；
/// - 同 `commandId` 同命令：`duplicate`，**不重复执行**；
/// - 同 `commandId` 不同命令：显式 `invalid_state`（协议冲突，不猜哪条是原意）；
/// - 执行失败不记账（允许同 ID 重试，失败原因不被幂等吞掉）。
///
/// `current_revision` 由调用方给出（通常为当前会话投影的 `seq`）；匿名命令忽略它。
///
/// # Errors
///
/// 命令本身的前置校验／权限／存储错误，或 `commandId` 复用给不同命令时返回 [`WhError`]。
pub fn execute_envelope(
    conn: &mut Connection,
    policy: &dyn Policy,
    actor: &Actor,
    dedup: &mut CommandDedup,
    current_revision: u64,
    envelope: CommandEnvelope,
) -> Result<CommandAck, WhError> {
    let Some(command_id) = envelope.command_id.as_ref() else {
        execute_command(conn, policy, actor, &envelope.command)?;
        return Ok(CommandAck {
            command_id: None,
            status: CommandAckStatus::Accepted,
            reason_code: None,
        });
    };
    let id = command_id.as_str();
    if let Some(base) = envelope.base_revision
        && base < current_revision
    {
        return Ok(CommandAck {
            command_id: Some(id.to_string()),
            status: CommandAckStatus::Stale,
            reason_code: Some("base_revision_stale".to_string()),
        });
    }
    let fingerprint = command_fingerprint(&envelope.command);
    if let Some(previous) = dedup.fingerprint(id) {
        if previous == fingerprint {
            return Ok(CommandAck {
                command_id: Some(id.to_string()),
                status: CommandAckStatus::Duplicate,
                reason_code: Some("command_id_replayed".to_string()),
            });
        }
        return Err(WhError::invalid_state(format!(
            "commandId {id} 已用于另一条命令（协议冲突）"
        )));
    }
    match execute_command(conn, policy, actor, &envelope.command) {
        Ok(_) => {
            dedup.record(id, fingerprint);
            Ok(CommandAck {
                command_id: Some(id.to_string()),
                status: CommandAckStatus::Accepted,
                reason_code: None,
            })
        }
        Err(err) => {
            dedup.forget(id);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefaultPolicy, actor_with_all_capabilities};

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        conn
    }

    fn actor() -> Actor {
        actor_with_all_capabilities("facade-tester")
    }

    fn weak() -> Actor {
        Actor::new("weak", [])
    }

    #[test]
    fn session_lifecycle_roundtrip_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;

        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "门面会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建");
        let row = match outcome {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        let id = row.id.clone();

        for command in [
            FrontendCommand::SessionRename {
                session_id: id.clone(),
                title: "改名".to_string(),
                now_ms: now,
            },
            FrontendCommand::SessionArchive {
                session_id: id.clone(),
                archived: true,
                confirm: true,
                now_ms: now,
            },
        ] {
            let outcome = execute_command(&mut conn, &policy, &me, &command).expect("执行");
            assert!(matches!(outcome, CommandOutcome::Session(_)), "{command:?}");
        }
    }

    /// FR-623 核心：预览不写库不审计；确认才删除；权限拒绝三端同码（门面单点判定）。
    #[test]
    fn delete_preview_then_confirm_and_permission_denial() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;
        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "待删".to_string(),
                model: None,
                now_ms: now - 1_000,
            },
        )
        .expect("新建");
        let CommandOutcome::Session(row) = outcome else {
            panic!("应为 Session");
        };
        let events_before = whcode_count(&conn, "SELECT count(*) FROM events");
        let audit_before = whcode_count(&conn, "SELECT count(*) FROM audit");

        // 预览：不改状态。
        let preview = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionDelete {
                session_id: row.id.clone(),
                confirm: false,
                now_ms: now,
            },
        )
        .expect("预览");
        let CommandOutcome::SessionDeletePreview(p) = preview else {
            panic!("应为预览");
        };
        assert_eq!(p.selected_sessions, vec![row.id.clone()]);
        assert_eq!(
            whcode_count(&conn, "SELECT count(*) FROM sessions"),
            1,
            "预览不得删除"
        );
        assert_eq!(
            whcode_count(&conn, "SELECT count(*) FROM audit"),
            audit_before,
            "预览不得写执行审计"
        );

        // 确认：删除 + 审计。
        let executed = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionDelete {
                session_id: row.id.clone(),
                confirm: true,
                now_ms: now,
            },
        )
        .expect("确认删除");
        let CommandOutcome::SessionDeleted(result) = executed else {
            panic!("应为执行结果");
        };
        assert_eq!(result.deleted_sessions, vec![row.id]);
        assert_eq!(whcode_count(&conn, "SELECT count(*) FROM sessions"), 0);
        assert!(whcode_count(&conn, "SELECT count(*) FROM audit") > audit_before);
        let _ = events_before;

        // 权限拒绝：无能力调用者 → permission_denied（与 CUI/Web 同码同语义）。
        let weak_actor = weak();
        let err = execute_command(
            &mut conn,
            &policy,
            &weak_actor,
            &FrontendCommand::SessionNew {
                title: "越权".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect_err("无能力必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);
        assert!(!err.retryable);
    }

    /// 归档与删除同口径：预览不写库不审计，确认才更新并写 `session_archive` 审计（ADR-038）。
    #[test]
    fn archive_preview_then_confirm_writes_audit() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;
        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "待归档".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建");
        let CommandOutcome::Session(row) = outcome else {
            panic!("应为 Session");
        };
        let audit_before = whcode_count(&conn, "SELECT count(*) FROM audit");

        let preview = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionArchive {
                session_id: row.id.clone(),
                archived: true,
                confirm: false,
                now_ms: now,
            },
        )
        .expect("预览");
        let CommandOutcome::SessionArchivePreview {
            session,
            target_archived,
        } = preview
        else {
            panic!("应为归档预览");
        };
        assert!(!session.archived, "预览行须反映当前状态");
        assert!(target_archived, "预览须给出目标状态");
        assert_eq!(
            whcode_count(&conn, "SELECT count(*) FROM audit"),
            audit_before,
            "预览不得写审计"
        );
        let still_active: i64 = conn
            .query_row("SELECT count(*) FROM sessions WHERE archived", [], |r| {
                r.get(0)
            })
            .expect("统计");
        assert_eq!(still_active, 0, "预览不得改状态");

        let executed = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionArchive {
                session_id: row.id.clone(),
                archived: true,
                confirm: true,
                now_ms: now,
            },
        )
        .expect("确认归档");
        let CommandOutcome::Session(archived_row) = executed else {
            panic!("应为 Session");
        };
        assert!(archived_row.archived);
        assert_eq!(
            whcode_count(&conn, "SELECT count(*) FROM audit"),
            audit_before + 1,
            "确认归档须写一条审计"
        );
        let action: String = conn
            .query_row(
                "SELECT action FROM audit ORDER BY ts DESC, id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .expect("读取审计动作");
        assert_eq!(action, "session_archive");
    }

    /// purge 预览与确认经门面语义不变：confirm=false 由 store 拒绝（既有防线）。
    #[test]
    fn purge_preview_then_execute_requires_explicit_confirm() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;
        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "旧会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建");
        let CommandOutcome::Session(row) = outcome else {
            panic!("应为 Session");
        };
        // 把会话改旧（cutoff 之后）。
        conn.execute(
            "UPDATE sessions SET last_active_at = epoch_ms(?) WHERE id = ?",
            duckdb::params![1_000_i64, row.id],
        )
        .expect("改旧");
        let before_ms = 1_600_000_000_000_i64;

        let preview = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::PurgePreview {
                before_ms,
                now_ms: now,
            },
        )
        .expect("清理预览");
        let CommandOutcome::PurgePreview(p) = preview else {
            panic!("应为清理预览");
        };
        assert_eq!(p.selected_sessions, vec![row.id.clone()]);

        // confirm=false：purge_execute 的既有防线拒绝（不静默执行）。
        let refused = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::PurgeExecute {
                before_ms,
                confirm: false,
                now_ms: now,
            },
        );
        assert!(refused.is_err(), "未确认必须拒绝");
        assert_eq!(whcode_count(&conn, "SELECT count(*) FROM sessions"), 1);

        let executed = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::PurgeExecute {
                before_ms,
                confirm: true,
                now_ms: now,
            },
        )
        .expect("确认清理");
        let CommandOutcome::PurgeExecuted(result) = executed else {
            panic!("应为清理结果");
        };
        assert!(result.deleted_sessions.contains(&row.id));
    }

    fn whcode_count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |row| row.get(0)).expect("计数")
    }

    /// T391：fork／rewind／plan 经门面执行——与 CUI 同一入口、同码同语义。
    #[test]
    fn fork_rewind_and_plan_flow_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;

        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "源会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建");
        let CommandOutcome::Session(row) = outcome else {
            panic!("应为 Session");
        };
        let source = row.id.clone();

        let forked = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionFork {
                source_session: source.clone(),
                at_seq: 0,
                title: None,
                now_ms: now,
            },
        )
        .expect("分叉");
        let CommandOutcome::SessionForked(fork) = forked else {
            panic!("应为 SessionForked");
        };
        assert_eq!(fork.source_session, source);
        assert_eq!(fork.inherited_events, 0, "空分叉继承零事件");
        assert!(
            fork.session.title.contains("fork"),
            "缺省标题取源标题 (fork)"
        );

        // 回退要求会话有历史：播种一条 TurnFinished 事件（与 store 夹具同源口径）。
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'E-1', ?, NULL, NULL, NULL, 'TurnFinished',
                     CAST('{}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
            duckdb::params![source],
        )
        .expect("播种事件");

        let rewound = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionRewind {
                session_id: source.clone(),
                to_seq: 0,
            },
        )
        .expect("回退");
        let CommandOutcome::SessionRewound(view) = rewound else {
            panic!("应为 SessionRewound");
        };
        assert_eq!(view.target_seq, Some(0), "回退到会话起点");

        let planned = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionPlanSet {
                session_id: source.clone(),
                active: true,
            },
        )
        .expect("计划模式");
        let CommandOutcome::PlanSet(plan) = planned else {
            panic!("应为 PlanSet");
        };
        assert!(plan.active, "计划模式已开启");

        let switched = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionPermissionModeSet {
                session_id: source.clone(),
                mode: "yolo".to_string(),
            },
        )
        .expect("权限模式");
        let CommandOutcome::PermissionModeSet(mode) = switched else {
            panic!("应为 PermissionModeSet");
        };
        assert!(mode.yolo, "yolo 权限模式已开启");

        // 无能力调用者同码拒绝（FR-604 与端无关）。
        for command in [
            FrontendCommand::SessionFork {
                source_session: source.clone(),
                at_seq: 0,
                title: None,
                now_ms: now,
            },
            FrontendCommand::SessionRewind {
                session_id: source.clone(),
                to_seq: 0,
            },
            FrontendCommand::SessionPlanSet {
                session_id: source.clone(),
                active: false,
            },
            FrontendCommand::SessionPermissionModeSet {
                session_id: source.clone(),
                mode: "yolo".to_string(),
            },
            FrontendCommand::SessionRestore {
                session_id: source.clone(),
                exec_id: "TX-1".to_string(),
                workspace: std::env::temp_dir(),
                confirm: false,
            },
        ] {
            let err =
                execute_command(&mut conn, &policy, &weak(), &command).expect_err("无能力必须拒绝");
            assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);
        }
    }

    /// T391：前像恢复经门面——预览不写工作区，确认才执行；无前像 `not_found`。
    #[test]
    fn restore_previews_before_confirm_and_rejects_missing_exec() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_000_u64;
        let outcome = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "恢复会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建");
        let CommandOutcome::Session(row) = outcome else {
            panic!("应为 Session");
        };

        let err = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionRestore {
                session_id: row.id.clone(),
                exec_id: "TX-404".to_string(),
                workspace: std::env::temp_dir(),
                confirm: false,
            },
        )
        .expect_err("无前像必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::NotFound);
    }

    /// ADR-092／FR-800 批 3：审批规则写入与事件导出经门面——正向、权限拒绝、
    /// 导出有界与脱敏口径（弱权限同码拒绝）。
    #[test]
    fn rule_write_and_events_export_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let now = 1_700_000_000_100_u64;

        // 审批规则写入：allow 正向；弱权限 permission_denied。
        let ok = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::ApprovalRuleWrite {
                tool: "shell".to_string(),
                rule: ApprovalRule::Allow,
                now_ms: now,
            },
        )
        .expect("写入规则");
        assert!(matches!(
            ok,
            CommandOutcome::ApprovalRuleWritten { tool, rule }
                if tool == "shell" && rule == ApprovalRule::Allow
        ));
        let err = execute_command(
            &mut conn,
            &policy,
            &weak(),
            &FrontendCommand::ApprovalRuleWrite {
                tool: "shell".to_string(),
                rule: ApprovalRule::Deny,
                now_ms: now,
            },
        )
        .expect_err("弱权限不得写规则");
        assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);

        // 事件导出：先建会话，导出行有界且标脱敏；弱权限拒绝；越界 limit 拒绝。
        let session = match execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "导出会话".to_string(),
                model: None,
                now_ms: now,
            },
        )
        .expect("新建")
        {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        let export = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::EventsExport {
                session_id: session.id.clone(),
                after_seq: 0,
                limit: 10,
                level: TraceLevel::Redacted,
            },
        )
        .expect("导出");
        match export {
            CommandOutcome::EventsExported(view) => {
                assert_eq!(view.session_id, session.id);
                assert!(view.events.len() <= 10, "导出必须有界");
                assert!(view.redacted, "Redacted 级别须自注脱敏");
            }
            other => panic!("应为 EventsExported：{other:?}"),
        }
        let err = execute_command(
            &mut conn,
            &policy,
            &weak(),
            &FrontendCommand::EventsExport {
                session_id: session.id.clone(),
                after_seq: 0,
                limit: 10,
                level: TraceLevel::Redacted,
            },
        )
        .expect_err("弱权限不得导出");
        assert_eq!(err.code, whcode_domain::ErrorCode::PermissionDenied);
        let err = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::EventsExport {
                session_id: session.id,
                after_seq: 0,
                limit: 1001,
                level: TraceLevel::Redacted,
            },
        )
        .expect_err("越界 limit 必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    }

    /// ADR-092／FR-800 批 3：证书写命令在纯门面入口显式拒绝——需装配根注入
    /// CertPaths/CertAudit，不在此入口伪造成功（0 信任）。
    #[test]
    fn cert_write_requires_assembly_root_context() {
        let mut conn = migrated();
        let err = execute_command(
            &mut conn,
            &DefaultPolicy,
            &actor(),
            &FrontendCommand::CertWrite(CertWriteAction::ResetCa {
                kind: crate::cert::CaKind::Builtin,
                now_ms: 1_700_000_000_200,
            }),
        )
        .expect_err("证书写须经装配根门面，不接受纯门面入口");
        assert_eq!(err.code, whcode_domain::ErrorCode::NotSupported);
    }

    /// T439／FR-810：`commandId` 重放幂等——同 ID 同命令只执行一次，同 ID 换命令显式
    /// 拒绝；匿名命令保持既有行为。
    #[test]
    fn command_id_replay_is_idempotent() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let mut dedup = CommandDedup::new();
        let command = FrontendCommand::SessionNew {
            title: "幂等会话".to_string(),
            model: None,
            now_ms: 1_700_000_000_000,
        };
        let envelope = |title: &str| CommandEnvelope {
            command_id: Some(CommandId::parse("cmd-1").expect("合法 ID")),
            base_revision: None,
            client_id: None,
            command: FrontendCommand::SessionNew {
                title: title.to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        };
        let first = execute_envelope(&mut conn, &policy, &me, &mut dedup, 0, envelope("幂等会话"))
            .expect("首次执行");
        assert_eq!(first.status, CommandAckStatus::Accepted);
        assert_eq!(dedup.len(), 1);
        let sessions =
            crate::session::list_sessions(&conn, &policy, &me, false, 50).expect("列会话");
        assert_eq!(sessions.len(), 1);

        let replay = execute_envelope(&mut conn, &policy, &me, &mut dedup, 0, envelope("幂等会话"))
            .expect("重放返回 ACK");
        assert_eq!(replay.status, CommandAckStatus::Duplicate);
        assert_eq!(replay.reason_code.as_deref(), Some("command_id_replayed"));
        let sessions =
            crate::session::list_sessions(&conn, &policy, &me, false, 50).expect("列会话");
        assert_eq!(sessions.len(), 1, "重放不得重复执行");

        // 同 ID 换命令：协议冲突，显式拒绝（不猜原意）。
        let conflict =
            execute_envelope(&mut conn, &policy, &me, &mut dedup, 0, envelope("另一会话"));
        assert!(conflict.is_err(), "同 ID 不同命令必须拒绝");

        // 匿名命令仍可执行（既有调用路径不变）。
        let anonymous = execute_envelope(
            &mut conn,
            &policy,
            &me,
            &mut dedup,
            0,
            CommandEnvelope::anonymous(command),
        )
        .expect("匿名命令");
        assert_eq!(anonymous.status, CommandAckStatus::Accepted);
        assert_eq!(anonymous.command_id, None);
        let sessions =
            crate::session::list_sessions(&conn, &policy, &me, false, 50).expect("列会话");
        assert_eq!(sessions.len(), 2);
    }

    /// T439／FR-810：`baseRevision` 早于当前水位返回 `stale` 且不执行；相等时执行。
    #[test]
    fn stale_base_revision_is_rejected_without_executing() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let mut dedup = CommandDedup::new();
        let envelope = |base: u64| CommandEnvelope {
            command_id: Some(CommandId::parse("cmd-stale").expect("合法 ID")),
            base_revision: Some(base),
            client_id: None,
            command: FrontendCommand::SessionNew {
                title: "过期基线".to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        };
        let stale = execute_envelope(&mut conn, &policy, &me, &mut dedup, 7, envelope(3))
            .expect("stale 是正常 ACK");
        assert_eq!(stale.status, CommandAckStatus::Stale);
        assert_eq!(stale.reason_code.as_deref(), Some("base_revision_stale"));
        let sessions =
            crate::session::list_sessions(&conn, &policy, &me, false, 50).expect("列会话");
        assert!(sessions.is_empty(), "stale 命令不得执行");
        assert!(dedup.is_empty(), "stale 不记账");

        let fresh = execute_envelope(&mut conn, &policy, &me, &mut dedup, 7, envelope(7))
            .expect("基线相等可执行");
        assert_eq!(fresh.status, CommandAckStatus::Accepted);
        let sessions =
            crate::session::list_sessions(&conn, &policy, &me, false, 50).expect("列会话");
        assert_eq!(sessions.len(), 1);
    }

    /// T439／FR-810：`commandId` 是有界输入——空、超长与非法字符显式拒绝。
    #[test]
    fn command_id_validation_is_bounded_and_explicit() {
        assert!(CommandId::parse("").is_err());
        assert!(CommandId::parse("   ").is_err());
        assert!(CommandId::parse(&"a".repeat(MAX_COMMAND_ID_LEN + 1)).is_err());
        assert!(CommandId::parse("含中文").is_err());
        assert!(CommandId::parse("a b").is_err());
        assert!(CommandId::parse("cmd.1:A_B-c").is_ok());
    }

    /// T442／FR-813：已读标记经命令门面执行、返回更新行并留审计；撤销可逆。
    #[test]
    fn session_read_mark_roundtrip_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let created = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "未读会话".to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        )
        .expect("新建");
        let session = match created {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (9001, 'E-9001', ?, NULL, NULL, NULL, 'TurnStarted',
                     CAST('{}' AS JSON)::VARIANT, current_timestamp, 'redacted')",
            duckdb::params![session.id],
        )
        .expect("插入事件");

        let read = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionReadMark {
                session_id: session.id.clone(),
                read: true,
            },
        )
        .expect("标记已读");
        let read = match read {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        assert_eq!(read.unread, 0, "标记已读后未读清零");

        let unread = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionReadMark {
                session_id: session.id.clone(),
                read: false,
            },
        )
        .expect("撤销已读");
        let unread = match unread {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        assert_eq!(unread.unread, 1, "撤销后未读恢复");
        let (action,): (String,) = conn
            .query_row(
                "SELECT action FROM audit WHERE target LIKE 'session by id%'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("已读审计");
        assert_eq!(action, "session_read_mark");
    }

    /// T442／FR-813：草稿经命令门面保存、读取与清空；写入留审计。
    #[test]
    fn draft_commands_roundtrip_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let created = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "草稿会话".to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        )
        .expect("新建");
        let session = match created {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::DraftSave {
                session_id: session.id.clone(),
                body: "半句".to_string(),
            },
        )
        .expect("保存草稿");
        let loaded = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::DraftLoad {
                session_id: session.id.clone(),
            },
        )
        .expect("读取草稿");
        match loaded {
            CommandOutcome::Draft { body, .. } => assert_eq!(body.as_deref(), Some("半句")),
            other => panic!("应为 Draft：{other:?}"),
        }
        execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::DraftClear {
                session_id: session.id.clone(),
            },
        )
        .expect("清空草稿");
        let loaded = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::DraftLoad {
                session_id: session.id.clone(),
            },
        )
        .expect("再读草稿");
        match loaded {
            CommandOutcome::Draft { body, .. } => assert!(body.is_none(), "清空后不得有正文"),
            other => panic!("应为 Draft：{other:?}"),
        }
        let (action,): (String,) = conn
            .query_row(
                "SELECT action FROM audit WHERE target LIKE 'session by id%' AND action = 'session_draft'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("草稿审计");
        assert_eq!(action, "session_draft");
    }

    /// T442／FR-813：置顶经命令门面执行、返回更新行并留审计；取消置顶可逆。
    #[test]
    fn session_pin_roundtrip_through_facade() {
        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();
        let created = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "置顶会话".to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        )
        .expect("新建");
        let session = match created {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        assert!(!session.pinned);
        let pinned = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionPin {
                session_id: session.id.clone(),
                pinned: true,
            },
        )
        .expect("置顶");
        let pinned = match pinned {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        assert!(pinned.pinned, "置顶后返回行必须反映新状态");
        let (action,): (String,) = conn
            .query_row(
                "SELECT action FROM audit WHERE target LIKE 'sessions by id%'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("置顶审计");
        assert_eq!(action, "session_pin");

        let unpinned = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionPin {
                session_id: session.id.clone(),
                pinned: false,
            },
        )
        .expect("取消置顶");
        let unpinned = match unpinned {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };
        assert!(!unpinned.pinned, "取消置顶可逆");
    }

    /// T462／FR-832：待办读取走命令面；无快照是正确的空，有快照返回最新整表，
    /// 缺失会话按 `not_found` 报错而不是伪装空。
    #[test]
    fn todos_command_distinguishes_snapshot_empty_and_missing_session() {
        use duckdb::params;
        use whcode_domain::ErrorCode;

        let mut conn = migrated();
        let policy = DefaultPolicy;
        let me = actor();

        let missing = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::Todos {
                session_id: "S-404".to_string(),
            },
        )
        .expect_err("缺失会话必须报错");
        assert_eq!(missing.code, ErrorCode::NotFound);

        let created = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::SessionNew {
                title: "待办命令".to_string(),
                model: None,
                now_ms: 1_700_000_000_000,
            },
        )
        .expect("新建会话");
        let session = match created {
            CommandOutcome::Session(row) => row,
            other => panic!("应为 Session：{other:?}"),
        };

        let empty = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::Todos {
                session_id: session.id.clone(),
            },
        )
        .expect("无待办");
        match empty {
            CommandOutcome::Todos(view) => {
                assert_eq!(view.seq, None, "从未写过待办");
                assert!(view.items.is_empty());
                assert!(!view.truncated);
            }
            other => panic!("应为 Todos：{other:?}"),
        }

        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (1, 'EV-1', ?, NULL, NULL, NULL, 'TodoUpdated',
                     CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
            params![
                session.id,
                r#"{"items":[{"content":"写测试","status":"completed"}],"pending":0,"in_progress":0,"completed":1}"#
            ],
        )
        .expect("插入待办快照");

        let read = execute_command(
            &mut conn,
            &policy,
            &me,
            &FrontendCommand::Todos {
                session_id: session.id.clone(),
            },
        )
        .expect("读取快照");
        match read {
            CommandOutcome::Todos(view) => {
                assert_eq!(view.seq, Some(1));
                assert_eq!(
                    view.items,
                    vec![crate::todo::TodoEntry {
                        content: "写测试".to_string(),
                        status: "completed".to_string(),
                    }]
                );
            }
            other => panic!("应为 Todos：{other:?}"),
        }
    }

    /// 默认执行器：只实现 `execute`，其余方法走 trait 默认实现（未装配的端必须显式不支持）。
    struct MinimalExecutor;

    impl CommandExecutor for MinimalExecutor {
        fn execute(&self, _command: FrontendCommand) -> Result<CommandOutcome, WhError> {
            Err(WhError::invalid_state("测试执行器不处理命令"))
        }
    }

    #[test]
    fn default_executor_methods_fail_closed_without_assembly() {
        let executor = MinimalExecutor;
        for err in [
            executor.permission_mode("S-1").expect_err("权限模式未装配"),
            executor.verify_goal("S-1").expect_err("目标验证未装配"),
            executor
                .edit_replace("S-1", 1, false)
                .expect_err("编辑重置未装配"),
            executor.workspace_status().expect_err("工作区状态未装配"),
            executor
                .git_stage(&["a.rs".to_string()], true)
                .expect_err("Git 暂存未装配"),
            executor.git_commit("msg").expect_err("Git 提交未装配"),
        ] {
            assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
            assert!(err.message.contains("未装配"), "{err}");
        }
    }
}
