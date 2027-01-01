//! # 工作区摘要（T442／G2-03；T465／FR-835）
//!
//! 文件变更摘要的来源是**前像表**（`file_preimages`）：每次成功写调用在登记前像时
//! 留下改前内容或跳过原因，天然记录“哪些文件被改过”。摘要只取路径与次数，
//! 不含正文——正文仍走前像列表的授权与截断规则。所有读取都按 `SessionRead` 授权。
//!
//! Git 状态（[`WorkspaceStatus`]）只解析 `git status --porcelain=v2 --branch` 的输出，
//! 由装配根经受控子进程取得；本模块不读磁盘，只做有界计数与分支解析。
//! 暂存与提交写面（[`stage_paths`]／[`commit`]）经 `whcode-runtime` 受控子进程执行固定
//! 脚本，路径与说明只走 stdin；两者都先审计后执行（审计失败即不执行）。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use duckdb::Connection;
use serde::Serialize;
use whcode_domain::{AuditAction, AuditRecord, WhError};

use crate::authz::{Actor, Capability, Policy, require};

/// 工作区 Git 状态（T465／FR-835；只读计数，不含 diff 正文与文件清单）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct WorkspaceStatus {
    /// 工作区根（展示用；由装配根填充，解析函数保持空串）。
    pub root: String,
    /// 是否在 Git 工作树内（`false` 时其余字段为 0／`None`）。
    pub is_repository: bool,
    /// 当前分支名（分离头指针为 `None`）。
    pub branch: Option<String>,
    /// 已暂存条目数（索引相对 HEAD 有变化）。
    pub staged: usize,
    /// 未暂存条目数（工作树相对索引有变化，含未解决冲突）。
    pub unstaged: usize,
    /// 未跟踪条目数。
    pub untracked: usize,
    /// 变更条目（有界；按 porcelain 输出顺序，供 Git 浮层展示）。
    pub entries: Vec<GitEntry>,
}

/// 一条 Git 变更条目（T465 续；只读展示，不含文件内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitEntry {
    /// 相对工作区根的路径（重命名取新路径）。
    pub path: String,
    /// 索引侧状态字符（`.` 表示无变化；未跟踪为 `?`）。
    pub index: char,
    /// 工作树侧状态字符（未跟踪为 `?`）。
    pub worktree: char,
    /// 未解决冲突（porcelain 记录 `u`）。
    pub conflicted: bool,
    /// 重命名／复制前的路径。
    pub orig_path: Option<String>,
}

impl GitEntry {
    /// 状态码（形如 `M.`、`.M`、`??`），供界面单行展示。
    #[must_use]
    pub fn code(&self) -> String {
        format!("{}{}", self.index, self.worktree)
    }
}

impl WorkspaceStatus {
    /// 非 Git 工作区（空态显式，不冒充“零变更”）。
    #[must_use]
    pub fn not_a_repository(root: &str) -> Self {
        Self {
            root: root.to_string(),
            ..Self::default()
        }
    }

    /// 变更条目总数（已暂存＋未暂存＋未跟踪）。
    #[must_use]
    pub const fn changed(&self) -> usize {
        self.staged + self.unstaged + self.untracked
    }
}

/// 单次暂存／取消暂存最多接受的路径数。
pub const MAX_STAGE_PATHS: usize = 256;
/// 单条暂存路径字符上限。
pub const MAX_STAGE_PATH_CHARS: usize = 512;
/// 提交说明字符上限。
pub const MAX_COMMIT_MESSAGE_CHARS: usize = 200;

/// 暂存／取消暂存结果（路径已归一为 `/` 分隔、排序去重）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageOutcome {
    /// `true` = 暂存，`false` = 取消暂存。
    pub staged: bool,
    /// 实际处理的路径。
    pub paths: Vec<String>,
}

/// 提交结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitOutcome {
    /// 已校验的说明（去除首尾空白后的原文）。
    pub message: String,
    /// 是否真正执行了提交（`false` = 只预览校验，未审计、未执行）。
    pub committed: bool,
}

/// 校验暂存路径（T465／FR-835）：工作区相对、非空、无控制字符、有界，随后排序去重。
///
/// 装配根把结果按行写入 `--pathspec-from-file=-` 的 stdin（换行分隔），因此控制字符
/// （含换行）必须拒绝；不拼接 shell 脚本。
///
/// # Errors
///
/// 路径为空、绝对路径、含 `..`／根／盘符前缀、含控制字符或超出上限时返回 [`WhError`]。
pub fn validate_stage_paths(paths: &[String]) -> Result<Vec<String>, WhError> {
    use std::path::{Component, Path};
    if paths.is_empty() {
        return Err(WhError::invalid_state("暂存路径不得为空"));
    }
    if paths.len() > MAX_STAGE_PATHS {
        return Err(WhError::invalid_state(format!(
            "一次最多暂存 {MAX_STAGE_PATHS} 条路径，实际 {}",
            paths.len()
        )));
    }
    let mut normalized = Vec::with_capacity(paths.len());
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(WhError::invalid_state("暂存路径不得为空"));
        }
        if trimmed.chars().count() > MAX_STAGE_PATH_CHARS {
            return Err(WhError::invalid_state(format!(
                "暂存路径超过 {MAX_STAGE_PATH_CHARS} 字符上限"
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(WhError::invalid_state("暂存路径不得含控制字符（含换行）"));
        }
        let path = Path::new(trimmed);
        if path.is_absolute()
            || path.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(WhError::invalid_state(format!(
                "暂存路径必须是工作区相对路径（拒绝绝对路径与 ..）：{trimmed}"
            )));
        }
        normalized.push(trimmed.replace('\\', "/"));
    }
    normalized.sort();
    normalized.dedup();
    Ok(normalized)
}

/// 校验提交说明（T465／FR-835）：去首尾空白后非空、≤200 字符、仅允许换行与制表符控制字符。
///
/// # Errors
///
/// 说明为空、超长或含 NUL 等控制字符时返回 [`WhError`]。
pub fn validate_commit_message(message: &str) -> Result<String, WhError> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(WhError::invalid_state("提交说明不得为空"));
    }
    if trimmed.chars().count() > MAX_COMMIT_MESSAGE_CHARS {
        return Err(WhError::invalid_state(format!(
            "提交说明超过 {MAX_COMMIT_MESSAGE_CHARS} 字符上限"
        )));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(WhError::invalid_state(
            "提交说明不得含 NUL 等控制字符（保留换行与制表符）",
        ));
    }
    Ok(trimmed.to_string())
}

/// 查询工作区 Git 状态（T465／FR-835）：受控子进程跑 `git rev-parse` 与
/// `git status --porcelain=v2 --branch`，应用层有界解析。
///
/// 非 Git 工作区返回显式空态（[`WorkspaceStatus::not_a_repository`]），不冒充
/// “零变更”；`git status` 非零退出按执行失败上报（不猜结果）。
///
/// # Errors
///
/// 子进程不可用或 `git status` 非零退出时返回 [`WhError`]。
pub fn query_status(workspace: &Path) -> Result<WorkspaceStatus, WhError> {
    let run = |script: &str| -> Result<whcode_runtime::WorkerResult, WhError> {
        let request = whcode_runtime::provider::Script {
            script: script.to_string(),
            input: String::new(),
            timeout: Duration::from_secs(STATUS_TIMEOUT_SECS),
        };
        let checkpoint =
            whcode_runtime::GitBashProvider::default().execute_in(&request, workspace)?;
        checkpoint
            .result
            .ok_or_else(|| WhError::invalid_state("工作区状态命令无结果"))
    };
    let root = workspace.display().to_string();
    let inside = run("git rev-parse --is-inside-work-tree")?;
    if inside.exit_code != Some(0) {
        return Ok(WorkspaceStatus::not_a_repository(&root));
    }
    let status = run("git status --porcelain=v2 --branch")?;
    if status.exit_code != Some(0) {
        return Err(WhError::invalid_state(format!(
            "git status 执行失败（退出码 {:?}）",
            status.exit_code
        )));
    }
    let mut view = parse_porcelain_v2(&status.stdout_tail)?;
    view.root = root;
    Ok(view)
}

/// 工作区状态查询超时（秒）。
const STATUS_TIMEOUT_SECS: u64 = 10;

/// 解析并校验工作区内的目录路径（z.M.134／FR-813：worktree 会话 cwd 的 Git 快照查询）。
///
/// 相对路径按 `workspace_root` 解析，空串返回工作区根本身；候选必须存在且为目录，
/// 规范化后须位于工作区根之内（越界、`..` 越出、符号链接逃逸与不存在一律拒绝）。
/// 判定经 [`whcode_platform::paths::is_within`]（规范化＋Windows 大小写不敏感）。
///
/// # Errors
///
/// 路径不存在、不是目录或位于工作区根之外时返回 [`WhError`]。
pub fn resolve_workspace_subdir(workspace_root: &Path, raw: &str) -> Result<PathBuf, WhError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(workspace_root.to_path_buf());
    }
    let candidate = Path::new(trimmed);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace_root.join(candidate)
    };
    let canonical = joined
        .canonicalize()
        .map_err(|_| WhError::invalid_state("路径不存在或不可读"))?;
    if !canonical.is_dir() {
        return Err(WhError::invalid_state("路径必须是目录"));
    }
    if !whcode_platform::paths::is_within(&canonical, workspace_root) {
        return Err(WhError::invalid_state("路径必须位于工作区内"));
    }
    Ok(canonical)
}

/// 暂存／取消暂存（T465／FR-835）：校验 → 审计 → 固定脚本执行。
///
/// 脚本固定在代码里，路径按行写入 stdin（`--pathspec-from-file=-`），不拼接 shell；
/// 执行经 `whcode-runtime` 的 GitBash 提供者，超时有界。审计写入失败即不执行。
///
/// # Errors
///
/// 权限拒绝、路径非法、审计失败或 git 非零退出时返回 [`WhError`]。
pub fn stage_paths(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    workspace: &Path,
    paths: &[String],
    stage: bool,
) -> Result<StageOutcome, WhError> {
    require(policy, actor, Capability::WorkspaceManage)?;
    let normalized = validate_stage_paths(paths)?;
    audit_git(
        conn,
        actor,
        workspace,
        AuditAction::GitStage,
        "A-git-stage",
        serde_json::json!({ "stage": stage, "count": normalized.len() }),
    )?;
    let script = if stage {
        "git add --pathspec-from-file=-"
    } else {
        "git restore --staged --pathspec-from-file=-"
    };
    run_git(
        workspace,
        script,
        format!("{}\n", normalized.join("\n")),
        STAGE_TIMEOUT_SECS,
    )?;
    Ok(StageOutcome {
        staged: stage,
        paths: normalized,
    })
}

/// 提交工作区已暂存变更（T465／FR-835）：校验 →（确认时）审计 → `git commit -F -`。
///
/// `confirm=false` 只做校验并返回预览，不审计、不执行；确认语义由调用端承担
/// （GUI 两段式确认、Web `confirm` 字段）。说明从 stdin 传入，不拼接 shell；
/// 审计只记说明长度，不复述正文。
///
/// # Errors
///
/// 权限拒绝、说明非法、审计失败或 git 非零退出时返回 [`WhError`]。
pub fn commit(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    workspace: &Path,
    message: &str,
    confirm: bool,
) -> Result<CommitOutcome, WhError> {
    require(policy, actor, Capability::WorkspaceManage)?;
    let message = validate_commit_message(message)?;
    if !confirm {
        return Ok(CommitOutcome {
            message,
            committed: false,
        });
    }
    audit_git(
        conn,
        actor,
        workspace,
        AuditAction::GitCommit,
        "A-git-commit",
        // 只记长度，不复述说明正文（可能含用户敏感内容）。
        serde_json::json!({ "message_chars": message.chars().count() }),
    )?;
    run_git(
        workspace,
        "git commit -F -",
        format!("{message}\n"),
        COMMIT_TIMEOUT_SECS,
    )?;
    Ok(CommitOutcome {
        message,
        committed: true,
    })
}

/// 暂存／取消暂存命令超时（秒）。
const STAGE_TIMEOUT_SECS: u64 = 30;
/// 提交命令超时（秒）。
const COMMIT_TIMEOUT_SECS: u64 = 60;

/// 写 Git 审计（审计先于执行；失败即不执行）。
fn audit_git(
    conn: &Connection,
    actor: &Actor,
    workspace: &Path,
    action: AuditAction,
    id_prefix: &str,
    detail: serde_json::Value,
) -> Result<(), WhError> {
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0);
    whcode_store::insert_record(
        conn,
        &AuditRecord {
            id: format!("{id_prefix}-{ts_ms}"),
            actor: actor.id.clone(),
            action,
            target: format!("workspace:{}", workspace.display()),
            detail,
            ts_ms,
        },
    )
}

/// 以固定脚本执行 Git 写命令（stdin 传数据，不拼 shell）。
fn run_git(
    workspace: &Path,
    script: &str,
    input: String,
    timeout_secs: u64,
) -> Result<(), WhError> {
    let request = whcode_runtime::provider::Script {
        script: script.to_string(),
        input,
        timeout: Duration::from_secs(timeout_secs),
    };
    let checkpoint = whcode_runtime::GitBashProvider::default().execute_in(&request, workspace)?;
    let result = checkpoint
        .result
        .ok_or_else(|| WhError::invalid_state(format!("{script} 执行无结果")))?;
    if result.exit_code != Some(0) {
        return Err(WhError::invalid_state(format!(
            "{script} 失败：exit={:?} stderr={}",
            result.exit_code,
            result.stderr_tail.trim()
        )));
    }
    Ok(())
}

/// 单行状态记录的长度上限（防御性有界；porcelain v2 路径可含空格与制表符）。
pub const MAX_STATUS_LINE_CHARS: usize = 4096;

/// 扫描行数上限（超出即拒绝，不静默截断计数）。
pub const MAX_STATUS_LINES: usize = 20_000;

/// 分支名长度上限（展示有界）。
pub const MAX_BRANCH_CHARS: usize = 256;

/// 变更条目上限（T465 续；超出显式拒绝，不静默截断）。
pub const MAX_STATUS_ENTRIES: usize = 4096;

/// 解析 `git status --porcelain=v2 --branch` 输出（T465／FR-835）。
///
/// 计数口径：记录 `1`／`2` 的 XY 两位分别计已暂存／未暂存（`.` 表示该侧无变化），
/// 记录 `u`（未解决冲突）计未暂存，记录 `?` 计未跟踪；`# branch.head (detached)`
/// 视为无分支；`# branch.oid (initial)` 与未知头字段忽略（前向兼容）。
///
/// # Errors
///
/// 行数或单行长度超限、含 NUL 时返回 [`WhError`]（`InvalidState`），不猜测结果。
pub fn parse_porcelain_v2(stdout: &str) -> Result<WorkspaceStatus, WhError> {
    let mut status = WorkspaceStatus {
        is_repository: true,
        ..WorkspaceStatus::default()
    };
    for (index, raw) in stdout.lines().enumerate() {
        if index >= MAX_STATUS_LINES {
            return Err(WhError::invalid_state(format!(
                "git status 输出超过 {MAX_STATUS_LINES} 行；请缩窄工作区后再刷新"
            )));
        }
        let line = raw.trim_end_matches('\r');
        if line.contains('\0') {
            return Err(WhError::invalid_state(
                "git status 输出含 NUL；不是可解析的 porcelain v2 文本",
            ));
        }
        if line.chars().count() > MAX_STATUS_LINE_CHARS {
            return Err(WhError::invalid_state(format!(
                "git status 单行超过 {MAX_STATUS_LINE_CHARS} 字符；路径过长或输出异常"
            )));
        }
        if let Some(head) = line.strip_prefix("# branch.head ") {
            let head = head.trim();
            status.branch = if head.is_empty() || head.eq_ignore_ascii_case("(detached)") {
                None
            } else {
                Some(head.chars().take(MAX_BRANCH_CHARS).collect())
            };
            continue;
        }
        if line.starts_with('#') || line.starts_with('!') {
            // 头字段（oid／upstream／ab）与忽略项不计变更。
            continue;
        }
        match line.as_bytes().first() {
            Some(kind @ (b'1' | b'2' | b'u')) => {
                // `1 XY ...`／`2 XY ...`／`u XY ...`：类型后一个空格，XY 在第 2、3 字节。
                let mut chars = line.chars().skip(2);
                let x = chars.next().unwrap_or('.');
                let y = chars.next().unwrap_or('.');
                if x != '.' && x != ' ' {
                    status.staged += 1;
                }
                if y != '.' && y != ' ' {
                    status.unstaged += 1;
                }
                // 路径是记录中最后一个字段（前面字段数固定）：
                // `1` 8 个、`2` 9 个、`u` 10 个。`2` 的路径后跟 TAB 与原路径。
                let path_field = match kind {
                    b'1' => line.splitn(9, ' ').nth(8),
                    b'2' => line.splitn(10, ' ').nth(9),
                    _ => line.splitn(11, ' ').nth(10),
                };
                let (path, orig_path) = match path_field {
                    Some(field) if *kind == b'2' => match field.split_once('\t') {
                        Some((path, orig)) => (path, Some(orig.to_string())),
                        None => (field, None),
                    },
                    Some(field) => (field, None),
                    None => {
                        return Err(WhError::invalid_state(
                            "git status 变更记录缺少路径字段；输出不是 porcelain v2",
                        ));
                    }
                };
                let path = path.trim();
                if path.is_empty() {
                    return Err(WhError::invalid_state("git status 变更记录路径为空"));
                }
                if status.entries.len() >= MAX_STATUS_ENTRIES {
                    return Err(WhError::invalid_state(format!(
                        "git status 变更条目超过 {MAX_STATUS_ENTRIES} 条；请缩窄工作区后再刷新"
                    )));
                }
                status.entries.push(GitEntry {
                    path: path.to_string(),
                    index: x,
                    worktree: y,
                    conflicted: *kind == b'u',
                    orig_path,
                });
            }
            Some(b'?') => {
                status.untracked += 1;
                let path = line[1..].trim();
                if !path.is_empty() {
                    if status.entries.len() >= MAX_STATUS_ENTRIES {
                        return Err(WhError::invalid_state(format!(
                            "git status 变更条目超过 {MAX_STATUS_ENTRIES} 条；请缩窄工作区后再刷新"
                        )));
                    }
                    status.entries.push(GitEntry {
                        path: path.to_string(),
                        index: '?',
                        worktree: '?',
                        conflicted: false,
                        orig_path: None,
                    });
                }
            }
            _ => {
                // 未知记录类型前向兼容（git 可在新版本扩展），不影响已知计数。
            }
        }
    }
    Ok(status)
}

/// 文件变更摘要（只读视图）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChangeSummary {
    /// 变更文件（相对路径），按最近写入优先，最多 `limit` 条。
    pub files: Vec<String>,
    /// 每条的写入次数，与 `files` 同序。
    pub counts: Vec<i64>,
}

/// 读取会话文件变更摘要（T442／G2-03）；上限固定为 [`whcode_store::MAX_FILE_CHANGE_PATHS`]。
///
/// # Errors
///
/// 权限拒绝、会话不存在或数据库读取失败时返回 [`WhError`]。
pub fn file_change_summary(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    session_id: &str,
    limit: usize,
) -> Result<FileChangeSummary, WhError> {
    require(policy, actor, Capability::SessionRead)?;
    let cap = whcode_store::MAX_FILE_CHANGE_PATHS;
    let limit = limit.clamp(1, cap);
    let rows = whcode_store::preimage::file_changes(conn, session_id, limit)?;
    Ok(FileChangeSummary {
        files: rows.iter().map(|row| row.path.clone()).collect(),
        counts: rows.iter().map(|row| row.changes).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewSession;
    use crate::actor_with_all_capabilities;
    use crate::authz::DefaultPolicy;

    /// T465／FR-835：porcelain v2 计数——分支、已暂存／未暂存／未跟踪与重命名都归位。
    #[test]
    fn parse_porcelain_v2_counts_staged_unstaged_untracked() {
        let stdout = "\
# branch.oid 123abc
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -1
1 .M N... 100644 100644 100644 a1 b2 src/app.rs
1 M. N... 100644 100644 100644 c3 d4 README.md
1 MM N... 100644 100644 100644 e5 f6 docs/x.md
2 R. N... 100644 100644 100644 g7 h8 i9 R100 old.rs new.rs
? new_file.rs
? todo/notes.txt
";
        let status = parse_porcelain_v2(stdout).expect("解析");
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert!(status.is_repository);
        assert_eq!(status.staged, 3, "M.／M.／R. 三条已暂存");
        assert_eq!(status.unstaged, 2, ".M／MM 两条未暂存");
        assert_eq!(status.untracked, 2);
        assert_eq!(status.changed(), 7);
    }

    /// T465／FR-835：分离头指针视为无分支；空输出为零变更但仍是仓库。
    #[test]
    fn detached_head_and_clean_tree() {
        let detached =
            parse_porcelain_v2("# branch.oid (initial)\n# branch.head (detached)\n").expect("解析");
        assert_eq!(detached.branch, None, "分离头指针不是分支");
        let clean = parse_porcelain_v2("# branch.oid a\n# branch.head dev\n").expect("解析");
        assert_eq!(clean.branch.as_deref(), Some("dev"));
        assert_eq!(clean.changed(), 0, "干净树显式零变更");
    }

    /// T465／FR-835：非仓库视图显式空态；NUL 与超长单行拒绝。
    #[test]
    fn non_repository_view_and_bounds_rejected() {
        let none = WorkspaceStatus::not_a_repository("D:/ws");
        assert!(!none.is_repository);
        assert_eq!(none.changed(), 0);
        assert_eq!(none.root, "D:/ws");
        let long = format!("1 .M {}\n", "x".repeat(MAX_STATUS_LINE_CHARS + 1));
        // 忽略项不产生条目，确保命中的是行数上限而不是条目上限。
        let many = "! ignored\n".repeat(MAX_STATUS_LINES + 1);
        for (stdout, what) in [
            ("# branch.head main\n1 .M\0evil\n", "NUL"),
            (long.as_str(), "超长单行"),
            (many.as_str(), "超行数"),
        ] {
            assert_eq!(
                parse_porcelain_v2(stdout).expect_err(what).code,
                whcode_domain::ErrorCode::InvalidState,
                "{what}必须拒绝"
            );
        }
    }

    /// T465 续：变更条目保留状态码、重命名原路径、冲突与未跟踪标记；忽略项不入列。
    #[test]
    fn parse_porcelain_v2_keeps_bounded_entries() {
        let stdout = "\
1 .M N... 100644 100644 100644 a1 b2 src/app.rs
1 M. N... 100644 100644 100644 c3 d4 README.md
2 R. N... 100644 100644 100644 g7 h8 R100 new.rs\told.rs
u UU N... 100644 100644 100644 100644 a b c d conflict.rs
? new_file.rs
! ignored.log
";
        let status = parse_porcelain_v2(stdout).expect("解析");
        assert_eq!(status.entries.len(), 5, "五条变更，忽略项不入列");
        assert_eq!(status.entries[0].code(), ".M");
        assert_eq!(status.entries[0].path, "src/app.rs");
        assert_eq!(status.entries[1].code(), "M.");
        assert_eq!(status.entries[2].path, "new.rs");
        assert_eq!(status.entries[2].orig_path.as_deref(), Some("old.rs"));
        assert!(status.entries[3].conflicted, "u 记录是冲突");
        assert_eq!(status.entries[4].code(), "??");
        assert_eq!(status.entries[4].path, "new_file.rs");
    }

    /// T465 续：条目超过上限显式拒绝，不静默截断。
    #[test]
    fn entries_are_rejected_past_the_cap() {
        let stdout = "? f.rs\n".repeat(MAX_STATUS_ENTRIES + 1);
        let err = parse_porcelain_v2(&stdout).expect_err("超限拒绝");
        assert!(err.message.contains("变更条目"), "{}", err.message);
    }

    /// T442／G2-03：摘要按最近写入优先、只含路径与次数、不含正文。
    #[test]
    fn summary_paths_and_counts_without_content() {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let session = crate::new_session(
            &conn,
            &policy,
            &actor,
            NewSession {
                title: "摘要".to_string(),
                model: None,
                cwd: None,
            },
            1_000,
        )
        .expect("会话");
        for (path, exec) in [("src/a.rs", "TX-1"), ("src/b.rs", "TX-2")] {
            whcode_store::preimage::record(&conn, &session.id, exec, path, 3, Some("old"), None)
                .expect("前像");
        }
        let summary = file_change_summary(&conn, &policy, &actor, &session.id, 8).expect("摘要");
        assert_eq!(summary.files, vec!["src/b.rs", "src/a.rs"]);
        assert_eq!(summary.counts, vec![1, 1]);
        let clamped = file_change_summary(&conn, &policy, &actor, &session.id, 1).expect("上限");
        assert_eq!(clamped.files, vec!["src/b.rs"]);
        assert_eq!(
            file_change_summary(&conn, &policy, &actor, "S-missing", 8)
                .expect_err("不存在的会话必须报错")
                .code,
            whcode_domain::ErrorCode::NotFound
        );
    }

    /// T465：暂存路径必须工作区相对、无控制字符、有界；结果排序去重并统一分隔符。
    #[test]
    fn stage_paths_are_normalized_and_reject_unsafe_input() {
        let normalized = validate_stage_paths(&[
            "src\\b.rs".to_string(),
            "src/a.rs".to_string(),
            "src/a.rs".to_string(),
        ])
        .expect("合法路径");
        assert_eq!(normalized, vec!["src/a.rs", "src/b.rs"]);
        assert_eq!(
            validate_stage_paths(&[]).expect_err("空列表必须拒绝").code,
            whcode_domain::ErrorCode::InvalidState
        );
        for bad in ["/etc/passwd", "../escape.rs", "a\nb.rs", "a\0b.rs", ""] {
            assert_eq!(
                validate_stage_paths(&[bad.to_string()])
                    .expect_err(bad)
                    .code,
                whcode_domain::ErrorCode::InvalidState,
                "{bad:?} 必须拒绝"
            );
        }
        let too_many = vec!["a".to_string(); MAX_STAGE_PATHS + 1];
        assert_eq!(
            validate_stage_paths(&too_many)
                .expect_err("超限必须拒绝")
                .code,
            whcode_domain::ErrorCode::InvalidState
        );
    }

    /// T465：提交说明去空白后非空、有界、允许换行与制表符但拒绝其它控制字符。
    #[test]
    fn commit_message_is_trimmed_and_bounded() {
        assert_eq!(
            validate_commit_message("  修复暂存写面  ").expect("合法"),
            "修复暂存写面"
        );
        assert_eq!(
            validate_commit_message("标题\n\n正文\t细节").expect("允许换行与制表"),
            "标题\n\n正文\t细节"
        );
        let long = "字".repeat(MAX_COMMIT_MESSAGE_CHARS + 1);
        for (message, what) in [
            ("   ", "空白说明"),
            ("a\0b", "控制字符"),
            (long.as_str(), "超长说明"),
        ] {
            assert_eq!(
                validate_commit_message(message).expect_err(what).code,
                whcode_domain::ErrorCode::InvalidState,
                "{what}必须拒绝"
            );
        }
    }

    /// T465：提交预览只校验——不审计、不执行；非法说明同样在预览阶段拒绝。
    #[test]
    fn commit_preview_validates_without_audit() {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let workspace = Path::new("D:/ws");
        let preview =
            commit(&conn, &policy, &actor, workspace, "  修复暂存写面  ", false).expect("预览");
        assert_eq!(preview.message, "修复暂存写面", "预览返回校验后的说明");
        assert!(!preview.committed, "预览不得执行");
        let audited: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
            .expect("审计计数");
        assert_eq!(audited, 0, "预览不写审计");
        assert_eq!(
            commit(&conn, &policy, &actor, workspace, "   ", false)
                .expect_err("空说明在预览阶段即拒绝")
                .code,
            whcode_domain::ErrorCode::InvalidState,
            "空说明在预览阶段即拒绝"
        );
    }

    /// T465：暂存路径校验先于审计——非法路径不留下审计记录。
    #[test]
    fn stage_rejects_unsafe_paths_before_audit() {
        let conn = Connection::open_in_memory().expect("内存库");
        whcode_store::apply_migrations(&conn).expect("迁移");
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let workspace = Path::new("D:/ws");
        for bad in ["../escape.rs", "/etc/passwd", "a\nb.rs"] {
            assert_eq!(
                stage_paths(&conn, &policy, &actor, workspace, &[bad.to_string()], true)
                    .expect_err(bad)
                    .code,
                whcode_domain::ErrorCode::InvalidState,
                "{bad:?} 必须拒绝"
            );
        }
        let audited: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
            .expect("审计计数");
        assert_eq!(audited, 0, "校验失败不得审计（审计先于执行，执行前先校验）");
    }

    /// T465／FR-835：暂存路径校验的失败面与归一（反斜杠转正斜杠、排序去重）。
    #[test]
    fn validate_stage_paths_normalizes_and_rejects_escapes() {
        assert_eq!(
            validate_stage_paths(&["b.rs".to_string(), "a.rs".to_string(), "a.rs".to_string()])
                .expect("合法"),
            vec!["a.rs".to_string(), "b.rs".to_string()],
            "结果排序去重"
        );
        assert_eq!(
            validate_stage_paths(&[r"dir\sub\file.rs".to_string()]).expect("反斜杠归一"),
            vec!["dir/sub/file.rs".to_string()],
            "反斜杠必须转成正斜杠（pathspec 换行分隔）"
        );
        for (paths, what) in [
            (Vec::<String>::new(), "空列表"),
            (vec!["  ".to_string()], "空白路径"),
            (vec!["/abs.rs".to_string()], "绝对路径"),
            (vec!["../escape.rs".to_string()], "父目录"),
            (vec!["a\nb.rs".to_string()], "换行"),
            (vec!["x".repeat(MAX_STAGE_PATH_CHARS + 1)], "超长"),
        ] {
            assert_eq!(
                validate_stage_paths(&paths).expect_err(what).code,
                whcode_domain::ErrorCode::InvalidState,
                "{what} 必须拒绝"
            );
        }
        let too_many = vec!["a.rs".to_string(); MAX_STAGE_PATHS + 1];
        assert!(
            validate_stage_paths(&too_many).is_err(),
            "一次暂存条数超限必须拒绝"
        );
    }

    /// T465／FR-835：porcelain v2 的畸形记录与条目上限不得被猜测吸收。
    #[test]
    fn parse_porcelain_v2_rejects_malformed_and_unbounded_records() {
        for (stdout, what) in [
            ("1 .M\n", "缺路径字段"),
            ("1 .M N... 100644 100644 100644 a1 b2 \n", "空路径"),
        ] {
            assert_eq!(
                parse_porcelain_v2(stdout).expect_err(what).code,
                whcode_domain::ErrorCode::InvalidState,
                "{what} 必须拒绝"
            );
        }
        // 重命名记录缺 TAB：按单路径处理，不凭空补原路径。
        let rename = parse_porcelain_v2("2 R. N... 100644 100644 100644 g7 h8 R100 only.rs\n")
            .expect("解析");
        assert_eq!(rename.entries[0].path, "only.rs");
        assert_eq!(rename.entries[0].orig_path, None);
        // 分支名超长截断到上限；空分支头视为无分支。
        let long_branch = format!("# branch.head {}\n", "b".repeat(MAX_BRANCH_CHARS + 10));
        let status = parse_porcelain_v2(&long_branch).expect("解析");
        assert_eq!(
            status
                .branch
                .as_deref()
                .map(str::chars)
                .map(Iterator::count),
            Some(MAX_BRANCH_CHARS)
        );
        assert_eq!(
            parse_porcelain_v2("# branch.head \n").expect("解析").branch,
            None
        );
        // 变更条目超上限：拒绝而不是截断（截断会让界面少报改动）。
        let too_many = "1 .M N... 100644 100644 100644 a1 b2 f.rs\n".repeat(MAX_STATUS_ENTRIES + 1);
        assert_eq!(
            parse_porcelain_v2(&too_many).expect_err("条目超限").code,
            whcode_domain::ErrorCode::InvalidState
        );
    }

    /// z.M.134／FR-813：会话 cwd 目录解析——工作区内相对／绝对路径可选，空串回落工作区根；
    /// 越界（`..`、外部绝对路径）、不存在与文件路径一律拒绝。
    #[test]
    fn resolve_workspace_subdir_accepts_inside_and_rejects_escape() {
        let root = whcode_platform::testing::temp_dir_path("whcode-ws-subdir").expect("临时目录");
        std::fs::create_dir_all(root.join(".whcode/worktrees/3f2a")).expect("建 worktree 目录");
        assert_eq!(
            resolve_workspace_subdir(&root, "  ").expect("空串回落根"),
            root,
            "空白路径回落工作区根本身"
        );
        let cwd =
            resolve_workspace_subdir(&root, ".whcode/worktrees/3f2a").expect("工作区内相对路径");
        assert!(
            cwd.ends_with("3f2a"),
            "解析结果指向 worktree 目录：{}",
            cwd.display()
        );
        let abs =
            resolve_workspace_subdir(&root, &cwd.display().to_string()).expect("工作区内绝对路径");
        assert_eq!(abs, cwd);
        assert!(
            resolve_workspace_subdir(&root, "..").is_err(),
            "`..` 越界必须拒绝"
        );
        let outside =
            whcode_platform::testing::temp_dir_path("whcode-ws-outside").expect("外部目录");
        assert!(
            resolve_workspace_subdir(&root, &outside.display().to_string()).is_err(),
            "工作区外绝对路径必须拒绝"
        );
        assert!(
            resolve_workspace_subdir(&root, "missing-dir").is_err(),
            "不存在目录必须拒绝"
        );
        let file = root.join("file.txt");
        std::fs::write(&file, "x").expect("写文件");
        assert!(
            resolve_workspace_subdir(&root, "file.txt").is_err(),
            "文件不是目录必须拒绝"
        );
    }
}
