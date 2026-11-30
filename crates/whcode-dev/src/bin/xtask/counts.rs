//! `counts` 门禁：FR／任务／Check 计数、证据态、编号连续性与组织行映射。
//!
//! 等价目标：`.github/scripts/check_counts.py` 的判定语义（不引入正则依赖，逐行扫描）。
//! 迁移期两套实现并行；CI 仍调用 Python，xtask 只做同源对照。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const EVIDENCE_STATES: [&str; 7] = [
    "present",
    "wired",
    "exercised",
    "outcome-supported",
    "missing",
    "unobserved",
    "not-applicable",
];

struct Counts {
    fr: usize,
    tasks: usize,
    checks: usize,
}

struct Analysis {
    counts: Counts,
    evidence: BTreeMap<&'static str, usize>,
    failures: Vec<String>,
}

fn digits_after(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() && !bytes[index].is_ascii_digit() {
        index += 1;
    }
    let begin = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if begin == index {
        return None;
    }
    text[begin..index].parse().ok().map(|value| (value, index))
}

fn parse_fr_lines(spec: &str) -> BTreeSet<u32> {
    let mut values = BTreeSet::new();
    for line in spec.lines() {
        let Some(rest) = line.strip_prefix("- **FR-") else {
            continue;
        };
        let Some((value, _)) = digits_after(rest, 0) else {
            continue;
        };
        if value <= 999 {
            values.insert(value as u32);
        }
    }
    values
}

fn parse_task_lines(tasks: &str) -> Vec<(u32, bool)> {
    let mut values = Vec::new();
    for line in tasks.lines() {
        let (checked, rest) = if let Some(rest) = line.strip_prefix("- [x] T") {
            (true, rest)
        } else if let Some(rest) = line.strip_prefix("- [ ] T") {
            (false, rest)
        } else {
            continue;
        };
        if let Some((value, _)) = digits_after(rest, 0) {
            values.push((value as u32, checked));
        }
    }
    values
}

fn parse_check_lines(checklist: &str) -> Vec<(u32, bool, Option<String>)> {
    let mut values = Vec::new();
    for line in checklist.lines() {
        let (checked, rest) = if let Some(rest) = line.strip_prefix("- [x] Check ") {
            (true, rest)
        } else if let Some(rest) = line.strip_prefix("- [ ] Check ") {
            (false, rest)
        } else {
            continue;
        };
        let Some((value, end)) = digits_after(rest, 0) else {
            continue;
        };
        let tail = rest[end..].trim_start();
        let tail = tail.strip_prefix(':').unwrap_or(tail).trim_start();
        let state = tail
            .strip_prefix('[')
            .and_then(|inner| inner.split_once(']'))
            .map(|(state, _)| state.to_string());
        values.push((value as u32, checked, state));
    }
    values
}

fn check_evidence(
    checks: &[(u32, bool, Option<String>)],
) -> (Vec<String>, BTreeMap<&'static str, usize>) {
    let mut failures = Vec::new();
    let mut distribution: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (number, checked, state) in checks {
        if let Some(state) = state
            && !EVIDENCE_STATES.contains(&state.as_str())
        {
            failures.push(format!("Check {number} 证据态非法：{state}"));
            continue;
        }
        let key = EVIDENCE_STATES
            .iter()
            .copied()
            .find(|value| Some(*value) == state.as_deref())
            .unwrap_or("present");
        *distribution.entry(key).or_insert(0) += 1;
        if *checked && !matches!(state.as_deref(), Some("exercised" | "outcome-supported")) {
            failures.push(format!(
                "Check {number} 已勾选通过但证据态为 {}，不得低于 exercised（ADR-046）",
                state.as_deref().unwrap_or("无标注(present)")
            ));
        }
    }
    (failures, distribution)
}

fn check_continuity(checks: &[(u32, bool, Option<String>)]) -> Vec<String> {
    if checks.is_empty() {
        return vec!["未找到任何 Check 条目".to_string()];
    }
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for (number, _, _) in checks {
        if !seen.insert(*number) {
            duplicates.insert(*number);
        }
    }
    if !duplicates.is_empty() {
        let list: Vec<String> = duplicates.iter().map(u32::to_string).collect();
        failures.push(format!("Check 编号重复：{}", list.join("、")));
    }
    let maximum = seen.iter().copied().max().unwrap_or(0);
    let missing: Vec<String> = (1..=maximum)
        .filter(|number| !seen.contains(number))
        .map(|number| number.to_string())
        .collect();
    if !missing.is_empty() {
        failures.push(format!("Check 编号不连续：缺失 {}", missing.join("、")));
    }
    failures
}

/// 解析组织行的“Check N—M 对应 Task TN—TM”映射（只接受紧邻的“ 对应 Task T”）。
fn organization_mapping(checklist: &str) -> Option<BTreeMap<u32, u32>> {
    let org = checklist
        .lines()
        .find(|line| line.contains("**组织**："))?
        .split_once("**组织**：")
        .map(|(_, rest)| rest)?;
    let mut mapping = BTreeMap::new();
    let mut cursor = 0_usize;
    while let Some(relative) = org[cursor..].find("Check ") {
        let start = cursor + relative + "Check ".len();
        let Some((check_low, after_check)) = digits_after(org, start) else {
            cursor = start;
            continue;
        };
        let mut check_high = check_low;
        let mut after = after_check;
        if org[after..].starts_with('—')
            && let Some((high, next)) = digits_after(org, after + '—'.len_utf8())
        {
            check_high = high;
            after = next;
        }
        let Some(rest) = org[after..].strip_prefix(" 对应 Task T") else {
            cursor = start;
            continue;
        };
        let Some((task_low, after_task)) = digits_after(rest, 0) else {
            cursor = start;
            continue;
        };
        let mut task_high = task_low;
        let mut after_task_end = after_task;
        if rest[after_task..].starts_with("—T")
            && let Some((high, next)) = digits_after(rest, after_task + "—T".len())
        {
            task_high = high;
            after_task_end = next;
        }
        for (offset, check) in (check_low..=check_high).enumerate() {
            let task = task_low.saturating_add(offset);
            if task <= task_high {
                mapping.insert(check as u32, task as u32);
            }
        }
        cursor = after + " 对应 Task T".len() + after_task_end;
    }
    Some(mapping)
}

fn check_task_check_consistency(
    checklist: &str,
    tasks: &str,
    checks: &[(u32, bool, Option<String>)],
    task_lines: &[(u32, bool)],
) -> Vec<String> {
    let Some(mapping) = organization_mapping(checklist) else {
        return vec!["未找到组织行，无法做任务↔Check 映射校验".to_string()];
    };
    let checked_tasks: BTreeSet<u32> = task_lines
        .iter()
        .filter(|(_, checked)| *checked)
        .map(|(number, _)| *number)
        .collect();
    let mut failures = Vec::new();
    for (number, checked, _) in checks {
        if !checked {
            continue;
        }
        if let Some(task) = mapping.get(number)
            && !checked_tasks.contains(task)
        {
            failures.push(format!(
                "Check {number} 已取证通过，但对应任务 T{task:03} 未勾选（登记漏勾）"
            ));
        }
    }
    let _ = tasks;
    failures
}

fn scan_task_refs(checklist: &str) -> BTreeSet<u32> {
    let mut referenced = BTreeSet::new();
    let bytes = checklist.as_bytes();
    let mut index = 0_usize;
    while index + 4 <= bytes.len() {
        if bytes[index] != b'T' || !bytes[index + 1..index + 4].iter().all(u8::is_ascii_digit) {
            index += 1;
            continue;
        }
        let low: u32 = checklist[index + 1..index + 4].parse().unwrap_or(0);
        let mut after = index + 4;
        let mut high = low;
        for separator in ["—T", "–T", "~T", "-T", "—", "–", "~", "-"] {
            if checklist[after..].starts_with(separator) {
                if let Some((value, _)) = digits_after(checklist, after + separator.len()) {
                    high = value as u32;
                }
                break;
            }
        }
        if 0 < high.saturating_sub(low) && high - low <= 200 {
            referenced.extend(low..=high);
        } else {
            referenced.insert(low);
        }
        after += 1;
        index = after.max(index + 1);
    }
    referenced
}

fn check_completed_tasks_covered(checklist: &str, task_lines: &[(u32, bool)]) -> Vec<String> {
    let completed: BTreeSet<u32> = task_lines
        .iter()
        .filter(|(_, checked)| *checked)
        .map(|(number, _)| *number)
        .collect();
    let referenced = scan_task_refs(checklist);
    let missing: Vec<String> = completed
        .difference(&referenced)
        .map(|number| format!("T{number:03}"))
        .collect();
    if missing.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "已完成任务未被任何 Check 引用：{}",
            missing.join("、")
        )]
    }
}

fn find_number_before(line: &str, marker: &str) -> Option<usize> {
    let prefix = line.split_once(marker)?.0;
    let trimmed = prefix.trim_end_matches(['、', ',', '，', ';', '；', ':', '：', ' ']);
    let start = trimmed
        .rfind(|character: char| !character.is_ascii_digit())
        .map_or(0, |index| index + 1);
    trimmed[start..].parse().ok()
}

fn collect_declared(line: &str, marker: &str) -> Vec<usize> {
    let mut values = Vec::new();
    let mut rest = line;
    while let Some((prefix, tail)) = rest.split_once(marker) {
        if let Some(value) = prefix
            .trim_end_matches(['、', ',', '，', ';', '；', ':', '：', ' '])
            .rsplit(|character: char| !character.is_ascii_digit())
            .next()
            .and_then(|value| value.parse().ok())
        {
            values.push(value);
        }
        rest = tail;
    }
    values
}

fn expect_last(text: &str, needle: &str, actual: usize, label: &str, failures: &mut Vec<String>) {
    let matches: Vec<usize> = text
        .lines()
        .filter_map(|line| find_number_before(line, needle))
        .collect();
    let Some(last) = matches.last() else {
        failures.push(format!("未找到声明：{label}"));
        return;
    };
    if *last != actual {
        failures.push(format!("{label} 声明 {last}，实际 {actual}"));
    }
}

fn expect_after(text: &str, needle: &str, actual: usize, label: &str, failures: &mut Vec<String>) {
    let matches: Vec<usize> = text
        .lines()
        .filter_map(|line| {
            let (_, tail) = line.split_once(needle)?;
            digits_after(tail, 0).map(|(value, _)| value)
        })
        .collect();
    let Some(last) = matches.last() else {
        failures.push(format!("未找到声明：{label}"));
        return;
    };
    if *last != actual {
        failures.push(format!("{label} 声明 {last}，实际 {actual}"));
    }
}

fn analyze(spec: &str, tasks: &str, checklist: &str, process: &str) -> Analysis {
    let fr = parse_fr_lines(spec);
    let task_lines = parse_task_lines(tasks);
    let checks = parse_check_lines(checklist);
    let counts = Counts {
        fr: fr.len(),
        tasks: task_lines
            .iter()
            .map(|(number, _)| *number)
            .collect::<BTreeSet<_>>()
            .len(),
        checks: checks.len(),
    };
    let mut failures = Vec::new();
    let task_numbers: BTreeSet<u32> = task_lines.iter().map(|(number, _)| *number).collect();
    let expected: BTreeSet<u32> = (1..=counts.tasks as u32).collect();
    if task_numbers != expected {
        failures.push("任务编号不连续".to_string());
    }
    failures.extend(check_task_check_consistency(
        checklist,
        tasks,
        &checks,
        &task_lines,
    ));
    failures.extend(check_completed_tasks_covered(checklist, &task_lines));
    failures.extend(check_continuity(&checks));
    let (evidence_failures, evidence) = check_evidence(&checks);
    failures.extend(evidence_failures);
    expect_last(
        checklist,
        " 条任务",
        counts.tasks,
        "checklist 任务数",
        &mut failures,
    );
    expect_after(
        checklist,
        "本清单 Check 1—",
        counts.checks,
        "checklist Check 总数",
        &mut failures,
    );
    expect_after(
        checklist,
        "spec 全部",
        counts.fr,
        "checklist FR 数",
        &mut failures,
    );
    for line in process.lines() {
        for claim in collect_declared(line, " 条任务") {
            if claim != counts.tasks {
                failures.push(format!("process 任务数声明 {claim}，实际 {}", counts.tasks));
            }
        }
        for claim in collect_declared(line, " 项 Check") {
            if claim != counts.checks {
                failures.push(format!(
                    "process Check 数声明 {claim}，实际 {}",
                    counts.checks
                ));
            }
        }
    }
    expect_after(
        process,
        "| 验收检查点 | Check 1—",
        counts.checks,
        "process Check 总数",
        &mut failures,
    );
    expect_after(
        process,
        "Check 1—",
        counts.checks,
        "process Check 口径",
        &mut failures,
    );
    expect_last(
        process,
        " 条 FR 定义",
        counts.fr,
        "process FR 数",
        &mut failures,
    );
    Analysis {
        counts,
        evidence,
        failures,
    }
}

fn json_escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other if (other as u32) < 0x20 => {
                output.push_str(&format!("\\u{:04x}", other as u32));
            }
            other => output.push(other),
        }
    }
    output
}

pub fn gate_counts(root: &Path, json: bool) -> Result<i32, String> {
    let spec = std::fs::read_to_string(root.join("specs/001-whcode-harness/spec.md"))
        .map_err(|err| format!("spec.md: {err}"))?;
    let tasks = std::fs::read_to_string(root.join("specs/001-whcode-harness/tasks.md"))
        .map_err(|err| format!("tasks.md: {err}"))?;
    let checklist = std::fs::read_to_string(root.join("specs/001-whcode-harness/checklist.md"))
        .map_err(|err| format!("checklist.md: {err}"))?;
    let process = std::fs::read_to_string(root.join("docs/guides/software-engineering-process.md"))
        .map_err(|err| format!("software-engineering-process.md: {err}"))?;
    let analysis = analyze(&spec, &tasks, &checklist, &process);
    if json {
        let evidence: Vec<String> = EVIDENCE_STATES
            .iter()
            .map(|state| {
                format!(
                    "\"{state}\":{}",
                    analysis.evidence.get(state).copied().unwrap_or(0)
                )
            })
            .collect();
        let failures: Vec<String> = analysis
            .failures
            .iter()
            .map(|failure| format!("\"{}\"", json_escape(failure)))
            .collect();
        println!(
            "{{\"actual\":{{\"checks\":{},\"fr\":{},\"tasks\":{}}},\"evidence_states\":{{{}}},\"failures\":[{}],\"schema\":\"counts/v1\"}}",
            analysis.counts.checks,
            analysis.counts.fr,
            analysis.counts.tasks,
            evidence.join(","),
            failures.join(",")
        );
    } else {
        println!(
            "actual: FR={} tasks={} checks={}",
            analysis.counts.fr, analysis.counts.tasks, analysis.counts.checks
        );
        let evidence: Vec<String> = EVIDENCE_STATES
            .iter()
            .map(|state| {
                format!(
                    "{state}={}",
                    analysis.evidence.get(state).copied().unwrap_or(0)
                )
            })
            .collect();
        println!("evidence states: {}", evidence.join(" "));
        for failure in &analysis.failures {
            eprintln!("FAIL: {failure}");
        }
    }
    Ok(if analysis.failures.is_empty() { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_counts_and_continuity() {
        let spec = "- **FR-101**: a\n- **FR-102**: b\n";
        let tasks = "- [x] T001 x\n- [ ] T002 y\n";
        let checklist = "**组织**：Check 1—2 对应 Task T001—T002\n**缺口说明**：spec 全部 2 条 FR；tasks.md 全部 2 条任务；本清单 Check 1—2。\n- [x] Check 1: [exercised] a\n- [ ] Check 2: [missing] b\n";
        let process = "| 需求 | 2 条 FR 定义 |\n| 任务 | 2 条任务 |\n| 验收检查点 | Check 1—2 |\n**口径**：Check 1—2 中仍有\n2 项 Check\n";
        let analysis = analyze(spec, tasks, checklist, process);
        assert_eq!(analysis.counts.fr, 2);
        assert_eq!(analysis.counts.tasks, 2);
        assert_eq!(analysis.counts.checks, 2);
        assert!(analysis.failures.is_empty(), "{:?}", analysis.failures);
        assert_eq!(analysis.evidence.get("exercised"), Some(&1));
        assert_eq!(analysis.evidence.get("missing"), Some(&1));
    }

    #[test]
    fn rejects_checked_check_without_exercised_state() {
        let checks = vec![(1, true, None)];
        let (failures, _) = check_evidence(&checks);
        assert_eq!(failures.len(), 1);
    }

    #[test]
    fn organization_mapping_handles_ranges_and_skips_nonadjacent() {
        let checklist = "**组织**：Check 1—2 对应 Task T001—T002，Check 3 对应 Task T003，Check 4 与 5 对应 Task T004，Check 6 对应 Task T005\n";
        let mapping = organization_mapping(checklist).expect("组织行");
        assert_eq!(mapping.get(&1), Some(&1));
        assert_eq!(mapping.get(&2), Some(&2));
        assert_eq!(mapping.get(&3), Some(&3));
        assert_eq!(mapping.get(&6), Some(&5));
        assert_eq!(mapping.get(&4), None, "非紧邻条目按截断跳过");
    }

    #[test]
    fn task_refs_include_ranges() {
        let refs = scan_task_refs("Check 1 对应 T001—T003；另见 T009");
        assert!(refs.contains(&1) && refs.contains(&2) && refs.contains(&3));
        assert!(refs.contains(&9));
    }
}
