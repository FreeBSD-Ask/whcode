//! # 技能扫描器（FR-735、ADR-053）
//!
//! 扫描 `.whcode/skills/<name>/SKILL.md`，解析 frontmatter（name + description），
//! 返回结构化列表。坏文件跳过并记 warning（不 panic、不静默）。
//!
//! 治理（BH 骨，ADR-053 §2.2）：SKILL.md 引用的相对路径文件必须存在——可达性
//! 门禁由 [`validate_references`] 强制。

use std::path::Path;
use whcode_domain::{ErrorCode, WhError};

/// 已解析的技能描述（ADR-053 §2.3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillEntry {
    /// 技能名（frontmatter `name` 或目录名回退）。
    pub name: String,
    /// 描述（frontmatter `description`，截 200 字符）。
    pub description: String,
    /// SKILL.md 绝对路径。
    pub path: std::path::PathBuf,
}

/// 扫描诊断上限（去重后；其余只计数量，不无限累积）。
pub const MAX_SCAN_DIAGNOSTICS: usize = 32;

/// 扫描诊断收集器：去重、保序、有界。
#[derive(Default)]
struct Diagnostics {
    seen: std::collections::BTreeSet<String>,
    list: Vec<String>,
    suppressed: usize,
}

impl Diagnostics {
    fn push(&mut self, message: String) {
        if !self.seen.insert(message.clone()) {
            return;
        }
        if self.list.len() < MAX_SCAN_DIAGNOSTICS {
            self.list.push(message);
        } else {
            self.suppressed += 1;
        }
    }

    fn finish(mut self) -> Vec<String> {
        if self.suppressed > 0 {
            self.list
                .push(format!("另有 {} 条诊断未列出", self.suppressed));
        }
        self.list
    }
}

/// 常态缺失：不存在或不是目录（与 4.2.0 上游同口径，不记诊断）。
fn is_normal_absence(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

/// 技能发现根（项目内，按优先级从高到低）：WHCode 原生 `.whcode/skills`，上游兼容
/// `.zcode/skills` 与 `.agents/skills`（同级 `.zcode` 优先于 `.agents`，
/// `apps/zcode-cli/docs/usage/08-skills.md`）。
const SKILL_ROOTS: [&str; 3] = [".whcode/skills", ".zcode/skills", ".agents/skills"];

/// 扫描工作区的技能目录（FR-735；诊断分级 FR-841；z.H.033 发现路径）。
///
/// 不递归；每个子目录下有 `SKILL.md` 即收录。发现根按 `SKILL_ROOTS` 顺序扫描，
/// 同名技能由前序根优先（后序根的同名条目跳过并记诊断）。
/// 坏文件（无 frontmatter 或解析失败）跳过并返回 warnings。
/// 根目录不存在不记诊断；根目录其它读取失败记一条根级诊断且结果为空；
/// 单个条目失败只跳过该条目并记条目级诊断，同根其余技能照常加载。
///
/// # Errors
///
/// 工作区不存在时返回 [`WhError`]（目录缺失返回空列表，不是错误）。
pub fn scan_skills(workspace: &Path) -> Result<(Vec<SkillEntry>, Vec<String>), WhError> {
    let mut entries = Vec::new();
    let mut diagnostics = Diagnostics::default();
    let mut seen: Vec<String> = Vec::new();
    for root in SKILL_ROOTS {
        let skills_dir = workspace.join(root);
        let read_dir = match std::fs::read_dir(&skills_dir) {
            Ok(read_dir) => read_dir,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                diagnostics.push(format!(
                    "技能根目录扫描失败（{}）：{err}",
                    skills_dir.display()
                ));
                continue;
            }
        };
        let mut dirs: Vec<_> = Vec::new();
        for entry in read_dir {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    diagnostics.push(format!("技能条目读取失败：{err}"));
                    continue;
                }
            };
            match entry.file_type() {
                Ok(file_type) if file_type.is_dir() => dirs.push(entry.path()),
                Ok(_) => {}
                Err(err) if is_normal_absence(err.kind()) => {}
                Err(err) => diagnostics.push(format!(
                    "技能条目不可读（{}）：{err}",
                    entry.path().display()
                )),
            }
        }
        dirs.sort();
        for dir in dirs {
            let skill_path = dir.join("SKILL.md");
            let content = match std::fs::read_to_string(&skill_path) {
                Ok(content) => content,
                Err(err) if is_normal_absence(err.kind()) => {
                    diagnostics.push(format!("跳过（无 SKILL.md）：{}", dir.display()));
                    continue;
                }
                Err(err) => {
                    diagnostics.push(format!("跳过（{}）：{err}", skill_path.display()));
                    continue;
                }
            };
            let (name, description) = match parse_frontmatter(&content) {
                Ok(pair) => pair,
                Err(err) => {
                    diagnostics.push(format!("跳过（{}）：{err}", skill_path.display()));
                    continue;
                }
            };
            if seen.iter().any(|seen_name| seen_name == &name) {
                diagnostics.push(format!(
                    "跳过（同名技能已在前序根收录）：{}",
                    skill_path.display()
                ));
                continue;
            }
            seen.push(name.clone());
            entries.push(SkillEntry {
                name,
                description,
                path: skill_path,
            });
        }
    }
    Ok((entries, diagnostics.finish()))
}

/// 解析 SKILL.md frontmatter：`---\nname: X\ndescription: Y\n---`。
/// 坏 frontmatter（无闭合或无 name）返回 [`WhError`]。
fn parse_frontmatter(content: &str) -> Result<(String, String), WhError> {
    let err = |msg: &str| WhError::invalid_state(format!("SKILL.md frontmatter 解析失败：{msg}"));
    let trimmed = content.trim_start();
    let rest = trimmed
        .strip_prefix("---")
        .ok_or_else(|| err("缺少 --- 起始"))?;
    let end = rest.find("\n---").ok_or_else(|| err("缺少 --- 闭合"))?;
    let frontmatter = &rest[..end];
    let mut name = String::new();
    let mut description = String::new();
    for line in frontmatter.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("name:") {
            name = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("description:") {
            description = value.trim().to_string();
        }
    }
    if name.is_empty() {
        return Err(err("frontmatter 缺少 name 字段"));
    }
    if description.chars().count() > 200 {
        description = description.chars().take(200).collect();
    }
    Ok((name, description))
}

/// 单个 SKILL.md 的读取上限（1 MiB）：技能是文档，不是数据文件；超限显式拒绝。
pub const MAX_SKILL_SOURCE_BYTES: u64 = 1024 * 1024;

/// 导入时允许复制的最大文件数（防超大目录）。
pub const MAX_IMPORT_FILES: usize = 256;

/// 导入时允许复制的最大总体积（32 MiB）。
pub const MAX_IMPORT_BYTES: usize = 32 * 1024 * 1024;

/// SKILL.md 去掉 frontmatter 后的正文（`---` 闭合行之后的部分）。
fn body_after_frontmatter(content: &str) -> &str {
    let trimmed = content.trim_start();
    let Some(rest) = trimmed.strip_prefix("---") else {
        return content;
    };
    let Some(end) = rest.find("\n---") else {
        return content;
    };
    let after = &rest[end + 4..];
    after.strip_prefix('\n').unwrap_or(after)
}

/// 行首围栏标记（至少 3 个连续的 `` ` `` 或 `~`）及其长度。
fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|c| *c == marker).count();
    (len >= 3).then_some((marker, len))
}

/// 剥离 Markdown 围栏代码块后的正文行（围栏成对，开栏可带语言后缀）。
///
/// 围栏内的示例链接不是真实引用；未闭合的围栏按 CommonMark 语义延续到文末。
fn lines_outside_fences(content: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some((marker, len)) = fence {
            let run = trimmed.chars().take_while(|c| *c == marker).count();
            // 闭栏：同种标记、不短于开栏、行尾只有空白（不接受语言后缀）。
            if run >= len && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        match fence_marker(trimmed) {
            Some(opened) => fence = Some(opened),
            None => lines.push(line),
        }
    }
    lines
}

/// 正文中 `](relative/path)` 形式的引用（去重、保持出现顺序；跳过 URL、锚点与围栏代码内的示例）。
pub fn references(content: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in lines_outside_fences(content) {
        let mut search = line;
        while let Some(pos) = search.find("](") {
            let rest = &search[pos + 2..];
            let Some(close) = rest.find(')') else { break };
            let path = rest[..close].trim();
            if path.starts_with("http")
                || path.starts_with('#')
                || path.contains("://")
                || path.is_empty()
            {
                search = &rest[close + 1..];
                continue;
            }
            let clean = path.trim_start_matches("./");
            if !clean.is_empty() && !clean.contains("..") && !found.iter().any(|item| item == clean)
            {
                found.push(clean.to_string());
            }
            search = &rest[close + 1..];
        }
    }
    found
}

/// 工作区技能目录访问口（工具层 [`whcode_tools::SkillCatalog`] 的实现；扫描与解析只有一份）。
#[derive(Debug)]
pub struct WorkspaceSkillCatalog;

fn relative_path(workspace: &Path, path: &Path) -> String {
    path.strip_prefix(workspace)
        .unwrap_or(path)
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

impl whcode_tools::SkillCatalog for WorkspaceSkillCatalog {
    fn list(&self, workspace: &Path) -> Result<Vec<whcode_tools::SkillSummary>, WhError> {
        let (entries, _) = scan_skills(workspace)?;
        Ok(entries
            .into_iter()
            .map(|entry| whcode_tools::SkillSummary {
                path: relative_path(workspace, &entry.path),
                name: entry.name,
                description: entry.description,
            })
            .collect())
    }

    fn read(&self, workspace: &Path, name: &str) -> Result<whcode_tools::SkillDocument, WhError> {
        let (entries, _) = scan_skills(workspace)?;
        let entry = entries
            .into_iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| {
                WhError::new(
                    ErrorCode::NotFound,
                    format!(
                        "技能 {name} 不存在：可用技能见 skill 工具列表（.whcode/skills/<name>/SKILL.md）"
                    ),
                )
            })?;
        let size = std::fs::metadata(&entry.path)
            .map_err(|err| {
                WhError::new(
                    ErrorCode::IoError,
                    format!("读取技能文件 {} 失败：{err}", entry.path.display()),
                )
            })?
            .len();
        if size > MAX_SKILL_SOURCE_BYTES {
            return Err(WhError::invalid_state(format!(
                "技能文件 {} 有 {size} 字节，超过 {MAX_SKILL_SOURCE_BYTES} 上限；技能应是文档而不是数据文件",
                entry.path.display()
            )));
        }
        let content = std::fs::read_to_string(&entry.path).map_err(|err| {
            WhError::new(
                ErrorCode::IoError,
                format!("读取技能文件 {} 失败：{err}", entry.path.display()),
            )
        })?;
        Ok(whcode_tools::SkillDocument {
            path: relative_path(workspace, &entry.path),
            name: entry.name,
            description: entry.description,
            body: body_after_frontmatter(&content).to_string(),
            references: references(body_after_frontmatter(&content)),
        })
    }
}

/// 可达性校验（FR-735、ADR-053 §2.2）：SKILL.md 中 `](relative/path)` 引用的
/// 相对路径文件必须存在于同一技能目录下；缺失返回错误列表（空 = 全通过）。
pub fn validate_references(skill_dir: &Path, content: &str) -> Vec<String> {
    references(content)
        .into_iter()
        .filter(|reference| !skill_dir.join(reference).exists())
        .map(|reference| format!("引用不存在：{}", skill_dir.join(reference).display()))
        .collect()
}

/// 导入方式（第一批只支持复制；软链需平台 junction 协助，登记为缺口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// 完整复制到工作区技能目录。
    Copy,
}

/// 导入结果（用于计数与展示；不含正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// 目标技能目录（工作区内相对路径）。
    pub target: std::path::PathBuf,
    /// 复制的文件数。
    pub files: usize,
    /// 复制的总字节数。
    pub bytes: usize,
}

/// 从外部目录导入技能到工作区（T449／FR-820）。
///
/// 目标固定为 `<workspace>/.whcode/skills/<target_name>/`；**目标已存在则拒绝**
/// （不覆盖现有技能，与 whcode 导入策略一致）。SKILL.md 必须存在且 frontmatter
/// 合法；递归复制时跳过符号链接，文件数 ≤ [`MAX_IMPORT_FILES`]、总体积 ≤
/// [`MAX_IMPORT_BYTES`]，超出即拒绝（不复制一半）。
///
/// # Errors
///
/// 目标名非法、源目录无 `SKILL.md`、目标已存在、越界或写失败时返回 [`WhError`]。
pub fn import_external_skill(
    workspace: &Path,
    source: &Path,
    target_name: &str,
    _mode: ImportMode,
) -> Result<ImportOutcome, WhError> {
    let name = target_name.trim();
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
    {
        return Err(WhError::invalid_state(
            "目标技能名非法（限 64 字符、字母数字下划线连字符）",
        ));
    }
    if !source.is_dir() {
        return Err(WhError::invalid_state(format!(
            "外部技能目录不存在：{}",
            source.display()
        )));
    }
    let skill_source = source.join("SKILL.md");
    if !skill_source.is_file() {
        return Err(WhError::invalid_state("源目录没有 SKILL.md"));
    }
    if std::fs::metadata(&skill_source)
        .map(|meta| meta.len() > MAX_SKILL_SOURCE_BYTES)
        .unwrap_or(true)
    {
        return Err(WhError::invalid_state(format!(
            "SKILL.md 超过 {MAX_SKILL_SOURCE_BYTES} 字节"
        )));
    }
    let _skill_content =
        std::fs::read_to_string(&skill_source).map_err(|err| WhError::io("读取 SKILL.md", &err))?;
    parse_frontmatter(&_skill_content)?;

    let dest = workspace.join(".whcode").join("skills").join(name);
    if dest.exists() {
        return Err(WhError::invalid_state(format!(
            "目标技能已存在（不覆盖）：{}",
            dest.display()
        )));
    }
    std::fs::create_dir_all(&dest).map_err(|err| WhError::io("创建目标目录", &err))?;

    let mut queue = vec![source.to_path_buf()];
    let mut files = 0usize;
    let mut bytes = 0usize;
    while let Some(dir) = queue.pop() {
        let read_dir = std::fs::read_dir(&dir).map_err(|err| WhError::io("读取源目录", &err))?;
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue; // 不跟随符号链接，防止越界
            }
            if file_type.is_dir() {
                queue.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            files += 1;
            if files > MAX_IMPORT_FILES {
                return Err(WhError::invalid_state(format!(
                    "导入文件数超过上限 {MAX_IMPORT_FILES}，未写入"
                )));
            }
            let len = entry
                .metadata()
                .map(|meta| meta.len() as usize)
                .unwrap_or(0);
            bytes = bytes.saturating_add(len);
            if bytes > MAX_IMPORT_BYTES {
                return Err(WhError::invalid_state(format!(
                    "导入体积超过上限 {MAX_IMPORT_BYTES} 字节，未写入"
                )));
            }
            let relative = path.strip_prefix(source).map_err(|err| {
                WhError::new(ErrorCode::InvalidState, format!("相对路径计算失败：{err}"))
            })?;
            let target = dest.join(relative);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|err| WhError::io("创建子目录", &err))?;
            }
            std::fs::copy(&path, &target).map_err(|err| WhError::io("复制文件", &err))?;
        }
    }
    Ok(ImportOutcome {
        target: dest,
        files,
        bytes,
    })
}

// ---- 技能锁只读校验（z.H.035；2026-12-27 用户批准；ADR-053 修订）----
//
// 上游 `skills-lock.json` 曾因“无代码消费者”被列为反面教材（ADR-053 决策 2）。
// 本模块给它一个**只读**消费者：读锁、逐条比对本地 SKILL.md 的 SHA-256；
// 不下载、不写入、不联网、不执行技能。分发仍不排期（LIC-013）。

/// 锁文件上限：64 KiB、最多 64 条（与上游 skills-lock.json v1 同形）。
pub const MAX_SKILL_LOCK_BYTES: u64 = 64 * 1024;
/// 锁文件条目上限。
pub const MAX_SKILL_LOCK_ENTRIES: usize = 64;

/// 校验结果类别（只读语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillLockStatus {
    /// 本地文件 SHA-256 与锁一致。
    Match,
    /// 本地文件存在但哈希与锁不符（漂移）。
    HashMismatch,
    /// 锁声明了该技能但本地文件缺失。
    MissingLocal,
    /// `skillPath` 非法（空、超长、绝对路径或含 `..`）。
    InvalidPath,
    /// 本地文件读取失败（权限等）。
    Unreadable,
}

/// 单条锁校验结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLockCheck {
    /// 技能名（锁文件键）。
    pub name: String,
    /// 校验类别。
    pub status: SkillLockStatus,
}

/// 只读校验报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillLockReport {
    /// 锁文件是否存在（不存在＝无锁，本地技能全部计入 `unlocked_local`）。
    pub lock_present: bool,
    /// 锁内逐条校验结果（按技能名排序）。
    pub entries: Vec<SkillLockCheck>,
    /// 本地已安装但锁未声明的技能名（扫描序，有界）。
    pub unlocked_local: Vec<String>,
}

impl SkillLockReport {
    /// 是否存在任何不一致（哈希漂移、缺本地、非法路径、不可读）。
    pub fn is_consistent(&self) -> bool {
        self.entries
            .iter()
            .all(|check| matches!(check.status, SkillLockStatus::Match))
    }
}

/// 只读校验工作区 `skills-lock.json` 与本地 `.whcode/skills/*` 的一致性。
///
/// 语义：读锁文件、逐条比对本地 `SKILL.md` 的 SHA-256；不下载、不写入、不联网、
/// 不执行技能。锁文件缺失返回空报告（`lock_present = false`），本地技能全部
/// 列入 `unlocked_local`。
pub fn verify_skill_lock(workspace: &Path) -> Result<SkillLockReport, WhError> {
    let lock_path = workspace.join("skills-lock.json");
    let (entries, _warnings) = scan_skills(workspace)?;
    let mut report = SkillLockReport::default();
    let raw = match std::fs::read(&lock_path) {
        Ok(bytes) => {
            if bytes.len() as u64 > MAX_SKILL_LOCK_BYTES {
                return Err(WhError::new(
                    ErrorCode::InvalidState,
                    "skills-lock.json 超过 64 KiB 上限".to_string(),
                ));
            }
            String::from_utf8(bytes).map_err(|_| {
                WhError::new(
                    ErrorCode::InvalidState,
                    "skills-lock.json 不是 UTF-8".to_string(),
                )
            })?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            report.unlocked_local = entries.iter().map(|entry| entry.name.clone()).collect();
            return Ok(report);
        }
        Err(_) => {
            return Err(WhError::new(
                ErrorCode::RuntimeUnavailable,
                "读取 skills-lock.json 失败".to_string(),
            ));
        }
    };
    let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|_| {
        WhError::new(
            ErrorCode::InvalidState,
            "skills-lock.json 不是合法 JSON".to_string(),
        )
    })?;
    if parsed.get("version").and_then(|value| value.as_u64()) != Some(1) {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "skills-lock.json version 必须为 1".to_string(),
        ));
    }
    let skills = parsed
        .get("skills")
        .and_then(|value| value.as_object())
        .ok_or_else(|| {
            WhError::new(
                ErrorCode::InvalidState,
                "skills-lock.json 缺 skills 对象".to_string(),
            )
        })?;
    if skills.len() > MAX_SKILL_LOCK_ENTRIES {
        return Err(WhError::new(
            ErrorCode::InvalidState,
            "skills-lock.json 条目超过 64 条上限".to_string(),
        ));
    }
    report.lock_present = true;
    let mut locked_names: Vec<String> = Vec::with_capacity(skills.len());
    for (name, value) in skills {
        locked_names.push(name.clone());
        let skill_path = value
            .get("skillPath")
            .and_then(|field| field.as_str())
            .unwrap_or("");
        let computed = value
            .get("computedHash")
            .and_then(|field| field.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        report.entries.push(SkillLockCheck {
            name: name.clone(),
            status: check_locked_skill(workspace, skill_path, &computed),
        });
    }
    report
        .entries
        .sort_by(|left, right| left.name.cmp(&right.name));
    report.unlocked_local = entries
        .iter()
        .map(|entry| entry.name.clone())
        .filter(|name| !locked_names.iter().any(|locked| locked == name))
        .collect();
    Ok(report)
}

fn check_locked_skill(workspace: &Path, skill_path: &str, computed: &str) -> SkillLockStatus {
    if skill_path.is_empty()
        || skill_path.len() > 1024
        || skill_path.contains("..")
        || Path::new(skill_path).is_absolute()
    {
        return SkillLockStatus::InvalidPath;
    }
    let bytes = match std::fs::read(workspace.join(skill_path)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return SkillLockStatus::MissingLocal;
        }
        Err(_) => return SkillLockStatus::Unreadable,
    };
    if sha256_hex(&bytes) == computed {
        SkillLockStatus::Match
    } else {
        SkillLockStatus::HashMismatch
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL_MD: &str =
        "---\nname: read-guide\ndescription: 读取文件的指南\n---\n参见 [detail](detail.md)\n";

    fn lock_json(entries: &str) -> String {
        format!("{{\"version\":1,\"skills\":{{{entries}}}}}")
    }

    #[test]
    fn skill_lock_without_file_reports_all_unlocked() {
        let ws = workspace();
        let report = verify_skill_lock(&ws).expect("校验");
        assert!(!report.lock_present);
        assert!(report.is_consistent());
        assert_eq!(report.unlocked_local, vec!["read-guide".to_string()]);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_lock_matches_sha256() {
        let ws = workspace();
        let hash = sha256_hex(SKILL_MD.as_bytes());
        std::fs::write(
            ws.join("skills-lock.json"),
            lock_json(&format!(
                "\"read-guide\":{{\"skillPath\":\".whcode/skills/read-guide/SKILL.md\",\"computedHash\":\"{hash}\"}}"
            )),
        )
        .expect("写锁");
        let report = verify_skill_lock(&ws).expect("校验");
        assert!(report.lock_present);
        assert!(report.is_consistent());
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].status, SkillLockStatus::Match);
        assert!(report.unlocked_local.is_empty());
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_lock_detects_hash_mismatch() {
        let ws = workspace();
        std::fs::write(
            ws.join("skills-lock.json"),
            lock_json("\"read-guide\":{\"skillPath\":\".whcode/skills/read-guide/SKILL.md\",\"computedHash\":\"deadbeef\"}"),
        )
        .expect("写锁");
        let report = verify_skill_lock(&ws).expect("校验");
        assert!(!report.is_consistent());
        assert_eq!(report.entries[0].status, SkillLockStatus::HashMismatch);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_lock_reports_missing_local_and_traversal() {
        let ws = workspace();
        std::fs::write(
            ws.join("skills-lock.json"),
            lock_json("\"a\":{\"skillPath\":\".whcode/skills/absent/SKILL.md\",\"computedHash\":\"00\"},\"b\":{\"skillPath\":\"../../etc/passwd\",\"computedHash\":\"00\"}"),
        )
        .expect("写锁");
        let report = verify_skill_lock(&ws).expect("校验");
        let status_of = |name: &str| {
            report
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .map(|entry| entry.status)
                .expect("条目存在")
        };
        assert_eq!(status_of("a"), SkillLockStatus::MissingLocal);
        assert_eq!(status_of("b"), SkillLockStatus::InvalidPath);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_lock_rejects_bad_json_and_version() {
        let ws = workspace();
        std::fs::write(ws.join("skills-lock.json"), "{not json").expect("写锁");
        assert_eq!(
            verify_skill_lock(&ws).expect_err("坏 JSON 应失败").code,
            ErrorCode::InvalidState
        );
        std::fs::write(ws.join("skills-lock.json"), "{\"version\":2,\"skills\":{}}").expect("写锁");
        assert_eq!(
            verify_skill_lock(&ws).expect_err("版本不符应失败").code,
            ErrorCode::InvalidState
        );
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    fn workspace() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let _seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-skills-test").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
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
            "---\nname: read-guide\ndescription: 读取文件的指南\n---\n参见 [detail](detail.md)\n",
        )
        .expect("写 SKILL.md");
        std::fs::write(skill_dir.join("detail.md"), "详细内容\n").expect("写引用文件");
        dir
    }

    #[test]
    fn scan_finds_skills_with_frontmatter() {
        let ws = workspace();
        let (entries, warnings) = scan_skills(&ws).expect("扫描");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "read-guide");
        assert_eq!(entries[0].description, "读取文件的指南");
        assert!(warnings.is_empty(), "{warnings:?}");
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn empty_skills_dir_returns_empty() {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-skills-empty").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        let dir = std::path::PathBuf::from(dir_checked);
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建空目录");
        let (entries, warnings) = scan_skills(&dir).expect("无技能目录 = 空列表");
        assert!(entries.is_empty());
        assert!(warnings.is_empty());
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_frontmatter_is_skipped_with_warning() {
        let ws = workspace();
        let bad_dir = ws.join(".whcode/skills/broken");
        std::fs::create_dir_all(&bad_dir).expect("建坏目录");
        std::fs::write(bad_dir.join("SKILL.md"), "无 frontmatter").expect("写坏文件");
        let (entries, warnings) = scan_skills(&ws).expect("扫描");
        assert_eq!(entries.len(), 1, "好技能仍收录");
        assert_eq!(warnings.len(), 1, "坏文件记 warning");
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// z.H.033／FR-791：发现根含 `.zcode/skills` 与 `.agents/skills`（`.zcode` 优先于
    /// `.agents`），同名技能由前序根优先，后序同名条目跳过并记诊断。
    #[test]
    fn scan_discovers_zcode_and_agents_roots_with_zcode_priority() {
        let ws =
            whcode_platform::testing::temp_dir_path("whcode-skills-roots").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&ws);
        let z_dir = ws.join(".zcode/skills/dup");
        let a_dir = ws.join(".agents/skills/dup");
        let a_unique = ws.join(".agents/skills/only-agents");
        for dir in [&z_dir, &a_dir, &a_unique] {
            std::fs::create_dir_all(dir).expect("建目录");
        }
        std::fs::write(
            z_dir.join("SKILL.md"),
            "---\nname: dup\ndescription: 来自 zcode\n---\n",
        )
        .expect("写 zcode");
        std::fs::write(
            a_dir.join("SKILL.md"),
            "---\nname: dup\ndescription: 来自 agents\n---\n",
        )
        .expect("写 agents dup");
        std::fs::write(
            a_unique.join("SKILL.md"),
            "---\nname: only-agents\ndescription: 仅 agents\n---\n",
        )
        .expect("写 agents unique");
        let (entries, warnings) = scan_skills(&ws).expect("扫描");
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"dup"), "同名技能须收录一次：{names:?}");
        assert!(
            names.contains(&"only-agents"),
            "agents 独有技能须收录：{names:?}"
        );
        let dup = entries.iter().find(|e| e.name == "dup").expect("dup");
        assert_eq!(dup.description, "来自 zcode", ".zcode 优先于 .agents");
        assert_eq!(warnings.len(), 1, "后序同名条目跳过并记诊断：{warnings:?}");
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn reference_validation_catches_missing_files() {
        let ws = workspace();
        let skill_dir = ws.join(".whcode/skills/read-guide");
        let content = std::fs::read_to_string(skill_dir.join("SKILL.md")).expect("读");
        let missing = validate_references(&skill_dir, &content);
        assert!(missing.is_empty(), "已存在的引用不应报缺失");
        let with_missing = "参见 [nope](ghost.md)";
        let missing = validate_references(&skill_dir, with_missing);
        assert_eq!(missing.len(), 1);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 目录访问口（P1.9／FR-791）：列表给相对路径，读取给正文与引用，未知名显式 `not_found`。
    #[test]
    fn catalog_lists_and_reads_documents() {
        use whcode_tools::SkillCatalog;

        let ws = workspace();
        let list = WorkspaceSkillCatalog.list(&ws).expect("列表");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "read-guide");
        assert_eq!(
            list[0].path, ".whcode/skills/read-guide/SKILL.md",
            "路径必须相对工作区且用正斜杠"
        );

        let document = WorkspaceSkillCatalog.read(&ws, "read-guide").expect("读取");
        assert!(
            !document.body.contains("name: read-guide"),
            "正文不应含 frontmatter：{}",
            document.body
        );
        assert!(document.body.contains("参见"), "{}", document.body);
        assert_eq!(document.references, vec!["detail.md".to_string()]);

        let err = WorkspaceSkillCatalog
            .read(&ws, "ghost")
            .expect_err("未知名");
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(err.message.contains("skill"), "{}", err.message);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 超过 1 MiB 的 SKILL.md 显式拒绝：技能是文档而不是数据文件。
    #[test]
    fn catalog_rejects_oversized_source() {
        use whcode_tools::SkillCatalog;

        let ws = workspace();
        let big = ws.join(".whcode/skills/big");
        std::fs::create_dir_all(&big).expect("建目录");
        let mut content = String::from(
            "---
name: big
description: 大文件
---
",
        );
        content.push_str(&"x".repeat(MAX_SKILL_SOURCE_BYTES as usize + 1));
        std::fs::write(big.join("SKILL.md"), content).expect("写大文件");
        let err = WorkspaceSkillCatalog.read(&ws, "big").expect_err("超限");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(err.message.contains("上限"), "{}", err.message);
        let _cleanup = std::fs::remove_dir_all(&ws);
    }

    /// 引用解析：去重、跳过 URL 与锚点、拒绝点段（与可达性门禁同一份实现）。
    #[test]
    fn references_deduplicate_and_skip_urls_and_anchors() {
        let text = "[a](one.md) [a2](one.md) [web](https://x/y) [top](#t) [esc](../secret.md) [here](./two.md)";
        assert_eq!(
            references(text),
            vec!["one.md".to_string(), "two.md".to_string()]
        );
    }

    /// 围栏代码块内的示例链接不计入引用（``` 与 ~~~ 成对，含语言后缀与未闭合围栏）。
    #[test]
    fn references_skip_links_inside_fenced_code() {
        let text = "\
真实 [a](real.md)
```rust
let sample = \"[示例](fake.md)\";
```
~~~text
[b](tilde.md)
~~~
[尾](after.md)
```
[c](unclosed.md)";
        assert_eq!(
            references(text),
            vec!["real.md".to_string(), "after.md".to_string()]
        );
    }

    #[test]
    fn description_truncated_at_200_chars() {
        let long = "长".repeat(300);
        let (name, description) =
            parse_frontmatter(&format!("---\nname: test\ndescription: {long}\n---\n正文"))
                .expect("解析");
        assert_eq!(name, "test");
        assert_eq!(description.chars().count(), 200, "描述截 200 字符");
    }

    /// T449／FR-820：外部技能复制到工作区，目标存在不覆盖、坏源拒绝。
    #[test]
    fn import_copies_skill_and_refuses_conflicts_and_bad_sources() {
        let dir = workspace();
        let source = dir.join("external/review");
        std::fs::create_dir_all(&source).expect("建源目录");
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: review\ndescription: 评审\n---\n",
        )
        .expect("写 SKILL");
        std::fs::write(source.join("detail.md"), "细节\n").expect("写引用");
        std::fs::create_dir_all(source.join("sub")).expect("建子目录");
        std::fs::write(source.join("sub/extra.md"), "额外\n").expect("写子文件");

        let outcome =
            import_external_skill(&dir, &source, "review", ImportMode::Copy).expect("导入");
        assert_eq!(outcome.files, 3, "SKILL.md＋detail＋子文件");
        assert!(outcome.target.exists());
        assert!(
            scan_skills(&dir)
                .expect("扫描")
                .0
                .iter()
                .any(|skill| skill.name == "review")
        );

        // 已存在目标不覆盖。
        assert_eq!(
            import_external_skill(&dir, &source, "review", ImportMode::Copy)
                .expect_err("目标已存在必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "目标已存在必须拒绝"
        );
        // 坏源：无 SKILL.md。
        let empty = dir.join("external/empty");
        std::fs::create_dir_all(&empty).expect("建目录");
        assert_eq!(
            import_external_skill(&dir, &empty, "empty", ImportMode::Copy)
                .expect_err("无 SKILL.md 必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "无 SKILL.md 必须拒绝"
        );
        // 目标名非法。
        assert_eq!(
            import_external_skill(&dir, &source, "../evil", ImportMode::Copy)
                .expect_err("目录穿越目标名必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "目录穿越目标名必须拒绝"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// T449／FR-820：导入有界——文件数超限整体拒绝。
    #[test]
    fn import_is_bounded_by_file_count() {
        let dir = workspace();
        let source = dir.join("external/big");
        std::fs::create_dir_all(&source).expect("建目录");
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: big\ndescription: 大\n---\n",
        )
        .expect("写 SKILL");
        for index in 0..MAX_IMPORT_FILES + 2 {
            std::fs::write(source.join(format!("f{index:03}.txt")), "x").expect("写文件");
        }
        assert_eq!(
            import_external_skill(&dir, &source, "big", ImportMode::Copy)
                .expect_err("文件数超限必须拒绝")
                .code,
            ErrorCode::InvalidState,
            "文件数超限必须拒绝"
        );
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    /// FR-841：常态缺失不记诊断；非目录根记一条根级诊断且结果为空。
    #[test]
    fn scan_grades_root_failures() {
        assert!(is_normal_absence(std::io::ErrorKind::NotFound));
        assert!(is_normal_absence(std::io::ErrorKind::NotADirectory));
        assert!(!is_normal_absence(std::io::ErrorKind::PermissionDenied));
        assert!(!is_normal_absence(std::io::ErrorKind::Other));

        let dir =
            whcode_platform::testing::temp_dir_path("whcode-skills-root").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".whcode")).expect("建目录");
        // skills 是普通文件而非目录：根级失败必须可见，而不是静默空列表。
        std::fs::write(dir.join(".whcode/skills"), "not a dir").expect("写文件");
        let (entries, warnings) = scan_skills(&dir).expect("扫描");
        assert!(entries.is_empty());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("技能根目录扫描失败"), "{warnings:?}");
        let _cleanup = std::fs::remove_dir_all(&dir);

        // 完全不存在的技能根：正确的空，不记诊断。
        let missing =
            whcode_platform::testing::temp_dir_path("whcode-skills-missing").expect("创建临时目录");
        let _cleanup = std::fs::remove_dir_all(&missing);
        std::fs::create_dir_all(&missing).expect("建目录");
        let (entries, warnings) = scan_skills(&missing).expect("扫描");
        assert!(entries.is_empty());
        assert!(warnings.is_empty(), "{warnings:?}");
        let _cleanup = std::fs::remove_dir_all(&missing);
    }

    /// FR-841：诊断去重、保序、有界；普通文件条目被静默忽略。
    #[test]
    fn scan_diagnostics_are_deduped_and_bounded() {
        let mut diagnostics = Diagnostics::default();
        diagnostics.push("重复".to_string());
        diagnostics.push("重复".to_string());
        for index in 0..MAX_SCAN_DIAGNOSTICS + 3 {
            diagnostics.push(format!("条目 {index}"));
        }
        let list = diagnostics.finish();
        assert_eq!(list.len(), MAX_SCAN_DIAGNOSTICS + 1);
        assert_eq!(list[0], "重复");
        assert!(list[MAX_SCAN_DIAGNOSTICS].contains("另有 4 条诊断未列出"));

        let ws = workspace();
        std::fs::write(ws.join(".whcode/skills/note.txt"), "普通文件").expect("写文件");
        let (entries, warnings) = scan_skills(&ws).expect("扫描");
        assert_eq!(entries.len(), 1);
        assert!(warnings.is_empty(), "普通文件不是技能条目，不记诊断");
        let _cleanup = std::fs::remove_dir_all(&ws);
    }
}
