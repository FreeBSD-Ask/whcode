//! 真 API 冒烟：sensenova 单条请求（FR-764／ADR-060 项 K）。
//!
//! 等价目标：`.github/scripts/smoke-sensenova.py`。判定三态（写入 artifact，
//! 禁止把跳过记成通过）：`pass`（HTTP 2xx 且 `choices[0].message` 非空）／
//! `skip`（无凭据，CI 绿只表示“未执行”）／`fail`（有凭据但请求失败或结构不符）。
//!
//! 凭据纪律：只从环境变量或 `local/sensenova.env` 读取（不入库）；产物与输出
//! 只含长度与布尔量，不含 key。TLS 与系统根证书交给系统 `curl`（路线 B 同
//! ADR-118；零新依赖），key 只经临时 `-K` 配置文件传入，不进 argv 与日志。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::json;

const DEFAULT_URL: &str = "https://token.sensenova.cn/v1/chat/completions";
const DEFAULT_MODEL: &str = "sensenova-6.8-flash-lite";
const TIMEOUT_SECONDS: u64 = 30;
const MAX_TOKENS: u64 = 16;
const MAX_BODY_BYTES: usize = 1 << 20;

fn parse_args(args: &[String]) -> Result<(Option<String>, Option<String>), String> {
    let mut artifact = None;
    let mut env_file = None;
    let mut index = 0;
    while index < args.len() {
        let value = |next: &Option<&String>, flag: &str| -> Result<String, String> {
            next.cloned().ok_or_else(|| format!("{flag} 缺少路径参数"))
        };
        match args[index].as_str() {
            "--artifact" => {
                artifact = Some(value(&args.get(index + 1), "--artifact")?);
                index += 2;
            }
            "--env-file" => {
                env_file = Some(value(&args.get(index + 1), "--env-file")?);
                index += 2;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok((artifact, env_file))
}

/// 容忍 `KEY=VALUE`、`export KEY=VALUE` 与引号；不解析注释以外语法。
fn load_env_file(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut values = Vec::new();
    for line in text.lines() {
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') || !stripped.contains('=') {
            continue;
        }
        let (raw_key, value) = stripped.split_once('=').expect("已检查 '=' 存在");
        let mut key = raw_key.trim().to_string();
        if let Some(rest) = key.strip_prefix("export ") {
            key = rest.trim().to_string();
        }
        if key.is_empty() {
            continue;
        }
        let value = value
            .trim()
            .trim_matches(|character| character == '\'' || character == '"')
            .to_string();
        values.push((key, value));
    }
    values
}

fn env_value(values: &[(String, String)], name: &str) -> Option<String> {
    values
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

/// 把 CLI 路径限制在仓库根内（等价 Python 的 `realpath` 前缀判定，词法归一即可）。
fn within_root(raw: &str, root: &Path) -> Result<PathBuf, String> {
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let normalized = normalize_path(&candidate);
    let base = normalize_path(root);
    let inside = normalized.starts_with(base.as_path());
    if !inside {
        return Err(format!("路径越界（必须在 {} 内）：{raw}", base.display()));
    }
    Ok(normalized)
}

/// 词法归一：去掉 `.`／`..` 与多余分隔符（不解析符号链接，等价 Python 在
/// 符号链接稀疏的仓库根内的行为）。
fn normalize_path(path: &Path) -> PathBuf {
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

/// 解析 `scheme://host[:port]/path` 的主机名（无默认端口补全）。
fn host_of(url: &str) -> Option<String> {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest)?;
    let authority = without_scheme.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = if let Some((name, _)) = host.split_once(':') {
        name
    } else {
        host
    };
    Some(host.to_string())
}

fn utc_stamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil_from_days(days);
    let seconds_in_day = seconds % 86_400;
    let (hour, minute, second) = (
        seconds_in_day / 3_600,
        (seconds_in_day % 3_600) / 60,
        seconds_in_day % 60,
    );
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 天数（Unix epoch 起）→ 公历日期。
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

fn render_record(record: &str) -> String {
    format!("{record}\n")
}

/// 门禁入口：通过 0，失败 1，参数／路径错误 2。
///
/// # Errors
///
/// 参数或产物路径非法时返回错误文本。
pub(crate) fn gate_smoke_sensenova(root: &Path, args: &[String]) -> Result<i32, String> {
    let (artifact_arg, env_file_arg) = parse_args(args)?;
    let env_file = match env_file_arg {
        Some(raw) => within_root(&raw, root)?,
        None => root.join("local").join("sensenova.env"),
    };
    let artifact = match artifact_arg {
        Some(raw) => within_root(&raw, root)?,
        None => root.join("artifacts").join("sensenova-smoke.json"),
    };

    let env_values = load_env_file(&env_file);
    let api_key = std::env::var("SENSENOVA_API_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| env_value(&env_values, "SENSENOVA_API_KEY"));
    let url = std::env::var("SENSENOVA_CHAT_URL")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| env_value(&env_values, "SENSENOVA_CHAT_URL"))
        .unwrap_or_else(|| DEFAULT_URL.to_string());
    let model = std::env::var("SENSENOVA_MODEL")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| env_value(&env_values, "SENSENOVA_MODEL"))
        .unwrap_or_else(|| DEFAULT_MODEL.to_string());
    let host = host_of(&url).unwrap_or_else(|| "unknown".to_string());

    let base = format!(
        "  \"checked_at\": \"{}\",\n  \"endpoint_host\": \"{}\",\n  \"model\": \"{}\"",
        utc_stamp(),
        json::escape(&host),
        json::escape(&model)
    );

    let Some(key) = api_key.filter(|value| !value.is_empty()) else {
        let record = format!(
            "{{\n{base},\n  \"status\": \"skip\",\n  \"reason\": \"{}\"\n}}",
            json::escape("未找到凭据（环境变量与 local/sensenova.env 均无）")
        );
        write_artifact(&artifact, &record)?;
        println!("sensenova-smoke: SKIP（无凭据，未执行；本结果不是通过）");
        return Ok(0);
    };

    let payload = format!(
        "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":\"仅回复 OK\"}}],\"max_tokens\":{MAX_TOKENS},\"temperature\":0,\"reasoning_effort\":\"none\"}}",
        json::escape(&model)
    );
    let (status_code, body, elapsed_ms) = post_chat(&url, &key, &payload)?;
    let record = judge(&base, status_code, &body, elapsed_ms);
    write_artifact(&artifact, &record)?;
    let status = record_status(&record);
    match status {
        "pass" => {
            println!(
                "sensenova-smoke: PASS（{elapsed_ms} ms，{}）",
                pass_detail(&record)
            );
            Ok(0)
        }
        _ => {
            println!("sensenova-smoke: FAIL（{}）", fail_reason(&record));
            Ok(1)
        }
    }
}

fn record_status(record: &str) -> &str {
    record
        .lines()
        .find(|line| line.trim().starts_with("\"status\""))
        .and_then(|line| line.split(':').nth(1))
        .and_then(|value| {
            let trimmed = value
                .trim()
                .trim_matches(|c| c == '"' || c == ',' || c == ' ');
            if trimmed == "pass" || trimmed == "fail" || trimmed == "skip" {
                Some(trimmed)
            } else {
                None
            }
        })
        .unwrap_or("fail")
}

fn pass_detail(record: &str) -> String {
    let prompt = json_number_field(record, "prompt_tokens");
    let completion = json_number_field(record, "completion_tokens");
    format!("prompt={prompt}，completion={completion}")
}

fn fail_reason(record: &str) -> String {
    let reason = json_string_field(record, "reason").unwrap_or_default();
    if reason.is_empty() {
        "HTTP 状态或结构不符，正文为空".to_string()
    } else {
        reason
    }
}

fn json_number_field(record: &str, field: &str) -> String {
    json_string_field(record, field).unwrap_or_else(|| "null".to_string())
}

/// 从产物文本里取字符串值（本模块自产的受控 JSON）。
fn json_string_field(record: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let line = record
        .lines()
        .find(|line| line.trim_start().starts_with(&needle))?;
    let (_, value) = line.split_once(':')?;
    let value = value.trim().trim_end_matches(',');
    let value = value.trim().trim_matches('"');
    if value.contains("\\u") {
        return None;
    }
    Some(value.to_string())
}

/// 执行 POST：经系统 `curl`（密钥只进临时 `-K` 配置文件），返回
/// `(http 状态码, 正文, 毫秒)`；连接层错误返回 `(0, 错误说明, 毫秒)`。
fn post_chat(url: &str, api_key: &str, payload: &str) -> Result<(u16, String, u128), String> {
    let body_file = temp_path("sensenova-body");
    let config_file = temp_path("sensenova-curl");
    std::fs::write(&body_file, payload).map_err(|err| format!("写请求体失败：{err}"))?;
    let config = format!(
        "header = \"Content-Type: application/json\"\nheader = \"Authorization: Bearer {api_key}\"\n"
    );
    std::fs::write(&config_file, config).map_err(|err| format!("写凭据配置失败：{err}"))?;

    let started = Instant::now();
    let output = Command::new("curl")
        .arg("--silent")
        .arg("--show-error")
        .arg("--max-time")
        .arg(TIMEOUT_SECONDS.to_string())
        .arg("--request")
        .arg("POST")
        .arg("--write-out")
        .arg("\n%{http_code}")
        .arg("--data-binary")
        .arg(format!("@{}", body_file.display()))
        .arg("--config")
        .arg(&config_file)
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let _cleanup = std::fs::remove_file(&config_file);
    let _cleanup = std::fs::remove_file(&body_file);
    let elapsed_ms = started.elapsed().as_millis();
    let output = output.map_err(|err| format!("curl 不可用：{err}"))?;
    let mut combined = String::new();
    if !output.stdout.is_empty() {
        combined.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    if !output.stderr.is_empty() {
        combined.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    if !output.status.success() && combined.trim().is_empty() {
        return Ok((
            0,
            format!("网络错误 {}", output.status.code().unwrap_or(-1)),
            elapsed_ms,
        ));
    }
    let (body, status) = split_status(&combined);
    let status_code = status.trim().parse::<u16>().unwrap_or(0);
    if body.len() > MAX_BODY_BYTES {
        return Ok((status_code, String::new(), elapsed_ms));
    }
    Ok((status_code, body.to_string(), elapsed_ms))
}

/// curl 的 `--write-out` 结果在正文末尾换行后。
fn split_status(combined: &str) -> (String, String) {
    if let Some((body, status)) = combined.rsplit_once('\n') {
        return (body.to_string(), status.to_string());
    }
    (combined.to_string(), String::new())
}

fn temp_path(tag: &str) -> PathBuf {
    let unique = std::process::id();
    std::env::temp_dir().join(format!("whcode-{tag}-{unique}"))
}

/// 判定并产出记录 JSON；`ok` 需要 2xx 且 `choices[0].message.content` 非空。
fn judge(base: &str, status_code: u16, body: &str, elapsed_ms: u128) -> String {
    let parsed = json::parse(body).ok();
    let choices = parsed
        .as_ref()
        .and_then(|value| value.get("choices"))
        .and_then(|value| value.as_array());
    let first = choices.and_then(|items| items.first()).cloned();
    let message = first
        .as_ref()
        .and_then(|value| value.get("message"))
        .cloned();
    let content = message
        .as_ref()
        .and_then(|value| value.get("content"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let reasoning_len = message
        .as_ref()
        .and_then(|value| value.get("reasoning"))
        .map(|value| value.as_str().map_or(0, str::len))
        .unwrap_or(0);
    let finish_reason = first
        .as_ref()
        .and_then(|value| value.get("finish_reason"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let usage = parsed
        .as_ref()
        .and_then(|value| value.get("usage"))
        .cloned()
        .unwrap_or(json::Json::Null);
    let prompt_tokens = json_number(usage.get("prompt_tokens"));
    let completion_tokens = json_number(usage.get("completion_tokens"));
    let total_tokens = json_number(usage.get("total_tokens"));
    let http_ok = status_code == 200;
    let ok = http_ok && !content.is_empty();
    let status = if ok { "pass" } else { "fail" };
    let reason = if ok {
        String::new()
    } else if status_code == 0 {
        "网络错误".to_string()
    } else if !http_ok {
        format!("HTTP {status_code}")
    } else {
        "结构不符或正文为空".to_string()
    };
    let mut record = format!("{{\n{base},\n");
    record.push_str(&format!("  \"status\": \"{status}\",\n"));
    record.push_str(&format!("  \"latency_ms\": {elapsed_ms},\n"));
    record.push_str(&format!("  \"http_status\": {status_code},\n"));
    record.push_str(&format!(
        "  \"content_nonempty\": {},\n",
        !content.is_empty()
    ));
    record.push_str(&format!("  \"reasoning_chars\": {reasoning_len},\n"));
    record.push_str(&format!(
        "  \"finish_reason\": \"{}\",\n",
        json::escape(&finish_reason)
    ));
    record.push_str("  \"usage\": {\n");
    record.push_str(&format!("    \"prompt_tokens\": {prompt_tokens},\n"));
    record.push_str(&format!(
        "    \"completion_tokens\": {completion_tokens},\n"
    ));
    record.push_str(&format!("    \"total_tokens\": {total_tokens}\n"));
    record.push_str("  }\n");
    if !ok {
        record.push_str(&format!("  \"reason\": \"{}\"\n", json::escape(&reason)));
    }
    record.push('}');
    record
}

fn json_number(value: Option<&json::Json>) -> String {
    match value {
        Some(json::Json::Number(text)) => text.clone(),
        _ => "null".to_string(),
    }
}

fn write_artifact(path: &Path, record: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("写产物失败：{err}"))?;
    }
    let mut file = std::fs::File::create(path).map_err(|err| format!("写产物失败：{err}"))?;
    file.write_all(render_record(record).as_bytes())
        .map_err(|err| format!("写产物失败：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file_parses_export_quotes_and_skips_comments() {
        let dir = whcode_dev::testing::temp_dir_path("whcode-snsenv").expect("创建临时目录");
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("sensenova.env");
        std::fs::write(
            &path,
            "# 注释\nSENSENOVA_API_KEY=\"abc\"\nexport SENSENOVA_MODEL = 'm1'\nNOEQUALS\n",
        )
        .expect("写夹具");
        let values = load_env_file(&path);
        assert!(
            values
                .iter()
                .any(|(key, value)| key == "SENSENOVA_API_KEY" && value == "abc")
        );
        assert!(values.iter().any(|(key, _)| key == "SENSENOVA_MODEL"));
        let _cleanup = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_scope_rejects_escape_and_accepts_relative() {
        let root = Path::new("D:/WHCode");
        assert_eq!(
            within_root("artifacts/x.json", root).expect("根内相对路径必须接受"),
            root.join("artifacts/x.json"),
            "根内相对路径保持规范化"
        );
        let error = within_root("../evil.json", root).expect_err("越界路径必须拒绝");
        assert!(error.contains("路径越界"), "{error}");
        // 盘符风格路径在 Windows 上是根内绝对路径，在 Unix 上按相对路径拼到根内。
        within_root("D:/WHCode/artifacts/x.json", root)
            .expect("盘符风格根内路径在两种平台都必须接受");
        // 平台无关的绝对越界路径：临时目录在根外（Windows／Unix 均为绝对路径）。
        // 不用盘符路径——`D:/...` 只在 Windows 上是绝对路径（FreeBSD 门禁）。
        let outside = std::env::temp_dir().join("whcode-smoke-elsewhere.json");
        let error =
            within_root(outside.to_str().expect("UTF-8"), root).expect_err("根外绝对路径必须拒绝");
        assert!(error.contains("路径越界"), "{error}");
    }

    #[test]
    fn host_of_extracts_authority() {
        assert_eq!(
            host_of("https://token.sensenova.cn/v1/chat/completions"),
            Some("token.sensenova.cn".to_string())
        );
        assert_eq!(
            host_of("https://example.com:8443/x"),
            Some("example.com".to_string())
        );
        assert_eq!(host_of("not a url"), None);
    }

    #[test]
    fn judge_passes_on_2xx_with_content() {
        let body = r#"{"choices":[{"message":{"content":"OK","reasoning":"x"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}}"#;
        let record = judge("  \"base\": 1", 200, body, 12);
        assert!(record.contains("\"status\": \"pass\""));
        assert!(record.contains("\"content_nonempty\": true"));
        assert!(record.contains("\"reasoning_chars\": 1"));
        assert!(record.contains("\"prompt_tokens\": 3"));
    }

    #[test]
    fn judge_fails_on_http_error_or_empty_content() {
        let body =
            r#"{"choices":[{"message":{"content":""},"finish_reason":"length"}],"usage":{}}"#;
        let record = judge("  \"base\": 1", 200, body, 7);
        assert!(record.contains("\"status\": \"fail\""));
        assert!(record.contains("结构不符或正文为空"));
        let record = judge("  \"base\": 1", 500, r#"{"choices":[]}"#, 3);
        assert!(record.contains("\"http_status\": 500"));
        assert!(record.contains("HTTP 500"));
    }

    #[test]
    fn split_status_uses_trailing_newline() {
        let (body, status) = split_status("hello\n200");
        assert_eq!(body, "hello");
        assert_eq!(status, "200");
        let (body, status) = split_status("no code");
        assert_eq!(body, "no code");
        assert_eq!(status, "");
    }
}
