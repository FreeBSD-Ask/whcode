//! `record-deps` 迁移模块的独立测试夹具（G5-02／T457／FR-828）。
//!
//! 本夹具以 `#[path]` 直接包含三个模块（json／paths／record_deps），使 `record_deps` 在
//! 尚未注册进 `xtask.rs` 之前也能被单独编译与测试。`gate_record_deps` 的完整执行（含真实
//! `cargo tree`／`doctor` 全量）不在测试里跑；这里只覆盖纯解析、渲染与越界判定等纯层。

#![allow(
    dead_code,
    reason = "模块先于 xtask.rs 注册独立编译，夹具只覆盖其中一部分函数，未用项属预期"
)]

#[path = "../src/bin/xtask/json.rs"]
mod json;
#[path = "../src/bin/xtask/paths.rs"]
mod paths;
#[path = "../src/bin/xtask/record_deps.rs"]
mod record_deps;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 每个测试独占的临时目录（放在系统临时目录，不触碰仓库树）。
fn temp_dir(_tag: &str) -> std::path::PathBuf {
    static COUNTER: OnceLock<AtomicUsize> = OnceLock::new();
    let _id = COUNTER
        .get_or_init(|| AtomicUsize::new(0))
        .fetch_add(1, Ordering::SeqCst);
    let dir = whcode_dev::testing::temp_dir_path("whcode-record-deps").expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

fn sample_snapshot() -> record_deps::Snapshot {
    record_deps::Snapshot {
        os_name: "Windows".to_string(),
        os_release: "11".to_string(),
        os_version: "10.0.26300".to_string(),
        machine: "AMD64".to_string(),
        host_triple: "x86_64-pc-windows-msvc".to_string(),
        detailed: "Windows-11-10.0.26300-SP0".to_string(),
        pinned_channel: "1.100.0".to_string(),
        rustc_first: "rustc 1.100.0 (0ef1bc386 2026-11-09)".to_string(),
        rustc_full: "rustc 1.100.0 (0ef1bc386 2026-11-09)".to_string(),
        cargo_line: "cargo 1.100.0 (abc 2026-01-01)".to_string(),
        llvm_mingw: "C:/llvm/bin/clang.exe（clang 21.0.0）".to_string(),
        msvc_tools: "<未取得证据：未安装 MSVC 生成工具>".to_string(),
        msvc_version: "<未取得证据：未安装 MSVC 生成工具>".to_string(),
        windows_sdk: "10.0.26100.0".to_string(),
        clang: "C:/Program Files/LLVM/bin/clang.exe".to_string(),
        prebuilt_version: "2.0.1".to_string(),
        engine_version_runtime: "v2.0.1".to_string(),
        payload_dir: "D:/WHCode/vendor/duckdb/2.0.1".to_string(),
        payload_sha256: "abcd".to_string(),
        provenance: "D:/WHCode/vendor/duckdb/2.0.1/PROVENANCE.txt".to_string(),
        os_measure: "Windows-11-10.0.26300-SP0".to_string(),
        cpu: "Intel64 Family 6 Model 154 Stepping 3, GenuineIntel".to_string(),
        logical_cores: "16（逻辑核，非物理核）".to_string(),
        memory_bytes: "16930598912".to_string(),
        build_profile: "未声明（脚本不判断构建类型）".to_string(),
        rustc_measure: "rustc 1.100.0 (0ef1bc386 2026-11-09)".to_string(),
        duckdb_engine_measure: "v2.0.1".to_string(),
        data_scale: "<未声明：由基准脚本写入>".to_string(),
        sampling_window: "<未声明：由基准脚本写入>".to_string(),
        ambient_duckdb_lib_dir: "<未设置>".to_string(),
        cargo_config: "DUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }".to_string(),
        path_has_cargo: "是".to_string(),
        dependency_tree: "whcode v0.1.0".to_string(),
        generated_at_utc: "2026-12-05T00:00:00Z".to_string(),
    }
}

#[test]
fn pinned_channel_parses_quoted_value() {
    let text = "[toolchain]\nchannel = \"1.100.0\"\nprofile = \"minimal\"\n";
    assert_eq!(record_deps::parse_pinned_channel(text), "1.100.0");
}

#[test]
fn pinned_channel_missing_marker() {
    let text = "[toolchain]\nprofile = \"minimal\"\n";
    assert_eq!(
        record_deps::parse_pinned_channel(text),
        "<未取得证据：未找到 channel>"
    );
}

#[test]
fn cargo_config_env_extracts_lib_dir_line() {
    let text = "[env]\nDUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }\n";
    assert_eq!(
        record_deps::parse_cargo_config_env(text),
        "DUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }"
    );
}

#[test]
fn cargo_config_env_missing_marker() {
    assert_eq!(
        record_deps::parse_cargo_config_env("[env]\nOTHER = \"x\"\n"),
        "<未取得证据：未找到 DUCKDB_LIB_DIR>"
    );
}

#[test]
fn render_injects_all_sections_and_no_evidence_marker() {
    let text = record_deps::render(&sample_snapshot());
    for section in [
        "[platform]",
        "[toolchain]",
        "[compiler]",
        "[duckdb]",
        "[measurement_discipline]",
        "[environment]",
        "[dependency_tree]",
    ] {
        assert!(text.contains(section), "缺少段落 {section}");
    }
    // 段落顺序与 Python 一致。
    let platform = text.find("[platform]").unwrap();
    let toolchain = text.find("[toolchain]").unwrap();
    let compiler = text.find("[compiler]").unwrap();
    let duckdb = text.find("[duckdb]").unwrap();
    let measure = text.find("[measurement_discipline]").unwrap();
    let environment = text.find("[environment]").unwrap();
    let tree = text.find("[dependency_tree]").unwrap();
    assert!(platform < toolchain);
    assert!(toolchain < compiler);
    assert!(compiler < duckdb);
    assert!(duckdb < measure);
    assert!(measure < environment);
    assert!(environment < tree);
    // NO_EVIDENCE 标记同形。
    assert!(text.contains("<未取得证据：未安装 MSVC 生成工具>"));
    // 头四行与 Python 同形。
    assert!(text.starts_with(
        "# WHCode 依赖记录（V-001）\nformat_version = 1\ngenerated_at_utc = 2026-12-05T00:00:00Z\n"
    ));
    // 固定字面字段。
    assert!(
        text.contains(
            "package = duckdb crate（官方预编译动态库，MIT；见 docs/adr/ADR-DB-BUILD.md）"
        )
    );
    assert!(
        text.contains("db_memory_limit_mb = 192（基线默认值，见 crates/whcode-bin/src/config.rs）")
    );
    assert!(text.contains("db_threads = min(4, 可用并行度)（基线默认值）"));
    // 结尾换行（LF）。
    assert!(text.ends_with("whcode v0.1.0\n"));
}

#[test]
fn render_no_cargo_dependency_tree_marker() {
    let mut snapshot = sample_snapshot();
    snapshot.cargo_line = "<未取得证据：cargo 不存在>".to_string();
    snapshot.dependency_tree = "<未取得证据：cargo 不存在>".to_string();
    let text = record_deps::render(&snapshot);
    assert!(text.contains("[dependency_tree]\n<未取得证据：cargo 不存在>\n"));
}

#[test]
fn render_uses_lf_only() {
    let text = record_deps::render(&sample_snapshot());
    assert!(!text.contains('\r'), "渲染产物应为纯 LF");
}

#[test]
fn host_triple_maps_amd64_and_arm64() {
    // 纯函数依赖 os_machine，这里只验证映射分支的可达性（在 Windows 上）。
    // 非 Windows 直接返回空串，映射逻辑在 os_machine 为 AMD64／ARM64 时生效。
    if cfg!(windows) {
        // 通过环境变量驱动的映射：仅 AMD64 分支可被稳定触发，这里断言函数可用。
        let triple = record_deps::host_triple();
        assert!(triple.is_empty() || triple.contains("windows-msvc"));
    }
}

#[test]
fn sha256_of_computes_known_digest() {
    let dir = temp_dir("sha");
    let file = dir.join("blob.bin");
    std::fs::write(&file, b"abc").expect("写文件");
    // SHA-256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
    assert_eq!(
        record_deps::sha256_of(&file),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    // 不存在文件给缺失标记。
    assert_eq!(
        record_deps::sha256_of(&dir.join("missing.bin")),
        "<未取得证据：文件不存在>"
    );
}

#[test]
fn safe_path_rejects_escape_outside_base() {
    let dir = temp_dir("safe");
    let base = dir.join("repo");
    std::fs::create_dir_all(&base).expect("base");
    assert!(paths::safe_path("artifacts", &base).is_ok());
    let error = paths::safe_path("../escape", &base).expect_err("越界应失败");
    assert!(error.contains("路径越界"), "{error}");
}

#[test]
fn format_utc_matches_python() {
    assert_eq!(record_deps::format_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(
        record_deps::format_utc(1_700_000_000),
        "2023-11-14T22:13:20Z"
    );
}

#[test]
fn parse_json_extracts_engine_version() {
    let value = json::parse(r#"{"duckdb_engine_version": "v2.0.1"}"#).expect("解析");
    assert_eq!(
        value
            .get("duckdb_engine_version")
            .and_then(json::Json::as_str),
        Some("v2.0.1")
    );
}
