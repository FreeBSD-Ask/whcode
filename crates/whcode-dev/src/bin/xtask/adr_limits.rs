//! `adr-limits` 门禁：新 ADR 必须含“已知限制／失效条件”承载节（FR-763／ADR-060 项 J）。
//!
//! 等价目标：`.github/scripts/check-adr-limits.py`。只做结构检查，不判定失效条件是否充分。
//! 存量 ADR-001—ADR-062 与 ADR-DB-BUILD.md 豁免；豁免不是永久权利（修订时补节）。

use std::path::Path;

const LEGACY_MAX_ADR: u32 = 62;
const KNOWN_LIMIT_WORDS: [&str; 2] = ["已知限制", "失效条件"];
const SECTION_BODY_WINDOW: usize = 20;

fn numbered_adr(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("ADR-")?;
    let digits_end = rest.find('-')?;
    let number: u32 = rest[..digits_end].parse().ok()?;
    let slug = &rest[digits_end + 1..];
    let stem = slug.strip_suffix(".md")?;
    if stem.is_empty() {
        return None;
    }
    Some(number)
}

fn is_legacy(name: &str) -> bool {
    if name == "ADR-DB-BUILD.md" {
        return true;
    }
    match numbered_adr(name) {
        Some(number) => number <= LEGACY_MAX_ADR,
        None => true,
    }
}

fn heading_level(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let hashes = trimmed
        .chars()
        .take_while(|character| *character == '#')
        .count();
    (2..=6).contains(&hashes).then_some(hashes)
}

fn has_section(lines: &[&str]) -> bool {
    for (index, line) in lines.iter().enumerate() {
        let heading = heading_level(line)
            .filter(|_| KNOWN_LIMIT_WORDS.iter().any(|word| line.contains(word)));
        let bold_lead =
            line.trim_start().starts_with("- **") || line.trim_start().starts_with("* **");
        let bold_lead = bold_lead && KNOWN_LIMIT_WORDS.iter().any(|word| line.contains(word));
        if heading.is_none() && !bold_lead {
            continue;
        }
        if let Some(level) = heading {
            for follower in lines.iter().skip(index + 1).take(SECTION_BODY_WINDOW) {
                let stripped = follower.trim();
                if stripped.is_empty() {
                    continue;
                }
                if stripped.starts_with('#') {
                    let follower_level = stripped
                        .chars()
                        .take_while(|character| *character == '#')
                        .count();
                    if follower_level <= level {
                        break;
                    }
                    continue;
                }
                return true;
            }
            continue;
        }
        if let Some((_, body)) = line.split_once('：')
            && !body.trim().is_empty()
        {
            return true;
        }
    }
    false
}

pub(crate) fn gate_adr_limits(root: &Path, verbose: bool) -> Result<i32, String> {
    let adr_dir = root.join("docs/adr");
    if !adr_dir.is_dir() {
        return Err(format!("缺少 ADR 目录 {}", adr_dir.display()));
    }
    let mut entries: Vec<_> = std::fs::read_dir(&adr_dir)
        .map_err(|err| format!("读取 {} 失败：{err}", adr_dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    entries.sort();
    let mut failures = Vec::new();
    let mut inspected = 0_usize;
    let mut exempted = 0_usize;
    for path in entries {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        if name == "README.md" || is_legacy(&name) {
            exempted += 1;
            if verbose {
                println!("SKIP {name}（存量白名单）");
            }
            continue;
        }
        inspected += 1;
        let text = std::fs::read_to_string(&path).map_err(|err| format!("{name}: {err}"))?;
        let lines: Vec<&str> = text.lines().collect();
        if !has_section(&lines) {
            failures.push(format!(
                "FAIL: {name} 缺少“已知限制／失效条件”承载节（FR-763；标题或粗体引导 + 正文，二者其一）"
            ));
        } else if verbose {
            println!("OK   {name}");
        }
    }
    if failures.is_empty() {
        println!("adr-limits: OK（新 ADR {inspected} 份合规，存量豁免 {exempted} 份）");
        Ok(0)
    } else {
        for failure in &failures {
            println!("{failure}");
        }
        println!("提示：补节后重跑；确属存量遗漏时改 LEGACY_MAX_ADR 需在本脚本复审触发中说明。");
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_adr_requires_slug_and_markdown() {
        assert_eq!(numbered_adr("ADR-105-whcode4.md"), Some(105));
        assert_eq!(numbered_adr("ADR-62-x.md"), Some(62));
        assert_eq!(numbered_adr("ADR-1-.md"), None, "空 slug 不算编号 ADR");
        assert_eq!(numbered_adr("ADR-1-x.txt"), None);
        assert_eq!(numbered_adr("README.md"), None);
    }

    #[test]
    fn legacy_boundary_is_62() {
        assert!(is_legacy("ADR-62-x.md"));
        assert!(!is_legacy("ADR-63-x.md"));
        assert!(is_legacy("ADR-DB-BUILD.md"));
        assert!(is_legacy("notes.md"));
    }

    #[test]
    fn heading_with_body_passes() {
        let lines = ["## 已知限制与失效条件", "", "正文。"];
        assert!(has_section(&lines));
    }

    #[test]
    fn heading_followed_by_same_level_heading_fails() {
        let lines = ["## 已知限制", "## 其他", "正文"];
        assert!(!has_section(&lines));
    }

    #[test]
    fn bold_lead_with_body_passes() {
        let lines = ["- **将来失效条件与复审触发**：上游变化时复审。"];
        assert!(has_section(&lines));
    }

    #[test]
    fn bold_lead_without_body_fails() {
        let lines = ["- **失效条件**："];
        assert!(!has_section(&lines));
    }
}
