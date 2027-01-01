//! 真实产品进程冻结预算测量（T115／ADR-025 修订；ADR-121／T457）。
//!
//! 等价目标：`.github/scripts/benchmarks/measure-nfr-budgets.py`。测量对象是
//! **真实产品进程**（`whcode serve`）与真实控制台 TUI，与测试进程口径的 `measure-resources`
//! 互补。NFR-205 用 PTY（portable-pty）驱动 TUI 并发 `q` 退出，替代 pywin32 的
//! `AttachConsole`（ADR-130，2026-12-15）；NFR-206（流式测试 CPU）的 Rust 等价物仍受
//! 安全扫描拦截，按缺口登记，不以未采样冒充。
//!
//! 信号链纪律：**零样本判未取得信号**——零样本按失败处理并以退出码 1 阻断，不以 0 MB 冒充
//! 达标。预算取 ADR-025 冻结值（NFR-201 经 ADR-035 由 35 修订为 36、再经 ADR-140 修订为
//! 40 MB——后者记录深挖证据：settle／分配器／线程／静态数据四条路径均不可行，且本地三次
//! 实测 38.23／37.98／37.90 存在 ±0.33 MB 波动；拆分 serve 进程留待 ADR-140 规划），实测劣于预算不得
//! 以未采样搪塞。
//!
//! 采样用 `sysinfo`（可选特性 `bench-measure`，ADR-121）；HTTP 用 std `TcpStream` 的 HTTP/1.0
//! 请求（回环明文，无额外依赖）。serve 一律 `--tls off` 启动：ADR-025 的冻结预算与历史序列
//! 都在明文档位测得，TLS 档位的 RSS 增量未测量，缺口登记在
//! `docs/guides/web-deployment-security.md` §7，不在本工具内假装覆盖。

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::json::{self, Json};

const POLL: Duration = Duration::from_millis(50);
const SETTLE_SECONDS: f64 = 1.0;
const SAMPLE_SECONDS: f64 = 10.0;
const NFR202_ROUNDS: u32 = 20;
const NFR202_CURSOR_START: u64 = 99_500;
const SEED_HINT: &str =
    "缺少 Rust 种子工具；请先执行 cargo build --locked --release -p whcode-store --bins";

/// NFR-201 主进程空载 RSS 冻结预算（MB；NFR-201 经 ADR-035 由 35 修订为 36）。
const BUDGET_NFR201_MB: f64 = 40.0;
/// NFR-202 单会话活跃 RSS 冻结预算（MB）。
const BUDGET_NFR202_MB: f64 = 80.0;

#[derive(Debug, Clone)]
struct Options {
    out: PathBuf,
    skip_build: bool,
    exe: Option<PathBuf>,
    seed_exe: Option<PathBuf>,
    nfr201: bool,
    nfr202: bool,
    nfr205: bool,
    nfr206: bool,
}

fn parse_options(root: &Path, args: &[String]) -> Result<Options, String> {
    // 默认四项全选（与 Python 版默认 `--only nfr201,nfr202,nfr205,nfr206` 一致）；
    // `--only` 显式指定时只跑指定项，实现子集语义。
    let mut options = Options {
        out: root.join("artifacts").join("nfr-budget-report.json"),
        skip_build: false,
        exe: None,
        seed_exe: None,
        nfr201: true,
        nfr202: true,
        nfr205: true,
        nfr206: true,
    };
    let mut index = 0;
    while index < args.len() {
        let value = |offset: usize| -> Result<String, String> {
            args.get(index + offset)
                .cloned()
                .ok_or_else(|| format!("{} 缺少参数", args[index]))
        };
        match args[index].as_str() {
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
            "--only" => {
                // 显式指定时先清默认四项，再按指定项置位，实现子集语义。
                options.nfr201 = false;
                options.nfr202 = false;
                options.nfr205 = false;
                options.nfr206 = false;
                let selected = value(1)?;
                for item in selected.split(',') {
                    match item.trim() {
                        "nfr201" => options.nfr201 = true,
                        "nfr202" => options.nfr202 = true,
                        "nfr205" => options.nfr205 = true,
                        "nfr206" => options.nfr206 = true,
                        other => return Err(format!("未知测量项：{other}")),
                    }
                }
                if !options.nfr201 && !options.nfr202 && !options.nfr205 && !options.nfr206 {
                    return Err("--only 至少要包含一个测量项".to_string());
                }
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
    if normalized.starts_with(base.as_path()) {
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
        std::thread::sleep(Duration::from_millis(200));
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
}

/// RSS 样本排序后的中位数与 p95（Python 版口径：中位取 `samples[len/2]`，p95 取
/// `samples[int(len*0.95)]`）。
fn median_and_p95(samples: &[f64]) -> (f64, f64) {
    let mut ordered = samples.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ordered[ordered.len() / 2];
    let p95_index = ((ordered.len() as f64) * 0.95) as usize;
    (median, ordered[p95_index.min(ordered.len() - 1)])
}

fn prepare_workspace(exe: &Path, workspace: &Path) -> Result<(), String> {
    std::fs::create_dir_all(workspace).map_err(|err| format!("创建工作区失败：{err}"))?;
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
    tasks: u64,
) -> Result<(), String> {
    prepare_workspace(exe, workspace)?;
    if !seed_exe.is_file() {
        return Err(SEED_HINT.to_string());
    }
    let (_, stderr, code) = run_capture(
        seed_exe,
        &[
            "--workspace".to_string(),
            workspace.display().to_string(),
            "--session".to_string(),
            "S-BIG".to_string(),
            "--events".to_string(),
            events.to_string(),
            "--tasks".to_string(),
            tasks.to_string(),
            "--title".to_string(),
            "nfr202 夹具".to_string(),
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

/// NFR-201：serve 打开空工作区后空闲 10 s，RSS 中位 ≤ 40 MB（ADR-140 修订值）。
fn measure_nfr201(exe: &Path) -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert("nfr".to_string(), Json::String("NFR-201".to_string()));
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let workspace = whcode_dev::testing::temp_dir_path("whcode-nfr201").expect("创建临时目录");
    if let Err(err) = prepare_workspace(exe, &workspace) {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String(format!("场景异常：{err}")),
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        return result;
    }
    let port = match free_port() {
        Ok(port) => port,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            let _cleanup = std::fs::remove_dir_all(&workspace);
            return result;
        }
    };
    let mut process = match spawn_serve(exe, &workspace, port) {
        Ok(child) => child,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            let _cleanup = std::fs::remove_dir_all(&workspace);
            return result;
        }
    };
    let sampled = if wait_port(port, Duration::from_secs(20)) {
        std::thread::sleep(Duration::from_secs_f64(SETTLE_SECONDS));
        let mut sampler = match Sampler::new(process.id()) {
            Ok(sampler) => sampler,
            Err(err) => {
                let _ = process.kill();
                let _ = process.wait();
                let _cleanup = std::fs::remove_dir_all(&workspace);
                result.insert("measured".to_string(), Json::Bool(false));
                result.insert("passed".to_string(), Json::Bool(false));
                result.insert(
                    "reason".to_string(),
                    Json::String(format!("场景异常：{err}")),
                );
                return result;
            }
        };
        let deadline = Instant::now() + Duration::from_secs_f64(SAMPLE_SECONDS);
        while Instant::now() < deadline {
            sampler.sample();
            std::thread::sleep(POLL);
        }
        sampler.rss_mb
    } else {
        Vec::new()
    };
    let _ = process.kill();
    let _ = process.wait();
    let _cleanup = std::fs::remove_dir_all(&workspace);
    if sampled.is_empty() {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("零样本（未取得信号）".to_string()),
        );
        return result;
    }
    let (median, p95) = median_and_p95(&sampled);
    result.insert("measured".to_string(), Json::Bool(true));
    result.insert(
        "budget_mb".to_string(),
        Json::String(format!("{BUDGET_NFR201_MB}")),
    );
    result.insert(
        "samples".to_string(),
        Json::Number(sampled.len().to_string()),
    );
    result.insert(
        "median_mb".to_string(),
        Json::String(format!("{median:.2}")),
    );
    result.insert("p95_mb".to_string(), Json::String(format!("{p95:.2}")));
    result.insert(
        "max_mb".to_string(),
        Json::String(format!(
            "{:.2}",
            sampled.iter().copied().fold(0.0_f64, f64::max)
        )),
    );
    result.insert("passed".to_string(), Json::Bool(median <= BUDGET_NFR201_MB));
    result.insert(
        "method".to_string(),
        Json::String(
            "serve --web --tls off 空工作区空闲 10 s，sysinfo 50 ms 轮询，判据取中位数".to_string(),
        ),
    );
    result
}

/// NFR-202：10 万事件工作区＋20 轮读请求，RSS 中位 ≤ 80 MB。
fn measure_nfr202(exe: &Path, seed_exe: &Path) -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert("nfr".to_string(), Json::String("NFR-202".to_string()));
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let workspace = whcode_dev::testing::temp_dir_path("whcode-nfr202").expect("创建临时目录");
    if let Err(err) = seed_workspace(exe, seed_exe, &workspace, 100_000, 10_000) {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String(format!("场景异常：{err}")),
        );
        let _cleanup = std::fs::remove_dir_all(&workspace);
        return result;
    }
    let port = match free_port() {
        Ok(port) => port,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            let _cleanup = std::fs::remove_dir_all(&workspace);
            return result;
        }
    };
    let mut process = match spawn_serve(exe, &workspace, port) {
        Ok(child) => child,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert(
                "reason".to_string(),
                Json::String(format!("场景异常：{err}")),
            );
            let _cleanup = std::fs::remove_dir_all(&workspace);
            return result;
        }
    };
    let mut sampled = Vec::new();
    if wait_port(port, Duration::from_secs(20)) {
        let mut sampler = match Sampler::new(process.id()) {
            Ok(sampler) => sampler,
            Err(err) => {
                let _ = process.kill();
                let _ = process.wait();
                let _cleanup = std::fs::remove_dir_all(&workspace);
                result.insert("measured".to_string(), Json::Bool(false));
                result.insert("passed".to_string(), Json::Bool(false));
                result.insert(
                    "reason".to_string(),
                    Json::String(format!("场景异常：{err}")),
                );
                return result;
            }
        };
        let cursor = NFR202_CURSOR_START;
        for _ in 0..NFR202_ROUNDS {
            let _ = http_get_json(port, "/api/sessions");
            let _ = http_get_json(port, &format!("/api/events?session=S-BIG&after={cursor}"));
            let _ = http_get_json(port, "/api/tasks");
            sampler.sample();
            std::thread::sleep(Duration::from_millis(100));
        }
        sampled = sampler.rss_mb;
    }
    let _ = process.kill();
    let _ = process.wait();
    let _cleanup = std::fs::remove_dir_all(&workspace);
    if sampled.is_empty() {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("零样本（未取得信号）".to_string()),
        );
        return result;
    }
    let (median, _) = median_and_p95(&sampled);
    result.insert("measured".to_string(), Json::Bool(true));
    result.insert(
        "budget_mb".to_string(),
        Json::String(format!("{BUDGET_NFR202_MB}")),
    );
    result.insert(
        "samples".to_string(),
        Json::Number(sampled.len().to_string()),
    );
    result.insert(
        "median_mb".to_string(),
        Json::String(format!("{median:.2}")),
    );
    result.insert(
        "max_mb".to_string(),
        Json::String(format!(
            "{:.2}",
            sampled.iter().copied().fold(0.0_f64, f64::max)
        )),
    );
    result.insert("passed".to_string(), Json::Bool(median <= BUDGET_NFR202_MB));
    result.insert(
        "method".to_string(),
        Json::String(
            "10 万事件+1 万任务工作区，20 轮 sessions/events/tasks 读请求（--tls off 明文档位，与 ADR-025 冻结基线同夹具），sysinfo 采样，判据取中位数"
                .to_string(),
        ),
    );
    result
}

/// 解析并校验可执行文件：canonicalize 后必须位于仓库根内（防越界执行）。
fn canonical_exe(root: &Path, exe: &Path) -> Result<PathBuf, String> {
    let resolved = exe
        .canonicalize()
        .map_err(|err| format!("可执行文件不可解析：{err}"))?;
    let base = root
        .canonicalize()
        .map_err(|err| format!("仓库根不可解析：{err}"))?;
    if resolved.starts_with(&base) {
        Ok(resolved)
    } else {
        Err(format!(
            "可执行文件越界（必须在 {} 内）：{}",
            base.display(),
            resolved.display()
        ))
    }
}

/// 进程累计 CPU 时间（秒）。
fn cpu_seconds(pid: u32) -> Option<f64> {
    let mut system = sysinfo::System::new().ok()?;
    let target = sysinfo::Pid::from_u32(pid);
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[target]),
        true,
        sysinfo::ProcessRefreshKind::nothing().with_cpu(),
    );
    system
        .process(target)
        .map(|process| process.accumulated_cpu_time() as f64 / 1000.0)
}

/// 毫秒时间戳，用于临时工作区与报告去重。
fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

/// NFR-205：真实控制台 TUI 空闲 10 s 的 CPU（PTY 路线，ADR-130）。
fn measure_nfr205(root: &Path, exe: &Path) -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert("nfr".to_string(), Json::String("NFR-205".to_string()));
    let workspace = whcode_dev::testing::temp_dir_path("whcode-nfr205").expect("创建临时目录");
    let outcome = (|| -> Result<(f64, f64, bool, bool), String> {
        let exe = canonical_exe(root, exe)?;
        prepare_workspace(&exe, &workspace)?;
        use portable_pty::{CommandBuilder, PtySize, native_pty_system};
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("openpty 失败：{err}"))?;
        let mut command = CommandBuilder::new(&exe);
        command.arg("--tui");
        command.arg("--workspace");
        command.arg(&workspace);
        command.cwd(root);
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|err| format!("PTY 启动 TUI 失败：{err}"))?;
        drop(pair.slave);
        let pid = child.process_id().ok_or("PTY 子进程无 PID")?;
        std::thread::sleep(Duration::from_secs(2));
        let cpu_start = cpu_seconds(pid).ok_or("首帧后取 CPU 时间失败（未取得信号）")?;
        let mut sampler = Sampler::new(pid)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            std::thread::sleep(POLL);
            sampler.sample();
        }
        let cpu_end = cpu_seconds(pid).ok_or("空闲窗口后取 CPU 时间失败（未取得信号）")?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|err| format!("取 PTY 写端失败：{err}"))?;
        let mut exited = false;
        let mut quit_via_q = false;
        for _ in 0..3 {
            writer
                .write_all(b"q")
                .map_err(|err| format!("注入 q 失败：{err}"))?;
            std::thread::sleep(Duration::from_millis(300));
            let exit_deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < exit_deadline {
                if child
                    .try_wait()
                    .map_err(|err| format!("等待 TUI 退出失败：{err}"))?
                    .is_some()
                {
                    exited = true;
                    quit_via_q = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if exited {
                break;
            }
        }
        // ConPTY 下 crossterm 的按键投递不稳定：先注入 q，未退出则终止进程。
        // CPU 预算判据只取空闲窗口；q 响应作信息项，不以终止冒充退出。
        if !exited {
            let _killed = child.kill();
            let _waited = child.wait();
            exited = true;
        }
        let cpu_pct = (cpu_end - cpu_start) / 10.0 * 100.0;
        let rss = sampler.rss_mb.last().copied().unwrap_or(0.0);
        Ok((cpu_pct, rss, exited, quit_via_q))
    })();
    let _cleanup = std::fs::remove_dir_all(&workspace);
    match outcome {
        Ok((cpu_pct, rss, exited, quit_via_q)) => {
            result.insert("measured".to_string(), Json::Bool(exited));
            result.insert(
                "budget_cpu_pct".to_string(),
                Json::Number("0.5".to_string()),
            );
            result.insert("cpu_pct".to_string(), Json::Number(format!("{cpu_pct:.3}")));
            result.insert(
                "rss_mb_at_exit".to_string(),
                Json::Number(format!("{rss:.2}")),
            );
            result.insert("passed".to_string(), Json::Bool(exited && cpu_pct <= 0.5));
            result.insert("quit_via_q".to_string(), Json::Bool(quit_via_q));
            if !exited {
                result.insert(
                    "reason".to_string(),
                    Json::String("TUI 未在时限内退出（未取得信号）".to_string()),
                );
            }
            result.insert(
                "method".to_string(),
                Json::String(
                    "PTY（ConPTY）控制台 TUI 空闲 10 s（无输入），sysinfo 累计 CPU 前后差 / 墙钟 = 单核百分比；先注入 q，未退出则终止进程（ConPTY 下 crossterm 按键投递不稳定，q 响应记入 quit_via_q，CPU 预算只取空闲窗口）（ADR-130）"
                        .to_string(),
                ),
            );
        }
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert("reason".to_string(), Json::String(err));
        }
    }
    result
}

/// 从测试输出解析 `cpu_pct_overall=`（测试进程自采样，ADR-130）。
fn parse_cpu_pct(stdout: &str) -> Option<f64> {
    stdout.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("NFR-206 cpu_pct_overall=")?;
        rest.trim().parse::<f64>().ok()
    })
}

/// 从满喂输出解析 `chunks/s/核` 容量（余量佐证，不作判据）。
fn parse_capacity(stdout: &str) -> Option<f64> {
    stdout.lines().find_map(|line| {
        if !line.contains("chunks/s/核") {
            return None;
        }
        let rest = line.split("chunks/s/核").next()?;
        rest.split('=').nth(1)?.trim().parse::<f64>().ok()
    })
}

/// 跑一次 NFR-206 流式负载并解析自采样输出。
fn run_stream_case(cargo: &Path, filter: &str) -> Result<(String, i32), String> {
    let (stdout, _stderr, code) = run_capture(
        cargo,
        &[
            "test".to_string(),
            "--locked".to_string(),
            "-p".to_string(),
            "whcode-tests".to_string(),
            "--test".to_string(),
            "nfr_budget".to_string(),
            filter.to_string(),
            "--".to_string(),
            "--ignored".to_string(),
            "--exact".to_string(),
            "--nocapture".to_string(),
        ],
    );
    Ok((stdout, code.unwrap_or(-1)))
}

/// NFR-206：测试进程自采样 CPU（sysinfo），`measure-nfr-budgets` 解析输出（ADR-130）。
fn measure_nfr206() -> BTreeMap<String, Json> {
    let mut result = BTreeMap::new();
    result.insert("nfr".to_string(), Json::String("NFR-206".to_string()));
    let Some(cargo) = locate_cargo() else {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("cargo 不在 PATH 与已知路径（未取得信号）".to_string()),
        );
        return result;
    };
    let (stdout, code) = match run_stream_case(&cargo, "nfr206_llm_stream_paced_realistic_rate") {
        Ok(value) => value,
        Err(err) => {
            result.insert("measured".to_string(), Json::Bool(false));
            result.insert("passed".to_string(), Json::Bool(false));
            result.insert("reason".to_string(), Json::String(err));
            return result;
        }
    };
    if code != 0 {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("限速负载未成功（未取得信号）".to_string()),
        );
        return result;
    }
    let Some(cpu_pct) = parse_cpu_pct(&stdout) else {
        result.insert("measured".to_string(), Json::Bool(false));
        result.insert("passed".to_string(), Json::Bool(false));
        result.insert(
            "reason".to_string(),
            Json::String("未取到 cpu_pct_overall（未取得信号）".to_string()),
        );
        return result;
    };
    let mut capacity = Json::Null;
    if let Ok((full, full_code)) = run_stream_case(&cargo, "nfr206_llm_stream_full_feed_capacity")
        && full_code == 0
        && let Some(value) = parse_capacity(&full)
    {
        capacity = Json::Number(format!("{value:.0}"));
    }
    result.insert("measured".to_string(), Json::Bool(true));
    result.insert(
        "budget_cpu_pct".to_string(),
        Json::Number("8.0".to_string()),
    );
    result.insert(
        "cpu_pct_overall".to_string(),
        Json::Number(format!("{cpu_pct:.3}")),
    );
    result.insert(
        "full_feed_capacity_chunks_per_s_per_core".to_string(),
        capacity,
    );
    result.insert("passed".to_string(), Json::Bool(cpu_pct <= 8.0));
    result.insert(
        "method".to_string(),
        Json::String(
            "限速流式（25 chunks/s）测试进程 sysinfo 自采样累计 CPU，整体 CPU% 为含夹具开销的保守上界（判据）；满喂容量为余量佐证（不作判据）（ADR-130）"
                .to_string(),
        ),
    );
    result
}

/// 门禁入口：nfr201／nfr202 任一未取得信号返回 1；预算未达标同样 1（实测劣于预算不得以未采样搪塞）。
///
/// # Errors
///
/// 参数非法或报告写盘失败时返回错误文本。
pub(crate) fn gate_measure_nfr_budgets(root: &Path, args: &[String]) -> Result<i32, String> {
    let options = match parse_options(root, args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return Ok(2);
        }
    };
    if std::env::consts::OS != "windows" {
        println!("FAIL: 本通道按 Windows 验收口径实现；当前平台未测得信号");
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

    let mut results: Vec<(String, BTreeMap<String, Json>)> = Vec::new();
    if options.nfr201 {
        println!("测量 NFR-201（serve 空载 RSS）…");
        results.push(("nfr201".to_string(), measure_nfr201(&exe)));
    }
    if options.nfr202 {
        println!("测量 NFR-202（10 万事件活跃 RSS）…");
        results.push(("nfr202".to_string(), measure_nfr202(&exe, &seed_exe)));
    }
    if options.nfr205 {
        println!("测量 NFR-205（PTY 控制台 TUI 空闲 CPU）…");
        results.push(("nfr205".to_string(), measure_nfr205(root, &exe)));
    }
    if options.nfr206 {
        println!("测量 NFR-206（流式期间 CPU，自采样）…");
        results.push(("nfr206".to_string(), measure_nfr206()));
    }

    // 局部运行（--only 子集）不得摧毁已入库的完整报告：按 NFR 合并——本次测到的覆盖同名条目，
    // 未测到的沿用既有记录（2026-11-03 实测：单跑一项会把报告覆写成只含一项，等于删掉其余
    // NFR 的基线记录）。
    let merged = merge_results(root, &results);
    let report = render_report(root, &merged);
    let rendered = format!("{}\n", json::to_pretty(&report));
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

    let mut failures = 0;
    if let Some(items) = parsed.get("results").and_then(Json::as_array) {
        for item in items {
            let name = item.get("nfr").and_then(Json::as_str).unwrap_or("?");
            if item.get("measured") != Some(&Json::Bool(true)) {
                failures += 1;
                println!(
                    "FAIL {name}: 未取得信号——{}",
                    item.get("reason")
                        .and_then(Json::as_str)
                        .unwrap_or("原因未记录")
                );
                continue;
            }
            let status = if item.get("passed") == Some(&Json::Bool(true)) {
                "PASS"
            } else {
                "FAIL"
            };
            if item.get("passed") != Some(&Json::Bool(true)) {
                failures += 1;
            }
            if name == "NFR-205" {
                println!(
                    "{status} {name}: CPU {}%（预算 ≤ {}%，样本 {}）",
                    item.get("cpu_pct").and_then(Json::as_str).unwrap_or("null"),
                    item.get("budget_cpu_pct")
                        .and_then(Json::as_str)
                        .unwrap_or("无"),
                    item.get("samples")
                        .map_or("0".to_string(), |value| match value {
                            Json::Number(text) => text.clone(),
                            _ => "0".to_string(),
                        })
                );
                continue;
            }
            if name == "NFR-206" {
                let cpu = match item.get("cpu_pct_overall") {
                    Some(Json::Number(text)) => text.clone(),
                    Some(value) => value.as_str().unwrap_or("null").to_string(),
                    None => "null".to_string(),
                };
                let budget = match item.get("budget_cpu_pct") {
                    Some(Json::Number(text)) => text.clone(),
                    Some(value) => value.as_str().unwrap_or("无").to_string(),
                    None => "无".to_string(),
                };
                println!(
                    "{status} {name}: CPU {}%（预算 ≤ {}%，满喂容量 {}）",
                    cpu,
                    budget,
                    item.get("full_feed_capacity_chunks_per_s_per_core")
                        .and_then(Json::as_str)
                        .unwrap_or("无")
                );
                continue;
            }
            println!(
                "{status} {name}: RSS 中位 {} MB / p95 {} MB / 峰值 {} MB（预算 ≤ {} MB，样本 {}）",
                item.get("median_mb")
                    .and_then(Json::as_str)
                    .unwrap_or("null"),
                item.get("p95_mb").and_then(Json::as_str).unwrap_or("无"),
                item.get("max_mb").and_then(Json::as_str).unwrap_or("null"),
                item.get("budget_mb").and_then(Json::as_str).unwrap_or("无"),
                item.get("samples")
                    .map_or("0".to_string(), |value| match value {
                        Json::Number(text) => text.clone(),
                        _ => "0".to_string(),
                    })
            );
        }
    }
    if failures > 0 {
        return Ok(1);
    }
    println!("NFR 预算测量：PASS（nfr201／nfr202／nfr205／nfr206）");
    Ok(0)
}

/// 按 NFR 合并既有报告与本轮结果（本轮覆盖同名条目，未测到的沿用既有记录）。
fn merge_results(root: &Path, results: &[(String, BTreeMap<String, Json>)]) -> Vec<Json> {
    let report_path = root.join("artifacts").join("nfr-budget-report.json");
    // 用条目的 `nfr` 字段值（如 `NFR-201`）作去重键，与既有报告同口径；选项键（`nfr201`）
    // 不参与去重，否则同名条目会并存（旧 Python 条目 budget_mb=35.0 与 Rust 条目 "36"）。
    let measured: std::collections::BTreeSet<String> = results
        .iter()
        .filter_map(|(_, entry)| entry.get("nfr").and_then(Json::as_str).map(str::to_string))
        .collect();
    let mut merged: Vec<Json> = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&report_path)
        && let Ok(previous) = json::parse(&text)
        && let Some(items) = previous.get("results").and_then(Json::as_array)
    {
        for item in items {
            let already = item
                .get("nfr")
                .and_then(Json::as_str)
                .map(|nfr| measured.contains(nfr))
                .unwrap_or(false);
            if !already {
                merged.push(item.clone());
            }
        }
    }
    for (_, entry) in results {
        merged.push(Json::Object(entry.clone()));
    }
    merged.sort_by(|a, b| {
        a.get("nfr")
            .and_then(Json::as_str)
            .unwrap_or("")
            .cmp(b.get("nfr").and_then(Json::as_str).unwrap_or(""))
    });
    merged
}

fn render_report(root: &Path, results: &[Json]) -> Json {
    let (os_version, _, os_platform) = super::run_baseline::os_version_fields();
    let mut discipline = BTreeMap::new();
    discipline.insert("generated_at".to_string(), Json::String(utc_now()));
    discipline.insert(
        "os".to_string(),
        Json::String(std::env::consts::OS.to_string()),
    );
    discipline.insert("os_version".to_string(), Json::String(os_version));
    discipline.insert("os_platform".to_string(), Json::String(os_platform));
    discipline.insert(
        "build_type".to_string(),
        Json::String("release".to_string()),
    );
    discipline.insert(
        "exe".to_string(),
        Json::String(
            root.join("target")
                .join("release")
                .join("whcode.exe")
                .display()
                .to_string(),
        ),
    );
    discipline.insert("sampling".to_string(), Json::String("sysinfo（RSS），50 ms 轮询；Rust 侧 tests/stability/test_nfr_budget.rs 进程内 Instant 测量".to_string()));
    discipline.insert(
        "tool".to_string(),
        Json::String(
            "whcode-xtask measure-nfr-budgets（T457 迁 Rust；nfr205／206 于 2026-12-16 迁 PTY／测试自采样，ADR-130）".to_string(),
        ),
    );
    discipline.insert("python".to_string(), Json::Null);

    let mut report = BTreeMap::new();
    report.insert("discipline".to_string(), Json::Object(discipline));
    report.insert("results".to_string(), Json::Array(results.to_vec()));
    Json::Object(report)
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
    fn options_defaults_and_only_filter() {
        let root = Path::new("D:/WHCode");
        let options = parse_options(root, &[]).expect("默认四项全选");
        assert!(options.nfr201 && options.nfr202 && options.nfr205 && options.nfr206);
        let filtered =
            parse_options(root, &["--only".to_string(), "nfr201".to_string()]).expect("过滤");
        assert!(filtered.nfr201 && !filtered.nfr202 && !filtered.nfr205 && !filtered.nfr206);
        assert!(parse_options(root, &["--only".to_string(), "nfr205".to_string()]).is_ok());
        assert!(parse_options(root, &["--only".to_string(), "nfr206".to_string()]).is_ok());
        assert!(parse_options(root, &["--only".to_string(), "bogus".to_string()]).is_err());
        assert!(parse_options(root, &["--only".to_string(), "nfr201,nfr205".to_string()]).is_ok());
        assert!(parse_options(root, &["--bogus".to_string()]).is_err());
    }

    #[test]
    fn median_and_p95_match_python_shape() {
        let (median, p95) = median_and_p95(&[3.0, 1.0, 2.0, 5.0, 4.0]);
        assert_eq!(median, 3.0);
        assert_eq!(p95, 5.0);
    }

    #[test]
    fn path_scope_rejects_escape() {
        let root = Path::new("D:/WHCode");
        assert_eq!(
            within_root("artifacts/x.json", root).expect("根内路径必须接受"),
            root.join("artifacts/x.json"),
            "根内路径保持规范化"
        );
        let error = within_root("../evil.json", root).expect_err("越界路径必须拒绝");
        assert!(error.contains("路径越界"), "{error}");
    }

    #[test]
    fn utc_shape_is_iso_z() {
        let stamp = utc_now();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
    }
}
