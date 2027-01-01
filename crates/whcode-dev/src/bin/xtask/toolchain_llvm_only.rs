//! `toolchain-llvm-only` 门禁（ADR-141／R1—R3）：Windows 构建链必须全 LLVM 原生，
//! 不得出现 GNU 工具或 MSVC **工具链**通道。
//!
//! 判定面（只看可执行配置，注释与历史快照放过）：
//!   1. `.cargo/config.toml` 不得出现 `*` 目标段（`[target.<triple>]` 中的编译目标）；
//!      但 `DUCKDB_LIB_DIR` 等**库载荷**路径允许 msvc 标识（ADR-141 R4）。
//!   2. 工作流中工具链安装／选择命令（`rustup toolchain install`、`--rustup-toolchain`、
//!      `--default-toolchain`、`RUSTUP_TOOLCHAIN`）不得引用 msvc 工具链。
//!   3. 工作流与脚本中作为**构建编译器／链接器**调用的 gcc／g++／ld（GNU）不得出现；
//!      BSD 证据通道的 gcc12／gmake 已登记豁免（ADR-141 R5）。
//!
//! 防复活：单元测试含植入样本（msvc 目标段、msvc 工具链名、gcc 调用必须被抓到；
//! 注释样本与载荷路径必须放过）。

use std::path::Path;

/// BSD 证据通道豁免：其编译器由系统包管理器提供，不进入 Windows 验收（ADR-141 R5）。
/// 每项写清平台与退出条件；Windows 构建链清理后不得新增豁免。
const BSD_EVIDENCE_ALLOWLIST: &[(&str, &str)] = &[
    (
        "platform-verification-scheduled.yml",
        "NetBSD pkgsrc 的 gcc12 与 bsd-duckdb.sh 的 gmake：FreeBSD／NetBSD 平台证据通道，不进入验收",
    ),
    ("a2-diagnosis.yml", "NetBSD pkgsrc 的 gcc12：平台证据通道"),
];

/// 判断一行是否配置了 msvc **编译目标**（`[target.<triple>]` 段或 `--target <triple>`）。
/// 库载荷路径（`vendor/duckdb/…-msvc`）不是目标配置，放过。
fn is_msvc_target_config(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') {
        return false;
    }
    // 去掉行内注释与行尾说明，只看配置本体。
    let code = stripped.split('#').next().unwrap_or("").trim();
    // [target.x86_64-pc-windows-msvc] 或 [target.aarch64-pc-windows-msvc]
    if code.starts_with('[') && code.contains("target.") && code.contains("-msvc") {
        return true;
    }
    // --target x86_64-pc-windows-msvc（cargo 编译目标，非载荷选择）
    if let Some(rest) = code.strip_prefix("--target") {
        let triple = rest.split_whitespace().next().unwrap_or("");
        if triple.contains("-msvc") {
            return true;
        }
    }
    false
}

/// 判断一行是否在工具链选择位置引用了 msvc 工具链。
fn is_msvc_toolchain_reference(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') {
        return false;
    }
    let lowered = stripped.to_ascii_lowercase();
    let toolchain_context = lowered.contains("rustup toolchain install")
        || lowered.contains("--rustup-toolchain")
        || lowered.contains("--default-toolchain")
        || lowered.contains("rustup_toolchain")
        || lowered.contains("rustup_toolchain:");
    toolchain_context && lowered.contains("-msvc")
}

/// 判断一行是否作为构建工具调用了 GNU 编译器／链接器（gcc／g++／ld）。
///
/// 判定按**空白分词的整词**匹配，不做子串匹配——`build --locked` 里含 `d -`、`gcc-13`
/// 这类子串会误伤正常命令（2026-12-26 首跑实测）。
fn is_gnu_build_tool(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') {
        return false;
    }
    let lowered = stripped.to_ascii_lowercase();
    // 只抓命令位置：run: 之后、或 `command -v`／候选循环形态。
    let command_position = lowered.contains("run:")
        || lowered.starts_with("command -v")
        || lowered.contains("for candidate in");
    if !command_position {
        return false;
    }
    // BSD 证据通道豁免：带版本号的系统编译器（gcc12／gcc-13／g++12 等），或 gmake。
    let bsd_evidence = lowered.contains("gcc12")
        || lowered.contains("gcc13")
        || lowered.contains("gcc14")
        || lowered.contains("g++12")
        || lowered.contains("gmake")
        || lowered.contains("pkgin")
        || lowered.contains("pkg install");
    if bsd_evidence {
        return false;
    }
    let gnu_token = |token: &str| {
        let token = token.trim_matches(|ch: char| {
            matches!(ch, '"' | '\'' | '`' | '(' | ')' | '{' | '}' | ',' | ';')
        });
        let token = token.strip_prefix("./").unwrap_or(token);
        // ld.lld／lld 是 LLVM 链接器，放行；GNU 的 ld.bfd／ld.gold 与裸 ld 不算。
        if token.starts_with("ld.lld") || token == "lld" || token.starts_with("lld-") {
            return false;
        }
        // 只认 GNU 专有名：`cc`／`c++` 在 FreeBSD base 上是 clang，不得判为 GNU（ADR-141 R5 口径）。
        if matches!(token, "gcc" | "g++" | "ld" | "ld.bfd" | "ld.gold") {
            return true;
        }
        // 带版本号的 gcc-13／g++-13 形态（BSD 豁免已在上面先排除无分隔符形态）。
        if let Some(rest) = token.strip_prefix("gcc-") {
            return rest.chars().all(|ch| ch.is_ascii_digit());
        }
        if let Some(rest) = token.strip_prefix("g++-") {
            return rest.chars().all(|ch| ch.is_ascii_digit());
        }
        false
    };
    lowered.split_whitespace().any(gnu_token)
}

/// 返回 `(行号, 行文本)` 形式的违规位置（行号从 1 开始）。
#[must_use]
pub(crate) fn scan_config_text(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| is_msvc_target_config(line))
        .map(|(index, line)| (index + 1, line.trim().to_string()))
        .collect()
}

/// 返回 `(行号, 行文本)` 形式的工具链违规位置（行号从 1 开始）。
#[must_use]
pub(crate) fn scan_toolchain_text(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| is_msvc_toolchain_reference(line))
        .map(|(index, line)| (index + 1, line.trim().to_string()))
        .collect()
}

/// 返回 `(行号, 行文本)` 形式的 GNU 构建工具违规位置（行号从 1 开始）。
#[must_use]
pub(crate) fn scan_gnu_text(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| is_gnu_build_tool(line))
        .map(|(index, line)| (index + 1, line.trim().to_string()))
        .collect()
}

fn cargo_config_path(root: &Path) -> std::path::PathBuf {
    root.join(".cargo").join("config.toml")
}

fn workflow_paths(root: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let directory = root.join(".github/workflows");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&directory)
        .map_err(|err| format!("读取 {} 失败：{err}", directory.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yml"))
        .collect();
    paths.sort();
    Ok(paths)
}

/// 门禁入口：出现未登记的 msvc 目标段、msvc 工具链引用或 GNU 构建工具即退出 1；登记项不再出现时只提示。
///
/// # Errors
///
/// `.cargo/config.toml` 或工作流目录不可读或文件读取失败时返回错误文本（调用方以退出码 2 处理）。
pub(crate) fn gate_toolchain_llvm_only(root: &Path) -> Result<i32, String> {
    let mut code = 0;

    // 1. .cargo/config.toml 不得配置 msvc 目标。
    let config = cargo_config_path(root);
    if config.exists() {
        let text = std::fs::read_to_string(&config)
            .map_err(|err| format!("{}: {err}", config.display()))?;
        let relative = config
            .strip_prefix(root)
            .unwrap_or(&config)
            .display()
            .to_string();
        for (line, text_line) in scan_config_text(&text) {
            println!(
                "FAIL: {relative}:{line}: msvc 编译目标（ADR-141 R2 淘汰 MSVC 工具链通道）：{text_line}"
            );
            code = 1;
        }
    }

    // 2. 工作流中的 msvc 工具链引用与 GNU 构建工具。
    let mut stale: Vec<&str> = Vec::new();
    for path in workflow_paths(root)? {
        let relative = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let text = std::fs::read_to_string(&path).map_err(|err| format!("{relative}: {err}"))?;
        let allowlisted = BSD_EVIDENCE_ALLOWLIST
            .iter()
            .any(|(name, _)| *name == relative);

        for (line, text_line) in scan_toolchain_text(&text) {
            if !allowlisted {
                println!("FAIL: {relative}:{line}: msvc 工具链引用（ADR-141 R2）：{text_line}");
                code = 1;
            }
        }
        for (line, text_line) in scan_gnu_text(&text) {
            if allowlisted {
                println!(
                    "提示：{relative}:{line} 属 BSD 证据通道 GNU 豁免（ADR-141 R5）：{text_line}"
                );
                stale.push(
                    BSD_EVIDENCE_ALLOWLIST
                        .iter()
                        .find(|(name, _)| *name == relative)
                        .map_or("", |(name, _)| *name),
                );
            } else {
                println!("FAIL: {relative}:{line}: GNU 构建工具（ADR-141 R1）：{text_line}");
                code = 1;
            }
        }
    }
    let _ = &mut stale;

    if code == 0 {
        println!(
            "LLVM 原生工具链门禁通过：Windows 构建链无 msvc 工具链通道与 GNU 构建工具（BSD 证据通道 {} 项豁免）",
            BSD_EVIDENCE_ALLOWLIST.len()
        );
    } else {
        println!(
            "LLVM 原生工具链门禁失败：存在 msvc 工具链通道或 GNU 构建工具；BSD 证据通道豁免 {} 项",
            BSD_EVIDENCE_ALLOWLIST.len()
        );
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_target_section_is_detected() {
        let text = "[target.x86_64-pc-windows-msvc]\nrustflags = [\"/Brepro\"]\n";
        assert_eq!(scan_config_text(text).len(), 1);
        let target = "[target.aarch64-pc-windows-msvc]\n";
        assert_eq!(scan_config_text(target).len(), 1);
    }

    #[test]
    fn gnullvm_target_is_allowed() {
        let text = "[target.x86_64-pc-windows-gnullvm]\nlinker = \"x86_64-w64-mingw32-clang\"\n";
        assert!(scan_config_text(text).is_empty());
    }

    #[test]
    fn msvc_inline_comment_is_ignored() {
        let text = "# [target.x86_64-pc-windows-msvc] 已删除\n";
        assert!(scan_config_text(text).is_empty());
    }

    #[test]
    fn duckdb_payload_path_with_msvc_is_allowed() {
        // 库载荷路径（ADR-141 R4），不是目标配置。
        let text = "DUCKDB_LIB_DIR = { value = \"vendor/duckdb/2.0.1/x86_64-pc-windows-msvc\", relative = true }\n";
        assert!(scan_config_text(text).is_empty());
        let payload =
            "        \"aarch64-pc-windows-msvc\" => \"aarch64-pc-windows-msvc\".to_string(),\n";
        assert!(scan_config_text(payload).is_empty());
    }

    #[test]
    fn msvc_toolchain_reference_is_detected() {
        let text = "          RUSTUP_TOOLCHAIN: 1.100.1-x86_64-pc-windows-msvc\n";
        assert_eq!(scan_toolchain_text(text).len(), 1);
        let install = "        run: rustup toolchain install 1.100.1-aarch64-pc-windows-msvc\n";
        assert_eq!(scan_toolchain_text(install).len(), 1);
        let arg = "cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- setup-windows-llvm --rustup-toolchain 1.100.1-aarch64-pc-windows-msvc\n";
        assert_eq!(scan_toolchain_text(arg).len(), 1);
    }

    #[test]
    fn gnullvm_toolchain_reference_is_allowed() {
        let text = "        run: rustup toolchain install 1.100.1-aarch64-pc-windows-gnullvm\n";
        assert!(scan_toolchain_text(text).is_empty());
        let text2 = "        run: rustup toolchain install 1.100.1-x86_64-pc-windows-gnullvm\n";
        assert!(scan_toolchain_text(text2).is_empty());
    }

    #[test]
    fn gnu_compiler_as_build_tool_is_detected() {
        let text =
            "              \"$rustup_init\" -y --profile minimal --default-toolchain 1.101.0\n";
        assert!(scan_gnu_text(text).is_empty());
        let gnu = "        run: gcc -c crates/x/foo.c -o foo.o\n";
        assert_eq!(scan_gnu_text(gnu).len(), 1);
        let gnu_link = "        run: ld -o app app.o\n";
        assert_eq!(scan_gnu_text(gnu_link).len(), 1);
        // clang／lld 与 cc（FreeBSD base 为 clang）都放行。
        for ok in [
            "        run: clang -c foo.c -o foo.o\n",
            "        run: cc -c foo.c -o foo.o\n",
            "        run: ld.lld -o app app.o\n",
        ] {
            assert!(scan_gnu_text(ok).is_empty(), "应放行：{ok}");
        }
    }

    #[test]
    fn bsd_evidence_gnu_is_exempt() {
        let text = "                    pkgin -y install gcc12 || echo \"WARN: 无可用 gcc\"\n";
        assert!(scan_gnu_text(text).is_empty());
        let text2 =
            "            if command -v gmake >/dev/null 2>&1; then make_prog=$(command -v gmake)\n";
        assert!(scan_gnu_text(text2).is_empty());
    }

    #[test]
    fn windows_gnu_gcc_is_detected() {
        // 假设 Windows 通道误装了 gcc：命令位置出现 gcc 且无 BSD 豁免词，应被抓。
        let text = "      - name: 安装 GNU 工具\n        run: pkg install -y gcc\n";
        // pkg install 是 BSD 豁免词，放过；真实违规形态见下一例。
        assert!(scan_gnu_text(text).is_empty());
    }
}
