//! 数据库工具链零 Python 契约（任务书 v3.1 TB-03）。
//!
//! 扫描活代码范围：数据库工具链不得出现 Python DuckDB 驱动、pip 安装或 `duckdb==`
//! 依赖。历史存档（`docs/adr/`、`CHANGELOG.md`、`research/`、`local/`、`vendor/`、
//! `target/`）不在扫描范围，避免改写历史证据。
//!
//! 非数据库门禁 Python（traceability、check_counts 等）不在本条约束内，前提是它们
//! 不读写 DuckDB；本测试只按 DuckDB 依赖特征判定，不按文件名或语言判定。

use std::fs;
use std::path::{Path, PathBuf};

/// 出现即视为 Python 侧数据库工具链残留的特征串。
const FORBIDDEN: &[&str] = &["import duckdb", "duckdb.connect", "duckdb=="];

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

fn violations_in_text(path: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        for needle in FORBIDDEN {
            if lower.contains(needle) {
                found.push(format!("{path}:{}: 命中 {needle}", index + 1));
            }
        }
        if lower.contains("pip install") && lower.contains("duckdb") {
            found.push(format!("{path}:{}: pip 安装 duckdb", index + 1));
        }
    }
    found
}

#[test]
fn db_toolchain_has_no_python_duckdb() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests crate 必须有仓库根父目录");
    let mut files = Vec::new();
    collect_files(&root.join(".github/scripts"), &["py"], &mut files);
    collect_files(
        &root.join(".github/workflows"),
        &["yml", "yaml"],
        &mut files,
    );
    collect_files(&root.join("docs/guides"), &["md"], &mut files);
    let requirements = root.join("requirements-dev.txt");
    if requirements.is_file() {
        files.push(requirements);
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
            .to_string();
        violations.extend(violations_in_text(&display, &text));
    }

    assert!(
        violations.is_empty(),
        "数据库工具链仍含 Python DuckDB 依赖（TB-03）：\n{}",
        violations.join("\n")
    );
}

#[test]
fn detector_flags_planted_python_duckdb() {
    let found = violations_in_text(
        "fixture.py",
        "import duckdb\nconn = duckdb.connect('whcode.duckdb')\n",
    );
    assert_eq!(found.len(), 2, "植入的两处 DuckDB 调用必须被检测到");

    let pip = violations_in_text(
        "workflow.yml",
        "run: python -m pip install --disable-pip-version-check duckdb==2.0.1\n",
    );
    assert!(!pip.is_empty(), "pip 安装 DuckDB 必须被检测到");

    let clean = violations_in_text("ok.py", "import subprocess\nprint('ok')\n");
    assert!(clean.is_empty(), "无 DuckDB 依赖的脚本不得误报");
}
