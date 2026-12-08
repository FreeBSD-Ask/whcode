//! 基线 4.2.0 对等矩阵结构契约（T438／FR-809／ADR-105／ADR-123）。
//!
//! 只校验矩阵的**结构**：基线锚点、域覆盖、状态枚举、`缺` 必有目标 FR、
//! `有意差异` 必有差异／代价／承担者与复审触发、UI 七组齐全。
//! 不校验“对齐是否真实成立”——那由各面的行为测试、预算与 Check 承担。
//!
//! 矩阵基线随 ADR-123 升到 4.2.0，结构校验规则不变。

use std::collections::BTreeSet;
use std::path::PathBuf;

const BASELINE: &str = "82a618d43999f50b22115cfba5d602ec2c6b9e8b";
const STATES: [&str; 5] = ["已对齐", "部分", "缺", "有意差异", "未知"];
const VALID_STATES: [&str; 4] = ["已对齐", "部分", "缺", "有意差异"];
const UI_GROUPS: [&str; 7] = [
    "工作区外壳",
    "对话区",
    "Composer",
    "任务侧栏",
    "设置",
    "预览",
    "引导／分享／移动",
];

#[derive(Debug)]
struct Row {
    domain: String,
    surface: String,
    state: String,
    target: String,
    review: String,
}

fn matrix_path() -> PathBuf {
    // 文档产物名不在源码更名范围（`docs/` 保留基线矩阵原名），此处为外部基线路径引用。
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/matrices/zcode4-ui-parity.md")
}

fn matrix_text() -> String {
    std::fs::read_to_string(matrix_path()).expect("对等矩阵必须存在")
}

fn section<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let begin = text.find(start).expect("矩阵缺少章节");
    let rest = &text[begin..];
    let stop = rest.find(end).expect("矩阵章节缺少结束锚点");
    &rest[..stop]
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn parse_rows(section_text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in section_text.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let parts = cells(line);
        if parts.len() < 7 {
            continue;
        }
        if parts[0] == "域" || parts[0].starts_with("---") {
            continue;
        }
        rows.push(Row {
            domain: parts[0].to_string(),
            surface: parts[1].to_string(),
            state: parts[4].to_string(),
            target: parts[5].to_string(),
            review: parts[6].to_string(),
        });
    }
    rows
}

fn validate(row: &Row) -> Vec<String> {
    let mut failures = Vec::new();
    if !VALID_STATES.contains(&row.state.as_str()) {
        failures.push(format!(
            "{} / {}：状态非法 {}",
            row.domain, row.surface, row.state
        ));
        return failures;
    }
    match row.state.as_str() {
        "已对齐" => {}
        "部分" => {
            if !row.target.contains("FR-") && !row.target.contains('T') {
                failures.push(format!(
                    "{} / {}：部分状态缺目标 FR 或任务",
                    row.domain, row.surface
                ));
            }
        }
        "缺" => {
            if !row.target.contains("FR-") {
                failures.push(format!(
                    "{} / {}：缺状态必须有目标 FR",
                    row.domain, row.surface
                ));
            }
        }
        "有意差异" => {
            for needle in ["差异", "代价", "承担者"] {
                if !row.target.contains(needle) {
                    failures.push(format!(
                        "{} / {}：有意差异缺少{}",
                        row.domain, row.surface, needle
                    ));
                }
            }
            if row.review.is_empty() {
                failures.push(format!(
                    "{} / {}：有意差异缺少复审触发",
                    row.domain, row.surface
                ));
            }
        }
        _ => failures.push(format!("{} / {}：状态未处理", row.domain, row.surface)),
    }
    failures
}

#[test]
fn matrix_declares_baseline_and_domains() {
    let text = matrix_text();
    assert!(text.contains(BASELINE), "矩阵必须写入基线 commit");
    assert!(text.contains("4.2.0"), "矩阵头必须写 4.2.0 基线版本");
    let rows = parse_rows(section(&text, "## 1. 域级矩阵", "## 2. UI 七组表面"));
    assert!(rows.len() >= 60, "域级矩阵行数不足：{}", rows.len());
    let domains: BTreeSet<char> = rows
        .iter()
        .filter_map(|row| row.domain.chars().next())
        .collect();
    for expected in 'A'..='P' {
        assert!(domains.contains(&expected), "缺少域 {expected}");
    }
    for state in STATES {
        if state == "未知" {
            continue;
        }
        assert!(
            rows.iter().any(|row| row.state == state),
            "状态 {state} 没有任何行"
        );
    }
}

#[test]
fn matrix_rows_are_complete() {
    let text = matrix_text();
    let rows = parse_rows(section(&text, "## 1. 域级矩阵", "## 2. UI 七组表面"));
    let mut failures = Vec::new();
    for row in &rows {
        failures.extend(validate(row));
    }
    assert!(failures.is_empty(), "矩阵行不完整：{}", failures.join("；"));
}

#[test]
fn ui_groups_are_complete() {
    let text = matrix_text();
    let section_text = section(&text, "## 2. UI 七组表面", "## 3. 统计");
    for group in UI_GROUPS {
        assert!(
            section_text.contains(&format!("| {group} |")),
            "UI 组缺失：{group}"
        );
    }
}

#[test]
fn validator_rejects_incomplete_rows() {
    let mut missing_fr = Row {
        domain: "M 前端".to_string(),
        surface: "命令面板".to_string(),
        state: "缺".to_string(),
        target: "后续再说".to_string(),
        review: String::new(),
    };
    assert!(!validate(&missing_fr).is_empty(), "缺状态无 FR 必须失败");

    missing_fr.state = "有意差异".to_string();
    assert!(!validate(&missing_fr).is_empty(), "有意差异缺理由必须失败");

    let bad_state = Row {
        domain: "A 核心循环".to_string(),
        surface: "turn".to_string(),
        state: "差不多".to_string(),
        target: "FR-810".to_string(),
        review: "上游变化".to_string(),
    };
    assert!(!validate(&bad_state).is_empty(), "非法状态必须失败");

    let ok = Row {
        domain: "M 前端".to_string(),
        surface: "命令面板".to_string(),
        state: "缺".to_string(),
        target: "FR-815／T444／Check 516".to_string(),
        review: "命令注册表变化".to_string(),
    };
    assert!(validate(&ok).is_empty(), "完整行不应失败");
}
