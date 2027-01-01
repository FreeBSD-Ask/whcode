//! UI 面登记表校验、迁移与生成（T482／FR-851／ADR-131）。
//!
//! 单一事实源：`docs/matrices/ui-surface-registry.toml`。子命令：
//! - `ui-matrix check`：校验字段、状态闭集与伴随字段（许可证／批次号／目标 FR）；
//! - `ui-matrix migrate [--apply]`：把 v1 两份 markdown 表格迁为登记表；
//! - `ui-matrix generate [--apply]`：从登记表生成两份 markdown 视图与统计。
//!
//! 生成视图用 `<!-- ui-matrix:begin -->`／`<!-- ui-matrix:end -->` 标记包围，
//! 标记之外的正文保持手写，不被覆盖。

use crate::coherence::{Table, TomlParser, TomlValue};
use std::collections::BTreeSet;
use std::path::Path;

const REGISTRY_PATH: &str = "docs/matrices/ui-surface-registry.toml";
const PARITY_MATRIX_PATH: &str = "docs/matrices/zcode4-ui-parity.md";
const FEATURE_MATRIX_PATH: &str = "docs/matrices/feature-parity.md";
const LICENSE_PATH: &str = "docs/matrices/ui-difference-licenses.md";
const BASELINE: &str = "82a618d43999f50b22115cfba5d602ec2c6b9e8b";
const MIGRATION_BATCH: &str = "B-V7-MIGRATE";

const ENDS: [&str; 4] = ["cui", "tui", "gui", "web"];
const SURFACE_STATES: [&str; 7] = [
    "已对齐",
    "部分",
    "缺",
    "有意差异",
    "未登记",
    "不适用",
    "不提供",
];
const ALIGNMENT_STATES: [&str; 5] = ["已对齐", "部分", "缺", "有意差异", "不提供"];
const DISPOSITIONS: [&str; 4] = ["对齐", "删除", "转底层支持", "有意差异"];
const NOT_PROVIDED_REASONS: [&str; 6] = [
    "native-gui-only",
    "security-boundary",
    "platform-scope",
    "supply-chain",
    "cloud-required",
    "superseded",
];
const CAPABILITY_STATES: [&str; 4] = ["已实现", "已排除", "预留", "不提供"];

const TABLE_BEGIN: &str = "<!-- ui-matrix:begin -->";
const TABLE_END: &str = "<!-- ui-matrix:end -->";
const STATS_BEGIN: &str = "<!-- ui-matrix:stats:begin -->";
const STATS_END: &str = "<!-- ui-matrix:stats:end -->";

#[derive(Debug, Clone)]
struct Surface {
    id: String,
    domain: String,
    name: String,
    upstream_evidence: String,
    alignment: String,
    applies: Vec<String>,
    end_states: [String; 4],
    anchors: [String; 4],
    license: String,
    batch: String,
    target: String,
    review: String,
    disposition: String,
    not_provided_reason: String,
    approval: String,
}

#[derive(Debug, Clone)]
struct Capability {
    id: String,
    category: String,
    effect: String,
    end_states: [String; 4],
    reason: String,
}

pub(crate) fn gate_ui_matrix(root: &Path, args: &[String]) -> Result<i32, String> {
    match args.first().map(String::as_str).unwrap_or("check") {
        "check" => check(root).map(|()| 0),
        "migrate" => migrate(root, args.iter().any(|arg| arg == "--apply")).map(|()| 0),
        "generate" => generate(root, args.iter().any(|arg| arg == "--apply")).map(|()| 0),
        other => Err(format!(
            "未知 ui-matrix 子命令：{other}（可用 check／migrate／generate）"
        )),
    }
}

fn read(root: &Path, relative: &str) -> Result<String, String> {
    std::fs::read_to_string(root.join(relative))
        .map_err(|err| format!("读取 {relative} 失败：{err}"))
}

fn string_field(table: &Table, key: &str) -> String {
    table
        .get(key)
        .and_then(TomlValue::as_str)
        .unwrap_or_default()
        .to_string()
}

fn array_field(table: &Table, key: &str) -> Vec<String> {
    table
        .get(key)
        .and_then(TomlValue::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(TomlValue::as_str)
                .map(|value| value.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn end_states(table: &Table) -> [String; 4] {
    ENDS.map(|end| string_field(table, end))
}

fn end_anchors(table: &Table) -> [String; 4] {
    ENDS.map(|end| string_field(table, &format!("{end}_anchor")))
}

fn load_registry(root: &Path) -> Result<(Vec<Surface>, Vec<Capability>), String> {
    let text = read(root, REGISTRY_PATH)?;
    let doc = TomlParser::new(&text)
        .parse()
        .map_err(|err| format!("{REGISTRY_PATH} 解析失败：{err}"))?;
    match doc.scalars.get("schema_version") {
        Some(TomlValue::Int(1) | TomlValue::Int(2)) => {}
        Some(_) => {
            return Err(format!(
                "{REGISTRY_PATH} 的 schema_version 必须为 1 或 2（schema v2 增 disposition／不提供理由码，D-004-01）"
            ));
        }
        None => return Err(format!("{REGISTRY_PATH} 缺少 schema_version")),
    }
    match doc.scalars.get("baseline").and_then(TomlValue::as_str) {
        Some(value) if value == BASELINE => {}
        _ => return Err(format!("{REGISTRY_PATH} 的 baseline 必须为 {BASELINE}")),
    }
    let surfaces = doc
        .tables
        .get("surface")
        .map(|tables| {
            tables
                .iter()
                .map(|table| Surface {
                    id: string_field(table, "id"),
                    domain: string_field(table, "domain"),
                    name: string_field(table, "name"),
                    upstream_evidence: string_field(table, "upstream_evidence"),
                    alignment: string_field(table, "alignment"),
                    applies: array_field(table, "applies"),
                    end_states: end_states(table),
                    anchors: end_anchors(table),
                    license: string_field(table, "license"),
                    batch: string_field(table, "batch"),
                    target: string_field(table, "target"),
                    review: string_field(table, "review"),
                    disposition: string_field(table, "disposition"),
                    not_provided_reason: string_field(table, "not_provided_reason"),
                    approval: string_field(table, "approval"),
                })
                .collect()
        })
        .unwrap_or_default();
    let capabilities = doc
        .tables
        .get("capability")
        .map(|tables| {
            tables
                .iter()
                .map(|table| Capability {
                    id: string_field(table, "id"),
                    category: string_field(table, "category"),
                    effect: string_field(table, "effect"),
                    end_states: end_states(table),
                    reason: string_field(table, "reason"),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((surfaces, capabilities))
}

fn license_ids(root: &Path) -> Result<BTreeSet<String>, String> {
    let text = read(root, LICENSE_PATH)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("| LIC-"))
        .filter_map(|line| line.trim_matches('|').split('|').next())
        .map(str::trim)
        .map(|id| id.to_string())
        .collect())
}

fn license_rows(root: &Path) -> Result<Vec<(String, String)>, String> {
    let text = read(root, LICENSE_PATH)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("| LIC-"))
        .map(cells)
        .filter(|parts| parts.len() >= 2)
        .map(|parts| (parts[0].to_string(), parts[1].to_string()))
        .collect())
}

fn validate_surface(surface: &Surface, licenses: &BTreeSet<String>) -> Vec<String> {
    let mut failures = Vec::new();
    if surface.id.trim().is_empty() {
        failures.push("surface：缺少 id".to_string());
    }
    let label = if surface.id.is_empty() {
        "<无 id>"
    } else {
        surface.id.as_str()
    };
    for (name, value) in [
        ("domain", &surface.domain),
        ("name", &surface.name),
        ("upstream_evidence", &surface.upstream_evidence),
        ("target", &surface.target),
        ("review", &surface.review),
    ] {
        if value.trim().is_empty() {
            failures.push(format!("{label}：缺少 {name}"));
        }
    }
    if !ALIGNMENT_STATES.contains(&surface.alignment.as_str()) {
        failures.push(format!("{label}：alignment 非法 {}", surface.alignment));
    }
    // schema v2（D-004-01）：处置列。缺省按对齐值推导；`不提供` 必须显式写
    // `删除`／`转底层支持`，并带闭集理由码、批准编号与复审触发。
    let disposition = if surface.disposition.trim().is_empty() {
        if surface.alignment == "有意差异" {
            "有意差异"
        } else {
            "对齐"
        }
    } else {
        surface.disposition.trim()
    };
    if !DISPOSITIONS.contains(&disposition) {
        failures.push(format!("{label}：disposition 非法 {disposition}"));
    }
    let has_not_provided = surface.end_states.iter().any(|state| state == "不提供");
    if has_not_provided || surface.alignment == "不提供" {
        if !matches!(disposition, "删除" | "转底层支持") {
            failures.push(format!(
                "{label}：不提供必须写 disposition=删除／转底层支持，当前 {disposition}"
            ));
        }
        let reason = surface.not_provided_reason.trim();
        if !NOT_PROVIDED_REASONS.contains(&reason) {
            failures.push(format!("{label}：不提供理由码非法或缺失 {reason}"));
        }
        if surface.approval.trim().is_empty() {
            failures.push(format!("{label}：不提供缺少批准编号"));
        }
    }
    if surface.applies.is_empty() {
        failures.push(format!("{label}：applies 为空"));
    }
    let mut seen = BTreeSet::new();
    for end in &surface.applies {
        if !ENDS.contains(&end.as_str()) {
            failures.push(format!("{label}：applies 含未知端 {end}"));
        }
        if !seen.insert(end.clone()) {
            failures.push(format!("{label}：applies 重复 {end}"));
        }
    }
    let mut has_batch_state = false;
    for (index, end) in ENDS.iter().enumerate() {
        let state = surface.end_states[index].as_str();
        if !SURFACE_STATES.contains(&state) {
            failures.push(format!("{label}／{end}：状态非法 {state}"));
            continue;
        }
        if !seen.contains(*end) {
            if state != "不适用" {
                failures.push(format!("{label}／{end}：非适用端必须为不适用"));
            }
            continue;
        }
        match state {
            "已对齐" => {}
            "部分" | "未登记" => {
                has_batch_state = true;
                if surface.batch.is_empty() {
                    failures.push(format!("{label}／{end}：{state} 缺批次号"));
                }
            }
            "缺" => {
                if !surface.target.contains("FR-") {
                    failures.push(format!("{label}／{end}：缺状态缺目标 FR"));
                }
            }
            "有意差异" => {
                if surface.license.is_empty() {
                    failures.push(format!("{label}／{end}：有意差异缺许可证"));
                } else if !licenses.contains(&surface.license) {
                    failures.push(format!("{label}／{end}：许可证 {} 未登记", surface.license));
                }
            }
            "不适用" => failures.push(format!("{label}／{end}：适用端不得为不适用")),
            _ => {}
        }
    }
    if !surface.batch.is_empty() && !has_batch_state {
        failures.push(format!("{label}：批次号无对应的部分／未登记端"));
    }
    failures
}

fn validate_capability(capability: &Capability) -> Vec<String> {
    let mut failures = Vec::new();
    if capability.id.trim().is_empty() {
        failures.push("capability：缺少 id".to_string());
    }
    let label = if capability.id.is_empty() {
        "<无 id>"
    } else {
        capability.id.as_str()
    };
    if capability.category.trim().is_empty() {
        failures.push(format!("{label}：缺少类别"));
    }
    if capability.effect.trim().is_empty() {
        failures.push(format!("{label}：缺少效果"));
    }
    for (index, end) in ENDS.iter().enumerate() {
        let state = capability.end_states[index].as_str();
        if !CAPABILITY_STATES.contains(&state) {
            failures.push(format!("{label}／{end}：状态非法 {state}"));
            continue;
        }
        if matches!(state, "已排除" | "预留") && capability.reason.trim().is_empty() {
            failures.push(format!("{label}／{end}：{state} 缺理由"));
        }
    }
    failures
}

fn check(root: &Path) -> Result<(), String> {
    let (surfaces, capabilities) = load_registry(root)?;
    let licenses = license_ids(root)?;
    let mut failures = Vec::new();
    if surfaces.is_empty() {
        failures.push("登记表没有 surface".to_string());
    }
    if capabilities.is_empty() {
        failures.push("登记表没有 capability".to_string());
    }
    let mut ids = BTreeSet::new();
    for surface in &surfaces {
        if !surface.id.is_empty() && !ids.insert(surface.id.clone()) {
            failures.push(format!("{}：id 重复", surface.id));
        }
        failures.extend(validate_surface(surface, &licenses));
    }
    let mut capability_ids = BTreeSet::new();
    for capability in &capabilities {
        if !capability.id.is_empty() && !capability_ids.insert(capability.id.clone()) {
            failures.push(format!("{}：id 重复", capability.id));
        }
        failures.extend(validate_capability(capability));
    }
    if failures.is_empty() {
        println!(
            "ui-matrix check: surfaces={} capabilities={} licenses={}",
            surfaces.len(),
            capabilities.len(),
            licenses.len()
        );
        Ok(())
    } else {
        Err(format!("ui-matrix check 失败：{}", failures.join("；")))
    }
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn table_rows<'a>(text: &'a str, start: &str, end: &str, header: &str) -> Vec<Vec<&'a str>> {
    let Some(begin) = text.find(start) else {
        return Vec::new();
    };
    let rest = &text[begin..];
    let stop = rest.find(end).unwrap_or(rest.len());
    rest[..stop]
        .lines()
        .filter(|line| line.trim().starts_with('|'))
        .map(cells)
        .filter(|parts| {
            !parts.is_empty()
                && parts[0] != header
                && !parts[0].starts_with("---")
                && !parts[0].is_empty()
        })
        .collect()
}

fn mentions_end(text: &str, end: &str) -> bool {
    match end {
        "cui" => text.contains("CUI"),
        "tui" => text.contains("TUI"),
        "gui" => text.contains("GUI"),
        "web" => text.contains("Web") || text.contains("web"),
        _ => false,
    }
}

fn toml_string(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    format!("\"{escaped}\"")
}

fn toml_array(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| toml_string(value))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn migrate(root: &Path, apply: bool) -> Result<(), String> {
    let parity = read(root, PARITY_MATRIX_PATH)?;
    let feature = read(root, FEATURE_MATRIX_PATH)?;
    let license_rows = license_rows(root)?;

    let mut surfaces = Vec::new();
    for (index, parts) in table_rows(&parity, "## 1. 域级矩阵", "## 2. UI 七组表面", "域")
        .iter()
        .enumerate()
    {
        if parts.len() < 7 {
            continue;
        }
        let domain = parts[0];
        let name = parts[1];
        let evidence = parts[2];
        let anchor = parts[3];
        let alignment = parts[4];
        let target = parts[5];
        let review = parts[6];
        let domain_letter = domain.chars().next().unwrap_or('X');
        let mentioned: Vec<String> = ENDS
            .iter()
            .filter(|end| mentions_end(&format!("{anchor} {target}"), end))
            .map(|end| end.to_string())
            .collect();
        let applies = if mentioned.is_empty() {
            ENDS.iter().map(|end| end.to_string()).collect()
        } else {
            mentioned.clone()
        };
        let mut end_states: [String; 4] = Default::default();
        for (position, end) in ENDS.iter().enumerate() {
            if !applies.iter().any(|candidate| candidate == end) {
                end_states[position] = "不适用".to_string();
                continue;
            }
            let is_mentioned = mentioned.iter().any(|candidate| candidate == end);
            end_states[position] = match alignment {
                "缺" => "缺".to_string(),
                "有意差异" => "有意差异".to_string(),
                "部分" => "未登记".to_string(),
                "已对齐" if is_mentioned => "已对齐".to_string(),
                _ => "未登记".to_string(),
            };
        }
        let needs_license =
            end_states.iter().any(|state| state == "有意差异") || target.contains("登记不排期");
        let license = if needs_license {
            license_rows
                .iter()
                .find(|(_, surface)| surface == name)
                .map(|(id, _)| id.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let batch = if end_states.iter().any(|state| state == "未登记") {
            MIGRATION_BATCH.to_string()
        } else {
            String::new()
        };
        surfaces.push(Surface {
            id: format!("z.{domain_letter}.{index:03}"),
            domain: domain.to_string(),
            name: name.to_string(),
            upstream_evidence: evidence.to_string(),
            alignment: alignment.to_string(),
            applies,
            end_states,
            anchors: ENDS.map(|end| {
                if mentioned.iter().any(|candidate| candidate == end) {
                    anchor.to_string()
                } else {
                    String::new()
                }
            }),
            license,
            batch,
            target: target.to_string(),
            review: review.to_string(),
            disposition: if alignment == "有意差异" {
                "有意差异".to_string()
            } else {
                "对齐".to_string()
            },
            not_provided_reason: String::new(),
            approval: String::new(),
        });
    }

    let mut capabilities = Vec::new();
    for parts in table_rows(&feature, "| SurfaceId | 类别 |", "**权限**", "SurfaceId") {
        if parts.len() < 8 {
            continue;
        }
        let reason = parts[7]
            .strip_prefix("部分 ")
            .map(|rest| format!("已排除 {rest}"))
            .unwrap_or_else(|| parts[7].to_string());
        let end_state = |value: &str| {
            if value == "部分" {
                "已排除".to_string()
            } else {
                value.to_string()
            }
        };
        capabilities.push(Capability {
            id: parts[0].trim_matches('`').to_string(),
            category: parts[1].to_string(),
            effect: parts[2].to_string(),
            end_states: [
                end_state(parts[3]),
                end_state(parts[4]),
                end_state(parts[5]),
                end_state(parts[6]),
            ],
            reason,
        });
    }

    let mut out = String::new();
    out.push_str(
        "# UI 面登记表（T482／FR-851／ADR-131）\n\
         # 单一事实源：由本文件生成 `zcode4-ui-parity.md` 与 `feature-parity.md` 的表格。\n\
         # 迁移命令：`whcode-xtask ui-matrix migrate --apply`；校验：`ui-matrix check`。\n\n",
    );
    out.push_str("schema_version = 2\n");
    out.push_str(&format!("baseline = {}\n", toml_string(BASELINE)));
    out.push_str("baseline_version = \"4.2.0\"\n\n");
    for capability in &capabilities {
        out.push_str("[[capability]]\n");
        out.push_str(&format!("id = {}\n", toml_string(&capability.id)));
        out.push_str(&format!(
            "category = {}\n",
            toml_string(&capability.category)
        ));
        out.push_str(&format!("effect = {}\n", toml_string(&capability.effect)));
        for (position, end) in ENDS.iter().enumerate() {
            out.push_str(&format!(
                "{end} = {}\n",
                toml_string(&capability.end_states[position])
            ));
        }
        out.push_str(&format!("reason = {}\n\n", toml_string(&capability.reason)));
    }
    for surface in &surfaces {
        out.push_str("[[surface]]\n");
        out.push_str(&format!("id = {}\n", toml_string(&surface.id)));
        out.push_str(&format!("domain = {}\n", toml_string(&surface.domain)));
        out.push_str(&format!("name = {}\n", toml_string(&surface.name)));
        out.push_str(&format!(
            "upstream_evidence = {}\n",
            toml_string(&surface.upstream_evidence)
        ));
        out.push_str(&format!(
            "alignment = {}\n",
            toml_string(&surface.alignment)
        ));
        out.push_str(&format!("applies = {}\n", toml_array(&surface.applies)));
        for (position, end) in ENDS.iter().enumerate() {
            out.push_str(&format!(
                "{end} = {}\n",
                toml_string(&surface.end_states[position])
            ));
        }
        for (position, end) in ENDS.iter().enumerate() {
            if !surface.anchors[position].is_empty() {
                out.push_str(&format!(
                    "{end}_anchor = {}\n",
                    toml_string(&surface.anchors[position])
                ));
            }
        }
        if !surface.license.is_empty() {
            out.push_str(&format!("license = {}\n", toml_string(&surface.license)));
        }
        if !surface.batch.is_empty() {
            out.push_str(&format!("batch = {}\n", toml_string(&surface.batch)));
        }
        out.push_str(&format!("target = {}\n", toml_string(&surface.target)));
        out.push_str(&format!("review = {}\n\n", toml_string(&surface.review)));
    }

    if apply {
        std::fs::write(root.join(REGISTRY_PATH), &out)
            .map_err(|err| format!("写入 {REGISTRY_PATH} 失败：{err}"))?;
        println!(
            "ui-matrix migrate: 已写入 {REGISTRY_PATH}（surfaces={} capabilities={}）",
            surfaces.len(),
            capabilities.len()
        );
    } else {
        print!("{out}");
    }
    Ok(())
}

fn render_surfaces(surfaces: &[Surface]) -> String {
    let mut out = String::from(
        "| 域 | 面 | 上游 4.2 证据 | 对齐 | CUI | TUI | GUI | Web | 锚点 | 许可证 | 批次 | 目标 FR／任务／Check | 复审触发 | 处置 |\n\
         |---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for surface in surfaces {
        let anchor = ENDS
            .iter()
            .enumerate()
            .filter(|(index, _)| !surface.anchors[*index].is_empty())
            .map(|(index, end)| format!("{end}: {}", surface.anchors[index]))
            .collect::<Vec<_>>()
            .join("；");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            escape_cell(&surface.domain),
            escape_cell(&surface.name),
            escape_cell(&surface.upstream_evidence),
            surface.alignment,
            surface.end_states[0],
            surface.end_states[1],
            surface.end_states[2],
            surface.end_states[3],
            escape_cell(&anchor),
            if surface.license.is_empty() {
                "无"
            } else {
                surface.license.as_str()
            },
            if surface.batch.is_empty() {
                "无"
            } else {
                surface.batch.as_str()
            },
            escape_cell(&surface.target),
            escape_cell(&surface.review),
            effective_disposition(surface),
        ));
    }
    out
}

fn effective_disposition(surface: &Surface) -> &str {
    if !surface.disposition.trim().is_empty() {
        surface.disposition.trim()
    } else if surface.alignment == "有意差异" {
        "有意差异"
    } else {
        "对齐"
    }
}

fn render_stats(surfaces: &[Surface]) -> String {
    let mut alignment = std::collections::BTreeMap::new();
    let mut ends = std::collections::BTreeMap::new();
    for surface in surfaces {
        *alignment.entry(surface.alignment.clone()).or_insert(0usize) += 1;
        for state in &surface.end_states {
            *ends.entry(state.clone()).or_insert(0usize) += 1;
        }
    }
    let count = |map: &std::collections::BTreeMap<String, usize>, key: &str| {
        map.get(key).copied().unwrap_or(0)
    };
    let end_total: usize = ends.values().sum();
    format!(
        "- 域级数据行共 {} 行（由 `ui-surface-registry.toml` 生成）：已对齐 {}、部分 {}、缺 {}、有意差异 {}。\n\
         - 四端单元共 {end_total} 格：已对齐 {}、部分 {}、缺 {}、有意差异 {}、未登记 {}、不适用 {}。\n",
        surfaces.len(),
        count(&alignment, "已对齐"),
        count(&alignment, "部分"),
        count(&alignment, "缺"),
        count(&alignment, "有意差异"),
        count(&ends, "已对齐"),
        count(&ends, "部分"),
        count(&ends, "缺"),
        count(&ends, "有意差异"),
        count(&ends, "未登记"),
        count(&ends, "不适用"),
    )
}

fn render_capabilities(capabilities: &[Capability]) -> String {
    let mut out = String::from(
        "| SurfaceId | 类别 | 效果 | CUI | TUI | GUI | Web | 依据／理由 |\n\
         |---|---|---|---|---|---|---|---|\n",
    );
    for capability in capabilities {
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
            capability.id,
            escape_cell(&capability.category),
            escape_cell(&capability.effect),
            capability.end_states[0],
            capability.end_states[1],
            capability.end_states[2],
            capability.end_states[3],
            escape_cell(&capability.reason),
        ));
    }
    out
}

fn escape_cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

fn replace_block(text: &str, begin: &str, end: &str, content: &str) -> Result<String, String> {
    let begin_index = text
        .find(begin)
        .ok_or_else(|| format!("缺少标记 {begin}"))?;
    let after_begin = begin_index + begin.len();
    let end_index = text[after_begin..]
        .find(end)
        .ok_or_else(|| format!("缺少标记 {end}"))?
        + after_begin;
    let mut out = String::with_capacity(text.len() + content.len());
    out.push_str(&text[..after_begin]);
    out.push('\n');
    out.push_str(content);
    out.push_str(&text[end_index..]);
    Ok(out)
}

fn generate(root: &Path, apply: bool) -> Result<(), String> {
    let (surfaces, capabilities) = load_registry(root)?;
    let parity = read(root, PARITY_MATRIX_PATH)?;
    let feature = read(root, FEATURE_MATRIX_PATH)?;
    let parity = replace_block(&parity, TABLE_BEGIN, TABLE_END, &render_surfaces(&surfaces))?;
    let parity = replace_block(&parity, STATS_BEGIN, STATS_END, &render_stats(&surfaces))?;
    let feature = replace_block(
        &feature,
        TABLE_BEGIN,
        TABLE_END,
        &render_capabilities(&capabilities),
    )?;
    if apply {
        std::fs::write(root.join(PARITY_MATRIX_PATH), parity)
            .map_err(|err| format!("写入 {PARITY_MATRIX_PATH} 失败：{err}"))?;
        std::fs::write(root.join(FEATURE_MATRIX_PATH), feature)
            .map_err(|err| format!("写入 {FEATURE_MATRIX_PATH} 失败：{err}"))?;
        println!(
            "ui-matrix generate: 已写入两份矩阵（surfaces={} capabilities={}）",
            surfaces.len(),
            capabilities.len()
        );
    } else {
        println!(
            "ui-matrix generate: 预览（surfaces={} capabilities={}）；加 --apply 写入",
            surfaces.len(),
            capabilities.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface() -> Surface {
        Surface {
            id: "z.M.001".to_string(),
            domain: "M 前端".to_string(),
            name: "命令面板".to_string(),
            upstream_evidence: "docs/ui/command-center-cmd-k.md".to_string(),
            alignment: "部分".to_string(),
            applies: vec!["gui".to_string()],
            end_states: [
                "不适用".to_string(),
                "不适用".to_string(),
                "部分".to_string(),
                "不适用".to_string(),
            ],
            anchors: Default::default(),
            license: String::new(),
            batch: "B-01".to_string(),
            target: "FR-815／T444／Check 516".to_string(),
            review: "命令注册表变化".to_string(),
            disposition: String::new(),
            not_provided_reason: String::new(),
            approval: String::new(),
        }
    }

    #[test]
    fn partial_end_requires_batch() {
        let licenses = BTreeSet::new();
        let mut entry = surface();
        assert!(validate_surface(&entry, &licenses).is_empty());
        entry.batch.clear();
        assert!(!validate_surface(&entry, &licenses).is_empty());
    }

    #[test]
    fn licensed_end_requires_registered_license() {
        let mut licenses = BTreeSet::new();
        licenses.insert("LIC-001".to_string());
        let mut entry = surface();
        entry.end_states[2] = "有意差异".to_string();
        entry.batch.clear();
        entry.license = "LIC-999".to_string();
        assert!(!validate_surface(&entry, &licenses).is_empty());
        entry.license = "LIC-001".to_string();
        assert!(validate_surface(&entry, &licenses).is_empty());
    }

    #[test]
    fn applicable_end_rejects_not_applicable() {
        let licenses = BTreeSet::new();
        let mut entry = surface();
        entry.end_states[2] = "不适用".to_string();
        assert!(!validate_surface(&entry, &licenses).is_empty());
    }

    #[test]
    fn capability_rejects_unknown_state() {
        let capability = Capability {
            id: "session.new".to_string(),
            category: "Command".to_string(),
            effect: "Write".to_string(),
            end_states: [
                "已实现".to_string(),
                "已实现".to_string(),
                "已实现".to_string(),
                "差不多".to_string(),
            ],
            reason: String::new(),
        };
        assert!(!validate_capability(&capability).is_empty());
    }

    #[test]
    fn replace_block_keeps_surrounding_text() {
        let text = "before\n<!-- ui-matrix:begin -->\nold\n<!-- ui-matrix:end -->\nafter";
        let replaced = replace_block(text, TABLE_BEGIN, TABLE_END, "new\n").expect("标记齐全");
        assert_eq!(
            replaced,
            "before\n<!-- ui-matrix:begin -->\nnew\n<!-- ui-matrix:end -->\nafter"
        );
        assert!(replace_block("no markers", TABLE_BEGIN, TABLE_END, "x").is_err());
    }

    #[test]
    fn toml_string_escapes_quotes_and_backslashes() {
        let raw = "a\"b\\c";
        let encoded = toml_string(raw);
        assert_eq!(encoded, "\"a\\\"b\\\\c\"");
    }
}
