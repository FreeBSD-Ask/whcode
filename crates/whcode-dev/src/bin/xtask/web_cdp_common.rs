//! Web CDP 检查共享设施（T457／FR-618，2026-12-15）：serve 生命周期、就绪探测、
//! 浏览器启动、按键注入与 JS 求值。
//!
//! 仅 `web-cdp` 特性编译；浏览器与 serve 进程只作测试资产，不进入产品运行期。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chromiumoxide::Page;
use serde_json::Value;

/// serve 子进程与其临时工作区；`Drop` 时终止并清理。
pub(crate) struct ServeGuard {
    child: Child,
    workspace: PathBuf,
    base: String,
}

impl ServeGuard {
    /// 以明文回环启动 `serve --web`（布局/键盘检查不涉 TLS 语义）。
    ///
    /// # Errors
    ///
    /// 临时工作区创建失败或进程启动失败时返回错误文本。
    pub(crate) fn start(exe: &Path) -> Result<Self, String> {
        let workspace = whcode_dev::testing::temp_dir_path("whcode-web-cdp").expect("创建临时目录");
        std::fs::create_dir_all(&workspace)
            .map_err(|err| format!("创建工作区 {} 失败：{err}", workspace.display()))?;
        let port = free_port()?;
        let child = ProcessCommand::new(exe)
            .arg("serve")
            .arg("--web")
            .arg("--tls")
            .arg("off")
            .arg("--bind")
            .arg(format!("127.0.0.1:{port}"))
            .current_dir(&workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("启动 serve 失败：{err}"))?;
        Ok(Self {
            child,
            workspace,
            base: format!("http://127.0.0.1:{port}"),
        })
    }

    /// serve 根地址（`http://127.0.0.1:<port>`）。
    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    /// 轮询根页面直到返回 200。
    ///
    /// # Errors
    ///
    /// 超过时限仍未就绪时返回错误文本。
    pub(crate) fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        wait_http(&self.base, timeout)
    }
}

impl Drop for ServeGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _cleanup = std::fs::remove_dir_all(&self.workspace);
    }
}

/// 启动无头 Chrome 并接管事件循环；`chrome` 为显式可执行路径（缺省走自动探测）。
///
/// # Errors
///
/// 配置构建或浏览器启动失败时返回错误文本。
pub(crate) async fn launch_browser(
    chrome: Option<&Path>,
) -> Result<(chromiumoxide::Browser, tokio::task::JoinHandle<()>), String> {
    use futures_util::StreamExt;

    let mut builder = chromiumoxide::BrowserConfig::builder()
        .new_headless_mode()
        .no_sandbox();
    if let Some(path) = chrome {
        builder = builder.chrome_executable(path);
    }
    let config = builder
        .build()
        .map_err(|err| format!("Chrome 启动配置失败：{err}"))?;
    let (browser, mut handler) = chromiumoxide::Browser::launch(config)
        .await
        .map_err(|err| format!("启动 Chrome 失败：{err}（确认可执行且无其它实例占用）"))?;
    let driver = tokio::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });
    Ok((browser, driver))
}

/// 执行 JS 表达式并返回 JSON 值；表达式返回 JSON 字符串时先解析。
///
/// # Errors
///
/// 表达式执行失败或结果无法转换时返回错误文本。
pub(crate) async fn eval(page: &Page, expression: &str) -> Result<Value, String> {
    let raw = page
        .evaluate_expression(expression)
        .await
        .map_err(|err| format!("执行 JS 失败：{err}"))?;
    match raw.into_value::<Value>() {
        Ok(Value::String(text)) => Ok(serde_json::from_str(&text).unwrap_or(Value::String(text))),
        Ok(value) => Ok(value),
        Err(err) => Err(format!("读取 JS 结果失败：{err}")),
    }
}

/// 派发一次完整按键（keyDown＋keyUp），用于 tablist 键盘导航断言。
///
/// # Errors
///
/// 未知键名或 CDP 派发失败时返回错误文本。
pub(crate) async fn press_key(page: &Page, key: &str) -> Result<(), String> {
    use chromiumoxide::cdp::browser_protocol::input::{
        DispatchKeyEventParams, DispatchKeyEventType,
    };

    let (code, virtual_key) = key_spec(key)?;
    for kind in [DispatchKeyEventType::KeyDown, DispatchKeyEventType::KeyUp] {
        let params = DispatchKeyEventParams::builder()
            .r#type(kind)
            .key(key)
            .code(code)
            .windows_virtual_key_code(virtual_key)
            .native_virtual_key_code(virtual_key)
            .build()
            .map_err(|err| format!("构造按键事件失败：{err}"))?;
        page.execute(params)
            .await
            .map_err(|err| format!("派发按键 {key} 失败：{err}"))?;
    }
    Ok(())
}

/// 按 USB HID 用法取 DOM `code` 与 Windows 虚拟键码。
fn key_spec(key: &str) -> Result<(&'static str, i64), String> {
    match key {
        "ArrowRight" => Ok(("ArrowRight", 39)),
        "ArrowLeft" => Ok(("ArrowLeft", 37)),
        "ArrowUp" => Ok(("ArrowUp", 38)),
        "ArrowDown" => Ok(("ArrowDown", 40)),
        "Home" => Ok(("Home", 36)),
        "End" => Ok(("End", 35)),
        other => Err(format!("未登记的按键：{other}")),
    }
}

/// 视口截图落盘（不用整页捕获：CDP 的 captureBeyondViewport 会改变视口且不恢复，
/// 后续几何断言会落在被改过的布局上）。
///
/// # Errors
///
/// 截图或写文件失败时返回错误文本。
pub(crate) async fn save_screenshot(page: &Page, path: &Path) -> Result<(), String> {
    let params = chromiumoxide::page::ScreenshotParams::builder().build();
    let bytes = page
        .screenshot(params)
        .await
        .map_err(|err| format!("截图失败：{err}"))?;
    let path = path.to_path_buf();
    // 异步上下文中的文件落盘交由阻塞池执行，避免阻塞 CDP 事件循环。
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("创建截图目录失败：{err}"))?;
        }
        std::fs::write(&path, bytes).map_err(|err| format!("写出截图失败：{err}"))
    })
    .await
    .map_err(|err| format!("截图落盘任务失败：{err}"))?
}

/// 轮询 HTTP 直到根页面返回 200（`/api/status` 需 session 参数，不用于就绪探测）。
fn wait_http(base: &str, timeout: Duration) -> Result<(), String> {
    let host = base.trim_start_matches("http://").to_string();
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(mut stream) = TcpStream::connect(host.as_str()) {
            let request = format!("GET / HTTP/1.0\r\nHost: {host}\r\n\r\n");
            if stream.write_all(request.as_bytes()).is_ok() && read_status_200(&mut stream) {
                return Ok(());
            }
        }
        if Instant::now() > deadline {
            return Err("超时未就绪".to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn read_status_200(stream: &mut TcpStream) -> bool {
    let mut buf = [0u8; 512];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => String::from_utf8_lossy(&buf[..n]).contains(" 200 "),
        _ => false,
    }
}

/// 空闲端口（绑定后立即释放，交给 serve 占用）。
fn free_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|err| format!("取空闲端口失败：{err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("读取端口失败：{err}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// 毫秒时间戳，用于临时目录与报告文件名去重。
pub(crate) fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

#[cfg(test)]
mod tests {
    use super::key_spec;

    #[test]
    fn key_spec_maps_arrow_and_home_end() {
        assert_eq!(key_spec("ArrowRight"), Ok(("ArrowRight", 39)));
        assert_eq!(key_spec("ArrowLeft"), Ok(("ArrowLeft", 37)));
        assert_eq!(key_spec("ArrowUp"), Ok(("ArrowUp", 38)));
        assert_eq!(key_spec("ArrowDown"), Ok(("ArrowDown", 40)));
        assert_eq!(key_spec("Home"), Ok(("Home", 36)));
        assert_eq!(key_spec("End"), Ok(("End", 35)));
    }

    #[test]
    fn key_spec_rejects_unregistered_keys() {
        assert!(key_spec("F1").is_err());
        assert!(key_spec("Enter").is_err());
    }
}
