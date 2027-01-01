//! 多规格账本上下文（ZA-001，FR-809）：`--spec` 参数、`ledger.toml` 规则与三件套读取。
//!
//! 默认规格仍是 `001-whcode-harness`，无参数时的行为与改造前一致。规格目录只允许位于
//! 仓库 `specs/` 下；`--spec` 拒绝绝对路径与 `..`。

use std::path::{Component, Path, PathBuf};

/// 无 `--spec` 时的默认规格。
pub(crate) const DEFAULT_SPEC: &str = "001-whcode-harness";

/// 账本编号规则。001 用 `T001`／`Check 1`；004 用 `ZA-001`／`ZC-001`。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LedgerRules {
    /// 任务条目前缀，例如 `T` 或 `ZA-`。
    pub(crate) task_prefix: String,
    /// Check 条目前缀，例如 `Check ` 或 `ZC-`。
    pub(crate) check_prefix: String,
    /// Check 编号补零宽度：001 为 0（`Check 1`），004 为 3（`ZC-001`）。
    pub(crate) check_width: usize,
    /// 可选的任务计数声明模板，占位符 `{n}`／`{nnn}`。
    pub(crate) task_declaration: Option<String>,
    /// 可选的 Check 计数声明模板，占位符 `{n}`／`{nnn}`。
    pub(crate) check_declaration: Option<String>,
    /// 可选：FR 集合从哪个规格目录的 `spec.md` 读取（004 复用 001 的 FR 编号）。
    ///
    /// 缺席即“从本规格目录读”，与 001 及改造前行为一致。plan.md §3.3 明定 004 的
    /// FR 仍取 001；没有这个键时 `coherence`／`traceability` 会把 004 自己的
    /// spec.md（不逐条定义 FR-7xx）当作 FR 全集，源码里的正常引用因此被判成“幻影 FR”。
    pub(crate) fr_source: Option<String>,
    /// 可选：本规格**实际承接**的 FR 编号闭集（逗号分隔，支持 `NNN-MMM` 区间）。
    ///
    /// 只对 FR 闭合类谓词生效（COH-A2-01：在档 FR 必须有本账本任务）。004 复用 001 的
    /// FR 编号但不承接全部 230 条；缺此声明时闭合谓词会用 001 全集要求 004 账本，
    /// 产生“FR-101 缺任务”这类设计性假红（2026-12-23 用户批准按子集判定）。
    /// 缺席即“承接来源规格的全部 FR”，与 001 行为一致。
    pub(crate) fr_scope: Option<Vec<String>>,
}

impl Default for LedgerRules {
    fn default() -> Self {
        Self {
            task_prefix: "T".to_string(),
            check_prefix: "Check ".to_string(),
            check_width: 0,
            task_declaration: None,
            check_declaration: None,
            fr_source: None,
            fr_scope: None,
        }
    }
}

impl LedgerRules {
    /// 任务标签：`T001` 或 `ZA-001`。
    pub(crate) fn task_label(&self, number: u32) -> String {
        format!("{}{number:03}", self.task_prefix)
    }

    /// Check 标签：`Check 1` 或 `ZC-001`。
    pub(crate) fn check_label(&self, number: u32) -> String {
        format!(
            "{}{number:0width$}",
            self.check_prefix,
            width = self.check_width
        )
    }
}

/// 渲染计数声明模板：先替换 `{nnn}`（三位补零），再替换 `{n}`。
pub(crate) fn render_declaration(template: &str, count: usize) -> String {
    template
        .replace("{nnn}", &format!("{count:03}"))
        .replace("{n}", &count.to_string())
}

/// 一次门禁调用使用的规格上下文。
#[derive(Clone, Debug)]
pub(crate) struct SpecContext {
    /// 仓库根。
    pub(crate) root: PathBuf,
    /// 规格标识，例如 `004-zcode420-full-alignment`。
    pub(crate) id: String,
    /// 规格目录（`root/specs/<id>`）。
    pub(crate) dir: PathBuf,
    /// 编号规则。
    pub(crate) rules: LedgerRules,
}

impl SpecContext {
    /// 是否为 001 主规格（主规格才校验 `software-engineering-process.md` 的计数声明）。
    pub(crate) fn primary(&self) -> bool {
        self.id == DEFAULT_SPEC
    }

    /// 读取规格目录内的文件。
    pub(crate) fn read(&self, name: &str) -> Result<String, String> {
        let path = self.dir.join(name);
        std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))
    }

    /// `spec.md`。
    pub(crate) fn spec(&self) -> Result<String, String> {
        self.read("spec.md")
    }

    /// FR 定义所在的 `spec.md` 文本（z.A.001 复盘：004 复用 001 的 FR 编号）。
    ///
    /// `ledger.toml` 声明了 `fr_source` 时，从该规格目录读取；否则读本规格目录。
    /// 该来源只影响“FR 全集”的判定（幻影 FR、FR 闭合、FR→ADR 引用），
    /// 任务与 Check 永远取本规格目录——两套账本不合并。
    ///
    /// # Errors
    ///
    /// 目录不可解析、来源规格目录不存在或缺少 `spec.md` 时返回错误（不静默回退到本目录：
    /// 那会让 004 又回到“用自己的 spec 当 FR 全集”的错误判定）。
    pub(crate) fn fr_spec(&self) -> Result<String, String> {
        let Some(source) = self.rules.fr_source.as_deref() else {
            return self.spec();
        };
        // `resolve` 返回的是 `SpecContext`（已校验存在性与三件套），取其目录读 spec.md。
        let source_context = resolve(&self.root, source)?;
        let path = source_context.dir.join("spec.md");
        std::fs::read_to_string(&path)
            .map_err(|err| format!("{}（fr_source={source}）: {err}", path.display()))
    }

    /// `tasks.md`。
    pub(crate) fn tasks(&self) -> Result<String, String> {
        self.read("tasks.md")
    }

    /// `checklist.md`。
    pub(crate) fn checklist(&self) -> Result<String, String> {
        self.read("checklist.md")
    }
}

/// 从参数中取出 `--spec <值>`，其余参数原样保留。
///
/// 单值：同一命令重复出现 `--spec` 即报错；需要多个规格时分别调用。
pub(crate) fn parse_args(
    root: &Path,
    args: &[String],
) -> Result<(Vec<String>, SpecContext), String> {
    let mut remaining = Vec::with_capacity(args.len());
    let mut value: Option<&str> = None;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--spec" {
            if value.is_some() {
                return Err("--spec 只接受一次；多个规格请分别调用".to_string());
            }
            let Some(next) = args.get(index + 1) else {
                return Err("--spec 需要一个规格标识或路径".to_string());
            };
            value = Some(next);
            index += 2;
            continue;
        }
        remaining.push(args[index].clone());
        index += 1;
    }
    let context = resolve(root, value.unwrap_or(DEFAULT_SPEC))?;
    Ok((remaining, context))
}

/// 把 `--spec` 取值解析为规格上下文。
pub(crate) fn resolve(root: &Path, value: &str) -> Result<SpecContext, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("--spec 取值不能为空".to_string());
    }
    let candidate = Path::new(value);
    if candidate.is_absolute() {
        return Err(format!("--spec 不接受绝对路径：{value}"));
    }
    if candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(format!("--spec 不接受 `..`：{value}"));
    }

    let specs_root = root.join("specs");
    let dir = if value.contains('/') || value.contains('\\') {
        root.join(candidate)
    } else {
        let exact = specs_root.join(value);
        if exact.is_dir() {
            exact
        } else {
            let prefix = format!("{value}-");
            let mut matches = std::fs::read_dir(&specs_root)
                .map_err(|err| format!("specs/: {err}"))?
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry.file_type().is_ok_and(|kind| kind.is_dir())
                        && entry.file_name().to_string_lossy().starts_with(&prefix)
                })
                .map(|entry| entry.path())
                .collect::<Vec<_>>();
            matches.sort();
            match matches.len() {
                1 => matches.remove(0),
                0 => return Err(format!("找不到规格 `{value}`（specs/ 下无匹配目录）")),
                _ => return Err(format!("规格前缀 `{value}` 匹配多个目录，请写完整标识")),
            }
        }
    };

    if !dir.starts_with(&specs_root) {
        return Err(format!("--spec 必须位于 specs/ 下：{value}"));
    }
    if !dir.is_dir() {
        return Err(format!("规格目录不存在：{}", dir.display()));
    }
    for required in ["spec.md", "tasks.md", "checklist.md"] {
        if !dir.join(required).is_file() {
            return Err(format!("规格目录缺少 {required}：{}", dir.display()));
        }
    }
    let id = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| format!("无法取得规格标识：{}", dir.display()))?;
    let rules = load_rules(&dir)?;
    Ok(SpecContext {
        root: root.to_path_buf(),
        id,
        dir,
        rules,
    })
}

/// 读取规格目录的可选 `ledger.toml`；不存在时使用 001 的默认规则。
///
/// 支持 `task_prefix`、`check_prefix`、`check_width`、`task_declaration`、
/// `check_declaration`；字符串值必须用双引号，`check_width` 为裸数字。其余行按注释忽略；
/// 未知键或重复键报错，避免拼写错误静默生效。
/// 读取规格目录的 `ledger.toml` 规则（供其他门禁只读复用；不存在时返回默认规则）。
///
/// # Errors
///
/// 文件不可读、键格式错误、重复键或未知键时返回错误。
pub(crate) fn read_rules(dir: &Path) -> Result<LedgerRules, String> {
    load_rules(dir)
}

fn load_rules(dir: &Path) -> Result<LedgerRules, String> {
    let path = dir.join("ledger.toml");
    if !path.is_file() {
        return Ok(LedgerRules::default());
    }
    let text =
        std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut rules = LedgerRules::default();
    let mut seen = std::collections::BTreeSet::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!(
                "{}:{} 需要 `key = \"value\"`",
                path.display(),
                number + 1
            ));
        };
        let key = key.trim();
        let value = value.trim();
        if !seen.insert(key.to_string()) {
            return Err(format!("{}:{} 重复键 {key}", path.display(), number + 1));
        }
        match key {
            "task_prefix" => rules.task_prefix = quoted(&path, number, value)?,
            "check_prefix" => rules.check_prefix = quoted(&path, number, value)?,
            "check_width" => {
                rules.check_width = value.parse().map_err(|_| {
                    format!("{}:{} check_width 必须是整数", path.display(), number + 1)
                })?;
            }
            "task_declaration" => {
                rules.task_declaration = Some(quoted(&path, number, value)?);
            }
            "check_declaration" => {
                rules.check_declaration = Some(quoted(&path, number, value)?);
            }
            "fr_source" => {
                rules.fr_source = Some(quoted(&path, number, value)?);
            }
            "fr_scope" => {
                rules.fr_scope = Some(parse_fr_scope(
                    &path,
                    number,
                    &quoted(&path, number, value)?,
                )?);
            }
            other => {
                return Err(format!("{}:{} 未知键 {other}", path.display(), number + 1));
            }
        }
    }
    Ok(rules)
}

/// 解析 `fr_scope` 声明：逗号分隔的 `NNN` 或 `NNN-MMM` 区间，展开为编号串集合。
///
/// 编号统一为三位补零形式（与 `spec_fr_ids` 的输出口径一致）。区间左端必须不大于右端，
/// 单段跨度不超过 999（防止手误写成 `001-999` 之类把全集当成子集）。
fn parse_fr_scope(path: &Path, number: usize, value: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for segment in value.split(',') {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let invalid = || {
            format!(
                "{}:{} fr_scope 片段 `{segment}` 不是 NNN 或 NNN-MMM",
                path.display(),
                number + 1
            )
        };
        let (start, end) = match segment.split_once('-') {
            Some((start, end)) => (
                start.trim().parse::<u32>().map_err(|_| invalid())?,
                end.trim().parse::<u32>().map_err(|_| invalid())?,
            ),
            None => {
                let single = segment.parse::<u32>().map_err(|_| invalid())?;
                (single, single)
            }
        };
        if start > end || end - start > 999 {
            return Err(format!(
                "{}:{} fr_scope 区间 {start}-{end} 非法（左端不得大于右端，跨度 ≤999）",
                path.display(),
                number + 1
            ));
        }
        for ident in start..=end {
            out.push(format!("{ident:03}"));
        }
    }
    if out.is_empty() {
        return Err(format!(
            "{}:{} fr_scope 不能为空",
            path.display(),
            number + 1
        ));
    }
    out.sort();
    out.dedup();
    Ok(out)
}

fn quoted(path: &Path, number: usize, value: &str) -> Result<String, String> {
    value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .map(str::to_string)
        .ok_or_else(|| format!("{}:{} 值必须用双引号", path.display(), number + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn repo_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("仓库根")
    }

    #[test]
    fn default_is_001_and_keeps_arguments() {
        let root = repo_root();
        let (remaining, context) =
            parse_args(&root, &args(&["counts", "--json"])).expect("default");
        assert_eq!(remaining, args(&["counts", "--json"]));
        assert_eq!(context.id, DEFAULT_SPEC);
        assert!(context.primary());
        assert_eq!(context.rules, LedgerRules::default());
    }

    #[test]
    fn spec_is_removed_from_remaining_arguments() {
        let root = repo_root();
        let (remaining, context) =
            parse_args(&root, &args(&["counts", "--spec", "004", "--json"])).expect("spec");
        assert_eq!(remaining, args(&["counts", "--json"]));
        assert_eq!(context.id, "004-zcode420-full-alignment");
        assert_eq!(context.rules.task_prefix, "ZA-");
        assert_eq!(context.rules.check_prefix, "ZC-");
        assert_eq!(context.rules.check_width, 3);
    }

    #[test]
    fn duplicate_spec_is_rejected() {
        let error = parse_args(
            &repo_root(),
            &args(&["counts", "--spec", "001", "--spec", "004"]),
        )
        .expect_err("duplicate");
        assert!(error.contains("只接受一次"));
    }

    #[test]
    fn parent_directory_is_rejected() {
        let error = resolve(&repo_root(), "../001-whcode-harness").expect_err("parent");
        assert!(error.contains(".."));
    }

    #[test]
    fn absolute_path_is_rejected() {
        // 跨平台：Unix 的 "/" 与 Windows 的 "C:/Windows" 分别在各平台为绝对路径；
        // 逐项只在"当前平台确认为绝对"时断言，不依赖 cfg（避免分层门禁）。
        for candidate in ["/", "C:/Windows"] {
            if std::path::Path::new(candidate).is_absolute() {
                let error = resolve(&repo_root(), candidate).expect_err("absolute");
                assert!(error.contains("绝对路径"));
            }
        }
    }

    #[test]
    fn unknown_spec_is_rejected() {
        let error = resolve(&repo_root(), "999").expect_err("unknown");
        assert!(error.contains("找不到规格"));
    }
}
