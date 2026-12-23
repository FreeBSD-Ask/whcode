//! 测试夹具迁移覆盖契约（2026-12-23，z.A.001 复盘）。
//!
//! 前端 crate（CUI／SSH／Web）与若干契约测试不依赖 `whcode-store`（分层门禁禁止前端触库），
//! 它们的测试夹具改为 `include_str!` 拼一份**迁移子集**。这份子集必须在读取层用到的列上
//! 与真实 schema 同构，否则「读取列包含新列、夹具没有该列」会让前端测试以
//! `Binder Error: Referenced column ... not found` 失败——历史上 v12／v13 与 v27 都发生过
//! （v26 的注释已记过一次，v27 又漏了一次）。
//!
//! 本测试把「夹具是否覆盖全部迁移」变成可判定事实：逐个列出夹具文件，要求其中出现的
//! 最大迁移编号与 `whcode-store/migrations/` 的最大编号相等。新增迁移时，要么补进夹具，
//! 要么显式登记例外（例外条目必须写理由，并且不得永久化——登记即视为已知缺口）。
//!
//! 只做**静态**判定（读文件、比对编号），不执行 SQL：执行正确性仍由各 crate 自己的
//! 测试承担。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", path.display()))
}

/// 迁移目录中的全部版本号（升序）。
fn migration_versions() -> Vec<u32> {
    let dir = repo_root().join("crates").join("whcode-store").join("migrations");
    let mut versions = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("读取迁移目录") {
        let entry = entry.expect("目录项");
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".sql") else {
            continue;
        };
        // 文件名形如 `0027_events_client_id`。
        let Some((prefix, _)) = stem.split_once('_') else {
            continue;
        };
        let version = prefix
            .parse::<u32>()
            .unwrap_or_else(|err| panic!("迁移文件名前缀不是编号：{name}（{err}）"));
        versions.push(version);
    }
    versions.sort_unstable();
    versions
}

/// 夹具在 `include_str!` 中引用的迁移版本集合。
fn referenced_versions(text: &str) -> BTreeSet<u32> {
    text.lines()
        .filter_map(|line| {
            let mark = line.find("whcode-store/migrations/")?;
            let rest = &line[mark + "whcode-store/migrations/".len()..];
            let prefix = rest.split('_').next()?;
            prefix.parse::<u32>().ok()
        })
        .collect()
}

/// 必须覆盖全部迁移的夹具（新增夹具须登记在此）。
const FIXTURES: [&str; 8] = [
    "crates/whcode-cui/src/lib.rs",
    "crates/whcode-ssh/src/adapter.rs",
    "crates/whcode-ssh/src/server.rs",
    "crates/whcode-web/src/api.rs",
    "crates/whcode-web/src/broadcast.rs",
    "tests/contract/test_json_envelope.rs",
    "tests/contract/test_tui_cui_parity.rs",
    "tests/contract/test_web_security_defaults.rs",
];

/// 显式例外：夹具暂不覆盖到最新迁移时必须在此登记，且写明为什么可以不同构。
///
/// 空集合是当前状态；任何条目都是一条待清偿的缺口，不是豁免。
const EXEMPT: [(&str, &str); 0] = [];

#[test]
fn fixture_migrations_reach_the_latest_version() {
    let versions = migration_versions();
    let latest = *versions.last().expect("至少一条迁移");
    assert!(!versions.is_empty(), "迁移目录不得为空");

    for fixture in FIXTURES {
        let text = read(fixture);
        let referenced = referenced_versions(&text);
        assert!(
            !referenced.is_empty(),
            "{fixture} 未引用任何迁移；若是新夹具，请登记说明"
        );
        if let Some((_, reason)) = EXEMPT.iter().find(|(path, _)| *path == fixture) {
            // 例外条目必须写明理由，避免“空字符串豁免”悄悄长期化。
            assert!(!reason.trim().is_empty(), "{fixture} 的例外缺少理由");
            continue;
        }
        let max = *referenced.iter().max().expect("非空集合");
        assert_eq!(
            max,
            latest,
            "{fixture} 的迁移子集最高版本为 v{max}，真实 schema 已是 v{latest}；\
             读取列新增时必须同步夹具，否则前端测试会因缺列失败（见 0027 复盘）"
        );
        // 缺号同样要报：中间跳过一版会让夹具与真实 schema 在更早的列上就不同构。
        let missing: Vec<u32> = versions
            .iter()
            .copied()
            .filter(|version| !referenced.contains(version))
            .collect();
        assert!(
            missing.is_empty(),
            "{fixture} 缺少迁移 {missing:?}（夹具必须与读取列同构，不接受跳版）"
        );
    }
}

#[test]
fn fixture_list_matches_repository_reality() {
    // 反向校验：凡引用 `whcode-store/migrations/` 的 Rust 文件都必须出现在 FIXTURES，
    // 否则新增夹具会绕过上面的覆盖判定。
    let mut discovered = BTreeSet::new();
    for dir in ["crates", "tests"] {
        collect_referencing_files(&repo_root().join(dir), &mut discovered);
    }
    let registered: BTreeSet<String> = FIXTURES.iter().map(|path| path.to_string()).collect();
    let unregistered: Vec<&String> = discovered.difference(&registered).collect();
    assert!(
        unregistered.is_empty(),
        "以下文件引用迁移但未登记进 FIXTURES：{unregistered:?}；\
         新增夹具必须让覆盖判定生效，不能靠不在清单里绕过"
    );
}

fn collect_referencing_files(dir: &Path, out: &mut BTreeSet<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_referencing_files(&path, out);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.contains("whcode-store/migrations/") {
            // 迁移定义本身在 `whcode-store` 内（`schema.rs` 用 `../migrations/` 相对路径，
            // 不匹配上面的字串），故不会误报；仍显式排除以防未来改写路径。
            if path.starts_with(repo_root().join("crates").join("whcode-store")) {
                continue;
            }
            let relative = path
                .strip_prefix(repo_root())
                .expect("仓内路径")
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(relative);
        }
    }
}

#[test]
fn referenced_versions_parses_include_lines() {
    // 解析器自身的负向／正向用例：注释行不算、路径前缀必须完整。
    let text = "    include_str!(\"../../whcode-store/migrations/0026_session_cwd.sql\"),\n\
                // whcode-store/migrations/0027_events_client_id.sql 只是注释\n\
                include_str!(\"../../whcode-store/migrations/0027_events_client_id.sql\")\n";
    let parsed = referenced_versions(text);
    assert_eq!(parsed.iter().copied().collect::<Vec<_>>(), vec![26, 27]);
}
