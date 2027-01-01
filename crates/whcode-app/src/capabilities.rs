//! 扩展能力只读快照（z.J.045；2026-12-27 用户批准“静态只读面”）
//!
//! WHCode 无运行期插件系统（z.J.044 有意差异，LIC-004）。本模块把本仓的扩展
//! 能力（技能、Hook）汇总为**只读**清单，供设置页静态展示：不加载、不执行、
//! 不写文件、不联网。Hook 的命令正文不进入快照，避免把可执行文本带进展示面。

use std::path::Path;

use whcode_domain::WhError;

use crate::hooks::{self, HookEvent};
use crate::skills;

/// 快照里技能条数上限（与 `skills` 扫描同口径）。
pub const MAX_CAPABILITY_SKILLS: usize = 32;

/// 一条技能的只读能力项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillCapability {
    /// 技能名。
    pub name: String,
    /// 技能描述（有界，来自 frontmatter）。
    pub description: String,
}

/// 一条 Hook 的只读能力项（不含命令正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookCapability {
    /// Hook ID。
    pub id: String,
    /// 触发事件名（调试名，如 `SessionStart`）。
    pub event: String,
    /// 命令是否绑定可识别入口脚本（信任覆盖脚本内容，ADR-125）。
    pub has_script_binding: bool,
}

/// 扩展能力只读快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilitySnapshot {
    /// 工作区技能（按扫描序，有界）。
    pub skills: Vec<SkillCapability>,
    /// 工作区 Hook（按注册序，有界）。
    pub hooks: Vec<HookCapability>,
}

/// 汇总工作区技能与 Hook 的只读能力清单。
///
/// # Errors
///
/// 扫描失败或 Hook 配置读取失败时返回对应错误；坏条目由底层模块分级跳过，
/// 不影响快照其余部分。
pub fn capability_snapshot(workspace: &Path) -> Result<CapabilitySnapshot, WhError> {
    let (entries, _warnings) = skills::scan_skills(workspace)?;
    let registry = hooks::load_workspace_hooks(workspace)?;
    let skills_snapshot = entries
        .iter()
        .take(MAX_CAPABILITY_SKILLS)
        .map(|entry| SkillCapability {
            name: entry.name.clone(),
            description: entry.description.clone(),
        })
        .collect();
    let hooks_snapshot = registry
        .hooks()
        .iter()
        .take(hooks::MAX_HOOKS)
        .map(|definition| HookCapability {
            id: definition.id.clone(),
            event: hook_event_label(definition.event),
            has_script_binding: definition.script_sha256.is_some(),
        })
        .collect();
    Ok(CapabilitySnapshot {
        skills: skills_snapshot,
        hooks: hooks_snapshot,
    })
}

fn hook_event_label(event: HookEvent) -> String {
    format!("{event:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let _seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-caps-test").expect("创建临时目录");
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        let skill_dir = dir.join(".whcode/skills/read-guide");
        std::fs::create_dir_all(&skill_dir).expect("建技能目录");
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: read-guide\ndescription: 读取文件的指南\n---\n正文\n",
        )
        .expect("写 SKILL.md");
        dir
    }

    #[test]
    fn empty_workspace_has_empty_snapshot() {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-caps-empty").expect("创建临时目录");
        let dir_checked = dir.display().to_string();
        assert!(!dir_checked.contains(".."));
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建空目录");
        let snapshot = capability_snapshot(&dir).expect("快照");
        assert!(snapshot.skills.is_empty());
        assert!(snapshot.hooks.is_empty());
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_lists_skill_without_executing() {
        let ws = workspace();
        let snapshot = capability_snapshot(&ws).expect("快照");
        assert_eq!(snapshot.skills.len(), 1);
        assert_eq!(snapshot.skills[0].name, "read-guide");
        assert_eq!(snapshot.skills[0].description, "读取文件的指南");
        let _cleanup = std::fs::remove_dir_all(&ws);
    }
}
