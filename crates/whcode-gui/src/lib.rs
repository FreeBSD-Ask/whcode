//! # whcode-gui
//!
//! 原生桌面 GUI（FR-711—FR-715、ADR-027；交互对等见 ADR-056）。
//!
//! 边界：
//! - 取数只经 [`whcode_app::view_source`] 的只读快照，**不触库**、不绕过应用服务（ADR-003）；
//! - 不内嵌任何浏览器引擎（ADR-026）；渲染由 `iced` 自绘，使用 **tiny-skia 软件光栅**，
//!   默认不创建 GPU 上下文（NFR-212、ADR-027）；
//! - 空闲不重绘：没有定时器与动画，重绘只由输入或窗口事件触发（FR-714）；
//! - 写命令与 LLM 对话（ADR-056）：经装配根注入的 [`whcode_app::CommandExecutor`] 与
//!   [`GuiLlmExecutor`]，语义与 TUI 三端一致——`run_turn` 同步等待完成（执行期间界面
//!   阻塞，与 TUI 同）；破坏性命令预览→确认两段式；执行器未接入时显式提示
//!   `not_supported`（不静默无响应）。
//!
//! 渲染纪律（§5.3）：帧路径只消费准备阶段生成的纯数据快照，不反序列化 JSON、不查询数据库。

#![warn(missing_docs)]

pub mod main_window;
pub mod palette;
pub mod surface_map;

mod chat;
mod composer;
mod events;
mod panels;
mod render;
mod resize;
mod side_pane;
mod sidebar;
mod state;
mod theme;
mod types;
mod update;
mod view;

#[cfg(test)]
mod tests;

pub use theme::{FONT_SCALE_DEFAULT, FONT_SCALE_MAX, FONT_SCALE_MIN, FONT_SCALE_STEP, GuiTheme};
pub use types::{
    AutomationSource, AutomationTaskRow, BackgroundTaskRow, BackgroundTaskSource, FileIndex,
    FilePreview, FilePreviewer, FileTreeEntry, FileTreeListing, FontRow, FontsSource, GuiApprovals,
    GuiLlmExecutor, HookStatusRow, HooksSource, MAX_AUTOMATION_ROWS, MAX_HOOK_ROWS,
    MODEL_PROTOCOLS, McpTrustSource, McpTrustState, ModelDraft, ModelEditor, PreviewKind,
    RunOptions, SettingsStore, ShareSource, SubagentForm, SubagentFormField, SubagentModelRow,
    SubagentModelSource, SubagentModelState, TerminalChannel, TerminalEvent, TerminalHost,
    TerminalSender, TerminalSession, TerminalStream, UiPreferences, WorkspaceTree,
    hook_status_rows,
};
pub use view::{run, run_with_automation, run_with_hooks};

pub(crate) use chat::*;
pub(crate) use composer::*;
pub(crate) use events::*;
pub(crate) use panels::*;
pub(crate) use render::*;
pub(crate) use resize::*;
pub(crate) use side_pane::*;
pub(crate) use sidebar::*;
pub(crate) use state::*;
pub(crate) use theme::*;
pub(crate) use types::*;
pub(crate) use update::*;
pub(crate) use view::*;
