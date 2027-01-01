//! # 前端静态资产（T093/T137 装配用、ADR-014 服务端直出）
//!
//! 资产在**编译期嵌入二进制**（`include_str!`）：运行期不依赖工作目录里的前端目录，
//! 也避免按路径读取引入穿越面。路由表是固定白名单（不做目录遍历）——未知路径一律
//! `None`，由调用方返回 404。
//!
//! 与 `.github/scripts/benchmarks/check-frontend-budget.py` 审计的是**同一批源文件**（体积预算
//! 不因“嵌入二进制”而漂移；审计在源文件上执行）。
//!
//! 安全边界：静态资产是界面外壳（无业务数据），由服务端直接返回；**业务数据全部经
//! `/api/*` 且受认证/Origin 校验**（`api::handle_request`，ADR-022）。

use std::path::{Path, PathBuf};

use whcode_domain::TlsStatus;
use whcode_domain::tls::{CertFileStatus, SERVER_CERT_FILE, SERVER_KEY_FILE};

/// 首页（`/` 与 `/index.html`）。
pub const INDEX_HTML: &str = include_str!("../frontend/index.html");
/// 主脚本（原生 ESM，无构建链）。
pub const APP_JS: &str = include_str!("../frontend/app.js");
/// 挂起状态机（T136/FR-617）。
pub const SUSPEND_JS: &str = include_str!("../frontend/suspend.js");
/// 样式（仅 transform/opacity 动效，FR-613/T133）。
pub const STYLES_CSS: &str = include_str!("../frontend/styles.css");
/// 证书设置页（T190/FR-627；服务端直出，见 [`render_settings_page`]）。
pub const SETTINGS_HTML: &str = include_str!("../frontend/settings.html");
/// 证书设置页脚本（原生 ESM，无构建链）。
pub const SETTINGS_JS: &str = include_str!("../frontend/settings.js");
/// 对话页（T251/FR-742；服务端直出历史尾部，见 [`render_chat`]）。
pub const CHAT_HTML: &str = include_str!("../frontend/chat.html");
/// 对话页脚本（原生 ESM，无构建链）。
pub const CHAT_JS: &str = include_str!("../frontend/chat.js");
/// 投影 reducer（G1-02／FR-810）：浏览器侧等价投影 store；chat.js 以 ESM 导入。
pub const PROJECTION_JS: &str = include_str!("../frontend/projection.js");
/// 对话正文 markdown 最小集（T446／FR-817）：与 GUI `md_project` 同规则，零依赖。
pub const MARKDOWN_JS: &str = include_str!("../frontend/markdown.js");
/// 外观偏好（z.M.130／Check 517）：UI 字号持久化与缩放。
pub const APPEARANCE_JS: &str = include_str!("../frontend/appearance.js");

/// 站点图标（FR-765、ADR-061）：由 `.github/scripts/make-brand-assets.py` 从母版
/// `assets/brand/logo.svg` 派生（16/32/48 三帧 ICO），二进制资产直接嵌入。
pub const FAVICON_ICO: &[u8] = include_bytes!("../frontend/favicon.ico");

/// 静态资产路由：返回 `(Content-Type, 响应体)`；未知路径返回 `None`。
///
/// 只接受 GET 语义下声明的路径（含首页别名与站点图标）；查询串已由调用方剥离。
///
/// 首页在本函数中仍是**未注入数据**的模板；服务端直出版本由 [`render_index`] 生成
/// （无 JS 环境下的只读快照，FR-618）。设置页同理：本函数返回未注入状态的模板，
/// 注入版本由 [`render_settings_page`] 生成（装配根的 `respond` 先于本路由处理
/// `/settings/certs`）。
#[must_use]
pub fn static_asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    // 站点图标是二进制资产，不经过下方 `&str` 通道（那会把字节按 UTF-8 语义处理）。
    if path == "/favicon.ico" {
        return Some(("image/x-icon", FAVICON_ICO));
    }
    let (content_type, body): (&'static str, &'static str) = match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", INDEX_HTML),
        "/app.js" => ("text/javascript; charset=utf-8", APP_JS),
        "/suspend.js" => ("text/javascript; charset=utf-8", SUSPEND_JS),
        "/settings.js" => ("text/javascript; charset=utf-8", SETTINGS_JS),
        "/settings/certs" => ("text/html; charset=utf-8", SETTINGS_HTML),
        "/chat" => ("text/html; charset=utf-8", CHAT_HTML),
        "/chat.js" => ("text/javascript; charset=utf-8", CHAT_JS),
        "/projection.js" => ("text/javascript; charset=utf-8", PROJECTION_JS),
        "/markdown.js" => ("text/javascript; charset=utf-8", MARKDOWN_JS),
        "/appearance.js" => ("text/javascript; charset=utf-8", APPEARANCE_JS),
        "/styles.css" => ("text/css; charset=utf-8", STYLES_CSS),
        _ => return None,
    };
    Some((content_type, body.as_bytes()))
}

/// 首屏注入点：服务端把只读快照渲染到该注释位置（见 [`render_index`]）。
pub const INITIAL_VIEW_MARKER: &str = "<!-- WHCODE_INITIAL_VIEW -->";

/// 对话历史注入点（T251）：服务端把历史尾部 HTML 渲染到该注释位置。
pub const CHAT_HISTORY_MARKER: &str = "<!-- WHCODE_CHAT_HISTORY -->";

/// `/` 候选目录注入点（z.M.083／FR-815）：服务端把共享目录 JSON 渲染到该注释位置。
pub const CHAT_SLASH_CATALOG_MARKER: &str = "<!-- WHCODE_CHAT_SLASH_CATALOG -->";

/// `/` 候选目录载荷（z.M.083／FR-815）：命令取自 `whcode_app::slash::SLASH_COMMANDS`
/// （与 GUI／TUI／CUI 同一事实源，描述键由 `chat.js` 经 `/api/i18n` 文本层解析），
/// 子代理为内置代理名（`whcode_app::subagent_model::BUILTIN_AGENTS`，只读展示）。
/// 注入为 `<script type="application/json" id="chat-slash-catalog">`，不含业务数据。
#[must_use]
fn slash_catalog_script() -> String {
    let commands: Vec<serde_json::Value> = whcode_app::slash::SLASH_COMMANDS
        .iter()
        .map(|command| {
            serde_json::json!({
                "name": command.name,
                "desc": command.description_key,
            })
        })
        .collect();
    let subagents: Vec<&str> = whcode_app::subagent_model::BUILTIN_AGENTS.to_vec();
    let payload = serde_json::json!({
        "commands": commands,
        "subagents": subagents,
    });
    let body = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    format!("<script type=\"application/json\" id=\"chat-slash-catalog\">{body}</script>")
}

/// 对话页服务端直出（T251/FR-742）：历史尾部 HTML（调用方已转义）注入标记位置；
/// 无 JS 时历史完整可读，发送表单由 chat.js 渐进增强（无 JS 显式只读提示）。
#[must_use]
pub fn render_chat(history_html: &str, default_theme: &str) -> String {
    let html = with_default_theme(CHAT_HTML.to_string(), default_theme);
    let html = html.replacen(CHAT_HISTORY_MARKER, history_html, 1);
    html.replacen(CHAT_SLASH_CATALOG_MARKER, &slash_catalog_script(), 1)
}

/// [`render_chat`] 的认证分支（避免把“未授权”说成“数据不可用”）：不注入业务
/// 数据，与首页 `render_index_auth_required` 同口径（ADR-022）。
#[must_use]
pub fn render_chat_auth_required(default_theme: &str) -> String {
    let html = with_default_theme(CHAT_HTML.to_string(), default_theme);
    html.replacen(
        CHAT_HISTORY_MARKER,
        "<p>认证已启用：对话数据只经认证后的 /api/* 提供。</p>",
        1,
    )
}

/// [`render_settings_page`] 的认证分支：不直出证书库状态（路径、SAN、指纹、剩余天数），
/// 与首页／对话页同口径（ADR-022）；认证后的状态经 `/api/certs` 提供。
#[must_use]
pub fn render_settings_auth_required(locale: &str) -> String {
    let zh = prefers_chinese(locale);
    let mut block = settings_noscript_open(zh);
    block.push_str(if zh {
        "      <p>认证已启用：证书库状态只经认证后的 /api/certs 提供（ADR-022）。</p>\n"
    } else {
        "      <p>Authentication is enabled: certificate store status is only provided via \
         authenticated /api/certs (ADR-022).</p>\n"
    });
    block.push_str("    </noscript>");
    SETTINGS_HTML.replace(SETTINGS_STATUS_MARKER, &block)
}

/// 合法主题六套（FR-612/713、T175、FR-739 whcode 系 2026-11-06 新增）：服务端注入的
/// 默认主题必须取自本表。
pub const THEMES: [&str; 6] = [
    "eink-day",
    "eink-night",
    "amoled-night",
    "terminal-green",
    "whcode-day",
    "whcode-night",
];

const HTML_OPEN: &str = "<html lang=\"zh-CN\">";

/// `<html lang="…"` 前缀（主题注入后仍是唯一锚点，避免两处硬编码漂移）。
const HTML_LANG_PREFIX: &str = "<html lang=\"zh-CN\"";

/// 注入文档语言与书写方向（FR-615 多语言扩展，T277）。
///
/// 语言取调用方解析出的生效语言（`ServeSecurity::default_locale`，已含 `?locale=` 与
/// Accept-Language 的覆盖结果）；标签归一为内建语言（`zh-HK` → `zh-TW`，`ja-JP` → `ja`），
/// 阿拉伯语与乌尔都语写 `dir="rtl"`，其余 `dir="ltr"`。
///
/// 边界：本函数只设置文档级方向属性。镜像布局（列序、文本对齐、图标翻转）属渲染层，
/// 未实现的部分在文档中登记为缺口，不以 `dir` 冒充镜像已完成。
#[must_use]
pub fn with_direction(html: String, locale: &str) -> String {
    let tag = whcode_domain::i18n::normalize_locale(locale);
    let dir = if whcode_domain::i18n::is_rtl_locale(locale) {
        "rtl"
    } else {
        "ltr"
    };
    html.replacen(
        HTML_LANG_PREFIX,
        &format!("<html lang=\"{tag}\" dir=\"{dir}\""),
        1,
    )
}

/// 把服务端默认主题注入 `<html data-theme="…">`（T175）：非法值回落 `whcode-night`
/// （默认主题，2026-11-06 用户批准切换；配置笔误不得让首页 500）；浏览器端
/// `?theme=` 与选择器可在其上运行时覆盖。
#[must_use]
pub fn with_default_theme(html: String, default_theme: &str) -> String {
    let theme = if THEMES.contains(&default_theme) {
        default_theme
    } else {
        "whcode-night"
    };
    html.replacen(
        HTML_OPEN,
        &format!("<html lang=\"zh-CN\" data-theme=\"{theme}\">"),
        1,
    )
}

/// 首屏只读快照的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialSession {
    /// 会话 ID。
    pub id: String,
    /// 标题原文（渲染时统一转义）。
    pub title: String,
    /// 状态（稳定名）。
    pub status: String,
}

/// HTML 文本转义（`& < > " '`）：任何来自数据库的文本都必须先转义再拼进 HTML。
#[must_use]
pub fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// 服务端直出首页：把只读会话快照渲染进 `<noscript>` 块。
///
/// 有 JS 时浏览器不显示 `<noscript>`，交互仍走 `/api/*` 与原生 ESM；无 JS 时至少能读到
/// 会话清单（`FR-618` 的“无 JS 时只读视图可用”判据）。查询失败必须渲染成**可见的错误**，
/// 不得以“空列表”冒充“没有会话”（信号链完备原则）；`truncated` 为真时必须写明“列表被
/// 截断”，不得让读者把“只显示 N 条”误当成“总共只有 N 条”。
#[must_use]
pub fn render_index(
    sessions: &[InitialSession],
    truncated: bool,
    error: Option<&str>,
    default_theme: &str,
) -> String {
    let mut block = String::from("<noscript>\n      <h2>只读快照 / Read-only snapshot</h2>\n");
    if let Some(message) = error {
        block.push_str(&format!(
            "      <p class=\"noscript-error\">数据不可用 / Data unavailable：{}</p>\n",
            escape_html(message)
        ));
    } else {
        block.push_str(&format!(
            "      <p>共 {} 个会话。启用 JavaScript 获得完整交互。/ \
             {} session(s) listed; enable JavaScript for full interaction.</p>\n",
            sessions.len(),
            sessions.len()
        ));
        if truncated {
            block.push_str(
                "      <p class=\"noscript-truncated\">列表已截断：仅显示前若干条，可能还有更多。\
                 / List truncated: earlier sessions only, more may exist.</p>\n",
            );
        }
        if sessions.is_empty() {
            block.push_str("      <p>当前没有会话 / No sessions.</p>\n");
        } else {
            block.push_str("      <ul class=\"noscript-sessions\">\n");
            for row in sessions {
                block.push_str(&format!(
                    "        <li><code>{}</code> <span>{}</span> <em>{}</em></li>\n",
                    escape_html(&row.id),
                    escape_html(&row.title),
                    escape_html(&row.status)
                ));
            }
            block.push_str("      </ul>\n");
        }
    }
    block.push_str("    </noscript>");
    with_default_theme(
        INDEX_HTML.replace(INITIAL_VIEW_MARKER, &block),
        default_theme,
    )
}

/// 认证模式下的首页兜底：**不注入任何业务数据**（ADR-022：业务数据只经认证后的
/// `/api/*` 进出；浏览器导航不会携带 Bearer 头，因此这里不提供快照）。
///
/// 与服务端是否“查到了数据”无关——这是权限边界，不是查询失败，故不复用
/// [`render_index`] 的错误分支（避免把“未授权”说成“数据不可用”）。
#[must_use]
pub fn render_index_auth_required(default_theme: &str) -> String {
    let block = "<noscript>\n      \
                 <p>无 JS 只读快照仅在本机回环模式（未启用认证）提供；\
                 当前监听启用了认证，请启用 JavaScript 并经 `/api/*` 认证后查看（ADR-022）。</p>\n    \
                 </noscript>";
    with_default_theme(
        INDEX_HTML.replace(INITIAL_VIEW_MARKER, block),
        default_theme,
    )
}

/// 设置页注入点：服务端把只读状态摘要渲染到该注释位置（见 [`render_settings_page`]）。
pub const SETTINGS_STATUS_MARKER: &str = "<!-- WHCODE_SETTINGS_STATUS -->";

/// 语言是否按简体中文渲染服务端直出文本（`zh*`；其余按英语）。
fn prefers_chinese(locale: &str) -> bool {
    locale.trim().to_ascii_lowercase().starts_with("zh")
}

/// 布尔词（服务端直出摘要用；`null` 不进入本函数——缺失一律走“未知”）。
fn bool_word(value: bool, zh: bool) -> &'static str {
    match (value, zh) {
        (true, true) => "是",
        (true, false) => "yes",
        (false, true) => "否",
        (false, false) => "no",
    }
}

/// 可选文本：缺失渲染为“未知”，不把未探测说成“没有”。
fn optional_text(value: Option<&str>, zh: bool) -> String {
    match value {
        Some(text) => escape_html(text),
        None => {
            if zh {
                "未知".to_string()
            } else {
                "unknown".to_string()
            }
        }
    }
}

/// 单个证书文件的状态行（路径、份数、SHA-256、已修改、内置版本较新）。
fn cert_file_line(file: &CertFileStatus, zh: bool) -> String {
    let path = escape_html(&file.path);
    let sha = escape_html(&file.sha256);
    let modified = bool_word(file.modified, zh);
    let mut line = if zh {
        format!(
            "路径：{path}；份数：{}；SHA-256：{sha}；已修改：{modified}",
            file.cert_count
        )
    } else {
        format!(
            "path: {path}; count: {}; SHA-256: {sha}; modified: {modified}",
            file.cert_count
        )
    };
    if file.newer_bundled_available {
        line.push_str(if zh {
            "；内置版本较新：是"
        } else {
            "; newer bundled version available: yes"
        });
    }
    line
}

/// 证书库目录：由状态里的证书文件路径反推（入站文件名是固定常量）。
fn cert_dir(status: &TlsStatus) -> Option<PathBuf> {
    status
        .outbound
        .builtin
        .as_ref()
        .or(status.outbound.extra.as_ref())
        .and_then(|file| Path::new(&file.path).parent().map(Path::to_path_buf))
}

/// 只读状态摘要的正文行（每行已转义，供 `<pre>` 直出）。
fn settings_status_lines(status: &TlsStatus, zh: bool) -> Vec<String> {
    let unknown = if zh {
        "未知".to_string()
    } else {
        "unknown".to_string()
    };
    let mut lines = Vec::new();

    lines.push(if zh {
        format!("出站档位：{}", status.outbound.mode.as_str())
    } else {
        format!("outbound mode: {}", status.outbound.mode.as_str())
    });
    lines.push(match &status.outbound.builtin {
        Some(file) => cert_file_line(file, zh),
        None => {
            if zh {
                "内置副本缺失：状态未报告该文件".to_string()
            } else {
                "bundled copy missing: status did not report the file".to_string()
            }
        }
    });
    lines.push(match &status.outbound.extra {
        Some(file) => cert_file_line(file, zh),
        None => {
            if zh {
                "未配置追加根证书（正确的空：文件中没有证书）".to_string()
            } else {
                "no extra CA configured (correctly empty: no certificates in the file)".to_string()
            }
        }
    });
    lines.push(match status.outbound.system_root_count {
        Some(count) => {
            if zh {
                format!("系统库根证书数：{count}")
            } else {
                format!("system root certificates: {count}")
            }
        }
        None => if zh {
            "系统库根证书数：未涉及（当前档位不读取系统库）".to_string()
        } else {
            "system root certificates: not applicable (current mode does not read the system store)"
                .to_string()
        },
    });
    lines.push(match status.outbound.effective_root_count {
        Some(count) => {
            if zh {
                format!("生效根证书总数：{count}")
            } else {
                format!("effective root certificates: {count}")
            }
        }
        None => {
            if zh {
                "生效根证书总数：未知".to_string()
            } else {
                "effective root certificates: unknown".to_string()
            }
        }
    });

    lines.push(if zh {
        format!("入站档位：{}", status.inbound.mode.as_str())
    } else {
        format!("inbound mode: {}", status.inbound.mode.as_str())
    });
    let subject = optional_text(status.inbound.subject.as_deref(), zh);
    let sans = if status.inbound.sans.is_empty() {
        unknown.clone()
    } else {
        escape_html(&status.inbound.sans.join("、"))
    };
    lines.push(if zh {
        format!("服务端证书主题：{subject}；SAN：{sans}")
    } else {
        format!("server certificate subject: {subject}; SAN: {sans}")
    });
    let not_after = optional_text(status.inbound.not_after.as_deref(), zh);
    let days = status
        .inbound
        .days_remaining
        .map_or_else(|| unknown.clone(), |days| days.to_string());
    lines.push(if zh {
        format!("有效期至：{not_after}（剩余 {days} 天）")
    } else {
        format!("valid until: {not_after} (days remaining: {days})")
    });
    let sha = optional_text(status.inbound.sha256.as_deref(), zh);
    lines.push(if zh {
        format!("服务端证书指纹：{sha}")
    } else {
        format!("server certificate fingerprint: {sha}")
    });
    let cert_present = bool_word(status.inbound.cert_present, zh);
    let key_present = bool_word(status.inbound.key_present, zh);
    lines.push(if zh {
        format!("证书存在：{cert_present}；私钥存在：{key_present}")
    } else {
        format!("certificate present: {cert_present}; private key present: {key_present}")
    });

    let (cert_path, key_path) = match cert_dir(status) {
        Some(dir) => (
            dir.join(SERVER_CERT_FILE).display().to_string(),
            dir.join(SERVER_KEY_FILE).display().to_string(),
        ),
        None => (SERVER_CERT_FILE.to_string(), SERVER_KEY_FILE.to_string()),
    };
    lines.push(if zh {
        format!(
            "文件路径：证书 {}；私钥 {}（私钥只进不出，页面不显示内容）",
            escape_html(&cert_path),
            escape_html(&key_path)
        )
    } else {
        format!(
            "file paths: certificate {}; private key {} (write-only, never displayed)",
            escape_html(&cert_path),
            escape_html(&key_path)
        )
    });

    lines.push(if status.restart_required {
        if zh {
            "重启后生效：是（入站证书或档位已变更）".to_string()
        } else {
            "takes effect after restart: yes (inbound certificate or mode changed)".to_string()
        }
    } else if zh {
        "重启后生效：否（当前运行状态与保存的档位一致）".to_string()
    } else {
        "takes effect after restart: no (running state matches saved mode)".to_string()
    });

    lines.push(if status.notes.is_empty() {
        if zh {
            "提示：无附加提示".to_string()
        } else {
            "notes: no additional notes".to_string()
        }
    } else {
        let separator = if zh { "；" } else { "; " };
        let notes = status
            .notes
            .iter()
            .map(|note| escape_html(note))
            .collect::<Vec<_>>()
            .join(separator);
        if zh {
            format!("提示：{notes}")
        } else {
            format!("notes: {notes}")
        }
    });

    lines
}

/// 不在 `<noscript>` 可见范围内的错误摘要（查询失败与未接线共用的头部）。
fn settings_noscript_open(zh: bool) -> String {
    if zh {
        "<noscript>\n      <h2>只读状态摘要（未启用 JavaScript）</h2>\n".to_string()
    } else {
        "<noscript>\n      <h2>Read-only status (JavaScript disabled)</h2>\n".to_string()
    }
}

/// 服务端直出设置页：把只读状态摘要渲染进 `<noscript>`（T190/FR-627、FR-618）。
///
/// `status = None` 表示证书库**未初始化／未接线**：必须显式说明，不得渲染成
/// “没有证书”（信号链完备原则）；所有动态文本（主题、SAN、指纹、路径、提示）
/// 一律经 [`escape_html`]。
#[must_use]
pub fn render_settings_page(status: Option<&TlsStatus>, locale: &str) -> String {
    let zh = prefers_chinese(locale);
    let mut block = settings_noscript_open(zh);
    match status {
        Some(status) => {
            block.push_str(if zh {
                "      <p>启用 JavaScript 可在本页编辑证书库；以下为服务端直出摘要。</p>\n      <pre>\n"
            } else {
                "      <p>Enable JavaScript to edit the certificate store on this page; the summary below is rendered by the server.</p>\n      <pre>\n"
            });
            for line in settings_status_lines(status, zh) {
                block.push_str("        ");
                block.push_str(&line);
                block.push('\n');
            }
            block.push_str("      </pre>\n");
        }
        None => {
            block.push_str(if zh {
                "      <p class=\"noscript-error\">证书库未初始化或未接线：本页读不到设置（不是“没有证书”）。\
                 请以 serve --web 启动并确认工作区可写（ADR-040 决策 4）。</p>\n"
            } else {
                "      <p class=\"noscript-error\">Certificate store is not initialized or not wired: \
                 settings cannot be read here (this is not “no certificates”). Start serve --web with a \
                 writable workspace (ADR-040 decision 4).</p>\n"
            });
        }
    }
    block.push_str("    </noscript>");
    SETTINGS_HTML.replace(SETTINGS_STATUS_MARKER, &block)
}

/// 服务端直出设置页（状态读取失败）：渲染可见错误摘要，不返回空白页。
///
/// 与 [`render_settings_page`] 的 `None` 分支区分：未接线是权限/装配问题，读取失败是
/// 查询错误（例如文件损坏）；两者都不得渲染成“没有证书”。
#[must_use]
pub fn render_settings_page_error(message: &str, locale: &str) -> String {
    let zh = prefers_chinese(locale);
    let escaped = escape_html(message);
    let mut block = settings_noscript_open(zh);
    block.push_str(&if zh {
        format!("      <p class=\"noscript-error\">证书状态读取失败：{escaped}</p>\n")
    } else {
        format!(
            "      <p class=\"noscript-error\">failed to read certificate status: {escaped}</p>\n"
        )
    });
    block.push_str("    </noscript>");
    SETTINGS_HTML.replace(SETTINGS_STATUS_MARKER, &block)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REC-001／005：styles.css 的 token 生成区必须与 `web_css::render_tokens_css` 逐字节一致
    /// （受校验产物；手改生成区或忘记再生都会失败）。
    /// 再生：`cargo run -p whcode-web --example gen_web_css`。
    #[test]
    fn generated_tokens_region_matches_renderer() {
        use crate::web_css::{BEGIN_SENTINEL, END_SENTINEL, render_tokens_css};
        let begin = STYLES_CSS
            .find(BEGIN_SENTINEL)
            .expect("styles.css 缺 BEGIN 哨兵");
        let body_start = begin
            + STYLES_CSS[begin..]
                .find('\n')
                .map(|i| i + 1)
                .expect("BEGIN 哨兵后缺换行");
        let end = STYLES_CSS
            .find(END_SENTINEL)
            .expect("styles.css 缺 END 哨兵");
        assert!(body_start <= end, "styles.css 的 BEGIN/END 哨兵次序错误");
        let committed = &STYLES_CSS[body_start..end];
        let generated = render_tokens_css();
        assert_eq!(
            committed, generated,
            "styles.css 的 token 生成区与渲染器不一致：请运行 cargo run -p whcode-web --example gen_web_css"
        );
    }

    /// ADR-022：认证分支不直出证书库状态，只给说明。
    #[test]
    fn render_settings_auth_required_withholds_status() {
        let zh = render_settings_auth_required("zh-CN");
        assert!(!zh.contains(SETTINGS_STATUS_MARKER), "标记必须被替换");
        assert!(zh.contains("认证已启用"), "{zh}");
        assert!(zh.contains("/api/certs"));
        let en = render_settings_auth_required("en");
        assert!(en.contains("Authentication is enabled"), "{en}");
    }

    /// 路由白名单：六个资产可达；未知/穿越路径一律 `None`（无目录遍历面）。
    #[test]
    fn asset_routes_are_fixed_whitelist() {
        for (path, content_type) in [
            ("/", "text/html"),
            ("/index.html", "text/html"),
            ("/app.js", "text/javascript"),
            ("/suspend.js", "text/javascript"),
            ("/settings.js", "text/javascript"),
            ("/settings/certs", "text/html"),
            ("/chat", "text/html"),
            ("/chat.js", "text/javascript"),
            ("/projection.js", "text/javascript"),
            ("/styles.css", "text/css"),
            ("/favicon.ico", "image/x-icon"),
        ] {
            let (actual_type, body) =
                static_asset(path).unwrap_or_else(|| panic!("{path} 必须可达"));
            assert!(
                actual_type.starts_with(content_type),
                "{path}: {actual_type}"
            );
            assert!(!body.is_empty(), "{path} 不得为空资产");
        }
        for path in [
            "",
            "/../Cargo.toml",
            "/frontend/app.js",
            "/logo.svg",
            "/APP.JS",
            "/settings",
            "/settings/certs/",
        ] {
            assert!(static_asset(path).is_none(), "{path:?} 必须 404");
        }
    }

    /// 首页是界面外壳：四个标签与两份脚本的引用齐备（T093 结构断言）。
    #[test]
    fn index_references_tabs_and_modules() {
        for tab in ["sessions", "tasks", "history", "diff"] {
            assert!(
                INDEX_HTML.contains(&format!("data-tab=\"{tab}\"")),
                "首页缺少标签 {tab}"
            );
        }
        for id in ["connection-state", "event-cursor", "main"] {
            assert!(
                INDEX_HTML.contains(&format!("id=\"{id}\"")),
                "缺少元素 {id}"
            );
        }
        assert!(INDEX_HTML.contains("app.js"), "首页必须引用主脚本（ESM）");
        assert!(
            APP_JS.contains("./suspend.js"),
            "挂起状态机必须被主脚本引用"
        );
    }

    /// 上下文面板用量合计（REC-006 增量四-a）：用量行必须经文本层声明键，
    /// 由 `loadContext` 消费 `/api/context` 的 `usage`／`usage_error` 填充；
    /// 读取失败显式标“未读取”，不把缺省当成零合计（信号链完备）。
    #[test]
    fn context_panel_shows_usage_totals() {
        assert!(
            INDEX_HTML.contains("id=\"context-usage\""),
            "上下文面板缺少用量行元素"
        );
        assert!(
            INDEX_HTML.contains("data-i18n=\"web.context.usage_unavailable\""),
            "用量行初始文案必须走文本层"
        );
        // 六个整数占位符全部接线（缺一个就有一个数永不显示）。
        for name in [
            "usage.turns",
            "usage.model_requests",
            "usage.tool_calls",
            "usage.input_tokens",
            "usage.output_tokens",
            "usage.cached_prompt_tokens",
        ] {
            assert!(APP_JS.contains(name), "上下文用量行未接线字段 {name}");
        }
        assert!(
            APP_JS.contains("usage_error"),
            "读取失败必须与无用量分开呈现，不得把缺省当零"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in ["web.context.usage", "web.context.usage_unavailable"] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// 注入点必须唯一：替换只发生一次，否则模板与渲染结果的对应关系不可判定。
    #[test]
    fn initial_view_marker_exists_exactly_once() {
        assert_eq!(INDEX_HTML.matches(INITIAL_VIEW_MARKER).count(), 1);
    }

    /// T197/T198：应用外壳结构与 ARIA 关联——六个 tab 与六个面板双向可解析，
    /// 初始只选中一个；头部与状态栏类名就位（`spec` 面已由 ADR-131 退役）。
    #[test]
    fn index_declares_app_shell_and_tab_aria_relationships() {
        assert!(
            INDEX_HTML.contains("role=\"tablist\""),
            "头部必须声明 tablist"
        );
        assert!(INDEX_HTML.contains("class=\"app-bar\""), "头部外壳缺失");
        assert!(
            INDEX_HTML.contains("class=\"status-bar\""),
            "底部状态栏缺失"
        );
        for name in [
            "sessions",
            "tasks",
            "history",
            "context",
            "diff",
            "maintenance",
        ] {
            assert!(
                INDEX_HTML.contains(&format!("id=\"tab-{name}\"")),
                "缺少 tab 标识 {name}"
            );
            assert!(
                INDEX_HTML.contains(&format!("aria-controls=\"view-{name}\"")),
                "tab {name} 缺少 aria-controls"
            );
            assert!(
                INDEX_HTML.contains(&format!("id=\"view-{name}\"")),
                "缺少面板 view-{name}"
            );
            assert!(
                INDEX_HTML.contains(&format!("aria-labelledby=\"tab-{name}\"")),
                "面板 view-{name} 缺少 aria-labelledby"
            );
        }
        assert_eq!(INDEX_HTML.matches("role=\"tab\"").count(), 6);
        assert_eq!(INDEX_HTML.matches("role=\"tabpanel\"").count(), 6);
        assert_eq!(
            INDEX_HTML.matches("aria-selected=\"true\"").count(),
            1,
            "初始状态只能选中一个 tab"
        );
    }

    /// z.L.057／FR-813：Web 任务视图组织态——阶段分组与时间线分桶切换（九级阶梯与
    /// locale 周起点同 GUI `timeline_bucket`；偏好记 localStorage）。
    #[test]
    fn index_page_ships_task_timeline_grouping() {
        assert!(
            INDEX_HTML.contains("id=\"task-group-toggle\""),
            "缺组织态切换按钮"
        );
        for token in [
            "timelineBucketKey",
            "taskGroups",
            "syncTaskGroupToggle",
            "TASK_TIMELINE_KEY",
            "gui.task.bucket.days_ago",
            "gui.task.group_timeline",
            "SUNDAY_FIRST_LOCALES",
            "updated_at_ms",
        ] {
            assert!(APP_JS.contains(token), "app.js 缺少 {token}");
        }
        assert!(
            APP_JS.contains("gui.task.bucket.${key}"),
            "时间线桶文案必须按稳定键取词条"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "gui.task.bucket.today",
            "gui.task.bucket.yesterday",
            "gui.task.bucket.days_ago",
            "gui.task.bucket.this_week",
            "gui.task.bucket.last_week",
            "gui.task.bucket.this_month",
            "gui.task.bucket.last_month",
            "gui.task.bucket.older",
        ] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// z.M.134／FR-813：Web 会话行悬浮卡片——300ms 意图、右侧定位、焦点可见、
    /// 触屏不打开、Escape／点击外部关闭；文案键在英文目录可解析。
    #[test]
    fn index_page_ships_session_hover_card() {
        assert!(
            INDEX_HTML.contains("id=\"session-hover-card\""),
            "缺少会话悬浮卡片容器"
        );
        for token in [
            "sessionHoverLines",
            "sessionHoverPath",
            "fetchSessionCwdStatus",
            "/api/workspace/status?path=",
            "scheduleSessionHover",
            "hideSessionHoverCard",
            "pointerenter",
            "pointerType === \"touch\"",
            "getBoundingClientRect",
            "ensureWorkspaceStatus",
            "gui.session.hover.recent",
        ] {
            assert!(APP_JS.contains(token), "app.js 缺少 {token}");
        }
        assert!(
            STYLES_CSS.contains(".session-hover-card")
                && STYLES_CSS.contains(".session-hover-card[hidden]"),
            "缺少悬浮卡片样式或 hidden 优先级"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "gui.session.hover.recent",
            "gui.session.hover.tasks",
            "gui.session.hover.unread",
            "gui.session.hover.path",
            "gui.session.hover.branch",
            "gui.session.hover.detached",
            "gui.session.hover.changes",
        ] {
            assert!(APP_JS.contains(key), "app.js 缺键 {key}");
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// 无 JS 兜底（Check 229）：只读快照以服务端 HTML 形式存在，且标题被转义。
    #[test]
    fn render_index_embeds_readonly_snapshot_with_escaping() {
        let sessions = vec![
            InitialSession {
                id: "S-1".to_string(),
                title: "会话 A".to_string(),
                status: "active".to_string(),
            },
            InitialSession {
                id: "S-2".to_string(),
                title: "<script>alert('x')</script>".to_string(),
                status: "archived".to_string(),
            },
        ];
        let html = render_index(&sessions, false, None, "eink-day");
        assert!(html.contains("<noscript>"), "必须有 noscript 兜底");
        assert!(html.contains("只读快照"), "兜底内容必须可读");
        assert!(html.contains("S-1") && html.contains("会话 A"));
        assert!(
            html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"),
            "标题必须经过 HTML 转义"
        );
        assert!(
            !html.contains("<script>alert('x')</script>"),
            "不得把数据库文本原样拼进 HTML（XSS）"
        );
        assert!(!html.contains(INITIAL_VIEW_MARKER), "标记必须被替换");
    }

    /// 查询失败必须渲染成可见错误，不得以空列表冒充“没有会话”。
    #[test]
    fn render_index_reports_query_error_instead_of_empty_success() {
        let html = render_index(&[], false, Some("查询失败：<db down>"), "eink-day");
        assert!(html.contains("noscript-error"));
        assert!(html.contains("&lt;db down&gt;"), "错误文本同样要转义");
        assert!(
            !html.contains("当前没有会话"),
            "错误状态不得渲染成“没有会话”"
        );
    }

    /// 正确的空：没有会话时明确写“当前没有会话”。
    #[test]
    fn render_index_marks_genuine_empty_state() {
        let html = render_index(&[], false, None, "eink-day");
        assert!(html.contains("当前没有会话 / No sessions."));
        assert!(!html.contains("noscript-error"));
        assert!(!html.contains("noscript-truncated"));
    }

    /// 截断必须显式：不得让“只显示 N 条”冒充“总共只有 N 条”（信号链完备）。
    #[test]
    fn render_index_flags_truncation_instead_of_silent_cut() {
        let sessions = vec![InitialSession {
            id: "S-1".to_string(),
            title: "会话".to_string(),
            status: "active".to_string(),
        }];
        let html = render_index(&sessions, true, None, "eink-day");
        assert!(html.contains("noscript-truncated"), "截断必须可见");
        assert!(html.contains("可能还有更多"), "必须说明还有未显示的数据");
    }

    /// 认证模式：快照一律不注入（业务数据只经 `/api/*`，ADR-022）。
    #[test]
    fn auth_mode_renderer_withholds_snapshot() {
        let html = render_index_auth_required("eink-day");
        assert!(html.contains("<noscript>"), "仍需无 JS 提示");
        assert!(html.contains("仅在本机回环模式"), "必须写明提供条件");
        assert!(
            !html.contains("noscript-sessions"),
            "认证模式不得渲染任何会话列表"
        );
        assert!(!html.contains(INITIAL_VIEW_MARKER), "标记必须被替换");
    }

    /// 对话页的工具卡与四态审批骨架（T257／FR-743／FR-745）：容器、端点、事件源、
    /// 四态答案与样式类必须同时存在；`data-i18n` 键必须在英文目录里可解析（不显键名）。
    #[test]
    fn chat_page_ships_tool_cards_and_four_state_approval() {
        for id in [
            "chat-tools",
            "chat-approvals",
            "tool-cards",
            "approval-list",
        ] {
            assert!(
                CHAT_HTML.contains(&format!("id=\"{id}\"")),
                "对话页缺少容器 {id}"
            );
        }
        for endpoint in ["/api/approvals/pending", "/api/approvals/decide"] {
            assert!(CHAT_JS.contains(endpoint), "对话页未接线 {endpoint}");
        }
        assert!(CHAT_JS.contains("ToolCallStarted") && CHAT_JS.contains("ToolCallFinished"));
        assert!(
            CHAT_JS.contains("output_text"),
            "工具卡必须消费文本正文 output_text（z.B.011／FR-727）"
        );
        for answer in [
            "approve_turn",
            "approve",
            "approve_remember",
            "reject_remember",
        ] {
            assert!(
                CHAT_JS.contains(&format!("\"{answer}\"")),
                "四态答案 {answer} 未接线"
            );
        }
        assert!(STYLES_CSS.contains(".tool-card"));
        assert!(STYLES_CSS.contains(".approval-card__actions"));

        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "web.tool.title",
            "web.tool.exec",
            "web.tool.running",
            "web.approval.title",
            "web.approval.tool",
            "web.approval.exec",
            "web.approval.reason",
            "web.approval.approve_turn",
            "web.approval.approve_once",
            "web.approval.remember",
            "web.approval.reject",
            "web.approval.decided",
            "web.approval.failed",
        ] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// 工具搜索开关（z.B.012／FR-810）：默认关，打开后请求体带 `toolSearch=true`。
    #[test]
    fn chat_page_ships_tool_search_toggle() {
        assert!(
            CHAT_HTML.contains("id=\"chat-tool-search\""),
            "对话页缺少工具搜索开关"
        );
        assert!(
            CHAT_JS.contains("chat-tool-search") && CHAT_JS.contains("body.toolSearch"),
            "开关未接线到请求体"
        );
        // 文案走 `/api/i18n` 文本层：两态键必须存在且英文目录可解析（不显键名）。
        assert!(
            CHAT_HTML.contains("data-i18n=\"gui.tool_search.off\"")
                && CHAT_JS.contains("gui.tool_search.on"),
            "开关文案未接入文本层"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in ["gui.tool_search.on", "gui.tool_search.off"] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// 编辑重发来源（v7／z.A.001／FR-810）：前端消费投影 `replacement_kind` 并以文本层
    /// 标记呈现；编辑提交把原消息输入类型带回服务端（解析在服务端单一解析器完成）。
    #[test]
    fn chat_page_marks_edited_user_rows() {
        assert!(
            CHAT_JS.contains("row.replacement_kind") && CHAT_JS.contains("web.projection.edited"),
            "编辑来源标记未接线"
        );
        assert!(
            CHAT_JS.contains("editOriginalKind"),
            "编辑重发必须带回原消息输入类型"
        );
        // 非文本意图命令回执（z.A.001）：Goal／压缩显示结果，副会话切到子会话。
        assert!(
            CHAT_JS.contains("web.chat.command_done")
                && CHAT_JS.contains("createSelectionSideSession")
                && CHAT_JS.contains("location.assign"),
            "意图命令回执或副会话切换未接线"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        assert_ne!(
            i18n.resolve("web.projection.edited"),
            "web.projection.edited",
            "英文目录缺键 web.projection.edited"
        );
    }

    /// 运行中再次提交的投喂路径（z.A.002／FR-808，ADR-100）：前端必须接
    /// `/api/chat/steer`，且投喂分支以 `running` 为前置（不新起 turn）；背压必须有
    /// 显式提示，不得静默丢弃用户输入。
    #[test]
    fn chat_page_steers_running_turn_instead_of_new_turn() {
        assert!(CHAT_JS.contains("/api/chat/steer"), "对话页未接线投喂端点");
        assert!(
            CHAT_JS.contains("if (running)") && CHAT_JS.contains("steerRunningTurn"),
            "运行中提交必须走投喂分支"
        );
        assert!(
            CHAT_JS.contains("投喂被拒绝"),
            "背压必须显式提示（不静默丢弃）"
        );
    }

    /// 设置页的审批规则面（T259／FR-751）：容器、端点与文案键齐备。
    /// 撤销入口存在不等于可撤销：服务端能力检查与审计由 `whcode-bin` 的路由测试覆盖。
    #[test]
    fn settings_page_ships_approval_rule_management() {
        for id in [
            "s-approvals",
            "approval-rules",
            "approval-rule-form",
            "approval-tool",
            "approval-rule",
        ] {
            assert!(
                SETTINGS_HTML.contains(&format!("id=\"{id}\"")),
                "设置页缺少容器 {id}"
            );
        }
        for endpoint in ["/api/approvals/rules", "/api/approvals/rules/revoke"] {
            assert!(SETTINGS_JS.contains(endpoint), "设置页未接线 {endpoint}");
        }
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "settings.approvals.title",
            "settings.approvals.hint",
            "settings.approvals.tool",
            "settings.approvals.rule",
            "settings.approvals.save",
            "settings.approvals.empty",
            "settings.approvals.revoke",
            "settings.approvals.revoked",
            "settings.approvals.saved",
            "settings.approvals.failed",
        ] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// 设置页的 B4 只读面板（T259／FR-749／FR-750）：容器、端点与文案键齐备。
    /// 动态键（`state.*`／`mcp.observed_ok`）由 JS 拼接，故在此显式枚举。
    #[test]
    fn settings_page_ships_readonly_panels() {
        for id in [
            "s-subagents",
            "subagent-runs",
            "s-skills",
            "skill-rows",
            "skill-warnings",
            "s-mcp",
            "mcp-rows",
        ] {
            assert!(
                SETTINGS_HTML.contains(&format!("id=\"{id}\"")),
                "设置页缺少容器 {id}"
            );
        }
        for endpoint in ["/api/subagents", "/api/skills", "/api/mcp"] {
            assert!(SETTINGS_JS.contains(endpoint), "设置页未接线 {endpoint}");
        }
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "settings.panels.subagents.title",
            "settings.panels.subagents.hint",
            "settings.panels.subagents.empty",
            "settings.panels.subagents.iterations",
            "settings.panels.skills.title",
            "settings.panels.skills.hint",
            "settings.panels.skills.empty",
            "settings.panels.skills.issues",
            "settings.panels.mcp.title",
            "settings.panels.mcp.hint",
            "settings.panels.mcp.empty",
            "settings.panels.mcp.unconfigured",
            "settings.panels.mcp.configured",
            "settings.panels.mcp.disabled",
            "settings.panels.mcp.observed_ok",
            "settings.panels.mcp.timeout",
            "settings.panels.mcp.tools",
            "settings.panels.state.running",
            "settings.panels.state.ok",
            "settings.panels.state.failed",
            "settings.panels.failed",
        ] {
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// RTL 镜像的前提：样式表只用逻辑属性（`margin-inline`／`padding-inline`），
    /// 不含物理 `left`／`right` 与 `text-align: left|right`——否则 `dir="rtl"` 只翻转
    /// 文本顺序而不翻转布局，阿拉伯语界面会出现错位。
    ///
    /// 这是一条**不变量**：新增样式若引入物理方向属性，本测试失败，须改成逻辑属性。
    #[test]
    fn stylesheet_uses_logical_direction_properties_only() {
        for forbidden in [
            "text-align: left",
            "text-align: right",
            "margin-left:",
            "margin-right:",
            "padding-left:",
            "padding-right:",
            "float: left",
            "float: right",
            "border-left:",
            "border-right:",
        ] {
            assert!(
                !STYLES_CSS.contains(forbidden),
                "styles.css 不得使用物理方向属性“{forbidden}”：改用 *-inline-* 逻辑属性（RTL 镜像）"
            );
        }
    }

    /// 文档语言与方向注入（T277）：繁体归一为 `zh-TW`，阿拉伯语／乌尔都语写 `rtl`，
    /// 其余写 `ltr`；方向属性不得与语言标记冲突。
    #[test]
    fn document_direction_follows_locale() {
        for (locale, lang, dir) in [
            ("ar", "ar", "rtl"),
            ("ur-PK", "ur", "rtl"),
            ("zh-HK", "zh-TW", "ltr"),
            ("ja-JP", "ja", "ltr"),
            // T478：pt-BR 已是内建目录；pt-PT 等非巴西区域仍归英语。
            ("pt-BR", "pt-BR", "ltr"),
            ("pt-PT", "en", "ltr"),
        ] {
            let html = with_direction(INDEX_HTML.to_string(), locale);
            assert!(
                html.contains(&format!("<html lang=\"{lang}\" dir=\"{dir}\"")),
                "{locale} 应注入 lang={lang} dir={dir}"
            );
        }
    }

    /// T469／FR-839：Web 对话面提供按模型声明的思考档位，并在提交时携带 `thinking_level`。
    #[test]
    fn chat_frontend_exposes_thinking_level_control() {
        assert!(CHAT_HTML.contains("id=\"chat-thinking\""), "档位控件存在");
        assert!(CHAT_JS.contains("thought_levels"), "档位来自目录声明");
        assert!(CHAT_JS.contains("thinking_level"), "选中档位进入请求体");
    }

    /// z.K.123／FR-839：思考档位展示文案对齐上游 `thoughtLevelLabels` 词表——
    /// 已知值走本地化词条（缺失回退中文静态文案），未知值回退剖面档位名或原始值；
    /// 词表的 9 个词条在英文目录里均可解析（不显键名）。
    #[test]
    fn chat_page_localizes_thought_level_labels() {
        assert!(CHAT_JS.contains("THOUGHT_LEVEL_LABELS"), "档位词表存在");
        assert!(
            CHAT_JS.contains("thoughtLevelLabel(level)"),
            "档位选项走本地化文案"
        );
        for alias in [
            "\"extra-high\"",
            "\"extra_high\"",
            "\"no_think\"",
            "\"no-think\"",
        ] {
            assert!(CHAT_JS.contains(alias), "别名 {alias} 必须归一");
        }
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        for key in [
            "gui.chat.thinking.level.off",
            "gui.chat.thinking.level.on",
            "gui.chat.thinking.level.minimal",
            "gui.chat.thinking.level.low",
            "gui.chat.thinking.level.medium",
            "gui.chat.thinking.level.high",
            "gui.chat.thinking.level.xhigh",
            "gui.chat.thinking.level.max",
            "gui.chat.thinking.level.ultra",
        ] {
            assert!(CHAT_JS.contains(key), "词表缺键 {key}");
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
    }

    /// z.K.123／FR-839：Web 思考档位控件——阶梯条、当前档位文案 aria-label、
    /// 窄屏工具提示切换与 `Ctrl+T` 循环。
    #[test]
    fn chat_page_ships_thought_level_ladder_and_cycle() {
        assert!(
            CHAT_HTML.contains("id=\"chat-thinking-control\""),
            "缺少思考档位控件容器"
        );
        assert!(
            CHAT_HTML.contains("id=\"chat-thinking-ladder\""),
            "缺少思考档位阶梯条容器"
        );
        for token in [
            "thoughtLevelLadder",
            "thoughtLevelNext",
            "syncThinkingControl",
            "setAttribute(\"aria-label\"",
            "event.ctrlKey",
            "thinkingLadder",
        ] {
            assert!(CHAT_JS.contains(token), "chat.js 缺少 {token}");
        }
        assert!(
            STYLES_CSS.contains(".thinking-ladder")
                && STYLES_CSS.contains(".thinking-ladder__step.is-filled"),
            "缺少阶梯条样式"
        );
        assert!(
            STYLES_CSS.contains(".thinking-ladder[hidden]"),
            "hidden 必须优先于阶梯条布局"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        assert_ne!(
            i18n.resolve("gui.chat.thinking"),
            "gui.chat.thinking",
            "英文目录缺键 gui.chat.thinking"
        );
    }

    /// 服务端默认主题注入（T175）：合法值原样、非法值回落 whcode-night（默认主题，
    /// 2026-11-06 用户批准）；六套主题的精确色值由 styles.css 的 data-theme 块承载
    /// （静态审计，不依赖浏览器），并与 `whcode_domain::theme_tokens` 单一事实源
    /// 逐值对照（FR-740 契约：本文件是受校验产物，篡改 CSS 色值即失败）。
    #[test]
    fn default_theme_is_injected_and_validated() {
        for (input, expected) in [
            ("eink-day", "eink-day"),
            ("terminal-green", "terminal-green"),
            ("whcode-day", "whcode-day"),
            ("whcode-night", "whcode-night"),
            ("neon-pink", "whcode-night"),
        ] {
            let html = with_default_theme(INDEX_HTML.to_string(), input);
            assert!(
                html.contains(&format!("<html lang=\"zh-CN\" data-theme=\"{expected}\">")),
                "{input} 应注入 data-theme={expected}"
            );
        }
        for theme in THEMES {
            assert!(
                STYLES_CSS.contains(&format!("[data-theme=\"{theme}\"]")),
                "styles.css 缺主题块 {theme}"
            );
        }
        // 既有四套铁律色值（AGENTS.md §6，一个值都不许动）。
        for hex in ["#ffffff", "#000000", "#e6e6e6", "#00ff00"] {
            assert!(STYLES_CSS.contains(hex), "styles.css 缺色值 {hex}");
        }
        // FR-740 契约：whcode 系与既有四套的 bg/fg 全部对照单一事实源。
        let tokens = whcode_domain::theme_tokens::WHCODE;
        for theme in tokens {
            let block = STYLES_CSS
                .split(&format!("[data-theme=\"{}\"]", theme.name))
                .nth(1)
                .expect("styles.css 缺 whcode 主题块");
            let block = &block[..block.find('}').expect("主题块必须闭合")];
            assert!(
                block.contains(&format!("--bg: {};", theme.background)),
                "{} 缺 --bg {}",
                theme.name,
                theme.background
            );
            assert!(
                block.contains(&format!("--fg: {};", theme.foreground)),
                "{} 缺 --fg {}",
                theme.name,
                theme.foreground
            );
        }
        for (name, background, foreground) in whcode_domain::theme_tokens::LEGACY_THEMES {
            let block = STYLES_CSS
                .split(&format!("[data-theme=\"{name}\"]"))
                .nth(1)
                .expect("styles.css 缺既有主题块");
            let block = &block[..block.find('}').expect("主题块必须闭合")];
            assert!(
                block.contains(&format!("--bg: {background};"))
                    && block.contains(&format!("--fg: {foreground};")),
                "{name} 的 bg/fg 必须与铁律值一致"
            );
        }
    }

    /// T260／FR-622：diff 呈现形态——whcode 系行色与终端调色板同源，既有四套回退
    /// 前景色（不新增主题外颜色）；`+`／`-`／上下文类名与标记字符并存。
    #[test]
    fn diff_presentation_uses_frozen_palette_and_markers() {
        for theme in whcode_domain::theme_tokens::WHCODE {
            let palette = theme.terminal.expect("whcode 主题已冻结终端调色板");
            let block = STYLES_CSS
                .split(&format!("[data-theme=\"{}\"]", theme.name))
                .nth(1)
                .expect("styles.css 缺 whcode 主题块");
            let block = &block[..block.find('}').expect("主题块必须闭合")];
            assert!(
                block.contains(&format!("--diff-added: {};", palette.green)),
                "{} 的 --diff-added 必须与终端调色板同源",
                theme.name
            );
            assert!(
                block.contains(&format!("--diff-removed: {};", palette.red)),
                "{} 的 --diff-removed 必须与终端调色板同源",
                theme.name
            );
        }
        for class in [
            ".diff-line {",
            ".diff-line.add",
            ".diff-line.del",
            ".diff-line.ctx",
        ] {
            assert!(STYLES_CSS.contains(class), "styles.css 缺 {class}");
        }
        assert!(
            STYLES_CSS.contains("var(--diff-added, var(--fg))")
                && STYLES_CSS.contains("var(--diff-removed, var(--fg))"),
            "既有四套主题没有 diff 变量，必须回退前景色"
        );
        for class in ["diff-line add", "diff-line del", "diff-line ctx"] {
            assert!(APP_JS.contains(class), "app.js 未按标记分类 {class}");
        }
    }

    /// T251：对话页路由可达＋render_chat 注入主题与历史（历史 HTML 由调用方转义，
    /// 注入点原文保留）＋认证分支不注入业务数据。
    #[test]
    fn chat_page_routes_and_render_escapes_history() {
        for (path, content_type) in [("/chat", "text/html"), ("/chat.js", "text/javascript")] {
            let (actual_type, body) =
                static_asset(path).unwrap_or_else(|| panic!("{path} 必须可达"));
            assert!(
                actual_type.starts_with(content_type),
                "{path}: {actual_type}"
            );
            assert!(!body.is_empty(), "{path} 不得为空资产");
        }
        let html = render_chat(
            "<p data-role=\"entry\"><strong>[user]</strong> &lt;脚本&gt;</p>",
            "whcode-night",
        );
        assert!(
            html.contains("data-theme=\"whcode-night\""),
            "对话页必须注入默认主题"
        );
        assert!(
            html.contains("&lt;脚本&gt;") && !html.contains("<脚本>"),
            "注入点保留调用方已转义的历史"
        );
        assert!(html.contains("chat.js"), "脚本引用必须在位");
        let auth = render_chat_auth_required("whcode-night");
        assert!(auth.contains("认证已启用"), "认证分支必须显式说明");
        assert!(
            !auth.contains("data-role=\"entry\""),
            "认证分支不得注入业务数据"
        );
    }

    /// T440／FR-811：会话页共享滚动视口＋sticky composer＋统一主列宽度。
    /// 结构断言只证明布局骨架存在；视觉与交互仍由浏览器冒烟与预算审计承担。
    #[test]
    fn chat_page_uses_shared_scroll_viewport_with_sticky_composer() {
        let viewport = CHAT_HTML
            .find("id=\"conversation-viewport\"")
            .expect("缺少共享滚动视口");
        let timeline = CHAT_HTML
            .find("id=\"chat-history\"")
            .expect("缺少消息时间线");
        let dock = CHAT_HTML
            .find("class=\"conversation__dock\"")
            .expect("缺少 composer dock");
        let form = CHAT_HTML.find("id=\"chat-form\"").expect("缺少发送表单");
        assert!(viewport < timeline, "时间线必须在视口内");
        assert!(timeline < dock, "dock 必须在时间线之后");
        assert!(dock < form, "表单必须在 dock 内");
        assert!(
            CHAT_HTML.contains("data-conversation-layout"),
            "缺少会话布局标记"
        );
        assert!(
            CHAT_HTML.contains("class=\"conversation__gap\""),
            "缺少视口外底部留白"
        );
        assert!(STYLES_CSS.contains(".conversation__viewport"));
        assert!(STYLES_CSS.contains("position: sticky"));
        assert!(STYLES_CSS.contains("bottom: 0"));
        assert!(STYLES_CSS.contains("height: 16px"));
        assert!(STYLES_CSS.contains("calc(100% - 96px)"));
        assert!(STYLES_CSS.contains("calc(100% - 384px)"));
        assert!(STYLES_CSS.contains("56rem"));
        assert!(STYLES_CSS.contains("72rem"));
        assert!(
            CHAT_JS.contains("getElementById(\"chat-history\")"),
            "实时尾必须追加到时间线"
        );
        assert!(
            CHAT_JS.contains("scrollTop = viewport.scrollHeight"),
            "底部跟随必须作用于共享视口"
        );
    }

    /// G1-01／G1-02（FR-810）：投影资产可达、会话页接入投影模块、渲染锚点在位。
    /// 结构断言只证明接线存在；reducer 语义由 `projection.js` 的纯逻辑与 Rust
    /// `ProjectionStore` 契约测试（同语义）共同承担。
    #[test]
    fn chat_page_wires_projection_module_and_renders_rows() {
        let (content_type, body) = static_asset("/projection.js").expect("/projection.js 必须可达");
        assert!(
            content_type.starts_with("text/javascript"),
            "{content_type}"
        );
        assert!(!body.is_empty(), "/projection.js 不得为空资产");
        assert!(
            CHAT_HTML.contains("id=\"chat-projection\""),
            "会话页必须有投影行容器"
        );
        assert!(
            CHAT_JS.contains("from \"./projection.js\""),
            "chat.js 必须以 ESM 导入投影 reducer"
        );
        for frame in [
            "projection.snapshot",
            "projection.resume",
            "projection.delta",
            "projection.resync",
        ] {
            assert!(CHAT_JS.contains(frame), "chat.js 必须处理投影帧 {frame}");
        }
        // 投影模块导出与语义锚点：快照原子替换、迟到帧丢弃、gap／epoch 重同步。
        for marker in [
            "export class ProjectionStore",
            "applySnapshot",
            "applyDelta",
            "applyResume",
            "needsResync",
            "export function turnStateKey",
        ] {
            assert!(
                PROJECTION_JS.contains(marker),
                "projection.js 缺少 {marker}"
            );
        }
        assert!(
            PROJECTION_JS.contains("to_seq <= this.seq"),
            "projection.js 必须丢弃迟到／重复帧"
        );
        assert!(
            PROJECTION_JS.contains("from_seq !== this.seq"),
            "projection.js 必须在 gap 时要求重同步"
        );
        assert!(
            PROJECTION_JS.contains("schema_version !== PROJECTION_SCHEMA_VERSION"),
            "projection.js 必须拒绝不认识的 schema 版本"
        );
    }

    /// z.M.109／FR-834：轮次导航 rail 与用户行复制入口（结构断言；交互由浏览器冒烟承担）。
    #[test]
    fn chat_page_ships_query_rail_and_user_copy_entry() {
        assert!(
            CHAT_HTML.contains("id=\"chat-rail\""),
            "缺少轮次导航 rail 容器"
        );
        assert!(
            CHAT_HTML.contains("class=\"query-rail\""),
            "缺少 rail 容器标记"
        );
        assert!(
            CHAT_JS.contains("collectRailQueries"),
            "chat.js 必须从投影 rows 派生 query 目录"
        );
        assert!(
            CHAT_JS.contains("scrollIntoView("),
            "rail 点击必须滚动到对应 query"
        );
        assert!(
            CHAT_JS.contains("prefers-reduced-motion"),
            "rail 滚动必须尊重减少动态偏好"
        );
        assert!(CHAT_JS.contains("renderRail();"), "投影渲染后必须重建 rail");
        assert!(CHAT_JS.contains("proj-copy"), "用户行必须带复制按钮");
        assert!(
            CHAT_JS.contains("web.chat.copy_failed"),
            "复制失败必须落显式文案"
        );
        assert!(
            CHAT_JS.contains("web.rail.empty_reply"),
            "rail 摘要必须覆盖空回复文案"
        );
        assert!(
            STYLES_CSS.contains("container: conversation / inline-size;"),
            "会话容器必须声明为查询容器"
        );
        assert!(
            STYLES_CSS.contains("@container conversation (min-width: 800px)"),
            "rail 必须在 800px 容器阈值后才显示"
        );
        assert!(
            STYLES_CSS.contains(".query-rail__bar"),
            "缺少 rail 横条样式"
        );
        assert!(STYLES_CSS.contains("scaleX(3)"), "悬停峰值必须达到 24px");
        assert!(
            STYLES_CSS.contains("@keyframes query-rail-enter"),
            "缺少横条入场动画"
        );
    }

    /// z.M.079／FR-812：Web 错误横幅（pane-local 关闭、指纹与有界 dismissed）。
    #[test]
    fn chat_page_ships_error_banner_with_bounded_dismissals() {
        assert!(
            CHAT_HTML.contains("id=\"chat-error-banner\""),
            "缺少错误横幅容器"
        );
        assert!(
            CHAT_HTML.contains("id=\"chat-error-banner-dismiss\""),
            "缺少错误横幅关闭按钮"
        );
        assert!(
            CHAT_JS.contains("showErrorBanner") && CHAT_JS.contains("dismissErrorBanner"),
            "chat.js 必须实现错误横幅显示与关闭"
        );
        assert!(
            CHAT_JS.contains("MAX_DISMISSED_ERRORS = 20"),
            "dismissed 指纹上限必须为 20"
        );
        assert!(
            CHAT_JS.contains("dismissedErrorKeys"),
            "关闭状态必须是 pane-local 列表"
        );
        assert!(
            STYLES_CSS.contains(".error-banner[hidden]"),
            "hidden 必须优先于 flex 布局"
        );
    }

    /// z.M.096／FR-812：Web 空态问候与三条建议提示（本地小时、点击只预填）。
    #[test]
    fn chat_page_ships_empty_greeting_and_suggestions() {
        assert!(CHAT_HTML.contains("id=\"chat-empty\""), "缺少空态问候容器");
        assert!(
            CHAT_HTML.contains("id=\"chat-empty-suggestions\""),
            "缺少建议提示列表"
        );
        assert!(
            CHAT_JS.contains("greetingKeyForHour"),
            "chat.js 必须按本地小时选择问候"
        );
        assert!(
            CHAT_JS.contains("gui.chat.greeting.early")
                && CHAT_JS.contains("gui.chat.greeting.late"),
            "chat.js 必须覆盖六时段问候键"
        );
        assert!(
            CHAT_JS.contains("gui.chat.suggest.explain")
                && CHAT_JS.contains("gui.chat.suggest.review_changes"),
            "chat.js 必须覆盖三条建议提示键"
        );
        assert!(
            CHAT_JS.contains("promptInput.value = t(key"),
            "点击建议必须只预填 Composer"
        );
        assert!(
            STYLES_CSS.contains(".chat-empty[hidden]"),
            "hidden 必须优先于空态布局"
        );
    }

    /// z.M.083／FR-815：Web composer `/` 候选面板（三组：命令／技能／子代理；命令目录
    /// 由服务端注入的共享目录提供，选中只改输入框）。
    #[test]
    fn chat_page_ships_slash_panel_with_shared_catalogue() {
        assert!(
            CHAT_HTML.contains("id=\"chat-slash\""),
            "缺少 `/` 候选面板容器"
        );
        assert!(
            CHAT_HTML.contains(CHAT_SLASH_CATALOG_MARKER),
            "缺少 `/` 目录注入点"
        );
        let rendered = render_chat("", "whcode-night");
        assert!(
            rendered.contains("id=\"chat-slash-catalog\""),
            "服务端必须注入共享目录 JSON"
        );
        for command in whcode_app::slash::SLASH_COMMANDS {
            assert!(
                rendered.contains(&format!("\"name\":\"{}\"", command.name)),
                "目录缺少命令 {}",
                command.name
            );
            let i18n =
                whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
            assert_ne!(
                i18n.resolve(command.description_key),
                command.description_key,
                "英文目录缺键 {}",
                command.description_key
            );
        }
        assert!(
            CHAT_JS.contains("SLASH_MENTION_LIMIT = 8"),
            "技能与子代理候选必须与 `$` 面板同界（≤8 项）"
        );
        assert!(
            CHAT_JS.contains("slashQuery") && CHAT_JS.contains("slashGroups"),
            "chat.js 必须实现 `/` 查询与三组过滤"
        );
        assert!(
            CHAT_JS.contains("scoreFuzzy") && CHAT_JS.contains("rankSlashItems"),
            "三组候选按共享模糊评分排序（前缀／子串／子序列，同分保持目录顺序）"
        );
        assert!(
            CHAT_JS.contains("slashNeedsBest") && CHAT_JS.contains("slashScores.indexOf"),
            "有 query 时全局键盘默认选中按统一评分选择最佳项"
        );
        assert!(
            CHAT_JS.contains("gui.slash.group.commands")
                && CHAT_JS.contains("gui.slash.group.skills")
                && CHAT_JS.contains("gui.slash.group.subagents"),
            "三组标题必须走本地化目录"
        );
        assert!(
            CHAT_JS.contains("`/${item.name} `") && CHAT_JS.contains("`$${item.name} `"),
            "选中命令补 `/name `、选中技能补 `$name `（不新增 `/skill` 协议）"
        );
        assert!(
            STYLES_CSS.contains(".chat-slash[hidden]"),
            "hidden 必须优先于面板布局"
        );
    }

    /// z.M.083／FR-815：输入首字符顿号纠正（上游 `slash-command-leading-dunhao-alias`）——
    /// 仅 `beforeinput` 的真实 `insertText` 且插入位置在全文开头时把 `、` 换成 `/`；
    /// 粘贴、程序预填与正文中间位置不替换。
    #[test]
    fn chat_page_normalizes_leading_dunhao_to_slash() {
        assert!(
            CHAT_JS.contains("addEventListener(\"beforeinput\""),
            "chat.js 必须监听 beforeinput"
        );
        assert!(
            CHAT_JS.contains("event.inputType !== \"insertText\"")
                && CHAT_JS.contains("event.data !== \"、\""),
            "只处理真实输入 `insertText` 且 data 为顿号"
        );
        assert!(
            CHAT_JS.contains("promptInput.selectionStart !== 0")
                && CHAT_JS.contains("promptInput.selectionEnd !== 0"),
            "仅在全文开头空选区时替换（正文中间位置不替换）"
        );
        assert!(
            CHAT_JS.contains("`/${promptInput.value}`"),
            "替换后首字符为 ASCII `/`"
        );
    }

    /// z.H.034／FR-820：Web 技能 mention 的 `$`／`¥`／`￥` 触发（上游
    /// `chat-input-yen-skill-alias`）——别名只影响触发识别，不改写手输字符；
    /// 选中后只把末尾 token 替换为 `$name `。
    #[test]
    fn chat_page_supports_yen_skill_mention_alias() {
        assert!(
            CHAT_JS.contains("const mentionQuery"),
            "chat.js 必须实现技能 mention 触发查询"
        );
        assert!(
            CHAT_JS.contains("first !== \"$\"")
                && CHAT_JS.contains("first !== \"¥\"")
                && CHAT_JS.contains("first !== \"￥\""),
            "`$`／`¥`／`￥` 均作为触发别名"
        );
        assert!(
            CHAT_JS.contains("const replaceTrailingMention")
                && CHAT_JS.contains("replaceTrailingMention(promptInput.value, item.name)"),
            "选中候选只替换末尾 mention token，保留前文"
        );
        assert!(
            CHAT_JS.contains("slashPickMode === \"mention\""),
            "mention 模式复用候选面板"
        );
    }

    /// 上游 `chat-composer-placeholder`：输入框占位文案按运行态与消息历史分流
    /// （运行中提示排队；新会话空消息显示完整能力提示；已有会话与投影等待期显示追问提示）。
    #[test]
    fn chat_page_ships_stateful_composer_placeholder() {
        assert!(
            CHAT_JS.contains("const syncPromptPlaceholder"),
            "chat.js 必须实现占位文案同步"
        );
        for key in [
            "gui.chat.placeholder.new",
            "gui.chat.placeholder.followup",
            "gui.chat.placeholder.busy",
        ] {
            assert!(CHAT_JS.contains(key), "占位文案必须走 i18n 键 {key}");
            let i18n =
                whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
            assert_ne!(i18n.resolve(key), key, "英文目录缺键 {key}");
        }
        assert!(
            CHAT_JS.contains("projectionReady && projection.rows.length === 0"),
            "投影已就绪且无消息才显示新任务占位"
        );
    }

    /// z.M.140／FR-812：Web 任务空结果态（上游 `task-empty-result-state`）。
    #[test]
    fn chat_page_ships_task_empty_result_state() {
        assert!(
            CHAT_HTML.contains("id=\"chat-empty-result\""),
            "缺少空结果提示容器"
        );
        assert!(
            CHAT_JS.contains("const emptyResult = Boolean(session)")
                && CHAT_JS.contains("&& projectionReady")
                && CHAT_JS.contains("&& errorBanner?.hidden !== false"),
            "空结果态必须门控会话、投影就绪、运行态与错误横幅"
        );
        assert!(
            CHAT_HTML.contains("data-i18n=\"gui.chat.empty_result\""),
            "空结果提示必须走 i18n 键"
        );
        let i18n =
            whcode_domain::i18n::I18n::load("en", whcode_domain::i18n::LocaleSource::Explicit);
        assert_ne!(
            i18n.resolve("gui.chat.empty_result"),
            "gui.chat.empty_result",
            "英文目录缺键 gui.chat.empty_result"
        );
        assert!(
            STYLES_CSS.contains(".chat-empty__result"),
            "缺少空结果提示样式"
        );
    }

    /// z.M.073／FR-815：Web 平台主修饰键（Apple 只认 Command，其他只认 Ctrl；同按不匹配）。
    #[test]
    fn app_page_ships_platform_primary_shortcuts() {
        assert!(
            APP_JS.contains("isApplePlatform"),
            "app.js 必须声明平台判断"
        );
        assert!(
            APP_JS.contains("event.metaKey") && APP_JS.contains("event.ctrlKey"),
            "主修饰键必须区分 Command 与 Ctrl"
        );
        assert!(
            APP_JS.contains("if (!primary || secondary) return false;"),
            "Command 与 Ctrl 同按不得匹配"
        );
        assert!(
            APP_JS.contains("Boolean(event.shiftKey) !== shift"),
            "Primary + Shift 变体必须沿用主修饰键规则"
        );
        assert!(
            APP_JS.contains("session-search") && APP_JS.contains("session-title"),
            "工作区快捷键必须落到既有入口"
        );
    }

    /// z.M.089／FR-816：Web 供应商两栏（两级分组与 56px 图标栏）。
    #[test]
    fn settings_page_ships_provider_groups_and_narrow_icon_rail() {
        assert!(
            SETTINGS_JS.contains("providers-group"),
            "settings.js 必须渲染分组标题"
        );
        assert!(
            SETTINGS_JS.contains("gui.settings.providers.preset")
                && SETTINGS_JS.contains("gui.settings.providers.custom"),
            "settings.js 必须使用预制／自定义分组键"
        );
        assert!(
            STYLES_CSS.contains("grid-template-columns: 224px minmax(0, 1fr)"),
            "宽窗口左栏必须为 224px"
        );
        assert!(
            STYLES_CSS.contains(".providers-item__label"),
            "缺少窄屏隐藏文字的标签类"
        );
        assert!(
            STYLES_CSS.contains("@media (max-width: 767px)"),
            "缺少窄窗口 56px 图标栏断点"
        );
    }

    /// z.A.001（FR-810）：Web reducer 的 schema 常量必须与 Rust 端逐值相等。
    ///
    /// 只断言“拒绝不认识版本”的结构片段拦不住数值漂移：Rust v5、Web v4 时客户端会
    /// 对每一帧返回 `schema_mismatch`，而结构断言仍全绿。这里解析出 JS 常量值并比较。
    #[test]
    fn projection_schema_version_matches_rust_constant() {
        let declared = PROJECTION_JS
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix("export const PROJECTION_SCHEMA_VERSION = ")
                    .map(|rest| rest.trim_end_matches(';').trim().to_string())
            })
            .expect("projection.js 必须声明 export const PROJECTION_SCHEMA_VERSION");
        assert_eq!(
            declared.parse::<u32>().expect("常量必须是十进制整数"),
            whcode_app::projection::PROJECTION_SCHEMA_VERSION,
            "projection.js 的 schema 版本必须与 Rust `PROJECTION_SCHEMA_VERSION` 一致"
        );
    }

    /// z.A.001（FR-810）：v5 快照级字段必须由浏览器 reducer 透传——快照与增量都读，
    /// 且新增字段名与 Rust 序列化名（snake_case）一致。
    #[test]
    fn projection_assets_carry_active_input_fields() {
        for marker in ["active_input_client_id", "active_input_interrupted"] {
            assert!(
                PROJECTION_JS.contains(marker),
                "projection.js 必须消费快照级字段 {marker}"
            );
        }
        assert!(
            PROJECTION_JS.contains("this.activeInputClientId")
                && PROJECTION_JS.contains("this.activeInputInterrupted"),
            "projection.js 必须在 store 状态里保留快照级字段"
        );
        assert!(
            PROJECTION_JS.contains("active_input_client_id\" in snapshot")
                || PROJECTION_JS.contains("active_input_client_id\" in delta"),
            "projection.js 必须显式判定字段存在，不用 undefined 冒充缺席"
        );
    }

    /// G1-03 负极性（FR-810）：turn 头状态词表封闭——只有 `completed_success` 映射到
    /// “已完成”；`running`／未知状态绝不显示完成。渲染端不做“消息齐了就已完成”的推导。
    #[test]
    fn projection_turn_state_only_completes_on_success_state() {
        assert!(
            PROJECTION_JS.contains("case \"completed_success\":")
                && PROJECTION_JS.contains("web.projection.turn_completed_success"),
            "只有 completed_success 映射到已完成文案"
        );
        assert!(
            PROJECTION_JS.contains("case \"running\":")
                && PROJECTION_JS.contains("web.projection.turn_running"),
            "running 必须映射到进行中文案"
        );
        // 兜底分支必须是 unknown：未知状态不得落到完成文案。
        let fallback = PROJECTION_JS
            .rsplit("function turnStateKey")
            .next()
            .unwrap_or_default();
        assert!(
            fallback.contains("web.projection.turn_unknown"),
            "turnStateKey 的兜底必须是 unknown"
        );
    }

    /// G1-03 端到端（负极性）：没有 `TurnFinished` 时投影行保持 `running`，渲染
    /// 只依据行内 `state` 字段——`chat.js` 不得出现按消息数／角色推导完成的逻辑。
    #[test]
    fn projection_js_does_not_infer_completion() {
        for forbidden in [
            "length === 0 ? \"completed",
            "state = \"completed_success\"",
            "state = \"completed\"",
        ] {
            assert!(
                !CHAT_JS.contains(forbidden) && !PROJECTION_JS.contains(forbidden),
                "渲染端不得推导完成态：{forbidden}"
            );
        }
        assert!(
            CHAT_JS.contains("row.state"),
            "turn 头状态必须直接取投影行的 state 字段"
        );
    }

    /// T446／FR-817：markdown 最小集资产可达、chat.js 接入、规则与 GUI 同口径，
    /// 且只用 textContent 构造节点（模型正文不可信，禁止 innerHTML）。
    #[test]
    fn chat_page_renders_assistant_markdown_minimal_set() {
        let (content_type, body) = static_asset("/markdown.js").expect("/markdown.js 必须可达");
        assert!(
            content_type.starts_with("text/javascript"),
            "{content_type}"
        );
        assert!(!body.is_empty(), "/markdown.js 不得为空资产");
        assert!(
            CHAT_JS.contains("from \"./markdown.js\""),
            "chat.js 必须以 ESM 导入 markdown 最小集"
        );
        assert!(
            CHAT_JS.contains("markdownNodes(row.text ?? \"\")"),
            "assistant 正文必须经 markdown 渲染"
        );
        for marker in [
            "export const splitInlineCode",
            "export const projectMarkdown",
            "export const markdownNodes",
            "inFence",
            "startsWith(\"```\")",
            "startsWith(\"- \")",
            "startsWith(\"* \")",
        ] {
            assert!(
                MARKDOWN_JS.contains(marker),
                "markdown.js 缺少锚点：{marker}"
            );
        }
        assert!(
            !MARKDOWN_JS.contains("innerHTML"),
            "只允许 textContent 构造节点，禁止拼接 innerHTML"
        );
        assert!(
            !MARKDOWN_JS.contains("mermaid.render") && !MARKDOWN_JS.contains("import mermaid"),
            "mermaid 不在最小集内，不得引入渲染库"
        );
    }

    /// z.M.087／FR-817：markdown 扩展块（有序列表／引用块／GFM 表格／删除线）资产锚点；
    /// 表格输出 table／thead／tbody，引用块用 blockquote，删除线用 `<del>`，仍禁止 innerHTML。
    #[test]
    fn chat_page_renders_markdown_extended_blocks() {
        for marker in [
            "splitPipeCells",
            "isDelimiterCell",
            "orderedMarker",
            "splitStrike",
            "safeImageUrl",
            "table-header",
            "table-row",
            "document.createElement(\"table\")",
            "tag = \"blockquote\"",
            "document.createElement(\"del\")",
            "document.createElement(\"img\")",
            "proj-md__img",
        ] {
            assert!(
                MARKDOWN_JS.contains(marker),
                "markdown.js 缺少扩展块锚点：{marker}"
            );
        }
        assert!(
            !MARKDOWN_JS.contains("innerHTML"),
            "扩展块同样只允许 textContent 构造节点"
        );
    }

    /// z.M.088／FR-816：设置页导航与搜索资产锚点（Web 侧二级导航 pills + 过滤输入）。
    #[test]
    fn settings_page_ships_secondary_nav_and_search() {
        for marker in [
            "settings-nav",
            "settings-search",
            "settings-nav__link",
            "wireSettingsNav",
        ] {
            assert!(
                SETTINGS_HTML.contains(marker)
                    || SETTINGS_JS.contains(marker)
                    || STYLES_CSS.contains(marker),
                "设置页缺少导航/搜索锚点：{marker}"
            );
        }
    }
    /// 不识别）、菜单语义（打开组→分隔线→复制组）、键盘与剪贴板失败警告。“在桌面端中
    /// 打开”对应桌面内置浏览器，本仓无内嵌浏览器（ADR-026／LIC-017），不伪造该入口。
    #[test]
    fn chat_page_ships_message_link_context_menu() {
        for marker in [
            "export const splitLinks",
            "export const trimLinkTail",
            "https?:\\/\\/[^\\s<>\"'`]+",
            "proj-md__link",
            "\"target\", \"_blank\"",
            "\"rel\", \"noopener noreferrer\"",
        ] {
            assert!(
                MARKDOWN_JS.contains(marker),
                "markdown.js 缺少链接锚点：{marker}"
            );
        }
        assert!(
            !MARKDOWN_JS.contains("javascript"),
            "链接识别不得包含脚本伪协议"
        );
        assert!(
            !MARKDOWN_JS.contains("window.open") && !MARKDOWN_JS.contains("clipboard"),
            "markdown.js 只做投影，不承担交互（右键菜单在 chat.js）"
        );
        for marker in [
            "a.proj-md__link",
            "contextmenu",
            "web.link_menu.open_browser",
            "web.link_menu.copy\"",
            "web.link_menu.copy_failed",
            "web.link_menu.label",
            "ctx-menu__sep",
            "\"role\", \"menu\"",
            "\"role\", \"menuitem\"",
            "\"role\", \"separator\"",
            "navigator.clipboard.writeText",
            "noopener,noreferrer",
            "ArrowDown",
            "\"Escape\"",
        ] {
            assert!(
                CHAT_JS.contains(marker),
                "chat.js 缺少链接菜单锚点：{marker}"
            );
        }
        let open = CHAT_JS
            .find("web.link_menu.open_browser")
            .expect("打开项文案");
        let separator = CHAT_JS.find("ctx-menu__sep").expect("分隔线");
        let copy = CHAT_JS.find("web.link_menu.copy\"").expect("复制项文案");
        assert!(
            open < separator && separator < copy,
            "菜单顺序必须为 打开 → 分隔线 → 复制"
        );
    }

    /// z.M.080／FR-780：Web 内容检索面板接 `/api/search`（有界 20，点选切换会话，
    /// `ranked=false` 显式标注子串匹配）；侧栏过滤/排序控件在启动时接线一次。
    #[test]
    fn web_ships_content_search_panel_and_session_controls_wiring() {
        for marker in [
            "id=\"content-search-form\"",
            "id=\"content-search\"",
            "id=\"content-search-hits\"",
            "id=\"content-search-status\"",
            "web.content.label",
        ] {
            assert!(
                INDEX_HTML.contains(marker),
                "index.html 缺少内容检索锚点：{marker}"
            );
        }
        for marker in [
            "/api/search?",
            "web.content.result",
            "web.content.substring",
            "web.content.failed",
            "content-search-form",
            "wireContentSearch",
        ] {
            assert!(APP_JS.contains(marker), "app.js 缺少内容检索锚点：{marker}");
        }
        assert_eq!(
            APP_JS.matches("wireSessionControls();").count(),
            1,
            "侧栏控件接线必须只在启动时调用一次（重复调用会叠加监听器）"
        );
        assert!(
            APP_JS.contains("wireContentSearch();"),
            "内容检索面板必须在启动路径接线"
        );
    }

    /// z.M.084／FR-811：Web 草稿持久化与 prompt 历史接线——输入去抖保存（空正文清空）、
    /// 进入加载、发送成功清空并写入历史；历史 localStorage 有界 30、连续去重、↑/↓ 浏览。
    #[test]
    fn chat_page_persists_draft_and_prompt_history() {
        for marker in [
            "/api/sessions/draft",
            "/api/sessions/draft/load",
            "whcode-prompt-history",
            "PROMPT_HISTORY_LIMIT = 30",
            "\"ArrowUp\"",
            "\"ArrowDown\"",
            "persistDraft",
            "pushPromptHistory",
            "scheduleDraftSave",
            "loadDraft",
        ] {
            assert!(
                CHAT_JS.contains(marker),
                "chat.js 缺少草稿/历史锚点：{marker}"
            );
        }
    }

    /// z.O.099／FR-844：Web 会话分享两段式确认——预检→令牌→确认导出；撤销预检→确认删除；
    /// 取消不落盘；路径为工作区相对路径（由服务端拒绝越界与覆盖）。
    #[test]
    fn web_ships_share_two_step_confirmation() {
        for marker in [
            "id=\"share-block\"",
            "id=\"share-out\"",
            "id=\"share-plan\"",
            "id=\"share-plan-view\"",
            "id=\"share-confirm\"",
            "id=\"share-cancel\"",
            "id=\"share-revoke-path\"",
            "id=\"share-revoke-plan\"",
            "id=\"share-revoke-view\"",
            "id=\"share-revoke-confirm\"",
            "id=\"share-revoke-cancel\"",
            "id=\"share-status\"",
            "web.share.out",
        ] {
            assert!(
                INDEX_HTML.contains(marker),
                "index.html 缺少分享锚点：{marker}"
            );
        }
        for marker in [
            "/api/sessions/share/plan",
            "/api/sessions/share/export",
            "/api/sessions/share/revoke/plan",
            "/api/sessions/share/revoke",
            "web.share.plan_required",
            "web.share.out_required",
            "web.share.revoke_plan_required",
            "planShareExport",
            "confirmShareExport",
            "cancelShareExport",
            "planShareRevoke",
            "confirmShareRevoke",
            "cancelShareRevoke",
        ] {
            assert!(APP_JS.contains(marker), "app.js 缺少分享锚点：{marker}");
        }
    }

    /// G1-02（FR-810）：`projection.js` 读取的线格式字段固定——快照
    /// `schema_version`／`epoch`／`seq`／`rows[].kind`／`truncated`，增量
    /// `epoch`／`from_seq`／`to_seq`／`ops[].op`／`row_id`／`row`。改字段名必须同步
    /// 前端与本测试，否则先红。
    #[test]
    fn projection_wire_format_matches_browser_reducer() {
        use whcode_app::projection::{DeltaOp, ProjectionDelta, ProjectionRow, ProjectionSnapshot};

        let snapshot = ProjectionSnapshot {
            schema_version: whcode_app::projection::PROJECTION_SCHEMA_VERSION,
            session_id: "S-1".to_string(),
            epoch: "ep-1".to_string(),
            seq: 7,
            rows: vec![ProjectionRow::UserInput {
                message_id: "MSG-1".to_string(),
                text: "你好".to_string(),
                ts_us: 10,
                can_edit: true,
                replacement_kind: Some("sendText".to_string()),
                attachments: Vec::new(),
            }],
            truncated: false,
            latest_file_changes: None,
            completed_activity_count: 0,
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        let value = serde_json::to_value(&snapshot).expect("快照序列化");
        for key in [
            "schema_version",
            "session_id",
            "epoch",
            "seq",
            "rows",
            "truncated",
            "completed_activity_count",
        ] {
            assert!(value.get(key).is_some(), "快照缺字段 {key}");
        }
        assert_eq!(value["rows"][0]["kind"], "user_input");
        assert_eq!(value["rows"][0]["message_id"], "MSG-1");

        let delta = ProjectionDelta {
            epoch: "ep-1".to_string(),
            from_seq: 7,
            to_seq: 8,
            ops: vec![
                DeltaOp::Upsert {
                    row_id: "msg:MSG-1".to_string(),
                    row: ProjectionRow::UserInput {
                        message_id: "MSG-1".to_string(),
                        text: "改".to_string(),
                        ts_us: 11,
                        can_edit: false,
                        replacement_kind: Some("sendText".to_string()),
                        attachments: Vec::new(),
                    },
                },
                DeltaOp::Removed {
                    row_id: "tool:TC-1".to_string(),
                },
            ],
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        let value = serde_json::to_value(&delta).expect("增量序列化");
        for key in ["epoch", "from_seq", "to_seq", "ops"] {
            assert!(value.get(key).is_some(), "增量缺字段 {key}");
        }
        assert_eq!(value["ops"][0]["op"], "upsert");
        assert_eq!(value["ops"][0]["row_id"], "msg:MSG-1");
        assert_eq!(value["ops"][0]["row"]["kind"], "user_input");
        assert_eq!(value["ops"][1]["op"], "removed");
        assert_eq!(value["ops"][1]["row_id"], "tool:TC-1");
    }

    // ── 证书设置页（T190/FR-627） ─────────────────────────────────────────

    use whcode_domain::tls::{InboundMode, OutboundStatus, ServerCertStatus, TrustMode};

    /// 一整套 `TlsStatus` 夹具（字段值与生产状态同形）。
    fn sample_status(subject: &str, note: &str) -> TlsStatus {
        TlsStatus {
            schema_version: whcode_domain::SCHEMA_VERSION,
            outbound: OutboundStatus {
                mode: TrustMode::Builtin,
                source: "builtin".to_string(),
                builtin: Some(CertFileStatus {
                    path: "/w/.whcode/certs/ca-builtin.pem".to_string(),
                    cert_count: 140,
                    sha256: "a".repeat(64),
                    modified: false,
                    bundled_version: Some("2026-10-25".to_string()),
                    bundled_sha256: Some("b".repeat(64)),
                    newer_bundled_available: true,
                }),
                extra: None,
                system_root_count: None,
                effective_root_count: Some(140),
            },
            inbound: ServerCertStatus {
                mode: InboundMode::Builtin,
                cert_present: true,
                key_present: true,
                subject: Some(subject.to_string()),
                sans: vec!["localhost".to_string(), "127.0.0.1".to_string()],
                not_before: Some("2026-10-25T00:00:00Z".to_string()),
                not_after: Some("2027-11-26T00:00:00Z".to_string()),
                sha256: Some("c".repeat(64)),
                days_remaining: Some(397),
            },
            restart_required: true,
            notes: vec![note.to_string()],
        }
    }

    /// 首页必须提供设置页入口（T190：`data-i18n` 文案，无硬编码大段文本）。
    #[test]
    fn index_links_to_certificate_settings_page() {
        assert!(
            INDEX_HTML.contains("href=\"/settings/certs\""),
            "首页缺少 /settings/certs 入口"
        );
        assert!(
            INDEX_HTML.contains("data-i18n=\"settings.link\""),
            "入口文案必须走文本层"
        );
    }

    /// 设置页模板：注入点唯一、绝对资产路径（页面位于 /settings/certs）、
    /// 表单要素与文本层键齐备。
    #[test]
    fn settings_template_declares_form_and_marker() {
        assert_eq!(
            SETTINGS_HTML.matches(SETTINGS_STATUS_MARKER).count(),
            1,
            "注入点必须唯一"
        );
        assert!(
            SETTINGS_HTML.contains("src=\"/settings.js\""),
            "设置页必须引用自身脚本（绝对路径，页面不在站点根）"
        );
        assert!(
            SETTINGS_HTML.contains("href=\"/styles.css\""),
            "设置页样式必须用绝对路径（/settings/certs 下的相对路径会指向 /settings/styles.css）"
        );
        for id in [
            "restart-banner",
            "ca-builtin-pem",
            "ca-extra-pem",
            "ca-builtin-save",
            "ca-extra-reset",
            "modes-save",
            "server-cert-pem",
            "server-key-pem",
            "server-cert-download",
            "server-self-signed",
            "verify-host",
            "verify-port",
        ] {
            assert!(
                SETTINGS_HTML.contains(&format!("id=\"{id}\"")),
                "设置页缺少元素 {id}"
            );
        }
        for key in [
            "settings.title",
            "settings.back",
            "settings.restart_banner",
            "settings.outbound.builtin",
            "settings.inbound.off",
            "settings.modes.save",
            "settings.verify.button",
            "web.theme.label",
        ] {
            assert!(
                SETTINGS_HTML.contains(&format!("data-i18n=\"{key}\"")),
                "设置页缺少文本层键 {key}"
            );
        }
    }

    /// 服务端直出设置页：动态文本（主题、SAN、指纹、路径、提示）必须转义，
    /// `<noscript>` 摘要含状态与文件路径（无 JS 时可见，FR-618／Check 286）。
    #[test]
    fn render_settings_page_escapes_dynamic_status_text() {
        let status = sample_status(
            "<script>alert('x')</script>",
            "备注 \"<img src=x onerror=1>\"",
        );
        let html = render_settings_page(Some(&status), "zh-CN");
        assert!(html.contains("<noscript>"), "必须有无 JS 兜底");
        assert!(html.contains("<pre>"), "摘要以纯文本块呈现");
        assert!(
            html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"),
            "主题必须经 HTML 转义"
        );
        assert!(
            !html.contains("<script>alert('x')</script>"),
            "不得把状态文本原样拼进 HTML（XSS）"
        );
        assert!(
            html.contains("&quot;&lt;img src=x onerror=1&gt;&quot;"),
            "提示文本同样要转义"
        );
        assert!(!html.contains(SETTINGS_STATUS_MARKER), "标记必须被替换");
        assert!(html.contains("份数：140"), "份数必须可见");
        assert!(html.contains("ca-builtin.pem"), "必须给出证书库文件路径");
        assert!(
            html.contains("server-cert.pem") && html.contains("server-key.pem"),
            "必须给出入站证书与私钥路径（私钥路径非秘密，内容不显示）"
        );
        assert!(html.contains("重启后生效：是"), "重启标记必须如实呈现");
        assert!(
            !html.contains("PRIVATE KEY"),
            "页面不得出现私钥内容：{html}"
        );
    }

    /// 未接线（`status = None`）：显式说明读不到设置，不得渲染成“没有证书”。
    #[test]
    fn render_settings_page_reports_unwired_without_fake_state() {
        let html = render_settings_page(None, "zh-CN");
        assert!(html.contains("noscript-error"), "必须渲染可见错误");
        assert!(html.contains("未初始化或未接线"), "必须说明未接线");
        assert!(!html.contains("份数："), "未接线不得渲染份数（不伪造状态）");
        // 语言链：非 zh 请求按英语直出（服务端资源，不依赖 JS 文本层）。
        let english = render_settings_page(None, "en");
        assert!(
            english.contains("not initialized or not wired"),
            "英语 locale 必须给英语摘要"
        );
        assert!(!english.contains(SETTINGS_STATUS_MARKER));
    }

    /// 读取失败：错误摘要可见且转义，与“未接线”区分。
    #[test]
    fn render_settings_page_error_is_visible_and_escaped() {
        let html = render_settings_page_error("settings.json <损坏>", "zh-CN");
        assert!(html.contains("noscript-error"));
        assert!(html.contains("证书状态读取失败"));
        assert!(html.contains("&lt;损坏&gt;"), "错误文本必须转义");
        assert!(!html.contains(SETTINGS_STATUS_MARKER));
        let english = render_settings_page_error("broken", "en");
        assert!(english.contains("failed to read certificate status"));
    }
}
