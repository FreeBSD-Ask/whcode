//! # 命令只读分级（REC-003／005）
//!
//! 对 shell 工具的单命令脚本做三级分类，结果**只用于审批展示与审计**：
//! 不授予任何权限、不跳过任何审批，ADR-070 的“白名单之外一律询问”姿态不变。
//! 分类是情报，不是授权（上游把分级同时用作自动放行依据；本仓刻意不采用，
//! 放宽审批属安全姿态变更，须用户批准 + ADR）。
//!
//! ## 判定口径
//!
//! - 含 shell 控制结构（`;`、管道、重定向、命令替换、换行等）一律 `Unknown`：
//!   “首词”失去命令身份意义；
//! - 程序族按首词查表：只读程序 → `ReadOnly`；已知写程序 → `WorkspaceWrite`；
//!   其余（含构建工具、包管理器、解释器）→ `Unknown`；
//! - `git`／`find`／`sort` 按子命令与旗标细分（`find -delete`、`sort -o`、
//!   `git -c …`、`git commit` 不算只读）；
//! - 判定从严：拿不准就 `Unknown`，宁可少标只读也不给写命令贴只读标签。

/// 单命令风险分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRisk {
    /// 只读：不修改文件、不启动子程序（`ls`、`cat`、`git status` 等）。
    ReadOnly,
    /// 工作区写：修改文件或仓库状态（`rm`、`mv`、`git commit` 等）。
    WorkspaceWrite,
    /// 未识别：可能联网、启动子程序或写入仓库外路径（构建工具、解释器、复合脚本）。
    Unknown,
}

impl CommandRisk {
    /// 稳定串（审计与展示共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::WorkspaceWrite => "workspace_write",
            Self::Unknown => "unknown",
        }
    }
}

/// 只读程序（首词精确匹配；无副作用旗标的常见查看类命令）。
const READ_ONLY_PROGRAMS: &[&str] = &[
    "ls",
    "cat",
    "head",
    "tail",
    "wc",
    "pwd",
    "echo",
    "printf",
    "file",
    "stat",
    "du",
    "df",
    "which",
    "where",
    "type",
    "basename",
    "dirname",
    "realpath",
    "readlink",
    "uname",
    "whoami",
    "id",
    "groups",
    "cut",
    "tr",
    "rev",
    "uniq",
    "grep",
    "rg",
    "diff",
    "cmp",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "sha512sum",
    "jq",
    "true",
    "false",
];

/// 已知写程序（修改文件或目录）。
const WRITE_PROGRAMS: &[&str] = &[
    "mkdir", "touch", "rm", "rmdir", "mv", "cp", "ln", "chmod", "chown", "truncate", "tee",
    "install", "dd", "mkfifo", "shred",
];

/// 分类一个单命令脚本。
#[must_use]
pub fn classify(script: &str) -> CommandRisk {
    let Some(tokens) = tokenize(script) else {
        return CommandRisk::Unknown;
    };
    let Some((program, args)) = tokens.split_first() else {
        return CommandRisk::Unknown;
    };
    match *program {
        "git" => classify_git(args),
        "find" => classify_find(args),
        "sort" => classify_sort(args),
        "date" => classify_date(args),
        "rg" => classify_rg(args),
        _ => {
            if READ_ONLY_PROGRAMS.contains(program) {
                CommandRisk::ReadOnly
            } else if WRITE_PROGRAMS.contains(program) {
                CommandRisk::WorkspaceWrite
            } else {
                CommandRisk::Unknown
            }
        }
    }
}

/// 审批展示用的一句分类说明（静态文案，不回显脚本内容，避免把用户输入带进审计文本）。
#[must_use]
pub fn describe(script: &str) -> String {
    let text = match classify(script) {
        CommandRisk::ReadOnly => "命令分类：只读（未因此授予权限，仍按规则确认）",
        CommandRisk::WorkspaceWrite => "命令分类：工作区写（会修改文件或仓库状态）",
        CommandRisk::Unknown => "命令分类：未识别（可能写文件、联网或启动子程序）",
    };
    text.to_string()
}

/// 空白切分；含控制结构时返回 `None`。
fn tokenize(script: &str) -> Option<Vec<&str>> {
    if script.chars().any(|c| {
        matches!(
            c,
            ';' | '|' | '&' | '$' | '`' | '\n' | '\r' | '>' | '<' | '(' | ')'
        )
    }) {
        return None;
    }
    let tokens: Vec<&str> = script.split_whitespace().collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

const GIT_READ_ONLY: &[&str] = &[
    "status",
    "log",
    "diff",
    "show",
    "blame",
    "grep",
    "ls-files",
    "ls-tree",
    "rev-parse",
    "describe",
    "shortlog",
    "show-ref",
    "for-each-ref",
    "cat-file",
    "count-objects",
    "fsck",
    "version",
    "help",
    "whatchanged",
];

const GIT_WRITE: &[&str] = &[
    "add",
    "am",
    "apply",
    "checkout",
    "cherry-pick",
    "clean",
    "clone",
    "commit",
    "fetch",
    "gc",
    "init",
    "merge",
    "mv",
    "prune",
    "pull",
    "push",
    "rebase",
    "reset",
    "restore",
    "revert",
    "rm",
    "submodule",
    "switch",
    "worktree",
    "bisect",
];

/// 借旗标启动他者的 git 选项（与白名单的 `launches_nested_program` 同口径）。
fn git_launch_option(token: &str) -> bool {
    token.starts_with("--config-env")
        || token.starts_with("--exec-path")
        || token.starts_with("--upload-pack")
        || token.starts_with("--receive-pack")
        || token.starts_with("--output")
        || token == "-p"
        || token == "--pager"
        || token.starts_with("-O")
        || (token != "--" && token.starts_with("-c"))
}

fn classify_git(args: &[&str]) -> CommandRisk {
    if args.iter().any(|token| git_launch_option(token)) {
        return CommandRisk::Unknown;
    }
    let Some((sub, rest)) = args.split_first() else {
        return CommandRisk::Unknown;
    };
    match *sub {
        "branch" => classify_git_list(
            rest,
            &["-a", "-r", "-v", "-vv", "--list", "--show-current"],
            CommandRisk::WorkspaceWrite,
        ),
        "tag" => classify_git_list(
            rest,
            &["-l", "--list", "-n", "-v", "--sort", "--contains"],
            CommandRisk::WorkspaceWrite,
        ),
        "remote" => classify_git_list(rest, &["-v", "--verbose"], CommandRisk::Unknown),
        "stash" => match rest.first().copied() {
            Some("list" | "show") => CommandRisk::ReadOnly,
            Some("push" | "pop" | "apply" | "drop" | "clear" | "save") => {
                CommandRisk::WorkspaceWrite
            }
            _ => CommandRisk::Unknown,
        },
        "config" => classify_git_config(rest),
        "reflog" => match rest.first().copied() {
            None | Some("show") => CommandRisk::ReadOnly,
            _ => CommandRisk::WorkspaceWrite,
        },
        other if GIT_READ_ONLY.contains(&other) => CommandRisk::ReadOnly,
        other if GIT_WRITE.contains(&other) => CommandRisk::WorkspaceWrite,
        _ => CommandRisk::Unknown,
    }
}

/// 列举型 git 子命令：只允许白名单旗标；位置参数仅在带 `-l`／`--list` 时视为
/// 模式（`git tag -l 'v*'`），否则按 `positional_risk` 处置——`branch`／`tag` 的
/// 位置参数是创建操作（`git branch new-name`、`git tag v1`），`remote` 的无法判定。
fn classify_git_list(
    args: &[&str],
    allowed_flags: &[&str],
    positional_risk: CommandRisk,
) -> CommandRisk {
    let mut list_flag = false;
    for token in args {
        if token.starts_with('-') {
            if !allowed_flags.contains(token) {
                return CommandRisk::Unknown;
            }
            if matches!(*token, "-l" | "--list") {
                list_flag = true;
            }
        }
    }
    let has_positional = args.iter().any(|token| !token.starts_with('-'));
    if has_positional && !list_flag {
        positional_risk
    } else {
        CommandRisk::ReadOnly
    }
}

fn classify_git_config(args: &[&str]) -> CommandRisk {
    let reads = args.iter().any(|token| {
        matches!(
            *token,
            "-l" | "--list" | "--get" | "--get-all" | "--get-regexp" | "--get-urlmatch"
        ) || token.starts_with("--get")
    });
    let writes = args.iter().any(|token| {
        matches!(
            *token,
            "--add"
                | "--unset"
                | "--unset-all"
                | "--replace-all"
                | "--edit"
                | "-e"
                | "--rename-section"
                | "--remove-section"
        )
    });
    if writes {
        CommandRisk::WorkspaceWrite
    } else if reads {
        CommandRisk::ReadOnly
    } else {
        // 无显式旗标时按位置参数个数判定：`git config user.name` 读、`git config user.name x` 写。
        match args.iter().filter(|token| !token.starts_with('-')).count() {
            0 => CommandRisk::Unknown,
            1 => CommandRisk::ReadOnly,
            _ => CommandRisk::WorkspaceWrite,
        }
    }
}

fn classify_find(args: &[&str]) -> CommandRisk {
    let writes = args.iter().any(|token| {
        matches!(
            *token,
            "-delete"
                | "-exec"
                | "-execdir"
                | "-ok"
                | "-okdir"
                | "-fprint"
                | "-fprint0"
                | "-fprintf"
                | "-fls"
        )
    });
    if writes {
        CommandRisk::WorkspaceWrite
    } else {
        CommandRisk::ReadOnly
    }
}

fn classify_sort(args: &[&str]) -> CommandRisk {
    if args
        .iter()
        .any(|token| *token == "-o" || token.starts_with("--output"))
    {
        CommandRisk::WorkspaceWrite
    } else {
        CommandRisk::ReadOnly
    }
}

fn classify_date(args: &[&str]) -> CommandRisk {
    if args
        .iter()
        .any(|token| *token == "-s" || token.starts_with("--set"))
    {
        CommandRisk::WorkspaceWrite
    } else {
        CommandRisk::ReadOnly
    }
}

fn classify_rg(args: &[&str]) -> CommandRisk {
    // `--pre` 会执行任意程序对每个文件预处理。
    if args.iter().any(|token| token.starts_with("--pre")) {
        CommandRisk::Unknown
    } else {
        CommandRisk::ReadOnly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_commands_are_recognized() {
        for script in [
            "ls -la",
            "cat README.md",
            "grep -rn TODO src",
            "rg --files",
            "head -20 Cargo.toml",
            "wc -l src/lib.rs",
            "diff a.txt b.txt",
            "jq . Cargo.json",
            "find . -name '*.rs'",
            "sort Cargo.toml",
        ] {
            assert_eq!(classify(script), CommandRisk::ReadOnly, "{script}");
        }
    }

    #[test]
    fn write_commands_are_recognized() {
        for script in [
            "rm -rf target",
            "mv a b",
            "cp a b",
            "mkdir out",
            "chmod 600 key",
            "tee log.txt",
            "sort -o sorted.txt in.txt",
            "find . -name '*.tmp' -delete",
            "find . -exec rm {} ;",
        ] {
            let risk = classify(script);
            assert!(
                matches!(risk, CommandRisk::WorkspaceWrite | CommandRisk::Unknown),
                "{script} 判为 {risk:?}"
            );
        }
        assert_eq!(classify("rm -rf target"), CommandRisk::WorkspaceWrite);
        assert_eq!(classify("sort -o out in"), CommandRisk::WorkspaceWrite);
        assert_eq!(classify("find . -delete"), CommandRisk::WorkspaceWrite);
    }

    #[test]
    fn git_read_only_and_write_are_separated() {
        for script in [
            "git status",
            "git log --oneline -5",
            "git diff --stat",
            "git show HEAD",
            "git branch",
            "git branch -vv",
            "git tag -l",
            "git remote -v",
            "git stash list",
            "git config --get user.name",
        ] {
            assert_eq!(classify(script), CommandRisk::ReadOnly, "{script}");
        }
        for script in [
            "git commit -m msg",
            "git checkout main",
            "git reset --hard",
            "git branch new-branch",
            "git tag v1.0",
            "git config user.name x",
            "git stash push",
            "git push origin main",
        ] {
            assert_eq!(classify(script), CommandRisk::WorkspaceWrite, "{script}");
        }
    }

    #[test]
    fn git_launch_options_are_unknown() {
        for script in [
            "git -c core.pager=calc.exe log",
            "git --exec-path /tmp log",
            "git --output out.txt diff",
            "git log --upload-pack evil",
        ] {
            assert_eq!(classify(script), CommandRisk::Unknown, "{script}");
        }
    }

    #[test]
    fn control_structures_are_unknown() {
        for script in [
            "ls; rm -rf /",
            "cat a | sh",
            "echo hi > file",
            "ls && rm x",
            "`rm -rf /`",
            "echo $(rm x)",
            "ls\nrm x",
        ] {
            assert_eq!(classify(script), CommandRisk::Unknown, "{script}");
        }
    }

    #[test]
    fn unknown_programs_stay_unknown() {
        for script in [
            "cargo build",
            "npm install",
            "curl https://example.com",
            "bash -c 'ls'",
            "python script.py",
            "rg --pre cat pattern",
            "",
            "   ",
        ] {
            assert_eq!(classify(script), CommandRisk::Unknown, "{script}");
        }
    }

    #[test]
    fn describe_is_static_text() {
        assert!(describe("ls").contains("只读"));
        assert!(describe("rm x").contains("工作区写"));
        assert!(describe("cargo build").contains("未识别"));
        // 不回显脚本内容（避免把用户输入带进审计文本）。
        assert!(!describe("ls secret-token.txt").contains("secret-token"));
    }
}
