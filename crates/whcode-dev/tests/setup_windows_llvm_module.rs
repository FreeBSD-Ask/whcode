//! `setup-windows-llvm` 迁移模块的独立测试夹具（G5-02／ADR-107／ADR-118）。
//!
//! 本夹具以 `#[path]` 直接包含四个模块（json／paths／child／setup_windows_llvm），使
//! `setup_windows_llvm` 在注册进 `xtask.rs` 之前也能被单独编译与测试。测试只覆盖纯层
//! （常量、成员名安全闸、host 白名单、双因子判据、rustup 名白名单、`--print-env` 渲染、参数
//! 解析与 `--selftest`），**不真下载 191 MB 归档**；真实下载／解包／rustup 安装由 CI 覆盖。

#![allow(
    dead_code,
    reason = "模块先于 xtask.rs 注册独立编译，夹具只覆盖其中一部分函数，未用项属预期"
)]

#[path = "../src/bin/xtask/child.rs"]
mod child;
#[path = "../src/bin/xtask/json.rs"]
mod json;
#[path = "../src/bin/xtask/paths.rs"]
mod paths;
#[path = "../src/bin/xtask/setup_windows_llvm.rs"]
mod setup_windows_llvm;

use std::path::PathBuf;

/// 每个测试独占的临时目录（系统临时目录，不触碰仓库树）。
fn temp_dir(_tag: &str) -> PathBuf {
    let dir = whcode_dev::testing::temp_dir_path("whcode-swl").expect("创建临时目录");
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

#[test]
fn constants_match_python_baseline() {
    // 常量判据（ADR-118 §5.1）：版本、双架构包、SHA256、工具链名逐项固定。
    assert_eq!(setup_windows_llvm::LLVM_MINGW_VERSION, "20261215");
    assert_eq!(
        setup_windows_llvm::X86_64_PROFILE.archive,
        "llvm-mingw-20261215-ucrt-x86_64.zip"
    );
    assert_eq!(
        setup_windows_llvm::X86_64_PROFILE.sha256,
        "3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797"
    );
    assert_eq!(setup_windows_llvm::X86_64_PROFILE.size, 190_743_735);
    assert_eq!(
        setup_windows_llvm::AARCH64_PROFILE.archive,
        "llvm-mingw-20261215-ucrt-aarch64.zip"
    );
    assert_eq!(
        setup_windows_llvm::AARCH64_PROFILE.sha256,
        "229e7ee3a76c1a8a1814691508bbd1671976262f7b63b9c260aeac3bad047bc6"
    );
    assert_eq!(setup_windows_llvm::AARCH64_PROFILE.size, 185_840_583);
    assert_eq!(
        setup_windows_llvm::RELEASE_URL,
        "https://github.com/mstorsjo/llvm-mingw/releases/download/{version}/{archive}"
    );
    assert_eq!(
        setup_windows_llvm::X86_64_PROFILE.toolchain,
        "1.101.0-x86_64-pc-windows-gnullvm"
    );
    assert_eq!(
        setup_windows_llvm::AARCH64_PROFILE.toolchain,
        "1.101.0-aarch64-pc-windows-gnullvm"
    );
    assert_eq!(
        setup_windows_llvm::X86_64_PROFILE.extract_dir,
        "llvm-mingw-20261215-ucrt-x86_64"
    );
    assert_eq!(
        setup_windows_llvm::X86_64_PROFILE.required_binaries,
        [
            "x86_64-w64-mingw32-clang.exe",
            "x86_64-w64-mingw32-clang++.exe"
        ]
    );
    assert_eq!(
        setup_windows_llvm::AARCH64_PROFILE.required_binaries,
        [
            "aarch64-w64-mingw32-clang.exe",
            "aarch64-w64-mingw32-clang++.exe"
        ]
    );
}

#[test]
fn host_profile_selects_by_arch() {
    // cfg 分支：本机（x86_64 测试宿主）取 X86_64_PROFILE；aarch64 分支在 ARM64 CI 覆盖。
    let profile = setup_windows_llvm::host_profile();
    if cfg!(target_arch = "aarch64") {
        assert_eq!(profile.archive, setup_windows_llvm::AARCH64_PROFILE.archive);
    } else {
        assert_eq!(profile.archive, setup_windows_llvm::X86_64_PROFILE.archive);
    }
}

#[test]
fn reject_unsafe_member_rejects_traversal_and_absolute() {
    // 负样本：绝对路径、`..` 穿越、反斜杠、盘符、混合穿越均被拒（§1.4）。
    for sample in [
        "../x",
        "/abs",
        "C:\\x",
        "a\\b",
        "..\\evil",
        "foo/../../bar",
        "/etc/passwd",
        "C:foo",
    ] {
        assert!(
            setup_windows_llvm::reject_unsafe_member(sample).is_err(),
            "应被拒：{sample}"
        );
    }
}

#[test]
fn reject_unsafe_member_accepts_safe_members() {
    // 正样本：合法相对成员（含必需驱动与目录项）放行。
    for sample in [
        "a/b",
        "llvm-mingw-20261215-ucrt-x86_64/bin/x86_64-w64-mingw32-clang.exe",
        "llvm-mingw-20261215-ucrt-x86_64/bin/x86_64-w64-mingw32-clang++.exe",
        "llvm-mingw-20261215-ucrt-aarch64/bin/aarch64-w64-mingw32-clang.exe",
        "llvm-mingw-20261215-ucrt-x86_64/",
    ] {
        assert!(
            setup_windows_llvm::reject_unsafe_member(sample).is_ok(),
            "应放行：{sample}"
        );
    }
}

#[test]
fn host_whitelist_allows_https_and_rejects_rest() {
    // 受信 https host 放行（含 mirror 前缀形态）。
    for url in [
        "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/x.zip",
        "https://objects.githubusercontent.com/x",
        "https://ghfast.top/https://github.com/x",
    ] {
        assert!(
            setup_windows_llvm::check_host_allowed(url).is_ok(),
            "应放行：{url}"
        );
    }
    // http、非受信 host、无 scheme 拒绝。
    for url in [
        "http://github.com/x",
        "https://evil.example/x",
        "ftp://github.com/x",
        "x",
    ] {
        assert!(
            setup_windows_llvm::check_host_allowed(url).is_err(),
            "应拒：{url}"
        );
    }
}

#[test]
fn verify_archive_requires_both_sha_and_size() {
    // 双因子：SHA 与字节数同时匹配才通过；任一不符即失败（不写半成品）。
    let profile = &setup_windows_llvm::X86_64_PROFILE;
    assert!(setup_windows_llvm::verify_archive(profile, profile.sha256, profile.size).is_ok());
    assert!(setup_windows_llvm::verify_archive(profile, "deadbeef", profile.size).is_err());
    assert!(setup_windows_llvm::verify_archive(profile, profile.sha256, 1).is_err());
    assert!(setup_windows_llvm::verify_archive(profile, "deadbeef", 1).is_err());
    // aarch64 profile 的 SHA 与 x86_64 不同，不得互相通过（防止“换架构没换哈希”）。
    let arm = &setup_windows_llvm::AARCH64_PROFILE;
    assert!(setup_windows_llvm::verify_archive(arm, profile.sha256, arm.size).is_err());
    assert!(setup_windows_llvm::verify_archive(profile, arm.sha256, profile.size).is_err());
}

#[test]
fn rustup_name_whitelist_rejects_leading_dash_and_separators() {
    // 合法名放行（gnullvm 两架构与 stable）。
    for name in [
        "1.101.0-x86_64-pc-windows-gnullvm",
        "stable",
        "1.101.0-aarch64-pc-windows-gnullvm",
    ] {
        assert!(
            setup_windows_llvm::is_valid_rustup_name(name),
            "应放行：{name}"
        );
    }
    // 前导 `-`／分隔符／空白／盘符／空串拒绝。
    for name in [
        "",
        "-bad",
        ".bad",
        "bad name",
        "bad/name",
        "bad\\name",
        "a:b",
    ] {
        assert!(
            !setup_windows_llvm::is_valid_rustup_name(name),
            "应拒：{name}"
        );
    }
}

#[test]
fn print_env_renders_python_shape() {
    // --print-env 四行形态（占位 bin_dir／toolchain）。
    let bin_dir = PathBuf::from(r"C:\cache\llvm-mingw-20261215-ucrt-x86_64\bin");
    let rendered =
        setup_windows_llvm::render_print_env(&bin_dir, "1.101.0-x86_64-pc-windows-gnullvm");
    let expected = "\n# 复制到当前 shell（PowerShell）：\n\
         $env:Path = \"C:\\cache\\llvm-mingw-20261215-ucrt-x86_64\\bin;$env:Path\"\n\
         $env:RUSTUP_TOOLCHAIN = \"1.101.0-x86_64-pc-windows-gnullvm\"\n";
    assert_eq!(rendered, expected);
}

#[test]
fn parse_args_reports_usage_errors() {
    // 缺值、未知参数 → Err（xtask 顶层以退出码 2 处理，对齐 Python argparse）。
    assert!(setup_windows_llvm::parse_args(&["--rustup-toolchain".to_string()]).is_err());
    assert!(setup_windows_llvm::parse_args(&["--rustup-target".to_string()]).is_err());
    assert!(setup_windows_llvm::parse_args(&["--mirror".to_string()]).is_err());
    assert!(setup_windows_llvm::parse_args(&["--cache-dir".to_string()]).is_err());
    assert!(setup_windows_llvm::parse_args(&["--bogus".to_string()]).is_err());
}

#[test]
fn parse_args_defaults_and_flags() {
    // 缺省值；显式覆盖生效（mirror 缺省依赖环境变量，不在此断言）。
    let default = setup_windows_llvm::parse_args(&[]).expect("空参数");
    assert!(!default.print_env);
    assert!(!default.selftest);
    assert_eq!(
        default.toolchain,
        setup_windows_llvm::host_profile().toolchain
    );
    assert!(default.target.is_none());
    assert!(default.cache_dir.is_none());

    let parsed = setup_windows_llvm::parse_args(&[
        "--print-env".to_string(),
        "--rustup-toolchain".to_string(),
        "1.101.0-aarch64-pc-windows-gnullvm".to_string(),
        "--rustup-target".to_string(),
        "aarch64-pc-windows-gnullvm".to_string(),
    ])
    .expect("合法参数");
    assert!(parsed.print_env);
    assert_eq!(parsed.toolchain, "1.101.0-aarch64-pc-windows-gnullvm");
    assert_eq!(parsed.target.as_deref(), Some("aarch64-pc-windows-gnullvm"));
}

#[test]
fn gate_selftest_passes_without_network() {
    // --selftest 落退出码 0（不下载、不解包，供无网络回归）。
    let code = setup_windows_llvm::gate_setup_windows_llvm(
        std::path::Path::new("."),
        &["--selftest".to_string()],
    )
    .expect("selftest 不应以 Err 呈现");
    assert_eq!(code, 0);
}

#[test]
fn gate_usage_error_maps_to_err() {
    // 参数错误以 Err 呈现（xtask 顶层退出码 2），不因平台而异。
    let result = setup_windows_llvm::gate_setup_windows_llvm(
        std::path::Path::new("."),
        &["--bogus".to_string()],
    );
    assert!(result.is_err(), "未知参数应返回 Err（退出码 2）");
}

#[test]
fn resolve_cache_dir_honors_cache_dir_override() {
    // --cache-dir 相对路径相对 root 解析；绝对路径原样。
    let root = temp_dir("cache-root");
    let rel = setup_windows_llvm::resolve_cache_dir(&root, Some("sub/cache"));
    assert_eq!(rel, root.join("sub").join("cache"));

    let abs = std::env::temp_dir().join("abs").join("cache");
    let abs_str = abs.to_string_lossy().into_owned();
    let abs_arg =
        setup_windows_llvm::resolve_cache_dir(std::path::Path::new("."), Some(abs_str.as_str()));
    assert_eq!(abs_arg, abs);
}

#[test]
fn equivalent_toolchain_helpers_parse_version_and_host() {
    let (version, host) =
        setup_windows_llvm::parse_version_and_host("1.101.0-x86_64-pc-windows-gnullvm")
            .expect("可拆分版本与宿主");
    assert_eq!(version, "1.101.0");
    assert_eq!(host, "x86_64-pc-windows-gnullvm");
    assert!(
        setup_windows_llvm::parse_version_and_host("stable-x86_64-pc-windows-gnullvm").is_none()
    );
    let list = "stable-x86_64-pc-windows-gnullvm (active, default)\n1.100.1-x86_64-pc-windows-gnullvm\n1.101.0-aarch64-pc-windows-gnullvm\n";
    let names = setup_windows_llvm::installed_names_with_host(list, host);
    assert_eq!(
        names,
        vec![
            "stable-x86_64-pc-windows-gnullvm",
            "1.100.1-x86_64-pc-windows-gnullvm"
        ]
    );
}
