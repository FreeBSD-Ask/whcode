//! GUI 外探针（FR-712—715／Check 252；迁移自 `.github/scripts/gui-probe.py`，ADR-130）。
//!
//! 用 xcap 截取真实窗口、enigo 注入按键、image 做像素统计、sysinfo 采空闲资源；
//! 不改产品代码、无 Win32 FFI、零 unsafe。
//!
//! 判据（与 Python 版同语义）：
//! - 六套主题各自启动一次 GUI，截图按调色板分类必须命中该主题；
//! - 中间灰比例（墨水屏判据）落报告；
//! - 空闲 10 s 采 RSS 与单核 CPU%（注入按键之前，FR-712）；
//! - 注入 `q` 后进程在 10 s 内以 0 退出。
//!
//! 已知缺口（ADR-130 §4）：句柄数与最小化停绘（FR-714）依赖 Win32
//! `GetProcessHandleCount`／`ShowWindow`，零 unsafe 铁律下无等价物，报告以 `null`
//! 与 `gaps` 字段显式登记，不以 0 冒充。

use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use image::RgbaImage;
use serde_json::{Value, json};

/// 六套主题及其 (背景, 前景) 冻结色值（与 `theme_tokens` 一致）。
const THEMES: [(&str, &str, &str); 6] = [
    ("eink-day", "#FFFFFF", "#000000"),
    ("eink-night", "#000000", "#FFFFFF"),
    ("amoled-night", "#000000", "#E6E6E6"),
    ("terminal-green", "#000000", "#00FF00"),
    ("whcode-day", "#F8F8F8", "#262626"),
    ("whcode-night", "#161616", "#D4D4D4"),
];

/// whcode 系表面层级（背景／升起面板／正文），用于分类（与 Python 版同口径）。
const WHCODE_SURFACES: [(&str, [&str; 3]); 2] = [
    ("whcode-day", ["#F8F8F8", "#F0F0F0", "#262626"]),
    ("whcode-night", ["#161616", "#2B2B2B", "#D4D4D4"]),
];

/// `gui-probe` 子命令入口。
///
/// # Errors
///
/// 参数错误、可执行文件缺失、报告写出失败时返回错误文本；主题或退出断言失败返回退出码 1。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut exe = root.join("target/release/whcode.exe");
    let mut out_dir = root.join("artifacts/gui-probe");
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--exe" => {
                index += 1;
                exe = PathBuf::from(args.get(index).ok_or("--exe 需要路径参数")?);
            }
            "--out" => {
                index += 1;
                out_dir = PathBuf::from(args.get(index).ok_or("--out 需要目录参数")?);
            }
            other => return Err(format!("未知参数：{other}（可用 --exe/--out）")),
        }
        index += 1;
    }
    let exe = exe
        .canonicalize()
        .map_err(|err| format!("可执行文件不可解析：{err}"))?;
    let base = root
        .canonicalize()
        .map_err(|err| format!("仓库根不可解析：{err}"))?;
    if !exe.starts_with(&base) {
        return Err(format!("可执行文件越界（必须在 {} 内）", base.display()));
    }
    std::fs::create_dir_all(&out_dir).map_err(|err| format!("创建证据目录失败：{err}"))?;
    let workspace = whcode_dev::testing::temp_dir_path("whcode-gui-probe").expect("创建临时目录");
    std::fs::create_dir_all(&workspace).map_err(|err| format!("创建工作区失败：{err}"))?;

    let mut entries = Vec::new();
    let mut failures = 0usize;
    for (theme, background, foreground) in THEMES {
        println!("GUI 探针：{theme}…");
        let entry = probe_theme(&exe, &workspace, &out_dir, theme, background, foreground);
        if entry["error"].is_string() || entry["classify_ok"] != true || entry["quit_ok"] != true {
            failures += 1;
        }
        entries.push(entry);
    }
    let _cleanup = std::fs::remove_dir_all(&workspace);

    let report = json!({
        "format_version": 1,
        "tool": "whcode-xtask gui-probe",
        "themes": entries,
        "gaps": [
            "handles：GetProcessHandleCount 属 Win32 FFI，零 unsafe 铁律下未实现（ADR-130 §4）",
            "minimize：ShowWindow(SW_MINIMIZE) 属 Win32 FFI，FR-714 最小化停绘未实现（ADR-130 §4）"
        ],
        "failures": failures,
    });
    let stamp = unique_suffix();
    let json_path = out_dir.join(format!("gui-probe-{stamp}.json"));
    std::fs::write(
        &json_path,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    )
    .map_err(|err| format!("写出报告失败：{err}"))?;
    println!(
        "GUI 探针：{} 主题，失败 {} 项；报告 {}",
        THEMES.len(),
        failures,
        json_path.display()
    );
    if failures > 0 { Ok(1) } else { Ok(0) }
}

/// 单主题：启动、等窗口、截图分类、空闲采样、q 退出。
fn probe_theme(
    exe: &Path,
    workspace: &Path,
    out_dir: &Path,
    theme: &str,
    background: &str,
    foreground: &str,
) -> Value {
    let mut entry = json!({"theme": theme});
    let child = match ProcessCommand::new(exe)
        .args(["gui", "--workspace", workspace.to_string_lossy().as_ref()])
        .env("WHCODE_UI_THEME", theme)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            entry["error"] = json!(format!("启动 GUI 失败：{err}"));
            return entry;
        }
    };
    let pid = child.id();
    let mut child = child;
    let Some(window) = wait_window(pid, Duration::from_secs(90)) else {
        let _killed = child.kill();
        entry["error"] = json!("窗口未在 90 秒内就绪（尺寸 ≥400×300 且标题非空）");
        return entry;
    };
    let title = window.title().unwrap_or_default();
    let width = window.width().unwrap_or(0);
    let height = window.height().unwrap_or(0);
    entry["title"] = json!(title);
    entry["window_size"] = json!([width, height]);

    // FR-712：空闲资源必须在注入按键之前采样。
    entry["resources"] = idle_resources(pid);

    match window.capture_image() {
        Ok(image) => {
            let shot = out_dir.join(format!("gui-{theme}-{}.png", unique_suffix()));
            if image.save(&shot).is_ok() {
                entry["screenshot"] = json!(shot.display().to_string());
            }
            let (classified, ratios) = classify(&image);
            entry["classify"] = json!(classified);
            entry["classify_ok"] = json!(classified == Some(theme.to_string()));
            entry["ratios"] = json!(ratios);
            entry["pixel_stats"] = pixel_stats(&image);
            let _ = (background, foreground);
        }
        Err(err) => {
            entry["error"] = json!(format!("截图失败：{err}"));
        }
    }

    let quit_ok = press_q_and_wait(&mut child, Duration::from_secs(10));
    entry["quit_ok"] = json!(quit_ok);
    if !quit_ok {
        let _killed = child.kill();
        let _waited = child.wait();
    }
    entry
}

/// 等窗口就绪：同 PID、尺寸 ≥400×300、标题非空且连续两次一致。
fn wait_window(pid: u32, timeout: Duration) -> Option<xcap::Window> {
    let deadline = Instant::now() + timeout;
    let debug = std::env::var_os("WHCODE_GUI_PROBE_DEBUG").is_some();
    let mut last: Option<(String, u32, u32)> = None;
    let mut logged = false;
    while Instant::now() < deadline {
        if let Ok(windows) = xcap::Window::all() {
            for window in &windows {
                if debug
                    && !logged
                    && let (Ok(wpid), Ok(title)) = (window.pid(), window.title())
                {
                    eprintln!(
                        "window pid={wpid} title={title:?} size={}x{}",
                        window.width().unwrap_or(0),
                        window.height().unwrap_or(0)
                    );
                }
                if window.pid().ok() != Some(pid) {
                    continue;
                }
                let title = window.title().unwrap_or_default();
                let width = window.width().unwrap_or(0);
                let height = window.height().unwrap_or(0);
                if width < 400 || height < 300 || title.is_empty() {
                    continue;
                }
                let signature = (title.clone(), width, height);
                if last.as_ref() == Some(&signature) {
                    return Some(window.clone());
                }
                last = Some(signature);
            }
            logged = true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    None
}

/// 空闲 10 s 的 RSS、单核 CPU%；线程与句柄为缺口（见模块注释）。
fn idle_resources(pid: u32) -> Value {
    let Ok(mut system) = sysinfo::System::new() else {
        return json!({"error": "sysinfo 初始化失败"});
    };
    let target = sysinfo::Pid::from_u32(pid);
    let sample = |system: &mut sysinfo::System| -> Option<(f64, f64)> {
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[target]),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory(),
        );
        system.process(target).map(|process| {
            (
                process.memory() as f64 / (1024.0 * 1024.0),
                process.accumulated_cpu_time() as f64 / 1000.0,
            )
        })
    };
    let Some((_, cpu_start)) = sample(&mut system) else {
        return json!({"error": "进程不可见"});
    };
    std::thread::sleep(Duration::from_secs(10));
    let Some((rss, cpu_end)) = sample(&mut system) else {
        return json!({"error": "空闲窗口内进程消失"});
    };
    json!({
        "working_set_mb": round2(rss),
        "idle_cpu_single_core_pct": round3((cpu_end - cpu_start) / 10.0 * 100.0),
        "threads": Value::Null,
        "handles": Value::Null,
        "note": "threads/handles 未取得（ADR-130 缺口）",
    })
}

/// 注入 `q` 并等待退出。
fn press_q_and_wait(child: &mut Child, timeout: Duration) -> bool {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let Ok(mut enigo) = Enigo::new(&Settings::default()) else {
        return false;
    };
    if enigo.key(Key::Unicode('q'), Direction::Click).is_err() {
        return false;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if child
            .try_wait()
            .ok()
            .flatten()
            .is_some_and(|status| status.success())
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// 按调色板分类（与 Python 版 `classify_theme` 同口径）。
fn classify(image: &RgbaImage) -> (Option<String>, serde_json::Map<String, Value>) {
    let total = f64::from(image.width()) * f64::from(image.height());
    let mut ratios = serde_json::Map::new();
    let ratio = |hex: &str| -> f64 {
        let (r, g, b) = parse_hex(hex);
        let count = image
            .pixels()
            .filter(|pixel| {
                (i32::from(pixel[0]) - i32::from(r)).abs() <= 2
                    && (i32::from(pixel[1]) - i32::from(g)).abs() <= 2
                    && (i32::from(pixel[2]) - i32::from(b)).abs() <= 2
            })
            .count();
        if total == 0.0 {
            0.0
        } else {
            count as f64 / total
        }
    };
    for (_, bg, fg) in THEMES {
        for color in [bg, fg] {
            if !ratios.contains_key(color) {
                let value = ratio(color);
                ratios.insert((*color).to_string(), json!(round4(value)));
            }
        }
    }
    for (_, colors) in WHCODE_SURFACES {
        for color in colors {
            if !ratios.contains_key(color) {
                let value = ratio(color);
                ratios.insert(color.to_string(), json!(round4(value)));
            }
        }
    }
    let get = |hex: &str| -> f64 { ratios.get(hex).and_then(Value::as_f64).unwrap_or(0.0) };
    for (theme, colors) in WHCODE_SURFACES {
        let sum: f64 = colors.iter().map(|color| get(color)).sum();
        if sum >= 0.2 {
            return (Some(theme.to_string()), ratios);
        }
    }
    let mut best: Option<(&str, f64)> = None;
    for (theme, bg, fg) in THEMES {
        if theme.starts_with("whcode-") {
            continue;
        }
        let background = get(bg);
        let score = if background >= 0.5 {
            background + get(fg)
        } else {
            -1.0
        };
        if best.is_none_or(|(_, value)| score > value) {
            best = Some((theme, score));
        }
    }
    match best {
        Some((theme, score)) if score >= 0.5 => (Some(theme.to_string()), ratios),
        _ => (None, ratios),
    }
}

/// 像素统计：中间灰（亮度 32—223）与真灰（R=G=B）比例。
fn pixel_stats(image: &RgbaImage) -> Value {
    let total = f64::from(image.width()) * f64::from(image.height());
    if total == 0.0 {
        return json!({"mid_gray_ratio": 0.0, "true_gray_ratio": 0.0});
    }
    let mut mid = 0u64;
    let mut true_gray = 0u64;
    for pixel in image.pixels() {
        let (r, g, b) = (pixel[0], pixel[1], pixel[2]);
        let luminance =
            (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) as u8;
        if (32..=223).contains(&luminance) {
            mid += 1;
            if r == g && g == b {
                true_gray += 1;
            }
        }
    }
    json!({
        "mid_gray_ratio": round4(mid as f64 / total),
        "true_gray_ratio": round4(true_gray as f64 / total),
    })
}

/// 解析 `#RRGGBB`。
fn parse_hex(hex: &str) -> (u8, u8, u8) {
    let text = hex.trim_start_matches('#');
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&text[range], 16).unwrap_or(0);
    (parse(0..2), parse(2..4), parse(4..6))
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

#[cfg(test)]
mod tests {
    use super::parse_hex;

    #[test]
    fn parse_hex_reads_rgb_channels() {
        assert_eq!(parse_hex("#E6E6E6"), (230, 230, 230));
        assert_eq!(parse_hex("#00FF00"), (0, 255, 0));
        assert_eq!(parse_hex("#000000"), (0, 0, 0));
    }
}
