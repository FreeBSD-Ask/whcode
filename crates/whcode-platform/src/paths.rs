//! 路径约定：临时目录与工作区配置目录（§5.4）。
//!
//! 临时目录必须落在工作区配置的专用目录下，且启动时检查可写性与磁盘余量——"写到系统
//! 临时目录"只是各平台默认值的来源，不是绕过检查的理由。

use std::path::{Component, Path, PathBuf};

/// 返回当前平台的默认临时目录（供配置默认值使用；实际目录仍须通过工作区配置与启动检查）。
#[must_use]
pub fn default_temp_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}

/// 校验 `WHCODE_CONFIG_DIR` 覆盖值：只接受绝对路径。
///
/// 相对路径会随当前目录漂移，可能把信任清单落进工作区，让仓库文件获得自我授权
/// （CWE-829）；空值同样不可用。非法覆盖值一律 fail closed，不回落到平台默认。
fn config_dir_override(raw: std::ffi::OsString) -> Option<PathBuf> {
    let path = PathBuf::from(raw);
    if path.is_absolute() { Some(path) } else { None }
}

/// 用户级配置目录（工作区之外的信任决策存放处）。
///
/// 优先级：`WHCODE_CONFIG_DIR` → 平台标准位置（Windows `%APPDATA%\whcode`，
/// Unix `$XDG_CONFIG_HOME/whcode` 或 `~/.config/whcode`）。显式覆盖必须是绝对路径；
/// 相对路径或空值视为不可用（fail closed，不回落到平台默认）。都不可用时返回
/// `None`，调用方必须 fail closed——不把工作区文件当作可执行授权。
#[must_use]
pub fn user_config_dir() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("WHCODE_CONFIG_DIR") {
        return config_dir_override(raw);
    }
    #[cfg(windows)]
    {
        if let Some(dir) = std::env::var_os("APPDATA") {
            let path = PathBuf::from(dir);
            if !path.as_os_str().is_empty() {
                return Some(path.join("whcode"));
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let path = PathBuf::from(home);
            if !path.as_os_str().is_empty() {
                return Some(path.join("AppData").join("Roaming").join("whcode"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
            let path = PathBuf::from(dir);
            if !path.as_os_str().is_empty() {
                return Some(path.join("whcode"));
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            let path = PathBuf::from(home);
            if !path.as_os_str().is_empty() {
                return Some(path.join(".config").join("whcode"));
            }
        }
    }
    None
}

/// 去掉 Windows canonicalize 产生的 `\\?\` 前缀，供展示与信任清单比较。
///
/// 只影响 Windows 的 verbatim 前缀；UNC 路径还原成 `\\server\share`。其他平台原样返回。
#[must_use]
pub fn display_path(path: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            if let Some(unc) = rest.strip_prefix("UNC\\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            let bytes = rest.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return PathBuf::from(rest);
            }
        }
    }
    path.to_path_buf()
}

/// 尽量 canonicalize：从最近的存在祖先开始解析，再把尚不存在的尾部按字面拼回。
///
/// 目标路径本身（或其中间目录）不存在时不报错，返回“已解析部分 ＋ 字面尾部”。
/// 用于安全守卫的前缀比较：`canonicalize` 一侧解析了符号链接与 Windows 8.3 短名
/// （`RUNNER~1`）而另一侧没有时，同一目录会被判成不同路径（CI 的 ARM64 runner 上
/// `%TEMP%` 就是短名，2026-12-26 实测）。
#[must_use]
pub fn canonicalize_lenient(path: &Path) -> std::path::PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut prefix = absolute.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(canonical) = prefix.canonicalize() {
            let mut result = canonical;
            for part in tail.iter().rev() {
                result.push(part);
            }
            return result;
        }
        match (prefix.parent(), prefix.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                prefix = parent;
            }
            // 连父目录都取不到（盘根之外的异常输入）：保留字面绝对路径。
            _ => return absolute,
        }
    }
}

/// 判断 `path` 是否位于 `root` 之下（前缀比较，两侧先做 [`canonicalize_lenient`]）。
///
/// 两侧再经 [`display_path`] 去掉 Windows verbatim 前缀，按路径分量逐个比较；
/// Windows 上分量按 ASCII 大小写不敏感比较（`Path::canonicalize` 返回的实际大小写与
/// 用户字面给出的可能不同）。供“清单不得位于工作区内”这类安全守卫使用：
/// `Path::starts_with` 在 `\\?\C:\ws` 与 `C:\ws\auth.json` 之间、或 8.3 短名与长名
/// 之间都会误判为**不包含**，守卫因此在 Windows 上失效（2026-12-26 由测试发现）。
///
/// 相等路径返回 `true`（`root` 自身“位于”其下），与 `Path::starts_with` 同口径。
#[must_use]
pub fn is_within(path: &Path, root: &Path) -> bool {
    let path = display_path(&canonicalize_lenient(path));
    let root = display_path(&canonicalize_lenient(root));
    let mut left = path.components();
    for component in root.components() {
        let Some(other) = left.next() else {
            return false;
        };
        if !component_eq(other, component) {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn component_eq(left: Component<'_>, right: Component<'_>) -> bool {
    left.as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy())
}

#[cfg(not(windows))]
fn component_eq(left: Component<'_>, right: Component<'_>) -> bool {
    left == right
}

/// 把工作区路径转成信任清单里的比较键。
///
/// Windows 路径不区分大小写，统一小写；Unix 保持原样。调用方应先 canonicalize。
#[must_use]
pub fn path_key(path: &Path) -> String {
    let raw = display_path(path).to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        raw.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        raw
    }
}

/// 工作区配置目录：`<workspace>/.whcode`。
///
/// 传入的工作区路径应为绝对路径；本函数不做存在性检查（由配置加载与 `doctor` 负责）。
#[must_use]
pub fn workspace_config_dir(workspace_root: &Path) -> std::path::PathBuf {
    workspace_root.join(".whcode")
}

/// 工作区证书库目录：`<workspace>/.whcode/certs`（ADR-040 决策 1）。
///
/// 与工作区数据库同一信任边界（同用户、同 ACL）；本函数不做存在性检查与创建，
/// 目录初始化与文件编排属 `whcode-app` 的证书库模块。
#[must_use]
pub fn workspace_certs_dir(workspace_root: &Path) -> std::path::PathBuf {
    workspace_config_dir(workspace_root).join("certs")
}

/// 工作区专用临时目录：`<workspace>/tmp`（§5.4 `temp_directory`）。
///
/// DuckDB `temp_directory` 必须指向工作区内受控目录，而非系统临时目录——这样磁盘余量与
/// `max_temp_directory_size` 的约束才有明确归属；可写性检查在启动期进行（§5.4）。
#[must_use]
pub fn workspace_temp_dir(workspace_root: &Path) -> std::path::PathBuf {
    workspace_root.join("tmp")
}

/// 把已百分号解码的 `file://` 路径体转换成本机显示路径（LSP 结果回显，P5.3b／ADR-078）。
///
/// Windows：`/D:/src/lib.rs` → `D:\src\lib.rs`（去掉 URI 的盘符前导斜杠）；
/// Unix 家族：原样返回（`/home/a.rs`）。跨平台差异只能在本 crate 出现（NFR-101）。
#[must_use]
pub fn display_path_from_uri(decoded: &str) -> String {
    #[cfg(windows)]
    {
        let trimmed = decoded
            .strip_prefix('/')
            .filter(|rest| {
                let bytes = rest.as_bytes();
                bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
            })
            .unwrap_or(decoded);
        trimmed.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        decoded.to_string()
    }
}

/// 本地路径展示缩写（z.M.134）：位于用户主目录下时把主目录前缀替换为 `~`。
///
/// 主目录来源：Windows `USERPROFILE`，其他平台 `HOME`；缺失、空值或不构成路径边界时
/// 原样返回。只用于展示，不参与路径校验或信任比较。
#[must_use]
pub fn abbreviate_home(path: &str) -> String {
    #[cfg(windows)]
    let home = std::env::var("USERPROFILE").ok();
    #[cfg(not(windows))]
    let home = std::env::var("HOME").ok();
    abbreviate_home_with(path, home.as_deref())
}

/// [`abbreviate_home`] 的纯函数内核（测试与复用；不读环境）。
#[must_use]
pub fn abbreviate_home_with(path: &str, home: Option<&str>) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(home) = home.map(str::trim).filter(|home| !home.is_empty()) else {
        return trimmed.to_string();
    };
    let prefix = home.trim_end_matches(['/', '\\']);
    if prefix.is_empty() {
        return trimmed.to_string();
    }
    let Some(rest) = trimmed.strip_prefix(prefix) else {
        return trimmed.to_string();
    };
    if rest.is_empty() {
        return "~".to_string();
    }
    if rest.starts_with(['/', '\\']) {
        return format!("~{rest}");
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 盘符路径去前导斜杠并转本机分隔符；Unix 路径原样；无前导斜杠不 panic。
    #[test]
    fn display_path_from_uri_normalizes_per_platform() {
        #[cfg(windows)]
        {
            assert_eq!(display_path_from_uri("/D:/src/lib.rs"), r"D:\src\lib.rs");
            assert_eq!(display_path_from_uri("/d:/x"), r"d:\x");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(display_path_from_uri("/home/user/a.rs"), "/home/user/a.rs");
        }
        assert!(display_path_from_uri("weird").ends_with("weird"));
    }

    #[test]
    fn config_dir_is_dot_whcode_under_workspace() {
        let root = Path::new("/tmp/ws");
        assert_eq!(workspace_config_dir(root), PathBuf::from("/tmp/ws/.whcode"));
    }

    #[test]
    fn temp_dir_is_inside_workspace() {
        let root = Path::new("/tmp/ws");
        assert_eq!(workspace_temp_dir(root), PathBuf::from("/tmp/ws/tmp"));
    }

    /// ADR-040 决策 1：证书库落在工作区配置目录下的 `certs`，与数据库同一信任边界。
    #[test]
    fn certs_dir_is_under_workspace_config_dir() {
        let root = Path::new("/tmp/ws");
        assert_eq!(
            workspace_certs_dir(root),
            PathBuf::from("/tmp/ws/.whcode/certs")
        );
        assert_eq!(
            workspace_certs_dir(root),
            workspace_config_dir(root).join("certs"),
            "证书库目录必须与配置目录拼接一致（不另立第二套路径口径）"
        );
    }

    #[test]
    fn default_temp_dir_is_nonempty() {
        assert!(!default_temp_dir().as_os_str().is_empty());
    }

    /// 显式覆盖只接受绝对路径：相对路径会随当前目录漂移，可能把信任清单落进工作区。
    #[test]
    fn config_dir_override_requires_absolute_path() {
        let absolute = if cfg!(windows) {
            r"C:\whcode-config"
        } else {
            "/tmp/whcode-config"
        };
        assert_eq!(
            config_dir_override(std::ffi::OsString::from(absolute)),
            Some(PathBuf::from(absolute))
        );
        assert_eq!(
            config_dir_override(std::ffi::OsString::from("relative/config")),
            None
        );
        assert_eq!(config_dir_override(std::ffi::OsString::new()), None);
    }

    #[test]
    fn windows_verbatim_prefix_is_stripped_for_display_and_key() {
        #[cfg(windows)]
        {
            assert_eq!(
                display_path(Path::new(r"\\?\C:\ws")),
                PathBuf::from(r"C:\ws")
            );
            assert_eq!(
                display_path(Path::new(r"\\?\UNC\server\share")),
                PathBuf::from(r"\\server\share")
            );
            assert_eq!(path_key(Path::new(r"\\?\C:\WS")), r"c:\ws");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(display_path(Path::new("/ws")), PathBuf::from("/ws"));
            assert_eq!(path_key(Path::new("/WS")), "/WS");
        }
    }

    #[test]
    fn lenient_canonicalize_resolves_existing_and_keeps_missing_tail() {
        let dir = crate::testing::temp_dir_path("whcode-paths").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inner")).expect("建目录");
        assert_eq!(
            canonicalize_lenient(&dir.join("inner")),
            dir.join("inner").canonicalize().expect("存在路径可规范化"),
            "存在的路径与 canonicalize 同结果"
        );
        let missing = dir.join("inner").join("not-yet.json");
        let lenient = canonicalize_lenient(&missing);
        assert_eq!(
            lenient.file_name().and_then(|name| name.to_str()),
            Some("not-yet.json"),
            "不存在的尾部按字面保留"
        );
        assert!(is_within(&missing, &dir), "不存在的尾部不得让前缀判定失效");
        assert!(
            !is_within(&missing, &dir.join("inner").join("sibling")),
            "兄弟目录不得判为包含"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn is_within_handles_verbatim_prefix_and_case() {
        #[cfg(windows)]
        {
            // 守卫的真实形态：工作区来自 canonicalize（带 `\\?\`），清单来自绝对化（不带）。
            assert!(is_within(
                Path::new(r"C:\Users\me\ws\auth.json"),
                Path::new(r"\\?\C:\Users\me\ws")
            ));
            assert!(is_within(
                Path::new(r"\\?\C:\Users\Me\WS\auth.json"),
                Path::new(r"C:\Users\me\ws")
            ));
            assert!(
                is_within(Path::new(r"C:\ws"), Path::new(r"C:\ws")),
                "相等路径算包含"
            );
            assert!(!is_within(
                Path::new(r"C:\Users\me\ws-b\auth.json"),
                Path::new(r"C:\Users\me\ws")
            ));
            assert!(!is_within(Path::new(r"C:\ws"), Path::new(r"C:\ws\sub")));
        }
        #[cfg(not(windows))]
        {
            assert!(is_within(
                Path::new("/home/me/ws/auth.json"),
                Path::new("/home/me/ws")
            ));
            assert!(is_within(Path::new("/ws"), Path::new("/ws")));
            assert!(!is_within(
                Path::new("/home/me/ws-b/auth.json"),
                Path::new("/home/me/ws")
            ));
            assert!(
                !is_within(Path::new("/home/me/WS/auth.json"), Path::new("/home/me/ws")),
                "Unix 路径区分大小写"
            );
        }
    }

    #[test]
    fn abbreviate_home_replaces_only_a_path_boundary_prefix() {
        assert_eq!(
            abbreviate_home_with("/home/me/ws/app", Some("/home/me/")),
            "~/ws/app"
        );
        assert_eq!(
            abbreviate_home_with(r"C:\Users\me\ws\app", Some(r"C:\Users\me")),
            r"~\ws\app"
        );
        assert_eq!(abbreviate_home_with("/home/me", Some("/home/me")), "~");
        assert_eq!(
            abbreviate_home_with("/home/me2/ws", Some("/home/me")),
            "/home/me2/ws",
            "兄弟前缀不得误缩写"
        );
        assert_eq!(abbreviate_home_with("/tmp/ws", Some("/home/me")), "/tmp/ws");
        assert_eq!(abbreviate_home_with("/tmp/ws", None), "/tmp/ws");
        assert_eq!(abbreviate_home_with("", Some("/home/me")), "");
    }
}
