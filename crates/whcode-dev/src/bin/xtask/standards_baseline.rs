//! `standards-baseline` 门禁：`docs/guides/standards-baseline.md` 结构检查（ADR-072／FR-779）。
//!
//! 等价目标：`.github/scripts/check-standards-baseline.py`。默认模式检查六列表头、六字段、
//! 判定取值与停用登记条数；`--strict` 另查已停用对象在指南／矩阵／AGENTS 中的裸引用。

use std::path::Path;

const REQUIRED_COLUMNS: [&str; 6] = [
    "编号／名称",
    "现行版本",
    "状态",
    "本仓判定",
    "本地映射锚点",
    "复审触发",
];
const LEGAL_VERDICTS: [&str; 6] = [
    "已覆盖",
    "部分覆盖",
    "缺口",
    "有意偏离",
    "不适用",
    "停用引用锚点",
];
const RETIRED_SECTION: &str = "## 已停用与负向事实登记";
const MIN_RETIRED_ROWS: usize = 3;
const STRICT_TOKENS: [&str; 6] = [
    "IEEE 1016",
    "IEEE 730",
    "IEEE 828",
    "12207:2017",
    "MISRA Rust",
    "25000.51-2019",
];
const STRICT_ANNOTATIONS: [&str; 6] = [
    "停用",
    "Inactive-Reserved",
    "已撤销",
    "已并入",
    "不存在",
    "误记",
];

fn cells(row: &str) -> Vec<&str> {
    row.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn table_rows<'a>(lines: &'a [&'a str], section: &str) -> Vec<&'a str> {
    let mut rows = Vec::new();
    let mut inside = false;
    for line in lines {
        let stripped = line.trim();
        if stripped.starts_with("## ") {
            inside = stripped.starts_with(section);
            continue;
        }
        if !inside || !stripped.starts_with('|') {
            continue;
        }
        let values = cells(stripped);
        if values.iter().all(|cell| {
            cell.chars()
                .all(|character| matches!(character, '-' | ':' | ' '))
        }) {
            continue;
        }
        if values.iter().any(|cell| {
            REQUIRED_COLUMNS
                .iter()
                .any(|required| cell.contains(required))
        }) {
            continue;
        }
        rows.push(stripped);
    }
    rows
}

fn check_baseline(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    if !text.contains("## 基线登记") {
        problems.push("缺少“## 基线登记”节".to_string());
    }
    if !text.contains(RETIRED_SECTION) {
        problems.push(format!("缺少“{RETIRED_SECTION}”节"));
    }
    let rows = table_rows(&lines, "## 基线登记");
    if rows.is_empty() {
        problems.push("“基线登记”表没有数据行".to_string());
    }
    for row in rows {
        let values = cells(row);
        if values.len() < 6 || values[..6].iter().any(|cell| cell.is_empty()) {
            let preview: String = row.chars().take(60).collect();
            problems.push(format!("登记行六字段不齐全：{preview}……"));
            continue;
        }
        let verdict = values[3];
        if !LEGAL_VERDICTS
            .iter()
            .any(|legal| verdict.starts_with(legal))
        {
            let preview: String = verdict.chars().take(20).collect();
            problems.push(format!(
                "判定取值不合法（{preview}……）：须以 {} 之一开头",
                LEGAL_VERDICTS.join("／")
            ));
        }
    }
    let retired = table_rows(&lines, RETIRED_SECTION);
    if retired.len() < MIN_RETIRED_ROWS {
        problems.push(format!(
            "“已停用与负向事实登记”少于 {MIN_RETIRED_ROWS} 条（当前 {}）",
            retired.len()
        ));
    }
    problems
}

fn check_strict(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut targets: Vec<std::path::PathBuf> = Vec::new();
    for directory in ["docs/guides", "docs/matrices"] {
        if let Ok(entries) = std::fs::read_dir(root.join(directory)) {
            let mut paths: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
                .collect();
            paths.sort();
            targets.extend(paths);
        }
    }
    let agents = root.join("AGENTS.md");
    if agents.is_file() {
        targets.push(agents);
    }
    for path in targets {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (index, line) in text.lines().enumerate() {
            for token in STRICT_TOKENS {
                if !line.contains(token) {
                    continue;
                }
                if !STRICT_ANNOTATIONS
                    .iter()
                    .any(|annotation| line.contains(annotation))
                {
                    problems.push(format!(
                        "{relative}:{}: 已停用对象“{token}”裸引用，同一行须带停用／状态注记（见 standards-baseline.md 规则节）",
                        index + 1
                    ));
                }
            }
        }
    }
    problems
}

pub(crate) fn gate_standards_baseline(root: &Path, strict: bool) -> Result<i32, String> {
    let path = root.join("docs/guides/standards-baseline.md");
    let text = std::fs::read_to_string(&path).map_err(|err| {
        format!(
            "FAIL: {} 不存在（{err}）",
            path.strip_prefix(root).unwrap_or(&path).display()
        )
    })?;
    let mut problems = check_baseline(&text);
    if strict {
        problems.extend(check_strict(root));
    }
    if problems.is_empty() {
        println!(
            "标准基线门禁通过（{}）",
            if strict { "默认＋strict" } else { "默认" }
        );
        Ok(0)
    } else {
        for problem in &problems {
            println!("FAIL: {problem}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "## 基线登记\n| 编号／名称 | 现行版本 | 状态 | 本仓判定 | 本地映射锚点 | 复审触发 |\n|---|---|---|---|---|---|\n| ISO 1 | 2020 | 现行 | 已覆盖 | docs/a.md | 换版 |\n## 已停用与负向事实登记\n| 对象 | 状态 |\n|---|---|\n| A | 停用 |\n| B | 停用 |\n| C | 停用 |\n";

    #[test]
    fn valid_baseline_passes() {
        assert!(
            check_baseline(VALID).is_empty(),
            "{:?}",
            check_baseline(VALID)
        );
    }

    #[test]
    fn missing_fields_fail() {
        let text = VALID.replace(
            "| ISO 1 | 2020 | 现行 | 已覆盖 | docs/a.md | 换版 |",
            "| ISO 1 | 2020 | 现行 | 已覆盖 | docs/a.md |",
        );
        assert!(!check_baseline(&text).is_empty());
    }

    #[test]
    fn illegal_verdict_fails() {
        let text = VALID.replace("| 已覆盖 |", "| 大概覆盖 |");
        assert!(!check_baseline(&text).is_empty());
    }

    #[test]
    fn too_few_retired_rows_fail() {
        let text = "## 基线登记\n| 编号／名称 | 现行版本 | 状态 | 本仓判定 | 本地映射锚点 | 复审触发 |\n|---|---|---|---|---|---|\n| A | 1 | 现行 | 已覆盖 | a | b |\n## 已停用与负向事实登记\n| A | 停用 |\n";
        assert!(!check_baseline(text).is_empty());
    }

    #[test]
    fn strict_requires_same_line_annotation() {
        let root = whcode_dev::testing::temp_dir_path("whcode-std").expect("创建临时目录");
        let guides = root.join("docs/guides");
        let matrices = root.join("docs/matrices");
        std::fs::create_dir_all(&guides).expect("guides");
        std::fs::create_dir_all(&matrices).expect("matrices");
        std::fs::write(guides.join("x.md"), "IEEE 1016 裸引用\n").expect("write");
        let problems = check_strict(&root);
        assert!(!problems.is_empty());
        std::fs::write(guides.join("x.md"), "IEEE 1016（停用）\n").expect("write");
        assert!(check_strict(&root).is_empty());
        let _cleanup = std::fs::remove_dir_all(&root);
    }
}
