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
const STATES: [&str; 6] = ["已对齐", "部分", "缺", "有意差异", "不提供", "未知"];
const VALID_STATES: [&str; 5] = ["已对齐", "部分", "缺", "有意差异", "不提供"];
const SURFACE_STATES: [&str; 7] = [
    "已对齐",
    "部分",
    "缺",
    "有意差异",
    "未登记",
    "不适用",
    "不提供",
];
/// `不提供` 的闭集理由码（D-004-01，2026-12-22 批准）。
const NOT_PROVIDED_REASONS: [&str; 6] = [
    "native-gui-only",
    "security-boundary",
    "platform-scope",
    "supply-chain",
    "cloud-required",
    "superseded",
];
const UI_GROUPS: [&str; 7] = [
    "工作区外壳",
    "对话区",
    "Composer",
    "任务侧栏",
    "设置",
    "预览",
    "引导／分享／移动",
];

const LICENSE_CATEGORIES: [&str; 4] =
    ["铁律与平台约束", "硬件必需", "无障碍与国际化", "经用户批准"];
const LICENSE_DIMENSIONS: [&str; 6] = ["面级", "L1", "L2", "L3", "L4", "L5"];

/// schema v2（D-004-01）：面级处置闭集。
const DISPOSITIONS: [&str; 4] = ["对齐", "删除", "转底层支持", "有意差异"];

#[derive(Debug)]
struct Row {
    domain: String,
    surface: String,
    alignment: String,
    ends: [String; 4],
    license: String,
    batch: String,
    target: String,
    review: String,
    disposition: String,
}

#[derive(Debug)]
struct License {
    id: String,
    surface: String,
    dimension: String,
    category: String,
    difference: String,
    basis: String,
    cost: String,
    bearer: String,
    review: String,
    expiry: String,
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
    let trimmed = line.trim().trim_matches('|');
    // 按 `|` 切列，但跳过转义列分隔符 `\|`（锚点里的 `\|` 不应拆开列）。
    let bytes = trimmed.as_bytes();
    let mut out: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            out.push(&trimmed[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    out.push(&trimmed[start..]);
    out.into_iter().map(str::trim).collect()
}

fn parse_rows(section_text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in section_text.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let parts = cells(line);
        if parts.len() < 14 {
            continue;
        }
        if parts[0] == "域" || parts[0].starts_with("---") {
            continue;
        }
        rows.push(Row {
            domain: parts[0].to_string(),
            surface: parts[1].to_string(),
            alignment: parts[3].to_string(),
            ends: [
                parts[4].to_string(),
                parts[5].to_string(),
                parts[6].to_string(),
                parts[7].to_string(),
            ],
            license: parts[9].to_string(),
            batch: parts[10].to_string(),
            target: parts[11].to_string(),
            review: parts[12].to_string(),
            disposition: parts[13].to_string(),
        });
    }
    rows
}

fn not_provided_reason(target: &str) -> Option<&str> {
    let rest = target.split_once("理由码：")?.1.trim_start();
    let end = rest
        .find(|character: char| {
            !(character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
        })
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

fn validate_not_provided(row: &Row, failures: &mut Vec<String>) {
    match not_provided_reason(&row.target) {
        None => failures.push(format!(
            "{} / {}：不提供缺少理由码",
            row.domain, row.surface
        )),
        Some(code) if !NOT_PROVIDED_REASONS.contains(&code) => failures.push(format!(
            "{} / {}：不提供理由码不在闭集 {code}",
            row.domain, row.surface
        )),
        Some(_) => {}
    }
    if !row.target.contains("批准：") {
        failures.push(format!(
            "{} / {}：不提供缺少批准编号",
            row.domain, row.surface
        ));
    }
    if row.review.is_empty() {
        failures.push(format!(
            "{} / {}：不提供缺少复审触发",
            row.domain, row.surface
        ));
    }
}

fn validate(row: &Row) -> Vec<String> {
    let mut failures = Vec::new();
    if !VALID_STATES.contains(&row.alignment.as_str()) {
        failures.push(format!(
            "{} / {}：对齐状态非法 {}",
            row.domain, row.surface, row.alignment
        ));
        return failures;
    }
    if !DISPOSITIONS.contains(&row.disposition.as_str()) {
        failures.push(format!(
            "{} / {}：处置非法 {}",
            row.domain, row.surface, row.disposition
        ));
    }
    let not_provided = row.alignment == "不提供" || row.ends.iter().any(|end| end == "不提供");
    if not_provided && !matches!(row.disposition.as_str(), "删除" | "转底层支持") {
        failures.push(format!(
            "{} / {}：不提供的处置必须为删除或转底层支持，当前 {}",
            row.domain, row.surface, row.disposition
        ));
    }
    match row.alignment.as_str() {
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
        "不提供" => validate_not_provided(row, &mut failures),
        _ => failures.push(format!("{} / {}：状态未处理", row.domain, row.surface)),
    }
    let mut needs_batch = false;
    let mut has_license = false;
    for state in &row.ends {
        if !SURFACE_STATES.contains(&state.as_str()) {
            failures.push(format!(
                "{} / {}：端状态非法 {}",
                row.domain, row.surface, state
            ));
            continue;
        }
        match state.as_str() {
            "部分" | "未登记" => needs_batch = true,
            "缺" => {
                if !row.target.contains("FR-") {
                    failures.push(format!(
                        "{} / {}：端缺状态缺目标 FR",
                        row.domain, row.surface
                    ));
                }
            }
            "有意差异" => has_license = true,
            "不提供" if not_provided_reason(&row.target).is_none() => failures.push(format!(
                "{} / {}：端不提供缺理由码",
                row.domain, row.surface
            )),
            _ => {}
        }
    }
    if needs_batch && row.batch == "无" {
        failures.push(format!("{} / {}：端状态缺批次号", row.domain, row.surface));
    }
    if !needs_batch && row.batch != "无" {
        failures.push(format!(
            "{} / {}：批次号无对应端状态",
            row.domain, row.surface
        ));
    }
    if has_license && row.license == "无" {
        failures.push(format!(
            "{} / {}：端有意差异缺许可证",
            row.domain, row.surface
        ));
    }
    failures
}

fn license_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/matrices/ui-difference-licenses.md")
}

fn license_text() -> String {
    std::fs::read_to_string(license_path()).expect("差异许可证登记表必须存在")
}

fn parse_licenses(text: &str) -> Vec<License> {
    let mut licenses = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("| LIC-") {
            continue;
        }
        let parts = cells(line);
        if parts.len() < 10 {
            continue;
        }
        licenses.push(License {
            id: parts[0].to_string(),
            surface: parts[1].to_string(),
            dimension: parts[2].to_string(),
            category: parts[3].to_string(),
            difference: parts[4].to_string(),
            basis: parts[5].to_string(),
            cost: parts[6].to_string(),
            bearer: parts[7].to_string(),
            review: parts[8].to_string(),
            expiry: parts[9].to_string(),
        });
    }
    licenses
}

fn validate_license(license: &License) -> Vec<String> {
    let mut failures = Vec::new();
    let valid_id = license
        .id
        .strip_prefix("LIC-")
        .is_some_and(|number| number.len() == 3 && number.chars().all(|c| c.is_ascii_digit()));
    if !valid_id {
        failures.push(format!("{}：编号非法", license.id));
    }
    if !LICENSE_DIMENSIONS.contains(&license.dimension.as_str()) {
        failures.push(format!("{}：维度非法 {}", license.id, license.dimension));
    }
    if !LICENSE_CATEGORIES.contains(&license.category.as_str()) {
        failures.push(format!("{}：类别非法 {}", license.id, license.category));
    }
    for (name, value) in [
        ("面", &license.surface),
        ("差异", &license.difference),
        ("依据", &license.basis),
        ("代价", &license.cost),
        ("承担者", &license.bearer),
        ("复审触发", &license.review),
        ("失效条件", &license.expiry),
    ] {
        if value.trim().is_empty() {
            failures.push(format!("{}：缺少{}", license.id, name));
        }
    }
    if !(license.basis.contains("ADR-")
        || license.basis.contains("NFR-")
        || license.basis.contains("标准")
        || license.basis.contains("用户"))
    {
        failures.push(format!("{}：依据不可定位", license.id));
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
        // `未知` 不是合法状态；`不提供` 是 D-004-01 新增态，在 P1 逐面批准前允许为空。
        if state == "未知" || state == "不提供" {
            continue;
        }
        assert!(
            rows.iter().any(|row| row.alignment == state),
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
        alignment: "缺".to_string(),
        ends: Default::default(),
        license: "无".to_string(),
        batch: "无".to_string(),
        target: "后续再说".to_string(),
        review: String::new(),
        disposition: "对齐".to_string(),
    };
    missing_fr.ends = [
        "缺".to_string(),
        "缺".to_string(),
        "缺".to_string(),
        "缺".to_string(),
    ];
    assert!(!validate(&missing_fr).is_empty(), "缺状态无 FR 必须失败");

    missing_fr.alignment = "有意差异".to_string();
    missing_fr.disposition = "有意差异".to_string();
    assert!(!validate(&missing_fr).is_empty(), "有意差异缺理由必须失败");

    let bad_state = Row {
        domain: "A 核心循环".to_string(),
        surface: "turn".to_string(),
        alignment: "差不多".to_string(),
        ends: [
            "已对齐".to_string(),
            "已对齐".to_string(),
            "已对齐".to_string(),
            "已对齐".to_string(),
        ],
        license: "无".to_string(),
        batch: "无".to_string(),
        target: "FR-810".to_string(),
        review: "上游变化".to_string(),
        disposition: "对齐".to_string(),
    };
    assert!(!validate(&bad_state).is_empty(), "非法状态必须失败");

    let ok = Row {
        domain: "M 前端".to_string(),
        surface: "命令面板".to_string(),
        alignment: "缺".to_string(),
        ends: [
            "不适用".to_string(),
            "不适用".to_string(),
            "缺".to_string(),
            "不适用".to_string(),
        ],
        license: "无".to_string(),
        batch: "无".to_string(),
        target: "FR-815／T444／Check 516".to_string(),
        review: "命令注册表变化".to_string(),
        disposition: "对齐".to_string(),
    };
    assert!(validate(&ok).is_empty(), "完整行不应失败");

    let mut not_provided = Row {
        domain: "M 前端".to_string(),
        surface: "内嵌浏览器".to_string(),
        alignment: "不提供".to_string(),
        ends: [
            "不适用".to_string(),
            "不适用".to_string(),
            "不适用".to_string(),
            "不适用".to_string(),
        ],
        license: "无".to_string(),
        batch: "无".to_string(),
        target: String::new(),
        review: "ADR-026 修订".to_string(),
        disposition: "删除".to_string(),
    };
    assert!(
        !validate(&not_provided).is_empty(),
        "不提供缺理由码与批准编号必须失败"
    );

    not_provided.target = "理由码：native-gui-only；批准：2026-12-22 D-004-01".to_string();
    assert!(validate(&not_provided).is_empty(), "完整不提供行不应失败");

    not_provided.target = "理由码：made-up；批准：2026-12-22 D-004-01".to_string();
    assert!(!validate(&not_provided).is_empty(), "闭集外理由码必须失败");
}

fn sample_license() -> License {
    License {
        id: "LIC-900".to_string(),
        surface: "面".to_string(),
        dimension: "面级".to_string(),
        category: "经用户批准".to_string(),
        difference: "差异".to_string(),
        basis: "ADR-131".to_string(),
        cost: "代价".to_string(),
        bearer: "承担者".to_string(),
        review: "复审".to_string(),
        expiry: "失效".to_string(),
    }
}

#[test]
fn license_registry_rows_are_complete() {
    let text = license_text();
    let licenses = parse_licenses(&text);
    assert!(!licenses.is_empty(), "许可证登记表不能为空");
    let mut ids = BTreeSet::new();
    let mut failures = Vec::new();
    for license in &licenses {
        if !ids.insert(license.id.clone()) {
            failures.push(format!("{}：编号重复", license.id));
        }
        failures.extend(validate_license(license));
    }
    assert!(failures.is_empty(), "许可证不完整：{}", failures.join("；"));
}

#[test]
fn every_registered_difference_has_a_license() {
    let text = matrix_text();
    let rows = parse_rows(section(&text, "## 1. 域级矩阵", "## 2. UI 七组表面"));
    let licenses = parse_licenses(&license_text());
    let licensed: BTreeSet<&str> = licenses
        .iter()
        .map(|license| license.surface.as_str())
        .collect();
    let mut failures = Vec::new();
    for row in &rows {
        let needs_license = row.alignment == "有意差异"
            || row.ends.iter().any(|state| state == "有意差异")
            || row.target.contains("登记不排期");
        if needs_license && !licensed.contains(row.surface.as_str()) {
            failures.push(format!("{} / {}：无许可证", row.domain, row.surface));
        }
    }
    assert!(failures.is_empty(), "差异无许可证：{}", failures.join("；"));
}

#[test]
fn license_validator_rejects_incomplete_entries() {
    let ok = sample_license();
    assert!(validate_license(&ok).is_empty(), "完整许可证不应失败");

    let mut bad_category = sample_license();
    bad_category.category = "最佳实践".to_string();
    assert!(
        !validate_license(&bad_category).is_empty(),
        "非法类别必须失败"
    );

    let mut missing_review = sample_license();
    missing_review.review = String::new();
    assert!(
        !validate_license(&missing_review).is_empty(),
        "缺复审触发必须失败"
    );

    let mut unlocatable = sample_license();
    unlocatable.basis = "铁律".to_string();
    assert!(
        !validate_license(&unlocatable).is_empty(),
        "依据不可定位必须失败"
    );
}
