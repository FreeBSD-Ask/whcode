//! 内存压力通道（P7.3／FR-792／ADR-025 修订；ADR-121／T457）。
//!
//! 等价目标：`.github/scripts/benchmarks/measure-memory-pressure.py`。对真实产品进程在
//! 压力场景下采样 RSS：并发读者（`serve --web --tls off`＋4 线程 × 30 轮 × 3 端点）与
//! 写入压力（`bench baseline`）。**只记录不判定**：`budget_mb` 为 `null`、`verdict` 为
//! `recorded`；零样本＝未取得信号并退出 1，不得以 0 MB 冒充达标。
//!
//! 采样用 `sysinfo`（可选特性 `bench-measure`，ADR-121）50 ms 轮询；HTTP 用 std
//! `TcpStream` 的 HTTP/1.0 请求（回环明文，无额外依赖）。

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::json::{self, Json};

const POLL: Duration = Duration::from_millis(50);
const SEED_HINT: &str =
    "缺少 Rust 种子工具；请先执行 cargo build --locked --release -p whcode-store --bins";

#[derive(Debug, Clone)]
struct Options {
    events: u64,
    repeat: u64,
    readers: u64,
    rounds: u64,
    out: PathBuf,
    skip_build: bool,
    exe: Option<PathBuf>,
    seed_exe: Option<PathBuf>,
}

fn parse_options(root: &Path, args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        events: 20_000,
        repeat: 3,
        readers: 4,
        rounds: 30,
        out: root.join("artifacts").join("memory-pressure-report.json"),
        skip_build: false,
        exe: None,
        seed_exe: None,
    };
    let mut index = 0;
    while index < args.len() {
        let value = |offset: usize| -> Result<String, String> {
            args.get(index + offset)
                .cloned()
                .ok_or_else(|| format!("{} 缺少参数", args[index]))
        };
        match args[index].as_str() {
            "--events" => {
                options.events = value(1)?.parse().map_err(|_| "--events 非数字")?;
                index += 2;
            }
            "--repeat" => {
                options.repeat = value(1)?.parse().map_err(|_| "--repeat 非数字")?;
                index += 2;
            }
            "--readers" => {
                options.readers = value(1)?.parse().map_err(|_| "--readers 非数字")?;
                index += 2;
            }
            "--rounds" => {
                options.rounds = value(1)?.parse().map_err(|_| "--rounds 非数字")?;
                index += 2;
            }
            "--out" => {
                options.out = within_root(&value(1)?, root)?;
                index += 2;
            }
            "--skip-build" => {
                options.skip_build = true;
                index += 1;
            }
            "--exe" => {
                options.exe = Some(PathBuf::from(value(1)?));
                index += 2;
            }
            "--seed-exe" => {
                options.seed_exe = Some(PathBuf::from(value(1)?));
                index += 2;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(options)
}

/// 词法路径归一后限制在仓库根内。
fn within_root(raw: &str, root: &Path) -> Result<PathBuf, String> {
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let normalized = normalize(&candidate);
    let base = normalize(root);
    if normalized == base || normalized.starts_with(format!("{}\\", base.display())) {
        Ok(normalized)
    } else {
        Err(format!("路径越界（必须在 {} 内）：{raw}", base.display()))
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            other => result.push(other.as_os_str()),
        }
    }
    result
}

fn run_capture(exe: &Path, args: &[String]) -> (String, String, Option<i32>) {
    match Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .env("CARGO_TERM_COLOR", "never")
        .env("NO_COLOR", "1")
        .output()
    {
        Ok(output) => (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.code(),
        ),
        Err(err) => (
            String::new(),
            format!("启动 {} 失败：{err}", exe.display()),
            None,
        ),
    }
}

fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil_from_days(days);
    let in_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        in_day / 3_600,
        (in_day % 3_600) / 60,
        in_day % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

fn free_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|err| format!("绑定回环端口失败：{err}"))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|err| format!("读取端口失败：{err}"))
}

fn wait_port(port: u16, deadline: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < deadline {
        if TcpStream::connect_timeout(
            &format!("127.0.0.1:{port}").parse().expect("回环地址"),
            Duration::from_millis(500),
        )
        .is_ok()
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// 回环明文 HTTP GET，返回 2xx 且正文可解析为 JSON 才计成功。
fn http_get_json(port: u16, path: &str) -> Result<Json, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|err| err.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| err.to_string())?;
    let request = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
    let status_ok = head
        .lines()
        .next()
        .is_some_and(|line| line.contains(" 200"));
    if !status_ok {
        return Err(format!(
            "HTTP 非 200：{}",
            head.lines().next().unwrap_or("")
        ));
    }
    json::parse(body).map_err(|err| format!("正文非 JSON：{err}"))
}

fn summarize(samples: &[f64]) -> BTreeMap<String, Json> {
    let mut map = BTreeMap::new();
    if samples.is_empty() {
        map.insert("samples".to_string(), Json::Number("0".to_string()));
        map.insert("measured".to_string(), Json::Bool(false));
        map.insert(
            "reason".to_string(),
            Json::String("零样本（未取得信号）".to_string()),
        );
        return map;
    }
    let mut ordered = samples.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ordered[ordered.len() / 2];
    let p95_index = ((ordered.len() as f64) * 0.95) as usize;
    let p95 = ordered[p95_index.min(ordered.len() - 1)];
    map.insert(
        "samples".to_string(),
        Json::Number(ordered.len().to_string()),
    );
    map.insert("measured".to_string(), Json::Bool(true));
    map.insert(
        "median_mb".to_string(),
        Json::String(format!("{median:.2}")),
    );
    map.insert("p95_mb".to_string(), Json::String(format!("{p95:.2}")));
    map.insert(
        "max_mb".to_string(),
        Json::String(format!("{:.2}", ordered[ordered.len() - 1])),
    );
    map
}

/// 采样器：持有 `sysinfo::System` 与目标 PID，每次 refresh 后读 RSS。
struct Sampler {
    system: sysinfo::System,
    pid: sysinfo::Pid,
    rss_mb: Vec<f64>,
}

impl Sampler {
    fn new(pid: u32) -> Result<Self, String> {
        let system = sysinfo::System::new().map_err(|err| format!("sysinfo 初始化失败：{err}"))?;
        let pid = sysinfo::Pid::from_u32(pid);
        // 先采样一次：极短目标也不能被判零样本。
        let mut sampler = Self {
            system,
            pid,
            rss_mb: Vec::new(),
        };
        sampler.sample();
        Ok(sampler)
    }

    fn sample(&mut self) {
        self.system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[self.pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        if let Some(process) = self.system.process(self.pid) {
            self.rss_mb
                .push(process.memory() as f64 / (1024.0 * 1024.0));
        }
    }

    fn peak(&self) -> f64 {
        self.rss_mb.iter().copied().fold(0.0_f64, f64::max)
    }
}

fn exe_fingerprint(exe: &Path) -> BTreeMap<String, Json> {
    let mut map = BTreeMap::new();
    map.insert("path".to_string(), Json::String(exe.display().to_string()));
    if !exe.is_file() {
        map.insert("exists".to_string(), Json::Bool(false));
        return map;
    }
    map.insert("exists".to_string(), Json::Bool(true));
    let digest = std::fs::read(exe)
        .ok()
        .map(|bytes| {
            use sha2::{Digest, Sha256};
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            let digest = hasher.finalize();
            let mut hex = String::with_capacity(digest.len() * 2);
            for byte in digest {
                hex.push_str(&format!("{byte:02x}"));
            }
            hex
        })
        .unwrap_or_default();
    map.insert("sha256".to_string(), Json::String(digest));
    map.insert(
        "bytes".to_string(),
        Json::Number(
            exe.metadata()
                .map(|meta| meta.len().to_string())
                .unwrap_or_else(|_| "0".to_string()),
        ),
    );
    let (stdout, _, _) = run_capture(exe, &["--version".to_string()]);
    map.insert(
        "version".to_string(),
        Json::String(stdout.trim().to_string()),
    );
    map
}

fn prepare_workspace(exe: &Path, workspace: &Path) -> Result<(), String> {
    std::fs::create_dir_all(workspace).map_err(|err| format!("创建压力工作区失败：{err}"))?;
    let (_, stderr, code) = run_capture(
        exe,
        &[
            "db".to_string(),
            "stats".to_string(),
            "--workspace".to_string(),
            workspace.display().to_string(),
        ],
    );
    if code != Some(0) {
        return Err(format!("db stats 失败：{stderr}"));
    }
    Ok(())
}

fn seed_workspace(
    exe: &Path,
    seed_exe: &Path,
    workspace: &Path,
    events: u64,
) -> Result<(), String> {
    prepare_workspace(exe, workspace)?;
    if !seed_exe.is_file() {
        return Err(SEED_HINT.to_string());
    }
    let tasks = std::cmp::max(events / 10, 100);
    let (_, stderr, code) = run_capture(
        seed_exe,
        &[
            "--workspace".to_string(),
            workspace.display().to_string(),
            "--session".to_string(),
            "S-PRESSURE".to_string(),
            "--events".to_string(),
            events.to_string(),
            "--tasks".to_string(),
            tasks.to_string(),
            "--title".to_string(),
            "memory-pressure 夹具".to_string(),
        ],
    );
    if code != Some(0) {
        return Err(format!("seed_fixture 失败：{stderr}"));
    }
    Ok(())
}

fn spawn_serve(exe: &Path, workspace: &Path, port: u16) -> Result<Child, String> {
    Command::new(exe)
        .args([
            "serve",
            "--web",
            "--tls",
            "off",
            "--bind",
            &format!("127.0.0.1:{port}"),
            "--workspace",
            &workspace.display().to_string(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("启动 serve 失败：{err}"))
}

fn scenario_readers(
    exe: &Path,
    seed_exe: &Path,
    events: u64,
    readers: u64,
    rounds: u64,
) -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert(
        "scenario".to_string(),
        Json::String("serve_concurrent_readers".to_string()),
    );
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let workspace = std::env::temp_dir().join(format!(
        "whcode-pressure-serve-{}-{unique}",
        std::process::id()
    ));
    if let Err(err) = seed_workspace(exe, seed_exe, &workspace, events) {
        let _ = std::fs::remove_dir_all(&workspace);
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String(format!("场景异常：{err}")),
        );
        return result;
    }
    let port = match free_port() {
        Ok(port) => port,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&workspace);
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            return result;
        }
    };
    let mut process = match spawn_serve(exe, &workspace, port) {
        Ok(child) => child,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&workspace);
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            return result;
        }
    };
    if !wait_port(port, Duration::from_secs(20)) {
        let _ = process.kill();
        let _ = process.wait();
        let _ = std::fs::remove_dir_all(&workspace);
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("serve 未在 20 s 内监听端口（未取得信号）".to_string()),
        );
        return result;
    }
    let requests = Arc::new(AtomicU64::new(0));
    let errors = Arc::new(AtomicU64::new(0));
    let mut sampler = match Sampler::new(process.id()) {
        Ok(sampler) => sampler,
        Err(err) => {
            let _ = process.kill();
            let _ = process.wait();
            let _ = std::fs::remove_dir_all(&workspace);
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            return result;
        }
    };
    let mut handles = Vec::new();
    for _ in 0..readers {
        let requests = Arc::clone(&requests);
        let errors = Arc::clone(&errors);
        handles.push(std::thread::spawn(move || {
            for _ in 0..rounds {
                for path in [
                    "/api/sessions",
                    "/api/events?session=S-PRESSURE&after=0",
                    "/api/tasks",
                ] {
                    if http_get_json(port, path).is_ok() {
                        requests.fetch_add(1, Ordering::Relaxed);
                    } else {
                        errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }));
    }
    let mut alive = true;
    while alive {
        sampler.sample();
        alive = handles.iter().any(|handle| !handle.is_finished());
        std::thread::sleep(POLL);
    }
    for handle in handles {
        let _ = handle.join();
    }
    let peak = sampler.peak();
    let _ = process.kill();
    let _ = process.wait();
    let _ = std::fs::remove_dir_all(&workspace);

    result.extend(summarize(&sampler.rss_mb));
    result.insert(
        "fixture".to_string(),
        Json::Object(
            [
                ("events".to_string(), Json::Number(events.to_string())),
                (
                    "tasks".to_string(),
                    Json::Number(std::cmp::max(events / 10, 100).to_string()),
                ),
            ]
            .into_iter()
            .collect(),
        ),
    );
    result.insert("readers".to_string(), Json::Number(readers.to_string()));
    result.insert("rounds".to_string(), Json::Number(rounds.to_string()));
    result.insert(
        "requests".to_string(),
        Json::Number(requests.load(Ordering::Relaxed).to_string()),
    );
    result.insert(
        "errors".to_string(),
        Json::Number(errors.load(Ordering::Relaxed).to_string()),
    );
    result.insert(
        "peak_working_set_mb".to_string(),
        Json::String(format!("{peak:.2}")),
    );
    result.insert("budget_mb".to_string(), Json::Null);
    result.insert("verdict".to_string(), Json::String("recorded".to_string()));
    result.insert(
        "method".to_string(),
        Json::String(
            "serve --web --tls off；并发读 sessions/events/tasks；sysinfo 50 ms 轮询采样；无冻结预算，只记录"
                .to_string(),
        ),
    );
    result
}

fn scenario_bench(exe: &Path, root: &Path, events: u64, repeat: u64) -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert(
        "scenario".to_string(),
        Json::String("bench_write".to_string()),
    );
    let out = root.join("local").join("memory-pressure-baseline.json");
    let _ = std::fs::create_dir_all(out.parent().unwrap_or(root));
    let mut process = match Command::new(exe)
        .args([
            "bench",
            "baseline",
            "--out",
            &out.display().to_string(),
            "--events",
            &events.to_string(),
            "--repeat",
            &repeat.to_string(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            return result;
        }
    };
    let mut sampler = match Sampler::new(process.id()) {
        Ok(sampler) => sampler,
        Err(err) => {
            let _ = process.kill();
            let _ = process.wait();
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            return result;
        }
    };
    let exited = loop {
        match process.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {
                sampler.sample();
                std::thread::sleep(POLL);
            }
            Err(_) => {
                let _ = process.kill();
                break None;
            }
        }
    };
    let peak = sampler.peak();
    result.extend(summarize(&sampler.rss_mb));
    result.insert(
        "fixture".to_string(),
        Json::Object(
            [
                ("events".to_string(), Json::Number(events.to_string())),
                ("repeat".to_string(), Json::Number(repeat.to_string())),
            ]
            .into_iter()
            .collect(),
        ),
    );
    result.insert(
        "exit_code".to_string(),
        exited.map_or(Json::Null, |code| Json::Number(code.to_string())),
    );
    result.insert(
        "report".to_string(),
        if out.is_file() {
            Json::String(out.display().to_string())
        } else {
            Json::Null
        },
    );
    result.insert(
        "peak_working_set_mb".to_string(),
        Json::String(format!("{peak:.2}")),
    );
    result.insert("budget_mb".to_string(), Json::Null);
    result.insert("verdict".to_string(), Json::String("recorded".to_string()));
    result.insert(
        "method".to_string(),
        Json::String(
            "whcode bench baseline（固定夹具、192MB 缓冲上限、release）；sysinfo 50 ms 轮询采样；无冻结预算，只记录"
                .to_string(),
        ),
    );
    result
}

/// 门禁入口：两场景均有信号 0；任一零样本 1；参数／平台不支持 1—2。
///
/// # Errors
///
/// 参数非法或报告写盘失败时返回错误文本。
pub fn gate_measure_memory_pressure(root: &Path, args: &[String]) -> Result<i32, String> {
    let options = match parse_options(root, args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return Ok(2);
        }
    };
    if options.events == 0 || options.repeat == 0 || options.readers == 0 || options.rounds == 0 {
        println!("FAIL: 所有规模参数必须大于 0（没有样本无法记录）");
        return Ok(1);
    }
    if std::env::consts::OS != "windows" {
        println!("FAIL: 本通道的采样按 Windows 验收口径实现；当前平台未测得信号");
        return Ok(1);
    }
    let exe = options
        .exe
        .clone()
        .unwrap_or_else(|| root.join("target").join("release").join("whcode.exe"));
    let seed_exe = options
        .seed_exe
        .clone()
        .unwrap_or_else(|| root.join("target").join("release").join("seed_fixture.exe"));
    if !options.skip_build && options.exe.is_none() {
        println!("构建 release（whcode-bin＋seed_fixture）…");
        let Some(cargo) = locate_cargo() else {
            eprintln!("<未取得证据：cargo 不在 PATH 与已知路径；无法构建 release>");
            return Ok(2);
        };
        let (_, stderr, code) = run_capture(
            &cargo,
            &[
                "build".to_string(),
                "--locked".to_string(),
                "--release".to_string(),
                "-p".to_string(),
                "whcode-bin".to_string(),
                "-p".to_string(),
                "whcode-store".to_string(),
                "--bins".to_string(),
            ],
        );
        if code != Some(0) {
            eprintln!("release 构建失败：{stderr}");
            return Ok(2);
        }
    }

    let (os_version, _, os_platform) = super::run_baseline::os_version_fields();
    let mut report = BTreeMap::new();
    report.insert(
        "channel".to_string(),
        Json::String("memory-pressure".to_string()),
    );
    report.insert(
        "requirement".to_string(),
        Json::String("FR-792".to_string()),
    );
    report.insert("adr".to_string(), Json::String("ADR-025".to_string()));
    report.insert("verdict".to_string(), Json::String("recorded".to_string()));
    report.insert("budget_mb".to_string(), Json::Null);
    report.insert("utc".to_string(), Json::String(utc_now()));
    report.insert(
        "os".to_string(),
        Json::String(std::env::consts::OS.to_string()),
    );
    report.insert("python".to_string(), Json::Null);
    report.insert(
        "tool".to_string(),
        Json::String("whcode-xtask measure-memory-pressure（T457 迁 Rust）".to_string()),
    );
    report.insert("exe".to_string(), Json::Object(exe_fingerprint(&exe)));
    report.insert("poll_seconds".to_string(), Json::String("0.05".to_string()));
    report.insert(
        "machine".to_string(),
        Json::String(super::run_baseline::machine_name()),
    );
    report.insert("platform".to_string(), Json::String(os_platform));
    report.insert("os_version".to_string(), Json::String(os_version));

    println!("场景 1/2：并发读者（serve）…");
    let readers = scenario_readers(
        &exe,
        &seed_exe,
        options.events,
        options.readers,
        options.rounds,
    );
    println!("场景 2/2：写入压力（bench baseline）…");
    let bench = scenario_bench(&exe, root, options.events, options.repeat);

    let measured_count = [&readers, &bench]
        .iter()
        .filter(|scenario| matches!(scenario.get("measured"), Some(Json::Bool(true))))
        .count();
    let scenarios = Json::Array(vec![Json::Object(readers), Json::Object(bench)]);
    report.insert("scenarios".to_string(), scenarios);
    report.insert(
        "measured_scenarios".to_string(),
        Json::Number(measured_count.to_string()),
    );
    let rendered = format!("{}\n", json::to_pretty(&Json::Object(report)));
    if let Some(parent) = options.out.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("创建报告目录失败：{err}"))?;
    }
    let mut file =
        std::fs::File::create(&options.out).map_err(|err| format!("写报告失败：{err}"))?;
    file.write_all(rendered.as_bytes())
        .map_err(|err| format!("写报告失败：{err}"))?;

    let parsed = json::parse(&rendered).map_err(|err| format!("报告回读失败：{err}"))?;
    println!();
    println!("报告：{}", options.out.display());
    if let Some(items) = parsed.get("scenarios").and_then(Json::as_array) {
        for scenario in items {
            let name = scenario
                .get("scenario")
                .and_then(Json::as_str)
                .unwrap_or("unknown");
            if scenario.get("measured") != Some(&Json::Bool(true)) {
                println!(
                    "  {name}: 未取得信号（{}）",
                    scenario
                        .get("reason")
                        .and_then(Json::as_str)
                        .unwrap_or("原因未记录")
                );
                continue;
            }
            println!(
                "  {name}: 中位 {} MB／p95 {} MB／峰值 {} MB（{} 样本；只记录不判定）",
                scenario
                    .get("median_mb")
                    .and_then(Json::as_str)
                    .unwrap_or("null"),
                scenario
                    .get("p95_mb")
                    .and_then(Json::as_str)
                    .unwrap_or("null"),
                scenario
                    .get("max_mb")
                    .and_then(Json::as_str)
                    .unwrap_or("null"),
                scenario
                    .get("samples")
                    .map_or("0".to_string(), |value| match value {
                        Json::Number(text) => text.clone(),
                        _ => "0".to_string(),
                    })
            );
        }
    }
    if measured_count != 2 {
        println!("FAIL: 有场景未取得信号（不得记为通过）");
        return Ok(1);
    }
    println!("RECORDED: 压力通道记录完成（无冻结预算，不作达标结论）");
    Ok(0)
}

fn locate_cargo() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for candidate in [directory.join("cargo"), directory.join("cargo.exe")] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let candidate = PathBuf::from(home)
        .join(".cargo")
        .join("bin")
        .join("cargo.exe");
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_defaults_and_validation() {
        let root = Path::new("D:/WHCode");
        let options = parse_options(root, &[]).expect("默认");
        assert_eq!(options.events, 20_000);
        assert_eq!(options.readers, 4);
        assert!(!options.skip_build);
        assert!(parse_options(root, &["--events".to_string(), "0".to_string()]).is_ok());
        assert!(parse_options(root, &["--events".to_string()]).is_err());
        assert!(parse_options(root, &["--bogus".to_string()]).is_err());
    }

    #[test]
    fn summarize_reports_median_p95_and_zero_samples() {
        let summary = summarize(&[3.0, 1.0, 2.0]);
        assert_eq!(
            summary.get("samples").and_then(|v| match v {
                Json::Number(text) => Some(text.clone()),
                _ => None,
            }),
            Some("3".to_string())
        );
        assert_eq!(
            summary.get("median_mb").and_then(Json::as_str),
            Some("2.00")
        );
        let zero = summarize(&[]);
        assert_eq!(zero.get("measured"), Some(&Json::Bool(false)));
        assert!(zero.get("reason").and_then(Json::as_str).is_some());
    }

    #[test]
    fn path_scope_rejects_escape() {
        let root = Path::new("D:/WHCode");
        assert!(within_root("artifacts/x.json", root).is_ok());
        assert!(within_root("../evil.json", root).is_err());
    }

    #[test]
    fn utc_shape_is_iso_z() {
        let stamp = utc_now();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
    }
}
