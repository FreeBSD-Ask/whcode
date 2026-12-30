//! DuckDB 版本单一事实源契约（任务书 v3.1 TB-01）。
//!
//! 引擎 2.0.1、`duckdb` crate 1.20001.0、vendor 路径、CI 缓存键、BSD 源码构建脚本
//! 必须一致。历史 ADR／CHANGELOG 不在扫描范围；本测试只针对活配置与依赖声明。

use std::fs;
use std::path::Path;

const ENGINE: &str = "2.0.1";
const CRATE_VERSION: &str = "1.20001.0";

fn read(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative))
        .unwrap_or_else(|error| panic!("读取 {relative} 失败：{error}"))
}

#[test]
fn duckdb_version_is_single_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests crate 必须有仓库根父目录");

    // 2026-12-30 结构抽取（FR-853／ADR-147）：单一常量位于共享库 build_info.rs。
    let dev = read(root, "crates/whcode-dev/src/build_info.rs");
    assert!(
        dev.contains(&format!("const DUCKDB_VERSION: &str = \"{ENGINE}\";")),
        "whcode-dev 的 DuckDB 版本不是 {ENGINE}"
    );
    let dev_manifest = read(root, "crates/whcode-dev/Cargo.toml");
    assert!(
        !dev_manifest.contains("duckdb ") && !dev_manifest.contains("whcode-store"),
        "构建前置工具不得链接 DuckDB 或依赖 store"
    );

    for manifest in [
        "crates/whcode-store/Cargo.toml",
        "crates/whcode-app/Cargo.toml",
        "crates/whcode-cui/Cargo.toml",
        "crates/whcode-web/Cargo.toml",
        "crates/whcode-bin/Cargo.toml",
        "crates/whcode-ssh/Cargo.toml",
        "tests/Cargo.toml",
    ] {
        let text = read(root, manifest);
        assert!(
            text.contains(&format!("={CRATE_VERSION}")),
            "{manifest} 未精确锁定 duckdb ={CRATE_VERSION}"
        );
        assert!(
            !text.contains("1.20000.0"),
            "{manifest} 残留旧 crate 版本 1.20000.0"
        );
    }

    let cargo_config = read(root, ".cargo/config.toml");
    assert!(
        cargo_config.contains(&format!("vendor/duckdb/{ENGINE}/")),
        ".cargo/config.toml 的 DUCKDB_LIB_DIR 未指向 {ENGINE}"
    );

    for workflow in [
        ".github/workflows/platform-verification.yml",
        ".github/workflows/platform-verification-scheduled.yml",
        ".github/workflows/build-release.yml",
        ".github/workflows/a2-diagnosis.yml",
    ] {
        let text = read(root, workflow);
        assert!(
            !text.contains("vendor/duckdb/2.0.0"),
            "{workflow} 残留 vendor/duckdb/2.0.0 路径"
        );
        assert!(
            !text.contains("duckdb-2.0.0-payload"),
            "{workflow} 残留 2.0.0 缓存键"
        );
        // 缓存键不写死版本字面量：必须经顶层 env.DUCKDB_VERSION 引用（FR-853／ADR-147）。
        assert!(
            !text.contains(&format!("duckdb-{ENGINE}-payload")),
            "{workflow} 缓存键仍写死 duckdb-{ENGINE}-payload，应改用 ${{ env.DUCKDB_VERSION }}"
        );
    }

    // 三份含缓存键的工作流必须声明顶层 env.DUCKDB_VERSION 且与 Rust 单一常量一致。
    for workflow in [
        ".github/workflows/platform-verification.yml",
        ".github/workflows/platform-verification-scheduled.yml",
        ".github/workflows/build-release.yml",
    ] {
        let text = read(root, workflow);
        assert!(
            text.lines()
                .any(|line| line.trim() == format!("DUCKDB_VERSION: \"{ENGINE}\"")),
            "{workflow} 顶层 env 未声明 DUCKDB_VERSION: \"{ENGINE}\""
        );
        assert!(
            text.contains("duckdb-${{ env.DUCKDB_VERSION }}-payload"),
            "{workflow} 缓存键未引用 env.DUCKDB_VERSION"
        );
    }

    let bsd = read(root, ".github/scripts/platform-matrix/bsd-duckdb.sh");
    assert!(
        bsd.contains(&format!("DUCKDB_VERSION={ENGINE}")),
        "BSD 脚本的 DUCKDB_VERSION 与单一事实源不一致"
    );
    assert!(
        bsd.contains(&format!("DUCKDB_TAG=v{ENGINE}")),
        "BSD 脚本的 DUCKDB_TAG 与单一事实源不一致"
    );
    assert!(
        bsd.contains("DUCKDB_COMMIT=8d78114e90a53823803660bf821f6073ac87da8c"),
        "BSD 脚本未锁定 v2.0.1 的发布提交"
    );
}
