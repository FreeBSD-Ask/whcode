//! `toolchain-no-python` 门禁（T457／FR-828／ADR-107）：CI 工作流中不得出现**未登记**的
//! Python 执行路径。
//!
//! 登记表 `REGISTERED` 在迁移完成后为空：2026-12-26 复核确认全部工作流无 Python 执行，
//! `platform-verification.yml` 的迁移缺口登记已随之收缩。若将来某工作流确需迁移期例外，
//! 在 `REGISTERED` 逐项写明原因与退出条件；新增工作流或既有工作流新增 Python 步骤即失败。
//! 扫描只看命令位置（`run:` 或脚本块首词），注释、包名（如 `pkg install python3`）与
//! `echo python` 不算执行。**安装禁令**（Check 529）：工作流中不得出现安装 Python 的
//! 命令（如 `pkg install -y python3`、`pkgin -y install python3`），由 [`installs_python`]
//! 独立判定，与执行路径门禁分开报告。
//!
//! 防复活：单元测试含植入样本（`run: python3 foo.py` 必须被抓到，注释样本必须放过）。

use std::path::Path;

/// 迁移期仍调用 Python 的工作流及其原因；迁移完成后为空。每项移除须随对应脚本迁移批次
/// 同步收缩，新增例外须写明原因与退出条件。
const REGISTERED: &[(&str, &str)] = &[];

/// 判断一行是否在命令位置执行 Python（`python`／`python3`／`py`／`pip`／`pip3`）。
///
/// 处理 `run:` 前缀、引号与缩进块；注释行直接放过。
#[must_use]
pub(crate) fn executes_python(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') || stripped.starts_with("//") {
        return false;
    }
    let stripped = stripped.strip_prefix("- ").map_or(stripped, str::trim);
    let command = stripped
        .strip_prefix("run:")
        .map_or(stripped, str::trim)
        .trim_start_matches('"')
        .trim_start_matches('\'');
    let Some(first) = command.split_whitespace().next() else {
        return false;
    };
    matches!(first, "python" | "python3" | "py" | "pip" | "pip3")
}

/// 返回 `(行号, 行文本)` 形式的 Python 执行位置（行号从 1 开始）。
#[must_use]
pub(crate) fn scan_text(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| executes_python(line))
        .map(|(index, line)| (index + 1, line.trim().to_string()))
        .collect()
}

/// 判断一行是否在工作流里安装 Python（Check 529：CI 不安装 Python）。
///
/// 识别 `pkg`／`pkgin`／`pkg_add`／`apt-get`／`apk` 等安装命令中的 `python`／`python3`／
/// `python3.x` 包；注释行放过。与 [`executes_python`] 分开，避免把“安装包名”误判成执行。
#[must_use]
pub(crate) fn installs_python(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') || stripped.starts_with("//") {
        return false;
    }
    let stripped = stripped.strip_prefix("- ").map_or(stripped, str::trim);
    let command = stripped
        .strip_prefix("run:")
        .map_or(stripped, str::trim)
        .trim_start_matches('"')
        .trim_start_matches('\'');
    let tokens: Vec<&str> = command.split_whitespace().collect();
    let mut first_command = None;
    for token in &tokens {
        if matches!(*token, "sudo" | "doas" | "env" | "command" | "nohup") || token.starts_with('-')
        {
            continue;
        }
        first_command = Some(*token);
        break;
    }
    let is_package_manager = first_command.is_some_and(|token| {
        matches!(
            token,
            "pkg"
                | "pkgin"
                | "pkg_add"
                | "apt"
                | "apt-get"
                | "apk"
                | "yum"
                | "dnf"
                | "brew"
                | "choco"
                | "scoop"
                | "pacman"
                | "zypper"
        )
    });
    let has_install_verb = tokens
        .iter()
        .any(|token| matches!(*token, "install" | "add" | "pkg_add"));
    is_package_manager
        && has_install_verb
        && tokens.iter().any(|token| {
            let token = token.trim_matches(|ch: char| ch == '"' || ch == '\'');
            token == "python"
                || token == "python3"
                || token.starts_with("python3.")
                || token.starts_with("python3-")
                || token == "python313"
        })
}

/// 返回 `(行号, 行文本)` 形式的 Python 安装位置（行号从 1 开始）。
#[must_use]
pub(crate) fn scan_installs(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| installs_python(line))
        .map(|(index, line)| (index + 1, line.trim().to_string()))
        .collect()
}

fn workflow_paths(root: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let directory = root.join(".github/workflows");
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .map_err(|err| format!("读取 {} 失败：{err}", directory.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yml"))
        .collect();
    paths.sort();
    Ok(paths)
}

/// 门禁入口：未登记工作流出现 Python 执行即退出 1；登记项不再出现 Python 时只提示。
///
/// # Errors
///
/// 工作流目录不可读或文件读取失败时返回错误文本（调用方以退出码 2 处理）。
pub(crate) fn gate_toolchain_no_python(root: &Path) -> Result<i32, String> {
    let mut hits: Vec<(String, Vec<(usize, String)>)> = Vec::new();
    let mut stale: Vec<&str> = Vec::new();
    let mut install_hits: Vec<(String, Vec<(usize, String)>)> = Vec::new();
    for path in workflow_paths(root)? {
        let relative = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let text = std::fs::read_to_string(&path).map_err(|err| format!("{relative}: {err}"))?;
        let found = scan_text(&text);
        let installs = scan_installs(&text);
        let registered = REGISTERED.iter().any(|(name, _)| *name == relative);
        if found.is_empty() && registered {
            stale.push(
                REGISTERED
                    .iter()
                    .find(|(name, _)| *name == relative)
                    .map_or("", |(name, _)| *name),
            );
        }
        if !found.is_empty() && !registered {
            hits.push((relative.clone(), found));
        }
        if !installs.is_empty() {
            install_hits.push((relative, installs));
        }
    }
    let mut code = 0;
    for (workflow, found) in &hits {
        for (line, text) in found {
            println!("FAIL: {workflow}:{line}: 未登记的 Python 执行：{text}");
        }
        code = 1;
    }
    for (workflow, found) in &install_hits {
        for (line, text) in found {
            println!("FAIL: {workflow}:{line}: 工作流安装 Python（Check 529）：{text}");
        }
        code = 1;
    }
    for name in &stale {
        println!("提示：{name} 已登记为 Python 迁移缺口，但当前未检出 Python 执行；可收缩登记。");
    }
    if code == 0 {
        if REGISTERED.is_empty() {
            println!(
                "Python 执行与安装门禁通过：无迁移缺口登记，工作流中无 Python 执行，未安装 Python"
            );
        } else {
            println!(
                "Python 执行与安装门禁通过：{} 个工作流登记为迁移缺口，无未登记执行，未安装 Python",
                REGISTERED.len()
            );
        }
    } else {
        println!(
            "Python 执行与安装门禁失败：{} 个工作流存在未登记执行，{} 个工作流安装 Python；登记缺口 {} 个",
            hits.len(),
            install_hits.len(),
            REGISTERED.len()
        );
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planted_python_execution_is_detected() {
        let text = "jobs:\n  gate:\n    steps:\n      - run: python3 .github/scripts/foo.py\n";
        let found = scan_text(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 4);
        assert!(found[0].1.contains("python3"));
    }

    #[test]
    fn multiline_shell_block_is_detected() {
        let text = "        run: |\n          pip install -r requirements-dev.txt\n";
        assert_eq!(scan_text(text).len(), 1);
    }

    #[test]
    fn comments_and_package_names_are_not_execution() {
        let text = "# run: python3 foo.py\n        run: pkg install -y python3\n        run: echo python\n";
        assert!(scan_text(text).is_empty());
    }

    #[test]
    fn python_installation_commands_are_detected() {
        for line in [
            "run: pkg install -y curl python3 pkgconf",
            "          pkgin -y install python3 || true",
            "run: pkg_add python313",
            "        run: apt-get install -y python3",
        ] {
            assert!(
                installs_python(line),
                "安装 Python 的命令必须被抓到：{line}"
            );
        }
        assert!(!installs_python(
            "run: pkg install -y curl cmake ninja pkgconf"
        ));
        assert!(!installs_python("# pkg install -y python3"));
        assert!(!installs_python("run: echo pkg install python3"));
        assert!(scan_installs("run: pkgin -y install python3\n").len() == 1);
    }

    #[test]
    fn cargo_and_shell_commands_are_not_python() {
        let text = "run: cargo run -p whcode-dev --bin whcode-xtask -- eol\nrun: bash .github/scripts/setup.sh\n";
        assert!(scan_text(text).is_empty());
    }

    #[test]
    fn registered_workflow_names_are_unique() {
        let mut names: Vec<&str> = REGISTERED.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), REGISTERED.len(), "登记表存在重复工作流名");
    }
}
