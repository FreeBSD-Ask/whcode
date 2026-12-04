//! `clean` 子命令：临时文件、中间产物与垃圾文件清理（T158／FR-828／ADR-107）。
//!
//! 本模块是 `.github/scripts/clean.py` 的 Rust 迁移，逐项对齐其常量、各 scope 的
//! 扫描／删除逻辑、git 跟踪豁免、Windows junction／reparse 判定、活跃构建进程保护、
//! 最近 30 分钟活跃临时目录保护、释放量统计与 `--record` 证据落盘。参数、文案与
//! 退出码（0 成功含 dry-run、1 有删除失败、2 参数错误）与 Python 版保持一致。
//!
//! 理论依据（与 Python 版同）：构建可再现性、源码—产物分离、白名单优于黑名单、
//! 不可逆操作门禁（默认 dry-run）、证据留痕。安全 API 判定链接（`FileTypeExt`＋
//! `MetadataExt::file_attributes`），全程 `unsafe_code = "forbid"` 合规。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 系统 TEMP 下本项目的测试残留前缀（与 crates/tests 里的临时目录命名对应）。
const TEMP_PREFIXES: &[&str] = &["whcode-", "wt-probe-"];

/// 系统 TEMP 下匹配前缀但不得清理的长期对象（与 `local/` 的 SCRIPT_KEEP_ALWAYS 同口径）。
/// `whcode-toolcache` 是 llvm-mingw 工具链：删除即无法重建，后续所有 cargo 均会失去链接器。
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

/// target 清理前检查的构建进程名（存在即拒绝执行，避免炸掉活跃构建）。
const BUILD_PROCESS_NAMES: &[&str] = &["cargo.exe", "rustc.exe", "rustdoc.exe", "cargo-clippy.exe"];

/// `--scope` 合法取值（含 Python 版接受的别名 `local`，等价于 `script`）。
const VALID_SCOPES: &[&str] = &[
    "target", "temp", "stray", "script", "local", "cache", "download", "all",
];

/// 解析后的 CLI 参数。
pub struct CleanArgs {
    pub scope: String,
    pub apply: bool,
    pub record: bool,
    pub verbose: bool,
}

/// 一个清理对象（与 Python 版 items 列表的元素对应；`regenerate` 文案不影响可观测输出，故省略）。
pub struct Item {
    pub scope: &'static str,
    pub path: String,
    pub bytes: u64,
}

/// 删除失败条目（路径、错误文案、字节）。
type FailureEntry = (String, String, u64);

/// 阻塞条目（路径、错误文案、字节、阻塞原因）。
type BlockedEntry = (String, String, u64, String);

/// `whcode-xtask clean` 入口。参数与 Python `clean.py` 一致；返回退出码（0／1／2）。
///
/// # Errors
///
/// 仅当参数解析后的子过程本身失败（如证据落盘写失败）返回错误文本；参数错误以退出码 2 表达。
pub fn gate_clean(root: &Path, args: &[String]) -> Result<i32, String> {
    let cfg = match parse_args(args) {
        Ok(cfg) => cfg,
        Err(message) => {
            eprintln!("clean.py: error: {message}");
            eprintln!(
                "用法：clean.py --scope <target|temp|stray|script|local|cache|download|all> [--apply] [--record] [--verbose]"
            );
            return Ok(2);
        }
    };

    let now = SystemTime::now();
    let scope = cfg.scope.as_str();
    let mut items: Vec<Item> = Vec::new();
    let mut skipped_active: u64 = 0;

    if scope == "target" || scope == "all" {
        items.extend(scan_target(root));
    }
    if scope == "temp" || scope == "all" {
        items.extend(scan_temp(root, now));
    }
    if scope == "stray" || scope == "all" {
        items.extend(scan_stray(root));
    }
    if scope == "script" || scope == "local" || scope == "all" {
        let (found, skipped) = scan_named_dir(
            root,
            "local",
            "script",
            SCRIPT_DELETE_PATTERNS,
            SCRIPT_KEEP_ALWAYS,
            now,
        );
        items.extend(found);
        skipped_active += skipped;
    }
    if scope == "cache" || scope == "all" {
        let (found, skipped) = scan_cache(root, now);
        items.extend(found);
        skipped_active += skipped;
    }
    if scope == "download" || scope == "all" {
        let (found, skipped) = scan_named_dir(
            root,
            "local",
            "download",
            DOWNLOAD_DELETE_PATTERNS,
            DOWNLOAD_KEEP_ALWAYS,
            now,
        );
        items.extend(found);
        skipped_active += skipped;
    }

    // 不可逆操作门禁：target 清理前复核活跃构建进程，存在即拒绝（退出码 1）。
    if cfg.apply && (scope == "target" || scope == "all") {
        let running = build_processes_running();
        if !running.is_empty() {
            let listed = running
                .iter()
                .map(|name| format!("'{name}'"))
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!("拒绝执行：检测到活跃构建进程 [{listed}]，请等待其结束后重试");
            return Ok(1);
        }
    }

    let total_bytes: u64 = items.iter().map(|item| item.bytes).sum();
    let mode = if cfg.apply { "APPLY" } else { "DRY-RUN" };
    let gib = total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let mut header = format!(
        "[{mode}] scope={scope} 对象 {} 个，合计 {gib:.2} GiB",
        items.len()
    );
    if skipped_active > 0 {
        header.push_str(&format!("（活跃保护跳过 {skipped_active} 个）"));
    }
    println!("{header}");

    // 按固定顺序分组；默认每类只列前 10 大，--verbose 列全部。
    let mut by_scope: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    for item in &items {
        by_scope.entry(item.scope).or_default().push(item);
    }
    for scope_name in ["target", "temp", "stray", "script", "cache", "download"] {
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

    let mut failures: Vec<FailureEntry> = Vec::new();
    let mut blocked: Vec<BlockedEntry> = Vec::new();
    if cfg.apply {
        let (apply_failures, apply_blocked) = apply_items(&items);
        let blocked_count = apply_blocked.len();
        println!(
            "已删除 {}/{} 个对象；失败 {}；阻塞 {}",
            items.len() - apply_failures.len() - blocked_count,
            items.len(),
            apply_failures.len(),
            blocked_count
        );
        for (path, error, _) in &apply_failures {
            println!("  FAIL {path}：{error}");
        }
        for (path, error, _, _) in &apply_blocked {
            println!("  BLOCKED {path}：{error}");
        }
        failures = apply_failures;
        blocked = apply_blocked;
    }

    if cfg.record {
        let stamp = format_stamp(&now);
        let date = format_iso_naive(&now);
        let bytes_freed =
            total_bytes.saturating_sub(failures.iter().map(|entry| entry.2).sum::<u64>());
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
        let out = root
            .join("artifacts")
            .join(format!("clean-run-{stamp}.json"));
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("创建证据目录失败 {}：{err}", parent.display()))?;
        }
        std::fs::write(&out, render_record(&report))
            .map_err(|err| format!("写入证据失败 {}：{err}", out.display()))?;
        println!("证据：{}", out.display());
    }

    Ok(if failures.is_empty() { 0 } else { 1 })
}

/// 解析命令行参数（支持 `--scope value`／`--scope=value` 与三个开关）。
///
/// # Errors
///
/// 未知参数、缺取值或非法 scope 取值时返回错误文本（上层据此以退出码 2 报告）。
pub fn parse_args(args: &[String]) -> Result<CleanArgs, String> {
    let mut scope = String::from("all");
    let mut apply = false;
    let mut record = false;
    let mut verbose = false;
    let mut index = 0;
    while index < args.len() {
        let raw = args[index].as_str();
        let (name, inline) = match raw.split_once('=') {
            Some((part, value)) => (part, Some(value.to_string())),
            None => (raw, None),
        };
        match name {
            "--scope" => {
                let value = match inline {
                    Some(value) => value,
                    None => {
                        index += 1;
                        if index >= args.len() {
                            return Err("--scope 需要一个取值".to_string());
                        }
                        args[index].clone()
                    }
                };
                if !VALID_SCOPES.contains(&value.as_str()) {
                    return Err(format!(
                        "未知的 scope：{value}（可选 target/temp/stray/script/local/cache/download/all）"
                    ));
                }
                scope = value;
            }
            "--apply" => apply = true,
            "--record" => record = true,
            "--verbose" => verbose = true,
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    Ok(CleanArgs {
        scope,
        apply,
        record,
        verbose,
    })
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
pub fn dir_size(path: &Path) -> u64 {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return 0,
    };
    let mut total = 0_u64;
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
            total += dir_size(&entry_path);
        } else if let Ok(meta) = std::fs::metadata(&entry_path) {
            total += meta.len();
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
    if file_type.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        // 安全 API（无 unsafe）：FileTypeExt 判定符号链接，MetadataExt 兜底重解析点（junction）。
        use std::os::windows::fs::{FileTypeExt, MetadataExt};
        if file_type.is_symlink_dir() || file_type.is_symlink_file() {
            return true;
        }
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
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
pub fn scan_target(root: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    for base in worktree_roots(root) {
        let target = base.join("target");
        if !target.is_dir() {
            continue;
        }
        items.push(Item {
            scope: "target",
            path: display_path(&target),
            bytes: dir_size(&target),
        });
    }
    items
}

/// temp scope：系统 TEMP 下匹配前缀的测试残留（跳过长期工具链缓存与活跃对象、不跟随链接）。
fn scan_temp(root: &Path, now: SystemTime) -> Vec<Item> {
    let mut items = Vec::new();
    let _ = root;
    let temp = std::env::temp_dir();
    // 与 Python 同序：先 whcode-*（排序）后 wt-probe-*（排序）。
    for prefix in TEMP_PREFIXES {
        let mut matched: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&temp) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with(prefix) {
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
                continue; // 长期工具链缓存：不可重建，误删会失去构建能力
            }
            let Some(age) = age_seconds(&now, &entry) else {
                continue;
            };
            if age < ACTIVE_WINDOW_SECONDS {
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
fn scan_named_dir(
    root: &Path,
    subdir: &str,
    scope_name: &'static str,
    delete_patterns: &[&str],
    keep_always: &[&str],
    now: SystemTime,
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
        if keep_always.contains(&name.as_ref()) {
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
        if age < ACTIVE_WINDOW_SECONDS {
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

/// cache scope：仓库内 `__pycache__/` 目录与散落的 `*.pyc`（`.gitignore` 已排除，会重建）。
fn scan_cache(root: &Path, now: SystemTime) -> (Vec<Item>, u64) {
    let mut items = Vec::new();
    let mut skipped_active = 0_u64;
    // 与 Python os.walk 同口径：遇到 `__pycache__` 子目录时整目录回收并从下降路径中
    // 剪除（不再枚举其中的 `*.pyc`），避免目录与其内部文件被重复计数。
    walk_cache(root, now, &mut items, &mut skipped_active);
    (items, skipped_active)
}

/// 递归走查 cache 目标：命中 `__pycache__` 目录即整目录回收并剪除；其余 `*.pyc` 文件单独回收。
fn walk_cache(dir: &Path, now: SystemTime, items: &mut Vec<Item>, skipped_active: &mut u64) {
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
        if age < ACTIVE_WINDOW_SECONDS {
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
        // 与 Python os.walk 的 dirs 过滤同口径：不下降版本库元数据／可再生产物根与构建依赖。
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
            if age < ACTIVE_WINDOW_SECONDS {
                *skipped_active += 1;
                continue;
            }
            items.push(Item {
                scope: "cache",
                path: display_path(&subdir),
                bytes: dir_size(&subdir),
            });
            // Python `dirs.remove("__pycache__")`：不下降，故内部 *.pyc 不再单独计数。
            continue;
        }
        walk_cache(&subdir, now, items, skipped_active);
    }
}

/// 列出正在运行的构建进程名（Windows tasklist；其他平台返回空），排序去重。
fn build_processes_running() -> Vec<String> {
    #[cfg(not(windows))]
    {
        Vec::new()
    }
    #[cfg(windows)]
    {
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
        let _ = std::fs::remove_dir_all(path);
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
pub struct RecordReport<'a> {
    pub date: &'a str,
    pub mode: &'a str,
    pub scope: &'a str,
    pub items: u64,
    pub skipped_active: u64,
    pub bytes_total: u64,
    pub bytes_freed: u64,
    pub failures: &'a [FailureEntry],
    pub blocked: &'a [BlockedEntry],
}

/// 证据 JSON：与 Python `json.dumps(ensure_ascii=False, indent=2)` 同形（2 空格缩进、字段顺序固定）。
pub fn render_record(report: &RecordReport<'_>) -> String {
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
}
