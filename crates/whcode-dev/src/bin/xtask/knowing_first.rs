//! `knowing-first` 门禁：知难行易落点与未勾选任务认知卡标注（宪法原则 X）。
//!
//! 等价目标：`.github/scripts/check-knowing-first.py`。只验证结构完整，不验证“知”是否正确；
//! 通过本门禁不得宣称理解正确。

use crate::ledger::SpecContext;

/// 每项为（相对仓库根路径，必需子串）；子串为字面匹配，不做语义解读。
const TOUCHPOINTS: [(&str, &[&str]); 18] = [
    (
        ".specify/memory/constitution.md",
        &[
            "### X. 知难行易",
            "docs/guides/knowing-before-doing.md",
            "**Version**: 1.2.0",
            "**Last Amended**: 2026-10-29",
            "问题：",
            "备选方案：",
            "影响范围：",
            "迁移计划：",
        ],
    ),
    (
        "docs/adr/ADR-049-constitution-knowing-before-doing.md",
        &["知难行易", "已批准", "复审触发"],
    ),
    (
        "docs/guides/knowing-before-doing.md",
        &[
            "## 1. 来源与证据",
            "## 2. 命题",
            "## 3. 任务认知卡",
            "## 4. 门禁落点",
            "## 5. 反例",
            "## 6. 正负和解",
            "## 7. 复审触发",
            "## 8. 局限",
        ],
    ),
    (
        "AGENTS.md",
        &[
            "知难行易（任务认知先于手段）",
            "docs/guides/knowing-before-doing.md",
            "whcode-xtask -- knowing-first",
            "任务认知卡",
        ],
    ),
    (
        "docs/guides/philosophy.md",
        &["## 11. 知难行易", "knowing-before-doing.md"],
    ),
    (
        "docs/guides/yike-philosophy.md",
        &[
            "知难行易",
            "file_id 22, block 3—4",
            "knowing-before-doing.md",
        ],
    ),
    (
        "docs/guides/software-engineering-process.md",
        &["知难行易（原则 X）", "任务认知卡"],
    ),
    (
        "docs/guides/requirements-engineering.md",
        &["## 2.1 任务认知卡先于 FR", "任务认知卡先于 FR"],
    ),
    ("docs/guides/pr-checklist.md", &["任务认知先于手段"]),
    ("docs/guides/README.md", &["knowing-before-doing.md"]),
    (
        "engineering-doctrine/00-philosophy.md",
        &["## 11. 知难行易", "任务认知卡"],
    ),
    ("engineering-doctrine/01-process.md", &["任务认知卡"]),
    (
        "engineering-doctrine/templates/AGENTS.template.md",
        &["知难行易"],
    ),
    (
        "engineering-doctrine/templates/spec.template.md",
        &["## 0. 任务认知卡"],
    ),
    (
        "engineering-doctrine/templates/pr-checklist.template.md",
        &["任务认知先于手段"],
    ),
    (
        "engineering-doctrine/templates/tasks.template.md",
        &["任务认知卡"],
    ),
    (
        ".specify/templates/tasks-template.md",
        &["Task Cognition Precondition"],
    ),
    (
        "specs/001-whcode-harness/tasks.md",
        &[
            "## 全局执行前置：知难行易（任务认知卡）",
            "T001—T220",
            "已勾选任务不补写",
        ],
    ),
];

fn task_number<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = line.strip_prefix("- [ ] ")?;
    let rest = rest.strip_prefix(prefix)?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    (digits > 0).then(|| &rest[..digits])
}

fn check_tasks(text: &str, prefix: &str) -> (usize, usize, Vec<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let mut unchecked = 0_usize;
    let mut annotated = 0_usize;
    let mut failures = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let Some(task) = task_number(lines[index], prefix) else {
            index += 1;
            continue;
        };
        let mut end = index + 1;
        while end < lines.len() {
            let line = lines[end];
            if line.starts_with("- [") || line.starts_with('#') || line.trim().is_empty() {
                break;
            }
            end += 1;
        }
        let block = lines[index..end].join("\n");
        unchecked += 1;
        if block.contains("任务认知卡") {
            annotated += 1;
        } else {
            failures.push(format!("FAIL: 未勾选任务 {prefix}{task} 缺少认知卡标注"));
        }
        index = end;
    }
    (unchecked, annotated, failures)
}

pub(crate) fn gate_knowing_first(spec: &SpecContext) -> Result<i32, String> {
    let mut failures = Vec::new();
    for (relative, required) in TOUCHPOINTS {
        if !spec.primary() && relative == "specs/001-whcode-harness/tasks.md" {
            continue;
        }
        let path = spec.root.join(relative);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                failures.push(format!("FAIL: {relative} 不存在"));
                continue;
            }
        };
        for needle in required {
            if !text.contains(needle) {
                failures.push(format!("FAIL: {relative} 缺少 {needle}"));
            }
        }
    }
    let tasks = spec.tasks()?;
    let (_, annotated, task_failures) = check_tasks(&tasks, &spec.rules.task_prefix);
    failures.extend(task_failures);
    if failures.is_empty() {
        println!(
            "knowing-first: OK（{} 个落点、{annotated} 个未勾选任务带认知卡标注）",
            TOUCHPOINTS.len()
        );
        Ok(0)
    } else {
        for failure in &failures {
            println!("{failure}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchecked_task_with_card_passes() {
        let text = "- [ ] T001 任务\n  （任务认知卡：方向）\n";
        let (unchecked, annotated, failures) = check_tasks(text, "T");
        assert_eq!(unchecked, 1);
        assert_eq!(annotated, 1);
        assert!(failures.is_empty());
    }

    #[test]
    fn unchecked_task_without_card_fails() {
        let text = "- [ ] T001 任务\n  继续描述\n";
        let (_, _, failures) = check_tasks(text, "T");
        assert_eq!(failures.len(), 1);
    }

    #[test]
    fn checked_task_is_ignored() {
        let text = "- [x] T001 任务\n\n- [ ] T002 任务\n  （任务认知卡）\n";
        let (unchecked, annotated, failures) = check_tasks(text, "T");
        assert_eq!(unchecked, 1);
        assert_eq!(annotated, 1);
        assert!(failures.is_empty());
    }

    #[test]
    fn block_ends_at_next_task_or_heading() {
        let text = "- [ ] T001 任务\n- [ ] T002 任务\n  任务认知卡\n";
        let (unchecked, annotated, failures) = check_tasks(text, "T");
        assert_eq!(unchecked, 2);
        assert_eq!(annotated, 1);
        assert_eq!(failures.len(), 1);
    }

    #[test]
    fn custom_prefix_is_scanned() {
        let text = "- [ ] ZA-001 任务\n  （任务认知卡：方向）\n";
        let (unchecked, annotated, failures) = check_tasks(text, "ZA-");
        assert_eq!(unchecked, 1);
        assert_eq!(annotated, 1);
        assert!(failures.is_empty());
    }
}
