//! 构建信息与版本单一事实源（FR-853／ADR-147）。
//!
//! 集中 `DUCKDB_VERSION`、`LLVM_MINGW_VERSION` 与工具链缓存目录解析，供 `whcode-dev`、
//! `whcode-xtask`、`.cargo/config.toml` 与 CI 工作流（由契约测试校验）共享；
//! `whcode-xtask build-info [--json]` 以结构化输出暴露本模块采集的版本与目标信息。

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util;

/// DuckDB 引擎版本（与 `duckdb` crate `=1.20001.0`、vendor 路径与 CI 缓存键同源，TB-01）。
pub const DUCKDB_VERSION: &str = "2.0.1";

/// llvm-mingw 版本（固定；升级必须同步 ADR-073／ADR-141 与 `rust-toolchain.toml` 前置说明）。
pub const LLVM_MINGW_VERSION: &str = "20261215";

/// 仓库内默认工具链缓存目录（相对仓库根；受 `.gitignore` 排除）。
///
/// 2026-12-30（ADR-147／ADR-118 修订）：默认值由系统临时目录 `whcode-toolcache` 改为
/// `local/toolcache`，避免落入系统 TEMP 与清理保护口径冲突；CI 工作流显式导出
/// `WHCODE_TOOLCACHE` 指向 runner 临时目录，缓存路径与既有命中不受影响。
#[must_use]
pub fn default_toolcache_dir(root: &Path) -> PathBuf {
    root.join("local").join("toolcache")
}

/// 纯函数版工具链缓存目录解析（便于单测，不读进程环境）。
#[must_use]
pub fn resolve_toolcache_dir_with(
    root: &Path,
    explicit: Option<&str>,
    env_value: Option<&str>,
) -> PathBuf {
    if let Some(override_path) = explicit {
        let candidate = Path::new(override_path);
        return if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
    }
    if let Some(value) = env_value.filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    default_toolcache_dir(root)
}

/// 解析工具链缓存目录：`--cache-dir` 显式覆盖（相对路径相对 `root`）＞ `WHCODE_TOOLCACHE`
/// 环境变量（非空）＞ [`default_toolcache_dir`]。
#[must_use]
pub fn resolve_toolcache_dir(root: &Path, explicit: Option<&str>) -> PathBuf {
    let env_value = std::env::var_os("WHCODE_TOOLCACHE").and_then(|value| value.into_string().ok());
    resolve_toolcache_dir_with(root, explicit, env_value.as_deref())
}

/// 结构化构建信息（`whcode-xtask build-info [--json]` 的数据源）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfo {
    /// DuckDB 引擎版本。
    pub duckdb_version: String,
    /// llvm-mingw 版本。
    pub llvm_mingw_version: String,
    /// 宿主目标三元组（取自 `rustc -vV` 的 `host:` 行；缺 rustc 时退化为架构—系统名）。
    pub target_triple: String,
    /// `rustc --version` 首行；缺 rustc 时写 `unknown`。
    pub rustc_version: String,
    /// `rustc -Vv` 全文 SHA256 前 16 位（可作 CI 缓存键的编译器指纹）；缺 rustc 时为空串。
    pub rustc_vv_hash: String,
    /// 本包版本（`CARGO_PKG_VERSION`，workspace 继承）。
    pub package_version: String,
}

impl BuildInfo {
    /// 采集当前环境构建信息；信号缺失显式写 `unknown`／空串，不臆造版本。
    #[must_use]
    pub fn collect() -> Self {
        let (rustc_version, rustc_vv_hash, host) = probe_rustc();
        let fallback_target = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
        Self {
            duckdb_version: DUCKDB_VERSION.to_string(),
            llvm_mingw_version: LLVM_MINGW_VERSION.to_string(),
            target_triple: host.unwrap_or(fallback_target),
            rustc_version,
            rustc_vv_hash,
            package_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    /// 渲染 2 空格缩进 JSON（字段顺序固定；手写转义，避免为诊断输出新增 serde 依赖）。
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"schema_version\": 1,\n  \"duckdb_version\": \"{}\",\n  \"llvm_mingw_version\": \"{}\",\n  \"target_triple\": \"{}\",\n  \"rustc_version\": \"{}\",\n  \"rustc_vv_hash\": \"{}\",\n  \"package_version\": \"{}\"\n}}\n",
            json_escape(&self.duckdb_version),
            json_escape(&self.llvm_mingw_version),
            json_escape(&self.target_triple),
            json_escape(&self.rustc_version),
            json_escape(&self.rustc_vv_hash),
            json_escape(&self.package_version),
        )
    }
}

/// 调用 `rustc -Vv` 解析版本、全文哈希与宿主三元组；失败或缺失时显式退化。
fn probe_rustc() -> (String, String, Option<String>) {
    let Ok(output) = Command::new("rustc").arg("-Vv").output() else {
        return ("unknown".to_string(), String::new(), None);
    };
    if !output.status.success() || output.stdout.is_empty() {
        return ("unknown".to_string(), String::new(), None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text.lines().next().unwrap_or("unknown").trim().to_string();
    let full_hash = util::sha256_hex(&output.stdout);
    let hash = full_hash.chars().take(16).collect::<String>();
    let host = text.lines().find_map(|line| {
        line.strip_prefix("host:")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    });
    (version, hash, host)
}

/// JSON 字符串转义（不含外层引号；ASCII 之外原样保留，控制字符转 `\uXXXX`）。
fn json_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            control if control.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duckdb_and_llvm_versions_are_single_values() {
        assert_eq!(DUCKDB_VERSION, "2.0.1");
        assert_eq!(LLVM_MINGW_VERSION, "20261215");
    }

    #[test]
    fn default_toolcache_is_repo_local() {
        let root = Path::new("/example/repo");
        assert_eq!(
            default_toolcache_dir(root),
            root.join("local").join("toolcache")
        );
    }

    #[test]
    fn resolve_prefers_explicit_then_env_then_default() {
        let root = Path::new("/example/repo");
        assert_eq!(
            resolve_toolcache_dir_with(root, Some("custom/cache"), Some("/env/cache")),
            root.join("custom").join("cache")
        );
        // NFR-101：平台判定用运行时常量，不在 whcode-platform 之外写 cfgs。
        let abs = if std::env::consts::OS == "windows" {
            r"C:\toolcache"
        } else {
            "/abs/toolcache"
        };
        assert_eq!(
            resolve_toolcache_dir_with(root, Some(abs), None),
            PathBuf::from(abs)
        );
        assert_eq!(
            resolve_toolcache_dir_with(root, None, Some("/env/cache")),
            PathBuf::from("/env/cache")
        );
        assert_eq!(
            resolve_toolcache_dir_with(root, None, Some("")),
            default_toolcache_dir(root)
        );
    }

    #[test]
    fn json_output_contains_core_fields_and_escapes() {
        let info = BuildInfo {
            duckdb_version: DUCKDB_VERSION.to_string(),
            llvm_mingw_version: LLVM_MINGW_VERSION.to_string(),
            target_triple: "x86_64-pc-windows-gnullvm".to_string(),
            rustc_version: "rustc 1.101.0 \"quoted\"".to_string(),
            rustc_vv_hash: "0123456789abcdef".to_string(),
            package_version: "0.1.2".to_string(),
        };
        let json = info.to_json();
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"duckdb_version\": \"2.0.1\""));
        assert!(json.contains("\"llvm_mingw_version\": \"20261215\""));
        assert!(json.contains("\"target_triple\": \"x86_64-pc-windows-gnullvm\""));
        assert!(json.contains("rustc 1.101.0 \\\"quoted\\\""));
        assert!(json.ends_with("}\n"));
        assert_eq!(json_escape("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn collect_reports_versions() {
        let info = BuildInfo::collect();
        assert_eq!(info.duckdb_version, DUCKDB_VERSION);
        assert_eq!(info.llvm_mingw_version, LLVM_MINGW_VERSION);
        assert!(!info.package_version.is_empty());
        assert!(!info.target_triple.is_empty());
    }
}
