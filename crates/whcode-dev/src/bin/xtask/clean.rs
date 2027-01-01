//! `clean` 子命令：临时文件、中间产物、缓存与垃圾文件清理（T158／FR-828／FR-853／ADR-147）。
//!
//! 2026-12-30 统一重构（ADR-147）：以配置驱动方式覆盖 `target`／`temp`／`stray`／
//! `script`（别名 `local`）／`cache`／`download`／`toolchain`／`all`；旧 `--scope` 取值、
//! `--apply`／`--record`／`--verbose` 与退出码（0 成功含 dry-run、1 有删除失败或活跃构建
//! 拒绝、2 参数错误）保持兼容。新增选项：`--json`、`--cache-dir`、`--policy-file`、
//! `--max-age-days`、`--ignore-active`。
//!
//! 关键治理点：
//! - 活跃构建保护只把正在编译的 `rustc.exe`／`rustdoc.exe`／`cargo-clippy.exe`／
//!   `clippy-driver.exe` 视为阻塞进程；`cargo run` 的父 `cargo.exe` 不再误触发自锁。
//! - `target` 采用子项级扫描：包含运行中可执行文件的路径逐层下钻，正在运行的可执行
//!   文件本身计入“受保护跳过”，其余构建产物照常回收（不复制自身、不启动动态路径进程）。
//! - `toolchain` 只回收非当前锁定版本（`whcode_dev::build_info::LLVM_MINGW_VERSION`）
//!   的 llvm-mingw 目录与归档；当前版本与其缓存目录永不进入删除集。
//! - `cache` 覆盖 Rust 真实缓存（`target/*/incremental` 仅在 `--scope cache` 单查时纳入，
//!   避免与 `all` 的 `target` 子项重复计数）并保留历史 `__pycache__` 兜底；`--policy-file`
//!   可用行式规则覆盖保留项与额外删除模式、临时前缀。
//! - 全程安全 API（`is_symlink` 判定链接），零 `unsafe`（`unsafe_code = "forbid"`）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 系统 TEMP 下本项目的测试残留前缀（与 crates/tests 里的临时目录命名对应）。
///
/// `workspace-auth` 是旧版临时授权清单目录（新版本写 `whcode-workspace-auth`，
/// 已由 `whcode-` 前缀覆盖）；保留兼容前缀以回收历史残留（A31-19）。
const TEMP_PREFIXES: &[&str] = &["whcode-", "wt-probe-", "workspace-auth"];

/// 系统 TEMP 下匹配前缀但 `temp` scope 不整目录清理的长期对象。
///
/// `whcode-toolcache` 是 llvm-mingw 工具链缓存目录：整目录删除会连带当前锁定版本，
/// 因此 `temp` 跳过它；其中旧版本由 `toolchain` scope 按版本（保留当前锁定版本）选择性回收。
const TEMP_KEEP_ALWAYS: &[&str] = &["whcode-toolcache"];

/// 仓库内垃圾文件模式（stray）。git 跟踪文件恒不清理。
const STRAY_PATTERNS: &[&str] = &["*.tmp", "*.bak", "*.orig", "*.rej", "*~", "*.log"];

/// 永久豁免目录（stray 扫描跳过）：.git 与可再生产物根、运行证据目录。
const EXEMPT_DIRS: &[&str] = &[
    ".git",
    "target",
    "vendor",
    "script",
    "artifacts",
    "node_modules",
];

/// `local/` 的删除模式：一次性工作脚本与运行日志（优先于该模式的永久保留清单见 SCRIPT_KEEP_ALWAYS）。
const SCRIPT_DELETE_PATTERNS: &[&str] = &[
    "t[0-9]*.py",
    "add_*.py",
    "apply_*.py",
    "append_*.py",
    "update_*.py",
    "sync_*.py",
    "fix_*.py",
    "patch_*.py",
    "merge_*.py",
    "dedupe_*.py",
    "insert_*.py",
    "rename_*.py",
    "reorder_*.py",
    "export_*.py",
    "inspect_*.py",
    "list_*.py",
    "query_*.py",
    "verify_*.py",
    "accept_*.py",
    "allow_*.py",
    "close_*.py",
    "test_*.py",
    "*probe*.py",
    "tui_*.py",
    "*_baseline.py",
    "partial-*.md",
    "*.log",
    "*.zip",
];

/// `local/` 永久保留清单（优先于删除模式）：凭据、ADR-036 测量工具、考据数据与源文本。
const SCRIPT_KEEP_ALWAYS: &[&str] = &[
    "register_change.py",
    "precommit-verify.sh",
    "sensenova.env",
    "dml_cte_ab.py",
    "baseline_v7.py",
    "sacred_sources.duckdb",
    "sacred_exports",
    "export_sacred_sources.py",
    "inspect_sacred_sources.py",
    "list_sacred_files.py",
    "query_yike_quotes.py",
];

/// `local/` 下载缓存与旧发布目录删除模式（仅匹配“可重新取得”的对象）。
const DOWNLOAD_DELETE_PATTERNS: &[&str] = &[
    "duckdb-cli-*",
    "release-*",
    "build-release-*",
    "ci-*",
    "audit*",
    "*.tar.gz",
    "*.tgz",
    "*.zip",
    "*.7z",
];

/// download 永久豁免：外部参考源码、凭据与考据数据（与 SCRIPT_KEEP_ALWAYS 同口径显式重复）。
const DOWNLOAD_KEEP_ALWAYS: &[&str] = &[
    "dsh-src",
    "zcode-src",
    "better-harness-src",
    "sacred_sources.duckdb",
    "sacred_exports",
    "sensenova.env",
];

/// cache 扫描跳过的目录：版本库元数据、可再生产物根与构建依赖。
const CACHE_EXEMPT_DIRS: &[&str] = &[".git", "target", "vendor", "node_modules"];

/// 活跃保护：最近 N 秒修改过的对象视为“可能正在使用”，跳过。
const ACTIVE_WINDOW_SECONDS: u64 = 30 * 60;

/// target 清理前检查的活跃编译进程名（存在即拒绝执行，避免破坏正在进行的编译）。
///
/// 只列真正执行编译／文档生成的进程；`cargo.exe` 是启动器，经 `cargo run` 调用本工具时
/// 必然存在，作为阻塞条件会造成文档命令 100% 自锁（ADR-147 修复）。
const BUILD_PROCESS_NAMES: &[&str] = &[
    "rustc.exe",
    "rustdoc.exe",
    "cargo-clippy.exe",
    "clippy-driver.exe",
];

/// `--scope` 合法取值（保留别名 `local` 等价于 `script`；2026-12-30 新增 `toolchain`）。
const VALID_SCOPES: &[&str] = &[
    "target",
    "temp",
    "stray",
    "script",
    "local",
    "cache",
    "download",
    "toolchain",
    "all",
];

/// 解析后的 CLI 参数。
#[derive(Debug)]
pub(crate) struct CleanArgs {
    pub(crate) scope: String,
    pub(crate) apply: bool,
    pub(crate) record: bool,
    pub(crate) verbose: bool,
    pub(crate) json: bool,
    pub(crate) ignore_active: bool,
    pub(crate) cache_dir: Option<String>,
    pub(crate) policy_file: Option<String>,
    pub(crate) max_age_days: Option<u64>,
}

/// 一个清理对象（`scope` 为分组名，`path` 为展示路径，`bytes` 为递归字节数）。
pub(crate) struct Item {
    pub(crate) scope: &'static str,
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

/// 删除失败条目（路径、错误文案、字节）。
type FailureEntry = (String, String, u64);

/// 阻塞条目（路径、错误文案、字节、阻塞原因）。
type BlockedEntry = (String, String, u64, String);

/// 策略文件覆盖项（`--policy-file`；每行 `keep <glob>`／`delete-local <glob>`／
/// `delete-download <glob>`／`temp-prefix <前缀>`，`#` 注释与空行忽略）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct PolicyOverrides {
    pub(crate) keep: Vec<String>,
    pub(crate) delete_local: Vec<String>,
    pub(crate) delete_download: Vec<String>,
    pub(crate) temp_prefixes: Vec<String>,
}

/// 解析策略文件文本（纯函数，便于单测）。
///
/// # Errors
///
/// 行缺少模式值、模式值为空或指令未知时返回带行号的错误文本。
pub(crate) fn parse_policy(text: &str) -> Result<PolicyOverrides, String> {
    let mut overrides = PolicyOverrides::default();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((kind, pattern)) = line.split_once(char::is_whitespace) else {
            return Err(format!("第 {} 行缺少模式值：{line}", index + 1));
        };
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Err(format!("第 {} 行模式值为空", index + 1));
        }
        match kind {
            "keep" => overrides.keep.push(pattern.to_string()),
            "delete-local" => overrides.delete_local.push(pattern.to_string()),
            "delete-download" => overrides.delete_download.push(pattern.to_string()),
            "temp-prefix" => overrides.temp_prefixes.push(pattern.to_string()),
            other => return Err(format!("第 {} 行未知指令：{other}", index + 1)),
        }
    }
    Ok(overrides)
}

/// 参数用法（错误提示与文档共用同一文本）。
fn usage_text() -> &'static str {
    "用法：whcode-xtask clean --scope <target|temp|stray|script|local|cache|download|toolchain|all> [--apply] [--record] [--verbose] [--json] [--cache-dir <目录>] [--policy-file <文件>] [--max-age-days <天数>] [--ignore-active]"
}

/// 按展示路径去重（保留首次命中的分组与字节数），避免跨 scope 规则重叠重复删除。
fn dedupe_items(items: &mut Vec<Item>) {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    items.retain(|item| seen.insert(item.path.clone()));
}

/// 当前运行的可执行文件路径（规范化失败时为原始路径）。
fn current_exe_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(std::fs::canonicalize(&exe).unwrap_or(exe))
}

/// `whcode-xtask clean` 入口。退出码：0 成功（含 dry-run）、1 有删除失败或活跃构建拒绝、2 参数错误。
///
/// # Errors
///
/// 仅当参数解析后的子过程本身失败（如证据落盘写失败）返回错误文本；参数错误以退出码 2 表达。
pub(crate) fn gate_clean(root: &Path, args: &[String]) -> Result<i32, String> {
    let cfg = match parse_args(args) {
        Ok(cfg) => cfg,
        Err(message) => {
            eprintln!("whcode-xtask clean: error: {message}");
            eprintln!("{}", usage_text());
            return Ok(2);
        }
    };
    let overrides = match &cfg.policy_file {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => match parse_policy(&text) {
                Ok(parsed) => parsed,
                Err(message) => {
                    eprintln!("whcode-xtask clean: 策略文件 {path} 错误：{message}");
                    return Ok(2);
                }
            },
            Err(err) => {
                eprintln!("whcode-xtask clean: 无法读取策略文件 {path}：{err}");
                return Ok(2);
            }
        },
        None => PolicyOverrides::default(),
    };

    let now = SystemTime::now();
    let active_window = cfg
        .max_age_days
        .map(|days| days.saturating_mul(86_400))
        .unwrap_or(ACTIVE_WINDOW_SECONDS);
    let scope = cfg.scope.as_str();
    let mut items: Vec<Item> = Vec::new();
    let mut skipped_active: u64 = 0;
    let mut skipped_protected: u64 = 0;

    let mut script_keep: Vec<&str> = SCRIPT_KEEP_ALWAYS.to_vec();
    script_keep.extend(overrides.keep.iter().map(String::as_str));
    let mut script_delete: Vec<&str> = SCRIPT_DELETE_PATTERNS.to_vec();
    script_delete.extend(overrides.delete_local.iter().map(String::as_str));
    let mut download_keep: Vec<&str> = DOWNLOAD_KEEP_ALWAYS.to_vec();
    download_keep.extend(overrides.keep.iter().map(String::as_str));
    let mut download_delete: Vec<&str> = DOWNLOAD_DELETE_PATTERNS.to_vec();
    download_delete.extend(overrides.delete_download.iter().map(String::as_str));
    let mut temp_prefixes: Vec<String> = TEMP_PREFIXES.iter().map(|s| (*s).to_string()).collect();
    temp_prefixes.extend(overrides.temp_prefixes.iter().cloned());

    if scope == "target" || scope == "all" {
        let exe = current_exe_path();
        let (found, protected) = scan_target_with_protected(root, exe.as_deref());
        items.extend(found);
        skipped_protected += protected;
    }
    if scope == "temp" || scope == "all" {
        items.extend(scan_temp(root, now, active_window, &temp_prefixes));
    }
    if scope == "stray" || scope == "all" {
        items.extend(scan_stray(root));
    }
    if scope == "script" || scope == "local" || scope == "all" {
        let (found, skipped) = scan_named_dir(
            root,
            "local",
            "script",
            &script_delete,
            &script_keep,
            now,
            active_window,
        );
        items.extend(found);
        skipped_active += skipped;
    }
    if scope == "cache" || scope == "all" {
        let (found, skipped) = scan_cache(root, now, active_window, scope == "cache");
        items.extend(found);
        skipped_active += skipped;
    }
    if scope == "download" || scope == "all" {
        let (found, skipped) = scan_named_dir(
            root,
            "local",
            "download",
            &download_delete,
            &download_keep,
            now,
            active_window,
        );
        items.extend(found);
        skipped_active += skipped;
    }
    if scope == "toolchain" || scope == "all" {
        let (found, skipped) = scan_toolchain(
            root,
            cfg.cache_dir.as_deref(),
            now,
            active_window,
            &overrides.keep,
        );
        items.extend(found);
        skipped_active += skipped;
    }

    // 同一路径可能被多个 scope 的规则同时命中（例如 `local/ci-watch-*.log` 同时匹配
    // stray 的 `*.log`、script 的 `*.log` 与 download 的 `ci-*`）；按路径去重并保留先命中
    // 的分组，避免 `--scope all --apply` 重复删除把第二次尝试误记为删除失败。
    dedupe_items(&mut items);

    // 不可逆操作门禁：target 清理前复核活跃编译进程（见 BUILD_PROCESS_NAMES 说明）。
    if cfg.apply && (scope == "target" || scope == "all") && !cfg.ignore_active {
        let running = build_processes_running();
        if !running.is_empty() {
            let listed = running
                .iter()
                .map(|name| format!("'{name}'"))
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!(
                "whcode-xtask clean 拒绝执行：检测到活跃编译进程 [{listed}]，请等待其结束，或确认无编译依赖后加 --ignore-active"
            );
            return Ok(1);
        }
    }

    let total_bytes: u64 = items.iter().map(|item| item.bytes).sum();
    let mode = if cfg.apply { "APPLY" } else { "DRY-RUN" };
    if !cfg.json {
        if scope == "local" {
            println!("提示：local 为 script 的兼容别名，结果按 script 分组展示");
        }
        let gib = total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let mut header = format!(
            "[{mode}] scope={scope} 对象 {} 个，合计 {gib:.2} GiB",
            items.len()
        );
        if skipped_active > 0 {
            header.push_str(&format!("（活跃保护跳过 {skipped_active} 个）"));
        }
        if skipped_protected > 0 {
            header.push_str(&format!(
                "（运行中可执行文件保护跳过 {skipped_protected} 个）"
            ));
        }
        println!("{header}");

        // 按固定顺序分组并动态补齐其余 scope；默认每类只列前 10 大，--verbose 列全部。
        let mut by_scope: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
        for item in &items {
            by_scope.entry(item.scope).or_default().push(item);
        }
        let mut ordered: Vec<&str> = [
            "target",
            "temp",
            "stray",
            "script",
            "cache",
            "download",
            "toolchain",
        ]
        .into_iter()
        .filter(|name| by_scope.contains_key(name))
        .collect();
        for name in by_scope.keys() {
            if !ordered.contains(name) {
                ordered.push(name);
            }
        }
        for scope_name in ordered {
            let Some(entries) = by_scope.get(scope_name) else {
                continue;
            };
            let scope_bytes: u64 = entries.iter().map(|entry| entry.bytes).sum();
            let scope_gib = scope_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            println!("  [{scope_name}] {} 个，{scope_gib:.2} GiB", entries.len());
            let shown: Vec<&Item> = if cfg.verbose {
                entries.clone()
            } else {
                let mut sorted = entries.clone();
                sorted.sort_by_key(|item| std::cmp::Reverse(item.bytes));
                sorted.truncate(10);
                sorted
            };
            for item in &shown {
                let mb = item.bytes as f64 / (1024.0 * 1024.0);
                println!("    {mb:>10.1} MB  {}", item.path);
            }
            if shown.len() < entries.len() {
                println!(
                    "    …另有 {} 个较小对象（--verbose 查看）",
                    entries.len() - shown.len()
                );
            }
        }
    }

    let mut failures: Vec<FailureEntry> = Vec::new();
    let mut blocked: Vec<BlockedEntry> = Vec::new();
    if cfg.apply {
        let (apply_failures, apply_blocked) = apply_items(&items);
        let blocked_count = apply_blocked.len();
        if !cfg.json {
            println!(
                "已删除 {}/{} 个对象；失败 {}；阻塞 {}；受保护跳过 {}",
                items.len() - apply_failures.len() - blocked_count,
                items.len(),
                apply_failures.len(),
                blocked_count,
                skipped_protected
            );
            for (path, error, _) in &apply_failures {
                println!("  FAIL {path}：{error}");
            }
            for (path, error, _, _) in &apply_blocked {
                println!("  BLOCKED {path}：{error}");
            }
        }
        failures = apply_failures;
        blocked = apply_blocked;
    }

    let bytes_freed = total_bytes.saturating_sub(failures.iter().map(|entry| entry.2).sum::<u64>());

    if cfg.record {
        let stamp = format_stamp(&now);
        let date = format_iso_naive(&now);
        let report = RecordReport {
            date: &date,
            mode,
            scope,
            items: items.len() as u64,
            skipped_active,
            bytes_total: total_bytes,
            bytes_freed,
            failures: &failures,
            blocked: &blocked,
        };
        let out = root.join("artifacts").join(record_filename(&stamp, scope));
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("创建证据目录失败 {}：{err}", parent.display()))?;
        }
        std::fs::write(&out, render_record(&report))
            .map_err(|err| format!("写入证据失败 {}：{err}", out.display()))?;
        if !cfg.json {
            println!("证据：{}", out.display());
        }
    }

    if cfg.json {
        println!(
            "{}",
            render_clean_json(&CleanJsonReport {
                mode,
                scope,
                items: &items,
                skipped_active,
                skipped_protected,
                failures: &failures,
                blocked: &blocked,
                bytes_total: total_bytes,
                bytes_freed,
            })
        );
    }

    Ok(if failures.is_empty() { 0 } else { 1 })
}

/// 取得选项值：行内 `--name=value` 或下一个参数。
fn option_value(
    args: &[String],
    index: &mut usize,
    inline: Option<String>,
    what: &str,
) -> Result<String, String> {
    if let Some(value) = inline {
        return Ok(value);
    }
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{what} 需要一个取值"))
}

/// 解析命令行参数（支持 `--scope value`／`--flag=value` 形式与全部兼容开关）。
///
/// # Errors
///
/// 未知参数、缺取值或非法 scope 取值时返回错误文本（上层据此以退出码 2 报告）。
pub(crate) fn parse_args(args: &[String]) -> Result<CleanArgs, String> {
    let mut cfg = CleanArgs {
        scope: String::from("all"),
        apply: false,
        record: false,
        verbose: false,
        json: false,
        ignore_active: false,
        cache_dir: None,
        policy_file: None,
        max_age_days: None,
    };
    let mut index = 0;
    while index < args.len() {
        let raw = args[index].as_str();
        let (name, inline) = match raw.split_once('=') {
            Some((part, value)) => (part, Some(value.to_string())),
            None => (raw, None),
        };
        match name {
            "--scope" => {
                let value = option_value(args, &mut index, inline, "--scope")?;
                if !VALID_SCOPES.contains(&value.as_str()) {
                    return Err(format!(
                        "未知的 scope：{value}（可选 target/temp/stray/script/local/cache/download/toolchain/all）"
                    ));
                }
                cfg.scope = value;
            }
            "--cache-dir" => {
                cfg.cache_dir = Some(option_value(args, &mut index, inline, "--cache-dir")?);
            }
            "--policy-file" => {
                cfg.policy_file = Some(option_value(args, &mut index, inline, "--policy-file")?);
            }
            "--max-age-days" => {
                let value = option_value(args, &mut index, inline, "--max-age-days")?;
                let days = value
                    .parse::<u64>()
                    .map_err(|_| format!("--max-age-days 需要非负整数：{value}"))?;
                cfg.max_age_days = Some(days);
            }
            "--apply" => cfg.apply = true,
            "--record" => cfg.record = true,
            "--verbose" => cfg.verbose = true,
            "--json" => cfg.json = true,
            "--ignore-active" => cfg.ignore_active = true,
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    Ok(cfg)
}

/// 展示用路径：剥离 Windows verbatim（`\\?\`／`\\?\UNC\`）前缀，与 Python `pathlib` 展示同形。
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => rest.to_string(),
        None => text.into_owned(),
    }
}

/// 递归求和目录树下普通文件大小（符号链接不跟随目录、仅统计文件类链接的目标大小）。
pub(crate) fn dir_size(path: &Path) -> u64 {
    // 迭代栈代替递归，避免深层目录树（node_modules／target 多层缓存）触发栈溢出。
    let mut stack = vec![path.to_path_buf()];
    let mut total = 0_u64;
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                // os.walk(followlinks=False)：符号链接目录不递归、不计入；文件类链接按 stat 计入。
                if let Ok(meta) = std::fs::metadata(&entry_path)
                    && meta.is_file()
                {
                    total += meta.len();
                }
            } else if file_type.is_dir() {
                stack.push(entry_path);
            } else if let Ok(meta) = std::fs::metadata(&entry_path) {
                total += meta.len();
            }
        }
    }
    total
}

/// symlink／junction／reparse point 一律视为链接：不跟随、只删链接本身。无法判断时按链接处理。
fn is_link_like(path: &Path) -> bool {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return true,
    };
    let file_type = meta.file_type();
    // `is_symlink()` 跨平台覆盖符号链接；Windows 上自 Rust 1.58 起 junction 也判定为
    // symlink，故无需平台条件编译（NFR-101：分层门禁禁止 `whcode-platform` 之外的 cfg）。
    file_type.is_symlink()
}

/// `git ls-files --error-unmatch`：文件是否被 git 跟踪（跟踪文件永不清理）。
fn git_tracked(root: &Path, relative: &str) -> bool {
    // git 路径一律用正斜杠（Windows 上 str(relative) 会是反斜杠，这里统一归一）。
    let normalized = relative.replace('\\', "/");
    Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("ls-files")
        .arg("--error-unmatch")
        .arg(&normalized)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// 仓库根与 `git worktree list` 登记的其他工作树（目录存在才返回，主根去重）。
fn worktree_roots(root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![root.to_path_buf()];
    let Ok(output) = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["worktree", "list", "--porcelain"])
        .output()
    else {
        return roots;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let canon = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let root_canon = canon(root);
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("worktree ") else {
            continue;
        };
        let path = PathBuf::from(rest.trim());
        if canon(&path) == root_canon || !path.is_dir() {
            continue;
        }
        roots.push(path);
    }
    roots
}

/// target scope：仓库根与各工作树的 `target/`，可由 `cargo build --locked` 完全再生。
///
/// 采用子项级扫描：若运行中的可执行文件位于某 `target/` 内，逐层下钻到该文件所在位置，
/// 其余子项照常列出待删；该可执行文件本身计入受保护跳过（返回计数），不进入删除集。
/// 返回 `(待删项, 受保护跳过数)`。
pub(crate) fn scan_target_with_protected(
    root: &Path,
    protected_exe: Option<&Path>,
) -> (Vec<Item>, u64) {
    let mut items = Vec::new();
    let mut protected = 0_u64;
    let exe_canonical = protected_exe.and_then(|path| std::fs::canonicalize(path).ok());
    for base in worktree_roots(root) {
        let target = base.join("target");
        if !target.is_dir() {
            continue;
        }
        if let Some(exe) = &exe_canonical {
            let target_canonical =
                std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
            if exe.starts_with(&target_canonical) {
                collect_target_children(&target, exe, &mut items, &mut protected);
                continue;
            }
        }
        items.push(Item {
            scope: "target",
            path: display_path(&target),
            bytes: dir_size(&target),
        });
    }
    (items, protected)
}

/// 子项级收集：包含受保护可执行文件的路径逐层下钻，可执行文件本体计入受保护跳过，
/// 其余子项作为整项待删。
fn collect_target_children(
    dir: &Path,
    protected_exe: &Path,
    items: &mut Vec<Item>,
    protected: &mut u64,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        let canonical = std::fs::canonicalize(&child).unwrap_or_else(|_| child.clone());
        if canonical == protected_exe {
            *protected += 1;
            continue;
        }
        if child.is_dir() && protected_exe.starts_with(&canonical) {
            collect_target_children(&child, protected_exe, items, protected);
        } else {
            let bytes = if child.is_dir() {
                dir_size(&child)
            } else {
                file_size(&child)
            };
            items.push(Item {
                scope: "target",
                path: display_path(&child),
                bytes,
            });
        }
    }
}

/// temp scope：系统 TEMP 下匹配前缀的测试残留（跳过长期工具链缓存与活跃对象、不跟随链接）。
fn scan_temp(root: &Path, now: SystemTime, active_window: u64, prefixes: &[String]) -> Vec<Item> {
    let _ = root;
    scan_temp_in(&std::env::temp_dir(), now, active_window, prefixes)
}

/// `scan_temp` 的可注入目录实现（测试夹具用独立临时根，不触碰宿主 TEMP）。
fn scan_temp_in(
    temp: &Path,
    now: SystemTime,
    active_window: u64,
    prefixes: &[String],
) -> Vec<Item> {
    let mut items = Vec::new();
    for prefix in prefixes {
        let mut matched: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(temp) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with(prefix.as_str()) {
                    continue;
                }
                matched.push(entry.path());
            }
        }
        matched.sort();
        for entry in matched {
            if is_link_like(&entry) {
                continue;
            }
            let is_dir = entry.is_dir();
            let is_file = entry.is_file();
            if !is_dir && !is_file {
                continue;
            }
            let entry_name = entry
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if TEMP_KEEP_ALWAYS.contains(&entry_name.as_str()) {
                continue; // 长期工具链缓存目录：旧版本由 toolchain scope 选择性回收
            }
            let Some(age) = age_seconds(&now, &entry) else {
                continue;
            };
            if age < active_window {
                continue; // 活跃保护：可能正被并行测试使用
            }
            let bytes = if is_dir {
                dir_size(&entry)
            } else {
                file_size(&entry)
            };
            items.push(Item {
                scope: "temp",
                path: display_path(&entry),
                bytes,
            });
        }
    }
    items
}

/// stray scope：仓库内垃圾文件扩展名与根 `whcode.duckdb*`（git 跟踪文件恒不清理）。
fn scan_stray(root: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    collect_files(root, EXEMPT_DIRS, &mut files);
    for path in files {
        let Some(name) = path.file_name() else {
            continue;
        };
        let name = name.to_string_lossy();
        if !STRAY_PATTERNS
            .iter()
            .any(|pattern| glob_match(&name, pattern))
        {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let relative = relative.to_string_lossy().into_owned();
        if git_tracked(root, &relative) {
            continue; // 跟踪文件永不清理（哪怕名字像垃圾）
        }
        items.push(Item {
            scope: "stray",
            path: display_path(&path),
            bytes: file_size(&path),
        });
    }
    // 根级 whcode.duckdb* 运行时残留。
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut ducks: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().starts_with("whcode.duckdb"))
                    .unwrap_or(false)
            })
            .collect();
        ducks.sort();
        for duck in ducks {
            items.push(Item {
                scope: "stray",
                path: display_path(&duck),
                bytes: file_size(&duck),
            });
        }
    }
    items
}

/// `local/` 下一次级目录的临时脚本／下载缓存扫描（删除模式 + 永久保留清单 + 活跃保护）。
///
/// 保留清单按通配匹配（精确文件名同样匹配），以支持 `--policy-file keep <glob>` 扩展。
fn scan_named_dir(
    root: &Path,
    subdir: &str,
    scope_name: &'static str,
    delete_patterns: &[&str],
    keep_always: &[&str],
    now: SystemTime,
    active_window: u64,
) -> (Vec<Item>, u64) {
    let mut items = Vec::new();
    let mut skipped_active = 0_u64;
    let base = root.join(subdir);
    if !base.is_dir() {
        return (items, 0);
    }
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(&base) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
        Err(_) => return (items, 0),
    };
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name() else {
            continue;
        };
        let name = name.to_string_lossy();
        if keep_always.iter().any(|pattern| glob_match(&name, pattern)) {
            continue; // 永久保留优先于删除模式
        }
        if !delete_patterns
            .iter()
            .any(|pattern| glob_match(&name, pattern))
        {
            continue;
        }
        let Some(age) = age_seconds(&now, &path) else {
            continue;
        };
        if age < active_window {
            skipped_active += 1;
            continue; // 活跃保护
        }
        let is_dir = path.is_dir();
        let bytes = if is_dir {
            dir_size(&path)
        } else {
            file_size(&path)
        };
        items.push(Item {
            scope: scope_name,
            path: display_path(&path),
            bytes,
        });
    }
    (items, skipped_active)
}

/// cache scope：历史 `__pycache__`／`*.pyc` 兜底＋可选 Rust 增量缓存
/// （`target/*/incremental`，仅 `--scope cache` 单查时纳入，避免与 `all` 的 target 重复）。
fn scan_cache(
    root: &Path,
    now: SystemTime,
    active_window: u64,
    include_target_incremental: bool,
) -> (Vec<Item>, u64) {
    let mut items = Vec::new();
    let mut skipped_active = 0_u64;
    walk_cache(root, now, active_window, &mut items, &mut skipped_active);
    if include_target_incremental {
        for base in worktree_roots(root) {
            let target = base.join("target");
            let Ok(entries) = std::fs::read_dir(&target) else {
                continue;
            };
            for entry in entries.flatten() {
                let incremental = entry.path().join("incremental");
                if !incremental.is_dir() {
                    continue;
                }
                let Some(age) = age_seconds(&now, &incremental) else {
                    continue;
                };
                if age < active_window {
                    skipped_active += 1;
                    continue;
                }
                items.push(Item {
                    scope: "cache",
                    path: display_path(&incremental),
                    bytes: dir_size(&incremental),
                });
            }
        }
    }
    (items, skipped_active)
}

/// 递归走查 cache 目标：命中 `__pycache__` 目录即整目录回收并剪除；其余 `*.pyc` 文件单独回收。
fn walk_cache(
    dir: &Path,
    now: SystemTime,
    active_window: u64,
    items: &mut Vec<Item>,
    skipped_active: &mut u64,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            subdirs.push(path);
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        if !name.to_string_lossy().ends_with(".pyc") {
            continue;
        }
        let Some(age) = age_seconds(&now, &path) else {
            continue;
        };
        if age < active_window {
            *skipped_active += 1;
            continue;
        }
        items.push(Item {
            scope: "cache",
            path: display_path(&path),
            bytes: file_size(&path),
        });
    }
    for subdir in subdirs {
        let name = subdir.file_name().map(|name| name.to_string_lossy());
        if name
            .as_deref()
            .is_some_and(|name| CACHE_EXEMPT_DIRS.contains(&name))
        {
            continue;
        }
        let is_pycache = name.as_deref() == Some("__pycache__");
        if is_pycache {
            let Some(age) = age_seconds(&now, &subdir) else {
                continue;
            };
            if age < active_window {
                *skipped_active += 1;
                continue;
            }
            items.push(Item {
                scope: "cache",
                path: display_path(&subdir),
                bytes: dir_size(&subdir),
            });
            continue;
        }
        walk_cache(&subdir, now, active_window, items, skipped_active);
    }
}

/// 可能承载 llvm-mingw 工具链缓存的目录集合：当前解析目录（`--cache-dir`／环境变量／
/// 默认 `local/toolcache`）、历史 `local/toolchain` 与系统 TEMP 的 `whcode-toolcache`。
/// 仅返回实际存在的目录并去重。公开供 `cache report` 复用。
#[must_use]
pub(crate) fn toolchain_cache_dirs(root: &Path, cache_dir: Option<&str>) -> Vec<PathBuf> {
    let active = whcode_dev::build_info::resolve_toolcache_dir(root, cache_dir);
    let mut dirs = Vec::new();
    for candidate in [
        active,
        root.join("local").join("toolchain"),
        std::env::temp_dir().join("whcode-toolcache"),
    ] {
        if candidate.is_dir() && !dirs.contains(&candidate) {
            dirs.push(candidate);
        }
    }
    dirs
}

/// 公开的展示路径转换（供 `cache report` 复用同一 Windows verbatim 前缀剥离口径）。
#[must_use]
pub(crate) fn display_path_public(path: &Path) -> String {
    display_path(path)
}

/// toolchain scope：在工具链缓存目录集合中回收**非当前锁定版本**的 llvm-mingw 目录与归档。
///
/// 保护规则：名称包含 `whcode_dev::build_info::LLVM_MINGW_VERSION` 的项永不删除；
/// 命中 `keep` 通配模式（默认空，可由 `--policy-file keep <glob>` 补充）的不删除；
/// 年龄小于 `active_window` 的计入活跃跳过。
fn scan_toolchain(
    root: &Path,
    cache_dir: Option<&str>,
    now: SystemTime,
    active_window: u64,
    keep_patterns: &[String],
) -> (Vec<Item>, u64) {
    let dirs = toolchain_cache_dirs(root, cache_dir);
    scan_toolchain_dirs(&dirs, now, active_window, keep_patterns)
}

/// `scan_toolchain` 的目录列表版本（纯目录输入，便于单测隔离真实缓存目录）。
fn scan_toolchain_dirs(
    dirs: &[PathBuf],
    now: SystemTime,
    active_window: u64,
    keep_patterns: &[String],
) -> (Vec<Item>, u64) {
    let current = whcode_dev::build_info::LLVM_MINGW_VERSION;
    let mut items = Vec::new();
    let mut skipped_active = 0_u64;
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Some(name) = path.file_name() else {
                continue;
            };
            let name = name.to_string_lossy();
            if !name.starts_with("llvm-mingw-") {
                continue;
            }
            if name.contains(current) {
                continue; // 当前锁定版本：永不进入删除集
            }
            if keep_patterns
                .iter()
                .any(|pattern| glob_match(&name, pattern))
            {
                continue;
            }
            let Some(age) = age_seconds(&now, &path) else {
                continue;
            };
            if age < active_window {
                skipped_active += 1;
                continue;
            }
            let bytes = if path.is_dir() {
                dir_size(&path)
            } else {
                file_size(&path)
            };
            items.push(Item {
                scope: "toolchain",
                path: display_path(&path),
                bytes,
            });
        }
    }
    (items, skipped_active)
}

/// 列出正在运行的构建进程名（Windows tasklist；其他平台返回空），排序去重。
fn build_processes_running() -> Vec<String> {
    // 运行时判定平台（NFR-101 禁止 `whcode-platform` 之外的 cfg）；非 Windows 无 tasklist。
    if std::env::consts::OS != "windows" {
        return Vec::new();
    }
    let Ok(output) = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut running: Vec<String> = Vec::new();
    for line in text.lines() {
        // 与 Python 同口径：去空白、去首尾引号后按 `","` 切分取首列，再小写。
        let name = line
            .trim()
            .trim_matches('"')
            .split("\",\"")
            .next()
            .unwrap_or("")
            .to_lowercase();
        if BUILD_PROCESS_NAMES.contains(&name.as_str()) && !running.contains(&name) {
            running.push(name);
        }
    }
    running.sort();
    running
}

/// 删除对象；链接只删链接本身、目录用 ignore-errors 语义、文件删链接。返回 None 表示成功。
fn remove_item(path: &Path) -> Option<String> {
    match do_remove(path) {
        Ok(()) => {
            if path.exists() {
                Some("删除后仍存在（部分文件被占用）".to_string())
            } else {
                None
            }
        }
        Err(err) => Some(err),
    }
}

/// 执行单次删除：链接只删链接本身（junction 删链接点、symlink 用 unlink），
/// 目录用 ignore-errors 语义（占用/权限错误不中断整批），文件直接 unlink。
fn do_remove(path: &Path) -> Result<(), String> {
    if is_link_like(path) {
        let follows_dir = std::fs::metadata(path)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        let is_symlink = std::fs::symlink_metadata(path)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false);
        if follows_dir && !is_symlink {
            std::fs::remove_dir(path).map_err(|err| err.to_string())
        } else {
            std::fs::remove_file(path).map_err(|err| err.to_string())
        }
    } else if path.is_dir() {
        let _cleanup = std::fs::remove_dir_all(path);
        Ok(())
    } else if path.is_file() {
        std::fs::remove_file(path).map_err(|err| err.to_string())
    } else {
        Ok(())
    }
}

/// 执行删除：逐项调用 `remove_item`，0 字节对象登记为阻塞、其余失败登记为失败。
fn apply_items(items: &[Item]) -> (Vec<FailureEntry>, Vec<BlockedEntry>) {
    let mut failures: Vec<FailureEntry> = Vec::new();
    let mut blocked: Vec<BlockedEntry> = Vec::new();
    for item in items {
        let Some(error) = remove_item(Path::new(&item.path)) else {
            continue;
        };
        if item.bytes == 0 {
            blocked.push((
                item.path.clone(),
                error,
                item.bytes,
                "0 字节对象被权限或占用拒绝，登记阻塞".to_string(),
            ));
        } else {
            failures.push((item.path.clone(), error, item.bytes));
        }
    }
    (failures, blocked)
}

/// 对象距今的修改年龄（秒）；无法取得 mtime 或 mtime 在未来时返回 None。
fn age_seconds(now: &SystemTime, path: &Path) -> Option<u64> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    match now.duration_since(modified) {
        Ok(duration) => Some(duration.as_secs()),
        Err(_) => None,
    }
}

/// 普通文件大小（跟随符号链接）；失败返回 0。
fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// 递归收集普通文件，跳过命名在 `skip` 内的目录（不下降、不收集目录本身）。
fn collect_files(dir: &Path, skip: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if skip.iter().any(|skip| *skip == name.as_ref()) {
                continue;
            }
            collect_files(&path, skip, out);
        } else {
            out.push(path);
        }
    }
}

/// Unix shell 风格通配匹配（支持 `*`、`?`、`[...]` 含 `!` 取反与 `a-z` 区间），整串匹配。
fn glob_match(name: &str, pattern: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    glob_from(&name, 0, &pattern, 0)
}

/// 通配匹配的递归内核（回溯式，处理 `*` 的多种切分）。
fn glob_from(
    name: &[char],
    mut name_index: usize,
    pattern: &[char],
    mut pattern_index: usize,
) -> bool {
    while pattern_index < pattern.len() {
        match pattern[pattern_index] {
            '*' => {
                while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
                    pattern_index += 1;
                }
                if pattern_index == pattern.len() {
                    return true;
                }
                let mut start = name_index;
                loop {
                    if glob_from(name, start, pattern, pattern_index) {
                        return true;
                    }
                    if start >= name.len() {
                        return false;
                    }
                    start += 1;
                }
            }
            '?' => {
                if name_index >= name.len() {
                    return false;
                }
                name_index += 1;
                pattern_index += 1;
            }
            '[' => {
                if name_index >= name.len() {
                    return false;
                }
                let character = name[name_index];
                let mut cursor = pattern_index + 1;
                let mut negate = false;
                if cursor < pattern.len() && (pattern[cursor] == '!' || pattern[cursor] == '^') {
                    negate = true;
                    cursor += 1;
                }
                let mut matched = false;
                let mut first = true;
                while cursor < pattern.len() && (pattern[cursor] != ']' || first) {
                    first = false;
                    if cursor + 2 < pattern.len()
                        && pattern[cursor + 1] == '-'
                        && pattern[cursor + 2] != ']'
                    {
                        if character >= pattern[cursor] && character <= pattern[cursor + 2] {
                            matched = true;
                        }
                        cursor += 3;
                    } else {
                        if character == pattern[cursor] {
                            matched = true;
                        }
                        cursor += 1;
                    }
                }
                if cursor >= pattern.len() {
                    // 未闭合的 `[`：按字面处理。
                    if character == '[' {
                        name_index += 1;
                        pattern_index += 1;
                        continue;
                    }
                    return false;
                }
                if matched != negate {
                    name_index += 1;
                    pattern_index = cursor + 1;
                } else {
                    return false;
                }
            }
            '\\' => {
                if pattern_index + 1 < pattern.len() {
                    if name_index >= name.len() || name[name_index] != pattern[pattern_index + 1] {
                        return false;
                    }
                    name_index += 1;
                    pattern_index += 2;
                } else {
                    if name_index >= name.len() || name[name_index] != '\\' {
                        return false;
                    }
                    name_index += 1;
                    pattern_index += 1;
                }
            }
            literal => {
                if name_index >= name.len() || name[name_index] != literal {
                    return false;
                }
                name_index += 1;
                pattern_index += 1;
            }
        }
    }
    name_index == name.len()
}

/// `--record` 证据报告的全部字段（构造后交 `render_record` 渲染，避免过长参数列表）。
pub(crate) struct RecordReport<'a> {
    pub(crate) date: &'a str,
    pub(crate) mode: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) items: u64,
    pub(crate) skipped_active: u64,
    pub(crate) bytes_total: u64,
    pub(crate) bytes_freed: u64,
    pub(crate) failures: &'a [FailureEntry],
    pub(crate) blocked: &'a [BlockedEntry],
}

/// 证据 JSON：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形（2 空格缩进、字段顺序固定）。
pub(crate) fn render_record(report: &RecordReport<'_>) -> String {
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!(
        "  \"date\": \"{}\",\n",
        crate::json::escape(report.date)
    ));
    text.push_str(&format!(
        "  \"mode\": \"{}\",\n",
        crate::json::escape(report.mode)
    ));
    text.push_str(&format!(
        "  \"scope\": \"{}\",\n",
        crate::json::escape(report.scope)
    ));
    text.push_str(&format!("  \"items\": {},\n", report.items));
    text.push_str(&format!(
        "  \"skipped_active\": {},\n",
        report.skipped_active
    ));
    text.push_str(&format!("  \"bytes_total\": {},\n", report.bytes_total));
    text.push_str(&format!("  \"bytes_freed\": {},\n", report.bytes_freed));
    text.push_str("  \"failures\": ");
    render_failures(&mut text, report.failures);
    text.push_str(",\n");
    text.push_str("  \"blocked\": ");
    render_blocked(&mut text, report.blocked);
    text.push_str("\n}\n");
    text
}

/// 渲染 failures 数组（空为 `[]`，非空为多行对象、末项无逗号）。
fn render_failures(text: &mut String, entries: &[FailureEntry]) {
    if entries.is_empty() {
        text.push_str("[]");
        return;
    }
    text.push_str("[\n");
    for (index, (path, error, bytes)) in entries.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!(
            "      \"path\": \"{}\",\n",
            crate::json::escape(path)
        ));
        text.push_str(&format!(
            "      \"error\": \"{}\",\n",
            crate::json::escape(error)
        ));
        text.push_str(&format!("      \"bytes\": {bytes}\n"));
        text.push_str("    }");
        push_array_separator(text, index, entries.len());
    }
    text.push_str("  ]");
}

/// 渲染 blocked 数组（较 failures 多一个 reason 字段）。
fn render_blocked(text: &mut String, entries: &[BlockedEntry]) {
    if entries.is_empty() {
        text.push_str("[]");
        return;
    }
    text.push_str("[\n");
    for (index, (path, error, bytes, reason)) in entries.iter().enumerate() {
        text.push_str("    {\n");
        text.push_str(&format!(
            "      \"path\": \"{}\",\n",
            crate::json::escape(path)
        ));
        text.push_str(&format!(
            "      \"error\": \"{}\",\n",
            crate::json::escape(error)
        ));
        text.push_str(&format!("      \"bytes\": {bytes},\n"));
        text.push_str(&format!(
            "      \"reason\": \"{}\"\n",
            crate::json::escape(reason)
        ));
        text.push_str("    }");
        push_array_separator(text, index, entries.len());
    }
    text.push_str("  ]");
}

/// 数组元素分隔：末项后换行、其余项后逗号换行（与 Python indent=2 同形）。
fn push_array_separator(text: &mut String, index: usize, len: usize) {
    if index + 1 == len {
        text.push('\n');
    } else {
        text.push_str(",\n");
    }
}

/// 生成 UTC 时间串（`%Y-%m-%dT%H:%M:%S`），不引入日期库。
///
/// 说明：Python 版用本地时间（`datetime.now()`），本 Rust 版以 UTC 呈现同一格式。时间戳
/// 属运行期证据、随运行变化，二者仅差时区偏移；字段结构与文件名格式与 Python 一致。
fn format_iso_naive(now: &SystemTime) -> String {
    let seconds = epoch_seconds(now);
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        remainder / 3_600,
        (remainder % 3_600) / 60,
        remainder % 60
    )
}

/// 证据报告文件名：时间戳 + scope + 进程号，避免同秒多 scope 并发时互相覆盖
/// （2026-12-30 审计遗留：download 与 script 同秒启动导致前者记录丢失）。
fn record_filename(stamp: &str, scope: &str) -> String {
    format!("clean-run-{stamp}-{scope}-{}.json", std::process::id())
}

/// 证据文件名时间戳（`%Y%m%d-%H%M%S`），与 Python `strftime` 同形。
fn format_stamp(now: &SystemTime) -> String {
    let seconds = epoch_seconds(now);
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        remainder / 3_600,
        (remainder % 3_600) / 60,
        remainder % 60
    )
}

/// 取 Unix 秒（早于 epoch 取 0）。
fn epoch_seconds(now: &SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// 由“1970-01-01 起的天数”反推公历年月日（Hinnant 的 civil-from-days 算法）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

/// `--json` 输出入参（结构封装，避免过长参数列表）。
pub(crate) struct CleanJsonReport<'a> {
    pub(crate) mode: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) items: &'a [Item],
    pub(crate) skipped_active: u64,
    pub(crate) skipped_protected: u64,
    pub(crate) failures: &'a [FailureEntry],
    pub(crate) blocked: &'a [BlockedEntry],
    pub(crate) bytes_total: u64,
    pub(crate) bytes_freed: u64,
}

/// `--json` 输出：清理结果结构化摘要（schema_version=1，字段固定）。
pub(crate) fn render_clean_json(report: &CleanJsonReport<'_>) -> String {
    let mode = report.mode;
    let scope = report.scope;
    let items = report.items;
    let skipped_active = report.skipped_active;
    let skipped_protected = report.skipped_protected;
    let failures = report.failures;
    let blocked = report.blocked;
    let bytes_total = report.bytes_total;
    let bytes_freed = report.bytes_freed;
    let mut by_scope: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for item in items {
        let entry = by_scope.entry(item.scope).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += item.bytes;
    }
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!("  \"mode\": \"{}\",\n", crate::json::escape(mode)));
    text.push_str(&format!(
        "  \"scope\": \"{}\",\n",
        crate::json::escape(scope)
    ));
    text.push_str(&format!("  \"items\": {},\n", items.len()));
    text.push_str(&format!("  \"skipped_active\": {skipped_active},\n"));
    text.push_str(&format!("  \"protected_skipped\": {skipped_protected},\n"));
    text.push_str(&format!("  \"bytes_total\": {bytes_total},\n"));
    text.push_str(&format!("  \"bytes_freed\": {bytes_freed},\n"));
    text.push_str("  \"by_scope\": [");
    if !by_scope.is_empty() {
        text.push('\n');
        let total_groups = by_scope.len();
        for (index, (name, (count, bytes))) in by_scope.iter().enumerate() {
            text.push_str(&format!(
                "    {{\"scope\": \"{}\", \"items\": {count}, \"bytes\": {bytes}}}",
                crate::json::escape(name)
            ));
            if index + 1 == total_groups {
                text.push('\n');
            } else {
                text.push_str(",\n");
            }
        }
        text.push_str("  ");
    }
    text.push_str("],\n");
    text.push_str("  \"failures\": ");
    render_failures(&mut text, failures);
    text.push_str(",\n");
    text.push_str("  \"blocked\": ");
    render_blocked(&mut text, blocked);
    text.push_str("\n}\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_python_fnmatch_cases() {
        assert!(glob_match("x.tmp", "*.tmp"));
        assert!(glob_match("notes.txt~", "*~"));
        assert!(!glob_match("keep.txt", "*.tmp"));
        assert!(glob_match("t033_close_docs.py", "t[0-9]*.py"));
        assert!(glob_match("probe_helper.py", "*probe*.py"));
        assert!(!glob_match("tabc_close.py", "t[0-9]*.py"));
        assert!(glob_match("tool.tar.gz", "*.tar.gz"));
        assert!(glob_match("data.7z", "*.7z"));
        assert!(glob_match("anything", "*"));
        assert!(glob_match("a.b", "*.?"));
    }

    #[test]
    fn parse_args_accepts_new_options_with_defaults() {
        let default = parse_args(&[]).expect("默认");
        assert_eq!(default.scope, "all");
        assert!(!default.json && !default.ignore_active);
        assert!(default.cache_dir.is_none() && default.policy_file.is_none());
        assert!(default.max_age_days.is_none());

        let parsed = parse_args(&[
            "--scope=toolchain".to_string(),
            "--json".to_string(),
            "--ignore-active".to_string(),
            "--cache-dir".to_string(),
            "local/alt".to_string(),
            "--policy-file=/tmp/rules.txt".to_string(),
            "--max-age-days".to_string(),
            "7".to_string(),
        ])
        .expect("解析");
        assert_eq!(parsed.scope, "toolchain");
        assert!(parsed.json && parsed.ignore_active);
        assert_eq!(parsed.cache_dir.as_deref(), Some("local/alt"));
        assert_eq!(parsed.policy_file.as_deref(), Some("/tmp/rules.txt"));
        assert_eq!(parsed.max_age_days, Some(7));
    }

    #[test]
    fn parse_args_rejects_bad_max_age_days() {
        let error =
            parse_args(&["--max-age-days".to_string(), "-1".to_string()]).expect_err("负数应拒绝");
        assert!(error.contains("--max-age-days"));
    }

    #[test]
    fn parse_policy_reads_rules_and_rejects_unknown() {
        let parsed = parse_policy(
            "  # 注释\nkeep *.secret\n\ndelete-local old-*.txt\ndelete-download dump-*\ntemp-prefix wlx-\n",
        )
        .expect("解析");
        assert_eq!(parsed.keep, vec!["*.secret".to_string()]);
        assert_eq!(parsed.delete_local, vec!["old-*.txt".to_string()]);
        assert_eq!(parsed.delete_download, vec!["dump-*".to_string()]);
        assert_eq!(parsed.temp_prefixes, vec!["wlx-".to_string()]);
        assert!(parse_policy("unknown-rule x").is_err());
        assert!(parse_policy("keep").is_err());
    }

    #[test]
    fn scan_temp_matches_legacy_and_prefixed_workspace_auth() {
        // A31-19：旧版临时授权目录 workspace-auth 由兼容前缀回收；新版 whcode-workspace-auth
        // 由 whcode- 前缀回收；无关目录不得进入清理集。
        let root = whcode_dev::testing::temp_dir_path("whcode-temp-scan").expect("创建临时目录");
        std::fs::create_dir_all(root.join("workspace-auth")).expect("建旧版目录");
        std::fs::create_dir_all(root.join("whcode-workspace-auth")).expect("建新版目录");
        std::fs::create_dir_all(root.join("unrelated-dir")).expect("建无关目录");
        let prefixes: Vec<String> = TEMP_PREFIXES.iter().map(|s| (*s).to_string()).collect();
        let items = scan_temp_in(&root, SystemTime::now(), 0, &prefixes);
        let names: Vec<String> = items
            .iter()
            .map(|item| {
                Path::new(&item.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect();
        assert!(
            names.iter().any(|name| name == "workspace-auth"),
            "旧版临时授权目录必须被 temp scope 识别：{names:?}"
        );
        assert!(
            names.iter().any(|name| name == "whcode-workspace-auth"),
            "新版临时授权目录由 whcode- 前缀识别：{names:?}"
        );
        assert!(
            !names.iter().any(|name| name == "unrelated-dir"),
            "无关目录不得被清理：{names:?}"
        );
    }

    #[test]
    fn scan_toolchain_protects_current_version() {
        let dir =
            whcode_dev::testing::temp_dir_path("whcode-toolchain-scan").expect("创建临时目录");
        std::fs::create_dir_all(dir.join("llvm-mingw-20261215-ucrt-x86_64")).expect("建目录");
        std::fs::create_dir_all(dir.join("llvm-mingw-20261104-ucrt-x86_64")).expect("建目录");
        std::fs::write(dir.join("llvm-mingw-20261104-ucrt-x86_64.zip"), b"zip").expect("写");
        let (items, skipped) =
            scan_toolchain_dirs(std::slice::from_ref(&dir), SystemTime::now(), 0, &[]);
        assert_eq!(skipped, 0);
        let names: Vec<String> = items
            .iter()
            .map(|item| {
                Path::new(&item.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect();
        assert!(
            names
                .iter()
                .all(|name| !name.contains(whcode_dev::build_info::LLVM_MINGW_VERSION)),
            "当前锁定版本不得进入删除集：{names:?}"
        );
        assert!(names.contains(&"llvm-mingw-20261104-ucrt-x86_64".to_string()));
        assert!(names.contains(&"llvm-mingw-20261104-ucrt-x86_64.zip".to_string()));
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_target_protects_running_exe_and_keeps_other_children() {
        let root = whcode_dev::testing::temp_dir_path("whcode-target-scan").expect("创建临时目录");
        let debug = root.join("target").join("debug");
        std::fs::create_dir_all(debug.join("deps")).expect("建目录");
        std::fs::create_dir_all(root.join("target").join("release")).expect("建目录");
        let exe = debug.join("whcode-xtask.exe");
        std::fs::write(&exe, b"exe-bytes").expect("写");
        std::fs::write(debug.join("deps").join("lib.rlib"), vec![b'x'; 10]).expect("写");
        std::fs::write(
            root.join("target").join("release").join("bin"),
            vec![b'y'; 5],
        )
        .expect("写");
        let (items, protected) = scan_target_with_protected(&root, Some(exe.as_path()));
        assert_eq!(protected, 1, "运行中可执行文件应计入受保护跳过");
        assert!(
            items
                .iter()
                .all(|item| !item.path.contains("whcode-xtask.exe")),
            "受保护可执行文件不得进入删除集：{:?}",
            items.iter().map(|i| &i.path).collect::<Vec<_>>()
        );
        assert!(items.iter().any(|item| item.path.contains("deps")));
        assert!(items.iter().any(|item| item.path.contains("release")));
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn policy_keep_protects_download_scope_even_when_delete_matches() {
        let root = whcode_dev::testing::temp_dir_path("whcode-policy-keep").expect("创建临时目录");
        std::fs::create_dir_all(root.join("local")).expect("建目录");
        let sample = root.join("local").join("oldsample.txt");
        std::fs::write(&sample, b"x").expect("写文件");
        let policy = root.join("rules.txt");
        std::fs::write(
            &policy,
            "delete-download oldsample.txt\nkeep oldsample.txt\n",
        )
        .expect("写策略");
        let args = vec![
            "--scope".to_string(),
            "download".to_string(),
            "--max-age-days".to_string(),
            "0".to_string(),
            "--apply".to_string(),
            "--json".to_string(),
            "--policy-file".to_string(),
            policy.display().to_string(),
        ];
        let code = gate_clean(&root, &args).expect("gate_clean");
        assert_eq!(code, 0);
        assert!(
            sample.exists(),
            "policy keep 必须优先于 policy delete-download"
        );
        let _cleanup = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dedupe_items_keeps_first_scope_for_same_path() {
        let mut items = vec![
            Item {
                scope: "stray",
                path: "E:\\WHCode\\local\\ci-watch-x.log".to_string(),
                bytes: 10,
            },
            Item {
                scope: "script",
                path: "E:\\WHCode\\local\\ci-watch-x.log".to_string(),
                bytes: 10,
            },
            Item {
                scope: "download",
                path: "E:\\WHCode\\local\\ci-watch-x.log".to_string(),
                bytes: 10,
            },
            Item {
                scope: "download",
                path: "E:\\WHCode\\local\\build-release-1".to_string(),
                bytes: 20,
            },
        ];
        dedupe_items(&mut items);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].scope, "stray");
        assert_eq!(items[1].path, "E:\\WHCode\\local\\build-release-1");
    }

    #[test]
    fn render_clean_json_has_expected_fields() {
        let items = vec![Item {
            scope: "temp",
            path: "C:\\Temp\\whcode-x".to_string(),
            bytes: 12,
        }];
        let json = render_clean_json(&CleanJsonReport {
            mode: "DRY-RUN",
            scope: "temp",
            items: &items,
            skipped_active: 1,
            skipped_protected: 2,
            failures: &[],
            blocked: &[],
            bytes_total: 12,
            bytes_freed: 12,
        });
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"mode\": \"DRY-RUN\""));
        assert!(json.contains("\"skipped_active\": 1"));
        assert!(json.contains("\"protected_skipped\": 2"));
        assert!(json.contains("\"scope\": \"temp\", \"items\": 1, \"bytes\": 12"));
        assert!(json.contains("\"failures\": []"));
        assert!(json.contains("\"blocked\": []"));
    }

    #[test]
    fn record_filename_separates_scopes_in_the_same_second() {
        let temp = record_filename("20261230-113630", "temp");
        let download = record_filename("20261230-113630", "download");
        assert_ne!(temp, download, "同秒不同 scope 不得覆盖彼此证据");
        assert!(temp.starts_with("clean-run-20261230-113630-temp-"));
        assert!(temp.ends_with(".json"));
        assert!(temp.contains(&std::process::id().to_string()));
    }
}
