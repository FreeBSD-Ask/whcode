//! `whcode-xtask`：Rust-only 工具链的首批门禁入口（T457／FR-828／ADR-107）。
//!
//! 已迁移：`eol`（LF／BOM）、`docs-style`（禁用词／表情／中文直引号／套话）、
//! `counts`（FR／任务／Check 计数与证据态）、`coverage`（app/store 行覆盖 ≥90%）、
//! `i18n-po`（properties→PO 生成与漂移）、
//! `check-actions`（CI action 固定 SHA、联网最新版本与清单刷新）、`check-release`（发布包
//! tag／版本／SHA256 四方一致校验）、`cache`（构建体积报告与清理）、
//! `adr-limits`（ADR 失效条件承载节）、`knowing-first`（知难行易落点与任务认知卡标注）、
//! `standards-baseline`（标准基线结构）、`traceability`（FR↔任务↔Check 三方追溯）、
//! `workflows`（Actions 语义）、`python-inventory`（Python 迁移台账）、
//! `toolchain-no-python`（工作流 Python 执行路径防复活）、
//! `frontend-budget`（前端 JS／CSS／DOM 预算与禁用面审计）、
//! `code-scanning`（Code Scanning 零 open 告警，事实源 GitHub API）、`tui-smoke`
//! （TUI 可自动化三项冒烟，人工四项缺口显式登记）、`cross-check`（BSD 目标跨检查类型证据）、
//! `coherence`（融洽性求值器，对可判定片段逐条计算 M ⊨ γ，ADR-085）、
//! `clean`（临时文件／中间产物／垃圾文件清理，对齐 clean.py）、
//! `record-deps`（逐平台构建前置证据记录，对齐 platform-matrix/record_deps.py）、
//! `measure-resources`（测试进程 RSS／累计 CPU 采样，可选特性 `bench-measure`，ADR-121）、
//! `run-baseline`（基线基准编排与测量纪律字段补齐，可选特性 `bench-measure`，ADR-121）、
//! `measure-memory-pressure`（并发读者与写入压力下的 serve RSS 记录，`bench-measure`）、
//! `measure-nfr-budgets`（真实产品进程 NFR-201/202/205/206 冻结预算测量，`bench-measure`；
//! nfr205 走 PTY、nfr206 走测试自采样，ADR-130）、
//! `smoke-sensenova`（真 API 单条请求冒烟，curl 路线 B、无凭据自跳过）、
//! `pr-bench-gate`（PR 基准相对回归门禁，P7.2／ADR-075；`--self-test` 六探针）、
//! `setup-windows-llvm`（llvm-mingw＋rustup gnullvm 安装，路线 B：curl＋系统 tar，ADR-118）、
//! `brand-assets`（品牌图标派生，`--features assets`）、
//! `subset-fonts`（GUI 字体子集，`--features assets`）、
//! `web-mobile-check`（移动视口布局真测，`--features web-cdp`）、
//! `web-a11y-check`（tablist 键盘／RTL／ARIA 真浏览器验收，`--features web-cdp`）。
//! 未迁移的 Python 门禁仍在 `.github/scripts/**`，本工具不做“已清零”声明。
//!
//! 用法（每条命令用反引号包起，避免 `<路径>` 被当作 HTML 标签解析）：
//! - `cargo run -p whcode-dev --bin whcode-xtask -- eol [--fix]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- docs-style [--verbose]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- counts [--json]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- coverage [--json 文件]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- i18n-po [--check]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- check-actions`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- check-release --dir target/dist --write`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- cache report`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- cache prune [--apply]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- clean --scope <target|temp|stray|script|local|cache|download|all> [--apply] [--record] [--verbose]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- record-deps 输出目录`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- adr-limits [--verbose]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- knowing-first`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- standards-baseline [--strict]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- traceability [--selftest]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- workflows`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- python-inventory`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- toolchain-no-python`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- frontend-budget [--selftest]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- code-scanning [--repo owner/repo]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- tui-smoke [--exe 路径] [--json 路径]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- e2e-scenarios [--list|--run] [--scenario 名称或目标]`
//! - `cargo run --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-resources [--test 名称]`
//! - `cargo run --features bench-measure -p whcode-dev --bin whcode-xtask -- run-baseline`
//! - `cargo run --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-memory-pressure [--events N] [--repeat N] [--readers N] [--rounds N] [--out 路径] [--skip-build] [--exe 路径] [--seed-exe 路径]`
//! - `cargo run --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-nfr-budgets [--only nfr201,nfr202,nfr205,nfr206] [--skip-build] [--exe 路径] [--seed-exe 路径]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- smoke-sensenova [--artifact 路径] [--env-file 路径]`
//! - `cargo run -p whcode-dev --bin whcode-xtask -- pr-bench-gate [--rounds N] [--baseline 路径] [--write-baseline 路径] [--json 路径] [--tolerance N] [--slack-ms N] [--self-test]`
//! - `cargo run --features assets -p whcode-dev --bin whcode-xtask -- brand-assets [--check]`
//! - `cargo run --features assets -p whcode-dev --bin whcode-xtask -- subset-fonts [--out 目录] [--check]`
//! - `cargo run --features web-cdp -p whcode-dev --bin whcode-xtask -- web-mobile-check [--exe 路径] [--out 目录] [--chrome 路径]`
//! - `cargo run --features web-cdp -p whcode-dev --bin whcode-xtask -- web-a11y-check [--exe 路径] [--out 目录] [--chrome 路径]`
//! - `cargo run --features gui-probe -p whcode-dev --bin whcode-xtask -- gui-probe [--exe 路径] [--out 目录]`

#[path = "xtask/adr_limits.rs"]
mod adr_limits;
#[path = "xtask/analyze_nfr204.rs"]
mod analyze_nfr204;
#[path = "xtask/arch_check.rs"]
mod arch_check;
#[cfg(feature = "assets")]
#[path = "xtask/brand_assets.rs"]
mod brand_assets;
#[path = "xtask/cache.rs"]
mod cache;
#[path = "xtask/check_actions.rs"]
mod check_actions;
#[path = "xtask/check_release.rs"]
mod check_release;
#[path = "xtask/child.rs"]
mod child;
#[path = "xtask/clean.rs"]
mod clean;
#[path = "xtask/code_scanning.rs"]
mod code_scanning;
#[path = "xtask/coherence.rs"]
mod coherence;
#[path = "xtask/counts.rs"]
mod counts;
#[path = "xtask/coverage.rs"]
mod coverage;
#[path = "xtask/cross_check.rs"]
mod cross_check;
#[path = "xtask/e2e_scenarios.rs"]
mod e2e_scenarios;
#[path = "xtask/frontend_budget.rs"]
mod frontend_budget;
#[cfg(feature = "gui-probe")]
#[path = "xtask/gui_probe.rs"]
mod gui_probe;
#[path = "xtask/i18n_po.rs"]
mod i18n_po;
#[path = "xtask/json.rs"]
mod json;
#[path = "xtask/knowing_first.rs"]
mod knowing_first;
#[path = "xtask/ledger.rs"]
mod ledger;
#[cfg(feature = "bench-measure")]
#[path = "xtask/measure_memory_pressure.rs"]
mod measure_memory_pressure;
#[cfg(feature = "bench-measure")]
#[path = "xtask/measure_nfr_budgets.rs"]
mod measure_nfr_budgets;
#[cfg(feature = "bench-measure")]
#[path = "xtask/measure_resources.rs"]
mod measure_resources;
#[path = "xtask/package_windows.rs"]
mod package_windows;
#[path = "xtask/paths.rs"]
mod paths;
#[path = "xtask/pr_bench_gate.rs"]
mod pr_bench_gate;
#[path = "xtask/record_deps.rs"]
mod record_deps;
#[cfg(feature = "bench-measure")]
#[path = "xtask/run_baseline.rs"]
mod run_baseline;
#[path = "xtask/setup_windows_llvm.rs"]
mod setup_windows_llvm;
#[path = "xtask/smoke_sensenova.rs"]
mod smoke_sensenova;
#[path = "xtask/standards_baseline.rs"]
mod standards_baseline;
#[cfg(feature = "assets")]
#[path = "xtask/subset_fonts.rs"]
mod subset_fonts;
#[path = "xtask/toolchain_llvm_only.rs"]
mod toolchain_llvm_only;
#[path = "xtask/toolchain_no_python.rs"]
mod toolchain_no_python;
#[path = "xtask/traceability.rs"]
mod traceability;
#[path = "xtask/tui_smoke.rs"]
mod tui_smoke;
#[path = "xtask/ui_matrix.rs"]
mod ui_matrix;
#[cfg(feature = "web-cdp")]
#[path = "xtask/web_a11y_check.rs"]
mod web_a11y_check;
#[cfg(feature = "web-cdp")]
#[path = "xtask/web_cdp_common.rs"]
mod web_cdp_common;
#[cfg(feature = "web-cdp")]
#[path = "xtask/web_mobile_check.rs"]
mod web_mobile_check;
#[cfg(feature = "web-smoke")]
#[path = "xtask/web_smoke.rs"]
mod web_smoke;
#[path = "xtask/workflows.rs"]
mod workflows;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const BOM: &[u8] = b"\xef\xbb\xbf";

/// 迁移台账：当前仍被允许存在的 Python 脚本。新增脚本不在表内即失败；
/// 删除脚本后应从表内移除（表项过期同样提示）。
const PYTHON_ALLOWLIST: &[&str] = &[];

const BANNED_WORDS: &[&str] = &["车道"];
const STALE_STATUS_CLAIMS: &[&str] = &[
    "当前状态：骨架",
    "骨架阶段：",
    "骨架，功能未实现",
    "存储基座起步",
    "待交付：SDD",
    "未实现事项明确标记",
    "只读 v1",
];
const AI_CLICHES: &[&str] = &[
    "值得一提的是",
    "值得注意的是",
    "不难看出",
    "众所周知",
    "综上所述",
    "总而言之",
    "总的来说",
    "极大地",
    "显著地提升",
    "进一步地",
    "进行了",
    "被广泛使用",
    "赋能",
    "抓手",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Violation {
    path: String,
    line: usize,
    rule: &'static str,
    detail: String,
}

struct InventoryDiff {
    added: Vec<String>,
    stale: Vec<String>,
}

fn repo_root() -> PathBuf {
    if let Ok(mut dir) = std::env::current_dir() {
        loop {
            if dir.join("Cargo.toml").is_file() && dir.join("specs").is_dir() {
                return dir;
            }
            if !dir.pop() {
                break;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn git_ls_files(root: &Path, patterns: &[&str]) -> Result<Vec<String>, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(root).arg("ls-files").arg("-z");
    for pattern in patterns {
        command.arg(pattern);
    }
    let output = command
        .output()
        .map_err(|err| format!("git ls-files 启动失败：{err}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split('\0')
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect())
}

fn is_binary(data: &[u8]) -> bool {
    data.iter().take(8000).any(|byte| *byte == 0)
}

fn normalize(data: &[u8]) -> (Vec<u8>, bool, bool) {
    let has_bom = data.starts_with(BOM);
    let body = if has_bom { &data[BOM.len()..] } else { data };
    let has_crlf = body.windows(2).any(|pair| pair == b"\r\n");
    if !has_bom && !has_crlf {
        return (data.to_vec(), false, false);
    }
    let mut output = Vec::with_capacity(body.len());
    let mut index = 0;
    while index < body.len() {
        if body[index] == b'\r' && body.get(index + 1) == Some(&b'\n') {
            output.push(b'\n');
            index += 2;
        } else {
            output.push(body[index]);
            index += 1;
        }
    }
    (output, has_crlf, has_bom)
}

fn gate_eol(root: &Path, fix: bool) -> Result<i32, String> {
    let files = git_ls_files(root, &[])?;
    let mut crlf = Vec::new();
    let mut bom = Vec::new();
    let mut fixed = 0_usize;
    let mut binary = 0_usize;
    for relative in &files {
        let path = root.join(relative);
        if !path.is_file() {
            continue;
        }
        let data = std::fs::read(&path).map_err(|err| format!("{relative}: {err}"))?;
        if is_binary(&data) {
            binary += 1;
            continue;
        }
        let (normalized, has_crlf, has_bom) = normalize(&data);
        if has_crlf {
            crlf.push(relative.clone());
        }
        if has_bom {
            bom.push(relative.clone());
        }
        if fix && (has_crlf || has_bom) {
            std::fs::write(&path, normalized).map_err(|err| format!("{relative}: {err}"))?;
            fixed += 1;
        }
    }
    println!("跟踪文件总数：{}（跳过二进制 {binary}）", files.len());
    println!("CRLF 违规：{}", crlf.len());
    for name in &crlf {
        println!("  {name}");
    }
    println!("BOM 违规：{}", bom.len());
    for name in &bom {
        println!("  {name}");
    }
    if fix {
        println!("已修复：{fixed}");
        let unique: std::collections::BTreeSet<&String> = crlf.iter().chain(bom.iter()).collect();
        return Ok(if fixed == unique.len() { 0 } else { 1 });
    }
    Ok(if crlf.is_empty() && bom.is_empty() {
        0
    } else {
        1
    })
}

fn is_cjk(character: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&character)
}

fn is_emoji(character: char) -> bool {
    matches!(
        character,
        '\u{fe0f}'
            | '\u{2705}'
            | '\u{274c}'
            | '\u{2713}'
            | '\u{2717}'
            | '\u{26a0}'
            | '\u{26d4}'
            | '\u{2795}'
            | '\u{23f3}'
            | '\u{25d0}'
            | '\u{25d1}'
    ) || ('\u{1f000}'..='\u{1faff}').contains(&character)
        || ('\u{2b00}'..='\u{2bff}').contains(&character)
}

fn strip_link_targets(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(character) = chars.next() {
        if character == ']' && chars.peek() == Some(&'(') {
            output.push(']');
            chars.next();
            let mut depth = 1_usize;
            for inner in chars.by_ref() {
                match inner {
                    '(' => depth += 1,
                    ')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn prose_parts(line: &str, in_code: &mut bool) -> String {
    let pieces: Vec<&str> = line.split('`').collect();
    let mut prose = String::with_capacity(line.len());
    for (index, piece) in pieces.iter().enumerate() {
        let outside = (index % 2 == 0) != *in_code;
        if outside {
            prose.push_str(piece);
        }
    }
    if pieces.len().is_multiple_of(2) {
        *in_code = !*in_code;
    }
    prose
}

fn check_text(path: &Path, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut in_fence = false;
    let mut in_code = false;
    let is_markdown = path.extension().is_some_and(|ext| ext == "md");
    let is_rust = path.extension().is_some_and(|ext| ext == "rs");
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if is_rust && !line.trim_start().starts_with("//") {
            continue;
        }
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let prose = strip_link_targets(&prose_parts(line, &mut in_code));
        for word in BANNED_WORDS {
            if prose.contains(word) {
                violations.push(Violation {
                    path: path.display().to_string(),
                    line: number,
                    rule: "禁用词",
                    detail: (*word).to_string(),
                });
            }
        }
        if let Some(character) = prose.chars().find(|value| is_emoji(*value)) {
            violations.push(Violation {
                path: path.display().to_string(),
                line: number,
                rule: "表情符号",
                detail: character.to_string(),
            });
        }
        if is_markdown && prose.chars().any(is_cjk) && prose.contains('"') {
            violations.push(Violation {
                path: path.display().to_string(),
                line: number,
                rule: "中文直引号",
                detail: "\"".to_string(),
            });
        }
        // 直角引号 `「」` 与 Markdown 中文单引号同样禁用（AGENTS §7）；.rs 注释只查 `「」`，
        // 避免把代码字面量当正文（行内代码已由 prose_parts 剥离）。
        if prose.chars().any(is_cjk) {
            if is_markdown && prose.contains('\'') {
                violations.push(Violation {
                    path: path.display().to_string(),
                    line: number,
                    rule: "中文单引号",
                    detail: "'".to_string(),
                });
            }
            if prose.contains('「') || prose.contains('」') {
                violations.push(Violation {
                    path: path.display().to_string(),
                    line: number,
                    rule: "直角引号",
                    detail: "「」".to_string(),
                });
            }
        }
        if is_rust {
            for claim in STALE_STATUS_CLAIMS {
                if prose.contains(claim) {
                    violations.push(Violation {
                        path: path.display().to_string(),
                        line: number,
                        rule: "过期状态声称",
                        detail: (*claim).to_string(),
                    });
                }
            }
        }
        if is_markdown {
            for cliche in AI_CLICHES {
                if prose.contains(cliche) {
                    violations.push(Violation {
                        path: path.display().to_string(),
                        line: number,
                        rule: "套话/欧化",
                        detail: (*cliche).to_string(),
                    });
                }
            }
        }
    }
    violations
}

fn gate_docs_style(root: &Path, verbose: bool) -> Result<i32, String> {
    let files = git_ls_files(root, &["*.md", "*.yml", "*.yaml", "*.rs"])?;
    let mut violations = Vec::new();
    for relative in files {
        if relative.starts_with(".specify/")
            || relative.starts_with("artifacts/")
            || relative.starts_with("research/")
        {
            // 证据与研究目录按“不可篡改证据”保留原貌（artifacts 为运行证据，
            // research 为研读证据），不参与现行文风门禁。
            continue;
        }
        let path = root.join(&relative);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                eprintln!("读取失败：{relative}（{err}）");
                continue;
            }
        };
        violations.extend(check_text(Path::new(&relative), &text));
    }
    if violations.is_empty() {
        println!("文档文风：无违规");
        return Ok(0);
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for violation in &violations {
        *counts.entry(violation.rule).or_insert(0) += 1;
    }
    let summary: Vec<String> = counts
        .iter()
        .map(|(rule, count)| format!("{rule} {count}"))
        .collect();
    eprintln!("文档文风违规：{}", summary.join("，"));
    let limit = if verbose { violations.len() } else { 40 };
    for violation in violations.iter().take(limit) {
        eprintln!(
            "  {}:{}: [{}] {}",
            violation.path, violation.line, violation.rule, violation.detail
        );
    }
    if limit < violations.len() {
        eprintln!("  ……其余 {} 处用 --verbose 查看", violations.len() - limit);
    }
    Ok(1)
}

fn inventory_diff(tracked: &[String], allowlist: &[&str]) -> InventoryDiff {
    let allowed: std::collections::BTreeSet<&str> = allowlist.iter().copied().collect();
    let tracked_set: std::collections::BTreeSet<&str> =
        tracked.iter().map(String::as_str).collect();
    let added = tracked
        .iter()
        .filter(|item| !allowed.contains(item.as_str()))
        .cloned()
        .collect();
    let stale = allowlist
        .iter()
        .filter(|item| !tracked_set.contains(**item))
        .map(|item| (*item).to_string())
        .collect();
    InventoryDiff { added, stale }
}

fn gate_python_inventory(root: &Path) -> Result<i32, String> {
    let tracked = git_ls_files(root, &["*.py"])?;
    let diff = inventory_diff(&tracked, PYTHON_ALLOWLIST);
    println!(
        "Python 脚本：跟踪 {} 个，台账 {} 个",
        tracked.len(),
        PYTHON_ALLOWLIST.len()
    );
    if diff.added.is_empty() && diff.stale.is_empty() {
        println!("迁移台账一致：没有新增 Python 脚本");
        return Ok(0);
    }
    for name in &diff.added {
        eprintln!("新增 Python 脚本未登记：{name}");
    }
    for name in &diff.stale {
        eprintln!("台账条目已不存在（请移除）：{name}");
    }
    Ok(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = repo_root();
    let (args, spec) = match ledger::parse_args(&root, &args) {
        Ok(value) => value,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "{message}");
            std::process::exit(2);
        }
    };
    let result = match args.first().map(String::as_str) {
        Some("eol") => gate_eol(&root, args.iter().any(|arg| arg == "--fix")),
        Some("docs-style") => gate_docs_style(&root, args.iter().any(|arg| arg == "--verbose")),
        Some("counts") => counts::gate_counts(&spec, args.iter().any(|arg| arg == "--json")),
        Some("frontend-budget") => {
            frontend_budget::gate_frontend_budget(&root, args.iter().any(|arg| arg == "--selftest"))
        }
        Some("coverage") => {
            let json_out = args
                .iter()
                .position(|arg| arg == "--json")
                .and_then(|index| args.get(index + 1))
                .map(String::as_str);
            coverage::gate_coverage(&root, json_out)
        }
        Some("i18n-po") => i18n_po::gate_i18n_po(&root, args.iter().any(|arg| arg == "--check")),
        Some("check-actions") => check_actions::gate_check_actions(
            &root,
            args.iter().any(|arg| arg == "--online"),
            args.iter().any(|arg| arg == "--update"),
        ),
        Some("check-release") => check_release::gate_check_release(&root, &args[1..]),
        Some("package-windows") => package_windows::gate_package_windows(&root, &args[1..]),
        Some("analyze-nfr204") => analyze_nfr204::gate_analyze_nfr204(&root, &args[1..]),
        Some("arch-check") => {
            arch_check::gate_arch_check(&root, args.iter().any(|arg| arg == "--verbose"))
        }
        Some("cache") => {
            let action = args.get(1).map(String::as_str).unwrap_or_default();
            cache::gate_cache(&root, action, args.iter().any(|arg| arg == "--apply"))
        }
        Some("clean") => clean::gate_clean(&root, &args[1..]),
        Some("record-deps") => record_deps::gate_record_deps(&root, &args[1..]),
        Some("setup-windows-llvm") => {
            setup_windows_llvm::gate_setup_windows_llvm(&root, &args[1..])
        }
        #[cfg(feature = "assets")]
        Some("brand-assets") => brand_assets::run(&root, &args[1..]),
        #[cfg(not(feature = "assets"))]
        Some("brand-assets") => {
            Err("brand-assets 需要 --features assets（image／ico／roxmltree）".to_string())
        }
        #[cfg(feature = "assets")]
        Some("subset-fonts") => subset_fonts::run(&root, &args[1..]),
        #[cfg(not(feature = "assets"))]
        Some("subset-fonts") => {
            Err("subset-fonts 需要 --features assets（fontcull／encoding_rs）".to_string())
        }
        Some("adr-limits") => {
            adr_limits::gate_adr_limits(&root, args.iter().any(|arg| arg == "--verbose"))
        }
        Some("knowing-first") => knowing_first::gate_knowing_first(&spec),
        Some("standards-baseline") => standards_baseline::gate_standards_baseline(
            &root,
            args.iter().any(|arg| arg == "--strict"),
        ),
        Some("traceability") => {
            traceability::gate_traceability(&spec, args.iter().any(|arg| arg == "--selftest"))
        }
        Some("ui-matrix") => ui_matrix::gate_ui_matrix(&root, &args[1..]),
        Some("workflows") => workflows::gate_workflows(&root),
        Some("tui-smoke") => tui_smoke::gate_tui_smoke(&root, &args[1..]),
        #[cfg(feature = "web-cdp")]
        Some("web-mobile-check") => web_mobile_check::run(&root, &args[1..]),
        #[cfg(not(feature = "web-cdp"))]
        Some("web-mobile-check") => {
            Err("web-mobile-check 需要 --features web-cdp（chromiumoxide）".to_string())
        }
        #[cfg(feature = "web-cdp")]
        Some("web-a11y-check") => web_a11y_check::run(&root, &args[1..]),
        #[cfg(not(feature = "web-cdp"))]
        Some("web-a11y-check") => {
            Err("web-a11y-check 需要 --features web-cdp（chromiumoxide）".to_string())
        }
        #[cfg(feature = "gui-probe")]
        Some("gui-probe") => gui_probe::run(&root, &args[1..]),
        #[cfg(not(feature = "gui-probe"))]
        Some("gui-probe") => {
            Err("gui-probe 需要 --features gui-probe（xcap/enigo/image）".to_string())
        }
        #[cfg(feature = "bench-measure")]
        Some("measure-resources") => measure_resources::gate_measure_resources(&root, &args[1..]),
        #[cfg(not(feature = "bench-measure"))]
        Some("measure-resources") => {
            Err("measure-resources 需要 --features bench-measure（sysinfo，ADR-121）".to_string())
        }
        #[cfg(feature = "bench-measure")]
        Some("run-baseline") => run_baseline::gate_run_baseline(&root, &args[1..]),
        #[cfg(feature = "bench-measure")]
        Some("measure-memory-pressure") => {
            measure_memory_pressure::gate_measure_memory_pressure(&root, &args[1..])
        }
        #[cfg(not(feature = "bench-measure"))]
        Some("measure-memory-pressure") => Err(
            "measure-memory-pressure 需要 --features bench-measure（sysinfo，ADR-121）".to_string(),
        ),
        #[cfg(feature = "bench-measure")]
        Some("measure-nfr-budgets") => {
            measure_nfr_budgets::gate_measure_nfr_budgets(&root, &args[1..])
        }
        #[cfg(not(feature = "bench-measure"))]
        Some("measure-nfr-budgets") => {
            Err("measure-nfr-budgets 需要 --features bench-measure（sysinfo，ADR-121）".to_string())
        }
        #[cfg(not(feature = "bench-measure"))]
        Some("run-baseline") => {
            Err("run-baseline 需要 --features bench-measure（sysinfo，ADR-121）".to_string())
        }
        #[cfg(feature = "web-smoke")]
        Some("web-smoke") => web_smoke::gate_web_smoke(&root, &args[1..]),
        #[cfg(not(feature = "web-smoke"))]
        Some("web-smoke") => {
            Err("web-smoke 需要 --features web-smoke（rustls 客户端，ADR-116）".to_string())
        }
        Some("smoke-sensenova") => smoke_sensenova::gate_smoke_sensenova(&root, &args[1..]),
        Some("pr-bench-gate") => pr_bench_gate::gate_pr_bench_gate(&root, &args[1..]),
        Some("python-inventory") => gate_python_inventory(&root),
        Some("toolchain-no-python") => toolchain_no_python::gate_toolchain_no_python(&root),
        Some("toolchain-llvm-only") => toolchain_llvm_only::gate_toolchain_llvm_only(&root),
        Some("cross-check") => cross_check::gate_cross_check(&root, &args[1..]),
        Some("e2e-scenarios") => e2e_scenarios::gate_e2e_scenarios(&root, &args[1..]),
        Some("coherence") => coherence::gate_coherence(&spec, &args[1..]),
        Some("code-scanning") => {
            let repo = args
                .iter()
                .position(|arg| arg == "--repo")
                .and_then(|index| args.get(index + 1))
                .map(String::as_str);
            code_scanning::gate_code_scanning(&root, repo)
        }
        _ => {
            eprintln!(
                "用法：whcode-xtask <eol [--fix]|docs-style [--verbose]|counts [--json]|coverage [--json <file>]|i18n-po [--check]|check-actions [--online|--update]|check-release <--dir <目录>> <--write|--tag <tag>> [--arch <amd64|arm64|freebsd-amd64>] [--record <路径>]|package-windows [--target <三元组>] [--out <目录>] [--verify] [--record <路径>]|analyze-nfr204 <timeseries.jsonl>|cache <report|prune> [--apply]|clean <--scope <target|temp|stray|script|local|cache|download|all>> [--apply] [--record] [--verbose]|record-deps [输出目录]|setup-windows-llvm [--print-env] [--selftest] [--cache-dir <目录>] [--rustup-toolchain <名>] [--rustup-target <目标>] [--mirror <前缀>]|adr-limits [--verbose]|knowing-first|standards-baseline [--strict]|traceability [--selftest]|workflows|python-inventory|toolchain-no-python|toolchain-llvm-only|frontend-budget [--selftest]|tui-smoke [--exe <路径>] [--json <路径>]|e2e-scenarios [--list|--run] [--scenario <名或目标>]|cross-check [<输出目录>]|coherence --phase pre|mid|end [--independent] [--strict]|coherence --ledger-check|coherence --selftest|measure-resources [--test <名称>]|run-baseline|measure-memory-pressure|measure-nfr-budgets [--only nfr201,nfr202] [--skip-build]|smoke-sensenova|pr-bench-gate [--rounds N] [--self-test]|toolchain-llvm-only"
            );
            std::process::exit(2);
        }
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "{message}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_detection_uses_first_8000_bytes() {
        assert!(is_binary(b"abc\0def"));
        let mut late = vec![b'a'; 9000];
        late[8500] = 0;
        assert!(!is_binary(&late), "8000 字节后的 NUL 不判二进制");
    }

    #[test]
    fn normalize_strips_bom_and_crlf() {
        let (output, crlf, bom) = normalize(b"\xef\xbb\xbfa\r\nb\r\n");
        assert_eq!(output, b"a\nb\n");
        assert!(crlf && bom);
        let (same, crlf, bom) = normalize(b"a\nb\n");
        assert_eq!(same, b"a\nb\n");
        assert!(!crlf && !bom);
    }

    #[test]
    fn docs_style_detects_each_rule() {
        let violations = check_text(
            Path::new("x.md"),
            "这是车道。\n中文\"引号\"。\n✅\n值得注意的是\n",
        );
        let rules: Vec<&str> = violations.iter().map(|item| item.rule).collect();
        assert!(rules.contains(&"禁用词"));
        assert!(rules.contains(&"中文直引号"));
        assert!(rules.contains(&"表情符号"));
        assert!(rules.contains(&"套话/欧化"));
    }

    #[test]
    fn docs_style_skips_fences_and_inline_code() {
        let text = "```\n车道\n```\n`车道`\n正文\n";
        let violations = check_text(Path::new("x.md"), text);
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn rust_only_checks_comment_lines() {
        let text = "fn main() { let _ = \"车道\"; }\n// 车道\n";
        let violations = check_text(Path::new("x.rs"), text);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].line, 2);
    }

    #[test]
    fn inventory_diff_reports_added_and_stale() {
        let tracked = vec!["a.py".to_string(), "c.py".to_string()];
        let diff = inventory_diff(&tracked, &["a.py", "b.py"]);
        assert_eq!(diff.added, vec!["c.py"]);
        assert_eq!(diff.stale, vec!["b.py"]);
    }
}
