//! `i18n-po` 门禁/生成器：从内建 properties 生成 gettext PO（FR-615／T276）。
//!
//! 等价目标：`.github/scripts/i18n-po.py`。属性文件是运行时事实源，PO 是同源派生副本；
//! `--check` 只比对是否同步，不同步返回 1。

use std::collections::BTreeMap;
use std::path::Path;

const LOCALES: [&str; 16] = [
    "zh-CN", "zh-TW", "en", "ja", "ko", "ru", "fr", "es", "de", "ar", "hi", "ur", "bn", "pt-BR",
    "id-ID", "tr-TR",
];

fn header(locale: &str) -> String {
    format!(
        "# {locale} translation catalog for WHCode (FR-615).\n# Generated from i18n/{locale}.properties by whcode-xtask i18n-po; do not edit by hand.\n# Edit the properties file instead, then regenerate — a contract test fails on drift.\n#\nmsgid \"\"\nmsgstr \"\"\n\"Project-Id-Version: whcode 0.1.0\\n\"\n\"Report-Msgid-Bugs-To: https://github.com/FreeBSD-Ask/whcode/issues\\n\"\n\"Language: {locale}\\n\"\n\"MIME-Version: 1.0\\n\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\"Content-Transfer-Encoding: 8bit\\n\"\n\n"
    )
}

fn read_properties(text: &str) -> BTreeMap<String, String> {
    let mut entries = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut value = value.trim();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = &value[1..value.len() - 1];
        }
        entries.insert(key.trim().to_string(), value.to_string());
    }
    entries
}

fn escape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\t' => output.push_str("\\t"),
            other => output.push(other),
        }
    }
    output
}

fn render(locale: &str, entries: &BTreeMap<String, String>) -> String {
    let mut output = header(locale);
    for (key, value) in entries {
        output.push_str(&format!(
            "msgid \"{}\"\nmsgstr \"{}\"\n\n",
            escape(key),
            escape(value)
        ));
    }
    output
}

pub(crate) fn gate_i18n_po(root: &Path, check: bool) -> Result<i32, String> {
    let directory = root.join("crates/whcode-domain/src/i18n");
    let mut pending = Vec::new();
    for locale in LOCALES {
        let properties = directory.join(format!("{locale}.properties"));
        let text = match std::fs::read_to_string(&properties) {
            Ok(text) => text,
            Err(_) => {
                eprintln!("缺少内建目录：{}", properties.display());
                return Ok(2);
            }
        };
        let rendered = render(locale, &read_properties(&text));
        let po_path = directory.join("po").join(format!("{locale}.po"));
        if check {
            let current = std::fs::read_to_string(&po_path).unwrap_or_default();
            if current != rendered {
                pending.push(
                    po_path
                        .strip_prefix(root)
                        .unwrap_or(&po_path)
                        .display()
                        .to_string(),
                );
            }
            continue;
        }
        std::fs::create_dir_all(po_path.parent().unwrap_or(&directory))
            .map_err(|err| format!("创建 po 目录失败：{err}"))?;
        std::fs::write(&po_path, rendered).map_err(|err| format!("{err}"))?;
        println!(
            "已写入 {}",
            po_path.strip_prefix(root).unwrap_or(&po_path).display()
        );
    }
    if check {
        if pending.is_empty() {
            println!("PO 源文件已与内建目录同步");
            Ok(0)
        } else {
            eprintln!("需要重新生成（cargo run -p whcode-dev --bin whcode-xtask -- i18n-po）：");
            for path in pending {
                eprintln!("  {path}");
            }
            Ok(1)
        }
    } else {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_parse_comments_quotes_and_blank_lines() {
        let entries = read_properties("# c\n\nk = \"v\"\na = b\nbad line\n");
        assert_eq!(entries.get("k"), Some(&"v".to_string()));
        assert_eq!(entries.get("a"), Some(&"b".to_string()));
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn escape_handles_backslash_quote_newline_tab() {
        assert_eq!(escape("a\\b\"c\nd\te"), "a\\\\b\\\"c\\nd\\te");
    }

    #[test]
    fn render_is_sorted_and_includes_header() {
        let mut entries = BTreeMap::new();
        entries.insert("b".to_string(), "2".to_string());
        entries.insert("a".to_string(), "1".to_string());
        let text = render("en", &entries);
        assert!(text.contains("Language: en"));
        assert!(text.find("msgid \"a\"").unwrap() < text.find("msgid \"b\"").unwrap());
    }
}
