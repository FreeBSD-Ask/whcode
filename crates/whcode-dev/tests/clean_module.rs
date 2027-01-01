//! `clean` 迁移模块的独立测试夹具（G5-02／T457／FR-828／ADR-107）。
//!
//! 本夹具以 `#[path]` 直接包含三个模块（json／paths／clean），使 `clean` 在
//! 尚未注册进 `xtask.rs` 之前也能被单独编译与测试。全部测试只在系统临时目录构造
//! 假 root 上运行，绝不触碰真实仓库；`gate_clean` 的真实执行（含真实 `cargo build`、
//! `tasklist` 进程保护）不在测试里跑，这里覆盖常量、通配匹配、参数解析、各 scope
//! 扫描过滤、白名单优先、活跃保护、dry-run 不动文件、`apply_items` 精确删除、释放量
//! 计算与参数错误退出码 2。

#![allow(
    dead_code,
    reason = "模块先于 xtask.rs 注册独立编译，夹具只覆盖其中一部分函数，未用项属预期"
)]

#[path = "../src/bin/xtask/clean.rs"]
mod clean;
#[path = "../src/bin/xtask/json.rs"]
mod json;
#[path = "../src/bin/xtask/paths.rs"]
mod paths;

use std::path::PathBuf;
use std::sync::OnceLock;

/// 每个测试独占的临时目录（放在系统临时目录，不触碰仓库树）。
fn temp_dir(_tag: &str) -> PathBuf {
    static COUNTER: OnceLock<std::sync::atomic::AtomicUsize> = OnceLock::new();
    let _id = COUNTER
        .get_or_init(|| std::sync::atomic::AtomicUsize::new(0))
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = whcode_dev::testing::temp_dir_path("whcode-clean").expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

/// 把文件的 mtime 固定到 2000-01-01（远超 30 分钟活跃窗口），使活跃保护不拦截。
/// 依赖 Git Bash 的 `touch`（本仓测试已在 bash 下运行，PATH 含 coreutils）；缺失即失败。
fn age_file(path: &std::path::Path) {
    let status = std::process::Command::new("touch")
        .arg("-t")
        .arg("200001010000")
        .arg(path)
        .status();
    assert!(
        status.map(|s| s.success()).unwrap_or(false),
        "touch 失败（缺 coreutils）：{}",
        path.display()
    );
}

/// 写文件并老化，返回路径。
fn aged_file(dir: &std::path::Path, name: &str, bytes: usize) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, vec![b'x'; bytes]).expect("写文件");
    age_file(&path);
    path
}

#[test]
fn parse_args_defaults_and_flags() {
    let default = clean::parse_args(&[]).expect("默认");
    assert_eq!(default.scope, "all");
    assert!(!default.apply && !default.record && !default.verbose);

    let parsed = clean::parse_args(&[
        "--scope".to_string(),
        "stray".to_string(),
        "--apply".to_string(),
        "--record".to_string(),
        "--verbose".to_string(),
    ])
    .expect("解析");
    assert_eq!(parsed.scope, "stray");
    assert!(parsed.apply && parsed.record && parsed.verbose);

    // --scope=value 与别名 local。
    assert_eq!(
        clean::parse_args(&["--scope=local".to_string()])
            .unwrap()
            .scope,
        "local"
    );
}

#[test]
fn parse_args_rejects_bad_input() {
    // 未知 scope。
    assert!(clean::parse_args(&["--scope".to_string(), "bogus".to_string()]).is_err());
    // 未知参数。
    assert!(clean::parse_args(&["--nope".to_string()]).is_err());
    // 缺取值。
    assert!(clean::parse_args(&["--scope".to_string()]).is_err());
}

#[test]
fn arg_error_exit_code_is_two() {
    let root = temp_dir("exit2");
    let code =
        clean::gate_clean(&root, &["--scope".to_string(), "bogus".to_string()]).expect("退出码");
    assert_eq!(code, 2);
}

#[test]
fn dry_run_does_not_touch_files() {
    let root = temp_dir("dryrun");
    let junk = aged_file(&root, "x.tmp", 100);
    let keep = aged_file(&root, "keep.txt", 10);
    let code =
        clean::gate_clean(&root, &["--scope".to_string(), "stray".to_string()]).expect("dry-run");
    assert_eq!(code, 0);
    assert!(junk.exists(), "dry-run 不应删除");
    assert!(keep.exists());
}

#[test]
fn apply_stray_deletes_only_constructed_junk() {
    let root = temp_dir("apply-stray");
    let tmp = aged_file(&root, "a.tmp", 100);
    let log = aged_file(&root, "b.log", 200);
    std::fs::create_dir_all(root.join("sub")).expect("子目录");
    let nested = aged_file(&root.join("sub"), "c.bak", 30);
    let keep = aged_file(&root, "keep.txt", 50);
    let duck = aged_file(&root, "whcode.duckdb", 10);
    let duck_wal = aged_file(&root, "whcode.duckdb.wal", 5);

    let code = clean::gate_clean(
        &root,
        &[
            "--scope".to_string(),
            "stray".to_string(),
            "--apply".to_string(),
        ],
    )
    .expect("apply");
    assert_eq!(code, 0);
    for gone in [&tmp, &log, &nested, &duck, &duck_wal] {
        assert!(!gone.exists(), "应删除：{}", gone.display());
    }
    assert!(keep.exists(), "非垃圾文件应保留");
}

#[test]
fn script_keep_always_wins_over_delete_pattern() {
    let root = temp_dir("script-keep");
    let local = root.join("local");
    std::fs::create_dir_all(&local).expect("local");
    // query_yike_quotes.py 同时命中 query_*.py 删除模式与 SCRIPT_KEEP_ALWAYS：保留优先。
    let keep = aged_file(&local, "query_yike_quotes.py", 10);
    let fix = aged_file(&local, "fix_thing.py", 10);
    let plain = aged_file(&local, "notes.txt", 10);

    let code = clean::gate_clean(
        &root,
        &[
            "--scope".to_string(),
            "script".to_string(),
            "--apply".to_string(),
        ],
    )
    .expect("apply");
    assert_eq!(code, 0);
    assert!(keep.exists(), "白名单文件应保留");
    assert!(!fix.exists(), "命中删除模式应删除");
    assert!(plain.exists(), "非删除模式文件应保留");
}

#[test]
fn active_window_protects_fresh_objects() {
    let root = temp_dir("active");
    // script scope 有活跃保护：local/ 下匹配删除模式的新建文件 mtime 为“现在”，
    // 扫描即跳过，--apply 也不删除。
    let local = root.join("local");
    std::fs::create_dir_all(&local).expect("local");
    let fresh = local.join("fix_fresh.py");
    std::fs::write(&fresh, b"data").expect("写");
    let code = clean::gate_clean(
        &root,
        &[
            "--scope".to_string(),
            "script".to_string(),
            "--apply".to_string(),
        ],
    )
    .expect("apply");
    assert_eq!(code, 0);
    assert!(fresh.exists(), "活跃保护期内不应删除");
}

#[test]
fn dir_size_and_release_bytes() {
    let root = temp_dir("size");
    let target = root.join("target");
    std::fs::create_dir_all(target.join("debug")).expect("目录");
    std::fs::write(target.join("debug/a"), vec![b'x'; 1000]).expect("写");
    std::fs::write(target.join("debug/b"), vec![b'y'; 24]).expect("写");
    // dir_size 递归求和 = 1024。
    assert_eq!(clean::dir_size(&target), 1024);
    // scan_target_with_protected 释放量（release 量计算）一致；无受保护可执行文件时为 0。
    let (items, protected) = clean::scan_target_with_protected(&root, None);
    assert_eq!(protected, 0);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].bytes, 1024);
    assert_eq!(items[0].scope, "target");
}

#[test]
fn scan_named_dir_download_keep_priority() {
    let root = temp_dir("download");
    let local = root.join("local");
    std::fs::create_dir_all(&local).expect("local");
    // sensenova.env 命中 *.zip？ 否；但显式在 DOWNLOAD_KEEP_ALWAYS：应保留。
    let env = aged_file(&local, "sensenova.env", 10);
    let zip = aged_file(&local, "cache.zip", 10);
    let src = aged_file(&local, "dsh-src", 10);
    let release = aged_file(&local, "release-2026.zip", 10);

    let code = clean::gate_clean(
        &root,
        &[
            "--scope".to_string(),
            "download".to_string(),
            "--apply".to_string(),
        ],
    )
    .expect("apply");
    assert_eq!(code, 0);
    assert!(env.exists(), "DOWNLOAD_KEEP_ALWAYS 应保留");
    assert!(src.exists(), "DOWNLOAD_KEEP_ALWAYS 应保留");
    assert!(!zip.exists(), "*.zip 删除模式应删除");
    assert!(!release.exists(), "release-* 删除模式应删除");
}

#[test]
fn scope_filter_isolation() {
    // scope=stray 不应触碰 local/ 下的 script 对象。
    let root = temp_dir("isolation");
    let local = root.join("local");
    std::fs::create_dir_all(&local).expect("local");
    let script_file = aged_file(&local, "fix_iso.py", 10);
    let stray_file = aged_file(&root, "iso.tmp", 10);

    let code = clean::gate_clean(
        &root,
        &[
            "--scope".to_string(),
            "stray".to_string(),
            "--apply".to_string(),
        ],
    )
    .expect("apply");
    assert_eq!(code, 0);
    assert!(!stray_file.exists(), "stray 应删除");
    assert!(script_file.exists(), "stray scope 不应触碰 local/");
}

#[test]
fn render_record_matches_python_shape() {
    let failures = vec![("D:\\repo\\x.tmp".to_string(), "占用".to_string(), 0_u64)];
    let blocked = vec![(
        "D:\\repo\\empty".to_string(),
        "拒绝".to_string(),
        0_u64,
        "0 字节对象被权限或占用拒绝，登记阻塞".to_string(),
    )];
    let items_len = 3_u64;
    let report = clean::RecordReport {
        date: "2026-12-05T11:11:00",
        mode: "APPLY",
        scope: "stray",
        items: items_len,
        skipped_active: 1,
        bytes_total: 4096,
        bytes_freed: 4096,
        failures: &failures,
        blocked: &blocked,
    };
    let text = clean::render_record(&report);
    assert!(
        text.starts_with("{\n  \"schema_version\": 1,\n  \"date\": \"2026-12-05T11:11:00\",\n")
    );
    assert!(text.contains("  \"mode\": \"APPLY\",\n  \"scope\": \"stray\",\n"));
    assert!(text.contains("  \"items\": 3,\n  \"skipped_active\": 1,\n"));
    assert!(text.contains("  \"bytes_total\": 4096,\n  \"bytes_freed\": 4096,\n"));
    // failures 非空、含 path/error/bytes。
    assert!(text.contains("\"failures\": [\n    {\n      \"path\": \"D:\\\\repo\\\\x.tmp\",\n      \"error\": \"\u{5360}\u{7528}\",\n      \"bytes\": 0\n    }\n  ],"));
    // blocked 含 reason。
    assert!(text.contains("\"reason\": \"0 \u{5b57}\u{8282}\u{5bf9}\u{8c61}\u{88ab}\u{6743}\u{9650}\u{6216}\u{5360}\u{7528}\u{62d2}\u{7edd}\u{ff0c}\u{767b}\u{8bb0}\u{963b}\u{585e}\""));
    assert!(text.ends_with("\n}\n"));
    // 空数组形态。
    let empty = clean::render_record(&clean::RecordReport {
        date: "2026-12-05T11:11:00",
        mode: "DRY-RUN",
        scope: "all",
        items: 0,
        skipped_active: 0,
        bytes_total: 0,
        bytes_freed: 0,
        failures: &[],
        blocked: &[],
    });
    assert!(
        empty.contains("\"failures\": [],\n    \"blocked\": []")
            || empty.contains("\"failures\": [],")
    );
    assert!(empty.ends_with("\n}\n"));
}
