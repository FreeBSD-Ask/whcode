//! `arch-check` 门禁：按 `architecture.toml` 校验 crate 依赖声明、
//! 文件行数上限与豁免陈旧（REC-004／005）。
//!
//! 设计对齐上游 `architecture-policy.yaml` 的机器可执行部分，但按 WHCode 事实调整：
//! 依赖从对应 `Cargo.toml` 的 `[dependencies]` 读取并与声明双向对账；不引入 TOML 依赖
//! （手写子集解析，与 `ledger.rs` 同口径）。模块级 `publicEntrypoints`／`layers` 为本轮增量后的
//! 下一批，见 `specs/005-zcode420-source-deep-assessment/recommendation.md` REC-004。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// 单个 crate 的声明（`[[crate]]`）。
#[derive(Debug)]
struct CrateDecl {
    id: String,
    manifest: PathBuf,
    owner: String,
    requires: BTreeSet<String>,
    max_file_lines: Option<usize>,
}

/// 文件行数豁免（`[[exception]]`）；豁免不是永久权利。
#[derive(Debug)]
struct ExceptionDecl {
    path: String,
    reason: String,
    review: String,
}

/// `architecture.toml` 解析结果。
#[derive(Debug, Default)]
struct Policy {
    schema_version: u32,
    max_file_lines: usize,
    /// 单文件公开函数上限；缺省表示不检查（`[global]` 未声明该键）。
    max_public_methods: Option<usize>,
    managed_only: bool,
    crates: Vec<CrateDecl>,
    exceptions: Vec<ExceptionDecl>,
}

/// 值种类（手写子集解析）。
#[derive(Debug)]
enum Value {
    Str(String),
    Int(u64),
}

/// 去掉行注释（本文件不使用引号内 `#`，取第一个 `#` 之前即可）。
fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(index) => &line[..index],
        None => line,
    }
}

/// 解析标量值：字符串、整数、布尔（映射到 0／1）。
fn parse_value(raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("空值".to_string());
    }
    if let Some(inner) = raw.strip_prefix('"') {
        let inner = inner.strip_suffix('"').ok_or("字符串值缺少结束引号")?;
        return Ok(Value::Str(inner.to_string()));
    }
    if raw == "true" {
        return Ok(Value::Int(1));
    }
    if raw == "false" {
        return Ok(Value::Int(0));
    }
    raw.parse::<u64>()
        .map(Value::Int)
        .map_err(|_| format!("无法解析的值：{raw}"))
}

fn as_str(value: Value) -> Result<String, String> {
    match value {
        Value::Str(text) => Ok(text),
        Value::Int(number) => Err(format!("期望字符串，得到整数 {number}")),
    }
}

fn as_usize(value: Value) -> Result<usize, String> {
    match value {
        Value::Int(number) => usize::try_from(number).map_err(|_| "整数超出范围".to_string()),
        Value::Str(text) => Err(format!("期望整数，得到字符串 {text}")),
    }
}

fn as_bool(value: Value) -> Result<bool, String> {
    match value {
        Value::Int(1) => Ok(true),
        Value::Int(0) => Ok(false),
        Value::Int(number) => Err(format!("期望布尔，得到整数 {number}")),
        Value::Str(text) => Err(format!("期望布尔，得到字符串 {text}")),
    }
}

/// 解析 `requires = ["a", "b"]` 这样的字符串数组。
fn parse_string_array(raw: &str) -> Result<Vec<String>, String> {
    let raw = raw.trim();
    let inner = raw
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .ok_or("数组缺少方括号")?;
    let mut out = Vec::new();
    for part in inner.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let element = part
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .ok_or("数组元素必须带引号")?;
        out.push(element.to_string());
    }
    Ok(out)
}

/// 解析 `architecture.toml` 文本（子集：顶层键、`[global]`、`[[crate]]`、`[[exception]]`）。
fn parse_policy(text: &str) -> Result<Policy, String> {
    let mut policy = Policy {
        max_file_lines: 6000,
        ..Policy::default()
    };
    let mut section: Option<String> = None;
    let mut crate_index: Option<usize> = None;
    for (index, raw_line) in text.lines().enumerate() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        let lineno = index + 1;
        if let Some(rest) = line.strip_prefix("[[") {
            let name = rest
                .strip_suffix("]]")
                .ok_or(format!("第 {lineno} 行数组表缺少 ]]"))?;
            match name.trim() {
                "crate" => {
                    policy.crates.push(CrateDecl {
                        id: String::new(),
                        manifest: PathBuf::new(),
                        owner: String::new(),
                        requires: BTreeSet::new(),
                        max_file_lines: None,
                    });
                    crate_index = Some(policy.crates.len() - 1);
                    section = Some("crate".to_string());
                }
                "exception" => {
                    policy.exceptions.push(ExceptionDecl {
                        path: String::new(),
                        reason: String::new(),
                        review: String::new(),
                    });
                    crate_index = None;
                    section = Some("exception".to_string());
                }
                other => return Err(format!("第 {lineno} 行未知数组表 [[{other}]]")),
            }
            continue;
        }
        if let Some(name) = line.strip_prefix('[') {
            let name = name
                .strip_suffix(']')
                .ok_or(format!("第 {lineno} 行段缺少 ]"))?;
            let name = name.trim();
            if name == "crate" {
                return Err(format!(
                    "第 {lineno} 行单 [crate] 不受支持，请使用 [[crate]]"
                ));
            }
            section = Some(name.to_string());
            crate_index = None;
            continue;
        }
        let (key, raw_value) = line
            .split_once('=')
            .ok_or(format!("第 {lineno} 行缺少 ="))?;
        let key = key.trim();
        // 数组值（requires）不是标量，先处理，避免 parse_value 把空数组当整数。
        if section.as_deref() == Some("crate") && key == "requires" {
            let position = crate_index.ok_or("[[crate]] 内缺当前条目")?;
            policy.crates[position].requires = parse_string_array(raw_value)?.into_iter().collect();
            continue;
        }
        let value = parse_value(raw_value)?;
        match section.as_deref() {
            None => match key {
                "schema_version" => {
                    policy.schema_version =
                        u32::try_from(as_usize(value)?).map_err(|_| "schema_version 超 u32")?
                }
                other => return Err(format!("第 {lineno} 行未知顶层键 {other}")),
            },
            Some("global") => match key {
                "max_file_lines" => policy.max_file_lines = as_usize(value)?,
                "max_public_methods" => policy.max_public_methods = Some(as_usize(value)?),
                "managed_only" => policy.managed_only = as_bool(value)?,
                other => return Err(format!("第 {lineno} 行 [global] 未知键 {other}")),
            },
            Some("crate") => {
                let position = crate_index.ok_or("[[crate]] 内缺当前条目")?;
                let entry = &mut policy.crates[position];
                match key {
                    "id" => entry.id = as_str(value)?,
                    "manifest" => entry.manifest = PathBuf::from(as_str(value)?),
                    "owner" => entry.owner = as_str(value)?,
                    "max_file_lines" => entry.max_file_lines = Some(as_usize(value)?),
                    other => return Err(format!("第 {lineno} 行 [[crate]] 未知键 {other}")),
                }
            }
            Some("exception") => {
                let position = policy.exceptions.len() - 1;
                let entry = &mut policy.exceptions[position];
                match key {
                    "path" => entry.path = as_str(value)?,
                    "reason" => entry.reason = as_str(value)?,
                    "review" => entry.review = as_str(value)?,
                    other => return Err(format!("第 {lineno} 行 [[exception]] 未知键 {other}")),
                }
            }
            Some(other) => return Err(format!("第 {lineno} 行未知段 [{other}]")),
        }
    }
    for entry in &policy.crates {
        if entry.id.is_empty() {
            return Err("[[crate]] 缺 id".to_string());
        }
        if entry.manifest.as_os_str().is_empty() {
            return Err(format!("[[crate]] {} 缺 manifest", entry.id));
        }
    }
    Ok(policy)
}

/// 从 `Cargo.toml` 文本提取 `[dependencies]` 中的 `whcode-*` 直接依赖（集合）。
fn manifest_internal_deps(text: &str) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut in_dependencies = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            in_dependencies = line == "[dependencies]";
            continue;
        }
        if !in_dependencies || line.is_empty() {
            continue;
        }
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let name = name.split('.').next().unwrap_or(name);
        if name.starts_with("whcode-") {
            deps.insert(name.to_string());
        }
    }
    deps
}

/// 目录内受约束的源文件：`src/**/*.rs` 与根目录 `build.rs`。
fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let src = dir.join("src");
    if src.is_dir() {
        collect_rs(&src, out);
    }
    let build = dir.join("build.rs");
    if build.is_file() {
        out.push(build);
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// 统计文件内公开函数数（`pub fn` 与 `pub async fn`），用于模块级复杂度门禁。
fn count_public_functions(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("pub fn ") || trimmed.starts_with("pub async fn ")
        })
        .count()
}

/// 相对仓库根、正斜杠分隔的路径（用于输出与豁免匹配同形）。
fn relative(root: &Path, path: &Path) -> String {
    let text = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
    text.replace('\\', "/")
}

/// 深度优先搜索列出依赖环；环按"最小 id 开头"规范化后去重。
fn find_cycles(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut cycles: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    for start in graph.keys() {
        state.clear();
        stack.clear();
        visit(start, graph, &mut state, &mut stack, &mut cycles);
    }
    cycles.into_iter().collect()
}

fn visit(
    node: &str,
    graph: &BTreeMap<String, BTreeSet<String>>,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    cycles: &mut BTreeSet<Vec<String>>,
) {
    match state.get(node).copied().unwrap_or(0) {
        1 => {
            if let Some(position) = stack.iter().position(|name| name == node) {
                let mut cycle: Vec<String> = stack[position..].to_vec();
                if let Some(min) = cycle
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, name)| name.to_string())
                    .map(|(index, _)| index)
                {
                    cycle.rotate_left(min);
                }
                cycle.push(cycle[0].clone());
                cycles.insert(cycle);
            }
            return;
        }
        2 => return,
        _ => {}
    }
    state.insert(node.to_string(), 1);
    stack.push(node.to_string());
    if let Some(nexts) = graph.get(node) {
        for next in nexts {
            if graph.contains_key(next) {
                visit(next, graph, state, stack, cycles);
            }
        }
    }
    stack.pop();
    state.insert(node.to_string(), 2);
}

/// 门禁入口：`root` 为仓库根（含 `architecture.toml` 与 `crates/`）。
///
/// # Errors
///
/// 策略文件缺失或不可解析时返回错误。
pub fn gate_arch_check(root: &Path, verbose: bool) -> Result<i32, String> {
    let policy_path = root.join("architecture.toml");
    let policy_text = std::fs::read_to_string(&policy_path)
        .map_err(|err| format!("{}：{err}", policy_path.display()))?;
    let policy = parse_policy(&policy_text)?;

    let crates_dir = root.join("crates");
    if !crates_dir.is_dir() {
        return Err("缺少 crates 目录".to_string());
    }

    let mut violations: Vec<String> = Vec::new();

    // 1. 磁盘 crate 与声明双向对账。
    let on_disk: BTreeSet<String> = std::fs::read_dir(&crates_dir)
        .map_err(|err| format!("读取 {} 失败：{err}", crates_dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| path.join("Cargo.toml").is_file())
        .filter_map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
        })
        .collect();
    let declared: BTreeSet<String> = policy.crates.iter().map(|entry| entry.id.clone()).collect();
    for id in on_disk.difference(&declared) {
        if policy.managed_only {
            violations.push(format!(
                "FAIL: 未登记 crate {id}（architecture.toml 无 [[crate]]）"
            ));
        }
    }
    for id in declared.difference(&on_disk) {
        violations.push(format!("FAIL: 声明了不存在的 crate {id}"));
    }

    // 2. 依赖双向对账（声明 vs Cargo.toml 事实）。
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in &policy.crates {
        graph.insert(entry.id.clone(), entry.requires.clone());
    }
    for entry in &policy.crates {
        let manifest_abs = if entry.manifest.is_absolute() {
            entry.manifest.clone()
        } else {
            root.join(&entry.manifest)
        };
        if !manifest_abs.is_file() {
            violations.push(format!(
                "FAIL: {} 清单不存在：{}",
                entry.id,
                manifest_abs.display()
            ));
            continue;
        }
        let manifest_text = std::fs::read_to_string(&manifest_abs)
            .map_err(|err| format!("{}：{err}", manifest_abs.display()))?;
        let actual = manifest_internal_deps(&manifest_text);
        for dep in &entry.requires {
            if !actual.contains(dep) {
                violations.push(format!(
                    "FAIL: {} 声明依赖 {dep} 但 Cargo.toml 未声明",
                    entry.id
                ));
            }
        }
        for dep in &actual {
            if !entry.requires.contains(dep) {
                violations.push(format!(
                    "FAIL: {} 的 Cargo.toml 依赖 {dep} 但 architecture.toml 未声明",
                    entry.id
                ));
            }
        }
    }

    // 3. 依赖成环。
    for cycle in find_cycles(&graph) {
        violations.push(format!("FAIL: 依赖成环：{}", cycle.join(" → ")));
    }

    // 4. 文件行数上限（含豁免判定）。
    let mut file_violations: Vec<String> = Vec::new();
    let mut used_exceptions: BTreeSet<String> = BTreeSet::new();
    for entry in &policy.crates {
        if entry.id.is_empty() {
            continue;
        }
        let manifest_abs = if entry.manifest.is_absolute() {
            entry.manifest.clone()
        } else {
            root.join(&entry.manifest)
        };
        if !manifest_abs.is_file() {
            continue;
        }
        let limit = entry.max_file_lines.unwrap_or(policy.max_file_lines);
        let Some(crate_dir) = manifest_abs.parent() else {
            continue;
        };
        let mut files = Vec::new();
        source_files(crate_dir, &mut files);
        let file_count = files.len();
        let method_limit = policy.max_public_methods;
        let mut max_lines = 0_usize;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let lines = text.lines().count();
            max_lines = max_lines.max(lines);
            let rel = relative(root, &file);
            let mut over: Vec<String> = Vec::new();
            if lines > limit {
                over.push(format!("FAIL: {rel} {lines} 行超过上限 {limit}"));
            }
            if let Some(cap) = method_limit {
                let public_functions = count_public_functions(&text);
                if public_functions > cap {
                    over.push(format!(
                        "FAIL: {rel} 公开函数 {public_functions} 个超过上限 {cap}"
                    ));
                }
            }
            if over.is_empty() {
                continue;
            }
            let matched = policy
                .exceptions
                .iter()
                .find(|exception| {
                    rel == exception.path || rel.starts_with(&format!("{}/", exception.path))
                })
                .map(|exception| exception.path.clone());
            if let Some(path) = matched {
                used_exceptions.insert(path);
                continue;
            }
            file_violations.extend(over);
        }
        if verbose {
            println!(
                "INFO {} 源文件 {file_count} 个，最大 {max_lines} 行（行上限 {limit}）",
                entry.id
            );
        }
    }
    violations.extend(file_violations.iter().cloned());

    // 5. 豁免健全性与陈旧：只对“当前确有超限文件”的豁免认账。
    for exception in &policy.exceptions {
        if exception.reason.trim().is_empty() {
            violations.push(format!("FAIL: 豁免 {} 缺 reason", exception.path));
        }
        if exception.review.trim().is_empty() {
            violations.push(format!("FAIL: 豁免 {} 缺 review", exception.path));
        }
        if !used_exceptions.contains(&exception.path) {
            violations.push(format!(
                "FAIL: 豁免 {} 已陈旧（不再匹配任何超限文件），请删除或收窄",
                exception.path
            ));
        }
    }

    if violations.is_empty() {
        let methods = match policy.max_public_methods {
            Some(cap) => format!("、{cap} 公开函数上限"),
            None => String::new(),
        };
        println!(
            "arch-check: OK（{} crate、{} 行上限{methods}、{} 条豁免）",
            policy.crates.len(),
            policy.max_file_lines,
            policy.exceptions.len()
        );
        Ok(0)
    } else {
        for violation in &violations {
            println!("{violation}");
        }
        println!("提示：先改 architecture.toml 与事实一致；新增 crate 或依赖须同步本文件并提交。");
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("仓库根")
    }

    #[test]
    fn parses_minimal_policy() {
        let text = "schema_version = 1\n[global]\nmax_file_lines = 6000\nmanaged_only = true\n\
            [[crate]]\nid = \"a\"\nmanifest = \"crates/a/Cargo.toml\"\nowner = \"core\"\nrequires = [\"b\"]\n\
            [[crate]]\nid = \"b\"\nmanifest = \"crates/b/Cargo.toml\"\nowner = \"core\"\nrequires = []\n\
            [[exception]]\npath = \"x.rs\"\nreason = \"拆分中\"\nreview = \"复审触发\"\n";
        let policy = parse_policy(text).expect("解析");
        assert_eq!(policy.schema_version, 1);
        assert_eq!(policy.max_file_lines, 6000);
        assert!(policy.managed_only);
        assert_eq!(policy.crates.len(), 2);
        assert_eq!(policy.crates[0].requires, BTreeSet::from(["b".to_string()]));
        assert_eq!(policy.exceptions[0].reason, "拆分中");
    }

    #[test]
    fn rejects_unknown_keys() {
        let text = "[[crate]]\nid = \"a\"\nmanifest = \"m\"\nowner = \"o\"\nbogus = 1\n";
        assert!(parse_policy(text).is_err());
    }

    #[test]
    fn rejects_single_crate_table() {
        let text = "[crate]\nid = \"a\"\n";
        assert!(parse_policy(text).is_err());
    }

    #[test]
    fn counts_public_functions_only() {
        let text = "pub fn a() {}\npub async fn b() {}\nfn c() {}\npub(crate) fn d() {}\n";
        assert_eq!(count_public_functions(text), 2);
    }

    #[test]
    fn manifest_deps_ignores_dev_and_non_internal() {
        let text = "[dependencies]\nwhcode-domain = { workspace = true }\nserde = \"1\"\n\
            [dev-dependencies]\nwhcode-platform = { workspace = true }\n\
            [build-dependencies]\nwhcode-llm = \"1\"\n";
        let deps = manifest_internal_deps(text);
        assert_eq!(deps, BTreeSet::from(["whcode-domain".to_string()]));
    }

    #[test]
    fn finds_simple_cycle() {
        let graph = BTreeMap::from([
            ("a".to_string(), BTreeSet::from(["b".to_string()])),
            ("b".to_string(), BTreeSet::from(["a".to_string()])),
            ("c".to_string(), BTreeSet::new()),
        ]);
        let cycles = find_cycles(&graph);
        assert_eq!(cycles.len(), 1);
        assert!(cycles[0].first().is_some_and(|node| node == "a"));
    }

    #[test]
    fn acyclic_graph_has_no_cycle() {
        let graph = BTreeMap::from([
            ("a".to_string(), BTreeSet::from(["b".to_string()])),
            ("b".to_string(), BTreeSet::from(["c".to_string()])),
            ("c".to_string(), BTreeSet::new()),
        ]);
        assert!(find_cycles(&graph).is_empty());
    }

    #[test]
    fn three_node_cycle_is_deduplicated_across_starts() {
        let graph = BTreeMap::from([
            ("a".to_string(), BTreeSet::from(["b".to_string()])),
            ("b".to_string(), BTreeSet::from(["c".to_string()])),
            ("c".to_string(), BTreeSet::from(["a".to_string()])),
        ]);
        let cycles = find_cycles(&graph);
        assert_eq!(cycles.len(), 1, "同一环从不同起点只报一次");
        assert!(cycles[0].first().is_some_and(|node| node == "a"));
    }

    #[test]
    fn repository_policy_passes() {
        let code = gate_arch_check(&repo_root(), false).expect("门禁");
        assert_eq!(code, 0);
    }

    #[test]
    fn gate_flags_undeclared_and_missing_crate() {
        let dir = std::env::temp_dir().join(format!("whcode-arch-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates/alpha")).expect("建目录");
        std::fs::write(dir.join("crates/alpha/Cargo.toml"), "[dependencies]\n").expect("写清单");
        std::fs::write(
            dir.join("architecture.toml"),
            "schema_version = 1\n[global]\nmax_file_lines = 6000\nmanaged_only = true\n\n\
             [[crate]]\nid = \"beta\"\nmanifest = \"crates/beta/Cargo.toml\"\nowner = \"core\"\nrequires = []\n",
        )
        .expect("写策略");
        let code = gate_arch_check(&dir, false).expect("门禁");
        assert_eq!(code, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_flags_public_method_overflow_and_accepts_exception() {
        let dir = std::env::temp_dir().join(format!("whcode-arch-methods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates/alpha/src")).expect("建目录");
        std::fs::write(dir.join("crates/alpha/Cargo.toml"), "[dependencies]\n").expect("写清单");
        std::fs::write(
            dir.join("crates/alpha/src/lib.rs"),
            "pub fn a() {}\npub fn b() {}\npub fn c() {}\n",
        )
        .expect("写源码");
        let base = "schema_version = 1\n[global]\nmax_file_lines = 6000\nmax_public_methods = 2\n\
            managed_only = true\n\n\
            [[crate]]\nid = \"alpha\"\nmanifest = \"crates/alpha/Cargo.toml\"\nowner = \"core\"\nrequires = []\n";
        std::fs::write(dir.join("architecture.toml"), base).expect("写策略");
        let code = gate_arch_check(&dir, false).expect("门禁");
        assert_eq!(code, 1, "公开函数超限必须失败");

        let exempted = format!(
            "{base}\n[[exception]]\npath = \"crates/alpha/src/lib.rs\"\nreason = \"拆分中\"\nreview = \"复审触发\"\n"
        );
        std::fs::write(dir.join("architecture.toml"), exempted).expect("写豁免策略");
        let code = gate_arch_check(&dir, false).expect("门禁");
        assert_eq!(code, 0, "豁免命中后通过");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_flags_stale_exception() {
        let dir = std::env::temp_dir().join(format!("whcode-arch-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates/alpha/src")).expect("建目录");
        std::fs::write(dir.join("crates/alpha/Cargo.toml"), "[dependencies]\n").expect("写清单");
        std::fs::write(dir.join("crates/alpha/src/lib.rs"), "pub fn a() {}\n").expect("写源码");
        std::fs::write(
            dir.join("architecture.toml"),
            "schema_version = 1\n[global]\nmax_file_lines = 6000\nmax_public_methods = 2\n\
             managed_only = true\n\n\
             [[crate]]\nid = \"alpha\"\nmanifest = \"crates/alpha/Cargo.toml\"\nowner = \"core\"\nrequires = []\n\
             \n[[exception]]\npath = \"crates/alpha/src/lib.rs\"\nreason = \"拆分中\"\nreview = \"复审触发\"\n",
        )
        .expect("写策略");
        let code = gate_arch_check(&dir, false).expect("门禁");
        assert_eq!(code, 1, "未命中的豁免判陈旧");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
