//! # Worktree 任务模型（FR-836／TB-17）
//!
//! worktree 只是**会话 cwd**：任务行的 workspace key 仍取项目，不把每个 worktree 当成
//! 独立工作区（旧模型已推翻）。本模块只做离线可判定的部分：解析
//! `git worktree list --porcelain`、按受管根分类、生成创建／删除计划。
//!
//! 真正执行 `git worktree add/remove`、按设备分组、异步删除与会话启动属于 Host 接线
//! （未取得，登记在 T466）。本模块不启动进程、不读文件系统、不建线程。

use std::path::{Component, Path, PathBuf};

use whcode_domain::{ErrorCode, WhError};

/// 单次解析的最大 worktree 条目数（有界；超出拒绝而非静默截断）。
pub const MAX_WORKTREES: usize = 64;

/// 单个路径字段的字符上限。
pub const MAX_WORKTREE_PATH_CHARS: usize = 4096;

/// 受管 worktree 的固定根目录名（相对数据目录；调用方提供绝对根）。
pub const MANAGED_WORKTREE_DIR: &str = "worktrees";

/// 一条 `git worktree list --porcelain` 记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    /// 绝对路径。
    pub path: PathBuf,
    /// HEAD 提交（十六进制；`bare` 条目可能为空）。
    pub head: Option<String>,
    /// 检出的分支引用（如 `refs/heads/main`）。
    pub branch: Option<String>,
    /// 是否裸仓库条目。
    pub bare: bool,
    /// 是否分离 HEAD。
    pub detached: bool,
    /// 是否被锁定（锁定时删除需要先解锁）。
    pub locked: bool,
    /// 是否可清理（源仓库缺失或目录残缺）。
    pub prunable: bool,
}

/// 受管根内的分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeKind {
    /// 第一个条目：主检出，永不删除。
    Main,
    /// 受管根下的正常 worktree。
    Managed,
    /// 受管根下的目录，但不符合“根／一级随机目录”的两级布局（遗留或删除未完成）。
    Legacy,
    /// 在受管根之外。
    Other,
}

impl WorktreeKind {
    /// 稳定标签（JSON 与展示共用；新增分类须同步扩展）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Managed => "managed",
            Self::Legacy => "legacy",
            Self::Other => "outer",
        }
    }
}

fn worktree_err(message: impl Into<String>) -> WhError {
    WhError::new(ErrorCode::InvalidState, message.into())
}

/// 路径是否严格位于 `root` 之内（词法判定；拒绝 `..` 与根自身）。
///
/// 不跟随符号链接；需要时调用方追加 `canonicalize` 前缀检查。
#[must_use]
pub fn is_within(root: &Path, candidate: &Path) -> bool {
    if candidate == root || !candidate.starts_with(root) {
        return false;
    }
    !candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
}

/// 解析 `git worktree list --porcelain` 输出。
///
/// # Errors
///
/// 条目超过 [`MAX_WORKTREES`]、路径超长、首条目缺失 `worktree` 行或出现无法识别的
/// 键时返回 `invalid_state`（不静默丢条目）。
pub fn parse_worktree_list(porcelain: &str) -> Result<Vec<WorktreeEntry>, WhError> {
    let mut entries: Vec<WorktreeEntry> = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    for raw in porcelain.lines() {
        let line = raw.trim_end();
        if line.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            let path = path.trim();
            if path.chars().count() > MAX_WORKTREE_PATH_CHARS {
                return Err(worktree_err(format!(
                    "worktree 路径超过 {MAX_WORKTREE_PATH_CHARS} 字符上限"
                )));
            }
            current = Some(WorktreeEntry {
                path: PathBuf::from(path),
                head: None,
                branch: None,
                bare: false,
                detached: false,
                locked: false,
                prunable: false,
            });
            continue;
        }
        let entry = current
            .as_mut()
            .ok_or_else(|| worktree_err(format!("worktree 条目前出现未知行：{line}")))?;
        if let Some(head) = line.strip_prefix("HEAD ") {
            entry.head = Some(head.trim().to_string());
        } else if let Some(branch) = line.strip_prefix("branch ") {
            entry.branch = Some(branch.trim().to_string());
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "detached" {
            entry.detached = true;
        } else if line == "locked" || line.starts_with("locked ") {
            entry.locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        } else {
            return Err(worktree_err(format!("无法识别的 worktree 行：{line}")));
        }
    }
    if let Some(entry) = current {
        entries.push(entry);
    }
    if entries.len() > MAX_WORKTREES {
        return Err(worktree_err(format!(
            "worktree 条目 {} 超过上限 {MAX_WORKTREES}",
            entries.len()
        )));
    }
    Ok(entries)
}

/// 按受管根分类：首条目为主检出；根内“一级随机目录”为受管（一个 bucket 只放一个
/// worktree）；根内更深层或非普通分量为遗留布局。
#[must_use]
pub fn classify(index: usize, path: &Path, managed_root: &Path) -> WorktreeKind {
    if index == 0 {
        return WorktreeKind::Main;
    }
    if !is_within(managed_root, path) {
        return WorktreeKind::Other;
    }
    let relative = path.strip_prefix(managed_root).unwrap_or(path);
    let mut components = relative.components();
    let one_level =
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none();
    if one_level {
        WorktreeKind::Managed
    } else {
        WorktreeKind::Legacy
    }
}

/// 一条 worktree 行：条目与受管分类（T466／FR-836；设置页按设备分组的输入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRow {
    /// 原始条目（路径、HEAD、分支、锁定与可清理标记）。
    pub entry: WorktreeEntry,
    /// 受管分类（主检出／受管／遗留／根外）。
    pub kind: WorktreeKind,
}

/// 把 `git worktree list --porcelain` 的解析结果按受管根分类成行（有界）。
///
/// 顺序与 porcelain 输出一致（主检出在最前）；条目超过 [`MAX_WORKTREES`] 时截断，
/// 解析层已拒绝超限，这里是防御性收口。
#[must_use]
pub fn rows(entries: Vec<WorktreeEntry>, managed_root: &Path) -> Vec<WorktreeRow> {
    entries
        .into_iter()
        .take(MAX_WORKTREES)
        .enumerate()
        .map(|(index, entry)| WorktreeRow {
            kind: classify(index, &entry.path, managed_root),
            entry,
        })
        .collect()
}

/// 创建一个受管 worktree 的目标路径计划：`<managed_root>/<bucket>`。
///
/// `bucket` 必须是单个普通路径分量（随机目录名由调用方生成），不得含分隔符、
/// `.`／`..` 或盘符。
///
/// # Errors
///
/// `bucket` 非法时返回 `invalid_state`。
pub fn plan_create(managed_root: &Path, bucket: &str) -> Result<PathBuf, WhError> {
    let trimmed = bucket.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', ':'])
        || trimmed.chars().any(char::is_control)
    {
        return Err(worktree_err(format!(
            "worktree 目录名非法：{bucket:?}（须为单个普通路径分量）"
        )));
    }
    Ok(managed_root.join(trimmed))
}

/// 删除计划：只允许删除受管根内的非主 worktree。
///
/// `target` 必须与某条目的路径逐字相等（不做符号链接解析）；`locked` 条目需先解锁，
/// 因此拒绝并提示。
///
/// # Errors
///
/// 目标不是现存条目、是主检出、在受管根之外或已锁定时返回 `invalid_state`。
pub fn plan_remove(
    entries: &[WorktreeEntry],
    managed_root: &Path,
    target: &Path,
) -> Result<PathBuf, WhError> {
    let index = entries
        .iter()
        .position(|entry| entry.path == target)
        .ok_or_else(|| worktree_err(format!("worktree 不在列表中：{}", target.display())))?;
    let entry = &entries[index];
    match classify(index, &entry.path, managed_root) {
        WorktreeKind::Main => Err(worktree_err("主检出不可删除")),
        WorktreeKind::Other => Err(worktree_err(format!(
            "worktree 不在受管根内，拒绝删除：{}",
            entry.path.display()
        ))),
        WorktreeKind::Managed | WorktreeKind::Legacy => {
            if entry.locked {
                return Err(worktree_err(format!(
                    "worktree 已锁定，需先解锁：{}",
                    entry.path.display()
                )));
            }
            Ok(entry.path.clone())
        }
    }
}

/// 校验会话 cwd（T466／FR-836）：`None` 或空白＝项目主目录（`None`）；
/// 其余须是工作区内的相对路径（受管 worktree 目录），拒绝 `..`、绝对路径与
/// 控制字符。
///
/// # Errors
///
/// cwd 越出工作区或含非法成分时返回 `invalid_state`。
pub fn validate_session_cwd(cwd: Option<&str>) -> Result<Option<String>, WhError> {
    let Some(cwd) = cwd else {
        return Ok(None);
    };
    let cwd = cwd.trim();
    if cwd.is_empty() {
        return Ok(None);
    }
    if cwd.chars().count() > MAX_WORKTREE_PATH_CHARS || cwd.chars().any(char::is_control) {
        return Err(worktree_err(format!(
            "会话 cwd 长度或控制字符非法：{cwd:?}"
        )));
    }
    let path = Path::new(cwd);
    // 与 `preview::resolve_within`、`workspace::validate_stage_paths` 同口径：除绝对
    // 路径与 `..` 外，还要拒绝根与盘符前缀。Windows 上 `Path::is_absolute()` 对
    // `/abs` 返回 false，但 `join` 到工作区后会跳到盘根（越界），必须显式拦截。
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(worktree_err(format!(
            "会话 cwd 必须是工作区内的相对路径：{cwd:?}"
        )));
    }
    Ok(Some(cwd.to_string()))
}

/// 异步删除的单一状态（T466／FR-836 §3.11：删除记录是设备 Host 内存中的一条记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemovalState {
    /// 正在执行。
    Removing,
    /// 失败（稳定原因摘要）。
    Failed(String),
    /// 完成但目录有残留（上游“删除未完成”：目录连 `.git` 都没有，git 已删过）。
    Residue(String),
}

/// 一条删除记录（删除 ID 与状态；前端轮询本台账）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalRecord {
    /// 删除 ID（`wr-<n>`）。
    pub id: String,
    /// 删除目标的显示路径。
    pub target: String,
    /// 当前状态。
    pub state: RemovalState,
}

/// 删除状态台账（有界、FIFO 回收；进程内，重启即清空——上游“创建中的记录只在
/// 所在设备的 Host 内存中”同口径）。
#[derive(Debug, Default)]
pub struct RemovalRegistry {
    records: std::collections::VecDeque<RemovalRecord>,
    next_id: u64,
}

/// 删除记录上限（有界）。
pub const MAX_REMOVAL_RECORDS: usize = 32;

impl RemovalRegistry {
    /// 空台账。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一条新的删除（状态：进行中）。
    pub fn begin(&mut self, target: &str) -> String {
        if self.records.len() >= MAX_REMOVAL_RECORDS {
            self.records.pop_front();
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = format!("wr-{}", self.next_id);
        self.records.push_back(RemovalRecord {
            id: id.clone(),
            target: target.to_string(),
            state: RemovalState::Removing,
        });
        id
    }

    /// 更新状态（失败或残留）。
    pub fn finish(&mut self, id: &str, state: RemovalState) -> bool {
        if let Some(record) = self.records.iter_mut().find(|record| record.id == id) {
            record.state = state;
            true
        } else {
            false
        }
    }

    /// 当前全部记录（只读快照）。
    #[must_use]
    pub fn records(&self) -> Vec<RemovalRecord> {
        self.records.iter().cloned().collect()
    }

    /// 台账是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "worktree /repo/main\nHEAD 1111111\nbranch refs/heads/main\n\nworktree /repo/.whcode/worktrees/3f2a\nHEAD 2222222\nbranch refs/heads/feat\n\nworktree /repo/.whcode/worktrees/stale/inner\nHEAD 3333333\ndetached\nlocked reason\n\n";

    fn entries() -> Vec<WorktreeEntry> {
        parse_worktree_list(SAMPLE).expect("解析样例")
    }

    #[test]
    fn parses_porcelain_entries_with_flags() {
        let entries = entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path, PathBuf::from("/repo/main"));
        assert_eq!(entries[0].branch.as_deref(), Some("refs/heads/main"));
        assert!(!entries[1].detached);
        assert!(entries[2].detached);
        assert!(entries[2].locked);
        assert!(!entries[2].prunable);
    }

    #[test]
    fn rejects_malformed_or_unbounded_input() {
        assert!(
            parse_worktree_list("HEAD 111\n").is_err(),
            "首行必须是 worktree"
        );
        assert!(
            parse_worktree_list("worktree /a\nunknown-key\n").is_err(),
            "未知键不得静默丢弃"
        );
        let many: String = (0..=MAX_WORKTREES)
            .map(|index| format!("worktree /w{index}\n\n"))
            .collect();
        assert!(parse_worktree_list(&many).is_err(), "条目超限必须拒绝");
    }

    /// T466／FR-836：列表行保持 porcelain 顺序并逐条分类（设置页按设备分组的输入）。
    #[test]
    fn rows_keep_order_and_classification() {
        let root = Path::new("/repo/.whcode/worktrees");
        let rows = rows(entries(), root);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].kind, WorktreeKind::Main);
        assert_eq!(rows[1].kind, WorktreeKind::Managed);
        assert_eq!(rows[2].kind, WorktreeKind::Legacy);
        assert_eq!(rows[1].kind.as_str(), "managed");
        assert_eq!(rows[1].entry.branch.as_deref(), Some("refs/heads/feat"));
    }

    #[test]
    fn classifies_by_managed_root_and_bucket_layout() {
        let root = Path::new("/repo/.whcode/worktrees");
        let entries = entries();
        assert_eq!(classify(0, &entries[0].path, root), WorktreeKind::Main);
        assert_eq!(classify(1, &entries[1].path, root), WorktreeKind::Managed);
        assert_eq!(
            classify(2, &entries[2].path, root),
            WorktreeKind::Legacy,
            "根内更深层目录不符合一级 bucket 布局"
        );
        assert_eq!(
            classify(1, Path::new("/elsewhere/wt"), root),
            WorktreeKind::Other
        );
    }

    #[test]
    fn create_and_remove_plans_enforce_boundaries() {
        let root = Path::new("/repo/.whcode/worktrees");
        assert_eq!(plan_create(root, "3f2a").expect("合法"), root.join("3f2a"));
        for bad in ["", ".", "..", "a/b", "C:3f2a", "a\\b"] {
            assert!(plan_create(root, bad).is_err(), "非法目录名：{bad}");
        }

        let entries = entries();
        assert_eq!(
            plan_remove(&entries, root, &entries[1].path).expect("受管可删"),
            entries[1].path
        );
        assert!(
            plan_remove(&entries, root, &entries[0].path).is_err(),
            "主检出"
        );
        assert!(
            plan_remove(&entries, root, &entries[2].path).is_err(),
            "锁定"
        );
        assert!(
            plan_remove(&entries, root, Path::new("/repo/other")).is_err(),
            "不在列表"
        );
    }

    #[test]
    fn porcelain_flags_path_limit_and_outer_kind_are_handled() {
        // 无尾随空行：末条目在循环结束后入列；`bare`／`prunable <原因>` 两种标记。
        let parsed = parse_worktree_list("worktree /a\nbare\nprunable gone\n").expect("解析");
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].bare);
        assert!(parsed[0].prunable);

        assert_eq!(WorktreeKind::Main.as_str(), "main");
        assert_eq!(WorktreeKind::Legacy.as_str(), "legacy");
        assert_eq!(WorktreeKind::Other.as_str(), "outer");

        let long = format!("worktree {}\n", "a".repeat(MAX_WORKTREE_PATH_CHARS + 1));
        assert!(parse_worktree_list(&long).is_err(), "路径超长必须拒绝");

        // 受管根之外的条目：分类为 outer，删除计划必须拒绝（不得越界删目录）。
        let entries = entries();
        let outside_root = Path::new("/elsewhere/worktrees");
        assert_eq!(
            classify(1, &entries[1].path, outside_root),
            WorktreeKind::Other
        );
        assert_eq!(
            plan_remove(&entries, outside_root, &entries[1].path)
                .expect_err("根外条目不得删除")
                .code,
            ErrorCode::InvalidState
        );
    }

    #[test]
    fn session_cwd_validation_rejects_escapes_and_controls() {
        assert_eq!(validate_session_cwd(None).expect("缺省"), None);
        assert_eq!(validate_session_cwd(Some("   ")).expect("空白"), None);
        assert_eq!(
            validate_session_cwd(Some(" .whcode/worktrees/3f2a ")).expect("相对路径"),
            Some(".whcode/worktrees/3f2a".to_string()),
            "两侧空白应被裁掉"
        );
        for bad in ["/abs", "..", "a/../b", "a\u{0}b"] {
            assert_eq!(
                validate_session_cwd(Some(bad))
                    .expect_err("越界或含控制字符")
                    .code,
                ErrorCode::InvalidState,
                "非法 cwd：{bad}"
            );
        }
        let long = "a".repeat(MAX_WORKTREE_PATH_CHARS + 1);
        assert!(
            validate_session_cwd(Some(&long)).is_err(),
            "超长 cwd 必须拒绝"
        );
    }
}
