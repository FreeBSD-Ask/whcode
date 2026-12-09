//! # 文件关联打开请求的纯模型（FR-846／TB-19）
//!
//! 只判定“登记哪些类型、启动参数里哪些是附件、一次最多几个、多窗口时进哪个窗口”。
//! 系统注册表／LaunchServices 的注册与注销、向运行中实例投递附件属于平台接线
//! （未取得，登记在 T476）；本模块不写注册表、不启动进程、不读文件系统。
//!
//! 附件数量上限与 `whcode-app::media::MAX_ATTACHMENTS` 同口径（10）。ZCode 4.2 的
//! `open-file-with-zcode.md` 仍写 8，两者存在文档口径差，标 `[待验证]`，以实际附件
//! 校验上限为准。

use std::path::{Path, PathBuf};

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

/// 解析启动参数：跳过 argv[0]、开关参数（`-`／`--` 前缀），把登记类型的绝对路径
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
}
