//! 源码零上游产品名（品牌）字面量契约（G5-06／任务书 v5 §G5、T457／FR-828）。
//!
//! 自有 Rust 源代码与注释（`crates/**/*.rs`、`tests/**/*.rs` 及各自的 `Cargo.toml`）
//! 不得出现上游产品名（四种大小写变体：全大写、首字母大写、全小写、混合大小写）；
//! 一律按原大小写对应为 `whcode`／`WHCode`／`WHCODE`（2026-11-17 更名批次口径）。
//!
//! 历史文档（`docs/`、`CHANGELOG.md`、`research/`）、i18n 文案与外部基线文档产物名不在
//! 替换范围；三个功能性字面量（旧工作区目录禁令常量、外部参考克隆目录名、基线矩阵
//! 文档路径）按行登记豁免，理由写在本文件 `ALLOWLIST`，新增即失败。

use std::fs;
use std::path::{Path, PathBuf};

/// 扫描范围：自有 Rust 源码与测试及其清单文件。
const SCAN_ROOTS: &[&str] = &["crates", "tests"];

/// 命中判定的不区分大小写特征串（避免本文件出现被扫描的字面量本身）。
const FORBIDDEN: &str = concat!("zc", "ode");

/// 旧工作区目录禁令常量的行内特征（拼接书写，避免被本契约自身命中）。
const NEEDLE_LEGACY_DIR: &str = concat!("\".z", "code/\"");

/// 外部参考克隆目录名（清理永久豁免项）。
const NEEDLE_EXTERNAL_CLONE: &str = concat!("\"zc", "ode-src\"");

/// 基线矩阵文档产物路径（`docs/` 不在源码更名范围）。
const NEEDLE_MATRIX_DOC: &str = concat!("docs/matrices/zc", "ode4-ui-parity.md");

/// 004 规格目录名（`specs/` 下的既有目录标识，改名会破坏 `--spec` 解析与全部账本引用）。
const NEEDLE_SPEC_DIR: &str = concat!("004-zc", "ode420-full-alignment");

/// 基线矩阵文档产物路径的反引号形式（出现在生成注释里）。
const NEEDLE_MATRIX_DOC_QUOTED: &str = concat!("`zc", "ode4-ui-parity.md`");

/// 技能发现根兼容目录（上游工作区目录名）：改名会改变发现行为。
const NEEDLE_SKILL_ROOT: &str = concat!(".z", "code");
/// 技能发现根注记里的上游技能文档路径（研究来源，不是产品依赖）。
const NEEDLE_SKILL_CLI_DOC: &str = concat!("apps/z", "code-cli/docs/usage/08-skills.md");
/// z.H.033 发现根测试名（含兼容目录名）。
const NEEDLE_SKILL_TEST_NAME: &str = concat!(
    "scan_discovers_z",
    "code_and_agents_roots_with_z",
    "code_priority"
);
/// z.H.033 发现根测试夹具描述（验证兼容目录优先序）。
const NEEDLE_SKILL_FIXTURE_DESC: &str = concat!("来自 z", "code");
/// z.H.033 发现根测试夹具写入消息。
const NEEDLE_SKILL_FIXTURE_WRITE: &str = concat!("写 z", "code");

/// 行级豁免：`(相对路径, 行内特征子串, 理由)`。特征子串须在文件中逐字出现，
/// 豁免只覆盖包含该子串的行，不豁免整文件；理由缺失或子串未命中时测试失败。
const NEEDLE_REF_COMPARISON: &str = concat!("local/zc", "ode4-comparison");
const NEEDLE_REF_SRC: &str = concat!("local/zc", "ode-src");
const NEEDLE_REF_TEMP: &str = concat!("\"zc", "ode-ref\"");
const NEEDLE_REF_TEST_SRC: &str = concat!("root.join(\"zc", "ode-src\")");

const ALLOWLIST: &[(&str, &str, &str)] = &[
    (
        "crates/whcode-domain/src/i18n.rs",
        NEEDLE_LEGACY_DIR,
        "旧工作区目录禁令常量：该行为迁移期识别并拒绝旧目录残留配置的判定，改名会改变行为",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/clean.rs",
        NEEDLE_EXTERNAL_CLONE,
        "外部参考源码克隆目录名：清理永久豁免项，该克隆为真实存在的外部参考源码",
    ),
    (
        "tests/contract/test_whcode4_parity.rs",
        NEEDLE_MATRIX_DOC,
        "基线矩阵文档产物路径：`docs/` 不在源码更名范围",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/ui_matrix.rs",
        NEEDLE_MATRIX_DOC,
        "基线矩阵文档产物路径（常量值）：`docs/` 不在源码更名范围",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/ui_matrix.rs",
        NEEDLE_MATRIX_DOC_QUOTED,
        "基线矩阵文档产物路径（生成注释）：`docs/` 不在源码更名范围",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/ledger.rs",
        NEEDLE_SPEC_DIR,
        "004 规格目录标识：`specs/` 下的既有目录名，`--spec` 解析与全部账本引用依赖它，改名会破坏门禁",
    ),
    (
        "crates/whcode-app/src/skills.rs",
        NEEDLE_SKILL_ROOT,
        "技能发现根兼容目录（上游工作区目录）：字面量是真实目录名，改名会改变发现行为",
    ),
    (
        "crates/whcode-app/src/skills.rs",
        NEEDLE_SKILL_CLI_DOC,
        "上游技能目录契约文档路径（研究来源注记），不是产品依赖",
    ),
    (
        "crates/whcode-app/src/skills.rs",
        NEEDLE_SKILL_TEST_NAME,
        "z.H.033 发现根测试名（含兼容目录名）",
    ),
    (
        "crates/whcode-app/src/skills.rs",
        NEEDLE_SKILL_FIXTURE_DESC,
        "z.H.033 发现根测试夹具描述（验证兼容目录优先序）",
    ),
    (
        "crates/whcode-app/src/skills.rs",
        NEEDLE_SKILL_FIXTURE_WRITE,
        "z.H.033 发现根测试夹具写入消息",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/reference_baseline.rs",
        NEEDLE_REF_COMPARISON,
        "上游参照研究产物目录（ADR-131 §2.6 净室分层：原始抓取只落 local/，不入库）",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/reference_baseline.rs",
        NEEDLE_REF_SRC,
        "外部参考源码克隆目录名（清理永久豁免项；参照工装的默认上游路径）",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/reference_baseline.rs",
        NEEDLE_REF_TEMP,
        "参考工装单测的临时目录前缀，命名与上游基线目录保持一致",
    ),
    (
        "crates/whcode-dev/src/bin/xtask/reference_baseline.rs",
        NEEDLE_REF_TEST_SRC,
        "参考工装单测构造的上游克隆目录名（与实际外部参考克隆目录对齐）",
    ),
];

fn collect_files(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, extensions, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext))
        {
            out.push(path);
        }
    }
}

/// 返回 `(相对路径, 行号)` 形式的命中（行号从 1 开始）；豁免行不记入。
fn violations_in_text(path: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if !line.to_ascii_lowercase().contains(FORBIDDEN) {
            continue;
        }
        if ALLOWLIST
            .iter()
            .any(|(file, needle, _)| *file == path && line.contains(needle))
        {
            continue;
        }
        found.push(format!("{path}:{}", index + 1));
    }
    found
}

#[test]
fn source_has_no_upstream_brand_literal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests crate 必须有仓库根父目录");
    let mut files = Vec::new();
    for scan_root in SCAN_ROOTS {
        collect_files(&root.join(scan_root), &["rs", "toml"], &mut files);
    }
    let mut violations = Vec::new();
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let display = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string()
            .replace('\\', "/");
        violations.extend(violations_in_text(&display, &text));
    }
    assert!(
        violations.is_empty(),
        "源码仍含上游产品名字面量（G5-06）：\n{}",
        violations.join("\n")
    );
}

#[test]
fn allowlist_entries_all_exist_with_reasons() {
    for (file, needle, reason) in ALLOWLIST {
        assert!(!reason.is_empty(), "{file} 豁免必须写明理由");
        assert!(!needle.is_empty(), "{file} 豁免特征不得为空");
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("tests crate 必须有仓库根父目录")
            .join(file);
        let text = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            text.contains(needle),
            "豁免条目 {file} 的特征 `{needle}` 未在文件中找到（豁免已过期）"
        );
    }
}

#[test]
fn detector_flags_planted_brand_and_honors_allowlist() {
    let planted_text = format!(
        "//! 对照上游基线的语义\nconst A: &str = \"Z{}CODE\";\nconst B: &str = \".z{} /\";\nconst C: &str = \"whcode\";\n",
        "CODE", "code"
    );
    let planted = violations_in_text("crates/fixtures/planted.rs", &planted_text);
    assert_eq!(planted.len(), 2, "大写与含小写变体的品牌名必须都被检测到");

    let allowed = violations_in_text(
        "crates/whcode-domain/src/i18n.rs",
        concat!(
            "        const LEGACY_DIR: &str = \"",
            "\".z",
            "ode/\"",
            " // 禁令本身\n",
        ),
    );
    assert!(allowed.is_empty(), "已登记豁免的特征子串不得被计入违规");
}
