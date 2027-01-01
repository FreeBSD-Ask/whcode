//! Web tablist 键盘／RTL／焦点／ARIA 真实浏览器验收（Check 294；迁移自
//! `.github/scripts/web-ui-check.py`，2026-12-15 决策 2）。
//!
//! 与 `web-mobile-check` 同一 CDP 设施（`web_cdp_common`），断言：
//!
//! - 七个 tab 均在，初始恰有一个 `aria-selected="true"` 且 `tabindex="0"`；
//! - ArrowRight／ArrowLeft／ArrowUp／ArrowDown 循环移动，Home／End 到首尾，焦点跟随；
//! - RTL 下 Arrow 方向反转，纵向 tab 顺序不变；
//! - `dir="rtl"` 下两栏侧栏在主区左侧，`dir="ltr"` 对照相反（逻辑属性端到端判定）；
//! - 键盘导航后 `:focus-visible` 可见（outline 非 none）；
//! - 页面加载与交互期间不新增 `setInterval`（`MutationObserver` 仅记信息）。
//!
//! 证据写 `<out>/summary.json`（GO／NO-GO）与两张整页截图；失败返回退出码 1。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chromiumoxide::Page;
use serde_json::{Value, json};

use super::web_cdp_common;

/// 断言收集器：每条记录名称、结论与诊断详情。
struct Checks {
    items: Vec<Value>,
    failed: usize,
}

impl Checks {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            failed: 0,
        }
    }

    fn record(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        if !ok {
            self.failed += 1;
        }
        self.items
            .push(json!({"name": name, "ok": ok, "detail": detail.into()}));
    }
}

/// `web-a11y-check` 子命令入口。
///
/// # Errors
///
/// 参数错误、可执行文件或 Chrome 缺失、serve 未就绪时返回错误文本；断言失败写
/// NO-GO 证据并返回退出码 1。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut exe = root.join("target/debug/whcode.exe");
    let mut out_dir = root.join("artifacts/web-ui-ci");
    let mut chrome: Option<String> = None;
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
            "--chrome" => {
                index += 1;
                chrome = args.get(index).cloned();
            }
            other => return Err(format!("未知参数：{other}（可用 --exe/--out/--chrome）")),
        }
        index += 1;
    }
    if !exe.is_file() {
        return Err(format!(
            "未找到 whcode.exe：{}（先 cargo build -p whcode-bin）",
            exe.display()
        ));
    }
    let chrome = chrome
        .or_else(|| std::env::var("CHROME").ok())
        .unwrap_or_else(|| "C:/Program Files/Google/Chrome/Application/chrome.exe".to_string());
    if !Path::new(&chrome).is_file() {
        return Err(format!(
            "未找到 Chrome：{chrome}（用 --chrome 指定或安装 Chrome）"
        ));
    }
    std::fs::create_dir_all(&out_dir).map_err(|err| format!("创建证据目录失败：{err}"))?;

    let serve = web_cdp_common::ServeGuard::start(&exe)?;
    serve.wait_ready(Duration::from_secs(20))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("创建 tokio 运行时失败：{err}"))?;
    let outcome = rt.block_on(async { check(&chrome, serve.base(), &out_dir).await });

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (verdict, payload) = match outcome {
        Ok((checks, tabs, probe)) => {
            let verdict = if checks.failed == 0 { "GO" } else { "NO-GO" };
            (
                verdict,
                json!({
                    "format_version": 1,
                    "generated_at_unix": stamp,
                    "tool": "whcode-xtask web-a11y-check",
                    "base_url": serve.base(),
                    "tabs": tabs,
                    "probe": probe,
                    "checks": checks.items,
                    "verdict": verdict,
                }),
            )
        }
        Err(err) => (
            "NO-GO",
            json!({
                "format_version": 1,
                "generated_at_unix": stamp,
                "tool": "whcode-xtask web-a11y-check",
                "base_url": serve.base(),
                "verdict": "NO-GO",
                "error": err,
            }),
        ),
    };
    let evidence = out_dir.join("summary.json");
    std::fs::write(
        &evidence,
        serde_json::to_string_pretty(&payload).unwrap_or_default() + "\n",
    )
    .map_err(|err| format!("写出证据失败：{err}"))?;
    println!("WEB_TABLIST_GATE={verdict}（证据 {}）", evidence.display());
    if verdict == "GO" { Ok(0) } else { Ok(1) }
}

/// 断言主流程；返回断言清单、tab 数与探针结果（失败由清单计）。
async fn check(chrome: &str, base: &str, out_dir: &Path) -> Result<(Checks, u64, Value), String> {
    use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;

    let (mut browser, driver) = web_cdp_common::launch_browser(Some(Path::new(chrome))).await?;
    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|err| format!("新建页面失败：{err}"))?;
    page.evaluate_on_new_document(INIT_PROBE_JS)
        .await
        .map_err(|err| format!("注入探针失败：{err}"))?;
    page.execute(SetDeviceMetricsOverrideParams::new(1280, 800, 0.0, false))
        .await
        .map_err(|err| format!("设置视口 1280x800 失败：{err}"))?;
    page.goto(format!("{base}/"))
        .await
        .map_err(|err| format!("导航首页失败：{err}"))?;

    let tabs = wait_tabs(&page, Duration::from_secs(10)).await?;
    let mut checks = Checks::new();
    let viewport = web_cdp_common::eval(
        &page,
        "(() => ({ w: window.innerWidth, h: window.innerHeight, dir: document.documentElement.dir }))()",
    )
    .await?;
    checks.record(
        "视口与方向",
        viewport["w"] == 1280 && viewport["h"] == 800,
        format!(
            "innerWidth={} innerHeight={} dir={}",
            viewport["w"], viewport["h"], viewport["dir"]
        ),
    );
    checks.record("tablist 数量", tabs >= 6, format!("count={tabs}"));
    if tabs < 6 {
        let _ = browser.close().await;
        let _ = driver.await;
        return Ok((checks, tabs, Value::Null));
    }
    let last = tabs - 1;

    focus_first(&page).await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    expect_selected(&page, &mut checks, 0, "初始").await?;
    let steps: [(&str, u64, &str); 7] = [
        ("ArrowRight", 1, "ArrowRight"),
        ("End", last, "End"),
        ("ArrowRight", 0, "末项 ArrowRight 回绕"),
        ("ArrowLeft", last, "首项 ArrowLeft 回绕"),
        ("Home", 0, "Home"),
        ("ArrowUp", last, "ArrowUp 反向"),
        ("ArrowDown", 0, "ArrowDown 正向"),
    ];
    for (key, expected, label) in steps {
        web_cdp_common::press_key(&page, key).await?;
        tokio::time::sleep(Duration::from_millis(50)).await;
        expect_selected(&page, &mut checks, expected, label).await?;
    }

    let state = tab_state(&page).await?;
    let first = state.first().cloned().unwrap_or(Value::Null);
    checks.record(
        "焦点可见",
        first["focusVisible"] == true
            && first["outlineStyle"] == "solid"
            && first["outlineWidth"] != "0px",
        format!(
            "focusVisible={} outline={} {}",
            first["focusVisible"], first["outlineStyle"], first["outlineWidth"]
        ),
    );

    web_cdp_common::eval(&page, "document.documentElement.dir = 'rtl'").await?;
    focus_first(&page).await?;
    web_cdp_common::press_key(&page, "ArrowRight").await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    expect_selected(&page, &mut checks, last, "RTL ArrowRight 反转").await?;
    web_cdp_common::press_key(&page, "ArrowLeft").await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    expect_selected(&page, &mut checks, 0, "RTL ArrowLeft 反转").await?;

    let rtl = layout_state(&page).await?;
    checks.record(
        "RTL 元素级镜像：侧栏在主区左侧",
        rect_x(&rtl, "side") < rect_x(&rtl, "main"),
        format!(
            "side_x={} main_x={} layout={rtl}",
            rect_x(&rtl, "side"),
            rect_x(&rtl, "main")
        ),
    );
    checks.record(
        "RTL 元素级镜像：纵向 tab 顺序不变",
        rect_y(&rtl, "first") < rect_y(&rtl, "last"),
        format!(
            "first_y={} last_y={}",
            rect_y(&rtl, "first"),
            rect_y(&rtl, "last")
        ),
    );
    web_cdp_common::save_screenshot(&page, &out_dir.join("rtl-layout.png")).await?;

    web_cdp_common::eval(&page, "document.documentElement.dir = 'ltr'").await?;
    let ltr = layout_state(&page).await?;
    checks.record(
        "LTR 对照：主区在侧栏左侧",
        rect_x(&ltr, "main") < rect_x(&ltr, "side"),
        format!(
            "main_x={} side_x={} layout={ltr}",
            rect_x(&ltr, "main"),
            rect_x(&ltr, "side")
        ),
    );
    checks.record(
        "LTR 对照：纵向 tab 顺序不变",
        rect_y(&ltr, "first") < rect_y(&ltr, "last"),
        format!(
            "first_y={} last_y={}",
            rect_y(&ltr, "first"),
            rect_y(&ltr, "last")
        ),
    );

    tokio::time::sleep(Duration::from_millis(500)).await;
    let probe = web_cdp_common::eval(&page, "window.__uiProbe").await?;
    checks.record(
        "未新增 setInterval",
        probe["intervals"] == 0,
        format!("intervals={}", probe["intervals"]),
    );
    checks.record(
        "MutationObserver 信息",
        true,
        format!(
            "observers={}（浏览器内部亦可能创建，不作判据）",
            probe["observers"]
        ),
    );
    web_cdp_common::save_screenshot(&page, &out_dir.join("tablist.png")).await?;

    let _ = browser.close().await;
    let _ = driver.await;
    Ok((checks, tabs, probe))
}

/// 逐 tab 读取 ARIA／roving tabindex／焦点／outline 状态。
async fn tab_state(page: &Page) -> Result<Vec<Value>, String> {
    let value = web_cdp_common::eval(page, TAB_STATE_JS).await?;
    value
        .as_array()
        .cloned()
        .ok_or_else(|| "tab 状态不是数组".to_string())
}

/// 断言唯一选中、roving tabindex 与焦点跟随。
async fn expect_selected(
    page: &Page,
    checks: &mut Checks,
    index: u64,
    label: &str,
) -> Result<(), String> {
    let state = tab_state(page).await?;
    let selected: Vec<usize> = state
        .iter()
        .enumerate()
        .filter(|(_, item)| item["selected"] == "true")
        .map(|(i, _)| i)
        .collect();
    let expected = usize::try_from(index).unwrap_or(0);
    checks.record(
        &format!("{label}: 唯一选中"),
        selected == [expected],
        format!("selected={selected:?} expected=[{expected}]"),
    );
    let tabindex_ok = state
        .get(expected)
        .is_some_and(|item| item["tabindex"] == "0")
        && state.iter().enumerate().all(|(i, item)| {
            if i == expected {
                true
            } else {
                item["tabindex"] == "-1"
            }
        });
    let tabindex: Vec<String> = state
        .iter()
        .map(|item| item["tabindex"].as_str().unwrap_or("?").to_string())
        .collect();
    checks.record(
        &format!("{label}: tabindex 同步"),
        tabindex_ok,
        format!("tabindex={tabindex:?}"),
    );
    let focused: Vec<usize> = state
        .iter()
        .enumerate()
        .filter(|(_, item)| item["focused"] == true)
        .map(|(i, _)| i)
        .collect();
    checks.record(
        &format!("{label}: 焦点跟随"),
        focused == [expected],
        format!("focused={focused:?}"),
    );
    Ok(())
}

/// 聚焦首个 tab（键盘事件由 CDP 真实注入，聚焦本身不是被测量对象）。
async fn focus_first(page: &Page) -> Result<(), String> {
    web_cdp_common::eval(
        page,
        "(() => { document.querySelectorAll('#tabs button')[0].focus(); return true; })()",
    )
    .await
    .map(|_| ())
}

/// 轮询直到 tablist 渲染出按钮，返回个数。
async fn wait_tabs(page: &Page, timeout: Duration) -> Result<u64, String> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let value =
            web_cdp_common::eval(page, "document.querySelectorAll('#tabs button').length").await?;
        let count = value.as_u64().unwrap_or(0);
        if count > 0 {
            return Ok(count);
        }
        if tokio::time::Instant::now() > deadline {
            return Err("tablist 未在时限内渲染".to_string());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// 两栏与 tab 行的几何量（RTL 元素级镜像的端到端判定）。
async fn layout_state(page: &Page) -> Result<Value, String> {
    web_cdp_common::eval(page, LAYOUT_JS).await
}

/// 读取矩形 x；缺失给 `f64::INFINITY`，使误报不会以 0 混过比较。
fn rect_x(layout: &Value, key: &str) -> f64 {
    layout[key]["x"].as_f64().unwrap_or(f64::INFINITY)
}

/// 读取矩形 y；缺失给 `f64::INFINITY`。
fn rect_y(layout: &Value, key: &str) -> f64 {
    layout[key]["y"].as_f64().unwrap_or(f64::INFINITY)
}

/// 初始化探针：统计页面新增的 setInterval 与 MutationObserver。
const INIT_PROBE_JS: &str = r#"(() => {
  window.__uiProbe = { intervals: 0, observers: 0 };
  const originalSetInterval = window.setInterval.bind(window);
  window.setInterval = (...args) => {
    window.__uiProbe.intervals += 1;
    return originalSetInterval(...args);
  };
  if (window.MutationObserver) {
    const Original = window.MutationObserver;
    window.MutationObserver = class extends Original {
      constructor(...args) {
        super(...args);
        window.__uiProbe.observers += 1;
      }
    };
  }
})()"#;

/// 逐 tab 状态（与 web-ui-check.py 的 tab_state 同语义）。
const TAB_STATE_JS: &str = r#"(() => Array.from(document.querySelectorAll('#tabs button')).map((button) => ({
  id: button.dataset.tab,
  selected: button.getAttribute('aria-selected'),
  tabindex: button.getAttribute('tabindex'),
  focused: document.activeElement === button,
  focusVisible: button.matches(':focus-visible'),
  outlineStyle: getComputedStyle(button).outlineStyle,
  outlineWidth: getComputedStyle(button).outlineWidth,
})))()"#;

/// 两栏与首末 tab 的矩形（与 web-ui-check.py 的 layout_state 同语义）。
const LAYOUT_JS: &str = r#"(() => {
  const rect = (el) => {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: r.x, y: r.y, right: r.right, width: r.width, height: r.height };
  };
  const main = document.querySelector('#view-sessions .split__main');
  const side = document.querySelector('#view-sessions .split__side');
  const tabs = Array.from(document.querySelectorAll('#tabs button'));
  return {
    main: rect(main),
    side: rect(side),
    first: rect(tabs[0] || null),
    last: rect(tabs[tabs.length - 1] || null),
  };
})()"#;
