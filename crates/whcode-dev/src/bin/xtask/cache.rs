//! `cache` 子命令：构建目录体积报告与清理（FR-829／ADR-109）。
//!
//! `report` 只读；`prune` 默认 dry-run，`--apply` 调用固定的 `cargo clean`。
//! 当本工具自身位于 `target/` 内（`cargo run` 的常见情形）时，Windows 不允许删除正在
//! 运行的可执行文件，因此明确拒绝并提示改用直接 `cargo clean`；不复制、不启动动态路径
//! 进程，避免把可执行文件路径变成命令执行面。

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

fn report(root: &Path) {
    let target = root.join("target");
    let debug = target.join("debug");
    let release = target.join("release");
    let exe = release.join("whcode.exe");
    let total = dir_size(&target);
    let debug_size = dir_size(&debug);
    let release_size = dir_size(&release);
    let exe_size = std::fs::metadata(&exe).map(|meta| meta.len()).unwrap_or(0);
    println!("target: {}（{total} 字节）", human(total));
    println!("debug: {}（{debug_size} 字节）", human(debug_size));
    println!("release: {}（{release_size} 字节）", human(release_size));
    println!("whcode.exe: {}（{exe_size} 字节）", human(exe_size));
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

pub fn gate_cache(root: &Path, action: &str, apply: bool) -> Result<i32, String> {
    match action {
        "report" => {
            report(root);
            Ok(0)
        }
        "prune" => {
            let target = root.join("target");
            let before = dir_size(&target);
            println!("清理前 target：{}（{before} 字节）", human(before));
            if !apply {
                println!("dry-run：未执行清理；确认后加 --apply（调用 cargo clean）");
                return Ok(0);
            }
            let exe =
                std::env::current_exe().map_err(|err| format!("无法定位当前可执行文件：{err}"))?;
            let in_target = exe
                .canonicalize()
                .map(|path| {
                    target
                        .canonicalize()
                        .map(|target| path.starts_with(target))
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            if in_target {
                eprintln!(
                    "cache prune 拒绝执行：xtask 正在 target/ 内运行，cargo clean 无法删除自身；请直接运行 `cargo clean`，或把 xtask 构建到 target/ 外后重试。"
                );
                return Ok(2);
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

    #[test]
    fn human_formats_mib_and_gib() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(2 * 1024 * 1024), "2.00 MiB");
        assert_eq!(human(3 * 1024 * 1024 * 1024), "3.00 GiB");
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let root = std::env::temp_dir().join(format!("whcode-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).expect("目录");
        std::fs::write(root.join("a/x"), b"1234").expect("写");
        std::fs::write(root.join("a/b/y"), b"567").expect("写");
        assert_eq!(dir_size(&root), 7);
        let _ = std::fs::remove_dir_all(&root);
    }
}
