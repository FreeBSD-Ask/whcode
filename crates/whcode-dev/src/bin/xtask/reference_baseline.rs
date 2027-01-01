//! 上游参照基线 参照工装（FR-852／Task T483／ADR-131 §2.6）：采集元数据与基线绑定。
//!
//! - 固定浏览器、视口、字体、语言、主题、时间、种子，输出可复现采集元数据；
//! - 绑定上游基线 commit `82a618d4`，commit 变化即判 `recapture_required`；
//! - 原始截图与 DOM 抓取只落 `local/zcode4-comparison/`（不入库），上游代码与资产
//!   不进入 `crates/`；依赖账户／云服务的表面状态显式标 `[待验证]`，不伪造。

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::child;
use crate::json::{self, Json};

/// ADR-131 唯一 UI 设计权威基线 commit。
pub(crate) const BASELINE_COMMIT: &str = "82a618d43999f50b22115cfba5d602ec2c6b9e8b";

/// 任务书 v7 登记的七组 UI 表面。
pub(crate) const SURFACE_GROUPS: [&str; 7] = [
    "workspace-shell",
    "conversation",
    "composer",
    "task-sidebar",
    "settings",
    "preview",
    "onboarding-share-mobile",
];

const DEFAULT_VIEWPORT: &str = "1280x800";
const DEFAULT_LOCALE: &str = "zh-CN";
const DEFAULT_THEME: &str = "whcode-night";
const DEFAULT_BROWSER: &str = "chromium-cdp";
const DEFAULT_FONTS: &str = "system-ui, sans-serif";
const TIMEOUT: Duration = Duration::from_secs(20);
use std::time::Duration;

#[derive(Debug)]
struct Options {
    src: PathBuf,
    out: PathBuf,
    viewport: String,
    locale: String,
    theme: String,
    browser: String,
    fonts: String,
    seed: u64,
    json: bool,
    check: bool,
}

/// 采集元数据（纯数据结构，便于 `--json` 与单测）。
#[derive(Debug)]
struct Metadata {
    upstream_commit: String,
    recapture_required: bool,
    browser: String,
    viewport: String,
    fonts: String,
    locale: String,
    theme: String,
    animations_disabled: bool,
    captured_at_utc: String,
    seed: u64,
    surface_groups: Vec<(&'static str, &'static str)>,
    account_dependent: &'static str,
}

fn parse_viewport(value: &str) -> Result<(u32, u32), String> {
    let (w, h) = value
        .split_once('x')
        .ok_or_else(|| format!("视口须写 WxH，实际为 {value}"))?;
    let w: u32 = w.parse().map_err(|_| format!("视口宽度非法：{w}"))?;
    let h: u32 = h.parse().map_err(|_| format!("视口高度非法：{h}"))?;
    if !(320..=3840).contains(&w) || !(240..=2160).contains(&h) {
        return Err(format!("视口越界（320..=3840 x 240..=2160）：{value}"));
    }
    Ok((w, h))
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        src: PathBuf::from("local/zcode-src"),
        out: PathBuf::from("local/zcode4-comparison/metadata.json"),
        viewport: DEFAULT_VIEWPORT.to_string(),
        locale: DEFAULT_LOCALE.to_string(),
        theme: DEFAULT_THEME.to_string(),
        browser: DEFAULT_BROWSER.to_string(),
        fonts: DEFAULT_FONTS.to_string(),
        seed: 4_220_000,
        json: false,
        check: false,
    };
    let mut i = 0;
    while i < args.len() {
        let (name, inline) = match args[i].split_once('=') {
            Some((k, v)) => (k, Some(v.to_string())),
            None => (args[i].as_str(), None),
        };
        let value = |i: &mut usize| -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{name} 缺少取值"))
        };
        match name {
            "--src" => opts.src = PathBuf::from(value(&mut i)?),
            "--out" => opts.out = PathBuf::from(value(&mut i)?),
            "--viewport" => opts.viewport = value(&mut i)?,
            "--locale" => opts.locale = value(&mut i)?,
            "--theme" => opts.theme = value(&mut i)?,
            "--browser" => opts.browser = value(&mut i)?,
            "--fonts" => opts.fonts = value(&mut i)?,
            "--seed" => opts.seed = value(&mut i)?.parse().map_err(|_| "种子须为无符号整数")?,
            "--json" => opts.json = true,
            "--check" => opts.check = true,
            other => return Err(format!("未知参数 {other}")),
        }
        i += 1;
    }
    parse_viewport(&opts.viewport)?;
    if opts
        .out
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("输出路径不得包含 .. 分量".to_string());
    }
    Ok(opts)
}

fn upstream_commit(src: &Path) -> Result<String, String> {
    let outcome = child::run(
        Path::new("git"),
        &[
            "-C".to_string(),
            src.to_string_lossy().into_owned(),
            "log".to_string(),
            "-1".to_string(),
            "--format=%H".to_string(),
        ],
        TIMEOUT,
    );
    if outcome.spawn_error.is_some() || outcome.code != Some(0) {
        return Err(format!(
            "读取上游 commit 失败（{}）：{}",
            src.display(),
            outcome.code.unwrap_or(-1)
        ));
    }
    let sha = outcome.stdout.trim().to_string();
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("上游 commit 非 40 位十六进制：{sha}"));
    }
    Ok(sha)
}

fn epoch_seconds(now: std::time::SystemTime) -> u64 {
    now.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn utc_stamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rem = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn render_metadata(metadata: &Metadata) -> String {
    let mut map = BTreeMap::new();
    map.insert("schema_version".to_string(), Json::Number("1".to_string()));
    map.insert(
        "baseline_commit".to_string(),
        Json::String(BASELINE_COMMIT.to_string()),
    );
    map.insert(
        "upstream_commit".to_string(),
        Json::String(metadata.upstream_commit.clone()),
    );
    map.insert(
        "upstream_matches_baseline".to_string(),
        Json::Bool(metadata.upstream_commit == BASELINE_COMMIT),
    );
    map.insert(
        "recapture_required".to_string(),
        Json::Bool(metadata.recapture_required),
    );
    map.insert(
        "browser".to_string(),
        Json::String(metadata.browser.clone()),
    );
    map.insert(
        "viewport".to_string(),
        Json::String(metadata.viewport.clone()),
    );
    map.insert("fonts".to_string(), Json::String(metadata.fonts.clone()));
    map.insert("locale".to_string(), Json::String(metadata.locale.clone()));
    map.insert("theme".to_string(), Json::String(metadata.theme.clone()));
    map.insert(
        "animations_disabled".to_string(),
        Json::Bool(metadata.animations_disabled),
    );
    map.insert(
        "captured_at_utc".to_string(),
        Json::String(metadata.captured_at_utc.clone()),
    );
    map.insert("seed".to_string(), Json::Number(metadata.seed.to_string()));
    map.insert(
        "account_dependent".to_string(),
        Json::String(metadata.account_dependent.to_string()),
    );
    let groups = metadata
        .surface_groups
        .iter()
        .map(|(name, status)| {
            let mut item = BTreeMap::new();
            item.insert("group".to_string(), Json::String((*name).to_string()));
            item.insert("evidence".to_string(), Json::String((*status).to_string()));
            Json::Object(item)
        })
        .collect();
    map.insert("surface_groups".to_string(), Json::Array(groups));
    format!("{}\n", json::to_pretty(&Json::Object(map)))
}

/// 子命令入口：采集元数据并校验上游基线。退出码 0 表示基线一致，1 表示需重采，2 表示用法/环境错误。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let opts = parse_args(args)?;
    let src = if opts.src.is_absolute() {
        opts.src.clone()
    } else {
        root.join(&opts.src)
    };
    let out = if opts.out.is_absolute() {
        opts.out.clone()
    } else {
        root.join(&opts.out)
    };
    let upstream = upstream_commit(&src)?;
    let unchanged = upstream == BASELINE_COMMIT;
    let metadata = Metadata {
        upstream_commit: upstream.clone(),
        recapture_required: !unchanged,
        browser: opts.browser.clone(),
        viewport: opts.viewport.clone(),
        fonts: opts.fonts.clone(),
        locale: opts.locale.clone(),
        theme: opts.theme.clone(),
        animations_disabled: true,
        captured_at_utc: utc_stamp(epoch_seconds(std::time::SystemTime::now())),
        seed: opts.seed,
        surface_groups: SURFACE_GROUPS
            .iter()
            .map(|group| (*group, "unobserved"))
            .collect(),
        account_dependent: "[待验证]",
    };
    let rendered = render_metadata(&metadata);
    if opts.check {
        if !unchanged {
            println!("需要重采：上游 commit {upstream} 与基线 {BASELINE_COMMIT} 不一致");
            return Ok(1);
        }
        println!("上游参照基线 基线一致：{upstream}（七组表面证据仍需真浏览器采集）");
        return Ok(0);
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建元数据目录失败：{err}"))?;
    }
    let mut file = std::fs::File::create(&out).map_err(|err| format!("写入元数据失败：{err}"))?;
    file.write_all(rendered.as_bytes())
        .map_err(|err| format!("写出元数据失败：{err}"))?;
    if opts.json {
        print!("{rendered}");
    } else {
        println!("参照元数据：{}", out.display());
        println!("上游 commit：{upstream}（基线 {BASELINE_COMMIT}）");
        println!(
            "确定性参数：{} / {} / {} / {} / seed={}",
            opts.browser, opts.viewport, opts.locale, opts.theme, opts.seed
        );
        if !unchanged {
            println!("注意：上游 commit 已变化，须按 ADR-131 §2.6 重采七组表面证据");
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_surface_groups_are_registered_and_unobserved() {
        assert_eq!(SURFACE_GROUPS.len(), 7);
        let metadata = Metadata {
            upstream_commit: BASELINE_COMMIT.to_string(),
            recapture_required: false,
            browser: DEFAULT_BROWSER.to_string(),
            viewport: DEFAULT_VIEWPORT.to_string(),
            fonts: DEFAULT_FONTS.to_string(),
            locale: DEFAULT_LOCALE.to_string(),
            theme: DEFAULT_THEME.to_string(),
            animations_disabled: true,
            captured_at_utc: "2026-12-31T00:00:00Z".to_string(),
            seed: 4_220_000,
            surface_groups: SURFACE_GROUPS.iter().map(|g| (*g, "unobserved")).collect(),
            account_dependent: "[待验证]",
        };
        let text = render_metadata(&metadata);
        assert!(text.contains("\"schema_version\": 1"));
        assert!(text.contains("\"upstream_matches_baseline\": true"));
        assert!(text.contains("\"animations_disabled\": true"));
        assert!(text.contains("\"account_dependent\": \"[待验证]\""));
        assert_eq!(text.matches("\"group\":").count(), 7);
    }

    #[test]
    fn viewport_and_seed_validation_rejects_bad_input() {
        assert_eq!(parse_viewport("1280x800").expect("合法视口"), (1280, 800));
        assert!(parse_viewport("1280").is_err());
        assert!(parse_viewport("100x100").is_err());
        assert!(parse_viewport("9999x800").is_err());
        let err =
            parse_args(&["--seed".to_string(), "abc".to_string()]).expect_err("非数字种子必须拒绝");
        assert!(err.contains("种子"));
    }

    #[test]
    fn check_mode_detects_upstream_change() {
        let root = whcode_dev::testing::temp_dir_path("zcode-ref").expect("建临时目录");
        let src = root.join("zcode-src");
        std::fs::create_dir_all(&src).expect("建上游目录");
        let out = root.join("metadata.json");
        let init = child::run(
            Path::new("git"),
            &[
                "-C".to_string(),
                src.to_string_lossy().into_owned(),
                "init".to_string(),
                "-q".to_string(),
            ],
            TIMEOUT,
        );
        assert_eq!(init.code, Some(0), "git init 失败");
        std::fs::write(src.join("README.md"), b"fixture").expect("写上游文件");
        let add = child::run(
            Path::new("git"),
            &[
                "-C".to_string(),
                src.to_string_lossy().into_owned(),
                "add".to_string(),
                "README.md".to_string(),
            ],
            TIMEOUT,
        );
        assert_eq!(add.code, Some(0), "git add 失败");
        let commit = child::run(
            Path::new("git"),
            &[
                "-C".to_string(),
                src.to_string_lossy().into_owned(),
                "-c".to_string(),
                "user.name=fixture".to_string(),
                "-c".to_string(),
                "user.email=fixture@example.invalid".to_string(),
                "commit".to_string(),
                "-q".to_string(),
                "-m".to_string(),
                "fixture".to_string(),
            ],
            TIMEOUT,
        );
        assert_eq!(commit.code, Some(0), "git commit 失败");
        let rc = run(
            Path::new("."),
            &[
                "--src".to_string(),
                src.to_string_lossy().into_owned(),
                "--out".to_string(),
                out.to_string_lossy().into_owned(),
                "--check".to_string(),
            ],
        )
        .expect("运行");
        assert_eq!(rc, 1, "commit 与基线不一致须判重采");
        let rc_write = run(
            Path::new("."),
            &[
                "--src".to_string(),
                src.to_string_lossy().into_owned(),
                "--out".to_string(),
                out.to_string_lossy().into_owned(),
            ],
        )
        .expect("写出元数据");
        assert_eq!(rc_write, 0);
        assert!(out.exists(), "元数据应写出");
        let text = std::fs::read_to_string(&out).expect("读元数据");
        assert!(text.contains("\"recapture_required\": true"));
    }
}
