//! # 工作区摘要（T442／G2-03；T465／FR-835）
//!
//! 文件变更摘要的来源是**前像表**（`file_preimages`）：每次成功写调用在登记前像时
//! 留下改前内容或跳过原因，天然记录“哪些文件被改过”。摘要只取路径与次数，
//! 不含正文——正文仍走前像列表的授权与截断规则。所有读取都按 `SessionRead` 授权。
//!
//! Git 状态（[`WorkspaceStatus`]）只解析 `git status --porcelain=v2 --branch` 的输出，
//! 由装配根经受控子进程取得；本模块不执行进程、不读磁盘，只做有界计数与分支解析。

use duckdb::Connection;
use serde::Serialize;
use whcode_domain::WhError;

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
        assert!(
            parse_porcelain_v2("# branch.head main\n1 .M\0evil\n").is_err(),
            "NUL 拒绝"
        );
        let long = format!("1 .M {}\n", "x".repeat(MAX_STATUS_LINE_CHARS + 1));
        assert!(parse_porcelain_v2(&long).is_err(), "超长单行拒绝");
        // 忽略项不产生条目，确保命中的是行数上限而不是条目上限。
        let many = "! ignored\n".repeat(MAX_STATUS_LINES + 1);
        assert!(parse_porcelain_v2(&many).is_err(), "超行数拒绝");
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
        assert!(file_change_summary(&conn, &policy, &actor, "S-missing", 8).is_err());
    }
}
