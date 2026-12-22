//! # 文件关联打开请求的纯模型（FR-846／TB-19）
//!
//! 只判定“登记哪些类型、启动参数里哪些是附件、一次最多几个、多窗口时进哪个窗口”。
//! 系统注册表／LaunchServices 的注册与注销、向运行中实例投递附件属于平台接线
//! （未取得，登记在 T476）；本模块不写注册表、不启动进程、不读文件系统。
//!
//! 注册与注销在此推进到**可执行的命令计划**： [`registration_plan`] 给出纯数据动作，
//! [`windows_commands`] 把动作展开为 `reg.exe` 的 argv（逐段参数，不经过 shell）。
//! 两者都不执行——真正的调用与回滚接线仍未取得，命令只供调用方审阅后自行执行。
//!
//! 附件数量上限与 `whcode-app::media::MAX_ATTACHMENTS` 同口径（10）。4.2.0 上游的
//! 文件打开文档仍写 8，两者存在文档口径差，标 `[待验证]`，以实际附件校验上限为准。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 一次打开请求可投递的附件上限（与附件校验上限一致）。
pub const MAX_OPEN_ATTACHMENTS: usize = 10;

/// 关联类别的展示分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssociationCategory {
    /// PDF。
    Pdf,
    /// 图片。
    Image,
    /// 视频。
    Video,
    /// 文本。
    Text,
    /// Office。
    Office,
    /// 网页、配置与数据。
    Web,
}

/// 登记的类型（单一事实源：打包配置与主进程共用）。
///
/// 只登记输入框能识别、能预览的类型；代码文件（js、ts、py 等）与无法预览的
/// 视频（mkv、avi）**不登记**，避免出现在每种文件的“打开方式”里。
pub const FILE_ASSOCIATIONS: [(&str, AssociationCategory); 24] = [
    ("pdf", AssociationCategory::Pdf),
    ("png", AssociationCategory::Image),
    ("jpg", AssociationCategory::Image),
    ("jpeg", AssociationCategory::Image),
    ("gif", AssociationCategory::Image),
    ("webp", AssociationCategory::Image),
    ("svg", AssociationCategory::Image),
    ("mp4", AssociationCategory::Video),
    ("m4v", AssociationCategory::Video),
    ("mov", AssociationCategory::Video),
    ("webm", AssociationCategory::Video),
    ("txt", AssociationCategory::Text),
    ("md", AssociationCategory::Text),
    ("json", AssociationCategory::Text),
    ("csv", AssociationCategory::Text),
    ("log", AssociationCategory::Text),
    ("docx", AssociationCategory::Office),
    ("xlsx", AssociationCategory::Office),
    ("xls", AssociationCategory::Office),
    ("xlsm", AssociationCategory::Office),
    ("pptx", AssociationCategory::Office),
    ("html", AssociationCategory::Web),
    ("xml", AssociationCategory::Web),
    ("sql", AssociationCategory::Web),
];

/// 扩展名（小写、去点）对应的类别；未登记返回 `None`。
#[must_use]
pub fn association_category(extension: &str) -> Option<AssociationCategory> {
    let normalized = extension.trim_start_matches('.').to_ascii_lowercase();
    FILE_ASSOCIATIONS
        .iter()
        .find(|(ext, _)| *ext == normalized)
        .map(|(_, category)| *category)
}

/// 启动参数分类结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchRequest {
    /// 登记扩展名的绝对文件路径（去重、保序、≤ [`MAX_OPEN_ATTACHMENTS`]）。
    pub attachments: Vec<PathBuf>,
    /// deep link（`scheme://...` 或 `whcode:...`），由调用方先行处理。
    pub deep_links: Vec<String>,
    /// 其它参数（相对路径、未登记类型、目录等；带文件系统上下文的调用方再判定）。
    pub others: Vec<PathBuf>,
    /// 超过附件上限而未投递的数量（显式计数，不静默）。
    pub dropped: usize,
}

/// 判断参数是否为 deep link（含 `://` 或以 `whcode:` 开头，大小写不敏感）。
fn is_deep_link(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    lower.contains("://") || lower.starts_with("whcode:")
}

/// 解析启动参数：跳过 `argv[0]`、开关参数（`-`／`--` 前缀），把登记类型的绝对路径
/// 归为附件，deep link 单列，其余归入 `others`。
#[must_use]
pub fn classify_launch_args(args: &[String]) -> LaunchRequest {
    let mut request = LaunchRequest::default();
    for arg in args.iter().skip(1) {
        let trimmed = arg.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        if is_deep_link(trimmed) {
            if !request.deep_links.iter().any(|link| link == trimmed) {
                request.deep_links.push(trimmed.to_string());
            }
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            request.others.push(path);
            continue;
        }
        let registered = path
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|ext| association_category(ext).is_some());
        if !registered {
            request.others.push(path);
            continue;
        }
        if request.attachments.iter().any(|existing| existing == &path) {
            continue;
        }
        if request.attachments.len() >= MAX_OPEN_ATTACHMENTS {
            request.dropped += 1;
            continue;
        }
        request.attachments.push(path);
    }
    request
}

/// 一个候选窗口的聚焦信息（由平台层采集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowFocus {
    /// 窗口 ID。
    pub id: u64,
    /// 最近一次聚焦的时间（Unix 毫秒）。
    pub focused_at_ms: u64,
    /// 是否主窗口（弹窗、托盘等不参与投递）。
    pub is_main: bool,
}

/// 多窗口时选**最近一次聚焦的主窗口**（不是列表第一个）；同刻按 ID 大者，结果确定。
#[must_use]
pub fn pick_target_window(windows: &[WindowFocus]) -> Option<&WindowFocus> {
    windows
        .iter()
        .filter(|window| window.is_main)
        .max_by_key(|window| (window.focused_at_ms, window.id))
}

/// 路径是否登记为可关联类型（供注册表展开用）。
#[must_use]
pub fn path_is_registered(path: &Path) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| association_category(ext).is_some())
}

/// 关联注册的作用域。
///
/// 只决定随后构造的 argv 根键（`HKCU`／`HKLM`），不进入 [`registration_plan`] 的
/// 计划内容：计划描述“登记哪些扩展名”，作用域是执行时的授权范围，先审后执行，
/// 两者分开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssociationScope {
    /// 当前用户（`HKCU`，不需要管理员）。
    CurrentUser,
    /// 本机全部用户（`HKLM`，需要管理员）。
    AllUsers,
}

impl AssociationScope {
    /// 该作用域对应的注册表根键。
    #[must_use]
    pub fn registry_root(self) -> &'static str {
        match self {
            AssociationScope::CurrentUser => "HKCU",
            AssociationScope::AllUsers => "HKLM",
        }
    }
}

/// 一条关联操作，纯数据、不含平台字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssociationAction {
    /// 登记扩展名，并把打开命令指向 `executable`。
    Register {
        /// 小写、无点的扩展名（如 `pdf`）。
        extension: String,
        /// 构建时确定的绝对可执行文件路径。
        executable: PathBuf,
    },
    /// 注销扩展名与所属 ProgID。
    Unregister {
        /// 小写、无点的扩展名（如 `pdf`）。
        extension: String,
    },
}

/// 生成注册计划：只为 [`FILE_ASSOCIATIONS`] 中的扩展名生成 [`AssociationAction::Register`]。
///
/// `executable` 为空或不是绝对路径时返回空计划：调用方据此拒绝注册，而不是猜一个
/// 路径。作用域不进入计划内容（见 [`AssociationScope`]），由命令构造阶段决定 argv
/// 根键；参数保留使调用方在计划阶段就明确目标作用域。
#[must_use]
pub fn registration_plan(scope: AssociationScope, executable: &Path) -> Vec<AssociationAction> {
    // 作用域只决定 argv 根键，不进入计划；显式忽略以免误读为计划差异。
    let _ = scope;
    if !is_usable_executable(executable) {
        return Vec::new();
    }
    FILE_ASSOCIATIONS
        .iter()
        .map(|(extension, _)| AssociationAction::Register {
            extension: (*extension).to_string(),
            executable: executable.to_path_buf(),
        })
        .collect()
}

/// 生成注销计划：为全部登记扩展名生成 [`AssociationAction::Unregister`]。
///
/// 只撤销 [`FILE_ASSOCIATIONS`] 内的接管项，不触碰未登记类型；不执行命令。
#[must_use]
pub fn unregistration_plan() -> Vec<AssociationAction> {
    FILE_ASSOCIATIONS
        .iter()
        .map(|(extension, _)| AssociationAction::Unregister {
            extension: (*extension).to_string(),
        })
        .collect()
}

/// 把计划展开为 Windows `reg.exe` 的 argv 列表（每条命令一个字符串数组）。
///
/// 默认使用当前用户作用域（`HKCU`，无需管理员）；全部用户见
/// [`windows_commands_for`]。只构造参数，不启动进程、不写注册表。`reg.exe`
/// 直接接收 argv，不经过 shell；仍做字符集校验防注入：扩展名只允许 ASCII 字母
/// 数字，路径不得含控制字符或双引号。非法条目被跳过，不猜测修正。
#[must_use]
pub fn windows_commands(plan: &[AssociationAction]) -> Vec<Vec<String>> {
    windows_commands_for(AssociationScope::CurrentUser, plan)
}

/// 与 [`windows_commands`] 相同，但显式指定作用域的注册表根键（`HKCU`／`HKLM`）。
#[must_use]
pub fn windows_commands_for(
    scope: AssociationScope,
    plan: &[AssociationAction],
) -> Vec<Vec<String>> {
    let root = scope.registry_root();
    let mut commands = Vec::new();
    for action in plan {
        match action {
            AssociationAction::Register {
                extension,
                executable,
            } => {
                if !is_safe_extension(extension) || !is_usable_executable(executable) {
                    continue;
                }
                let extension_key = format!(r"{root}\Software\Classes\.{extension}");
                let progid = format!("WHCode.{extension}");
                let command_key = format!(r"{root}\Software\Classes\{progid}\shell\open\command");
                let command_data = format!("\"{}\" \"%1\"", executable.to_string_lossy());
                commands.push(vec![
                    "reg".to_string(),
                    "add".to_string(),
                    extension_key,
                    "/ve".to_string(),
                    "/d".to_string(),
                    progid,
                    "/f".to_string(),
                ]);
                commands.push(vec![
                    "reg".to_string(),
                    "add".to_string(),
                    command_key,
                    "/ve".to_string(),
                    "/d".to_string(),
                    command_data,
                    "/f".to_string(),
                ]);
            }
            AssociationAction::Unregister { extension } => {
                if !is_safe_extension(extension) {
                    continue;
                }
                let extension_key = format!(r"{root}\Software\Classes\.{extension}");
                let progid_key = format!(r"{root}\Software\Classes\WHCode.{extension}");
                commands.push(vec![
                    "reg".to_string(),
                    "delete".to_string(),
                    extension_key,
                    "/f".to_string(),
                ]);
                commands.push(vec![
                    "reg".to_string(),
                    "delete".to_string(),
                    progid_key,
                    "/f".to_string(),
                ]);
            }
        }
    }
    commands
}

/// 扩展名只允许 ASCII 字母数字：无点、无空白、无 shell 元字符，可安全拼进键路径。
fn is_safe_extension(extension: &str) -> bool {
    !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// 可执行路径必须绝对、非空，且不含控制字符或双引号（后者会破坏命令行引号形态）。
fn is_usable_executable(executable: &Path) -> bool {
    executable.is_absolute()
        && !executable.as_os_str().is_empty()
        && executable
            .to_string_lossy()
            .chars()
            .all(|ch| !ch.is_control() && ch != '"')
}

/// 命令执行抽象（注册／注销的实际执行接线，T476）。
///
/// 真实实现直接 `Command::new(program).args(args)`，不经 shell；测试用假实现只记录
/// argv、不触碰注册表。执行前命令已由 [`windows_commands`] 做过字符集校验。
pub trait CommandRunner {
    /// 执行一条 argv；失败返回可读原因（停止后续命令）。
    fn run(&mut self, argv: &[String]) -> Result<(), String>;
}

/// 顺序执行结果：`failed` 为首条失败的下标，其后命令计入 `skipped`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplyOutcome {
    /// 成功执行的命令数。
    pub applied: usize,
    /// 首条失败的命令下标（全成功为 `None`）。
    pub failed: Option<usize>,
    /// 因前序失败而未执行的命令数。
    pub skipped: usize,
}

/// 按顺序执行命令；遇到首条失败即停，不继续写注册表。
pub fn apply_commands<R: CommandRunner>(runner: &mut R, commands: &[Vec<String>]) -> ApplyOutcome {
    for (index, argv) in commands.iter().enumerate() {
        if runner.run(argv).is_err() {
            return ApplyOutcome {
                applied: index,
                failed: Some(index),
                skipped: commands.len() - index - 1,
            };
        }
    }
    ApplyOutcome {
        applied: commands.len(),
        failed: None,
        skipped: 0,
    }
}

/// 真实进程执行器：argv 逐段传给 `Command`，不拼 shell，不读输出。
///
/// 直接调用会改动系统注册表；调用方必须先展示 [`registration_plan`]／
/// [`unregistration_plan`] 并取得用户确认，再对 [`windows_commands`] 的结果执行。
#[derive(Debug, Clone, Copy, Default)]
pub struct StdCommandRunner;

impl CommandRunner for StdCommandRunner {
    fn run(&mut self, argv: &[String]) -> Result<(), String> {
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| "命令 argv 为空，拒绝执行".to_string())?;
        if program.is_empty() {
            return Err("命令程序名为空，拒绝执行".to_string());
        }
        let status = Command::new(program)
            .args(args)
            .status()
            .map_err(|err| format!("启动命令失败：{err}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("命令以非零状态退出：{status}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(name: &str) -> String {
        std::env::temp_dir().join(name).display().to_string()
    }

    #[test]
    fn registered_set_is_closed_and_excludes_code_and_unpreviewable_video() {
        assert_eq!(association_category(".PDF"), Some(AssociationCategory::Pdf));
        assert_eq!(association_category("md"), Some(AssociationCategory::Text));
        assert_eq!(
            association_category("mp4"),
            Some(AssociationCategory::Video)
        );
        assert_eq!(
            association_category("docx"),
            Some(AssociationCategory::Office)
        );
        assert_eq!(association_category("sql"), Some(AssociationCategory::Web));
        for excluded in ["ts", "js", "py", "mkv", "avi", "zip"] {
            assert_eq!(association_category(excluded), None, "{excluded} 不登记");
        }
        assert!(path_is_registered(Path::new("a.pdf")));
        assert!(!path_is_registered(Path::new("a.ts")));
    }

    #[test]
    fn launch_args_split_attachments_links_and_others() {
        let pdf = absolute("a.pdf");
        let txt = absolute("b.txt");
        let ts = absolute("c.ts");
        let args: Vec<String> = vec![
            "whcode.exe".to_string(),
            "--flag".to_string(),
            pdf.clone(),
            "whcode://session/S-1".to_string(),
            "relative.md".to_string(),
            ts,
            txt.clone(),
            pdf.clone(),
        ];
        let request = classify_launch_args(&args);
        assert_eq!(
            request.attachments,
            vec![PathBuf::from(&pdf), PathBuf::from(&txt)],
            "去重、保序、只收登记类型的绝对路径"
        );
        assert_eq!(request.deep_links, vec!["whcode://session/S-1"]);
        assert_eq!(request.others.len(), 2, "相对路径与未登记类型");
        assert_eq!(request.dropped, 0);
    }

    #[test]
    fn attachments_beyond_cap_are_counted_not_silently_dropped() {
        let args: Vec<String> = std::iter::once("whcode.exe".to_string())
            .chain((0..MAX_OPEN_ATTACHMENTS + 2).map(|index| absolute(&format!("f{index}.png"))))
            .collect();
        let request = classify_launch_args(&args);
        assert_eq!(request.attachments.len(), MAX_OPEN_ATTACHMENTS);
        assert_eq!(request.dropped, 2, "超出部分显式计数");
    }

    #[test]
    fn picks_most_recently_focused_main_window() {
        let windows = [
            WindowFocus {
                id: 1,
                focused_at_ms: 100,
                is_main: true,
            },
            WindowFocus {
                id: 2,
                focused_at_ms: 300,
                is_main: true,
            },
            WindowFocus {
                id: 9,
                focused_at_ms: 900,
                is_main: false,
            },
        ];
        assert_eq!(pick_target_window(&windows).map(|w| w.id), Some(2));
        assert_eq!(pick_target_window(&[]), None);
        // 同刻按 ID 大者，结果确定。
        let tie = [
            WindowFocus {
                id: 3,
                focused_at_ms: 5,
                is_main: true,
            },
            WindowFocus {
                id: 4,
                focused_at_ms: 5,
                is_main: true,
            },
        ];
        assert_eq!(pick_target_window(&tie).map(|w| w.id), Some(4));
    }

    #[test]
    fn registration_plan_covers_exactly_the_registered_extensions() {
        let executable = std::env::temp_dir().join("WHCode").join("whcode.exe");
        let plan = registration_plan(AssociationScope::CurrentUser, &executable);
        assert_eq!(plan.len(), FILE_ASSOCIATIONS.len());
        for (action, (extension, _)) in plan.iter().zip(FILE_ASSOCIATIONS.iter()) {
            match action {
                AssociationAction::Register {
                    extension: planned,
                    executable: planned_executable,
                } => {
                    assert_eq!(planned.as_str(), *extension);
                    assert_eq!(planned_executable, &executable);
                }
                AssociationAction::Unregister { .. } => panic!("计划只应包含 Register"),
            }
        }
        for excluded in ["ts", "js", "py", "mkv", "avi", "zip"] {
            assert!(
                plan.iter().all(|action| !matches!(
                    action,
                    AssociationAction::Register { extension, .. } if extension == excluded
                )),
                "{excluded} 不在计划中"
            );
        }
    }

    #[test]
    fn empty_or_relative_executable_yields_empty_plan() {
        for scope in [AssociationScope::CurrentUser, AssociationScope::AllUsers] {
            assert!(registration_plan(scope, Path::new("")).is_empty());
            assert!(registration_plan(scope, Path::new("whcode.exe")).is_empty());
            assert!(registration_plan(scope, Path::new(r"bin\whcode.exe")).is_empty());
        }
        let absolute = std::env::temp_dir().join("whcode.exe");
        assert!(!registration_plan(AssociationScope::CurrentUser, &absolute).is_empty());
    }

    #[test]
    fn register_commands_are_single_argv_elements_with_quoted_path() {
        let executable = std::env::temp_dir().join("WH Code").join("whcode.exe");
        let plan = vec![AssociationAction::Register {
            extension: "pdf".to_string(),
            executable: executable.clone(),
        }];
        let commands = windows_commands(&plan);
        assert_eq!(commands.len(), 2);
        assert_eq!(
            commands[0],
            vec![
                "reg".to_string(),
                "add".to_string(),
                r"HKCU\Software\Classes\.pdf".to_string(),
                "/ve".to_string(),
                "/d".to_string(),
                "WHCode.pdf".to_string(),
                "/f".to_string(),
            ]
        );
        assert_eq!(
            commands[1][2],
            r"HKCU\Software\Classes\WHCode.pdf\shell\open\command"
        );
        assert_eq!(
            commands[1][5],
            format!("\"{}\" \"%1\"", executable.display())
        );
        assert_eq!(commands[1][6], "/f");
        for command in &commands {
            for argument in command {
                assert!(!argument.starts_with('&'), "argv 不得以 & 起头");
                assert!(!argument.starts_with('|'), "argv 不得以 | 起头");
                assert!(!argument.starts_with(';'), "argv 不得以 ; 起头");
            }
        }
    }

    #[test]
    fn unregister_mirrors_the_register_keys() {
        let executable = std::env::temp_dir().join("whcode.exe");
        let register = windows_commands(&[AssociationAction::Register {
            extension: "md".to_string(),
            executable,
        }]);
        let unregister = windows_commands(&[AssociationAction::Unregister {
            extension: "md".to_string(),
        }]);
        assert_eq!(unregister.len(), 2);
        assert_eq!(unregister[0][2], register[0][2]);
        assert_eq!(
            register[1][2].strip_suffix(r"\shell\open\command"),
            Some(unregister[1][2].as_str()),
            "注销键与登记键同源"
        );
        assert_eq!(unregister[0][3], "/f");
        assert_eq!(unregister[1][3], "/f");
    }

    #[test]
    fn unsafe_extensions_and_paths_are_skipped_not_sanitized() {
        for extension in [
            "", ".pdf", "p df", "pdf&calc", "pdf|calc", "pdf;calc", "pédf",
        ] {
            let plan = [AssociationAction::Unregister {
                extension: extension.to_string(),
            }];
            assert!(
                windows_commands(&plan).is_empty(),
                "扩展名 {extension:?} 应被跳过"
            );
        }
        let control = std::env::temp_dir().join("bad\nname.exe");
        let quote = std::env::temp_dir().join("bad\"name.exe");
        for executable in [control, quote] {
            let plan = [AssociationAction::Register {
                extension: "pdf".to_string(),
                executable,
            }];
            assert!(windows_commands(&plan).is_empty(), "非法路径应被跳过");
        }
    }

    #[test]
    fn all_users_scope_switches_registry_root() {
        let executable = std::env::temp_dir().join("whcode.exe");
        let plan = registration_plan(AssociationScope::AllUsers, &executable);
        assert_eq!(
            plan,
            registration_plan(AssociationScope::CurrentUser, &executable),
            "作用域不进入计划内容"
        );
        let all_users = windows_commands_for(AssociationScope::AllUsers, &plan);
        assert!(!all_users.is_empty());
        assert!(
            all_users
                .iter()
                .all(|command| command[2].starts_with(r"HKLM\Software\Classes\"))
        );
        let current = windows_commands(&plan);
        assert!(
            current
                .iter()
                .all(|command| command[2].starts_with(r"HKCU\Software\Classes\"))
        );
    }

    /// T476：注销计划覆盖全部登记类型，展开为逐扩展名的 delete 命令。
    #[test]
    fn unregistration_plan_covers_registered_set_and_expands_to_delete_commands() {
        let plan = unregistration_plan();
        assert_eq!(plan.len(), FILE_ASSOCIATIONS.len());
        let commands = windows_commands(&plan);
        assert_eq!(
            commands.len(),
            FILE_ASSOCIATIONS.len() * 2,
            "每个扩展名两条"
        );
        assert!(
            commands
                .iter()
                .all(|command| command[1] == "delete" && command[0] == "reg")
        );
    }

    /// T476：执行按顺序进行；首个失败即停，未执行项计入 skipped。
    #[test]
    fn apply_commands_stops_at_first_failure() {
        struct Recorder {
            fail_at: usize,
            seen: Vec<Vec<String>>,
        }
        impl CommandRunner for Recorder {
            fn run(&mut self, argv: &[String]) -> Result<(), String> {
                if self.seen.len() == self.fail_at {
                    return Err("boom".to_string());
                }
                self.seen.push(argv.to_vec());
                Ok(())
            }
        }
        let commands = vec![
            vec!["reg".to_string(), "add".to_string()],
            vec!["reg".to_string(), "add".to_string()],
            vec!["reg".to_string(), "add".to_string()],
        ];
        let mut ok = Recorder {
            fail_at: usize::MAX,
            seen: Vec::new(),
        };
        let outcome = apply_commands(&mut ok, &commands);
        assert_eq!(
            outcome,
            ApplyOutcome {
                applied: 3,
                failed: None,
                skipped: 0
            }
        );
        assert_eq!(ok.seen.len(), 3);

        let mut fail = Recorder {
            fail_at: 1,
            seen: Vec::new(),
        };
        let outcome = apply_commands(&mut fail, &commands);
        assert_eq!(
            outcome,
            ApplyOutcome {
                applied: 1,
                failed: Some(1),
                skipped: 1
            }
        );
        assert_eq!(fail.seen.len(), 1, "失败后的命令不执行");
    }

    /// T476：真实执行器拒绝空 argv（不启动进程）。
    #[test]
    fn std_runner_rejects_empty_argv() {
        let mut runner = StdCommandRunner;
        assert_eq!(
            runner.run(&[]).expect_err("空 argv 必须拒绝"),
            "命令 argv 为空，拒绝执行"
        );
        assert_eq!(
            runner.run(&["".to_string()]).expect_err("空程序名必须拒绝"),
            "命令程序名为空，拒绝执行"
        );
    }
}
