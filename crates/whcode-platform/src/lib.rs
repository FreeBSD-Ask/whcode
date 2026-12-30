//! # whcode-platform
//!
//! 操作系统差异集中层（NFR-101）：全部 `cfg(target_os)` 平台分支**必须**收敛于本 crate，
//! 其他 crate 通过本模块的稳定 API 获得平台行为。平台依赖与可选功能以 Cargo feature
//! 隔离（NFR-102）。
//!
//! 当前覆盖：进程终止策略（Windows 子进程树 / BSD-类进程组）、路径与资源探测、
//! 本机名与私钥文件权限、终端能力接口、用户级字体注册（FR-717）。
//! 能力清单与未覆盖边界以各模块 API 与 `docs/matrices/` 为准，本处不维护状态快照。

#![warn(missing_docs)]

pub mod credentials;
pub mod file_association;
pub mod fonts;
pub mod host;
pub mod open;
pub mod paths;
pub mod process;
pub mod resources;
pub mod sandbox;
pub mod term;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod window;

pub use file_association::{
    ApplyOutcome, AssociationAction, AssociationScope, CommandRunner, StdCommandRunner,
    apply_commands, registration_plan, unregistration_plan, windows_commands, windows_commands_for,
};
pub use host::{
    create_private_dir, create_private_file, create_private_file_new, hostname,
    restrict_private_file,
};
pub use paths::{default_temp_dir, workspace_certs_dir, workspace_config_dir, workspace_temp_dir};
pub use process::{
    TerminationPolicy, child_pids, configure_child_process_group, configure_child_window,
    interactive_shell_command, is_windows, process_exists, shell_command, shell_line_ending,
    sleep_command, terminate_tree, termination_policy_for,
};
pub use resources::{
    ProcessStats, ResourceLimits, available_physical_cores, current_rss_bytes,
    memory_limit_defaults, process_rss_bytes, process_stats, thread_budget,
};
pub use term::{is_window_minimized, stdin_is_interactive, terminal_size};
#[cfg(feature = "iced")]
pub use window::window_platform_specific;
pub use window::{
    DesktopCornerProfile, WindowControlsStyle, desktop_corner_profile, os_build,
    window_controls_style,
};
