//! `traceability` 门禁：FR↔任务↔Check 三方追溯（Check 127、FR-305/FR-306）。
//!
//! 等价目标：`.github/scripts/traceability.py`。支持 `FR-201—210` 区间与 `FR-502/503`
//! 并列；覆盖只认 Check 条目块，叙述行不算覆盖；缺口登记节不构成验收覆盖。

use crate::ledger::SpecContext;
use std::collections::{BTreeMap, BTreeSet};

type Hits = BTreeMap<String, Vec<usize>>;

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn digits3(text: &str, start: usize) -> Option<u32> {
    let slice = text.get(start..start + 3)?;
    if slice.chars().all(|character| character.is_ascii_digit()) {
        slice.parse().ok()
    } else {
        None
    }
}

fn next_char(text: &str, index: usize) -> Option<(char, usize)> {
    text.get(index..)?
        .chars()
        .next()
        .map(|character| (character, character.len_utf8()))
}

fn advance(text: &str, index: usize) -> usize {
    next_char(text, index).map_or(index + 1, |(_, size)| index + size)
}

fn fr_hits(text: &str) -> Hits {
    let mut hits: Hits = BTreeMap::new();
    let mut index = 0_usize;
    while index + 6 <= text.len() {
        if !text[index..].starts_with("FR-") {
            index = advance(text, index);
            continue;
        }
        if index > 0
            && let Some(previous) = text[..index].chars().next_back()
            && is_word(previous)
        {
            index = advance(text, index);
            continue;
        }
        let Some(low) = digits3(text, index + 3) else {
            index = advance(text, index);
            continue;
        };
        let key = format!("{low:03}");
        let mut after = index + 6;
        let mut recorded_range = false;
        let mut probe = after;
        while let Some((character, size)) = next_char(text, probe) {
            if character == ' ' || character == '\t' {
                probe += size;
            } else {
                break;
            }
        }
        if let Some((separator, size)) = next_char(text, probe)
            && matches!(separator, '—' | '–' | '~' | '-')
        {
            let mut cursor = probe + size;
            while let Some((character, extra)) = next_char(text, cursor) {
                if character == ' ' || character == '\t' {
                    cursor += extra;
                } else {
                    break;
                }
            }
            if text[cursor..].starts_with("FR-") {
                cursor += 3;
            }
            if let Some(high) = digits3(text, cursor)
                && high > low
                && high - low <= 100
            {
                for value in low..=high {
                    hits.entry(format!("{value:03}")).or_default().push(index);
                }
                recorded_range = true;
                after = cursor + 3;
            }
        }
        if !recorded_range {
            hits.entry(key).or_default().push(index);
            let mut cursor = after;
            while text[cursor..].starts_with('/') {
                let Some(value) = digits3(text, cursor + 1) else {
                    break;
                };
                hits.entry(format!("{value:03}")).or_default().push(index);
                cursor += 4;
            }
            after = cursor;
        }
        index = after.max(index + 1);
    }
    hits
}

fn task_hits(text: &str, prefix: &str) -> Hits {
    let mut hits: Hits = BTreeMap::new();
    let mut index = 0_usize;
    let span = prefix.len() + 3;
    while index + span <= text.len() {
        if !text[index..].starts_with(prefix) {
            index = advance(text, index);
            continue;
        }
        if index > 0
            && let Some(previous) = text[..index].chars().next_back()
            && is_word(previous)
        {
            index = advance(text, index);
            continue;
        }
        let Some(value) = digits3(text, index + prefix.len()) else {
            index = advance(text, index);
            continue;
        };
        if let Some((following, _)) = next_char(text, index + span)
            && is_word(following)
        {
            index = advance(text, index);
            continue;
        }
        hits.entry(format!("{value:03}")).or_default().push(index);
        index += span;
    }
    hits
}

fn is_check_line(line: &str, prefix: &str) -> bool {
    line.strip_prefix("- [x] ")
        .or_else(|| line.strip_prefix("- [ ] "))
        .is_some_and(|rest| rest.starts_with(prefix))
}

fn check_line_number(line: &str, prefix: &str) -> Option<(u32, Option<String>)> {
    let rest = line
        .strip_prefix("- [x] ")
        .or_else(|| line.strip_prefix("- [ ] "))?
        .strip_prefix(prefix)?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let number: u32 = rest[..digits].parse().ok()?;
    let tail = rest[digits..].trim_start();
    let tail = tail.strip_prefix(':').unwrap_or(tail).trim_start();
    let state = tail
        .strip_prefix('[')
        .and_then(|inner| inner.split_once(']'))
        .map(|(state, _)| state.to_string());
    Some((number, state))
}

fn check_blocks(text: &str, prefix: &str) -> String {
    let mut blocks = String::new();
    let mut inside = false;
    for line in text.lines() {
        if is_check_line(line, prefix) {
            inside = true;
            blocks.push_str(line);
            blocks.push('\n');
            continue;
        }
        if !inside {
            continue;
        }
        if line.starts_with("- [")
            || line.starts_with("## ")
            || line.starts_with("### ")
            || line.trim_end() == "---"
        {
            inside = false;
            continue;
        }
        blocks.push_str(line);
        blocks.push('\n');
    }
    blocks
}

fn split_gap_section(text: &str) -> (&str, &str) {
    for (index, _line) in text.match_indices("## 追溯缺口登记") {
        let line_start = text[..index].rfind('\n').map_or(0, |position| position + 1);
        if text[line_start..index].trim().is_empty() {
            return (&text[..line_start], &text[line_start..]);
        }
    }
    (text, "")
}

fn parse_gaps(section: &str) -> (BTreeMap<String, String>, Vec<String>) {
    let mut gaps = BTreeMap::new();
    let mut problems = Vec::new();
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut current_id: Option<String> = None;
    let mut current = String::new();
    for line in section.lines() {
        if let Some(rest) = line.strip_prefix("- 缺口 G-") {
            if let Some(id) = current_id.take() {
                blocks.push((id, std::mem::take(&mut current)));
            }
            let head = rest.split_once('：').map_or(rest, |(head, _)| head);
            current_id = Some(format!("G-{}", head.trim()));
            current = line
                .split_once('：')
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_default();
        } else if current_id.is_some() {
            current.push('\n');
            current.push_str(line);
        }
    }
    if let Some(id) = current_id {
        blocks.push((id, current));
    }
    for (gap_id, block) in blocks {
        let declared = block
            .split_once('｜')
            .map_or(block.as_str(), |(left, _)| left);
        let mut found = false;
        let mut index = 0_usize;
        while index + 6 <= declared.len() {
            if declared[index..].starts_with("FR-")
                && let Some(value) = digits3(declared, index + 3)
            {
                let key = format!("{value:03}");
                gaps.insert(key, gap_id.clone());
                found = true;
                index += 6;
                continue;
            }
            index = advance(declared, index);
        }
        if !found {
            problems.push(format!("缺口 {gap_id} 未在首段声明 FR 编号"));
        }
        if !has_labeled_value(&block, "责任人：") {
            problems.push(format!("缺口 {gap_id} 缺少责任人"));
        }
        if !has_labeled_value(&block, "退出条件：") {
            problems.push(format!("缺口 {gap_id} 缺少退出条件"));
        }
    }
    (gaps, problems)
}

fn has_labeled_value(text: &str, label: &str) -> bool {
    let mut rest = text;
    while let Some((_, tail)) = rest.split_once(label) {
        if !tail.trim_start().is_empty() {
            return true;
        }
        rest = tail;
    }
    false
}

fn collect_check_numbers(text: &str, prefix: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|line| check_line_number(line, prefix))
        .map(|(number, _)| number)
        .collect()
}

fn evidence_distribution(text: &str, prefix: &str) -> BTreeMap<String, usize> {
    let mut distribution = BTreeMap::new();
    for (_, state) in text
        .lines()
        .filter_map(|line| check_line_number(line, prefix))
    {
        let key = state.unwrap_or_else(|| "present".to_string());
        *distribution.entry(key).or_insert(0) += 1;
    }
    distribution
}

fn render_list(values: impl Iterator<Item = String>) -> String {
    values.collect::<Vec<_>>().join("、")
}

pub(crate) fn gate_traceability(spec: &SpecContext, selftest: bool) -> Result<i32, String> {
    if selftest {
        let cases = [
            (
                "完整登记",
                "- 缺口 G-01：FR-402 ｜ 责任人：X ｜ 退出条件：Y\n",
                Vec::<String>::new(),
            ),
            (
                "缺责任人",
                "- 缺口 G-02：FR-403 ｜ 退出条件：Y\n",
                vec!["缺口 G-02 缺少责任人".to_string()],
            ),
            (
                "缺退出条件",
                "- 缺口 G-03：FR-404 ｜ 责任人：X\n",
                vec!["缺口 G-03 缺少退出条件".to_string()],
            ),
            (
                "无 FR",
                "- 缺口 G-04：现状 ｜ 责任人：X ｜ 退出条件：Y\n",
                vec!["缺口 G-04 未在首段声明 FR 编号".to_string()],
            ),
        ];
        let mut failures = 0;
        for (name, text, expected) in cases {
            let (_, problems) = parse_gaps(text);
            if problems == expected {
                println!("ok {name}");
            } else {
                failures += 1;
                println!("FAIL {name}：{problems:?} != {expected:?}");
            }
        }
        println!(
            "自检结果： {}",
            if failures == 0 {
                "全部通过".to_string()
            } else {
                format!("{failures} 项失败")
            }
        );
        return Ok(if failures == 0 { 0 } else { 1 });
    }

    let canonical = crate::ledger::resolve(&spec.root, crate::ledger::DEFAULT_SPEC)?;
    let spec_text = canonical.spec()?;
    let tasks = spec.tasks()?;
    let checklist = spec.checklist()?;
    let primary = spec.primary();
    let task_prefix = &spec.rules.task_prefix;
    let check_prefix = &spec.rules.check_prefix;

    let spec_frs: BTreeSet<String> = fr_hits(&spec_text).into_keys().collect();
    let task_frs = fr_hits(&tasks);
    let (check_body, gap_section) = split_gap_section(&checklist);
    let references = check_blocks(check_body, check_prefix);
    let check_frs = fr_hits(&references);
    let task_ids: BTreeSet<String> = task_hits(&tasks, task_prefix).into_keys().collect();
    let check_tasks = task_hits(&references, task_prefix);
    let (registered, mut failures) = parse_gaps(gap_section);

    if !collect_check_numbers(gap_section, check_prefix).is_empty() {
        failures.push(
            "追溯缺口登记节内出现 Check 条目：该节必须恒为文件末节，否则其后的检查点全部脱离审计范围（2026-11-17 实测 88 条被吞）"
                .to_string(),
        );
    }

    let missing_in_tasks: Vec<String> = if primary {
        spec_frs
            .iter()
            .filter(|fr| !task_frs.contains_key(*fr) && !registered.contains_key(*fr))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    if !missing_in_tasks.is_empty() {
        failures.push(format!(
            "FR 未被任务覆盖（且未登记缺口）：{}",
            render_list(missing_in_tasks.iter().map(|fr| format!("FR-{fr}")))
        ));
    }
    let missing_in_checks: Vec<String> = if primary {
        spec_frs
            .iter()
            .filter(|fr| !check_frs.contains_key(*fr) && !registered.contains_key(*fr))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    if !missing_in_checks.is_empty() {
        failures.push(format!(
            "FR 未被验收检查覆盖（且未登记缺口）：{}",
            render_list(missing_in_checks.iter().map(|fr| format!("FR-{fr}")))
        ));
    }
    if !primary {
        let uncovered: Vec<String> = task_ids
            .iter()
            .filter(|task| !check_tasks.contains_key(*task))
            .map(|task| format!("{task_prefix}{task}"))
            .collect();
        if !uncovered.is_empty() {
            failures.push(format!(
                "任务未被任何 Check 引用：{}",
                render_list(uncovered.into_iter())
            ));
        }
    }
    let phantom_gaps: Vec<String> = registered
        .keys()
        .filter(|fr| !spec_frs.contains(*fr))
        .cloned()
        .collect();
    if !phantom_gaps.is_empty() {
        failures.push(format!(
            "缺口登记引用了 spec 中不存在的 FR：{}",
            render_list(phantom_gaps.iter().map(|fr| format!("FR-{fr}")))
        ));
    }
    let stale_gaps: Vec<String> = registered
        .keys()
        .filter(|fr| {
            !phantom_gaps.contains(*fr) && task_frs.contains_key(*fr) && check_frs.contains_key(*fr)
        })
        .cloned()
        .collect();
    if !stale_gaps.is_empty() {
        failures.push(format!(
            "缺口登记已失效（任务与验收均已覆盖，须删除登记）：{}",
            render_list(stale_gaps.iter().map(|fr| format!("FR-{fr}")))
        ));
    }
    let phantom_frs: Vec<String> = task_frs
        .keys()
        .chain(check_frs.keys())
        .filter(|fr| !spec_frs.contains(*fr))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !phantom_frs.is_empty() {
        failures.push(format!(
            "引用了 spec 中不存在的 FR：{}",
            render_list(phantom_frs.iter().map(|fr| format!("FR-{fr}")))
        ));
    }
    let phantom_tasks: Vec<String> = check_tasks
        .keys()
        .filter(|task| !task_ids.contains(*task))
        .cloned()
        .collect();
    if !phantom_tasks.is_empty() {
        failures.push(format!(
            "checklist 引用了 tasks.md 中不存在的任务：{}",
            render_list(
                phantom_tasks
                    .iter()
                    .map(|task| format!("{task_prefix}{task}"))
            )
        ));
    }

    let numbers = collect_check_numbers(check_body, check_prefix);
    let expected: BTreeSet<u32> = (1..=numbers.len() as u32).collect();
    let actual: BTreeSet<u32> = numbers.iter().copied().collect();
    if numbers.len() != actual.len() {
        failures.push("checklist 存在重复编号".to_string());
    }
    if actual != expected {
        let missing: Vec<String> = expected
            .difference(&actual)
            .take(10)
            .map(u32::to_string)
            .collect();
        let extra: Vec<String> = actual
            .difference(&expected)
            .take(10)
            .map(u32::to_string)
            .collect();
        failures.push(format!(
            "checklist 编号不连续（缺 {}，越界 {}）",
            missing.join("、"),
            extra.join("、")
        ));
    }

    let distribution = evidence_distribution(check_body, check_prefix);
    let state_summary = [
        "present",
        "wired",
        "exercised",
        "outcome-supported",
        "missing",
        "unobserved",
        "not-applicable",
    ]
    .iter()
    .map(|state| format!("{state}={}", distribution.get(*state).copied().unwrap_or(0)))
    .collect::<Vec<_>>()
    .join(" ");

    println!(
        "追溯统计：FR={}，任务={}，检查点={}；FR→任务缺 {}，FR→验收缺 {}，幻影 FR {}，幻影任务 {}，已登记缺口 {}",
        spec_frs.len(),
        task_ids.len(),
        numbers.len(),
        missing_in_tasks.len(),
        missing_in_checks.len(),
        phantom_frs.len(),
        phantom_tasks.len(),
        registered.len()
    );
    println!("证据态分布：{state_summary}（ADR-046）");
    if !registered.is_empty() {
        let detail = registered
            .iter()
            .map(|(fr, gap)| format!("FR-{fr}→{gap}"))
            .collect::<Vec<_>>()
            .join("、");
        println!("已登记缺口（不通过，仅免于门禁失败）：{detail}");
    }
    if failures.is_empty() {
        println!("追溯一致：无断链");
        Ok(0)
    } else {
        for failure in &failures {
            println!("断链：{failure}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_ranges_and_composites_expand() {
        let hits = fr_hits("FR-201—210 与 FR-502/503，另见 FR-809。");
        assert!(hits.contains_key("201") && hits.contains_key("210"));
        assert!(hits.contains_key("502") && hits.contains_key("503"));
        assert!(hits.contains_key("809"));
    }

    #[test]
    fn check_blocks_exclude_narrative() {
        // 夹具只用真实 FR 编号（FR-202／203）：源码与注释里出现不存在的 FR 编号
        // 会触发融洽性 A6 幻影引用反例（COH-A6-03）。
        let text = "## 记录\nFR-202 叙述\n- [x] Check 1: [exercised] FR-101\n- [ ] Check 2: FR-102\n## 下一节\nFR-203\n";
        let blocks = check_blocks(text, "Check ");
        assert!(blocks.contains("FR-101") && blocks.contains("FR-102"));
        assert!(!blocks.contains("FR-202") && !blocks.contains("FR-203"));
    }

    #[test]
    fn gap_selftest_cases_match_python() {
        let (_, problems) = parse_gaps("- 缺口 G-01：FR-402 ｜ 责任人：X ｜ 退出条件：Y\n");
        assert!(problems.is_empty());
        let (_, problems) = parse_gaps("- 缺口 G-02：FR-403 ｜ 退出条件：Y\n");
        assert_eq!(problems, vec!["缺口 G-02 缺少责任人"]);
        let (_, problems) = parse_gaps("- 缺口 G-03：FR-404 ｜ 责任人：X\n");
        assert_eq!(problems, vec!["缺口 G-03 缺少退出条件"]);
        let (_, problems) = parse_gaps("- 缺口 G-04：现状 ｜ 责任人：X ｜ 退出条件：Y\n");
        assert_eq!(problems, vec!["缺口 G-04 未在首段声明 FR 编号"]);
    }

    #[test]
    fn task_hits_respect_word_boundaries() {
        let hits = task_hits("T001 与 T002—T004；XT005 不算。", "T");
        assert!(hits.contains_key("001"));
        assert!(hits.contains_key("002") && hits.contains_key("004"));
        assert!(!hits.contains_key("005"));
    }

    #[test]
    fn task_hits_support_custom_prefix() {
        let hits = task_hits("来源：Task ZA-001 与 ZA-003；XZA-005 不算。", "ZA-");
        assert!(hits.contains_key("001"));
        assert!(hits.contains_key("003"));
        assert!(!hits.contains_key("005"));
    }
}
