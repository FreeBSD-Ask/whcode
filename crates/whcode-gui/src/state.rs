//! 应用状态（Message、State 与 State 方法）。

use crate::*;

use std::collections::VecDeque;
use std::rc::Rc;

use iced::{Size, window};
use whcode_app::SessionSort;
use whcode_app::commands::{CommandExecutor, FrontendCommand};
use whcode_app::view_source::{
    CheckpointItem, PanelsSnapshot, SessionRow as ViewSessionRow, VIEW_COUNT, ViewId, ViewSnapshot,
    ViewSource,
};
use whcode_domain::WhError;
use whcode_domain::i18n::I18n;

/// side pane 标签（T443）：文件树、任务与会话 diff，共享右侧面板。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidePaneTab {
    /// 工作区文件树（懒加载）。
    Files,
    /// 当前会话任务。
    Tasks,
    /// 当前会话 diff（只读、有界）。
    Diff,
    /// 管道式 shell 终端（ADR-114）。
    Terminal,
    /// 后台 shell 任务（FR-814／T443）：只读状态与有界尾部。
    Bash,
}

/// 设置页分区（z.M.088／FR-816：二级导航与设置搜索）。分区对应高级面板内的区块标题；
/// [`Self::heading_key`] 同时用作导航药丸与搜索匹配的本地化标题。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    Appearance,
    Providers,
    Fonts,
    Hooks,
    Capabilities,
    Automation,
    SubagentModels,
    Usage,
    Shortcuts,
    Subagents,
    Skills,
    Mcp,
    McpTrust,
    Rules,
    Cert,
}

impl SettingsSection {
    /// 全部分区（固定顺序：即面板中的区块顺序）。
    pub(crate) const ALL: [SettingsSection; 15] = [
        SettingsSection::Appearance,
        SettingsSection::Providers,
        SettingsSection::Fonts,
        SettingsSection::Hooks,
        SettingsSection::Capabilities,
        SettingsSection::Automation,
        SettingsSection::SubagentModels,
        SettingsSection::Usage,
        SettingsSection::Shortcuts,
        SettingsSection::Subagents,
        SettingsSection::Skills,
        SettingsSection::Mcp,
        SettingsSection::McpTrust,
        SettingsSection::Rules,
        SettingsSection::Cert,
    ];

    /// 分区区块标题的 i18n 键（高级面板标题、导航药丸与搜索匹配共用）。
    pub(crate) fn heading_key(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "gui.settings.appearance",
            SettingsSection::Providers => "gui.settings.providers",
            SettingsSection::Fonts => "gui.settings.fonts",
            SettingsSection::Hooks => "gui.settings.hooks.title",
            SettingsSection::Capabilities => "gui.settings.capabilities.title",
            SettingsSection::Automation => "gui.settings.automation.title",
            SettingsSection::SubagentModels => "gui.settings.subagent.title",
            SettingsSection::Usage => "settings.panels.usage.title",
            SettingsSection::Shortcuts => "settings.panels.shortcuts.title",
            SettingsSection::Subagents => "settings.panels.subagents.title",
            SettingsSection::Skills => "settings.panels.skills.title",
            SettingsSection::Mcp => "settings.panels.mcp.title",
            SettingsSection::McpTrust => "gui.settings.mcp.title",
            SettingsSection::Rules => "settings.panels.rules.title",
            SettingsSection::Cert => "settings.panels.cert.title",
        }
    }
}

/// 可拖拽调整宽度的分隔条目标（z.M.072）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResizeTarget {
    /// 侧栏与主区之间（侧栏宽度）。
    Sidebar,
    /// 主区与 side pane 之间（side pane 宽度）。
    SidePane,
}

/// 一次分隔条拖拽（z.M.072）：按下时记基准宽度，首个移动点记起点横坐标；
/// 之后的移动按横坐标差值计算新宽度（RTL 方向相反）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResizeDrag {
    /// 被拖拽的分隔条。
    pub(crate) target: ResizeTarget,
    /// 按下时的有效宽度（px）。
    pub(crate) start_width: f32,
    /// 首个移动点横坐标（px）；尚未移动时为 `None`。
    pub(crate) start_x: Option<f32>,
}

/// 外壳容器宽度（窗口宽减左右内边距 `SP_2`；z.M.072）。
pub(crate) fn shell_container_width(window_width: f32) -> f32 {
    (window_width - 2.0 * SPF_2).max(0.0)
}

/// 侧栏宽度上限（z.M.072）：容器宽度的一半（上游比率 0.5），不低于最小宽度 264。
pub(crate) fn sidebar_max_width(container_width: f32) -> f32 {
    (container_width * SIDEBAR_MAX_RATIO).max(SIDEBAR_MIN_WIDTH)
}

/// 侧栏宽度夹紧（z.M.072）：最小 264，最大容器宽度一半。
pub(crate) fn clamp_sidebar_width(width: f32, container_width: f32) -> f32 {
    width.clamp(SIDEBAR_MIN_WIDTH, sidebar_max_width(container_width))
}

/// side pane 宽度上限（z.M.072）：为对话列保留 360 px 下限，不低于最小宽度 240。
pub(crate) fn side_pane_max_width(
    window_width: f32,
    sidebar_visible: bool,
    sidebar_width: f32,
) -> f32 {
    let mut room = shell_container_width(window_width);
    if sidebar_visible {
        room -= sidebar_width + SHELL_GAP;
    }
    (room - SHELL_GAP - CONVERSATION_MIN_WIDTH).max(SIDE_PANE_MIN_WIDTH)
}

/// side pane 宽度夹紧（z.M.072）：最小 240，最大为对话列保留 360 px 后的余量。
pub(crate) fn clamp_side_pane_width(
    width: f32,
    window_width: f32,
    sidebar_visible: bool,
    sidebar_width: f32,
) -> f32 {
    width.clamp(
        SIDE_PANE_MIN_WIDTH,
        side_pane_max_width(window_width, sidebar_visible, sidebar_width),
    )
}

/// side pane 未保存过宽度时的默认展开宽度（z.M.072；上游 `SIDE_PANE_DEFAULT_EXPANDED_RATIO
/// = 0.45`：相对对话列＋side pane 面板组宽度，不含侧栏与间距）。
pub(crate) fn default_side_pane_width(
    window_width: f32,
    sidebar_visible: bool,
    sidebar_width: f32,
) -> f32 {
    let mut body = shell_container_width(window_width);
    if sidebar_visible {
        body -= sidebar_width + SHELL_GAP;
    }
    body.max(0.0) * SIDE_PANE_DEFAULT_RATIO
}

/// 对话列宽度（z.M.072）：外壳容器宽减去可见列与其间距。
pub(crate) fn conversation_width(
    window_width: f32,
    sidebar_visible: bool,
    sidebar_width: f32,
    side_pane_open: bool,
    side_pane_width: f32,
) -> f32 {
    let mut width = shell_container_width(window_width);
    if sidebar_visible {
        width -= sidebar_width + SHELL_GAP;
    }
    if side_pane_open {
        width -= side_pane_width + SHELL_GAP;
    }
    width
}

/// 界面消息（按键、窗口事件与控件回调产生；无定时器）。
#[derive(Debug, Clone)]
pub(crate) enum Message {
    SelectView(ViewId),
    /// 从会话详情返回项目视图（T465 二级顶栏；清除选中并回到会话列表）。
    BackToProject,
    /// ADR-102：顺序切换视图（`Tab` 前进、`Shift+Tab` 后退），免记数字键。
    CycleView(i32),
    NextSession,
    /// ADR-102 功能对齐：点击侧栏任务行直接选中该会话并进入对话（whcode 行为）。
    SelectSession(usize),
    PrevSession,
    Refresh,
    CycleTheme,
    Resized(Size),
    /// 开始拖拽分隔条（z.M.072）：按下即进入拖拽，释放结束。
    ResizeStart(ResizeTarget),
    /// 分隔条拖动中的指针横坐标（z.M.072；仅拖拽期间订阅）。
    ResizeMove(f32),
    /// 结束拖拽并持久化面板宽度（z.M.072）。
    ResizeEnd,
    /// 聚焦分隔条（z.M.072）：点击时清除其他控件焦点并聚焦它（键盘调节入口）。
    ResizeFocus(ResizeTarget),
    /// 键盘调节分隔条宽度（z.M.072）：← = -1、→ = +1，每次 16 px。
    ResizeStep(ResizeTarget, i32),
    /// 键盘跳转分隔条宽度极值（z.M.072）：`false` = Home 最小、`true` = End 最大。
    ResizeExtreme(ResizeTarget, bool),
    // —— 对话（ADR-056）——
    /// 剖面名输入。
    ChatProviderChanged(String),
    /// 设置页两栏视图选中的剖面（z.M.089；只切换右侧模型目录，不改 composer 剖面）。
    SettingsProviderPick(String),
    /// 模型选择（T469／FR-839；取值来自当前剖面的模型目录）。
    ChatModelChanged(String),
    /// 思考档位选择（T469／FR-839；`None` = 自动，由协议层取模型默认档位）。
    ChatThinkingChanged(Option<String>),
    /// 思考档位循环切换（z.K.123：`Ctrl+T` 按声明顺序推进并回绕，不打开菜单）。
    CycleThoughtLevel,
    /// 提示词输入。
    ChatInputChanged(String),
    /// 复制一段文本到剪贴板（T464／FR-834：用户消息的复制入口）。
    CopyText(String),
    /// 以系统默认浏览器打开消息正文链接（z.M.135／FR-812；只允许 http/https）。
    OpenLink(String),
    /// 打开消息链接右键菜单（z.M.135：右键含链接的消息行；按行兜底，iced `rich_text` 不暴露
    /// 链接右键事件）。参数为该行的链接目标（按出现顺序，非空）。
    LinkMenuOpen(Vec<String>),
    /// 关闭消息链接右键菜单。
    LinkMenuClose,
    /// `$` 技能 mention 选择（T449／FR-820）：把末尾 `$query` 替换为 `$name `。
    SkillMentionPick(String),
    /// `#` 会话 mention 选择（z.M.082／FR-811）：把末尾 `#query` 替换为 `#标题 `。
    SessionMentionPick(String),
    /// `/` 候选目录选命令（z.M.083／FR-815）：输入框替换为 `/name `（等用户补参数或回车执行）。
    SlashPick(String),
    /// `/` 候选目录选技能（z.M.083／FR-820）：输入框替换为 `$name `（与 `$` 面板同等 mention 语义）。
    SlashSkillPick(String),
    /// 提交一轮对话（Phase 2：后台线程执行 `run_turn_with_progress`，界面不冻结）。
    ChatSubmit,
    /// 重试最近一条用户消息（z.M.076／FR-812：复用既有发送流程，不新起协议）。
    ChatRetry,
    /// turn 完成（后台线程 → oneshot → `Task::stream` 送达；`turn_running` 解除）。
    ChatDone(Result<String, WhError>),
    /// 关闭当前错误横幅（z.M.079／FR-812；只记录指纹，不清除错误状态）。
    ErrorBannerDismiss,
    /// 手动压缩完成（z.A.001／FR-810；后台线程 → oneshot → `Task::stream`）。
    CompactDone(Result<String, WhError>),
    /// 选区副会话创建完成（z.A.001／FR-810）：成功时切到子会话。
    SideSessionDone(Result<String, WhError>),
    /// 流式进度（累计块数；有损——通道满即丢弃）。
    ChatProgress(u64, String),
    /// 取消正在运行的调用（按请求 ID）。
    ChatCancel,
    /// 工具调用信号（T256／FR-743）：turn 运行期间经有界通道送达（丢帧可接受）。
    ToolSignal(whcode_app::turn::TurnSignal),
    /// 待审批请求（T256／FR-745）：turn 线程阻塞等待，界面给出四态决定。
    ApprovalPending(whcode_domain::approval::ApprovalRequest),
    /// 界面决定：四态之一（本回合／仅本次／记住规则／拒绝）。
    ApprovalDecide(whcode_domain::approval::ApprovalAnswer),
    // —— 会话/任务/清理操作（ADR-056）——
    /// 操作面板输入（标题／任务 ID）。
    OpInputChanged(String),
    /// 模型目录（T393／llm.models）：拉取剖面×模型摘要显示在对话视图。
    ShowModels,
    /// 技能目录（T449／FR-820）：`/skills` 只读列出工作区技能，不执行、不发送。
    ShowSkills,
    // —— 添加模型（ADR-102 修正：让“添加模型”在界面上真实存在）——
    /// 打开添加模型表单。
    OpenModelForm,
    /// 关闭添加模型表单（不写文件）。
    CloseModelForm,
    /// 表单文本字段变更（名称／端点／模型／密钥变量名）。
    ModelFieldChanged(ModelField, String),
    /// 表单协议变更（openai／anthropic／gemini／ollama／cohere）。
    ModelProtocolChanged(String),
    /// 保存模型（写配置文件；失败显式提示原因）。
    SaveModel,
    // —— @ 文件（ADR-102 功能对齐）——
    /// 打开文件候选面板（列出工作区文件）。
    OpenFilePicker,
    /// 切换计划模式（ADR-102 composer 切换器；读 `snapshot.plan_active` 取反）。
    /// T447：退出计划模式需人工确认（进入无需确认）。
    PlanToggle,
    /// 点击 composer 权限模式徽标（z.K.052／FR-813）：yolo→ask 直接收紧；
    /// ask→yolo 先进入风险确认（确认前不执行）。
    PermissionModeBadge,
    /// 切换工具搜索（z.B.012／FR-810）：延迟工具 schema 按需加载；缺省关。
    ToolSearchToggle,
    /// T447：确认退出计划模式（写操作恢复）。
    PlanExitConfirm,
    /// 风险确认后启用 yolo 权限模式（T442／FR-813）。
    YoloEnableConfirm,
    /// 任务视图在“按状态／按时间线”分组间切换（T442／FR-813）。
    TaskGroupToggle,
    /// 展开／收起某个后台任务的输出详情（FR-814／T443；同一任务再按即收起）。
    BackgroundExpand(String),
    /// 取消启用 yolo（保持 ask）。
    YoloEnableCancel,
    /// T447：取消退出，保持计划模式。
    PlanExitCancel,
    /// 文件候选的过滤词变更。
    FileQueryChanged(String),
    /// 把候选路径插入提示词末尾。
    InsertFile(String),
    /// 关闭文件候选面板。
    CloseFilePicker,
    // —— 附件选择面板（T463／FR-833）——
    /// 打开附件选择面板（候选与 `@ 文件` 同源，未接入索引时显式提示）。
    OpenAttachmentPicker,
    /// 附件候选的过滤词变更。
    AttachmentQueryChanged(String),
    /// 把候选路径加入附件（按文件数上限拒绝，可读反馈走 i18n 键）。
    AttachmentAdd(String),
    /// 拖拽文件到窗口（T463）：按工作区根归一为相对路径后加入附件。
    AttachmentDropped(std::path::PathBuf),
    /// 从 Composer 移除指定序号的附件。
    AttachmentRemove(usize),
    /// 打开附件预览（T463）：按预览落点路由；不可预览或未接入时显式反馈。
    AttachmentPreview(usize),
    /// 关闭附件选择面板。
    CloseAttachmentPicker,
    /// 打开文件预览候选（T446：同一候选源，选中后只读预览，不插入提示词）。
    OpenPreviewPicker,
    /// 关闭文件预览面板。
    ClosePreview,
    /// diff 视图：展开全部上下文／恢复折叠（T446 G3-04）。
    ToggleDiffFold,
    /// 置顶／取消置顶当前选中会话（T442／FR-813；经 FrontendCommand）。
    TogglePin,
    /// 标记当前选中会话已读／未读（T442／FR-813；读写游标，可撤销）。
    ToggleRead,
    /// 窗口关闭请求：先保存草稿再关闭（T442／FR-813）。
    WindowClose(window::Id),
    /// 打开辅助主视图（自动化／插件市场；T479／FR-849）。
    OpenAux(main_window::AuxView),
    /// 从辅助主视图返回工作区视图（T479）。
    CloseAux,
    /// 自绘窗控：最小化主窗口（T479；无边框窗口下使用，当前窗口有系统装饰）。
    WindowMinimize,
    /// 自绘窗控：最大化／还原主窗口（T479）。
    WindowToggleMaximize,
    /// 自绘窗控：请求关闭主窗口（T479；与 [`Message::WindowClose`] 同一保存路径）。
    WindowControlsClose,
    /// 主菜单开关（z.M.074／FR-814）：标题栏菜单的桌面入口。
    CaptionMenuToggle,
    /// 关闭主菜单（背景点击或 Esc）。
    CaptionMenuClose,
    /// 执行主菜单条目（z.M.074／FR-814；id 见 `CAPTION_MENU_GROUPS`）。
    CaptionMenuRun(&'static str),
    /// 在文件资源管理器中打开工作区（z.M.074；系统默认文件管理器）。
    OpenWorkspaceFolder,
    /// 退出（z.M.074）：先保存草稿再退出（与命令面板“退出”同一路径）。
    Quit,
    /// 拖动主视图顶栏（T479；仅无边框窗口的拖动区触发）。
    WindowDrag,
    /// 无边框窗口缩放带：开始拖动缩放（z.M.074／ADR-146 D2）。
    WindowResizeStart(window::Direction),
    /// 无边框窗口缩放带：释放（z.M.074／ADR-146 D2）。
    WindowResizeEnd,
    /// 标题栏右键：呼出系统窗口菜单（z.M.074／ADR-146 D4）。
    WindowSystemMenu,
    /// 窗口最大化状态回写（z.M.074／ADR-146 D5；`Resized` 查询 `is_maximized` 后送达）。
    WindowMaximized(bool),
    /// 主视图顶栏的帮助提示展开／收起（T479）。
    AuxHelpToggle,
    /// 设置分屏窗格数（T443／FR-814；1—4）。
    PaneCount(u8),
    /// 聚焦指定窗格（T443／FR-814）。
    PaneFocus(u8),
    /// 把会话分配给指定窗格（T443／FR-814；窗格内切换，不移动焦点）。
    PaneSelect(u8, Option<String>),
    /// 关闭指定窗格（T443／FR-814；至少保留一个；不停止会话）。
    PaneClose(u8),
    /// 焦点移到下一窗格（T443／FR-814）。
    FocusNextPane,
    /// 工具卡内联 diff 展开／折叠（T446；按 tool_call_id 定位卡片）。
    ToolDiffToggle(String),
    /// 设置面板：切换到指定主题并持久化（T445）。
    ThemeSet(GuiTheme),
    /// 设置面板：恢复默认外观（撤销偏好）。
    SettingsReset,
    /// 设置面板：重新查询字体安装状态。
    FontsRefresh,
    /// 设置面板：重新查询工作区 Hook 状态（T445／FR-816；只读）。
    HooksRefresh,
    /// 设置面板：重新查询扩展能力只读快照（z.J.045；不加载、不执行、不写文件）。
    CapabilitiesRefresh,
    /// 设置面板：显式信任指定 Hook 并持久化（T449／FR-820；写操作，经 `HooksSource`）。
    HookTrust(String),
    /// 设置面板：撤销指定 Hook 的持久信任（T449／FR-820；写操作，经 `HooksSource`）。
    HookRevoke(String),
    /// 设置面板：重新查询工作区 MCP 服务器信任状态（z.C.017／CWE-829；只读，不启动服务器）。
    McpTrustRefresh,
    /// 设置面板：显式登记当前工作区 MCP 信任并持久化（z.C.017；写操作，经 `McpTrustSource`）。
    McpTrust,
    /// 设置面板：撤销当前工作区 MCP 信任并持久化（z.C.017；写操作，经 `McpTrustSource`）。
    McpUntrust,
    /// 设置面板：重新查询工作区定时任务（T450／FR-821；只读，不调度）。
    AutomationRefresh,
    /// 设置面板：重新查询子代理模型覆盖三态（T470／FR-840；读用户级配置）。
    SubagentRefresh,
    /// 设置面板：恢复子代理模型覆盖为全部默认（T470／FR-840；写用户级配置）。
    SubagentReset,
    /// 设置面板：把某内置代理设为默认态（T470）。
    SubagentSetDefault(String),
    /// 设置面板：把某内置代理设为跟随主模型（T470）。
    SubagentSetInherit(String),
    /// 设置面板：打开某内置代理的“指定模型”表单（T470）。
    SubagentFormOpen(String),
    /// 设置面板：指定模型表单字段变更（T470）。
    SubagentFormField(SubagentFormField, String),
    /// 设置面板：保存指定模型表单（T470；写入用户级配置）。
    SubagentFormSave,
    /// 设置面板：取消指定模型表单（T470）。
    SubagentFormCancel,
    /// 设置面板：字号减小（步长 10，夹在 80..=160；T445／FR-816）。
    FontScaleDecrease,
    /// 设置面板：字号增大（步长 10，夹在 80..=160；T445／FR-816）。
    FontScaleIncrease,
    /// 设置面板：字号恢复默认（=100；撤销偏好）。
    FontScaleReset,
    /// 预览面板：以系统默认应用打开当前预览文件（T446 G3-03；仅白名单类型）。
    PreviewOpen,
    /// 打开操作面板（新建／重命名；破坏性命令先进入预览态）。
    OpStart(OpMode),
    /// 破坏性命令：先预览（confirm=false，不写库）。
    OpPreview,
    /// 破坏性命令：确认执行（confirm=true）。
    OpConfirm,
    /// 关闭操作面板（不执行任何写操作）。
    OpCancel,
    /// 任务重试（按下标索引 `snapshot.tasks`）。
    TaskRetry(usize),
    /// 任务中止（按下标索引）。
    TaskAbort(usize),
    /// 查看任务检查点（按下标索引 `snapshot.tasks`；FR-748）。
    TaskCheckpoints(usize),
    // —— B4 高级面板（T258、FR-749／750／751）——
    /// 打开／关闭高级面板（`s` 键；打开时在准备阶段取数）。
    TogglePanels,
    /// 重新读取面板数据（面板内刷新；不触库以外的副作用）。
    RefreshPanels,
    /// 设置页二级导航选择分区（z.M.088；`None` = 全部）。
    SettingsSectionPick(Option<SettingsSection>),
    /// 设置搜索词（z.M.088；按分区标题大小写不敏感过滤）。
    SettingsFilterChanged(String),
    /// 撤销一条本地审批规则（工具稳定名）。
    RevokeRule(String),
    // —— 侧栏（B2，FR-746）——
    /// 侧栏搜索词（标题/ID/阶段子串，本地过滤，不触库）。
    SessionFilterChanged(String),
    /// 内容检索词（T319／FR-780：按消息正文检索，经数据源命令）。
    ContentSearchChanged(String),
    /// 执行内容检索（输入框回车或按钮）。
    ContentSearchSubmit,
    /// 侧栏排序键（最近活跃/创建/标题）。
    SessionSortChanged(SessionSort),
    /// 侧栏翻页（T442／G2-06；-1 上一页，1 下一页）。
    SessionPage(i32),
    /// 打开任务草稿（T442／G2-06；未持久 pane，首发晋升）。
    OpenDraft,
    /// 关闭任务草稿（T442／G2-06；不删除任何会话）。
    CloseDraft,
    /// 展开／收起右侧 side pane（T443）。
    ToggleSidePane,
    /// 切换 side pane 标签（T443）。
    SideTab(SidePaneTab),
    /// 展开／收起文件树目录（T443；懒加载）。
    SideToggleDir(String),
    /// 重新加载文件树根（T443）。
    SideReload,
    /// side pane 打开文件（T443；只读预览）。
    SideFileOpen(String),
    /// 关闭 side pane（T443）。
    SideClose,
    /// 展开／收起 Changes 浮层（T465／FR-835；只读快照，不触库）。
    ChangesToggle,
    /// 关闭 Changes 浮层。
    ChangesClose,
    /// 在系统默认应用打开变更文件（T465／FR-835；不内嵌浏览器）。
    ChangesOpenFile(String),
    /// 复制变更文件的相对路径引用（T465／FR-835）。
    ChangesCopyPath(String),
    /// 刷新工作区顶栏状态（T465／FR-835；显式刷新，无定时器）。
    WorkspaceStatusRefresh,
    /// 展开／收起顶部 Git 浮层（T465 续；条目只读，暂存／提交走写面）。
    GitToggle,
    /// 关闭顶部 Git 浮层。
    GitClose,
    /// 暂存／取消暂存一条路径（T465／FR-835；写面，审计先于执行）。
    GitStageToggle {
        path: String,
        stage: bool,
    },
    /// Git 提交说明输入变化。
    GitCommitInputChanged(String),
    /// 准备提交：校验说明进入确认态（不执行）。
    GitCommitPrepare,
    /// 确认提交（审计→`git commit -F -`→刷新状态）。
    GitCommitConfirm,
    /// 取消提交确认（保留输入）。
    GitCommitCancel,
    /// 分享预检：材料计数与确认令牌（T474／FR-844；不写盘）。
    SharePlanStart,
    /// 确认导出（携带预检令牌；材料变化即拒绝）。
    ShareConfirm,
    /// 取消分享（不生成包、无残留）。
    ShareCancel,
    /// 撤销预检：校验已导出包并给确认令牌（T474／FR-844；不删除）。
    ShareRevokeStart,
    /// 确认撤销（携带预检令牌；令牌不符即拒绝且不删除）。
    ShareRevokeConfirm,
    /// 取消撤销（保留已导出包）。
    ShareRevokeCancel,
    /// 收起／展开侧栏（T479；收起时主区占满，主视图顶栏让出安全区）。
    SidebarToggle,
    /// 展开／收起 Activity 胶囊详情（T462／FR-832；只读工具卡快照）。
    ActivityToggle,
    /// 关闭 Activity 详情。
    ActivityClose,
    /// 打开活动历史目录（z.M.107；只读子代理运行历史快照）。
    ActivityCatalogOpen,
    /// 关闭活动历史目录。
    ActivityCatalogClose,
    /// 展开／收起 Todo 胶囊详情（T462／FR-832；只读待办快照）。
    TodoToggle,
    /// 关闭 Todo 详情。
    TodoClose,
    /// 轮次导航 rail 悬停（T464／FR-834；`None` = 离开）。
    RailHover(Option<usize>),
    /// 跳转到第 n 个 query（按相对偏移滚动）。
    RailJump(usize),
    /// 开始编辑第 n 条用户消息（预填草稿并显示编辑状态条）。
    EditStart(usize),
    /// 取消编辑（不发送、不写库）。
    EditCancel,
    /// 切换“编辑时同时重置文件”（T463／FR-833；默认关闭）。
    EditResetToggle,
    /// 终端行输入变更（ADR-114）。
    TerminalInputChanged(String),
    /// 终端执行当前行（ADR-114）。
    TerminalSubmit,
    /// 终端输出事件（订阅流交付；ADR-114）。
    TerminalOutput(TerminalEvent),
    /// 是否展示归档分段（含归档时活跃在前、归档在后）。
    SessionArchivedToggled(bool),
    /// Esc：有面板时取消面板，否则退出。
    EscapeKey,
    // —— ADR-091／FR-799 读面详情——
    /// 事件详情（按 `snapshot.events` 下标；`e` 键，经 `ViewSource::event_detail`）。
    EventDetail(usize),
    // —— 命令面板与快捷键（T444／FR-815）——
    /// 平台主修饰键／Alt 组合键（`Ctrl+K` 等）；按注册表生效绑定派发。
    Shortcut(palette::Shortcut),
    /// 命令面板查询词。
    PaletteQueryChanged(String),
    /// 命令面板范围筛选（`All` ＋ 六来源）。
    PaletteScope(palette::Scope),
    /// 命令面板选中上／下移（`-1`／`+1`，循环）。
    PaletteMove(i32),
    /// 执行当前选中命令（Enter）。
    PaletteConfirm,
    /// 鼠标点选并执行指定行（下标对当前过滤结果）。
    PaletteRun(usize),
    /// 关闭命令面板（Esc／再按一次面板快捷键）。
    PaletteClose,
    /// 字符键（门控在 update：对话视图／操作面板打开时忽略全局快捷键）。
    Key(char),
}

/// 应用状态：只读快照 + 交互状态（对话与写操作，ADR-056）。
pub(crate) struct State {
    pub(crate) source: Rc<dyn ViewSource>,
    pub(crate) texts: I18n,
    /// 主题（同时用于 iced 主题与滚动条样式）。
    pub(crate) theme: GuiTheme,
    /// 字号缩放百分比（T445／FR-816）：默认 100，范围 80..=160。
    pub(crate) font_scale: u8,
    pub(crate) view: ViewId,
    /// 会话选择位置（`None` = 未选择）。
    pub(crate) selected: Option<usize>,
    /// 任务草稿（T442／G2-06）：草稿 pane 未持久，首次发送晋升为正式会话。
    pub(crate) draft_active: bool,
    /// 会话 ID清单（准备层给出，`j`/`k` 在其中移动）。
    pub(crate) session_ids: Vec<String>,
    /// 当前视图快照。
    pub(crate) snapshot: ViewSnapshot,
    /// 上下文窗口徽标（z.E.023／FR-816）：Chat 视图准备层从 `ViewId::Context` 快照的
    /// `context_summary` 读取；空＝无数据，不占位（不伪造数值）。
    pub(crate) context_badge: String,
    /// 当前窗口逻辑尺寸（状态栏显示，FR-712 口径）。
    pub(crate) size: Size,
    /// 写命令执行器（`None` = 装配未接入，写操作显式提示）。
    pub(crate) executor: Option<Rc<dyn CommandExecutor>>,
    /// LLM 执行器（`None` = 装配未接入，对话显式提示）。`Arc`：ChatSubmit 时克隆进
    /// 后台线程（Phase 2）。
    pub(crate) llm: Option<std::sync::Arc<dyn GuiLlmExecutor>>,
    /// turn 运行中（后台线程持有连接锁）：期间除进度/完成/窗口事件外的一切交互
    /// 冻结在当前画面（数据锁被占用，冻结优于阻塞等待）。
    pub(crate) turn_running: bool,
    /// 运行中 turn 的投喂队列（z.A.002／FR-808，ADR-100）：提交时建立并交给执行器；
    /// 运行中提交普通提示投喂进同一队列（只触内存），完成后释放。
    pub(crate) steer: Option<whcode_app::turn::SteerHandle>,
    /// 工具搜索开关（z.B.012／FR-810）：composer 显式切换，缺省关；
    /// 提交时快照进执行器，跨 turn 保留（显式设置，不随 turn 结束回退）。
    pub(crate) tool_search: bool,
    /// 当前 turn 的预生成请求 ID（ADR-087 修订）：取消按钮直达执行器，不再从
    /// 完成摘要反解析；完成后随 ChatDone 复位。
    pub(crate) active_request_id: Option<String>,
    /// 当前 turn 的累计块数（进度回调经有损通道送达）。
    pub(crate) chat_progress: u64,
    /// 当前 turn 的流式正文缓冲（FR-741 逐块增量呈现；有界——
    /// `CHAT_STREAMING_CAP_BYTES` 截断，turn 输出预算 1 MiB 为天然上界）。
    pub(crate) chat_streaming: String,
    /// 对话历史缓存（FR-741：提交前与完成后各刷新一次——turn 运行期间连接锁
    /// 被后台线程持有，**不得**触库读历史；缓存渲染另有条数封顶）。
    pub(crate) chat_history: Vec<(String, String)>,
    /// 对话视图：剖面名（默认取执行器剖面清单首项）。
    pub(crate) chat_provider: String,
    /// 对话视图：模型覆盖（T469／FR-839；`None` = 剖面默认模型）。
    pub(crate) chat_model: Option<String>,
    /// 对话视图：思考档位（T469／FR-839；`None` = 自动，由协议层取模型默认档位）。
    pub(crate) chat_thinking: Option<String>,
    /// 子代理并发（z.F.028／FR-826）：`(在途, 上限)`；`None`＝未接线或无子代理运行时。
    pub(crate) subagent_concurrency: Option<(usize, usize)>,
    /// 剖面模型目录缓存（T469／FR-839；`None` = 未读取或读取失败，错误另存）。
    chat_catalogue: Option<Vec<whcode_app::llm::ProfileCatalogue>>,
    /// 模型目录读取失败文案（未接线／剖面不可用时显式，不伪造目录）。
    chat_catalogue_error: Option<String>,
    /// 设置页两栏视图选中的剖面（z.M.089；`None` = 未选，默认取当前剖面或首项）。
    pub(crate) settings_provider: Option<String>,
    /// 对话视图：提示词输入。
    pub(crate) chat_input: String,
    /// composer prompt 历史（z.M.084／FR-811）：有界 30 条，与 Web localStorage 同口径；
    /// 连续重复（trim 后相同）不追加，读路径不去重。
    pub(crate) prompt_history: Vec<String>,
    /// 历史浏览游标（`None` = 未浏览，正在编辑原草稿）。
    pub(crate) prompt_history_index: Option<usize>,
    /// 进入浏览前的原草稿（下翻越过末条时恢复）。
    pub(crate) prompt_history_draft: String,
    /// turn 提交时的提示词快照（z.M.084：成功完成后才写入历史，失败不污染）。
    pub(crate) pending_prompt_history: Option<String>,
    /// 草稿归属会话（T442）：切换会话时据此保存／恢复，避免把 A 的草稿写给 B。
    draft_owner: Option<String>,
    /// 上次已持久化的草稿内容；与当前输入相同则跳过写入（避免每次切换都留审计）。
    draft_saved: Option<String>,
    /// 当前会话文件变更摘要（T442／G2-03；最近 N 条，按路径聚合）。
    pub(crate) file_changes: Option<Vec<(String, i64)>>,
    /// 当前会话待办快照（T462／FR-832；最近一次整表替换，有界）。
    pub(crate) todos: Option<whcode_app::todo::TodoView>,
    /// Todo 胶囊详情是否展开（T462／FR-832；只读快照）。
    pub(crate) todo_open: bool,
    /// Changes 浮层是否展开（T465／FR-835；消费既有只读快照，不另开查询）。
    pub(crate) changes_open: bool,
    /// 顶部 Git 浮层是否展开（T465 续；列出 porcelain 变更条目，只读）。
    pub(crate) git_open: bool,
    /// 分享来源（T474／FR-844；`None` = 未接入）。
    pub(crate) share_source: Option<Rc<dyn ShareSource>>,
    /// 分享预检结果（材料计数、降级摘要与确认令牌；`None` = 未预检）。
    pub(crate) share_plan: Option<whcode_app::share::SharePlan>,
    /// 分享反馈（预检失败、导出结果或未接入说明）。
    pub(crate) share_status: Option<String>,
    /// 最近一次成功导出的工作区相对路径（撤销入口据此定位；`None` = 本次会话未导出）。
    pub(crate) share_last_out: Option<String>,
    /// 撤销预检结果（`None` = 未预检；撤销确认后清空）。
    pub(crate) share_revoke: Option<whcode_app::share::ShareRevokePlan>,
    /// Activity 胶囊详情是否展开（T462／FR-832；只读工具卡快照）。
    pub(crate) activity_open: bool,
    /// 活动历史目录是否展开（z.M.107；只读子代理运行历史快照）。
    pub(crate) activity_catalog_open: bool,
    /// 轮次导航 rail 当前悬停的 query 序号（T464／FR-834；只影响条宽）。
    pub(crate) rail_hover: Option<usize>,
    /// 正在编辑的用户消息序号（从 0 起；`None` = 普通发送；T464／FR-834）。
    pub(crate) editing_user: Option<usize>,
    /// 编辑时是否同时重置被回退轮次改过的文件（T463／FR-833；默认只回退对话）。
    pub(crate) edit_reset_files: bool,
    /// 有界通知队列（T442／G2-03；最多 8 条，超出丢最旧）。
    pub(crate) notices: std::collections::VecDeque<(String, String)>,
    /// 当前 turn 的会话（完成通知路由用）。
    pub(crate) active_turn_session: Option<String>,
    /// 分屏窗格数（T443／FR-814；1—4）。
    pub(crate) pane_count: u8,
    /// 焦点窗格（0 起；`< pane_count`）。
    pub(crate) pane_focus: u8,
    /// 各窗格会话（固定 4 槽，只有前 `pane_count` 个有效）。
    pub(crate) pane_sessions: [Option<String>; 4],
    /// 各窗格宽度比例（与 `pane_count` 对应槽有效）。
    pub(crate) pane_widths: [f32; 4],
    /// 非焦点窗格的对话预览缓存（每窗格至多 `PANE_PREVIEW_ENTRIES` 条）。
    pub(crate) pane_previews: [Vec<(String, String)>; 4],
    /// 模型目录摘要（T393／llm.models；`None`＝未请求）。
    pub(crate) model_status: Option<String>,
    /// 对话视图：最近一次结果摘要或错误（不复制模型正文）。
    pub(crate) chat_last: Option<String>,
    /// 当前 pane 的权威错误横幅（z.M.079／FR-812）：只保留最近一次失败；关闭只记录
    /// 指纹，不清除 `chat_last`／`op_feedback` 里的错误状态。
    pub(crate) error_banner: Option<whcode_app::error_banner::BannerError>,
    /// 当前 pane 已关闭的错误指纹（有界 20；切换会话时清空）。
    pub(crate) dismissed_errors: whcode_app::error_banner::DismissedBanners,
    /// 操作面板模式（`None` = 关闭）。
    pub(crate) op_mode: Option<OpMode>,
    /// 操作面板输入（标题／任务 ID）。
    pub(crate) op_input: String,
    /// 操作面板反馈行（预览结果或错误）。
    pub(crate) op_feedback: Option<String>,
    /// 侧栏搜索词（FR-746；本地过滤，不触库）。
    pub(crate) session_filter: String,
    /// 侧栏分页序号（T442／G2-06；每页 `SIDEBAR_SESSION_ROWS` 条，数据源本身有上限）。
    pub(crate) session_page: usize,
    /// 内容检索词（T319／FR-780；经数据源命令，最新命中优先）。
    pub(crate) content_query: String,
    /// 内容检索命中（有界：默认 20 条；检索失败时清空并写状态行）。
    pub(crate) content_hits: Vec<whcode_app::ContentHit>,
    /// 内容检索状态行（错误或计数摘要；`None` = 无）。
    pub(crate) content_status: Option<String>,
    /// 侧栏排序键。
    pub(crate) session_sort: SessionSort,
    /// 是否展示归档分段。
    pub(crate) session_show_archived: bool,
    /// 未过滤的会话行（目录视图的原始集合；过滤/排序只作用于快照副本）。
    pub(crate) all_sessions: Vec<ViewSessionRow>,
    /// 侧栏常驻会话目录（ADR-102 功能对齐）：过滤＋排序后的结果，任何视图下都在，
    /// 与主区当前快照解耦——whcode 的侧栏任务列表同样常驻。
    pub(crate) sidebar_sessions: Vec<ViewSessionRow>,
    /// 工作区目录名（侧栏“项目”分区；空串表示装配未提供）。
    pub(crate) workspace_name: String,
    /// 工作区根目录（T463 拖拽附件归一化；`None` = 未注入，拖拽显式拒绝）。
    pub(crate) workspace_root: Option<std::path::PathBuf>,
    /// 工作区 Git 状态（T465／FR-835；显式刷新，`None` = 尚未取得）。
    pub(crate) workspace_status: Option<whcode_app::workspace::WorkspaceStatus>,
    /// 工作区状态失败原因（未接线或进程失败；与快照互斥）。
    pub(crate) workspace_status_error: Option<String>,
    /// Git 提交说明输入（T465／FR-835；提交确认后清空）。
    pub(crate) git_commit_message: String,
    /// 已校验待确认的提交说明（`Some` = 确认态；不等于输入即重新准备）。
    pub(crate) git_commit_confirm: Option<String>,
    /// Git 写面反馈（暂存／提交结果或失败原因）。
    pub(crate) git_write_status: Option<String>,
    /// 模型配置写面（`None` = 未接入，保存时显式提示）。
    pub(crate) model_editor: Option<Rc<dyn ModelEditor>>,
    /// 添加模型表单（`Some` = 表单打开）。
    pub(crate) model_form: Option<ModelDraft>,
    /// 表单反馈（保存成功路径或失败原因）。
    pub(crate) model_form_status: Option<String>,
    /// 工作区文件索引（`None` = 未接入）。
    pub(crate) file_index: Option<Rc<dyn FileIndex>>,
    /// 文件候选面板：过滤词与命中（`Some` = 面板打开）。
    pub(crate) file_picker: Option<(String, Vec<String>)>,
    /// 候选面板用途：插入提示词或只读预览。
    pub(crate) file_picker_mode: FilePickerMode,
    /// Composer 附件（T463／FR-833；有界，最多 `whcode_app::media::MAX_ATTACHMENTS`）。
    pub(crate) attachments: Vec<ComposerAttachment>,
    /// 附件选择面板：过滤词与候选路径（`Some` = 面板打开）。
    pub(crate) attachment_picker: Option<(String, Vec<String>)>,
    /// 附件操作反馈行（超限拒绝／未接入；`None` = 无反馈）。
    pub(crate) attachment_feedback: Option<String>,
    /// 工作区文件只读预览（T446；`None` = 未打开或未接入）。
    pub(crate) file_previewer: Option<Rc<dyn FilePreviewer>>,
    /// 工作区文件树（T443 side pane）。
    pub(crate) workspace_tree: Option<Rc<dyn WorkspaceTree>>,
    /// 右侧面板是否展开。
    pub(crate) side_pane_open: bool,
    /// 右侧面板活动标签。
    pub(crate) side_tab: SidePaneTab,
    /// 已加载目录（key = 相对目录；空串为根）。
    pub(crate) tree_entries: std::collections::BTreeMap<String, FileTreeListing>,
    /// 已展开目录。
    pub(crate) tree_expanded: std::collections::BTreeSet<String>,
    /// 文件树状态行（加载失败等；成功时清空）。
    pub(crate) tree_status: Option<String>,
    /// side pane 内的文件预览（与对话区预览独立）。
    pub(crate) side_preview: Option<FilePreview>,
    /// side pane 任务标签的只读快照（选中会话变化时重取）。
    pub(crate) side_tasks: Vec<whcode_app::view_source::TaskRow>,
    /// 任务视图是否按时间线分组（false＝按状态；T442／FR-813）。
    pub(crate) task_timeline: bool,
    /// 已展开详情的后台任务 id（`None`＝全部收起）。
    pub(crate) background_expanded: Option<String>,
    /// 后台 shell 任务行与最近一次读取错误（FR-814／T443）。
    pub(crate) background_tasks: Vec<BackgroundTaskRow>,
    pub(crate) background_error: Option<String>,
    pub(crate) background_source: Option<Rc<dyn BackgroundTaskSource>>,
    /// side pane diff 标签的行（选中会话变化时重取；渲染层再有界）。
    pub(crate) side_diff: Vec<whcode_app::view_source::DiffLine>,
    /// 终端宿主（ADR-114；`None` = 未接入）。
    pub(crate) terminal_host: Option<Rc<dyn TerminalHost>>,
    /// 当前终端会话（单会话上限；关闭标签或重载时回收）。
    pub(crate) terminal_session: Option<Box<dyn TerminalSession>>,
    /// 终端输出通道（订阅身份；关闭后置 `None`）。
    pub(crate) terminal_channel: Option<TerminalChannel>,
    /// 终端输出行（有界环形，渲染再有界）。
    pub(crate) terminal_lines: VecDeque<String>,
    /// 终端输出缓冲的累计字节数（ADR-115 不变量：与行数同为上限）。
    pub(crate) terminal_bytes: usize,
    /// 终端输出是否已截断。
    pub(crate) terminal_truncated: bool,
    /// 终端状态行（未接入／启动失败／进程退出；显式，不伪造）。
    pub(crate) terminal_status: Option<String>,
    /// 终端行输入。
    pub(crate) terminal_input: String,
    /// 当前预览（路径／内容／截断标记；`Some` = 面板打开）。
    pub(crate) preview: Option<FilePreview>,
    /// 预览错误行（读取失败原因；`None` = 无）。
    pub(crate) preview_status: Option<String>,
    /// 目标命令待执行队列（T447／FR-818）：运行中按提交顺序排队，回合结束后依次执行；
    /// 容量 [`GOAL_QUEUE_CAPACITY`]，满则显式拒绝（不静默丢弃）。
    pub(crate) pending_goal: VecDeque<PendingGoalCommand>,
    /// 计划模式退出确认（T447：退出需人工确认；`false` = 无待确认）。
    pub(crate) plan_exit_pending: bool,
    /// 权限模式切到 yolo 的风险确认待决（确认前不执行，可取消）。
    pub(crate) yolo_pending: bool,
    /// 当前会话权限模式视图（z.K.052／FR-813 徽标）：`None` = 未读取或读取失败。
    pub(crate) permission_mode: Option<whcode_app::permission_mode::PermissionModeView>,
    /// 权限模式读取失败原因（显式可见；成功读取时清空）。
    pub(crate) permission_mode_status: Option<String>,
    /// diff 是否展开全部上下文（T446 G3-04；默认折叠，仅变更与邻近上下文可见）。
    pub(crate) diff_expanded: bool,
    /// 界面偏好读写（T445；`None` = 未接入）。
    pub(crate) settings: Option<Rc<dyn SettingsStore>>,
    /// 偏好保存反馈（成功后路径或失败原因；`None` = 无）。
    pub(crate) settings_status: Option<String>,
    /// 字体状态来源与上次查询结果（T445；`None` = 未接入／未查询）。
    pub(crate) fonts_source: Option<Rc<dyn FontsSource>>,
    pub(crate) fonts: Option<Vec<FontRow>>,
    /// 字体查询反馈（错误或未接入说明）。
    pub(crate) fonts_status: Option<String>,
    /// 工作区 Hook 状态来源与上次查询结果（T445／FR-816；`None` = 未接入／未查询）。
    pub(crate) hooks_source: Option<Rc<dyn HooksSource>>,
    pub(crate) hooks: Option<Vec<HookStatusRow>>,
    /// Hook 查询反馈（错误或未接入说明）。
    pub(crate) hooks_status: Option<String>,
    /// 工作区 MCP 服务器信任来源与上次查询结果（z.C.017／CWE-829；`None` = 未接入／未查询）。
    pub(crate) mcp_trust_source: Option<Rc<dyn McpTrustSource>>,
    pub(crate) mcp_trust: Option<bool>,
    /// MCP 信任读取反馈（错误或未接入说明）。
    pub(crate) mcp_trust_status: Option<String>,
    /// MCP 信任写操作反馈（登记／撤销结果或失败原因）。
    pub(crate) mcp_trust_note: Option<String>,
    /// 扩展能力只读快照（z.J.045；设置页静态展示；`None` = 未查询或读取失败）。
    pub(crate) capabilities: Option<whcode_app::capabilities::CapabilitySnapshot>,
    /// 能力快照读取反馈（错误或未注入工作区根说明）。
    pub(crate) capabilities_status: Option<String>,
    /// 工作区自动化任务来源与上次查询结果（T450／FR-821；`None` = 未接入／未查询）。
    pub(crate) automation_source: Option<Rc<dyn AutomationSource>>,
    pub(crate) automation_tasks: Option<Vec<AutomationTaskRow>>,
    /// 自动化任务查询反馈（错误或未接入说明）。
    pub(crate) automation_status: Option<String>,
    /// 辅助主视图（自动化／插件市场；T479／FR-849）：`None`＝工作区视图。
    pub(crate) aux_view: Option<main_window::AuxView>,
    /// 主视图顶栏帮助提示是否展开（T479）。
    pub(crate) aux_help: bool,
    /// 主视图顶栏配置（窗控风格与圆角口径由平台层注入；z.M.074 起无边框窗口下画自绘窗控）。
    pub(crate) main_chrome: main_window::Chrome,
    /// 主窗口当前是否最大化（z.M.074／ADR-146 D5；`Resized` 回写 `is_maximized`）。
    pub(crate) window_maximized: bool,
    /// 侧栏是否收起（T479；收起后主区占满，顶栏左侧让出安全区）。
    pub(crate) sidebar_collapsed: bool,
    /// 侧栏期望宽度（px，z.M.072；默认 264，可拖拽调整；显示时按容器宽度夹紧）。
    pub(crate) sidebar_width: f32,
    /// side pane 期望宽度（px，z.M.072；`None` = 未调整，显示时按默认比例 45% 与
    /// 对话列下限计算；已调整过则按容器宽度夹紧）。
    pub(crate) side_pane_width: Option<f32>,
    /// 当前的分隔条拖拽（z.M.072；`None` = 未拖拽）。
    pub(crate) resize_drag: Option<ResizeDrag>,
    /// 子代理模型覆盖来源与上次查询结果（T470／FR-840；`None` = 未接入／未查询）。
    pub(crate) subagent_source: Option<Rc<dyn SubagentModelSource>>,
    pub(crate) subagent_rows: Option<Vec<SubagentModelRow>>,
    /// 子代理模型覆盖的来源反馈（错误、未接入或重置结果）。
    pub(crate) subagent_status: Option<String>,
    /// 指定模型表单（T470；`None` = 关闭）。
    pub(crate) subagent_form: Option<SubagentForm>,
    /// 最近一次查看的检查点（FR-748；空＝尚未查看）。
    pub(crate) checkpoints: Vec<CheckpointItem>,
    /// 检查点所属任务。
    pub(crate) checkpoint_task: Option<String>,
    /// 工具卡（T256／FR-743）：本次对话期间的调用状态（有界，旧卡先移除）。
    pub(crate) tool_cards: Vec<ToolCard>,
    /// 当前待审批请求（T256／FR-745；`None` = 无）。
    pub(crate) approval: Option<whcode_domain::approval::ApprovalRequest>,
    /// 审批反馈行（决定结果或错误）。
    pub(crate) approval_status: Option<String>,
    /// 本次 turn 的审批应答面（turn 运行期间存在；决定经它交给等待线程）。
    pub(crate) approvals: Option<std::sync::Arc<GuiApprovals>>,
    /// 高级面板是否打开（T258；`s` 切换）。
    pub(crate) panels_open: bool,
    /// 高级面板快照（准备阶段生成；turn 运行期间不刷新）。
    pub(crate) panels: PanelsSnapshot,
    /// 面板反馈行（撤销结果或错误）。
    pub(crate) panel_status: Option<String>,
    /// 设置页二级导航选中分区（z.M.088；`None` = 全部）。
    pub(crate) settings_section: Option<SettingsSection>,
    /// 设置搜索词（z.M.088；空 = 不搜索，按导航选择分区）。
    pub(crate) settings_filter: String,
    // —— ADR-091／FR-799 读面详情（有界，无定时器）——
    /// 事件视图选中行（按 `snapshot.events` 下标）；`None` = 未选择。
    pub(crate) event_selected: Option<usize>,
    /// 事件详情文本（`e` 键，经 `ViewSource::event_detail`；有界 200 字符）。
    pub(crate) event_detail: Option<String>,
    /// 证书库状态（ADR-092 批 3；高级面板打开时按需读取，不含私钥）。
    pub(crate) tls_status: Option<whcode_domain::TlsStatus>,
    // —— 命令面板与快捷键（T444／FR-815）——
    /// 面板状态（打开、查询、范围、选中）。
    pub(crate) palette: palette::PaletteState,
    /// 生效绑定与冲突（装配期由覆盖项构造）。
    pub(crate) bindings: palette::Bindings,
    /// 覆盖装载异常（防御性提示；正常由配置校验在装配期拦截）。
    pub(crate) palette_notice: Option<String>,
    /// 主菜单开关（z.M.074／FR-814；桌面入口，覆盖层关闭时零开销）。
    pub(crate) caption_menu_open: bool,
    /// 消息链接右键菜单（z.M.135；`Some` = 展开，值为右键行上的链接目标列表）。
    pub(crate) link_menu: Option<Vec<String>>,
}

impl State {
    pub(crate) fn new(
        source: Rc<dyn ViewSource>,
        texts: I18n,
        theme: GuiTheme,
        executor: Option<Rc<dyn CommandExecutor>>,
        llm: Option<std::sync::Arc<dyn GuiLlmExecutor>>,
    ) -> Self {
        // 侧栏目录常驻（Sessions 快照），主区按默认视图取自己的快照（ADR-102）。
        let sessions_snapshot = source.snapshot(ViewId::Sessions, None);
        let session_ids = sessions_snapshot
            .sessions
            .iter()
            .map(|row| row.id.clone())
            .collect::<Vec<_>>();
        let sidebar_sessions = sessions_snapshot.sessions.clone();
        let snapshot = source.snapshot(ViewId::Chat, None);
        let chat_provider = llm
            .as_ref()
            .and_then(|llm| llm.profiles().into_iter().next())
            .unwrap_or_default();
        // T469／FR-839：模型目录在装配时读一次（内存注册表，无网络）；失败显式留错，
        // 选择器不渲染伪造目录。
        let (chat_catalogue, chat_catalogue_error) = match llm.as_ref() {
            Some(llm) => match llm.model_catalogue() {
                Ok(catalogue) => (Some(catalogue), None),
                Err(err) => (None, Some(err.to_string())),
            },
            None => (None, None),
        };
        let mut state = Self {
            source,
            texts,
            theme,
            font_scale: FONT_SCALE_DEFAULT,
            view: ViewId::Chat,
            selected: None,
            session_ids,
            snapshot,
            context_badge: String::new(),
            sidebar_sessions,
            workspace_name: String::new(),
            workspace_root: None,
            workspace_status: None,
            workspace_status_error: None,
            git_commit_message: String::new(),
            git_commit_confirm: None,
            git_write_status: None,
            model_editor: None,
            model_form: None,
            model_form_status: None,
            file_index: None,
            file_picker: None,
            file_picker_mode: FilePickerMode::Insert,
            attachments: Vec::new(),
            attachment_picker: None,
            attachment_feedback: None,
            file_previewer: None,
            workspace_tree: None,
            side_pane_open: false,
            side_tab: SidePaneTab::Files,
            tree_entries: std::collections::BTreeMap::new(),
            tree_expanded: std::collections::BTreeSet::new(),
            tree_status: None,
            side_preview: None,
            side_tasks: Vec::new(),
            task_timeline: false,
            background_expanded: None,
            background_tasks: Vec::new(),
            background_error: None,
            background_source: None,
            side_diff: Vec::new(),
            terminal_host: None,
            terminal_session: None,
            terminal_channel: None,
            terminal_lines: VecDeque::new(),
            terminal_bytes: 0,
            terminal_truncated: false,
            terminal_status: None,
            terminal_input: String::new(),
            preview: None,
            preview_status: None,
            pending_goal: VecDeque::new(),
            plan_exit_pending: false,
            yolo_pending: false,
            permission_mode: None,
            permission_mode_status: None,
            diff_expanded: false,
            settings: None,
            settings_status: None,
            fonts_source: None,
            fonts: None,
            fonts_status: None,
            hooks_source: None,
            hooks: None,
            hooks_status: None,
            mcp_trust_source: None,
            mcp_trust: None,
            mcp_trust_status: None,
            mcp_trust_note: None,
            capabilities: None,
            capabilities_status: None,
            automation_source: None,
            automation_tasks: None,
            automation_status: None,
            // T479：默认工作区视图；z.M.074 起窗控风格与圆角口径取自平台层（ADR-146 D1／D5）。
            aux_view: None,
            aux_help: false,
            main_chrome: main_window::Chrome::desktop_for_platform(),
            window_maximized: false,
            sidebar_collapsed: false,
            sidebar_width: SIDEBAR_MIN_WIDTH,
            side_pane_width: None,
            resize_drag: None,
            subagent_source: None,
            subagent_rows: None,
            subagent_status: None,
            subagent_form: None,
            size: WINDOW_SIZE,
            executor,
            llm,
            turn_running: false,
            steer: None,
            tool_search: false,
            chat_progress: 0,
            active_request_id: None,
            chat_streaming: String::new(),
            chat_history: Vec::new(),
            chat_provider,
            chat_model: None,
            chat_thinking: None,
            subagent_concurrency: None,
            chat_catalogue,
            chat_catalogue_error,
            settings_provider: None,
            chat_input: String::new(),
            prompt_history: Vec::new(),
            prompt_history_index: None,
            prompt_history_draft: String::new(),
            pending_prompt_history: None,
            draft_owner: None,
            draft_saved: None,
            draft_active: false,
            file_changes: None,
            todos: None,
            todo_open: false,
            changes_open: false,
            git_open: false,
            share_source: None,
            share_plan: None,
            share_status: None,
            share_last_out: None,
            share_revoke: None,
            activity_open: false,
            activity_catalog_open: false,
            rail_hover: None,
            editing_user: None,
            edit_reset_files: false,
            notices: std::collections::VecDeque::new(),
            active_turn_session: None,
            pane_count: 1,
            pane_focus: 0,
            pane_sessions: std::array::from_fn(|_| None),
            pane_widths: [0.25; 4],
            pane_previews: std::array::from_fn(|_| Vec::new()),
            model_status: None,
            chat_last: None,
            error_banner: None,
            dismissed_errors: whcode_app::error_banner::DismissedBanners::new(),
            op_mode: None,
            op_input: String::new(),
            op_feedback: None,
            session_filter: String::new(),
            session_page: 0,
            content_query: String::new(),
            content_hits: Vec::new(),
            content_status: None,
            session_sort: SessionSort::LastActive,
            session_show_archived: false,
            all_sessions: Vec::new(),
            checkpoints: Vec::new(),
            checkpoint_task: None,
            tool_cards: Vec::new(),
            approval: None,
            approval_status: None,
            approvals: None,
            panels_open: false,
            panels: PanelsSnapshot::default(),
            panel_status: None,
            settings_section: None,
            settings_filter: String::new(),
            event_selected: None,
            event_detail: None,
            tls_status: None,
            palette: palette::PaletteState::default(),
            // 默认绑定不可能解析失败（注册表单测锁定）；失败也保留空表而不是 panic。
            bindings: palette::Bindings::resolve(&[]).unwrap_or_default(),
            palette_notice: None,
            caption_menu_open: false,
            link_menu: None,
        };
        // 初始化即走一次准备层：默认进入对话时历史缓存与侧栏目录都要就位
        // （ADR-102：不能等用户第一次点击才填内容）。
        state.prepare();
        // 布局只在有会话时恢复：空工作区保持单窗格，也不向执行器发无意义读取。
        if !state.session_ids.is_empty() {
            state.load_layout();
            state.prepare();
            state.restore_draft();
            state.refresh_panes();
        }
        state
    }

    /// 应用快捷键覆盖（T444／FR-815；装配根在构造后注入）。
    ///
    /// 正常由配置加载期校验拦截非法项；这里仍显式记录异常并从默认绑定开始——
    /// 面板打不开比带着错误绑定静默执行更糟，因此保留默认值并提示。
    pub(crate) fn set_shortcuts(&mut self, overrides: &[(String, String)]) {
        match palette::Bindings::resolve(overrides) {
            Ok(bindings) => {
                self.bindings = bindings;
                self.palette_notice = None;
            }
            Err(err) => {
                self.bindings = palette::Bindings::resolve(&[]).unwrap_or_default();
                self.palette_notice = Some(format!(
                    "{}: {err}",
                    self.texts.resolve("gui.palette.error")
                ));
            }
        }
    }

    /// 加载当前会话的文件变更摘要（T442／G2-03；来源：前像表聚合，有界）。
    pub(crate) fn load_file_changes(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            self.file_changes = None;
            return;
        };
        match executor.execute(FrontendCommand::FileChanges {
            session_id: session,
            limit: FILE_CHANGES_LIMIT,
        }) {
            Ok(whcode_app::commands::CommandOutcome::FileChanges(summary)) => {
                self.file_changes = Some(summary.files.into_iter().zip(summary.counts).collect());
            }
            Ok(_) => self.file_changes = None,
            Err(err) => {
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")))
            }
        }
    }

    /// 加载当前会话待办（T462／FR-832；最近一次整表快照，有界）。
    ///
    /// 无快照是正确的空（`seq = None`），与读取失败区分：失败保留 `None` 并给出提示，
    /// 不把“读不到”伪装成“没有待办”。
    pub(crate) fn load_todos(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            self.todos = None;
            return;
        };
        match executor.execute(FrontendCommand::Todos {
            session_id: session,
        }) {
            Ok(whcode_app::commands::CommandOutcome::Todos(view)) => {
                if view.items.is_empty() {
                    self.todo_open = false;
                }
                self.todos = Some(view);
            }
            Ok(_) => self.todos = None,
            Err(err) => {
                self.todos = None;
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 通知路由（T442／G2-03）：焦点会话的完成不重复提示；其他会话进有界队列。
    pub(crate) fn route_notice(&mut self, session: &str, kind: &str) {
        let focused = self.selected_session().as_deref() == Some(session);
        if focused && self.view == ViewId::Chat {
            return;
        }
        let label = match kind {
            "turn_finished" => self
                .texts
                .resolve_fmt("gui.notice.turn", &[("session", session)]),
            _ => kind.to_string(),
        };
        self.notices.push_back((session.to_string(), label));
        while self.notices.len() > NOTICE_QUEUE_CAP {
            self.notices.pop_front();
        }
    }

    /// 确保文件树根已加载（T443；失败显式写入状态行）。
    pub(crate) fn ensure_tree_root(&mut self) {
        if self.tree_entries.contains_key("") {
            return;
        }
        self.load_tree_dir("");
    }

    /// 读取当前会话任务快照（T443；只读、界面层有界渲染）。
    pub(crate) fn load_side_tasks(&mut self) {
        self.side_tasks = self
            .source
            .snapshot(ViewId::Tasks, self.selected_session().as_deref())
            .tasks;
    }

    /// 侧栏有效宽度（px，z.M.072）：按容器宽度一半的上限夹紧（最小 264）。
    pub(crate) fn effective_sidebar_width(&self) -> f32 {
        clamp_sidebar_width(self.sidebar_width, shell_container_width(self.size.width))
    }

    /// side pane 有效宽度（px，z.M.072）：未调整过时按面板组 45% 默认计算；为对话列
    /// 保留 360 px 的下限（最小 240）。
    pub(crate) fn effective_side_pane_width(&self) -> f32 {
        let raw = match self.side_pane_width {
            Some(width) => width,
            None => default_side_pane_width(
                self.size.width,
                !self.sidebar_collapsed,
                self.effective_sidebar_width(),
            ),
        };
        clamp_side_pane_width(
            raw,
            self.size.width,
            !self.sidebar_collapsed,
            self.effective_sidebar_width(),
        )
    }

    /// 应用窗口尺寸并执行自动收起策略（FR-814／T443；z.M.072 对齐上游
    /// workspace-resize-auto-collapse）：
    /// - 只在**变窄**时触发，窗口放大后不自动恢复（由用户手动打开）；
    /// - 对话列宽度按外壳容器宽减去可见列与间距计算（不直接使用窗口宽）；
    /// - side pane 打开且对话列 < 480 → 收起 side pane（只隐藏容器，不清标签与内容）；
    /// - 侧栏可见且对话列 < 360 → 收起侧栏。
    pub(crate) fn apply_window_size(&mut self, size: iced::Size) {
        let narrowed = size.width < self.size.width;
        self.size = size;
        if !narrowed {
            return;
        }
        let sidebar_width = self.effective_sidebar_width();
        let conversation = conversation_width(
            size.width,
            !self.sidebar_collapsed,
            sidebar_width,
            self.side_pane_open,
            self.effective_side_pane_width(),
        );
        if self.side_pane_open && conversation < AUTO_COLLAPSE_SIDE_PANE_WIDTH {
            self.side_pane_open = false;
        }
        let conversation = conversation_width(
            size.width,
            !self.sidebar_collapsed,
            sidebar_width,
            self.side_pane_open,
            self.effective_side_pane_width(),
        );
        if !self.sidebar_collapsed && conversation < AUTO_COLLAPSE_SIDEBAR_WIDTH {
            self.sidebar_collapsed = true;
        }
    }

    /// 回写主窗口最大化状态（z.M.074／ADR-146 D5）：同步内容圆角口径的输入。
    pub(crate) fn set_window_maximized(&mut self, maximized: bool) {
        self.window_maximized = maximized;
        self.main_chrome.window_maximized = maximized;
    }

    /// 开始拖拽分隔条（z.M.072）：目标当前不可见时忽略；记下有效宽度作为基准。
    pub(crate) fn begin_resize(&mut self, target: ResizeTarget) {
        let start_width = match target {
            ResizeTarget::Sidebar => {
                if self.sidebar_collapsed {
                    return;
                }
                self.effective_sidebar_width()
            }
            ResizeTarget::SidePane => {
                if !self.side_pane_open {
                    return;
                }
                self.effective_side_pane_width()
            }
        };
        self.resize_drag = Some(ResizeDrag {
            target,
            start_width,
            start_x: None,
        });
    }

    /// 分隔条拖动（z.M.072）：首个移动点记起点，其后按横坐标差值更新宽度并夹紧。
    pub(crate) fn move_resize(&mut self, x: f32) {
        let Some(drag) = self.resize_drag else {
            return;
        };
        let Some(start_x) = drag.start_x else {
            self.resize_drag = Some(ResizeDrag {
                start_x: Some(x),
                ..drag
            });
            return;
        };
        let rtl = whcode_domain::i18n::is_rtl_locale(&self.texts.locale);
        let delta = match (drag.target, rtl) {
            (ResizeTarget::Sidebar, false) | (ResizeTarget::SidePane, true) => x - start_x,
            (ResizeTarget::Sidebar, true) | (ResizeTarget::SidePane, false) => start_x - x,
        };
        let proposed = drag.start_width + delta;
        match drag.target {
            ResizeTarget::Sidebar => {
                self.sidebar_width =
                    clamp_sidebar_width(proposed, shell_container_width(self.size.width));
            }
            ResizeTarget::SidePane => {
                self.side_pane_width = Some(clamp_side_pane_width(
                    proposed,
                    self.size.width,
                    !self.sidebar_collapsed,
                    self.effective_sidebar_width(),
                ));
            }
        }
    }

    /// 结束拖拽（z.M.072）：清除拖拽态并持久化面板宽度（未接入存储时只留内存态）。
    pub(crate) fn end_resize(&mut self) {
        if self.resize_drag.take().is_some() {
            self.save_preferences_quiet();
        }
    }

    /// 键盘调节分隔条宽度（z.M.072）：每次 16 px，夹紧后持久化。
    ///
    /// ← = -1（变窄）、→ = +1（变宽）；Home／End 走 [`State::resize_extreme`]。
    pub(crate) fn resize_step(&mut self, target: ResizeTarget, direction: i32) {
        let step = RESIZE_KEYBOARD_STEP * direction as f32;
        match target {
            ResizeTarget::Sidebar => {
                if self.sidebar_collapsed {
                    return;
                }
                let proposed = self.effective_sidebar_width() + step;
                self.sidebar_width =
                    clamp_sidebar_width(proposed, shell_container_width(self.size.width));
            }
            ResizeTarget::SidePane => {
                if !self.side_pane_open {
                    return;
                }
                let proposed = self.effective_side_pane_width() + step;
                self.side_pane_width = Some(clamp_side_pane_width(
                    proposed,
                    self.size.width,
                    !self.sidebar_collapsed,
                    self.effective_sidebar_width(),
                ));
            }
        }
        self.save_preferences_quiet();
    }

    /// 键盘跳转分隔条宽度极值（z.M.072）：`max = false` 为 Home（最小），`true` 为 End
    /// （侧栏最大＝容器宽度一半；side pane 最大＝为对话列保留 360 px）。
    pub(crate) fn resize_extreme(&mut self, target: ResizeTarget, max: bool) {
        match target {
            ResizeTarget::Sidebar => {
                if self.sidebar_collapsed {
                    return;
                }
                self.sidebar_width = if max {
                    sidebar_max_width(shell_container_width(self.size.width))
                } else {
                    SIDEBAR_MIN_WIDTH
                };
            }
            ResizeTarget::SidePane => {
                if !self.side_pane_open {
                    return;
                }
                let sidebar = self.effective_sidebar_width();
                self.side_pane_width = Some(if max {
                    side_pane_max_width(self.size.width, !self.sidebar_collapsed, sidebar)
                } else {
                    SIDE_PANE_MIN_WIDTH
                });
            }
        }
        self.save_preferences_quiet();
    }

    /// 读取后台 shell 任务（FR-814／T443；只读，渲染层有界）。
    ///
    /// 来源未注入时显式置空并记错误，不伪造“没有任务”。
    pub(crate) fn load_background_tasks(&mut self) {
        let Some(source) = &self.background_source else {
            self.background_tasks.clear();
            self.background_error = Some(self.texts.resolve("gui.chat.not_supported").to_string());
            return;
        };
        match source.tasks() {
            Ok(tasks) => {
                self.background_tasks = tasks;
                self.background_error = None;
            }
            Err(err) => {
                self.background_tasks.clear();
                self.background_error = Some(format!("背景任务读取失败：{err}"));
            }
        }
    }

    /// 读取当前会话 diff（T443 side pane；只读，渲染层再按 SIDE_DIFF_ROWS 有界）。
    pub(crate) fn load_side_diff(&mut self) {
        self.side_diff = self
            .source
            .snapshot(ViewId::Diff, self.selected_session().as_deref())
            .diff;
    }

    /// 打开终端会话（ADR-114；单会话上限）：宿主缺失、启动失败均显式提示。
    pub(crate) fn ensure_terminal_open(&mut self) {
        if self.terminal_session.is_some() {
            return;
        }
        let Some(host) = self.terminal_host.clone() else {
            self.terminal_status = Some(self.texts.resolve("gui.chat.not_supported").to_string());
            return;
        };
        let (channel, sender) = TerminalChannel::pair();
        match host.open(sender) {
            Ok(session) => {
                self.terminal_session = Some(session);
                self.terminal_channel = Some(channel);
                self.terminal_status = None;
                self.terminal_lines.clear();
                self.terminal_bytes = 0;
                self.terminal_truncated = false;
            }
            Err(err) => {
                self.terminal_status =
                    Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 重载终端：先回收旧会话，再重新打开（ADR-114）。
    pub(crate) fn restart_terminal(&mut self) {
        self.close_terminal();
        self.ensure_terminal_open();
    }

    /// 回收终端会话（幂等）：关进程、断订阅通道。
    pub(crate) fn close_terminal(&mut self) {
        if let Some(mut session) = self.terminal_session.take() {
            session.close();
        }
        self.terminal_channel = None;
        self.terminal_status = None;
    }

    /// 追加终端输出（ADR-115）：有界——行数 ≤ [`TERMINAL_BUFFER_LINES`] 且字节 ≤
    /// [`TERMINAL_BUFFER_BYTES`]（超限丢最旧并标记截断；单行超过字节预算时按字符边界截断）；
    /// 退出事件显式提示。
    pub(crate) fn append_terminal_output(&mut self, event: &TerminalEvent) {
        self.terminal_truncated |= event.truncated;
        for line in &event.lines {
            let mut line: &str = line;
            if line.len() > TERMINAL_BUFFER_BYTES {
                let mut end = TERMINAL_BUFFER_BYTES;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                line = &line[..end];
                self.terminal_truncated = true;
            }
            self.terminal_bytes += line.len();
            self.terminal_lines.push_back(line.to_string());
            while self.terminal_lines.len() > TERMINAL_BUFFER_LINES
                || self.terminal_bytes > TERMINAL_BUFFER_BYTES
            {
                if let Some(dropped) = self.terminal_lines.pop_front() {
                    self.terminal_bytes = self.terminal_bytes.saturating_sub(dropped.len());
                }
                self.terminal_truncated = true;
            }
        }
        if event.exited {
            self.terminal_status = Some(self.texts.resolve("gui.side.terminal_exited").to_string());
        }
    }

    /// 懒加载一个目录（T443）；条目上限由数据源保证，错误不伪装为空目录。
    fn load_tree_dir(&mut self, dir: &str) {
        let Some(tree) = self.workspace_tree.clone() else {
            self.tree_status = Some(self.texts.resolve("gui.side.no_tree").to_string());
            return;
        };
        match tree.entries(dir) {
            Ok(listing) => {
                self.tree_entries.insert(dir.to_string(), listing);
                self.tree_status = None;
            }
            Err(err) => {
                self.tree_status = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 目录展开／收起：首次展开时懒加载；收起只隐藏，缓存保留。
    pub(crate) fn toggle_tree_dir(&mut self, path: &str) {
        if self.tree_expanded.contains(path) {
            self.tree_expanded.remove(path);
            return;
        }
        self.tree_expanded.insert(path.to_string());
        if !self.tree_entries.contains_key(path) {
            self.load_tree_dir(path);
        }
    }

    /// side pane 只读预览：有界字节上限；失败显式写入状态行。
    pub(crate) fn open_side_file(&mut self, path: &str) {
        let Some(previewer) = self.file_previewer.clone() else {
            self.tree_status = Some(self.texts.resolve("gui.preview.no_previewer").to_string());
            return;
        };
        match previewer.preview(path, PREVIEW_MAX_BYTES) {
            Ok(preview) => {
                self.side_preview = Some(preview);
                self.tree_status = None;
            }
            Err(err) => {
                self.side_preview = None;
                self.tree_status = Some(format!(
                    "{}: {err}",
                    self.texts.resolve("gui.preview.error")
                ));
            }
        }
    }

    /// 把会话指派给焦点窗格（T443；单窗格时即唯一窗格）。
    pub(crate) fn assign_focused_pane(&mut self, session: Option<String>) {
        let index = usize::from(self.pane_focus).min(usize::from(self.pane_count) - 1);
        self.pane_sessions[index] = session;
    }

    /// 把会话分配给指定窗格（T443；窗格内切换）。
    ///
    /// 焦点窗格走既有选中／草稿流程（切换前保存、切换后恢复）；非焦点窗格只替换
    /// 绑定并刷新有界预览。越界窗格号或不存在的会话标识显式忽略，不改任何状态。
    pub(crate) fn assign_pane(&mut self, index: u8, session: Option<String>) -> bool {
        let slot = usize::from(index);
        if slot >= usize::from(self.pane_count) {
            return false;
        }
        if let Some(id) = session.as_deref()
            && !self.session_ids.iter().any(|row| row == id)
        {
            return false;
        }
        if slot == usize::from(self.pane_focus) {
            self.save_draft();
            self.draft_active = false;
            self.selected = session
                .as_deref()
                .and_then(|id| self.session_ids.iter().position(|row| row == id));
            self.pane_sessions[slot] = session;
            self.view = ViewId::Chat;
            self.prepare();
            self.restore_draft();
        } else {
            self.pane_sessions[slot] = session;
        }
        self.refresh_panes();
        self.persist_layout();
        true
    }

    /// 设置窗格数（1—4）：等分宽度、补齐会话、校正焦点与选区，并持久化布局。
    pub(crate) fn set_pane_count(&mut self, count: u8) {
        let count = count.clamp(1, MAX_PANES);
        if count == self.pane_count {
            return;
        }
        let was = usize::from(self.pane_count);
        self.pane_count = count;
        let now = usize::from(count);
        // 新窗格优先填入尚未占用的会话；没有就留空。
        if now > was {
            let mut used: std::collections::BTreeSet<String> = self
                .pane_sessions
                .iter()
                .take(was)
                .flatten()
                .cloned()
                .collect();
            for slot in was..now {
                let candidate = self
                    .session_ids
                    .iter()
                    .find(|id| !used.contains(*id))
                    .cloned();
                if let Some(id) = candidate {
                    used.insert(id.clone());
                    self.pane_sessions[slot] = Some(id);
                }
            }
        }
        if usize::from(self.pane_focus) >= now {
            self.pane_focus = (now - 1) as u8;
        }
        let share = 1.0 / f32::from(count);
        for width in self.pane_widths.iter_mut().take(now) {
            *width = share;
        }
        self.sync_selection_to_focus();
        self.persist_layout();
        self.refresh_panes();
    }

    /// 聚焦窗格：先保存旧焦点草稿，再从新焦点会话恢复草稿。
    pub(crate) fn focus_pane(&mut self, index: u8) {
        if index >= self.pane_count || index == self.pane_focus {
            return;
        }
        self.save_draft();
        self.pane_focus = index;
        self.sync_selection_to_focus();
        self.prepare();
        self.restore_draft();
        self.refresh_panes();
        self.persist_layout();
    }

    /// 关闭窗格（至少保留一个）：只移除视图槽位，不向会话发任何停止命令。
    pub(crate) fn close_pane(&mut self, index: u8) {
        if self.pane_count <= 1 || index >= self.pane_count {
            return;
        }
        let index = usize::from(index);
        let count = usize::from(self.pane_count);
        for slot in index..count - 1 {
            self.pane_sessions[slot] = self.pane_sessions[slot + 1].take();
            self.pane_previews[slot] = std::mem::take(&mut self.pane_previews[slot + 1]);
        }
        self.pane_sessions[count - 1] = None;
        self.pane_previews[count - 1].clear();
        self.pane_widths.copy_within(index + 1..count, index);
        let new_count = count - 1;
        self.pane_count = u8::try_from(new_count).unwrap_or(1);
        if usize::from(self.pane_focus) >= new_count {
            self.pane_focus = (new_count - 1) as u8;
        } else if usize::from(self.pane_focus) > index {
            self.pane_focus -= 1;
        }
        let share = 1.0 / f32::from(self.pane_count);
        for width in self.pane_widths.iter_mut().take(new_count) {
            *width = share;
        }
        self.sync_selection_to_focus();
        self.prepare();
        self.restore_draft();
        self.refresh_panes();
        self.persist_layout();
    }

    /// 选区跟随焦点窗格（找不到会话即清空选区；空窗格不借用别的会话）。
    fn sync_selection_to_focus(&mut self) {
        let session = self.pane_sessions[usize::from(self.pane_focus)].clone();
        self.selected = session.and_then(|id| self.session_ids.iter().position(|row| *row == id));
    }

    /// 刷新非焦点窗格的预览缓存（有界；数据源返回空即空，不伪造历史）。
    pub(crate) fn refresh_panes(&mut self) {
        if self.pane_count <= 1 {
            return;
        }
        for index in 0..usize::from(self.pane_count) {
            if index == usize::from(self.pane_focus) {
                continue;
            }
            let Some(session) = self.pane_sessions[index].clone() else {
                self.pane_previews[index].clear();
                continue;
            };
            self.pane_previews[index] = self
                .source
                .conversation_tail(&session, PANE_PREVIEW_ENTRIES);
        }
    }

    /// 读取持久化布局（T443）：只接受已知会话标识，已删除会话的槽位清空。
    fn load_layout(&mut self) {
        let Some(executor) = self.executor.clone() else {
            return;
        };
        match executor.execute(FrontendCommand::LayoutLoad) {
            Ok(whcode_app::commands::CommandOutcome::Layout(Some(layout))) => {
                self.pane_count = layout.pane_count.clamp(1, MAX_PANES);
                self.pane_focus = layout.focus.min(self.pane_count - 1);
                let count = usize::from(self.pane_count);
                for index in 0..count {
                    let session = layout
                        .sessions
                        .get(index)
                        .cloned()
                        .flatten()
                        .filter(|id| self.session_ids.iter().any(|row| row == id));
                    self.pane_sessions[index] = session;
                    self.pane_widths[index] = layout
                        .widths
                        .get(index)
                        .copied()
                        .filter(|width| width.is_finite() && *width > 0.0)
                        .unwrap_or(1.0 / f32::from(self.pane_count));
                }
                if self.pane_count > 1 {
                    self.sync_selection_to_focus();
                }
            }
            Ok(_) => {}
            // 布局读取失败不阻断启动：显式提示并保持单窗格默认。
            Err(err) => {
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 持久化布局（窗格数／焦点／会话／宽度）；仅多窗格时写库。
    pub(crate) fn persist_layout(&mut self) {
        if self.pane_count <= 1 {
            return;
        }
        let Some(executor) = self.executor.clone() else {
            return;
        };
        let count = usize::from(self.pane_count);
        let widths: Vec<u16> = self
            .pane_widths
            .iter()
            .take(count)
            .map(|width| (width.clamp(0.01, 1.0) * 10_000.0).round() as u16)
            .collect();
        let result = executor.execute(FrontendCommand::LayoutSave {
            pane_count: self.pane_count,
            focus: self.pane_focus,
            sessions: self.pane_sessions.iter().take(count).cloned().collect(),
            widths,
        });
        if let Err(err) = result {
            self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
        }
    }

    /// 保存界面偏好（T445）：未接入时显式提示，失败不静默。
    pub(crate) fn save_preferences(&mut self) {
        let Some(store) = self.settings.clone() else {
            self.settings_status = Some(self.texts.resolve("gui.settings.no_store").to_string());
            return;
        };
        let preferences = self.current_preferences();
        self.settings_status = Some(match store.save(&preferences) {
            Ok(()) => self.texts.resolve("gui.settings.saved").to_string(),
            Err(err) => self
                .texts
                .resolve_fmt("gui.settings.save_failed", &[("error", &err.to_string())]),
        });
    }

    /// 保存界面偏好（静默版，z.M.072）：成功不写设置面板反馈（拖拽结束的持久化用），
    /// 失败仍显式记入设置状态，不静默丢偏好。
    pub(crate) fn save_preferences_quiet(&mut self) {
        let Some(store) = self.settings.clone() else {
            return;
        };
        let preferences = self.current_preferences();
        if let Err(err) = store.save(&preferences) {
            self.settings_status = Some(
                self.texts
                    .resolve_fmt("gui.settings.save_failed", &[("error", &err.to_string())]),
            );
        }
    }

    /// 当前界面偏好快照（主题、字号与面板宽度；宽度按持久化区间夹紧后取整）。
    fn current_preferences(&self) -> UiPreferences {
        let clamp_width = |width: f32, min: f32| -> u16 {
            let rounded = width.round().clamp(min, f32::from(PANEL_WIDTH_MAX));
            rounded as u16
        };
        UiPreferences {
            theme: Some(self.theme),
            font_scale: self.font_scale,
            sidebar_width: Some(clamp_width(self.sidebar_width, SIDEBAR_MIN_WIDTH)),
            side_pane_width: self
                .side_pane_width
                .map(|width| clamp_width(width, SIDE_PANE_MIN_WIDTH)),
        }
    }

    /// 设置字号（T445）：夹紧到合法区间并立即持久化（与主题共用同一保存路径）。
    pub(crate) fn set_font_scale(&mut self, scale: u8) {
        self.font_scale = UiPreferences::clamp_font_scale(scale);
        set_font_scale_percent(self.font_scale);
        self.save_preferences();
    }

    /// 载入 composer prompt 历史（z.M.084／FR-811）：条数上限 30（保留最近 30 条，
    /// 读路径不去重）；读取失败显式记入 `op_feedback`，历史按空处理、不阻断启动。
    pub(crate) fn load_prompt_history(&mut self) {
        let Some(store) = self.settings.clone() else {
            return;
        };
        match store.load_prompt_history() {
            Ok(mut entries) => {
                if entries.len() > PROMPT_HISTORY_LIMIT {
                    let drop = entries.len() - PROMPT_HISTORY_LIMIT;
                    entries.drain(0..drop);
                }
                self.prompt_history = entries;
            }
            Err(err) => {
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 持久化 composer prompt 历史（z.M.084）：写入失败显式落 `chat_last`（不静默）；
    /// 存储未接入时只保留内存态。
    pub(crate) fn save_prompt_history(&mut self) {
        let Some(store) = self.settings.clone() else {
            return;
        };
        if let Err(err) = store.save_prompt_history(&self.prompt_history) {
            self.chat_last = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
        }
    }

    /// 查询字体安装状态（T445；只读，不触发安装）。
    pub(crate) fn refresh_fonts(&mut self) {
        match self.fonts_source.clone() {
            Some(source) => match source.fonts() {
                Ok(rows) => {
                    self.fonts = Some(rows);
                    self.fonts_status = None;
                }
                Err(err) => {
                    self.fonts = None;
                    self.fonts_status =
                        Some(self.texts.resolve_fmt(
                            "gui.settings.fonts_failed",
                            &[("error", &err.to_string())],
                        ));
                }
            },
            None => {
                self.fonts = None;
                self.fonts_status = Some(
                    self.texts
                        .resolve("gui.settings.fonts_no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 查询工作区 Hook 状态（T445／FR-816；只读，不执行任何 Hook）。
    pub(crate) fn refresh_hooks(&mut self) {
        match self.hooks_source.clone() {
            Some(source) => match source.hooks() {
                Ok(rows) => {
                    self.hooks = Some(rows);
                    self.hooks_status = None;
                }
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status =
                        Some(self.texts.resolve_fmt(
                            "gui.settings.hooks.failed",
                            &[("error", &err.to_string())],
                        ));
                }
            },
            None => {
                self.hooks = None;
                self.hooks_status = Some(
                    self.texts
                        .resolve("gui.settings.hooks.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 显式信任指定 Hook 并持久化，成功后刷新（T449／FR-820；写操作，只经来源）。
    ///
    /// 失败时清空展示并给出可操作错误，不把“假信任”留在界面；成功则重新拉取，
    /// 由来源的真实持久态决定展示，不在本地伪造。
    pub(crate) fn trust_hook(&mut self, id: &str) {
        if let Some(source) = self.hooks_source.clone() {
            match source.trust_hook(id) {
                Ok(()) => self.refresh_hooks(),
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status = Some(self.texts.resolve_fmt(
                        "gui.settings.hooks.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 撤销指定 Hook 的持久信任，成功后刷新（T449／FR-820；写操作，只经来源）。
    pub(crate) fn revoke_hook(&mut self, id: &str) {
        if let Some(source) = self.hooks_source.clone() {
            match source.revoke_hook(id) {
                Ok(()) => self.refresh_hooks(),
                Err(err) => {
                    self.hooks = None;
                    self.hooks_status = Some(self.texts.resolve_fmt(
                        "gui.settings.hooks.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 查询工作区 MCP 服务器信任状态（z.C.017／CWE-829；只读，不加载配置、不启动服务器）。
    pub(crate) fn refresh_mcp_trust(&mut self) {
        match self.mcp_trust_source.clone() {
            Some(source) => match source.mcp_trust_state() {
                Ok(state) => {
                    self.mcp_trust = Some(state.trusted);
                    self.mcp_trust_status = None;
                }
                Err(err) => {
                    self.mcp_trust = None;
                    self.mcp_trust_status = Some(self.texts.resolve_fmt(
                        "gui.settings.mcp.trust_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            None => {
                self.mcp_trust = None;
                self.mcp_trust_status =
                    Some(self.texts.resolve("gui.settings.mcp.no_source").to_string());
            }
        }
    }

    /// 显式登记当前工作区 MCP 信任并持久化，成功后刷新（z.C.017／CWE-829；写操作）。
    ///
    /// 失败时清空展示并给出可操作错误，不把“假信任”留在界面；成功则重新拉取，由来源的
    /// 真实持久态决定展示，不在本地伪造。
    pub(crate) fn trust_workspace_mcp(&mut self) {
        if let Some(source) = self.mcp_trust_source.clone() {
            match source.trust_workspace_mcp() {
                Ok(()) => {
                    self.refresh_mcp_trust();
                    self.mcp_trust_note = Some(
                        self.texts
                            .resolve("gui.settings.mcp.trusted_done")
                            .to_string(),
                    );
                }
                Err(err) => {
                    self.mcp_trust = None;
                    self.mcp_trust_note = Some(self.texts.resolve_fmt(
                        "gui.settings.mcp.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 撤销当前工作区 MCP 信任并持久化，成功后刷新（z.C.017／CWE-829；写操作）。
    pub(crate) fn untrust_workspace_mcp(&mut self) {
        if let Some(source) = self.mcp_trust_source.clone() {
            match source.untrust_workspace_mcp() {
                Ok(removed) => {
                    self.refresh_mcp_trust();
                    let key = if removed {
                        "gui.settings.mcp.revoked_done"
                    } else {
                        "gui.settings.mcp.absent_done"
                    };
                    self.mcp_trust_note = Some(self.texts.resolve(key).to_string());
                }
                Err(err) => {
                    self.mcp_trust = None;
                    self.mcp_trust_note = Some(self.texts.resolve_fmt(
                        "gui.settings.mcp.action_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            }
        }
    }

    /// 查询工作区扩展能力只读快照（z.J.045；不加载、不执行、不写文件、不联网）。
    ///
    /// 数据来自 `whcode_app::capabilities::capability_snapshot`（技能与 Hook 的只读清单，
    /// 不含命令正文）；未注入工作区根或读取失败时显式留状态，不伪造空清单。
    pub(crate) fn refresh_capabilities(&mut self) {
        let Some(root) = self.workspace_root.clone() else {
            self.capabilities = None;
            self.capabilities_status = Some(
                self.texts
                    .resolve("gui.settings.capabilities.no_root")
                    .to_string(),
            );
            return;
        };
        match whcode_app::capabilities::capability_snapshot(&root) {
            Ok(snapshot) => {
                self.capabilities = Some(snapshot);
                self.capabilities_status = None;
            }
            Err(err) => {
                self.capabilities = None;
                self.capabilities_status = Some(self.texts.resolve_fmt(
                    "gui.settings.capabilities.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 查询工作区定时任务（T450／FR-821；只读，不调度、不 tick、不写库）。
    pub(crate) fn refresh_automation(&mut self) {
        match self.automation_source.clone() {
            Some(source) => match source.tasks() {
                Ok(rows) => {
                    self.automation_tasks = Some(rows);
                    self.automation_status = None;
                }
                Err(err) => {
                    self.automation_tasks = None;
                    self.automation_status = Some(self.texts.resolve_fmt(
                        "gui.settings.automation.failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            None => {
                self.automation_tasks = None;
                self.automation_status = Some(
                    self.texts
                        .resolve("gui.settings.automation.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 刷新内置子代理的模型覆盖三态（T470／FR-840；读用户级配置，不触库）。
    pub(crate) fn refresh_subagent_models(&mut self) {
        match self.subagent_source.clone() {
            Some(source) => match source.rows() {
                Ok(rows) => {
                    self.subagent_rows = Some(rows);
                    self.subagent_status = None;
                }
                Err(err) => {
                    self.subagent_rows = None;
                    self.subagent_status = Some(self.texts.resolve_fmt(
                        "gui.settings.subagent.failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            None => {
                self.subagent_rows = None;
                self.subagent_status = Some(
                    self.texts
                        .resolve("gui.settings.subagent.no_source")
                        .to_string(),
                );
            }
        }
    }

    /// 恢复全部默认（T470／FR-840）：写入后立即回读，状态行给出可读结果。
    pub(crate) fn reset_subagent_models(&mut self) {
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        match source.reset() {
            Ok(()) => {
                // 先回读（失败时保留错误状态），成功才标注重置完成。
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.reset_done")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 把某代理切到默认／跟随主模型（T470；即时写回用户级配置）。
    pub(crate) fn set_subagent_state(&mut self, agent: &str, edit: SubagentEdit) {
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        let result = match edit {
            SubagentEdit::Default => source.set_default(agent),
            SubagentEdit::InheritParent => source.set_inherit_parent(agent),
        };
        match result {
            Ok(()) => {
                self.subagent_form = None;
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.updated")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 打开指定模型表单（T470）；若当前为指定模型，预填其值。
    pub(crate) fn open_subagent_form(&mut self, agent: &str) {
        let (provider, model, thought) = self
            .subagent_rows
            .as_ref()
            .and_then(|rows| rows.iter().find(|row| row.agent == agent))
            .and_then(|row| match &row.state {
                SubagentModelState::Explicit {
                    provider,
                    model,
                    thought,
                } => Some((provider.clone(), model.clone(), thought.clone())),
                _ => None,
            })
            .unwrap_or_default();
        self.subagent_form = Some(SubagentForm {
            agent: agent.to_string(),
            provider,
            model,
            thought: thought.unwrap_or_default(),
        });
    }

    /// 保存指定模型表单（T470）：空标识显式报错，成功后回读并关闭表单。
    pub(crate) fn save_subagent_form(&mut self) {
        let Some(form) = self.subagent_form.clone() else {
            return;
        };
        if form.provider.trim().is_empty() || form.model.trim().is_empty() {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.need_ids")
                    .to_string(),
            );
            return;
        }
        let Some(source) = self.subagent_source.clone() else {
            self.subagent_status = Some(
                self.texts
                    .resolve("gui.settings.subagent.no_source")
                    .to_string(),
            );
            return;
        };
        match source.set_explicit(
            &form.agent,
            &form.provider,
            &form.model,
            if form.thought.trim().is_empty() {
                None
            } else {
                Some(form.thought.as_str())
            },
        ) {
            Ok(()) => {
                self.subagent_form = None;
                self.refresh_subagent_models();
                if self.subagent_status.is_none() {
                    self.subagent_status = Some(
                        self.texts
                            .resolve("gui.settings.subagent.updated")
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.subagent_status = Some(self.texts.resolve_fmt(
                    "gui.settings.subagent.failed",
                    &[("error", &err.to_string())],
                ));
            }
        }
    }

    /// 回合结束后按 FIFO 执行等待的目标命令（T447：入队保序）。
    ///
    /// 执行失败逐条显式落 `op_feedback`，不阻断后续条目；队列在取出前复制，
    /// 避免执行期间再次提交造成顺序漂移。
    pub(crate) fn drain_pending_goals(&mut self) {
        if self.pending_goal.is_empty() {
            return;
        }
        let Some(session) = self.selected_session().as_deref().map(str::to_string) else {
            self.pending_goal.clear();
            return;
        };
        if self.executor.is_none() {
            self.pending_goal.clear();
            self.op_feedback = Some(self.texts.resolve("gui.op.not_supported").to_string());
            return;
        }
        let queued: Vec<PendingGoalCommand> = self.pending_goal.drain(..).collect();
        for command in queued {
            execute_goal(self, session.clone(), command);
        }
    }

    /// 当前面板可见条目（按查询与范围过滤）。
    ///
    /// `#` 前缀检索当前会话任务、`@` 前缀检索工作区文件（T444 续／FR-815）；
    /// 两者都是有界的动态范围项，来源缺失时是正确的空。其余查询走命令注册表。
    pub(crate) fn palette_visible(&self) -> Vec<PaletteEntry> {
        let query = self.palette.query.trim();
        if let Some(needle) = query.strip_prefix('#') {
            let needle = needle.trim().to_lowercase();
            return self
                .snapshot
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| {
                    needle.is_empty()
                        || task.title.to_lowercase().contains(&needle)
                        || task.id.to_lowercase().contains(&needle)
                })
                .take(PALETTE_DYNAMIC_LIMIT)
                .map(|(_, task)| PaletteEntry::Task {
                    label: format!("{} {}", task.id, task.title),
                })
                .collect();
        }
        if let Some(needle) = query.strip_prefix('@') {
            let Some(index) = &self.file_index else {
                return Vec::new();
            };
            return index
                .files(needle.trim(), PALETTE_DYNAMIC_LIMIT)
                .into_iter()
                .map(|path| PaletteEntry::File { path })
                .collect();
        }
        let filtered = palette::filter(&self.texts, &self.palette, palette::registry());
        if query.is_empty() || self.palette.expanded {
            return filtered.into_iter().map(PaletteEntry::Action).collect();
        }
        // 非空查询：每个来源先展示最多 3 条，超出时追加“显示更多”（展开后恢复全部）。
        let mut entries: Vec<PaletteEntry> = Vec::new();
        for source in palette::Source::ALL {
            let mut group: Vec<&'static palette::Action> = filtered
                .iter()
                .copied()
                .filter(|action| action.source == source)
                .collect();
            let truncated = group.len() > 3;
            group.truncate(3);
            entries.extend(group.into_iter().map(PaletteEntry::Action));
            if truncated {
                entries.push(PaletteEntry::More { source });
            }
        }
        entries
    }

    /// 冲突提示串（同一快捷键多动作；面板页脚显式展示，不静默）。
    pub(crate) fn palette_conflicts_text(&self) -> Option<String> {
        if self.bindings.conflicts.is_empty() {
            return None;
        }
        let pairs: Vec<String> = self
            .bindings
            .conflicts
            .iter()
            .map(|conflict| {
                let ids: Vec<&str> = conflict.actions.clone();
                format!("{} → {}", conflict.shortcut.display(), ids.join(" / "))
            })
            .collect();
        Some(
            self.texts
                .resolve_fmt("gui.palette.conflict", &[("conflicts", &pairs.join("; "))]),
        )
    }

    /// 目录视图重建（FR-746）：过滤 → 排序 → 分组序，并同步 `session_ids`
    /// （选中下标与 `NextSession`/`PrevSession` 依赖该顺序）。
    pub(crate) fn apply_session_view(&mut self) {
        let needle = self.session_filter.trim().to_lowercase();
        let mut rows: Vec<ViewSessionRow> = self
            .all_sessions
            .iter()
            .filter(|row| self.session_show_archived || !row.archived)
            .filter(|row| {
                needle.is_empty()
                    || row.title.to_lowercase().contains(&needle)
                    || row.id.to_lowercase().contains(&needle)
                    || row.stage.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        rows.sort_by(|left, right| {
            let group_rank = |row: &ViewSessionRow| (u8::from(row.archived), u8::from(!row.pinned));
            group_rank(left)
                .cmp(&group_rank(right))
                .then_with(|| match self.session_sort {
                    SessionSort::LastActive => right.last_active_at_ms.cmp(&left.last_active_at_ms),
                    SessionSort::Created => right.created_at_ms.cmp(&left.created_at_ms),
                    SessionSort::Title => {
                        left.title.to_lowercase().cmp(&right.title.to_lowercase())
                    }
                })
                .then_with(|| left.id.cmp(&right.id))
        });
        self.sidebar_sessions = rows.clone();
        if self.view == ViewId::Sessions {
            self.snapshot.sessions = rows;
        }
        // 选中下标以侧栏目录为准（主区可能是对话等非会话视图，其快照不含目录）。
        self.session_ids = self
            .sidebar_sessions
            .iter()
            .map(|row| row.id.clone())
            .collect();
        if self.session_ids.is_empty() {
            self.selected = None;
        } else if self
            .selected
            .is_some_and(|index| index >= self.session_ids.len())
        {
            self.selected = Some(self.session_ids.len() - 1);
        }
    }

    /// 侧栏页数（至少 1；数据源本身按 `MAX_LIST_LIMIT` 有界）。
    pub(crate) fn session_pages(&self) -> usize {
        self.sidebar_sessions
            .len()
            .div_ceil(SIDEBAR_SESSION_ROWS)
            .max(1)
    }

    /// 当前页的全局下标区间 `[start, end)`；越界页夹到末页。
    pub(crate) fn session_page_rows(&self) -> (usize, usize) {
        let page = self.session_page.min(self.session_pages() - 1);
        let start = page * SIDEBAR_SESSION_ROWS;
        (
            start,
            (start + SIDEBAR_SESSION_ROWS).min(self.sidebar_sessions.len()),
        )
    }

    /// 以当前选择重新准备快照（准备层；帧路径不查询）。
    pub(crate) fn prepare(&mut self) {
        self.snapshot = self
            .source
            .snapshot(self.view, self.selected_session().as_deref());
        // 侧栏目录常驻：切视图是低频路径，这里多取一次会话快照换取侧栏始终有内容。
        self.all_sessions = self.source.snapshot(ViewId::Sessions, None).sessions;
        // 上下文窗口徽标（z.E.023／FR-816）：Chat 视图从 `ViewId::Context` 快照的
        // `context_summary` 读取（已用／预算 token、缓存命中、截断）；空＝无数据。
        // turn 运行期间连接锁被后台线程持有，徽标随下次准备刷新（不在运行期触库）。
        self.context_badge = if self.view == ViewId::Chat {
            self.selected_session()
                .map(|session| {
                    self.source
                        .snapshot(ViewId::Context, Some(&session))
                        .context_summary
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.apply_session_view();
        if self.view == ViewId::Chat {
            self.refresh_chat_history();
        }
        // 权限模式徽标（z.K.052／FR-813）：读取失败显式记录原因，不伪造默认模式。
        self.permission_mode = None;
        self.permission_mode_status = None;
        if self.view == ViewId::Chat
            && let Some(session) = self.selected_session()
        {
            match self.executor.as_ref() {
                Some(executor) => match executor.permission_mode(&session) {
                    Ok(view) => self.permission_mode = Some(view),
                    Err(err) => self.permission_mode_status = Some(err.to_string()),
                },
                None => {
                    self.permission_mode_status =
                        Some(self.texts.resolve("gui.op.not_supported").to_string());
                }
            }
        }
        // 子代理并发徽标（z.F.028／FR-826）：读执行器运行时的（在途, 上限）；未接线不占位。
        self.subagent_concurrency = self.llm.as_ref().and_then(|llm| llm.subagent_concurrency());
    }

    /// 对话历史刷新（FR-741）：仅在连接锁空闲时调用（prepare／提交前／完成后）。
    pub(crate) fn refresh_chat_history(&mut self) {
        self.chat_history = self
            .selected_session()
            .map(|session| self.source.conversation_tail(&session, CHAT_HISTORY_MAX))
            .unwrap_or_default();
    }

    pub(crate) fn selected_session(&self) -> Option<String> {
        self.selected
            .and_then(|index| self.session_ids.get(index))
            .cloned()
    }

    /// 当前选中会话是否置顶（侧栏目录与 `session_ids` 同序）。
    pub(crate) fn selected_pinned(&self) -> bool {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .is_some_and(|row| row.pinned)
    }

    /// 当前选中会话的未读数（T442／FR-813；0 表示已读）。
    pub(crate) fn selected_unread(&self) -> u64 {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map_or(0, |row| row.unread)
    }

    /// 读取选中会话的草稿并填入输入框（T442／FR-813；无草稿即空）。
    pub(crate) fn restore_draft(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            return;
        };
        match executor.execute(FrontendCommand::DraftLoad {
            session_id: session.clone(),
        }) {
            Ok(whcode_app::commands::CommandOutcome::Draft { body, .. }) => {
                self.chat_input = body.unwrap_or_default();
                self.draft_saved = Some(self.chat_input.clone());
                self.draft_owner = Some(session);
            }
            Ok(_) => {}
            Err(err) => {
                self.draft_owner = Some(session);
                self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
            }
        }
    }

    /// 保存当前会话草稿（仅在归属匹配且内容有变化时写库；空内容等价清空）。
    ///
    /// 失败显式提示但不阻断切换：草稿是便利状态，不是事实源。
    pub(crate) fn save_draft(&mut self) {
        let (Some(executor), Some(session)) = (self.executor.clone(), self.selected_session())
        else {
            return;
        };
        if self.draft_owner.as_deref() != Some(session.as_str()) {
            return;
        }
        if self.draft_saved.as_deref() == Some(self.chat_input.as_str()) {
            return;
        }
        let result = if self.chat_input.is_empty() {
            executor.execute(FrontendCommand::DraftClear {
                session_id: session.clone(),
            })
        } else {
            executor.execute(FrontendCommand::DraftSave {
                session_id: session.clone(),
                body: self.chat_input.clone(),
            })
        };
        if let Err(err) = result {
            self.op_feedback = Some(format!("{}: {err}", self.texts.resolve("gui.op.error")));
        } else {
            self.draft_saved = Some(self.chat_input.clone());
        }
    }

    /// 帧标题（与 TUI 同一词条：`tui.title`）。
    pub(crate) fn title(&self) -> String {
        self.texts.resolve_fmt(
            "tui.title",
            &[
                ("app", self.texts.resolve("app.title")),
                ("view", self.texts.resolve(self.view.title_key())),
                ("index", &self.view.index().to_string()),
                ("count", &VIEW_COUNT.to_string()),
            ],
        )
    }

    /// 会话标识（状态栏用）：未选择时显示显式占位（不渲染空串）。
    pub(crate) fn session_label(&self) -> String {
        match self.selected_session() {
            Some(id) => self
                .texts
                .resolve_fmt("cui.record.session", &[("session", &id)]),
            None => self.texts.resolve("gui.session.none").to_string(),
        }
    }

    /// 顶栏标题（ADR-102）：当前会话标题；没有会话时是“开始新对话”。
    /// 可用模型清单（LLM 执行器的剖面名；无执行器或未配置时为空）。
    pub(crate) fn model_options(&self) -> Vec<String> {
        self.llm
            .as_ref()
            .map(|llm| llm.profiles())
            .unwrap_or_default()
    }

    /// 重读剖面模型目录（T469；内存注册表，无网络）；失败显式留错并清空旧目录，
    /// 不让过期目录冒充当前状态。
    fn refresh_chat_catalogue(&mut self) {
        let Some(llm) = self.llm.clone() else {
            self.chat_catalogue = None;
            self.chat_catalogue_error = None;
            return;
        };
        match llm.model_catalogue() {
            Ok(catalogue) => {
                self.chat_catalogue = Some(catalogue);
                self.chat_catalogue_error = None;
            }
            Err(err) => {
                self.chat_catalogue = None;
                self.chat_catalogue_error = Some(err.to_string());
            }
        }
    }

    /// 当前剖面的模型目录项（剖面名为空时取首项，与提交口径一致）。
    pub(crate) fn current_profile_catalogue(&self) -> Option<&whcode_app::llm::ProfileCatalogue> {
        let catalogue = self.chat_catalogue.as_ref()?;
        let name = self.chat_provider.trim();
        if name.is_empty() {
            catalogue.first()
        } else {
            catalogue.iter().find(|entry| entry.name == name)
        }
    }

    /// 剖面模型目录（z.M.089 两栏视图左列；`None` = 未读取或失败，返回空切片）。
    pub(crate) fn chat_catalogue_profiles(&self) -> &[whcode_app::llm::ProfileCatalogue] {
        self.chat_catalogue.as_deref().unwrap_or(&[])
    }

    /// 当前生效模型（会话级选择；未选择时为剖面默认模型）。
    pub(crate) fn effective_chat_model(&self) -> Option<String> {
        self.chat_model.clone().or_else(|| {
            self.current_profile_catalogue()
                .map(|profile| profile.default_model.clone())
        })
    }

    /// 当前生效模型声明的思考档位（T469；空 = 未声明，不渲染档位控件）。
    pub(crate) fn current_thought_levels(&self) -> Vec<whcode_app::llm::ThoughtLevel> {
        let Some(profile) = self.current_profile_catalogue() else {
            return Vec::new();
        };
        let model = self.chat_model.as_deref().unwrap_or(&profile.default_model);
        profile
            .models
            .iter()
            .find(|option| option.id == model)
            .map(|option| option.thought_levels.clone())
            .unwrap_or_default()
    }

    /// 切换剖面（T469）：模型与档位选择随剖面失效（新目录可能不含旧模型），
    /// 目录重读；旧的显式选择不跨剖面沿用，避免把 A 的模型名发给 B。
    pub(crate) fn set_chat_provider(&mut self, value: String) {
        self.chat_provider = value;
        self.chat_model = None;
        self.chat_thinking = None;
        self.refresh_chat_catalogue();
    }

    /// 切换模型（T469）：新模型未声明当前档位时失效留空（不补默认、不改写值）。
    pub(crate) fn set_chat_model(&mut self, value: String) {
        self.chat_model = Some(value);
        if let Some(selected) = self.chat_thinking.as_deref() {
            let declared = self
                .current_thought_levels()
                .iter()
                .any(|level| level.value == selected);
            if !declared {
                self.chat_thinking = None;
            }
        }
    }

    pub(crate) fn current_session_title(&self) -> String {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map(|row| row.title.clone())
            .unwrap_or_else(|| self.texts.resolve("gui.chat.new").to_string())
    }

    /// 顶栏副标题：会话阶段与状态；无会话时为空（不占位）。
    pub(crate) fn current_session_meta(&self) -> String {
        self.selected
            .and_then(|index| self.sidebar_sessions.get(index))
            .map(|row| format!("{} · {}", row.stage, row.status))
            .unwrap_or_default()
    }

    /// 状态栏：键位提示 + 窗口尺寸 + 当前主题（与 TUI 同一批词条）。
    pub(crate) fn footer(&self) -> String {
        // ADR-102：底栏说“怎么操作”与当前主题；窗口尺寸对用户无操作含义，
        // 不再复用 TUI 的 cols／rows 模板（终端族和应用族文案分离）。
        let base = self.texts.resolve_fmt(
            "gui.footer",
            &[
                ("theme", self.theme.name()),
                ("session", &self.session_label()),
            ],
        );
        // z.E.023／FR-816：对话视图底栏追加上下文窗口徽标；空＝无数据，不占位。
        if self.view == ViewId::Chat && !self.context_badge.is_empty() {
            return format!("{base} · {}", self.context_badge);
        }
        base
    }
}
