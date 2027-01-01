//! # 内建工具六件套 ＋ `apply_patch`（FR-726、ADR-048 §2.2；REC-003 增量二）
//!
//! `read_file` / `write_file` / `edit_file` / `list_dir` / `glob` / `grep`——纯 `std::fs`
//! 实现（无 cfg、无新依赖），全部有界：读 ≤ [`MAX_READ_BYTES`]、遍历目录数与结果条目
//! 有上限、输出按 [`crate::MAX_TOOL_OUTPUT_BYTES`] 截断并显式标记（R-05 对策）。
//!
//! grep v1 为**字面子串**匹配（单正则需引新依赖，按 ADR-048 留待真实需求立项——
//! 覆盖阶梯：先字面，正则未立项前不实现）。
//!
//! 写工具产出**diff 摘要**（行数增减 + 最多 5 行样例变更），不回传全文（FR-726）。

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use serde_json::Value;
use whcode_domain::WhError;

use crate::paths::{ensure_within_workspace, resolve_in_workspace};
use crate::registry::{
    DEFAULT_TOOL_TIMEOUT_MS, ParamType, SideEffectScope, Tool, ToolDescriptor, ToolOutput,
    ToolParameter, bound_output, validate_arguments,
};

/// 单次读取上限（1 MiB；超限截断并标记，FR-726）。
pub const MAX_READ_BYTES: u64 = 1024 * 1024;
/// 目录遍历的条目与目录数上限（有界性，NFR-215）。
pub const MAX_WALK_ENTRIES: usize = 500;
/// 目录遍历的目录数上限（与条目数合计有界，NFR-215）。
pub const MAX_WALK_DIRS: usize = 200;
/// glob/grep 结果条目上限。
pub const MAX_MATCH_ENTRIES: usize = 200;
/// 扫描类工具（glob/grep）的默认执行预算（30 s；协作式，见 `Tool::execute_with_deadline`）。
pub const SCAN_TIMEOUT_MS: u64 = DEFAULT_TOOL_TIMEOUT_MS;
/// 截止时间检查的条目间隔（每 N 个目录条目查一次时钟，避免每项 syscall 抖动）。
const DEADLINE_CHECK_STRIDE: usize = 64;

/// diff 摘要样例行数上限。
const DIFF_SAMPLE_LINES: usize = 5;
/// 行级 diff 计算的行数上限（超出则退化为字节级摘要，防止 O(n²) 无界）。
const DIFF_MAX_LINES: usize = 2000;

/// 扫描类工具的协作式截止时间（每 [`DEADLINE_CHECK_STRIDE`] 个条目查一次时钟）。
struct ScanDeadline {
    at: Option<Instant>,
    ticks: usize,
}

impl ScanDeadline {
    fn new(at: Option<Instant>) -> Self {
        Self { at, ticks: 0 }
    }

    fn check(&mut self) -> Result<(), WhError> {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(DEADLINE_CHECK_STRIDE)
            && self.at.is_some_and(|at| Instant::now() >= at)
        {
            return Err(WhError::new(
                whcode_domain::ErrorCode::ToolTimeout,
                "工具执行超时：已停止扫描，本次结果作废（不得重试同一调用）",
            ));
        }
        Ok(())
    }
}

fn invalid(message: String) -> WhError {
    WhError::invalid_state(message)
}

/// 读取原始字节（有界）：返回（字节，是否因超过 [`MAX_READ_BYTES`] 截断）。
///
/// 不追加任何标记、不做编码转换：编辑路径必须据此判断“能否安全整体改写”。
fn read_bytes_bounded(path: &Path) -> Result<(Vec<u8>, bool), WhError> {
    let metadata = fs::metadata(path).map_err(|err| invalid(format!("读取元数据失败：{err}")))?;
    let truncated = metadata.len() > MAX_READ_BYTES;
    let file = fs::File::open(path).map_err(|err| invalid(format!("打开文件失败：{err}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_READ_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| invalid(format!("读取失败：{err}")))?;
    Ok((bytes, truncated))
}

/// 读取展示用文本（有界）：超限时追加截断标记；非法 UTF-8 以替换符展示。
///
/// **只能用于展示与检索**；任何回写路径必须走 [`read_bytes_bounded`]。
fn read_text_bounded(path: &Path) -> Result<(String, bool), WhError> {
    let (bytes, truncated) = read_bytes_bounded(path)?;
    let mut content = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        content.push_str("\n[truncated: 文件超过 1 MiB 读取上限]");
    }
    Ok((content, truncated))
}

fn string_argument<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, WhError> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("参数 {name} 必须为字符串")))
}

fn optional_integer(arguments: &Value, name: &str) -> Result<Option<usize>, WhError> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| invalid(format!("参数 {name} 必须为非负整数"))),
    }
}

/// 相对路径统一以 `/` 分隔（Windows `to_string_lossy` 会产生 `\`，模式匹配统一口径）。
fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 行级 diff 摘要（旧/新行数 + 最多 5 行样例变更；超行数上限退化为字节级摘要）。
fn diff_summary(old_text: &str, new_text: &str) -> String {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    if old_lines.len() > DIFF_MAX_LINES || new_lines.len() > DIFF_MAX_LINES {
        return format!(
            "（文件过大，行级摘要省略：{} → {} 字节）",
            old_text.len(),
            new_text.len()
        );
    }
    let removed = old_lines
        .iter()
        .filter(|line| !new_lines.contains(line))
        .count();
    let added = new_lines
        .iter()
        .filter(|line| !old_lines.contains(line))
        .count();
    let mut samples: Vec<String> = Vec::new();
    for line in new_lines.iter().filter(|line| !old_lines.contains(line)) {
        if samples.len() == DIFF_SAMPLE_LINES {
            break;
        }
        samples.push(format!("+{line}"));
    }
    for line in old_lines.iter().filter(|line| !new_lines.contains(line)) {
        if samples.len() == DIFF_SAMPLE_LINES {
            break;
        }
        samples.push(format!("-{line}"));
    }
    format!("+{added}/-{removed} 行\n{}", samples.join("\n"))
}

// ---------- read_file ----------

/// 读取工作区内文本文件（≤1 MiB，超限截断标记；FR-726）。
#[derive(Debug)]
pub struct ReadFile;

impl Tool for ReadFile {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "read_file",
            description: "读取工作区内文本文件内容（≤1 MiB，超限截断标记）",
            parameters: vec![ToolParameter {
                name: "path",
                kind: ParamType::String,
                required: true,
                description: "工作区内相对路径",
            }],
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let raw = string_argument(arguments, "path")?;
        let path = resolve_in_workspace(workspace, raw)?;
        ensure_within_workspace(workspace, &path)?;
        let (content, _) = read_text_bounded(&path)?;
        Ok(bound_output(content))
    }
}

// ---------- write_file ----------

/// 写文件工具稳定名（T289／FR-776：前像抓取按名分派）。
pub const WRITE_FILE_TOOL: &str = "write_file";

/// 编辑文件工具稳定名（T289／FR-776）。
pub const EDIT_FILE_TOOL: &str = "edit_file";

/// 写工作区内文件（创建或覆盖；输出 diff 摘要，不回传全文；FR-726）。
#[derive(Debug)]
pub struct WriteFile;

impl Tool for WriteFile {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "write_file",
            description: "创建或覆盖工作区内文本文件；结果为 diff 摘要而非全文",
            parameters: vec![
                ToolParameter {
                    name: "path",
                    kind: ParamType::String,
                    required: true,
                    description: "工作区内相对路径",
                },
                ToolParameter {
                    name: "content",
                    kind: ParamType::String,
                    required: true,
                    description: "完整文件内容",
                },
            ],
            side_effect_scope: SideEffectScope::WorkspaceWrite,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let raw = string_argument(arguments, "path")?;
        let content = string_argument(arguments, "content")?;
        let path = resolve_in_workspace(workspace, raw)?;
        ensure_within_workspace(workspace, &path)?;
        let existed = path.exists();
        let old_text = if existed {
            read_text_bounded(&path)?.0
        } else {
            String::new()
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| invalid(format!("创建目录失败：{err}")))?;
        }
        fs::write(&path, content).map_err(|err| invalid(format!("写入失败：{err}")))?;
        let action = if existed { "updated" } else { "created" };
        Ok(bound_output(format!(
            "{action} {raw}（{} 字节）\n{}",
            content.len(),
            diff_summary(&old_text, content)
        )))
    }
}

// ---------- edit_file ----------

/// 精确串替换（唯一性校验：出现次数不等于预期即拒绝；FR-726）。
#[derive(Debug)]
pub struct EditFile;

impl Tool for EditFile {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "edit_file",
            description: "按精确子串替换编辑文件；出现次数与预期不符即拒绝（不做模糊匹配）",
            parameters: vec![
                ToolParameter {
                    name: "path",
                    kind: ParamType::String,
                    required: true,
                    description: "工作区内相对路径",
                },
                ToolParameter {
                    name: "old_string",
                    kind: ParamType::String,
                    required: true,
                    description: "待替换的精确原文",
                },
                ToolParameter {
                    name: "new_string",
                    kind: ParamType::String,
                    required: true,
                    description: "替换后的文本",
                },
                ToolParameter {
                    name: "expected_count",
                    kind: ParamType::Integer,
                    required: false,
                    description: "预期出现次数（默认 1）",
                },
            ],
            side_effect_scope: SideEffectScope::WorkspaceWrite,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let raw = string_argument(arguments, "path")?;
        let old_string = string_argument(arguments, "old_string")?;
        let new_string = string_argument(arguments, "new_string")?;
        let expected = optional_integer(arguments, "expected_count")?.unwrap_or(1);
        if expected == 0 {
            return Err(invalid("expected_count 须为正整数".to_string()));
        }
        let path = resolve_in_workspace(workspace, raw)?;
        ensure_within_workspace(workspace, &path)?;
        // 编辑必须整体读入原始字节：截断文本回写会永久丢失 1 MiB 之后的内容，
        // 有损解码回写会改写非 UTF-8 文件的字节（2026-12-20 安全审计）。
        let (bytes, truncated) = read_bytes_bounded(&path)?;
        if truncated {
            return Err(invalid(format!(
                "文件超过 1 MiB 读取上限（{} 字节）：拒绝整体改写，请缩小文件或分段处理",
                bytes.len()
            )));
        }
        let old_text = String::from_utf8(bytes).map_err(|_| {
            invalid("文件不是合法 UTF-8：edit_file 仅支持 UTF-8 文本，拒绝有损改写".to_string())
        })?;
        let occurrences = old_text.matches(old_string).count();
        if occurrences != expected {
            return Err(invalid(format!(
                "old_string 出现 {occurrences} 次，预期 {expected}（唯一性校验失败，拒绝模糊替换）"
            )));
        }
        let new_text = old_text.replacen(old_string, new_string, expected);
        fs::write(&path, &new_text).map_err(|err| invalid(format!("写入失败：{err}")))?;
        Ok(bound_output(format!(
            "edited {raw}（替换 {expected} 处）\n{}",
            diff_summary(&old_text, &new_text)
        )))
    }
}

// ---------- list_dir ----------

/// 列出工作区内目录条目（有界 500，按名排序；FR-726）。
#[derive(Debug)]
pub struct ListDir;

impl Tool for ListDir {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "list_dir",
            description: "列出工作区内目录条目（名称 + file/dir，上限 500）",
            parameters: vec![ToolParameter {
                name: "path",
                kind: ParamType::String,
                required: false,
                description: "工作区内相对目录（默认根）",
            }],
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: None,
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let raw = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let path = resolve_in_workspace(workspace, raw)?;
        ensure_within_workspace(workspace, &path)?;
        let mut names: Vec<String> = Vec::new();
        for entry in fs::read_dir(&path).map_err(|err| invalid(format!("读目录失败：{err}")))?
        {
            if names.len() >= MAX_WALK_ENTRIES {
                break;
            }
            let entry = entry.map_err(|err| invalid(format!("遍历失败：{err}")))?;
            // 直接使用 DirEntry 的类型与文件名：不跟随链接，也不做 `display()` 的
            // 有损往返（非 UTF-8 名会被折成替换符再重建）。真实防护由
            // `resolve_in_workspace` + `ensure_within_workspace` 承担。
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let kind = if file_type.is_dir() { "dir" } else { "file" };
            names.push(format!("{}\t{}", entry.file_name().to_string_lossy(), kind));
        }
        names.sort();
        let truncated = names.len() >= MAX_WALK_ENTRIES;
        let mut content = names.join("\n");
        if truncated {
            content.push_str("\n[truncated: 条目数达到上限]");
        }
        Ok(bound_output(content))
    }
}

// ---------- glob ----------

/// 有限 glob（`*`/`?`/`**`），有界遍历与结果上限；不引依赖（FR-726）。
#[derive(Debug)]
pub struct Glob;

impl Tool for Glob {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "glob",
            description: "按 glob 模式（* ? **）列出工作区内文件（相对路径，上限 200）",
            parameters: vec![ToolParameter {
                name: "pattern",
                kind: ParamType::String,
                required: true,
                description: "相对工作区根的模式，如 src/**/*.rs",
            }],
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: Some(SCAN_TIMEOUT_MS),
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, None)
    }

    fn execute_with_deadline(
        &self,
        workspace: &Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, deadline)
    }
}

impl Glob {
    fn run(
        &self,
        workspace: &Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let pattern = string_argument(arguments, "pattern")?;
        // 按路径分量判定（`foo..bar` 是合法文件名，`../x` 才是越界）。
        if pattern.split('/').any(|segment| segment == "..") {
            return Err(invalid("glob 模式不得包含 ..（工作区绑定）".to_string()));
        }
        let mut matches: Vec<String> = Vec::new();
        let state = ParallelWalk::new();
        run_walk(workspace, pattern, &mut matches, &state, deadline)?;
        matches.sort();
        let truncated = matches.len() >= MAX_MATCH_ENTRIES;
        let mut content = matches.join("\n");
        if truncated {
            content.push_str("\n[truncated: 结果数达到上限]");
        }
        content.push_str(&state.signal_suffix());
        Ok(bound_output(content))
    }
}

/// 有界遍历的共享状态：目录预算、截止时间与“为何不完整”的信号。
struct WalkState {
    visited_dirs: usize,
    scan: ScanDeadline,
    dir_limit_hit: bool,
    skipped: usize,
}

impl WalkState {
    fn new(deadline: Option<Instant>) -> Self {
        Self {
            visited_dirs: 0,
            scan: ScanDeadline::new(deadline),
            dir_limit_hit: false,
            skipped: 0,
        }
    }

    /// 目录预算耗尽与跳过条目都必须显式标记：否则与“确实没有匹配”同形。
    fn signal_suffix(&self) -> String {
        let mut suffix = String::new();
        if self.dir_limit_hit {
            suffix.push_str("\n[truncated: 目录数达到上限，结果可能不完整]");
        }
        if self.skipped > 0 {
            suffix.push_str(&format!("\n[已跳过 {} 个不可读条目]", self.skipped));
        }
        suffix
    }
}

/// 有界递归遍历（单线程回退路径；z.M.064 并行实现未达标时保留）。目录数
/// [`MAX_WALK_DIRS`]、结果数 [`MAX_MATCH_ENTRIES`] 双上限。
#[allow(
    dead_code,
    reason = "z.M.064 并行实现未达标时的单线程回退路径，保留至测量结论落定"
)]
fn walk(
    root: &Path,
    dir: &Path,
    pattern: &str,
    matches: &mut Vec<String>,
    state: &mut WalkState,
) -> Result<(), WhError> {
    if matches.len() >= MAX_MATCH_ENTRIES {
        return Ok(());
    }
    if state.visited_dirs >= MAX_WALK_DIRS {
        state.dir_limit_hit = true;
        return Ok(());
    }
    state.visited_dirs += 1;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => {
            // 不可读目录跳过，但计入跳过数（空结果与“没读到”必须可区分）。
            state.skipped += 1;
            return Ok(());
        }
    };
    for entry in entries {
        if matches.len() >= MAX_MATCH_ENTRIES {
            return Ok(());
        }
        state.scan.check()?;
        let Ok(entry) = entry else {
            state.skipped += 1;
            continue;
        };
        // 直接使用 DirEntry 的 PathBuf 与类型：不做 `display()` 的有损往返。
        let path = entry.path();
        // 不跟随符号链接（安全审计 2026-12-20）：链接目录可越出工作区。
        let Ok(file_type) = entry.file_type() else {
            state.skipped += 1;
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk(root, &path, pattern, matches, state)?;
        } else {
            let relative = relative_display(root, &path);
            if glob_match(pattern, &relative) {
                matches.push(relative);
            }
        }
    }
    Ok(())
}

/// 并行遍历的共享状态（z.M.064）：目录预算与跳过计数跨 worker 原子共享；
/// 每个 worker 持有独立 `ScanDeadline`（截止时刻相同、刻度独立）。
struct ParallelWalk {
    dirs: AtomicUsize,
    dir_limit_hit: AtomicBool,
    skipped: AtomicUsize,
}

impl ParallelWalk {
    fn new() -> Self {
        Self {
            dirs: AtomicUsize::new(0),
            dir_limit_hit: AtomicBool::new(false),
            skipped: AtomicUsize::new(0),
        }
    }

    /// 原子占用一个目录预算；耗尽时置截断标志（与单线程路径同信号）。
    fn take_dir(&self) -> bool {
        let taken = self.dirs.fetch_add(1, Ordering::Relaxed);
        if taken >= MAX_WALK_DIRS {
            self.dir_limit_hit.store(true, Ordering::Relaxed);
            return false;
        }
        true
    }

    fn skip_one(&self) {
        self.skipped.fetch_add(1, Ordering::Relaxed);
    }

    fn signal_suffix(&self) -> String {
        let mut suffix = String::new();
        if self.dir_limit_hit.load(Ordering::Relaxed) {
            suffix.push_str("\n[truncated: 目录数达到上限，结果可能不完整]");
        }
        let skipped = self.skipped.load(Ordering::Relaxed);
        if skipped > 0 {
            suffix.push_str(&format!("\n[已跳过 {skipped} 个不可读条目]"));
        }
        suffix
    }
}

/// 并行递归遍历：共享原子预算，worker 局部结果与截止刻度。
fn walk_shared(
    root: &Path,
    dir: &Path,
    pattern: &str,
    matches: &mut Vec<String>,
    state: &ParallelWalk,
    scan: &mut ScanDeadline,
) -> Result<(), WhError> {
    if matches.len() >= MAX_MATCH_ENTRIES {
        return Ok(());
    }
    if !state.take_dir() {
        return Ok(());
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => {
            state.skip_one();
            return Ok(());
        }
    };
    for entry in entries {
        if matches.len() >= MAX_MATCH_ENTRIES {
            return Ok(());
        }
        scan.check()?;
        let Ok(entry) = entry else {
            state.skip_one();
            continue;
        };
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            state.skip_one();
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk_shared(root, &path, pattern, matches, state, scan)?;
        } else {
            let relative = relative_display(root, &path);
            if glob_match(pattern, &relative) {
                matches.push(relative);
            }
        }
    }
    Ok(())
}

/// 顶层调度（z.M.064）：顶层目录按有界 worker（`min(核数, 8)`）轮转分片并行；
/// 顶层文件在主线程匹配；顶层目录少于 4 或 worker 不足 2 时走单线程递归。
fn run_walk(
    workspace: &Path,
    pattern: &str,
    matches: &mut Vec<String>,
    state: &ParallelWalk,
    deadline: Option<Instant>,
) -> Result<(), WhError> {
    let mut scan = ScanDeadline::new(deadline);
    let mut top_dirs: Vec<std::path::PathBuf> = Vec::new();
    let mut top_files: Vec<std::path::PathBuf> = Vec::new();
    match fs::read_dir(workspace) {
        Ok(entries) => {
            for entry in entries {
                let Ok(entry) = entry else {
                    state.skip_one();
                    continue;
                };
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    state.skip_one();
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_dir() {
                    top_dirs.push(path);
                } else {
                    top_files.push(path);
                }
            }
        }
        Err(_) => {
            state.skip_one();
            return Ok(());
        }
    }
    for path in &top_files {
        if matches.len() >= MAX_MATCH_ENTRIES {
            return Ok(());
        }
        scan.check()?;
        let relative = relative_display(workspace, path);
        if glob_match(pattern, &relative) {
            matches.push(relative);
        }
    }
    let workers = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1)
        .min(8);
    if top_dirs.len() < 4 || workers < 2 {
        for dir in &top_dirs {
            walk_shared(workspace, dir, pattern, matches, state, &mut scan)?;
        }
        return Ok(());
    }
    let mut buckets: Vec<Vec<String>> = (0..workers).map(|_| Vec::new()).collect();
    let dirs_slice: &[std::path::PathBuf] = &top_dirs;
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for (index, bucket) in buckets.iter_mut().enumerate() {
            handles.push(scope.spawn(move || -> Result<(), WhError> {
                let mut scan = ScanDeadline::new(deadline);
                for (offset, dir) in dirs_slice.iter().enumerate() {
                    if offset % workers != index {
                        continue;
                    }
                    walk_shared(workspace, dir, pattern, bucket, state, &mut scan)?;
                }
                Ok(())
            }));
        }
        for handle in handles {
            handle.join().map_err(|_| {
                WhError::new(
                    whcode_domain::ErrorCode::RuntimeUnavailable,
                    "工作区索引 worker 异常终止".to_string(),
                )
            })??;
        }
        Ok::<(), WhError>(())
    })?;
    for bucket in buckets {
        for item in bucket {
            if matches.len() >= MAX_MATCH_ENTRIES {
                return Ok(());
            }
            matches.push(item);
        }
    }
    Ok(())
}

/// 极简 glob：`**/` 跨任意层目录，段内 `*`/`?`；其余按 `/` 分段字面比对。
fn glob_match(pattern: &str, candidate: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix("**/") {
        let mut rest = candidate;
        loop {
            if glob_match(suffix, rest) {
                return true;
            }
            match rest.split_once('/') {
                Some((_, tail)) => rest = tail,
                None => return false,
            }
        }
    }
    let pattern_segments: Vec<&str> = pattern.split('/').collect();
    let candidate_segments: Vec<&str> = candidate.split('/').collect();
    pattern_segments.len() == candidate_segments.len()
        && pattern_segments
            .iter()
            .zip(candidate_segments.iter())
            .all(|(p, t)| segment_match(p, t))
}

/// 单段通配匹配（`*` 任意、`?` 单字符；跨 `/` 不匹配）。
///
/// 用“贪心 + 单回退点”的双指针算法：`*a*a*a*` 一类模式不会指数回溯
/// （2026-12-20 安全审计），最坏 O(pattern × text)。
fn segment_match(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') && !pattern.contains('?') {
        return pattern == text;
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_text = 0usize;
    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == '?' || pattern[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == '*' {
            star = Some(pi);
            star_text = ti;
            pi += 1;
        } else if let Some(star_pattern) = star {
            pi = star_pattern + 1;
            star_text += 1;
            ti = star_text;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == '*' {
        pi += 1;
    }
    pi == pattern.len()
}

// ---------- grep ----------

/// 逐行字面子串搜索（结果有界；正则匹配待真实需求立项，见模块注释；FR-726）。
#[derive(Debug)]
pub struct Grep;

impl Tool for Grep {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "grep",
            description: "工作区内逐行字面子串搜索（path:line:text，上限 200 行；正则待立项）",
            parameters: vec![
                ToolParameter {
                    name: "pattern",
                    kind: ParamType::String,
                    required: true,
                    description: "字面搜索串",
                },
                ToolParameter {
                    name: "glob",
                    kind: ParamType::String,
                    required: false,
                    description: "可选：文件名过滤模式（如 *.rs）",
                },
            ],
            side_effect_scope: SideEffectScope::ReadOnly,
            timeout_ms: Some(SCAN_TIMEOUT_MS),
            output_schema: None,
        }
    }

    fn execute(&self, workspace: &Path, arguments: &Value) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, None)
    }

    fn execute_with_deadline(
        &self,
        workspace: &Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        self.run(workspace, arguments, deadline)
    }
}

impl Grep {
    fn run(
        &self,
        workspace: &Path,
        arguments: &Value,
        deadline: Option<Instant>,
    ) -> Result<ToolOutput, WhError> {
        let descriptor = Tool::descriptor(self);
        validate_arguments(&descriptor, arguments)?;
        let needle = string_argument(arguments, "pattern")?;
        let filter = arguments.get("glob").and_then(Value::as_str);
        let mut lines: Vec<String> = Vec::new();
        let mut state = WalkState::new(deadline);
        grep_walk(workspace, workspace, needle, filter, &mut lines, &mut state)?;
        let truncated = lines.len() >= MAX_MATCH_ENTRIES;
        let mut content = lines.join("\n");
        if truncated {
            content.push_str("\n[truncated: 结果数达到上限]");
        }
        content.push_str(&state.signal_suffix());
        Ok(bound_output(content))
    }
}

fn grep_walk(
    root: &Path,
    dir: &Path,
    needle: &str,
    filter: Option<&str>,
    lines: &mut Vec<String>,
    state: &mut WalkState,
) -> Result<(), WhError> {
    if lines.len() >= MAX_MATCH_ENTRIES {
        return Ok(());
    }
    if state.visited_dirs >= MAX_WALK_DIRS {
        state.dir_limit_hit = true;
        return Ok(());
    }
    state.visited_dirs += 1;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => {
            state.skipped += 1;
            return Ok(());
        }
    };
    for entry in entries {
        if lines.len() >= MAX_MATCH_ENTRIES {
            return Ok(());
        }
        state.scan.check()?;
        let Ok(entry) = entry else {
            state.skipped += 1;
            continue;
        };
        // 直接使用 DirEntry 的 PathBuf 与类型：不做 `display()` 的有损往返。
        let path = entry.path();
        // 不跟随符号链接（安全审计 2026-12-20）：`notes.txt -> ~/.ssh/id_rsa`
        // 之类的链接会把工作区外内容送进模型上下文。
        let Ok(file_type) = entry.file_type() else {
            state.skipped += 1;
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            grep_walk(root, &path, needle, filter, lines, state)?;
            continue;
        }
        if let Some(pattern) = filter
            && !segment_match(pattern, &entry.file_name().to_string_lossy())
        {
            continue;
        }
        grep_file(root, &path, needle, lines, state);
    }
    Ok(())
}

fn grep_file(
    root: &Path,
    path: &Path,
    needle: &str,
    lines: &mut Vec<String>,
    state: &mut WalkState,
) {
    // 纵深防御：遍历已跳过链接，读取前再做一次符号链接逃逸检查（FR-729）。
    if ensure_within_workspace(root, path).is_err() {
        state.skipped += 1;
        return;
    }
    let Ok((content, _)) = read_text_bounded(path) else {
        state.skipped += 1;
        return;
    };
    let relative = relative_display(root, path);
    for (index, line) in content.lines().enumerate() {
        if lines.len() >= MAX_MATCH_ENTRIES {
            return;
        }
        if line.contains(needle) {
            lines.push(format!("{relative}:{}:{}", index + 1, line.trim_end()));
        }
    }
}

/// 默认注册表：内建工具全部注册（六件套 ＋ `apply_patch`；FR-725、REC-003 增量二；
/// 供 whcode-app 装配）。
///
/// # Errors
///
/// 注册冲突（不应发生：稳定名互异）返回错误。
pub fn default_registry() -> Result<crate::registry::ToolRegistry, WhError> {
    let mut registry = crate::registry::ToolRegistry::new();
    registry.register(std::sync::Arc::new(ReadFile))?;
    registry.register(std::sync::Arc::new(WriteFile))?;
    registry.register(std::sync::Arc::new(EditFile))?;
    registry.register(std::sync::Arc::new(crate::patch::ApplyPatch))?;
    registry.register(std::sync::Arc::new(ListDir))?;
    registry.register(std::sync::Arc::new(Glob))?;
    registry.register(std::sync::Arc::new(Grep))?;
    registry.register(std::sync::Arc::new(crate::todo::TodoWrite))?;
    registry.register(std::sync::Arc::new(crate::present::PresentDeliverables))?;
    registry.register(std::sync::Arc::new(crate::plan::PlanMode))?;
    Ok(registry)
}

/// 默认注册表 ＋ shell 工具（T290／FR-777／ADR-070）。
///
/// 仅由装配根在**三条件同时满足**时调用（缺一不注册，FR-704 口径）：`.whcode/shell.json`
/// 显式 opt-in、bash 可用探测通过、当前装配存在审批闸门。默认注册表恒为十件
/// （FR-704：未启用运行时不注册可执行工具）。
///
/// # Errors
///
/// 注册冲突（不应发生：稳定名互异）返回错误。
pub fn registry_with_shell(
    governance: std::sync::Arc<crate::shell::ShellGovernance>,
) -> Result<crate::registry::ToolRegistry, WhError> {
    registry_with_shell_and_lsp(Some(governance), None)
}

/// 默认注册表 ＋ 可选 shell 治理束 ＋ 可选 LSP 执行器（P5.3b／FR-783／ADR-078）。
///
/// 两个参数都是 `None` 时等价于 [`default_registry`]（十件）。shell 的注册条件由调用方
/// （装配根＋turn 的三条件）判定；LSP 只要配置了服务器即可注册——四个工具都是只读，
/// 命令与参数来自用户配置文件，模型不能指定（与 shell 的审批口径不同）。
///
/// # Errors
///
/// 注册冲突（不应发生：稳定名互异）返回错误。
pub fn registry_with_shell_and_lsp(
    shell: Option<std::sync::Arc<crate::shell::ShellGovernance>>,
    lsp: Option<std::sync::Arc<dyn crate::lsp::LspQueryExecutor>>,
) -> Result<crate::registry::ToolRegistry, WhError> {
    registry_with_optional_tools(shell, lsp, None)
}

/// 默认注册表 ＋ 可选 shell ＋ 可选 LSP ＋ 可选技能读取口（P1.9／FR-791／ADR-053 修订）。
///
/// 三个参数全为 `None` 时等价于 [`default_registry`]（十件）。技能工具只在绑定工作区时
/// 注册（读取范围受目录扫描白名单约束，见 [`crate::skill`]）；其注册不改变默认注册表，
/// 因此 `docs/guides/tool-catalogue.md`（受校验产物）仍只描述十件静态工具。
///
/// # Errors
///
/// 注册冲突（不应发生：稳定名互异）返回错误。
pub fn registry_with_optional_tools(
    shell: Option<std::sync::Arc<crate::shell::ShellGovernance>>,
    lsp: Option<std::sync::Arc<dyn crate::lsp::LspQueryExecutor>>,
    skill: Option<std::sync::Arc<dyn crate::skill::SkillCatalog>>,
) -> Result<crate::registry::ToolRegistry, WhError> {
    registry_with_turn_tools(shell, lsp, skill, false)
}

/// 默认注册表 ＋ 可选 shell／LSP／技能 ＋ 子代理派发开关（T448／ADR-111 §2.3）。
///
/// `subagents = true` 仅由会消费 `TurnOutcome::subagent_spawns` 的装配（serve 循环）传入；
/// 其余前端传 `false`，模型看不到 `spawn_subagent`（避免无人派发的悬空卡片）。
///
/// # Errors
///
/// 注册冲突（不应发生：稳定名互异）返回错误。
pub fn registry_with_turn_tools(
    shell: Option<std::sync::Arc<crate::shell::ShellGovernance>>,
    lsp: Option<std::sync::Arc<dyn crate::lsp::LspQueryExecutor>>,
    skill: Option<std::sync::Arc<dyn crate::skill::SkillCatalog>>,
    subagents: bool,
) -> Result<crate::registry::ToolRegistry, WhError> {
    let mut registry = default_registry()?;
    if let Some(governance) = shell {
        // 后台能力可用时才注册 task_output／task_stop（FR-814／T443）：执行器不支持时
        // 注册只会给模型悬空工具（调用必失败），故按能力暴露。
        let supports_background = governance.executor.supports_background();
        registry.register(std::sync::Arc::new(crate::shell::Shell::new(
            std::sync::Arc::clone(&governance),
        )))?;
        if supports_background {
            registry.register(std::sync::Arc::new(crate::shell::TaskOutput::new(
                std::sync::Arc::clone(&governance),
            )))?;
            registry.register(std::sync::Arc::new(crate::shell::TaskStop::new(governance)))?;
        }
        // ADR-122：验证需治理化 shell（白名单＋有界执行），故随 shell 一并注册；无 shell
        // 治理时验证不可用，模型亦不应看到 verify_goal（不在清单）。
        registry.register(std::sync::Arc::new(crate::verify::VerifyGoal))?;
    }
    if let Some(executor) = lsp {
        for kind in [
            crate::lsp::LspQueryKind::Definition,
            crate::lsp::LspQueryKind::References,
            crate::lsp::LspQueryKind::Hover,
            crate::lsp::LspQueryKind::Diagnostics,
        ] {
            registry.register(std::sync::Arc::new(crate::lsp::LspTool::new(
                kind,
                std::sync::Arc::clone(&executor),
            )))?;
        }
    }
    if let Some(catalog) = skill {
        registry.register(std::sync::Arc::new(crate::skill::SkillTool::new(catalog)))?;
    }
    if subagents {
        // ADR-111 §2.3：只有 serve 循环会在 turn 边界派发 subagent_spawns；其余装配不暴露。
        registry.register(std::sync::Arc::new(crate::subagent::SpawnSubagent))?;
    }
    Ok(registry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_TOOL_OUTPUT_BYTES;
    use whcode_domain::ErrorCode;

    fn workspace() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let _seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-tools-test").expect("创建临时目录");
        // Code Scanning 收口：路径字符串不含 ".." 才使用（防临时目录遍历注入）。
        let dir_checked = dir.display().to_string();
        if dir_checked.contains("..") {
            panic!("临时目录路径不得包含 ..");
        }
        fs::create_dir_all(dir.join("src")).expect("建夹具目录");
        fs::write(dir.join("src/lib.rs"), "fn main() {}\nfn helper() {}\n").expect("写夹具");
        fs::write(dir.join("README.md"), "# WHCode tools test\n").expect("写夹具");
        dir
    }

    /// z.M.064：顶层目录 ≥4 时走并行分片；结果集合与字节序排序必须与串行一致。
    #[test]
    fn glob_parallel_path_matches_sorted_results() {
        let dir = workspace();
        for name in ["a", "b", "c", "d", "e"] {
            let sub = dir.join(name);
            fs::create_dir_all(&sub).expect("建子目录");
            fs::write(sub.join(format!("{name}.rs")), "fn x() {}\n").expect("写文件");
        }
        let out = Glob
            .run(&dir, &serde_json::json!({ "pattern": "**/*.rs" }), None)
            .expect("glob 并行路径");
        let lines: Vec<&str> = out.content.lines().collect();
        assert_eq!(
            lines,
            vec![
                "a/a.rs",
                "b/b.rs",
                "c/c.rs",
                "d/d.rs",
                "e/e.rs",
                "src/lib.rs"
            ],
            "并行分片结果必须与串行一致且有序"
        );
        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// z.M.064／ADR-106：同一夹具上串行路径与顶层分片并行的前后测量（本地复现证据）。
    ///
    /// 只作本地前后对照：预热后 3 轮交替先后取中位，抵消热缓存系统偏差；单机样本不作
    /// Windows perf 分位数结论。断言只拦灾难性回归（4 倍＋250 ms），并逐项断言两路结果
    /// 集合与排序一致。
    #[test]
    fn glob_parallel_path_measures_against_serial_on_same_fixture() {
        use std::time::{Duration, Instant};
        let dir = workspace();
        // 48 顶层目录 × 100 文件（每目录 1 个 hit.rs + 99 个 txt）：**/*.rs 命中 48 项
        // （另加 workspace 自带的 src/lib.rs），远低于 MAX_MATCH_ENTRIES（200），
        // 避免提前截断掩盖遍历成本；目录数 50 < MAX_WALK_DIRS（200）。
        for group in 0..48 {
            let group_dir = dir.join(format!("g{group:02}"));
            fs::create_dir_all(&group_dir).expect("建夹具目录");
            fs::write(group_dir.join("hit.rs"), "fn x() {}\n").expect("写命中文件");
            for file in 0..99 {
                fs::write(group_dir.join(format!("f{file:02}.txt")), "x").expect("写遍历文件");
            }
        }
        let pattern = "**/*.rs";
        let run_serial = || -> Vec<String> {
            let mut matches = Vec::new();
            let mut state = WalkState::new(None);
            walk(&dir, &dir, pattern, &mut matches, &mut state).expect("串行遍历");
            matches.sort();
            matches
        };
        let run_parallel = || -> Vec<String> {
            let mut matches = Vec::new();
            let state = ParallelWalk::new();
            run_walk(&dir, pattern, &mut matches, &state, None).expect("并行遍历");
            matches.sort();
            matches
        };
        let serial_warm = run_serial();
        let parallel_warm = run_parallel();
        assert_eq!(serial_warm, parallel_warm, "预热两路结果必须一致");
        let mut serial_samples = Vec::new();
        let mut parallel_samples = Vec::new();
        // 每个样本重复 20 次遍历取总时长，摊薄线程调度与页面缓存抖动；3 轮交替先后取中位。
        const REPEAT: usize = 20;
        let measure = |serial: bool| -> Duration {
            let started = Instant::now();
            for _ in 0..REPEAT {
                if serial {
                    {
                        let _value = run_serial();
                    }
                } else {
                    {
                        let _value = run_parallel();
                    }
                }
            }
            started.elapsed()
        };
        for round in 0..3 {
            let parallel_first = round % 2 == 1;
            let (serial_elapsed, parallel_elapsed) = if parallel_first {
                let parallel_elapsed = measure(false);
                let serial_elapsed = measure(true);
                (serial_elapsed, parallel_elapsed)
            } else {
                let serial_elapsed = measure(true);
                let parallel_elapsed = measure(false);
                (serial_elapsed, parallel_elapsed)
            };
            serial_samples.push(serial_elapsed);
            parallel_samples.push(parallel_elapsed);
        }
        let last_serial = run_serial();
        let last_parallel = run_parallel();
        assert_eq!(last_serial.len(), 49, "夹具命中数固定 49");
        assert_eq!(last_serial, last_parallel, "两路结果集合与排序必须一致");
        serial_samples.sort_unstable();
        parallel_samples.sort_unstable();
        let serial = serial_samples[1];
        let parallel = parallel_samples[1];
        let parallelism = std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1);
        let samples_text = |values: &[Duration]| -> String {
            values
                .iter()
                .map(|value| format!("{:.2}", value.as_secs_f64() * 1_000.0))
                .collect::<Vec<_>>()
                .join("/")
        };
        let serial_samples_text = samples_text(&serial_samples);
        let parallel_samples_text = samples_text(&parallel_samples);
        let serial_ms = serial.as_secs_f64() * 1_000.0;
        let parallel_ms = parallel.as_secs_f64() * 1_000.0;
        let speedup = serial.as_secs_f64() / parallel.as_secs_f64().max(f64::EPSILON);
        eprintln!(
            "同夹具测量（z.M.064 本地单机 parallelism={parallelism} repeat={REPEAT}）：serial={serial_ms:.2}ms parallel={parallel_ms:.2}ms speedup={speedup:.2} dirs=50 matches=49 files=4802 rounds=3 serial_samples=[{serial_samples_text}] parallel_samples=[{parallel_samples_text}]"
        );
        assert!(
            parallel <= serial.saturating_mul(4) + Duration::from_millis(250),
            "并行出现灾难性回归：serial={serial_ms:.2}ms parallel={parallel_ms:.2}ms"
        );
        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 安全审计 2026-12-20：grep 读取前做符号链接逃逸检查，工作区外目标不得进入结果。
    #[test]
    fn grep_file_refuses_paths_outside_workspace() {
        let dir = workspace();
        let outside = dir
            .parent()
            .expect("父目录")
            .join(format!("whcode-tools-outside-{}", std::process::id()));
        let _cleanup = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).expect("建外部目录");
        fs::write(outside.join("secret.txt"), "API_KEY=leak\n").expect("写外部文件");
        let mut lines = Vec::new();
        let mut state = WalkState::new(None);
        grep_file(
            &dir,
            &outside.join("secret.txt"),
            "API_KEY",
            &mut lines,
            &mut state,
        );
        assert!(lines.is_empty(), "工作区外文件不得被 grep 读取：{lines:?}");
        assert_eq!(state.skipped, 1, "被拒的读取必须计入跳过数");
        let _cleanup = fs::remove_dir_all(&outside);
        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 组合装配（P5.3b）：十件默认 ＋ 可选 shell ＋ 四个 LSP 工具，互不冲突。
    #[test]
    fn registry_combines_shell_and_lsp_tools() {
        struct NullLsp;
        impl crate::lsp::LspQueryExecutor for NullLsp {
            fn query(
                &self,
                _request: &crate::lsp::LspQueryRequest,
            ) -> Result<crate::lsp::LspQueryOutcome, WhError> {
                Ok(crate::lsp::LspQueryOutcome {
                    result: crate::lsp::LspQueryResult::Locations(Vec::new()),
                    truncated: false,
                })
            }
        }

        let plain = registry_with_shell_and_lsp(None, None).expect("默认十件");
        assert_eq!(plain.len(), 10);

        let with_lsp =
            registry_with_shell_and_lsp(None, Some(std::sync::Arc::new(NullLsp))).expect("加 LSP");
        assert_eq!(with_lsp.len(), 14, "十件＋四个 LSP 工具");
        for name in [
            crate::lsp::LSP_DEFINITION_TOOL,
            crate::lsp::LSP_REFERENCES_TOOL,
            crate::lsp::LSP_HOVER_TOOL,
            crate::lsp::LSP_DIAGNOSTICS_TOOL,
        ] {
            assert!(with_lsp.get(name).is_some(), "缺少 {name}");
        }
    }

    #[test]
    fn read_file_returns_content_and_rejects_escape() {
        let ws = workspace();
        let output = ReadFile
            .execute(&ws, &json_args(r#"{"path": "src/lib.rs"}"#))
            .expect("读取");
        assert!(output.content.contains("fn helper()"));
        assert!(!output.truncated);
        let err = ReadFile
            .execute(&ws, &json_args(r#"{"path": "../escape"}"#))
            .expect_err("逃逸必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let err = ReadFile
            .execute(&ws, &json_args(r#"{"path": "C:/Windows/hosts"}"#))
            .expect_err("绝对路径必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        let _cleanup = fs::remove_dir_all(&ws);
    }

    #[test]
    fn write_then_edit_produces_diff_summary_and_enforces_uniqueness() {
        let ws = workspace();
        let output = WriteFile
            .execute(
                &ws,
                &json_args(r#"{"path": "src/new.rs", "content": "a\nb\nc\n"}"#),
            )
            .expect("创建");
        assert!(output.content.contains("created"), "{}", output.content);
        let output = WriteFile
            .execute(
                &ws,
                &json_args(r#"{"path": "src/new.rs", "content": "a\nx\nc\n"}"#),
            )
            .expect("覆盖");
        assert!(output.content.contains("+1/-1 行"), "{}", output.content);
        let err = EditFile
            .execute(
                &ws,
                &json_args(
                    r#"{"path": "src/new.rs", "old_string": "c\n", "new_string": "d\n", "expected_count": 2}"#,
                ),
            )
            .expect_err("出现次数不符必须拒绝");
        assert!(err.message.contains("唯一性校验失败"), "{err}");
        let output = EditFile
            .execute(
                &ws,
                &json_args(r#"{"path": "src/new.rs", "old_string": "x", "new_string": "y"}"#),
            )
            .expect("唯一替换");
        assert!(output.content.contains("替换 1 处"));
        let _cleanup = fs::remove_dir_all(&ws);
    }

    /// 安全审计 2026-12-20：edit_file 不得回写截断文本或有损解码结果。
    #[test]
    fn edit_file_refuses_oversized_and_non_utf8_files_without_writing() {
        let ws = workspace();
        let oversized = ws.join("big.txt");
        let original = "a".repeat(MAX_READ_BYTES as usize + 1);
        fs::write(&oversized, &original).expect("写大文件");
        let err = EditFile
            .execute(
                &ws,
                &json_args(r#"{"path":"big.txt","old_string":"a","new_string":"b"}"#),
            )
            .expect_err("超限必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert_eq!(
            fs::read_to_string(&oversized).expect("读回"),
            original,
            "拒绝时不得写入"
        );

        let binary = ws.join("binary.txt");
        let bytes = [0xff_u8, 0xfe, 0x00, 0x41];
        fs::write(&binary, bytes).expect("写非 UTF-8");
        let err = EditFile
            .execute(
                &ws,
                &json_args(r#"{"path":"binary.txt","old_string":"A","new_string":"B"}"#),
            )
            .expect_err("非 UTF-8 必须拒绝");
        assert!(err.message.contains("UTF-8"), "{err}");
        assert_eq!(
            fs::read(&binary).expect("读回"),
            bytes,
            "拒绝时不得改写字节"
        );
        let _cleanup = fs::remove_dir_all(&ws);
    }

    #[test]
    fn list_glob_grep_are_bounded_and_ordered() {
        let ws = workspace();
        let listing = ListDir.execute(&ws, &json_args(r#"{}"#)).expect("列目录");
        assert!(listing.content.contains("src\tdir"), "{}", listing.content);
        assert!(listing.content.contains("README.md\tfile"));

        Glob.execute(&ws, &json_args(r#"{"pattern": "../x"}"#))
            .expect_err(".. 拒绝");
        let found = Glob
            .execute(&ws, &json_args(r#"{"pattern": "**/*.rs"}"#))
            .expect("glob");
        assert!(found.content.contains("src/lib.rs"), "{}", found.content);

        let hits = Grep
            .execute(
                &ws,
                &json_args(r#"{"pattern": "fn helper", "glob": "*.rs"}"#),
            )
            .expect("grep");
        assert!(hits.content.contains("src/lib.rs:2:"), "{}", hits.content);
        let misses = Grep
            .execute(&ws, &json_args(r#"{"pattern": "不存在的串"}"#))
            .expect("无命中");
        assert!(misses.content.is_empty());
        let _cleanup = fs::remove_dir_all(&ws);
    }

    #[test]
    fn default_registry_registers_ten_tools_without_conflict() {
        let registry = default_registry().expect("默认注册表");
        assert_eq!(registry.len(), 10);
        for name in [
            "read_file",
            "write_file",
            "edit_file",
            "apply_patch",
            "list_dir",
            "glob",
            "grep",
            "todo_write",
            "present_deliverables",
            "plan_mode",
        ] {
            assert!(registry.get(name).is_some(), "{name} 应已注册");
        }
        // FR-704／ADR-070 失效条件门禁：默认注册表不得出现 shell（进程执行只在
        // opt-in ＋ 探测通过 ＋ 有审批闸门的装配注册）。
        assert!(registry.get("shell").is_none(), "默认注册表不得含 shell");
        assert_eq!(registry.provider_manifest().len(), 10);
    }

    #[test]
    fn registry_with_shell_appends_shell_and_verify_goal() {
        let governance = std::sync::Arc::new(crate::shell::ShellGovernance {
            executor: std::sync::Arc::new(crate::shell::tests_support::NullExecutor),
            allowed_commands: Vec::new(),
        });
        let registry = registry_with_shell(governance).expect("带 shell 注册表");
        // 10 默认 + shell + verify_goal（ADR-122：验证需 shell 治理，随 shell 一并注册）。
        assert_eq!(registry.len(), 12);
        assert!(registry.get("shell").is_some(), "shell 应已注册");
        assert!(
            registry.get("verify_goal").is_some(),
            "verify_goal 应已注册"
        );
    }

    #[test]
    fn registry_exposes_background_task_tools_only_when_supported() {
        // FR-814／T443：执行器声明后台能力时才注册 task_output／task_stop；
        // 不支持时不得给模型悬空工具（调用必失败）。
        let governance = std::sync::Arc::new(crate::shell::ShellGovernance {
            executor: std::sync::Arc::new(crate::shell::tests_support::BackgroundSupportExecutor),
            allowed_commands: Vec::new(),
        });
        let registry = registry_with_shell(governance).expect("带后台能力");
        assert!(
            registry.get("task_output").is_some(),
            "后台能力可用时应暴露 task_output"
        );
        assert!(
            registry.get("task_stop").is_some(),
            "后台能力可用时应暴露 task_stop"
        );
        assert_eq!(
            registry.len(),
            14,
            "10 默认＋shell＋verify_goal＋task_output＋task_stop"
        );

        let governance = std::sync::Arc::new(crate::shell::ShellGovernance {
            executor: std::sync::Arc::new(crate::shell::tests_support::NullExecutor),
            allowed_commands: Vec::new(),
        });
        let registry = registry_with_shell(governance).expect("无后台能力");
        assert!(registry.get("task_output").is_none(), "无后台能力不得暴露");
        assert!(registry.get("task_stop").is_none());
    }

    #[test]
    fn registry_with_optional_tools_appends_verify_goal_when_shell_present() {
        // ADR-122：verify_goal 随 shell 一并注册（验证需治理化 shell）；无 shell 不注册。
        let governance = std::sync::Arc::new(crate::shell::ShellGovernance {
            executor: std::sync::Arc::new(crate::shell::tests_support::NullExecutor),
            allowed_commands: Vec::new(),
        });
        let with_shell =
            registry_with_optional_tools(Some(governance), None, None).expect("带 shell");
        assert!(
            with_shell.get("verify_goal").is_some(),
            "有 shell 时 verify_goal 应注册"
        );
        let without_shell = registry_with_optional_tools(None, None, None).expect("无 shell");
        assert!(
            without_shell.get("verify_goal").is_none(),
            "无 shell 治理时 verify_goal 不暴露（验证不可用）"
        );
    }

    #[test]
    fn registry_with_turn_tools_exposes_spawn_subagent_only_when_enabled() {
        // ADR-111 §2.3：只有会在 turn 边界派发 subagent_spawns 的装配（serve）才暴露。
        let with = registry_with_turn_tools(None, None, None, true).expect("带子代理");
        assert!(
            with.get("spawn_subagent").is_some(),
            "serve 装配应暴露 spawn_subagent"
        );
        assert_eq!(with.len(), 11, "默认十件＋spawn_subagent");
        let without = registry_with_turn_tools(None, None, None, false).expect("无子代理");
        assert!(
            without.get("spawn_subagent").is_none(),
            "无派发能力的端不得暴露 spawn_subagent"
        );
        assert_eq!(without.len(), 10, "其余装配仍为默认十件");
    }

    #[test]
    fn oversized_output_is_truncated_with_marker() {
        let output = bound_output("x".repeat(MAX_TOOL_OUTPUT_BYTES + 10));
        assert!(output.truncated);
        assert!(output.content.contains("[truncated:"));
    }

    #[test]
    fn scan_deadline_fires_on_stride_and_stays_silent_without_budget() {
        let past = Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .expect("测试时钟支持回退 1 s");
        let mut expired = ScanDeadline::new(Some(past));
        for _ in 0..DEADLINE_CHECK_STRIDE - 1 {
            expired.check().expect("步进间隔内不触发");
        }
        let err = expired.check().expect_err("到达步进间隔必须触发超时");
        assert_eq!(err.code, ErrorCode::ToolTimeout);
        assert!(!err.retryable, "超时不可重试（同一调用结果作废）");
        assert_eq!(err.code.as_str(), "tool_timeout", "稳定错误码名");

        let mut future = ScanDeadline::new(Some(Instant::now()));
        future.check().expect("未到期不触发");
        let mut none = ScanDeadline::new(None);
        for _ in 0..(DEADLINE_CHECK_STRIDE * 2) {
            none.check().expect("无预算永不触发");
        }
    }

    #[test]
    fn glob_and_grep_stop_with_tool_timeout_when_deadline_expired() {
        let ws = workspace();
        // 夹具条目数必须 ≥ 步进间隔（64），否则过期截止时间不会到达检查点。
        for i in 0..DEADLINE_CHECK_STRIDE + 8 {
            fs::write(ws.join(format!("f{i:03}.txt")), "needle\n").expect("写夹具");
        }
        let past = Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .expect("测试时钟支持回退 1 s");
        let future = Instant::now() + std::time::Duration::from_secs(30);

        // 正常路径：预算充裕 → 完整扫描并命中。
        let ok = Glob
            .execute_with_deadline(&ws, &json_args(r#"{"pattern": "*.txt"}"#), Some(future))
            .expect("预算内扫描成功");
        assert!(ok.content.contains("f000.txt"), "{}", ok.content);

        // 超时路径：截止时间已过 → ToolTimeout、不可重试（不强杀，扫描循环主动返回）。
        for (name, err) in [
            (
                "glob",
                Glob.execute_with_deadline(&ws, &json_args(r#"{"pattern": "*.txt"}"#), Some(past))
                    .expect_err("过期必须超时"),
            ),
            (
                "grep",
                Grep.execute_with_deadline(&ws, &json_args(r#"{"pattern": "needle"}"#), Some(past))
                    .expect_err("过期必须超时"),
            ),
        ] {
            assert_eq!(err.code, ErrorCode::ToolTimeout, "{name} 稳定错误码");
            assert!(!err.retryable, "{name} 超时不可重试");
            assert_eq!(err.code.as_str(), "tool_timeout");
        }
        let _cleanup = fs::remove_dir_all(&ws);
    }

    fn json_args(raw: &str) -> Value {
        serde_json::from_str(raw).expect("夹具 JSON")
    }
}
