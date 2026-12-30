//! `cache` 子命令：构建缓存与产物体积报告及清理（FR-829／FR-853／ADR-109／ADR-147）。
//!
//! - `report [--json]`：只读汇总 `target/`、调试／发布、运行程序文件、增量缓存、
//!   工具链缓存目录与 DuckDB 载荷缓存体积，供“可归因缓存治理”留证。
//! - `prune [--apply]`：默认 dry-run；`--apply` 且本工具不在 `target/` 内时调用固定的
//!   `cargo clean`；本工具位于 `target/` 内运行（`cargo run` 常见情形）时不拒绝，改走
//!   `clean --scope target` 的子项级清理引擎并保留运行中的可执行文件（不复制自身、
//!   不启动动态路径进程，ADR-109 §4 约束保持不变）。

use std::io::Write;
use std::path::Path;
use std::process::Command;

fn dir_size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries.flatten().map(|entry| dir_size(&entry.path())).sum()
}

fn human(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else if value >= MIB {
        format!("{:.2} MiB", value / MIB)
    } else {
        format!("{bytes} B")
    }
}

/// `report` 汇总数据（纯函数结构，便于 `--json` 输出与测试）。
struct CacheReport {
    target: u64,
    debug: u64,
    release: u64,
    exe: u64,
    incremental: u64,
    duckdb_cache: u64,
    toolchain: Vec<(String, u64)>,
}

fn incremental_size(root: &Path) -> u64 {
    let mut total = 0u64;
    let target = root.join("target");
    let Ok(entries) = std::fs::read_dir(&target) else {
        return 0;
    };
    for entry in entries.flatten() {
        let incremental = entry.path().join("incremental");
        if incremental.is_dir() {
            total += dir_size(&incremental);
        }
    }
    total
}

fn collect_report(root: &Path) -> CacheReport {
    let target = root.join("target");
    let debug = target.join("debug");
    let release = target.join("release");
    let exe = release.join("whcode.exe");
    let exe_size = std::fs::metadata(&exe).map(|meta| meta.len()).unwrap_or(0);
    let toolchain = crate::clean::toolchain_cache_dirs(root, None)
        .iter()
        .map(|path| (crate::clean::display_path_public(path), dir_size(path)))
        .collect();
    CacheReport {
        target: dir_size(&target),
        debug: dir_size(&debug),
        release: dir_size(&release),
        exe: exe_size,
        incremental: incremental_size(root),
        duckdb_cache: dir_size(&root.join("vendor").join("duckdb").join(".cache")),
        toolchain,
    }
}

fn render_report_json(report: &CacheReport) -> String {
    let mut text = String::new();
    text.push_str("{\n");
    text.push_str("  \"schema_version\": 1,\n");
    text.push_str(&format!("  \"target_bytes\": {},\n", report.target));
    text.push_str(&format!("  \"debug_bytes\": {},\n", report.debug));
    text.push_str(&format!("  \"release_bytes\": {},\n", report.release));
    text.push_str(&format!("  \"whcode_exe_bytes\": {},\n", report.exe));
    text.push_str(&format!(
        "  \"incremental_bytes\": {},\n",
        report.incremental
    ));
    text.push_str(&format!(
        "  \"duckdb_cache_bytes\": {},\n",
        report.duckdb_cache
    ));
    text.push_str("  \"toolchain_dirs\": [");
    if !report.toolchain.is_empty() {
        text.push('\n');
        for (index, (path, bytes)) in report.toolchain.iter().enumerate() {
            text.push_str(&format!(
                "    {{\"path\": \"{}\", \"bytes\": {bytes}}}",
                crate::json::escape(path)
            ));
            if index + 1 == report.toolchain.len() {
                text.push('\n');
            } else {
                text.push_str(",\n");
            }
        }
        text.push_str("  ");
    }
    text.push_str("]\n}\n");
    text
}

fn report(root: &Path, json: bool) {
    let stats = collect_report(root);
    if json {
        let _ = write!(std::io::stdout(), "{}", render_report_json(&stats));
        return;
    }
    println!("target: {}（{} 字节）", human(stats.target), stats.target);
    println!("debug: {}（{} 字节）", human(stats.debug), stats.debug);
    println!(
        "release: {}（{} 字节）",
        human(stats.release),
        stats.release
    );
    println!("whcode.exe: {}（{} 字节）", human(stats.exe), stats.exe);
    println!(
        "incremental: {}（{} 字节）",
        human(stats.incremental),
        stats.incremental
    );
    println!(
        "duckdb-cache: {}（{} 字节）",
        human(stats.duckdb_cache),
        stats.duckdb_cache
    );
    for (path, bytes) in &stats.toolchain {
        println!("toolchain-cache: {path}：{}（{bytes} 字节）", human(*bytes));
    }
}

fn run_clean(root: &Path, before: u64) -> Result<i32, String> {
    let status = Command::new("cargo")
        .arg("clean")
        .current_dir(root)
        .status()
        .map_err(|err| format!("cargo clean 启动失败：{err}"))?;
    if !status.success() {
        return Err(format!("cargo clean 失败：{status}"));
    }
    let after = dir_size(&root.join("target"));
    let freed = before.saturating_sub(after);
    println!("清理后 target：{}（{after} 字节）", human(after));
    println!("释放：{}（{freed} 字节）", human(freed));
    Ok(0)
}

fn current_exe_in_target(root: &Path) -> Result<bool, String> {
    let target = root.join("target");
    let exe = std::env::current_exe().map_err(|err| format!("无法定位当前可执行文件：{err}"))?;
    Ok(exe
        .canonicalize()
        .map(|path| {
            target
                .canonicalize()
                .map(|target| path.starts_with(target))
                .unwrap_or(false)
        })
        .unwrap_or(false))
}

/// `cache` 子命令入口：`args[0]` 为动作（`report`／`prune`），其余为选项。
///
/// # Errors
///
/// 未知动作／未知参数返回错误文本（上层按约定退出码 2 报告）；动作内部失败返回错误。
pub fn gate_cache(root: &Path, args: &[String]) -> Result<i32, String> {
    let action = args.first().map(String::as_str).unwrap_or_default();
    let mut apply = false;
    let mut json = false;
    for flag in args.iter().skip(1) {
        match flag.as_str() {
            "--apply" => apply = true,
            "--json" => json = true,
            other => return Err(format!("cache 未知参数：{other}（支持 --apply 与 --json）")),
        }
    }
    match action {
        "report" => {
            report(root, json);
            Ok(0)
        }
        "prune" => {
            let target = root.join("target");
            let before = dir_size(&target);
            println!("清理前 target：{}（{before} 字节）", human(before));
            if !apply {
                println!(
                    "dry-run：未执行清理；确认后加 --apply（不在 target/ 内时调用 cargo clean；在 target/ 内时走子项级清理并保留运行中的可执行文件）"
                );
                return Ok(0);
            }
            if current_exe_in_target(root)? {
                let code = crate::clean::gate_clean(
                    root,
                    &[
                        "--scope".to_string(),
                        "target".to_string(),
                        "--apply".to_string(),
                    ],
                )?;
                let after = dir_size(&target);
                println!("清理后 target：{}（{after} 字节）", human(after));
                println!(
                    "释放：{}（{} 字节）",
                    human(before.saturating_sub(after)),
                    before.saturating_sub(after)
                );
                return Ok(code);
            }
            run_clean(root, before)
        }
        other => {
            eprintln!("cache 子命令只接受 report／prune，收到：{other}");
            Ok(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let id = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("whcode-cache-{tag}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("目录");
        dir
    }

    #[test]
    fn human_formats_mib_and_gib() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(2 * 1024 * 1024), "2.00 MiB");
        assert_eq!(human(3 * 1024 * 1024 * 1024), "3.00 GiB");
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let root = temp_root("size");
        std::fs::create_dir_all(root.join("a/b")).expect("目录");
        std::fs::write(root.join("a/x"), b"1234").expect("写");
        std::fs::write(root.join("a/b/y"), b"567").expect("写");
        assert_eq!(dir_size(&root), 7);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn report_json_has_expected_fields() {
        let root = temp_root("report");
        std::fs::create_dir_all(root.join("target/debug/incremental")).expect("目录");
        std::fs::write(root.join("target/debug/incremental/blob"), vec![b'x'; 32]).expect("写");
        std::fs::create_dir_all(root.join("vendor/duckdb/.cache")).expect("目录");
        std::fs::write(root.join("vendor/duckdb/.cache/a.tar.gz"), vec![b'y'; 16]).expect("写");
        let stats = collect_report(&root);
        assert_eq!(stats.incremental, 32);
        assert_eq!(stats.duckdb_cache, 16);
        let json = render_report_json(&stats);
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"incremental_bytes\": 32"));
        assert!(json.contains("\"duckdb_cache_bytes\": 16"));
        assert!(json.contains("\"toolchain_dirs\": ["));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unknown_flags_are_rejected() {
        let root = temp_root("flags");
        assert!(gate_cache(&root, &["report".to_string(), "--bogus".to_string()]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
